use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{Address, B256, I256, U256};
use paralens_txn::l1_evidence::OpaqueNonValueEvent;
use paralens_txn::l2_ledger::tvfg::{AssetKind, Edge, EdgeId, EdgeProvenance, Node, NodeId, TVFG};
use paralens_txn::l3_structure::{
    AttributionContext, AuthorityStatus, FlowScope, L3StructuralQuality, L3Structure, ScopeKind,
    ScopeStatus, ScopeTree, StructuralInvariant, StructuralPrimitive, StructuralPrimitiveKind,
};
use paralens_txn::l4_meaning::{build_l4_meaning, build_l4_meaning_with_options, L4BuildOptions};
use paralens_txn::reconstruction::attribution::{AttributedLog, ExecutionFrame};
use paralens_txn::reconstruction::{AssetId, MovementSource};
use paralens_txn::registry::{RegistryEvidenceRef, RegistryResolver};

pub fn addr(last: u8) -> Address {
    let mut bytes = [0u8; 20];
    bytes[19] = last;
    Address::from(bytes)
}

pub fn lane(last: u8) -> B256 {
    B256::repeat_byte(last)
}

#[derive(Clone, Copy)]
pub struct EdgeSpec {
    pub from: NodeId,
    pub to: NodeId,
    pub asset: B256,
    pub amount: u64,
    pub origin_uncertain: bool,
}

pub fn edge_spec(from: NodeId, to: NodeId, asset: B256, amount: u64) -> EdgeSpec {
    EdgeSpec {
        from,
        to,
        asset,
        amount,
        origin_uncertain: false,
    }
}

pub fn uncertain_edge_spec(from: NodeId, to: NodeId, asset: B256, amount: u64) -> EdgeSpec {
    EdgeSpec {
        from,
        to,
        asset,
        amount,
        origin_uncertain: true,
    }
}

pub fn tvfg(specs: &[EdgeSpec]) -> TVFG {
    let mint_source = 0;
    let burn_sink = 999;
    let mut nodes: BTreeMap<NodeId, Node> = BTreeMap::new();
    for node_id in [mint_source, burn_sink] {
        nodes.insert(node_id, empty_node(node_id));
    }

    for spec in specs {
        nodes
            .entry(spec.from)
            .or_insert_with(|| empty_node(spec.from));
        nodes.entry(spec.to).or_insert_with(|| empty_node(spec.to));
    }

    let mut edges = Vec::new();
    for (index, spec) in specs.iter().enumerate() {
        let edge_id = index as EdgeId;
        let amount = U256::from(spec.amount);
        let signed = I256::try_from(amount).expect("test amount fits i256");
        let edge = Edge {
            id: edge_id,
            from: spec.from,
            to: spec.to,
            asset: spec.asset,
            asset_kind: AssetKind::Erc20,
            amount,
            mint: false,
            burn: false,
            provenance: EdgeProvenance {
                movement_id: edge_id as u64,
                source: MovementSource::Trace,
                frame_index: Some(0),
                log_index: Some(edge_id),
                trace_address: vec![0],
                execution_index: edge_id,
                call_depth: 1,
                origin_uncertain: spec.origin_uncertain,
                emitter: None,
                storage_host: None,
                call_sighash: None,
                trace_raw_index: Some(edge_id),
                host_trace_depth: 1,
                execution_caller: addr(spec.from as u8),
            },
        };
        nodes
            .get_mut(&spec.from)
            .expect("from node exists")
            .outbound
            .insert(edge_id);
        nodes
            .get_mut(&spec.to)
            .expect("to node exists")
            .inbound
            .insert(edge_id);
        adjust_delta(
            nodes.get_mut(&spec.from).expect("from node exists"),
            spec.asset,
            -signed,
        );
        adjust_delta(
            nodes.get_mut(&spec.to).expect("to node exists"),
            spec.asset,
            signed,
        );
        edges.push(edge);
    }

    let by_address = nodes
        .iter()
        .map(|(node_id, node)| (node.address, *node_id))
        .collect();
    let by_movement = edges
        .iter()
        .map(|edge| (edge.provenance.movement_id, edge.id))
        .collect();

    TVFG {
        nodes,
        edges,
        by_address,
        by_movement,
        mint_source,
        burn_sink,
        total_minted: BTreeMap::new(),
        total_burned: BTreeMap::new(),
        builder_version: 1,
    }
}

pub fn l3(tvfg: &TVFG, primitives: Vec<StructuralPrimitive>) -> L3Structure {
    let edge_ids: BTreeSet<EdgeId> = tvfg.edges.iter().map(|edge| edge.id).collect();
    let edge_to_leaf = edge_ids.iter().map(|edge_id| (*edge_id, 0)).collect();
    let scope = FlowScope {
        id: 0,
        kind: ScopeKind::WholeTransaction,
        parent: None,
        children: Vec::new(),
        frame_indices: BTreeSet::from([0]),
        edge_ids,
        log_indices: tvfg
            .edges
            .iter()
            .filter_map(|edge| edge.provenance.log_index)
            .collect(),
        actor_candidates: tvfg
            .nodes
            .values()
            .filter(|node| node.id != tvfg.mint_source && node.id != tvfg.burn_sink)
            .map(|node| node.address)
            .collect(),
        operator_candidates: Vec::new(),
        status: ScopeStatus::Established,
        evidence: Vec::new(),
    };
    L3Structure {
        attribution: AttributionContext {
            tx_signer: addr(0x90),
            tx_to: Some(addr(0x91)),
            gas_payer: addr(0x90),
            account_sender: None,
            operator: None,
            paymaster: None,
            authority_subject: Some(addr(0x90)),
            authority_status: AuthorityStatus::TxSignerOnly,
            beneficiary_candidates: Vec::new(),
            operating_subject: None,
            tx_to_is_infrastructure: false,
            unsupported_reasons: Vec::new(),
        },
        scopes: ScopeTree {
            scopes: BTreeMap::from([(0, scope)]),
            root: 0,
            edge_to_leaf,
        },
        primitives,
        non_value_events: Vec::<OpaqueNonValueEvent>::new(),
        quality: L3StructuralQuality {
            origin_uncertainty_present: tvfg
                .edges
                .iter()
                .any(|edge| edge.provenance.origin_uncertain),
            structural_coverage_numerator: tvfg.edges.len(),
            structural_coverage_denominator: tvfg.edges.len(),
            unsupported_reasons: BTreeSet::new(),
        },
    }
}

pub fn primitive(
    id: u32,
    kind: StructuralPrimitiveKind,
    actor: Option<Address>,
    ordered_edges: Vec<EdgeId>,
    tvfg: &TVFG,
) -> StructuralPrimitive {
    let edge_ids: BTreeSet<EdgeId> = ordered_edges.iter().copied().collect();
    let mut participant_nodes = BTreeSet::new();
    let mut lanes = BTreeSet::new();
    for edge_id in &ordered_edges {
        let edge = &tvfg.edges[*edge_id as usize];
        participant_nodes.insert(edge.from);
        participant_nodes.insert(edge.to);
        lanes.insert(edge.asset);
    }
    let net_deltas = net_deltas(&ordered_edges, &participant_nodes, tvfg);
    StructuralPrimitive {
        id,
        kind,
        scope_id: 0,
        actor,
        participant_nodes,
        lanes,
        edge_ids,
        ordered_edges,
        net_deltas,
        invariants: vec![
            StructuralInvariant::EdgeClosed,
            StructuralInvariant::OrderedByExecutionIndex,
            StructuralInvariant::NoMintOrBurn,
        ],
        evidence: Vec::new(),
        refusal_reasons: Vec::new(),
        residual_reasons: Vec::new(),
    }
}

pub fn build(tvfg: &TVFG, structure: &L3Structure) -> paralens_txn::l4_meaning::L4Meaning {
    build_l4_meaning(tvfg, structure, &NoopResolver, 1, 100)
}

pub fn build_reverted(tvfg: &TVFG, structure: &L3Structure) -> paralens_txn::l4_meaning::L4Meaning {
    build_l4_meaning_with_options(
        tvfg,
        structure,
        &NoopResolver,
        1,
        100,
        &L4BuildOptions {
            registry_snapshot_id: "test".to_string(),
            tx_reverted: true,
        },
    )
}

fn empty_node(id: NodeId) -> Node {
    Node {
        id,
        address: addr(id as u8),
        delta: BTreeMap::new(),
        flow_stats: BTreeMap::new(),
        outbound: BTreeSet::new(),
        inbound: BTreeSet::new(),
    }
}

fn adjust_delta(node: &mut Node, lane: B256, delta: I256) {
    let current = node.delta.get(&lane).copied().unwrap_or(I256::ZERO);
    node.delta.insert(lane, current + delta);
}

fn net_deltas(
    ordered_edges: &[EdgeId],
    participants: &BTreeSet<NodeId>,
    tvfg: &TVFG,
) -> BTreeMap<NodeId, BTreeMap<B256, I256>> {
    let mut deltas: BTreeMap<NodeId, BTreeMap<B256, I256>> = BTreeMap::new();
    for participant in participants {
        deltas.insert(*participant, BTreeMap::new());
    }
    for edge_id in ordered_edges {
        let edge = &tvfg.edges[*edge_id as usize];
        let signed = I256::try_from(edge.amount).expect("test amount fits i256");
        if participants.contains(&edge.from) {
            let lanes = deltas.get_mut(&edge.from).expect("participant exists");
            let current = lanes.get(&edge.asset).copied().unwrap_or(I256::ZERO);
            lanes.insert(edge.asset, current - signed);
        }
        if participants.contains(&edge.to) {
            let lanes = deltas.get_mut(&edge.to).expect("participant exists");
            let current = lanes.get(&edge.asset).copied().unwrap_or(I256::ZERO);
            lanes.insert(edge.asset, current + signed);
        }
    }
    deltas
}

pub struct NoopResolver;

impl RegistryResolver for NoopResolver {
    fn resolve_contract(
        &self,
        _chain_id: u64,
        _address: Address,
        _at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        Vec::new()
    }

    fn resolve_event(
        &self,
        _chain_id: u64,
        _log: &AttributedLog,
        _at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        Vec::new()
    }

    fn resolve_selector(
        &self,
        _chain_id: u64,
        _frame: &ExecutionFrame,
        _at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        Vec::new()
    }

    fn resolve_asset(
        &self,
        _chain_id: u64,
        _asset_id: AssetId,
        _at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        Vec::new()
    }

    fn resolve_factory_child(
        &self,
        _chain_id: u64,
        _parent: Address,
        _child: Address,
        _codehash: Option<B256>,
        _at_block: u64,
    ) -> Vec<RegistryEvidenceRef> {
        Vec::new()
    }
}
