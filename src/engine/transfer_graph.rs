//! Transfer graph: build a graph from transfers and partition into connected components.
//! Used so primitives can be formed per connected subgraph (issue #31) instead of only by net/gross.

use std::collections::HashSet;

use ahash::AHashMap;

use alloy_primitives::Address;

use crate::engine::transfers::Transfer;

/// Graph view of transfers: nodes are addresses, edges reference transfer indices.
#[derive(Clone, Debug)]
pub struct TransferGraph<'a> {
    /// All transfers in order (borrowed; must outlive this graph).
    pub transfers: &'a [Transfer],
    /// Edges (transfer index, from, to). Duplicated for from and to as node endpoints.
    edges: Vec<(usize, Address, Address)>,
}

/// Compact execution graph summary used by semantic classification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecutionGraphMetadata {
    pub component_count: usize,
    pub largest_component_size: usize,
    pub has_cycle: bool,
    pub relay_like_addresses: Vec<Address>,
}

impl<'a> TransferGraph<'a> {
    /// Build graph from transfers. Nodes = addresses that appear as from or to.
    pub fn build_from_transfers(transfers: &'a [Transfer]) -> Self {
        let edges: Vec<(usize, Address, Address)> = transfers
            .iter()
            .enumerate()
            .map(|(ix, t)| (ix, t.from, t.to))
            .collect();
        TransferGraph { transfers, edges }
    }

    /// Partition transfer indices into connected components. Two transfers are in the same
    /// component if they share at least one address (as from or to). Uses union-find.
    pub fn connected_components(&self) -> Vec<Vec<usize>> {
        let n = self.transfers.len();
        if n == 0 {
            return vec![];
        }
        let mut parent: Vec<usize> = (0..n).collect();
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

        // Map each address to list of transfer indices touching it.
        let mut addr_to_ix: AHashMap<Address, Vec<usize>> = AHashMap::new();
        for (ix, from, to) in &self.edges {
            addr_to_ix.entry(*from).or_default().push(*ix);
            addr_to_ix.entry(*to).or_default().push(*ix);
        }
        for indices in addr_to_ix.values() {
            for w in indices.windows(2) {
                union(&mut parent, w[0], w[1]);
            }
        }

        let mut root_to_component: AHashMap<usize, Vec<usize>> = AHashMap::new();
        for ix in 0..n {
            let r = find(&mut parent, ix);
            root_to_component.entry(r).or_default().push(ix);
        }
        let mut out: Vec<Vec<usize>> = root_to_component.into_values().collect();
        out.sort_by_key(|c| std::cmp::Reverse(c.len()));
        out
    }

    /// Set of addresses that appear in the given transfer indices.
    pub fn addresses_in_component(&self, transfer_indices: &[usize]) -> HashSet<Address> {
        let mut addrs = HashSet::new();
        for &ix in transfer_indices {
            if let Some(t) = self.transfers.get(ix) {
                addrs.insert(t.from);
                addrs.insert(t.to);
            }
        }
        addrs
    }

    /// Build execution graph metadata from transfer topology only.
    pub fn metadata(&self) -> ExecutionGraphMetadata {
        let components = self.connected_components();
        let component_count = components.len();
        let largest_component_size = components.iter().map(Vec::len).max().unwrap_or(0);

        let has_cycle = components.iter().any(|indices| {
            let addrs = self.addresses_in_component(indices);
            !addrs.is_empty() && indices.len() >= addrs.len()
        });

        let mut in_deg: AHashMap<Address, usize> = AHashMap::new();
        let mut out_deg: AHashMap<Address, usize> = AHashMap::new();
        for (_, from, to) in &self.edges {
            *out_deg.entry(*from).or_insert(0) += 1;
            *in_deg.entry(*to).or_insert(0) += 1;
        }
        let mut relay_like_addresses: Vec<Address> = in_deg
            .iter()
            .filter_map(|(addr, in_count)| {
                let out_count = out_deg.get(addr).copied().unwrap_or(0);
                if *in_count > 0 && out_count > 0 {
                    Some(*addr)
                } else {
                    None
                }
            })
            .collect();
        relay_like_addresses.sort_by_key(|a| a.0);

        ExecutionGraphMetadata {
            component_count,
            largest_component_size,
            has_cycle,
            relay_like_addresses,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::hash::movement_id_synthetic;
    use crate::engine::reconstruction::AssetId;
    use crate::engine::MovementSource;
    use alloy_primitives::{B256, U256};

    fn addr(id: u8) -> Address {
        let mut b = [0u8; 20];
        b[19] = id;
        Address::from(b)
    }

    fn transfer(ix: u32, from: Address, to: Address, asset: AssetId, amount: u128) -> Transfer {
        let h = B256::from([0u8; 32]);
        Transfer {
            transfer_id: movement_id_synthetic(&h.0, ix),
            from,
            to,
            asset,
            amount: U256::from(amount),
            execution_index: ix,
            call_depth: 0,
            log_index: None,
            trace_raw_index: None,
            movement_source: MovementSource::Trace,
            host_trace_depth: 0,
                execution_caller: alloy_primitives::Address::ZERO,
                origin_trace: vec![],
                origin_uncertain: false,
        }
    }

    #[test]
    fn connected_components_two_disjoint_chains() {
        let a = addr(1);
        let b = addr(2);
        let c = addr(3);
        let d = addr(4);
        let e = addr(5);
        let f = addr(6);
        let token = addr(0xaa);
        let transfers = vec![
            transfer(0, a, b, AssetId::Erc20(token), 100),
            transfer(1, b, c, AssetId::Erc20(token), 100),
            transfer(2, d, e, AssetId::Erc20(token), 200),
            transfer(3, e, f, AssetId::Erc20(token), 200),
        ];
        let graph = TransferGraph::build_from_transfers(&transfers);
        let components = graph.connected_components();
        assert_eq!(
            components.len(),
            2,
            "Two disjoint address chains => two components"
        );
        assert!(components.iter().all(|c| c.len() == 2));
    }
}
