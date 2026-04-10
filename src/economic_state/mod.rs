use ahash::AHashMap;
use alloy_primitives::{Address, I256, U256};
use std::collections::HashSet;

use crate::engine::{AssetId, FlowState, Primitive, PrimitiveKind};

pub mod derive;

#[derive(Clone, Debug, PartialEq)]
pub struct ActorAttribution {
    pub primary: Address,
    pub alternatives: Vec<(Address, f64)>,
    pub confidence: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NetDeltaVector {
    pub by_asset: AHashMap<AssetId, I256>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EconomicClosure {
    pub has_positive: bool,
    pub has_negative: bool,
    pub positive_asset_count: usize,
    pub negative_asset_count: usize,
    pub exchange_count: usize,
    pub has_mint: bool,
    pub has_burn: bool,
    pub burn_from_initiator: bool,
    pub burn_from_non_initiator: bool,
    pub liquidation_asset_linked_to_actor: bool,
    pub non_initiator_burn_asset_used_in_exchange: bool,
    pub has_three_asset_exchange: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EconomicEvidence {
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EconomicState {
    pub actor: ActorAttribution,
    pub net_deltas: NetDeltaVector,
    pub closure: EconomicClosure,
    pub evidence: EconomicEvidence,
}

pub fn build_economic_state(
    flow: &FlowState,
    primitives: &[Primitive],
    initiator: Address,
    user_boundary: Address,
    user_boundary_confidence: f64,
) -> EconomicState {
    let actor = if user_boundary.is_zero() {
        initiator
    } else {
        user_boundary
    };
    let mut by_asset: AHashMap<AssetId, I256> = AHashMap::new();
    let mut reasons = Vec::new();
    for ((addr, asset), entry) in &flow.per_address_asset {
        if *addr != actor || entry.net == I256::ZERO {
            continue;
        }
        by_asset.insert(*asset, entry.net);
    }
    if by_asset.is_empty() {
        reasons.push("empty_actor_net_deltas".to_string());
    }

    let mut has_positive = false;
    let mut has_negative = false;
    let mut positive_asset_count = 0usize;
    let mut negative_asset_count = 0usize;
    for v in by_asset.values() {
        if *v > I256::ZERO {
            has_positive = true;
            positive_asset_count += 1;
        } else if *v < I256::ZERO {
            has_negative = true;
            negative_asset_count += 1;
        }
    }

    let exchange_count = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .count();
    let has_mint = primitives.iter().any(|p| p.kind == PrimitiveKind::Mint);
    let has_burn = primitives.iter().any(|p| p.kind == PrimitiveKind::Burn);
    let exchange_assets: HashSet<AssetId> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .flat_map(|p| p.involved_assets.iter().copied())
        .collect();
    let has_three_asset_exchange = primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::Exchange && p.involved_assets.len() >= 3);
    let actor_assets: HashSet<AssetId> = by_asset.keys().copied().collect();
    let mut burn_from_initiator = false;
    let mut burn_from_non_initiator = false;
    let mut non_initiator_burn_assets: HashSet<AssetId> = HashSet::new();
    for p in primitives.iter().filter(|p| p.kind == PrimitiveKind::Burn) {
        if p.involved_addresses.contains(&actor) {
            burn_from_initiator = true;
        }
        if p.involved_addresses
            .iter()
            .any(|a| *a != actor && *a != Address::ZERO)
        {
            burn_from_non_initiator = true;
            non_initiator_burn_assets.extend(p.involved_assets.iter().copied());
        }
    }
    let liquidation_asset_linked_to_actor =
        !non_initiator_burn_assets.is_disjoint(&actor_assets);
    let non_initiator_burn_asset_used_in_exchange =
        !non_initiator_burn_assets.is_disjoint(&exchange_assets);

    // Baseline migration telemetry for state confidence.
    let volume = by_asset
        .values()
        .fold(U256::ZERO, |acc, d| acc.saturating_add(d.unsigned_abs()));
    if volume <= U256::from(1_000u64) {
        reasons.push("low_actor_volume".to_string());
    }
    let mut confidence = user_boundary_confidence;
    if volume <= U256::from(1_000u64) {
        confidence = (confidence - 0.15).max(0.1);
    }
    if !has_positive && !has_negative {
        confidence = 0.1;
    }

    EconomicState {
        actor: ActorAttribution {
            primary: actor,
            alternatives: Vec::new(),
            confidence,
        },
        net_deltas: NetDeltaVector { by_asset },
        closure: EconomicClosure {
            has_positive,
            has_negative,
            positive_asset_count,
            negative_asset_count,
            exchange_count,
            has_mint,
            has_burn,
            burn_from_initiator,
            burn_from_non_initiator,
            liquidation_asset_linked_to_actor,
            non_initiator_burn_asset_used_in_exchange,
            has_three_asset_exchange,
        },
        evidence: EconomicEvidence { reasons },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::FlowEntry;

    fn addr(id: u8) -> Address {
        let mut b = [0u8; 20];
        b[19] = id;
        Address::from(b)
    }

    #[test]
    fn build_state_from_user_boundary_actor() {
        let actor = addr(1);
        let pool = addr(2);
        let usdc = AssetId::Erc20(addr(3));
        let mut per = AHashMap::new();
        per.insert(
            (actor, AssetId::NativeEth),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(100u64),
                net: -I256::from_raw(U256::from(100u64)),
            },
        );
        per.insert(
            (actor, usdc),
            FlowEntry {
                gross_in: U256::from(200u64),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(200u64)),
            },
        );
        per.insert(
            (pool, AssetId::NativeEth),
            FlowEntry {
                gross_in: U256::from(100u64),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(100u64)),
            },
        );
        let flow = FlowState {
            per_address_asset: per,
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let state = build_economic_state(&flow, &[], actor, actor, 0.9);
        assert_eq!(state.actor.primary, actor);
        assert!(state.closure.has_positive);
        assert!(state.closure.has_negative);
    }
}
