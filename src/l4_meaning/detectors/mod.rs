//! Structural L4 motif detectors.

pub mod closed_value_flow;
pub mod cyclic_arbitrage;
pub mod cyclic_exchange;
pub mod identity_wrap;
pub mod linear_transfer;
pub mod route;
pub mod structural_exchange;
pub mod structural_multi_hop;
pub mod structural_round_trip;
pub mod structural_split_exchange;
pub mod tax_extraction;
pub mod transaction_reverted;

pub use closed_value_flow::ClosedValueFlowDetector;
pub use cyclic_arbitrage::CyclicArbitrageDetector;
pub use cyclic_exchange::CyclicExchangeDetector;
pub use identity_wrap::IdentityWrapDetector;
pub use linear_transfer::LinearTransferDetector;
pub use route::TransactionRouteDetector;
pub use structural_exchange::StructuralExchangeDetector;
pub use structural_multi_hop::StructuralMultiHopExchangeDetector;
pub use structural_round_trip::StructuralRoundTripDetector;
pub use structural_split_exchange::StructuralSplitExchangeDetector;
pub use tax_extraction::TaxExtractionDetector;
pub use transaction_reverted::TransactionRevertedDetector;

use std::collections::BTreeSet;

use alloy_primitives::Address;

use crate::l2_ledger::tvfg::{EdgeId, LaneId, NodeId, TVFG};
use crate::l3_structure::{StructuralPrimitive, StructuralPrimitiveKind};

fn primitives_in_scope<'a>(
    primitives: &'a [StructuralPrimitive],
    scope_id: u32,
    kind: StructuralPrimitiveKind,
) -> impl Iterator<Item = &'a StructuralPrimitive> {
    primitives
        .iter()
        .filter(move |primitive| primitive.scope_id == scope_id && primitive.kind == kind)
}

fn addresses_for_nodes(tvfg: &TVFG, nodes: &BTreeSet<NodeId>) -> Vec<Address> {
    nodes
        .iter()
        .filter_map(|node_id| tvfg.nodes.get(node_id).map(|node| node.address))
        .collect()
}

fn counterparties_for_primitive(tvfg: &TVFG, primitive: &StructuralPrimitive) -> Vec<Address> {
    let actor_node = primitive
        .actor
        .and_then(|actor| tvfg.by_address.get(&actor).copied());
    primitive
        .participant_nodes
        .iter()
        .filter(|node_id| Some(**node_id) != actor_node)
        .filter_map(|node_id| tvfg.nodes.get(node_id).map(|node| node.address))
        .collect()
}

fn classify_actor_edges(
    tvfg: &TVFG,
    primitive: &StructuralPrimitive,
) -> (Vec<EdgeId>, Vec<EdgeId>) {
    let Some(actor) = primitive.actor else {
        return (Vec::new(), primitive.ordered_edges.clone());
    };
    let Some(actor_node) = tvfg.by_address.get(&actor).copied() else {
        return (Vec::new(), primitive.ordered_edges.clone());
    };

    let mut input_edges = Vec::new();
    let mut output_edges = Vec::new();
    for edge_id in &primitive.ordered_edges {
        let Some(edge) = tvfg.edges.get(*edge_id as usize) else {
            continue;
        };
        if edge.from == actor_node {
            input_edges.push(*edge_id);
        } else if edge.to == actor_node {
            output_edges.push(*edge_id);
        }
    }
    (input_edges, output_edges)
}

fn actor_lane_signature(
    tvfg: &TVFG,
    primitive: &StructuralPrimitive,
) -> Option<(Address, LaneId, LaneId)> {
    let actor = primitive.actor?;
    let actor_node = tvfg.by_address.get(&actor).copied()?;
    let deltas = primitive.net_deltas.get(&actor_node)?;
    let input_lane = deltas
        .iter()
        .find_map(|(lane, delta)| delta.is_negative().then_some(*lane))?;
    let output_lane = deltas
        .iter()
        .find_map(|(lane, delta)| delta.is_positive().then_some(*lane))?;
    Some((actor, input_lane, output_lane))
}

fn disjoint_counterparties(tvfg: &TVFG, legs: &[&StructuralPrimitive]) -> bool {
    let mut seen = BTreeSet::new();
    for leg in legs {
        let actor_node = leg
            .actor
            .and_then(|actor| tvfg.by_address.get(&actor).copied());
        for node_id in &leg.participant_nodes {
            if Some(*node_id) == actor_node {
                continue;
            }
            if !seen.insert(*node_id) {
                return false;
            }
        }
    }
    true
}
