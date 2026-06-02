//! Structural economic summaries derived from TVFG routes.

use std::collections::{BTreeMap, BTreeSet};

use alloy_primitives::{I256, U256};

use crate::l2_ledger::tvfg::{EdgeId, LaneId, NodeId, TVFG};
use crate::l3_structure::StructuralPrimitive;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EconomicLeg {
    pub edge_in: EdgeId,
    pub edge_out: EdgeId,
    pub venue: NodeId,
    pub input_lane: LaneId,
    pub output_lane: LaneId,
    pub input_amount: U256,
    pub output_amount: U256,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EconomicSheet {
    pub legs: Vec<EconomicLeg>,
    pub venues: BTreeSet<NodeId>,
}

#[must_use]
pub fn actor_node_for_primitive(
    tvfg: &TVFG,
    primitive: &StructuralPrimitive,
) -> Option<NodeId> {
    primitive
        .actor
        .and_then(|actor| tvfg.by_address.get(&actor).copied())
}

#[must_use]
pub fn non_actor_venues(sheet: &EconomicSheet, actor_node: Option<NodeId>) -> BTreeSet<NodeId> {
    sheet
        .venues
        .iter()
        .filter(|venue| Some(**venue) != actor_node)
        .copied()
        .collect()
}

#[must_use]
pub fn economic_sheet_for_route(
    tvfg: &TVFG,
    primitive: &StructuralPrimitive,
) -> Option<EconomicSheet> {
    let mut legs = Vec::new();
    for pair in primitive.ordered_edges.windows(2) {
        let first = tvfg.edges.get(pair[0] as usize)?;
        let second = tvfg.edges.get(pair[1] as usize)?;
        let venue = if first.to == second.from {
            first.to
        } else if first.from == second.to {
            first.from
        } else {
            continue;
        };
        if first.asset == second.asset {
            continue;
        }
        legs.push(EconomicLeg {
            edge_in: pair[0],
            edge_out: pair[1],
            venue,
            input_lane: first.asset,
            output_lane: second.asset,
            input_amount: first.amount,
            output_amount: second.amount,
        });
    }
    if legs.is_empty() {
        return None;
    }
    let venues = legs.iter().map(|leg| leg.venue).collect();
    Some(EconomicSheet { legs, venues })
}

/// True when a transaction route crosses at least two distinct non-actor venues and
/// exhibits a round-trip or actor-profit convergence signal (not a plain multi-hop swap).
#[must_use]
pub fn has_multi_venue_price_convergence(tvfg: &TVFG, primitive: &StructuralPrimitive) -> bool {
    let Some(sheet) = economic_sheet_for_route(tvfg, primitive) else {
        return false;
    };
    let actor_node = actor_node_for_primitive(tvfg, primitive);
    if non_actor_venues(&sheet, actor_node).len() < 2 {
        return false;
    }
    has_price_convergence_signal(tvfg, primitive, &sheet, actor_node)
}

fn has_price_convergence_signal(
    tvfg: &TVFG,
    primitive: &StructuralPrimitive,
    sheet: &EconomicSheet,
    actor_node: Option<NodeId>,
) -> bool {
    let Some(first_edge_id) = primitive.ordered_edges.first() else {
        return false;
    };
    let Some(last_edge_id) = primitive.ordered_edges.last() else {
        return false;
    };
    let first_lane = tvfg.edges[*first_edge_id as usize].asset;
    let last_lane = tvfg.edges[*last_edge_id as usize].asset;

    if first_lane == last_lane {
        return actor_has_profit_on_route_lanes(primitive, actor_node, &[first_lane])
            || non_actor_venues(sheet, actor_node).len() >= 2;
    }

    same_lane_from_multiple_non_actor_venues(sheet, actor_node)
}

fn actor_has_profit_on_route_lanes(
    primitive: &StructuralPrimitive,
    actor_node: Option<NodeId>,
    lanes: &[LaneId],
) -> bool {
    let Some(actor_node) = actor_node else {
        return false;
    };
    let Some(deltas) = primitive.net_deltas.get(&actor_node) else {
        return false;
    };
    lanes.iter().any(|lane| {
        deltas
            .get(lane)
            .copied()
            .unwrap_or(I256::ZERO)
            .is_positive()
    })
}

fn same_lane_from_multiple_non_actor_venues(
    sheet: &EconomicSheet,
    actor_node: Option<NodeId>,
) -> bool {
    let mut output_venues: BTreeMap<LaneId, BTreeSet<NodeId>> = BTreeMap::new();
    let mut input_venues: BTreeMap<LaneId, BTreeSet<NodeId>> = BTreeMap::new();
    for leg in &sheet.legs {
        if Some(leg.venue) != actor_node {
            output_venues
                .entry(leg.output_lane)
                .or_default()
                .insert(leg.venue);
            input_venues
                .entry(leg.input_lane)
                .or_default()
                .insert(leg.venue);
        }
    }
    output_venues
        .values()
        .chain(input_venues.values())
        .any(|venues| venues.len() >= 2)
}
