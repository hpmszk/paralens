//! Layer 6 — Strategy pipeline and actor attribution.
//!
//! Strategy is inferred by the Economic Strategy Engine (label-free); this module wires
//! flow + primitives + initiator into economic context, then runs actor attribution (labels).

use std::collections::{HashMap, HashSet};

use alloy_primitives::{Address, I256};

use crate::engine::{AssetId, FlowState, Primitive};

use super::actor::resolve_actor_type;
use super::economic::{build_economic_context, infer_strategy_from_economic};
use super::types::{
    AddressCategory, ActorType, CounterpartyInfo, SemanticClassification, TransactionRole,
};

/// Token deltas: per (address, asset) net. Grouped by address for downstream use.
pub fn token_deltas_by_address(
    flow: &FlowState,
) -> HashMap<Address, HashMap<AssetId, I256>> {
    let mut by_addr: HashMap<Address, HashMap<AssetId, I256>> = HashMap::new();
    for ((addr, asset), entry) in &flow.per_address_asset {
        if entry.net == I256::ZERO {
            continue;
        }
        by_addr
            .entry(*addr)
            .or_default()
            .insert(*asset, entry.net);
    }
    by_addr
}

/// Build counterparties and protocol_categories from flow addresses (excluding initiator) and
/// registry. Each non-initiator address gets role Infrastructure if it has no ActorType, else
/// Counterparty. **Label-based (6B only).**
pub fn build_counterparties(
    flow: &FlowState,
    initiator: Address,
    category_of: impl Fn(Address) -> AddressCategory,
) -> (Vec<CounterpartyInfo>, HashSet<AddressCategory>) {
    let mut addrs: HashSet<Address> = flow
        .per_address_asset
        .keys()
        .map(|(a, _)| *a)
        .collect();
    addrs.remove(&initiator);
    let mut counterparties: Vec<CounterpartyInfo> = addrs
        .into_iter()
        .map(|address| {
            let category = category_of(address);
            let role = if resolve_actor_type(category).is_some() {
                TransactionRole::Counterparty
            } else {
                TransactionRole::Infrastructure
            };
            CounterpartyInfo {
                address,
                category,
                role,
            }
        })
        .collect();
    counterparties.sort_by_key(|c| c.address.0);
    let protocol_categories = counterparties.iter().map(|c| c.category).collect();
    (counterparties, protocol_categories)
}

/// Full Layer 6 classification: **6A (label-free strategy) then 6B (label-based attribution).**
///
/// 1. Build EconomicContext from flow + primitives + initiator (no registry).
/// 2. Infer SemanticStrategy from economic context only.
/// 3. Build counterparties and initiator ActorType from registry (labels).
/// 4. Return combined SemanticClassification.
pub fn classify_semantic(
    flow: &FlowState,
    primitives: &[Primitive],
    initiator: Address,
    category_of: impl Fn(Address) -> AddressCategory,
) -> SemanticClassification {
    // 6A: Economic Strategy Engine (no labels)
    let economic_ctx = build_economic_context(flow, primitives, initiator);
    let semantic_strategy = infer_strategy_from_economic(&economic_ctx);
    let primitive = economic_ctx.primary_primitive;

    // 6B: Actor Attribution Engine (labels only for "who")
    let (counterparties, _) = build_counterparties(flow, initiator, &category_of);
    let initiator_category = category_of(initiator);
    let initiator_actor_type =
        resolve_actor_type(initiator_category).unwrap_or(ActorType::UnknownActor);

    SemanticClassification {
        primitive,
        initiator,
        initiator_actor_type,
        counterparties,
        semantic_strategy,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use alloy_primitives::{Address, I256, U256};

    use crate::engine::{AssetId, FlowEntry, FlowState, Primitive, PrimitiveKind};

    use super::*;

    #[test]
    fn spot_trade_requires_single_exchange_two_assets_no_mint_burn() {
        let initiator = Address::ZERO;
        let asset_a = AssetId::NativeEth;
        let asset_b = AssetId::Erc20(Address::from([1u8; 20]));
        let mut per_address_asset = HashMap::new();
        per_address_asset.insert(
            (initiator, asset_a),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(100),
                net: (-I256::from_raw(U256::from(100u128))),
            },
        );
        per_address_asset.insert(
            (initiator, asset_b),
            FlowEntry {
                gross_in: U256::from(50),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(50)),
            },
        );
        let flow = FlowState {
            per_address_asset,
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let primitives = vec![Primitive::new(
            PrimitiveKind::Exchange,
            vec![initiator],
            vec![asset_a, asset_b],
            vec![],
        )];
        let economic_ctx = build_economic_context(&flow, &primitives, initiator);
        assert_eq!(
            infer_strategy_from_economic(&economic_ctx),
            Some(crate::SemanticStrategy::SpotTrade)
        );
    }

    #[test]
    fn spot_trade_rejected_with_mint() {
        let initiator = Address::ZERO;
        let asset_a = AssetId::NativeEth;
        let asset_b = AssetId::Erc20(Address::from([1u8; 20]));
        let mut per_address_asset = HashMap::new();
        per_address_asset.insert(
            (initiator, asset_a),
            FlowEntry {
                gross_in: U256::ZERO,
                gross_out: U256::from(100),
                net: (-I256::from_raw(U256::from(100u128))),
            },
        );
        per_address_asset.insert(
            (initiator, asset_b),
            FlowEntry {
                gross_in: U256::from(50),
                gross_out: U256::ZERO,
                net: I256::from_raw(U256::from(50)),
            },
        );
        let flow = FlowState {
            per_address_asset,
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        };
        let mint_asset = AssetId::Erc20(Address::from([2u8; 20]));
        let primitives = vec![
            Primitive::new(
                PrimitiveKind::Exchange,
                vec![initiator],
                vec![asset_a, asset_b],
                vec![],
            ),
            Primitive::new(
                PrimitiveKind::Mint,
                vec![initiator],
                vec![mint_asset],
                vec![],
            ),
        ];
        let economic_ctx = build_economic_context(&flow, &primitives, initiator);
        assert_ne!(
            infer_strategy_from_economic(&economic_ctx),
            Some(crate::SemanticStrategy::SpotTrade)
        );
    }
}
