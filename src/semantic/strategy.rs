//! Layer 6A — Strategy pipeline (flow + primitives + initiator only; no registry).

use std::collections::{HashMap, HashSet};

use alloy_primitives::{Address, I256, U256};

use crate::engine::{AssetId, FlowState, Primitive, PrimitiveKind, Transfer};

use super::economic::{build_economic_context, infer_strategy_from_economic};
use super::narrative::build_economic_narrative;
use super::summary::build_economic_summary;
use super::types::SemanticClassification;

/// Address with the largest total absolute net flow (by asset), excluding addresses that are
/// the subject of an Exchange primitive (pools). Used as strategy subject when tx.from has
/// no flow (relay/aggregator txs).
fn flow_actor(flow: &FlowState, primitives: &[Primitive]) -> Option<Address> {
    let exchange_addrs: HashSet<Address> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .flat_map(|p| p.involved_addresses.iter().copied())
        .collect();
    let mut by_addr: HashMap<Address, U256> = HashMap::new();
    for ((addr, _asset), entry) in &flow.per_address_asset {
        if *addr == Address::ZERO || exchange_addrs.contains(addr) {
            continue;
        }
        let abs = entry.net.unsigned_abs();
        *by_addr.entry(*addr).or_insert(U256::ZERO) += abs;
    }
    by_addr.into_iter().max_by_key(|(_, sum)| *sum).map(|(a, _)| a)
}

/// Find the economic conductor: the address that actively intermediates the most assets.
/// Measured by the number of assets where the address has both gross_in > 0 AND gross_out > 0
/// (bidirectional flow). Ties are broken by total gross volume. Excludes Address::ZERO.
/// Used when tx.from is a passive recipient (e.g. MEV bot kickback to EOA).
fn find_conductor(flow: &FlowState) -> Option<Address> {
    let mut scores: HashMap<Address, (usize, U256)> = HashMap::new();
    for ((addr, _), entry) in &flow.per_address_asset {
        if *addr == Address::ZERO {
            continue;
        }
        let e = scores.entry(*addr).or_insert((0, U256::ZERO));
        if entry.gross_in > U256::ZERO && entry.gross_out > U256::ZERO {
            e.0 += 1;
        }
        e.1 += entry.gross_in + entry.gross_out;
    }
    scores
        .into_iter()
        .filter(|(_, (bidir, _))| *bidir > 0)
        .max_by_key(|(_, (bidir, gross))| (*bidir, *gross))
        .map(|(addr, _)| addr)
}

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

/// Layer 6A classification: infer strategy from flow + primitives + initiator (no registry).
/// When `transfers` is provided, supply_changes in the economic summary are computed from Mint/Burn amounts.
/// Strategy, summary, and narrative use the effective economic actor (tx.from if they have flow, else flow_actor).
pub fn classify_semantic(
    flow: &FlowState,
    primitives: &[Primitive],
    initiator: Address,
    transfers: Option<&[Transfer]>,
) -> SemanticClassification {
    let by_addr = token_deltas_by_address(flow);
    let tx_from_has_outflow = flow
        .per_address_asset
        .iter()
        .any(|((a, _), e)| *a == initiator && e.gross_out > U256::ZERO);
    let effective_initiator = if tx_from_has_outflow {
        initiator
    } else if by_addr.contains_key(&initiator) {
        find_conductor(flow).unwrap_or(initiator)
    } else {
        flow_actor(flow, primitives).unwrap_or(initiator)
    };
    let economic_ctx = build_economic_context(flow, primitives, effective_initiator);
    let semantic_strategy = infer_strategy_from_economic(&economic_ctx);
    let primitive = economic_ctx.primary_primitive;

    let mut counterparty_addresses: Vec<Address> = flow
        .per_address_asset
        .keys()
        .map(|(a, _)| *a)
        .collect::<HashSet<_>>()
        .into_iter()
        .filter(|a| *a != initiator)
        .collect();
    counterparty_addresses.sort_by_key(|a| a.0);

    let economic_summary = build_economic_summary(flow, &economic_ctx, semantic_strategy, transfers);
    let economic_narrative = build_economic_narrative(flow, &economic_ctx, primitives, transfers);

    SemanticClassification {
        primitive,
        initiator,
        semantic_strategy,
        counterparty_addresses,
        economic_summary,
        economic_narrative,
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
        let initiator = Address::from([9u8; 20]);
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
        let initiator = Address::from([9u8; 20]);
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
