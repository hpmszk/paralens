//! Structural economic summaries derived from TVFG routes.

use std::collections::BTreeSet;

use alloy_primitives::U256;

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

#[must_use]
pub fn has_multi_venue_price_convergence(tvfg: &TVFG, primitive: &StructuralPrimitive) -> bool {
    economic_sheet_for_route(tvfg, primitive).is_some_and(|sheet| sheet.venues.len() >= 2)
}
