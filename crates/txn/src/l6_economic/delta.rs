//! Exact transaction-local inventory deltas.

use alloy_primitives::{Address, I256, U256};

use crate::l1_evidence::EvidenceRef;
use crate::l2_ledger::tvfg::{AssetKind, EdgeId, LaneId, NodeId, TVFG};
use crate::l3_structure::ScopeId;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum InventoryDirection {
    Inflow,
    Outflow,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InventoryDelta {
    pub subject: Address,
    pub node_id: NodeId,
    pub scope_id: Option<ScopeId>,
    pub asset: LaneId,
    pub asset_kind: AssetKind,
    pub quantity: U256,
    pub signed_quantity: I256,
    pub direction: InventoryDirection,
    pub edge_ids: Vec<EdgeId>,
    pub evidence: Vec<EvidenceRef>,
}

pub trait InventoryDeltaExtractor {
    fn extract_inventory_deltas(&self, tvfg: &TVFG) -> Vec<InventoryDelta>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct TvfgInventoryDeltaExtractor;

impl InventoryDeltaExtractor for TvfgInventoryDeltaExtractor {
    fn extract_inventory_deltas(&self, tvfg: &TVFG) -> Vec<InventoryDelta> {
        extract_inventory_deltas(tvfg)
    }
}

#[must_use]
pub fn extract_inventory_deltas(tvfg: &TVFG) -> Vec<InventoryDelta> {
    let mut deltas = Vec::new();

    for node in tvfg.nodes.values() {
        if node.id == tvfg.mint_source || node.id == tvfg.burn_sink {
            continue;
        }

        for (asset, signed_quantity) in &node.delta {
            if *signed_quantity == I256::ZERO {
                continue;
            }

            let direction = if *signed_quantity > I256::ZERO {
                InventoryDirection::Inflow
            } else {
                InventoryDirection::Outflow
            };
            let edge_ids = edge_ids_for_node_asset(tvfg, node.id, asset);
            let evidence = edge_ids
                .iter()
                .map(|edge_id| EvidenceRef::Edge(*edge_id))
                .collect();
            let asset_kind = edge_ids
                .first()
                .and_then(|edge_id| tvfg.edges.get(*edge_id as usize))
                .map(|edge| edge.asset_kind)
                .unwrap_or(AssetKind::Erc20);

            deltas.push(InventoryDelta {
                subject: node.address,
                node_id: node.id,
                scope_id: None,
                asset: *asset,
                asset_kind,
                quantity: signed_quantity.unsigned_abs(),
                signed_quantity: *signed_quantity,
                direction,
                edge_ids,
                evidence,
            });
        }
    }

    deltas.sort_by_key(|delta| (delta.subject, delta.asset, delta.node_id));
    deltas
}

fn edge_ids_for_node_asset(tvfg: &TVFG, node_id: NodeId, asset: &LaneId) -> Vec<EdgeId> {
    let mut ids: Vec<_> = tvfg
        .edges
        .iter()
        .filter(|edge| edge.asset == *asset && (edge.from == node_id || edge.to == node_id))
        .map(|edge| edge.id)
        .collect();
    ids.sort_unstable();
    ids
}
