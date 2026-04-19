//! V3 layers L1–L4 (through causal graph + segmentation): normalized transfers with `origin_trace`,
//! execution tree, transfer attachment, causal edges, and clusters (undirected connected components).
//!
//! **Causal edge rule (implemented):** for distinct transfers `A`, `B`:
//! - `A.to == B.from`
//! - Execution relation: `origin(A)` and `origin(B)` are in an ancestor/descendant relationship
//!   (`trace` prefix), **or** are **sibling frames** (same parent path, different last index).
//!
//! Sibling handling matches real router / multi-call patterns where the same contract address
//! receives in one child call and sends in a sibling call — prefix-only graphs miss those edges.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt::Write as _;

use alloy_primitives::{Address, U256};

use crate::engine::boundary::{RawTrace, RawTransaction};
use crate::engine::reconstruction::AssetId;
use crate::engine::transfers::Transfer;

/// Maximum transfers for which we build O(n²) causal pairwise checks (V3-style safety).
pub const CAUSAL_GRAPH_MAX_TRANSFERS: usize = 512;

// ── L2 tree ───────────────────────────────────────────────────────────────────

/// Call classification aligned with `RawTrace::call_type` (lowercase strings from nodes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NormalizedCallType {
    Call,
    StaticCall,
    DelegateCall,
    CallCode,
    Create,
    Create2,
    SelfDestruct,
    Reward,
    Other(String),
}

impl NormalizedCallType {
    fn from_trace(t: &RawTrace) -> Self {
        if t.trace_type.as_deref() == Some("reward") {
            return Self::Reward;
        }
        match t.call_type.as_deref() {
            Some("call") => Self::Call,
            Some("staticcall") => Self::StaticCall,
            Some("delegatecall") => Self::DelegateCall,
            Some("callcode") => Self::CallCode,
            Some("create") => Self::Create,
            Some("create2") => Self::Create2,
            Some("selfdestruct") | Some("suicide") => Self::SelfDestruct,
            Some(x) => Self::Other(x.to_string()),
            None => Self::Other("unknown".to_string()),
        }
    }
}

/// One node in the pruned execution tree (L2) with dual-address derivation (V3).
#[derive(Clone, Debug)]
pub struct ExecutionTreeNode {
    /// Index into the pruned `frames` slice used to build this tree.
    pub frame_index: usize,
    pub trace_address: Vec<u32>,
    pub call_type: NormalizedCallType,
    pub from: Address,
    pub to: Option<Address>,
    /// Derived: storage trie owner for this frame.
    pub storage_owner: Address,
    /// Derived: bytecode address for this frame.
    pub code_address: Address,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
}

/// Full execution tree for one transaction (after STATICCALL + reverted-subtree pruning).
#[derive(Clone, Debug)]
pub struct ExecutionTree {
    pub nodes: Vec<ExecutionTreeNode>,
    pub root: usize,
}

/// Prune traces per V3: drop STATICCALL subtrees; drop subtrees rooted at frames with `error`.
pub fn prune_traces_v3(traces: &[RawTrace]) -> Vec<usize> {
    let mut static_roots: Vec<Vec<u32>> = traces
        .iter()
        .filter(|t| {
            t.call_type
                .as_deref()
                .map(|c| c.eq_ignore_ascii_case("staticcall"))
                .unwrap_or(false)
        })
        .map(|t| t.trace_address.clone())
        .collect();
    static_roots.sort_by(|a, b| b.len().cmp(&a.len()));

    let mut revert_roots: Vec<Vec<u32>> = traces
        .iter()
        .filter(|t| t.error.is_some())
        .map(|t| t.trace_address.clone())
        .collect();
    revert_roots.sort_by(|a, b| b.len().cmp(&a.len()));

    fn is_under_root(addr: &[u32], root: &[u32]) -> bool {
        addr.len() >= root.len() && addr.starts_with(root)
    }

    (0..traces.len())
        .filter(|&i| {
            let addr = traces[i].trace_address.as_slice();
            !static_roots
                .iter()
                .any(|r| !r.is_empty() && is_under_root(addr, r))
                && !revert_roots
                    .iter()
                    .any(|r| !r.is_empty() && is_under_root(addr, r))
        })
        .collect()
}

fn derive_storage_and_code(
    trace: &RawTrace,
    parent: Option<&ExecutionTreeNode>,
    is_root: bool,
) -> (Address, Address) {
    let ct = NormalizedCallType::from_trace(trace);
    let callee = trace.to.or(trace.created_address).unwrap_or(Address::ZERO);
    match ct {
        NormalizedCallType::Call | NormalizedCallType::StaticCall => {
            if callee.is_zero() {
                (Address::ZERO, Address::ZERO)
            } else {
                (callee, callee)
            }
        }
        NormalizedCallType::DelegateCall | NormalizedCallType::CallCode => {
            let storage = parent.map(|p| p.storage_owner).unwrap_or(callee);
            (storage, callee)
        }
        NormalizedCallType::Create | NormalizedCallType::Create2 => {
            if callee.is_zero() {
                (Address::ZERO, Address::ZERO)
            } else {
                (callee, callee)
            }
        }
        NormalizedCallType::SelfDestruct => (trace.from, trace.from),
        NormalizedCallType::Reward => {
            let to = trace.author.or(trace.to).unwrap_or(Address::ZERO);
            (to, to)
        }
        _ if trace.trace_type.as_deref() == Some("create") && trace.trace_address.is_empty() => {
            if callee.is_zero() {
                (Address::ZERO, Address::ZERO)
            } else {
                (callee, callee)
            }
        }
        _ => {
            if is_root && callee.is_zero() {
                (Address::ZERO, Address::ZERO)
            } else if callee.is_zero() {
                (parent.map(|p| p.storage_owner).unwrap_or(Address::ZERO), trace.from)
            } else {
                (callee, callee)
            }
        }
    }
}

fn cmp_trace_addr(a: &[u32], b: &[u32]) -> Ordering {
    let n = a.len().min(b.len());
    for i in 0..n {
        match a[i].cmp(&b[i]) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    a.len().cmp(&b.len())
}

/// Build parent-child execution tree from pruned trace indices (DFS / trace_address order).
pub fn build_execution_tree(traces: &[RawTrace], kept_indices: &[usize]) -> ExecutionTree {
    let n = kept_indices.len();
    if n == 0 {
        return ExecutionTree {
            nodes: vec![],
            root: 0,
        };
    }

    let mut sorted_ix: Vec<usize> = kept_indices.to_vec();
    sorted_ix.sort_by(|&i, &j| cmp_trace_addr(&traces[i].trace_address, &traces[j].trace_address));

    let mut nodes: Vec<ExecutionTreeNode> = Vec::with_capacity(n);
    let mut trace_to_node: BTreeMap<Vec<u32>, usize> = BTreeMap::new();

    for (ni, &ti) in sorted_ix.iter().enumerate() {
        let t = &traces[ti];
        let path = t.trace_address.clone();
        let parent = if path.is_empty() {
            None
        } else {
            let mut parent_path = path.clone();
            parent_path.pop();
            trace_to_node.get(&parent_path).copied()
        };
        let is_root = path.is_empty();
        let (storage_owner, code_address) = derive_storage_and_code(t, parent.map(|pi| &nodes[pi]), is_root);
        trace_to_node.insert(path, ni);
        nodes.push(ExecutionTreeNode {
            frame_index: ti,
            trace_address: t.trace_address.clone(),
            call_type: NormalizedCallType::from_trace(t),
            from: t.from,
            to: t.to.or(t.created_address),
            storage_owner,
            code_address,
            parent,
            children: vec![],
        });
    }

    let mut root = 0usize;
    for i in 0..nodes.len() {
        if let Some(p) = nodes[i].parent {
            nodes[p].children.push(i);
        } else {
            root = i;
        }
    }
    ExecutionTree { nodes, root }
}

// ── trace relation (prefix + siblings) ──────────────────────────────────────

/// `a` is a prefix of `b` (EVM trace convention: empty prefix = root).
pub fn is_prefix(a: &[u32], b: &[u32]) -> bool {
    b.len() >= a.len() && b.starts_with(a)
}

/// Same parent, different child index — captures sibling frames.
pub fn are_sibling_frames(a: &[u32], b: &[u32]) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a.len() != b.len() {
        return false;
    }
    let n = a.len();
    a[..n - 1] == b[..n - 1] && a[n - 1] != b[n - 1]
}

/// V3.5 + explicit sibling extension for router / same-address flows.
pub fn traces_execution_related(a: &[u32], b: &[u32]) -> bool {
    is_prefix(a, b) || is_prefix(b, a) || are_sibling_frames(a, b)
}

// ── L3 attachment ─────────────────────────────────────────────────────────────

/// Deepest tree node index whose `trace_address` is a prefix of `origin_trace` (walk children).
pub fn attach_transfer_to_frame(tree: &ExecutionTree, origin_trace: &[u32]) -> Option<usize> {
    if tree.nodes.is_empty() {
        return None;
    }
    let mut node = tree.root;
    'walk: for &step in origin_trace {
        for &ch in &tree.nodes[node].children {
            if tree.nodes[ch].trace_address.last() == Some(&step) {
                node = ch;
                continue 'walk;
            }
        }
        break;
    }
    Some(node)
}

// ── L3.5 causal graph ─────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CausalEdge {
    pub from_transfer_index: usize,
    pub to_transfer_index: usize,
    /// Human-readable justification for debugging.
    pub reason: String,
}

fn edge_reason(a_from: Address, a_to: Address, b_from: Address, b_to: Address, ta: &[u32], tb: &[u32]) -> String {
    let mut s = String::new();
    let _ = writeln!(
        &mut s,
        "address_match: A.to ({:#x}) == B.from ({:#x}); trace_relation:",
        a_to, b_from
    );
    if is_prefix(ta, tb) && ta != tb {
        let _ = writeln!(&mut s, "  B.origin extends A.origin (nested / descendant execution)");
    } else if is_prefix(tb, ta) && ta != tb {
        let _ = writeln!(&mut s, "  A.origin extends B.origin (ancestor relationship)");
    } else if are_sibling_frames(ta, tb) {
        let _ = writeln!(
            &mut s,
            "  sibling_frames: same parent path {:?}, different child index — same address may mediate across sibling calls (routers / aggregators)",
            if ta.is_empty() {
                &[] as &[u32]
            } else {
                &ta[..ta.len().saturating_sub(1)]
            }
        );
    } else if ta == tb {
        let _ = writeln!(&mut s, "  same origin_trace — co-located emissions");
    } else {
        let _ = writeln!(&mut s, "  (unexpected relation)");
    }
    let _ = writeln!(
        &mut s,
        "  endpoints: A: {:#x}→{:#x}  B: {:#x}→{:#x}",
        a_from, a_to, b_from, b_to
    );
    s
}

/// Build directed causal edges `i → j` when `transfers[i].to == transfers[j].from` and
/// [`traces_execution_related`] holds on `origin_trace`.
pub fn build_causal_edges(transfers: &[Transfer]) -> Vec<CausalEdge> {
    let n = transfers.len();
    if n > CAUSAL_GRAPH_MAX_TRANSFERS {
        return vec![];
    }
    let mut out = Vec::new();
    for i in 0..n {
        for j in 0..n {
            if i == j {
                continue;
            }
            let a = &transfers[i];
            let b = &transfers[j];
            if a.to != b.from {
                continue;
            }
            if !traces_execution_related(&a.origin_trace, &b.origin_trace) {
                continue;
            }
            let reason = edge_reason(a.from, a.to, b.from, b.to, &a.origin_trace, &b.origin_trace);
            out.push(CausalEdge {
                from_transfer_index: i,
                to_transfer_index: j,
                reason,
            });
        }
    }
    out.sort_by(|x, y| {
        x.from_transfer_index
            .cmp(&y.from_transfer_index)
            .then(x.to_transfer_index.cmp(&y.to_transfer_index))
    });
    out
}

/// Undirected connected components over transfers using causal edges (either direction).
pub fn clusters_from_causal_edges(num_transfers: usize, edges: &[CausalEdge]) -> Vec<Vec<usize>> {
    if num_transfers == 0 {
        return vec![];
    }
    let mut parent: Vec<usize> = (0..num_transfers).collect();
    fn find(p: &mut [usize], i: usize) -> usize {
        if p[i] != i {
            p[i] = find(p, p[i]);
        }
        p[i]
    }
    fn union(p: &mut [usize], i: usize, j: usize) {
        let pi = find(p, i);
        let pj = find(p, j);
        if pi != pj {
            p[pi] = pj;
        }
    }

    for e in edges {
        union(&mut parent, e.from_transfer_index, e.to_transfer_index);
    }

    let mut buckets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..num_transfers {
        let r = find(&mut parent, i);
        buckets.entry(r).or_default().push(i);
    }
    let mut out: Vec<Vec<usize>> = buckets.into_values().collect();
    for c in &mut out {
        c.sort_unstable();
    }
    out.sort_by(|a, b| {
        a.first().cmp(&b.first()).then_with(|| b.len().cmp(&a.len()))
    });
    out
}

// ── Report / L1 view ────────────────────────────────────────────────────────────

/// Debugging-grade bundle for a single transaction through L4.
#[derive(Clone, Debug)]
pub struct CausalPipelineReport {
    pub normalized_transfers: Vec<NormalizedTransferView>,
    pub execution_tree: ExecutionTree,
    pub transfer_attachment: Vec<TransferAttachment>,
    pub causal_edges: Vec<CausalEdge>,
    pub clusters: Vec<Vec<usize>>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct NormalizedTransferView {
    pub id: u64,
    pub asset: AssetId,
    pub from: Address,
    pub to: Address,
    pub amount: U256,
    pub origin_trace: Vec<u32>,
    pub log_index: Option<u32>,
    pub origin_uncertain: bool,
}

#[derive(Clone, Debug)]
pub struct TransferAttachment {
    pub transfer_index: usize,
    pub frame_node_index: Option<usize>,
    pub trace_address_of_frame: Vec<u32>,
    pub match_kind: AttachmentMatchKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentMatchKind {
    /// `origin_trace` equals the frame's `trace_address`.
    Exact,
    /// Walk stopped early — `origin_trace` extends beyond known tree (pruned or sparse tree).
    PartialWalk,
    /// No tree nodes — empty execution tree.
    NoTree,
}

/// Run L1 (from existing reconstruction) + L2–L4 causal pipeline.
pub fn run_causal_pipeline(raw: &RawTransaction, transfers: &[Transfer]) -> CausalPipelineReport {
    let mut notes = Vec::new();

    let kept = prune_traces_v3(&raw.traces);
    let tree = build_execution_tree(&raw.traces, &kept);

    if kept.is_empty() && !raw.traces.is_empty() {
        notes.push(
            "All trace frames were pruned (STATICCALL-only or all reverted rows) — tree is empty."
                .to_string(),
        );
    }

    let normalized_transfers: Vec<NormalizedTransferView> = transfers
        .iter()
        .map(|t| NormalizedTransferView {
            id: t.transfer_id,
            asset: t.asset,
            from: t.from,
            to: t.to,
            amount: t.amount,
            origin_trace: t.origin_trace.clone(),
            log_index: t.log_index,
            origin_uncertain: t.origin_uncertain,
        })
        .collect();

    let mut transfer_attachment = Vec::with_capacity(transfers.len());
    for (ti, t) in transfers.iter().enumerate() {
        let (frame_node_index, trace_address_of_frame, match_kind) =
            if tree.nodes.is_empty() {
                (None, vec![], AttachmentMatchKind::NoTree)
            } else if let Some(fi) = attach_transfer_to_frame(&tree, &t.origin_trace) {
                let ft = &tree.nodes[fi];
                let mk = if ft.trace_address == t.origin_trace {
                    AttachmentMatchKind::Exact
                } else {
                    AttachmentMatchKind::PartialWalk
                };
                (Some(fi), ft.trace_address.clone(), mk)
            } else {
                (None, vec![], AttachmentMatchKind::NoTree)
            };
        transfer_attachment.push(TransferAttachment {
            transfer_index: ti,
            frame_node_index,
            trace_address_of_frame,
            match_kind,
        });
    }

    let causal_edges = if transfers.len() > CAUSAL_GRAPH_MAX_TRANSFERS {
        notes.push(format!(
            "Skipped pairwise causal graph: {} transfers > CAUSAL_GRAPH_MAX_TRANSFERS ({})",
            transfers.len(),
            CAUSAL_GRAPH_MAX_TRANSFERS
        ));
        vec![]
    } else {
        build_causal_edges(transfers)
    };

    let clusters = clusters_from_causal_edges(transfers.len(), &causal_edges);

    if transfers.iter().any(|t| t.origin_uncertain) {
        notes.push(
            "Some transfers have origin_uncertain=true (log host could not be matched to a trace frame); \
             causal edges involving empty origin_trace may over-connect or under-connect versus ground truth."
                .to_string(),
        );
    }

    CausalPipelineReport {
        normalized_transfers,
        execution_tree: tree,
        transfer_attachment,
        causal_edges,
        clusters,
        notes,
    }
}

impl CausalPipelineReport {
    /// Long-form debugging text (explicit reasoning for validation).
    pub fn format_debug(&self) -> String {
        let mut o = String::new();
        let _ = writeln!(&mut o, "=== A. Normalized transfers (L1) ===");
        for (i, t) in self.normalized_transfers.iter().enumerate() {
            let _ = writeln!(
                &mut o,
                "  [{}] id={} asset={:?} from={:#x} to={:#x} amount={} origin_trace={:?} log_index={:?} origin_uncertain={}",
                i, t.id, t.asset, t.from, t.to, t.amount, t.origin_trace, t.log_index, t.origin_uncertain
            );
        }
        let _ = writeln!(&mut o, "\n=== B. Execution tree (L2) ===");
        for (ni, n) in self.execution_tree.nodes.iter().enumerate() {
            let _ = writeln!(
                &mut o,
                "  node[{}] trace={:?} parent={:?} children={:?} call_type={:?} from={:#x} to={:?} storage_owner={:#x} code_address={:#x}",
                ni,
                n.trace_address,
                n.parent,
                n.children,
                n.call_type,
                n.from,
                n.to,
                n.storage_owner,
                n.code_address
            );
        }
        let _ = writeln!(&mut o, "\n=== C. Transfer → frame attachment (L3) ===");
        for a in &self.transfer_attachment {
            let _ = writeln!(
                &mut o,
                "  transfer[{}] -> frame_node={:?} frame_trace={:?} match={:?}",
                a.transfer_index, a.frame_node_index, a.trace_address_of_frame, a.match_kind
            );
        }
        let _ = writeln!(&mut o, "\n=== D. Causal graph edges (L3.5) ===");
        for e in &self.causal_edges {
            let _ = writeln!(
                &mut o,
                "  T{} -> T{}:\n{}",
                e.from_transfer_index, e.to_transfer_index, e.reason
            );
        }
        let _ = writeln!(&mut o, "\n=== E. Clusters (L4, undirected connected components) ===");
        for (ci, cl) in self.clusters.iter().enumerate() {
            let _ = writeln!(&mut o, "  cluster[{}]: transfer indices {:?}", ci, cl);
        }
        let _ = writeln!(
            &mut o,
            "\nClusters are unions of transfers linked by at least one causal edge (undirected)."
        );
        if !self.notes.is_empty() {
            let _ = writeln!(&mut o, "\n=== Notes / ambiguity ===");
            for n in &self.notes {
                let _ = writeln!(&mut o, "  - {}", n);
            }
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::MovementSource;
    use alloy_primitives::Address;

    fn addr(b: u8) -> Address {
        let mut raw = [0u8; 20];
        raw[19] = b;
        Address::from(raw)
    }

    fn xfer(
        id: u64,
        ex: u32,
        from: Address,
        to: Address,
        origin: Vec<u32>,
    ) -> Transfer {
        let depth = origin.len();
        Transfer {
            transfer_id: id,
            from,
            to,
            asset: AssetId::Erc20(addr(0x50)),
            amount: U256::from(1u8),
            execution_index: ex,
            call_depth: depth.min(u16::MAX as usize) as u16,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: depth as u32,
            execution_caller: Address::ZERO,
            origin_trace: origin,
            origin_uncertain: false,
        }
    }

    #[test]
    fn sibling_frames_connect_router_flow() {
        let a = addr(1);
        let pool = addr(0x99);
        let t0 = xfer(0, 0, pool, a, vec![0, 0]);
        let t1 = xfer(1, 1, a, pool, vec![0, 1]);
        let transfers = vec![t0, t1];
        let edges = build_causal_edges(&transfers);
        assert!(
            edges.iter().any(|e| e.from_transfer_index == 0 && e.to_transfer_index == 1),
            "expected causal edge across sibling frames: {:?}",
            edges
        );
    }

    #[test]
    fn prefix_chain_clusters() {
        let x = addr(3);
        let y = addr(4);
        let z = addr(5);
        let t0 = xfer(0, 0, x, y, vec![0]);
        let t1 = xfer(1, 1, y, z, vec![0, 1]);
        let transfers = vec![t0, t1];
        let e = build_causal_edges(&transfers);
        let c = clusters_from_causal_edges(2, &e);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0], vec![0, 1]);
    }
}
