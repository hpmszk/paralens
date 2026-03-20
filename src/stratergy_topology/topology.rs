//! Layer 5 — Topology classification from primitives and flow deltas.
//! Structural graph shape only; does not encode profit or supply.

use std::collections::HashSet;

use alloy_primitives::I256;

use crate::engine::{AssetId, FlowState, Primitive, PrimitiveKind};

use super::classification::{StrategyContext, TopologyKind};

fn has_exchange(primitives: &[Primitive]) -> bool {
    primitives.iter().any(|p| p.kind == PrimitiveKind::Exchange)
}

fn exchange_count(primitives: &[Primitive]) -> usize {
    primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .count()
}

/// Two pool-style Exchange primitives on the same two-asset pair (e.g. two Uniswap legs of one
/// 1inch route) are one economic swap path, not two independent “venues”.
fn twin_same_pair_exchanges(primitives: &[Primitive]) -> bool {
    let ex: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Exchange)
        .collect();
    if ex.len() != 2 {
        return false;
    }
    let a0: HashSet<AssetId> = ex[0].involved_assets.iter().copied().collect();
    let a1: HashSet<AssetId> = ex[1].involved_assets.iter().copied().collect();
    a0 == a1 && a0.len() == 2
}

/// Raw exchange primitive count collapsed for topology / venue-style semantics.
pub fn collapsed_exchange_count(primitives: &[Primitive], raw: usize) -> usize {
    if raw == 2 && twin_same_pair_exchanges(primitives) {
        1
    } else {
        raw
    }
}

fn has_round_trip(primitives: &[Primitive]) -> bool {
    primitives
        .iter()
        .any(|p| p.kind == PrimitiveKind::RoundTripSameAsset)
}

/// Addresses with strictly negative net for at least one asset.
fn addresses_negative(deltas: &FlowState) -> HashSet<alloy_primitives::Address> {
    let mut set = HashSet::new();
    for ((addr, _), entry) in &deltas.per_address_asset {
        if entry.net < I256::ZERO {
            set.insert(*addr);
        }
    }
    set
}

/// Addresses with strictly positive net for at least one asset.
fn addresses_positive(deltas: &FlowState) -> HashSet<alloy_primitives::Address> {
    let mut set = HashSet::new();
    for ((addr, _), entry) in &deltas.per_address_asset {
        if entry.net > I256::ZERO {
            set.insert(*addr);
        }
    }
    set
}

/// Assets involved in flow: at least one (address, asset) has non-zero net.
fn assets_with_flow(deltas: &FlowState) -> HashSet<AssetId> {
    deltas
        .per_address_asset
        .iter()
        .filter(|(_, entry)| entry.net != I256::ZERO)
        .map(|((_, asset), _)| *asset)
        .collect()
}

/// Transfer-only: no Exchange and no RoundTripSameAsset.
fn is_transfer_only(primitives: &[Primitive]) -> bool {
    !has_exchange(primitives) && !has_round_trip(primitives)
}

/// PureTransfer: transfer-only, exactly 1 negative Δ address, 1 positive Δ address, exactly 1 asset.
fn is_pure_transfer(context: &StrategyContext) -> bool {
    if !is_transfer_only(&context.primitives) {
        return false;
    }
    let neg = addresses_negative(&context.deltas);
    let pos = addresses_positive(&context.deltas);
    let assets = assets_with_flow(&context.deltas);
    neg.len() == 1 && pos.len() == 1 && assets.len() == 1
}

/// Detection order: 0) empty flow → Complex; 1) RoundTrip 2) MultiExchange 3) SingleExchange 4) PureTransfer / MultiTransfer 5) Complex.
pub fn detect_topology(context: &StrategyContext) -> TopologyKind {
    if context.deltas.per_address_asset.is_empty() {
        // move this to a meaningfull topologykind - empty/reverted: no flow at all
        return TopologyKind::Complex;
    }
    if has_round_trip(&context.primitives) {
        return TopologyKind::RoundTrip;
    }
    let ex_raw = exchange_count(&context.primitives);
    let ex = collapsed_exchange_count(&context.primitives, ex_raw);
    if ex >= 2 {
        return TopologyKind::MultiExchange;
    }
    if ex == 1 {
        return TopologyKind::SingleExchange;
    }
    if is_transfer_only(&context.primitives) {
        if is_pure_transfer(context) {
            return TopologyKind::PureTransfer;
        }
        return TopologyKind::MultiTransfer;
    }
    TopologyKind::Complex
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::FlowEntry;
    use alloy_primitives::Address;
    use std::collections::HashMap;

    fn flow_from_nets(nets: &[(Address, AssetId, I256)]) -> FlowState {
        let per_address_asset: HashMap<_, _> = nets
            .iter()
            .map(|&(addr, asset, net)| {
                (
                    (addr, asset),
                    FlowEntry {
                        gross_in: Default::default(),
                        gross_out: Default::default(),
                        net,
                    },
                )
            })
            .collect();
        FlowState {
            per_address_asset,
            flow_hash: [0u8; 32],
            conservation_warnings: Vec::new(),
        }
    }

    fn ctx(primitives: Vec<Primitive>, deltas: FlowState) -> StrategyContext {
        StrategyContext { primitives, deltas }
    }

    #[test]
    fn empty_flow_complex() {
        let flow = flow_from_nets(&[]);
        let c = ctx(vec![], flow);
        assert_eq!(
            detect_topology(&c),
            TopologyKind::Complex,
            "reverted tx / no transfers → Complex"
        );
    }

    #[test]
    fn round_trip_takes_precedence() {
        let p = Primitive::new(PrimitiveKind::RoundTripSameAsset, vec![], vec![], vec![]);
        let a = Address::ZERO;
        let flow = flow_from_nets(&[(a, AssetId::NativeEth, I256::ZERO)]);
        let c = ctx(vec![p], flow);
        assert_eq!(detect_topology(&c), TopologyKind::RoundTrip);
    }

    #[test]
    fn single_exchange() {
        let p = Primitive::new(PrimitiveKind::Exchange, vec![], vec![], vec![]);
        let a = Address::ZERO;
        let flow = flow_from_nets(&[(a, AssetId::NativeEth, I256::ZERO)]);
        let c = ctx(vec![p], flow);
        assert_eq!(detect_topology(&c), TopologyKind::SingleExchange);
    }

    #[test]
    fn multi_exchange() {
        let p1 = Primitive::new(PrimitiveKind::Exchange, vec![], vec![], vec![]);
        let p2 = Primitive::new(PrimitiveKind::Exchange, vec![], vec![], vec![]);
        let a = Address::ZERO;
        let flow = flow_from_nets(&[(a, AssetId::NativeEth, I256::ZERO)]);
        let c = ctx(vec![p1, p2], flow);
        assert_eq!(detect_topology(&c), TopologyKind::MultiExchange);
    }

    #[test]
    fn twin_pool_same_pair_collapses_to_single_exchange() {
        let token_a = Address::from([2u8; 20]);
        let token_b = Address::from([3u8; 20]);
        let asset_a = AssetId::Erc20(token_a);
        let asset_b = AssetId::Erc20(token_b);
        let pool1 = Address::from([4u8; 20]);
        let pool2 = Address::from([5u8; 20]);
        let p1 = Primitive::new(
            PrimitiveKind::Exchange,
            vec![pool1],
            vec![asset_a, asset_b],
            vec![],
        );
        let p2 = Primitive::new(
            PrimitiveKind::Exchange,
            vec![pool2],
            vec![asset_a, asset_b],
            vec![],
        );
        let a = Address::ZERO;
        let flow = flow_from_nets(&[(a, AssetId::NativeEth, I256::ZERO)]);
        let c = ctx(vec![p1, p2], flow);
        assert_eq!(detect_topology(&c), TopologyKind::SingleExchange);
    }

    #[test]
    fn pure_transfer() {
        let a = Address::ZERO;
        let b = Address::from([1u8; 20]);
        let flow = flow_from_nets(&[
            (
                a,
                AssetId::NativeEth,
                (-I256::from_raw(alloy_primitives::U256::from(100))),
            ),
            (
                b,
                AssetId::NativeEth,
                I256::from_raw(alloy_primitives::U256::from(100)),
            ),
        ]);
        let p = Primitive::new(
            PrimitiveKind::SingleAssetOutflow,
            vec![a],
            vec![AssetId::NativeEth],
            vec![],
        );
        let c = ctx(vec![p], flow);
        assert_eq!(detect_topology(&c), TopologyKind::PureTransfer);
    }

    #[test]
    fn multi_transfer_two_assets() {
        let a = Address::ZERO;
        let b = Address::from([1u8; 20]);
        let token = Address::from([2u8; 20]);
        let flow = flow_from_nets(&[
            (
                a,
                AssetId::NativeEth,
                (-I256::from_raw(alloy_primitives::U256::from(100))),
            ),
            (
                b,
                AssetId::NativeEth,
                I256::from_raw(alloy_primitives::U256::from(100)),
            ),
            (
                a,
                AssetId::Erc20(token),
                (-I256::from_raw(alloy_primitives::U256::from(50))),
            ),
            (
                b,
                AssetId::Erc20(token),
                I256::from_raw(alloy_primitives::U256::from(50)),
            ),
        ]);
        let p = Primitive::new(
            PrimitiveKind::SingleAssetOutflow,
            vec![a],
            vec![AssetId::NativeEth],
            vec![],
        );
        let c = ctx(vec![p], flow);
        assert_eq!(detect_topology(&c), TopologyKind::MultiTransfer);
    }
}
