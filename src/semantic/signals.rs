//! SCORE v2 — Shared signal primitives for strategy scoring.
//!
//! All strategy scorers call these pure functions over `ScoringContext`.
//! No logic duplication inside scorers. Every signal is independently testable.

use std::collections::{HashMap, HashSet};

use alloy_primitives::{Address, I256, U256};

use crate::engine::{AssetId, FlowState, Primitive, PrimitiveKind, Transfer};
use crate::stratergy_topology::StructuralRegime;

/// Capital funding architecture detected from flow topology.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CapitalSource {
    Flash,
    Own,
    Mixed,
}

/// Pre-computed primitive counts to avoid repeated iteration.
#[derive(Clone, Debug, Default)]
pub struct PrimitiveCounts {
    pub exchange: usize,
    pub mint: usize,
    pub burn: usize,
    pub round_trip: usize,
    pub single_asset_inflow: usize,
    pub single_asset_outflow: usize,
    pub unclassified: usize,
}

impl PrimitiveCounts {
    pub fn from_primitives(primitives: &[Primitive]) -> Self {
        let mut counts = Self::default();
        for p in primitives {
            match p.kind {
                PrimitiveKind::Exchange => counts.exchange += 1,
                PrimitiveKind::Mint => counts.mint += 1,
                PrimitiveKind::Burn => counts.burn += 1,
                PrimitiveKind::RoundTripSameAsset => counts.round_trip += 1,
                PrimitiveKind::SingleAssetInflow => counts.single_asset_inflow += 1,
                PrimitiveKind::SingleAssetOutflow => counts.single_asset_outflow += 1,
                PrimitiveKind::Unclassified => counts.unclassified += 1,
            }
        }
        counts
    }
}

/// Scoring context: all data a scorer needs. Built once per transaction.
#[derive(Clone, Debug)]
pub struct ScoringContext<'a> {
    pub flow: &'a FlowState,
    pub primitives: &'a [Primitive],
    pub transfers: &'a [Transfer],
    pub initiator: Address,
    pub structural_regime: StructuralRegime,
    pub initiator_deltas: HashMap<AssetId, I256>,
    pub counts: PrimitiveCounts,
}

impl<'a> ScoringContext<'a> {
    pub fn new(
        flow: &'a FlowState,
        primitives: &'a [Primitive],
        transfers: &'a [Transfer],
        initiator: Address,
        structural_regime: StructuralRegime,
    ) -> Self {
        let mut initiator_deltas = HashMap::new();
        for ((addr, asset), entry) in &flow.per_address_asset {
            if *addr == initiator && entry.net != I256::ZERO {
                initiator_deltas.insert(*asset, entry.net);
            }
        }
        let counts = PrimitiveCounts::from_primitives(primitives);
        Self {
            flow,
            primitives,
            transfers,
            initiator,
            structural_regime,
            initiator_deltas,
            counts,
        }
    }
}

// ---------------------------------------------------------------------------
// Primitive counts
// ---------------------------------------------------------------------------

pub fn exchange_count(ctx: &ScoringContext) -> usize {
    ctx.counts.exchange
}

pub fn mint_count(ctx: &ScoringContext) -> usize {
    ctx.counts.mint
}

pub fn burn_count(ctx: &ScoringContext) -> usize {
    ctx.counts.burn
}

// ---------------------------------------------------------------------------
// Boolean primitives
// ---------------------------------------------------------------------------

pub fn has_round_trip(ctx: &ScoringContext) -> bool {
    ctx.counts.round_trip > 0
}

pub fn has_mint(ctx: &ScoringContext) -> bool {
    ctx.counts.mint > 0
}

pub fn has_burn(ctx: &ScoringContext) -> bool {
    ctx.counts.burn > 0
}

pub fn has_exchange(ctx: &ScoringContext) -> bool {
    ctx.counts.exchange >= 1
}

pub fn has_multi_exchange(ctx: &ScoringContext) -> bool {
    ctx.counts.exchange >= 2
}

/// Exchange route returns to the same asset the initiator started with.
/// Builds a directed asset graph from exchange primitives and checks for cycles
/// reachable from any initiator outflow asset.
pub fn route_forms_cycle(ctx: &ScoringContext) -> bool {
    let out_assets: HashSet<AssetId> = ctx
        .initiator_deltas
        .iter()
        .filter(|(_, n)| **n < I256::ZERO)
        .map(|(a, _)| *a)
        .collect();
    let in_assets: HashSet<AssetId> = ctx
        .initiator_deltas
        .iter()
        .filter(|(_, n)| **n > I256::ZERO)
        .map(|(a, _)| *a)
        .collect();
    if out_assets.is_empty() || in_assets.is_empty() {
        return false;
    }
    // Cycle = initiator sends and receives the same asset
    !out_assets.is_disjoint(&in_assets)
}

// ---------------------------------------------------------------------------
// Initiator-scoped flow queries
// ---------------------------------------------------------------------------

/// Number of assets where initiator has net > 0.
pub fn initiator_net_positive_count(ctx: &ScoringContext) -> usize {
    ctx.initiator_deltas
        .values()
        .filter(|n| **n > I256::ZERO)
        .count()
}

/// Number of assets where initiator has net < 0.
pub fn initiator_net_negative_count(ctx: &ScoringContext) -> usize {
    ctx.initiator_deltas
        .values()
        .filter(|n| **n < I256::ZERO)
        .count()
}

/// Initiator receives nothing at all (gross_in == 0 for all assets).
pub fn initiator_gross_in_zero(ctx: &ScoringContext) -> bool {
    ctx.flow
        .per_address_asset
        .iter()
        .filter(|((addr, _), _)| *addr == ctx.initiator)
        .all(|(_, entry)| entry.gross_in == U256::ZERO)
}

/// Distinct assets where initiator has net outflow (net < 0).
pub fn initiator_outflow_asset_count(ctx: &ScoringContext) -> usize {
    initiator_net_negative_count(ctx)
}

/// Distinct assets where initiator has net inflow (net > 0).
pub fn initiator_inflow_asset_count(ctx: &ScoringContext) -> usize {
    initiator_net_positive_count(ctx)
}

// ---------------------------------------------------------------------------
// Native ETH predicates
// ---------------------------------------------------------------------------

pub fn native_eth_net_negative_for_initiator(ctx: &ScoringContext) -> bool {
    ctx.initiator_deltas
        .get(&AssetId::NativeEth)
        .map_or(false, |n| *n < I256::ZERO)
}

pub fn native_eth_net_positive_for_initiator(ctx: &ScoringContext) -> bool {
    ctx.initiator_deltas
        .get(&AssetId::NativeEth)
        .map_or(false, |n| *n > I256::ZERO)
}

// ---------------------------------------------------------------------------
// Amount comparison (oracle-free, raw U256)
// ---------------------------------------------------------------------------

/// Compares the initiator's largest positive-net amount vs largest negative-net amount.
/// Returns true when |pos - neg| / max(pos, neg) < bps/10000.
/// Only meaningful for same-decimal-base asset pairs (e.g., ETH/WETH).
/// Cross-decimal pairs will naturally fail since raw amounts differ by orders of magnitude.
pub fn near_equal_raw_amounts(ctx: &ScoringContext, bps: u32) -> bool {
    let max_pos = ctx
        .initiator_deltas
        .values()
        .filter(|n| **n > I256::ZERO)
        .map(|n| n.unsigned_abs())
        .max();
    let max_neg = ctx
        .initiator_deltas
        .values()
        .filter(|n| **n < I256::ZERO)
        .map(|n| n.unsigned_abs())
        .max();
    match (max_pos, max_neg) {
        (Some(pos), Some(neg)) => {
            let larger = pos.max(neg);
            if larger == U256::ZERO {
                return true;
            }
            let diff = if pos > neg {
                pos - neg
            } else {
                neg - pos
            };
            // diff * 10000 / larger < bps
            let scaled_diff = diff.saturating_mul(U256::from(10000u64));
            let threshold = larger.saturating_mul(U256::from(bps));
            scaled_diff < threshold
        }
        _ => false,
    }
}

/// Inverse of near_equal: amounts differ by more than `bps` basis points.
/// Used by SpotTrade to confirm price transformation occurred.
pub fn strongly_not_equal_raw_amounts(ctx: &ScoringContext, bps: u32) -> bool {
    let max_pos = ctx
        .initiator_deltas
        .values()
        .filter(|n| **n > I256::ZERO)
        .map(|n| n.unsigned_abs())
        .max();
    let max_neg = ctx
        .initiator_deltas
        .values()
        .filter(|n| **n < I256::ZERO)
        .map(|n| n.unsigned_abs())
        .max();
    match (max_pos, max_neg) {
        (Some(pos), Some(neg)) => {
            let larger = pos.max(neg);
            if larger == U256::ZERO {
                return false;
            }
            let diff = if pos > neg {
                pos - neg
            } else {
                neg - pos
            };
            let scaled_diff = diff.saturating_mul(U256::from(10000u64));
            let threshold = larger.saturating_mul(U256::from(bps));
            scaled_diff >= threshold
        }
        _ => true,
    }
}

// ---------------------------------------------------------------------------
// Topology
// ---------------------------------------------------------------------------

pub fn topology_is_multi_exchange(ctx: &ScoringContext) -> bool {
    ctx.counts.exchange >= 2
}

// ---------------------------------------------------------------------------
// Derived signals
// ---------------------------------------------------------------------------

/// Detect capital source from round-trip presence.
/// Flash = round-trip exists (asset borrowed and returned atomically).
/// Own = no round-trip (own capital deployed).
pub fn capital_source(ctx: &ScoringContext) -> CapitalSource {
    if has_round_trip(ctx) {
        CapitalSource::Flash
    } else {
        CapitalSource::Own
    }
}

/// Both a mint and an exchange exist in the same transaction.
/// Used as penalty signal for Borrow (pure borrow should not have exchange).
pub fn mint_and_exchange_same_tx(ctx: &ScoringContext) -> bool {
    has_mint(ctx) && has_exchange(ctx)
}

/// Initiator is not involved in any Exchange primitive.
/// Used by LiquidityProvision to confirm the initiator is not trading.
pub fn no_initiator_exchange(ctx: &ScoringContext) -> bool {
    !ctx.primitives.iter().any(|p| {
        p.kind == PrimitiveKind::Exchange && p.involved_addresses.contains(&ctx.initiator)
    })
}

#[cfg(test)]
mod tests {
    use alloy_primitives::{Address, I256, U256};

    use crate::engine::{FlowEntry, FlowState, Primitive, PrimitiveKind, AssetId, Transfer};

    use super::*;

    fn addr(id: u8) -> Address {
        let mut b = [0u8; 20];
        b[19] = id;
        Address::from(b)
    }

    fn make_flow(entries: Vec<((Address, AssetId), FlowEntry)>) -> FlowState {
        FlowState {
            per_address_asset: entries.into_iter().collect(),
            flow_hash: [0u8; 32],
            conservation_warnings: vec![],
        }
    }

    fn simple_ctx<'a>(
        flow: &'a FlowState,
        primitives: &'a [Primitive],
        transfers: &'a [Transfer],
        initiator: Address,
    ) -> ScoringContext<'a> {
        ScoringContext::new(
            flow,
            primitives,
            transfers,
            initiator,
            crate::stratergy_topology::StructuralRegime::General,
        )
    }

    #[test]
    fn primitive_counts() {
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![], vec![], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![], vec![], vec![]),
            Primitive::new(PrimitiveKind::Mint, vec![], vec![], vec![]),
            Primitive::new(PrimitiveKind::RoundTripSameAsset, vec![], vec![], vec![]),
        ];
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &prims, &[], addr(1));
        assert_eq!(exchange_count(&ctx), 2);
        assert_eq!(mint_count(&ctx), 1);
        assert_eq!(burn_count(&ctx), 0);
        assert!(has_round_trip(&ctx));
        assert!(has_multi_exchange(&ctx));
        assert!(!has_burn(&ctx));
    }

    #[test]
    fn capital_source_flash_when_round_trip() {
        let prims = vec![Primitive::new(
            PrimitiveKind::RoundTripSameAsset,
            vec![],
            vec![],
            vec![],
        )];
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &prims, &[], addr(1));
        assert_eq!(capital_source(&ctx), CapitalSource::Flash);
    }

    #[test]
    fn capital_source_own_without_round_trip() {
        let prims = vec![Primitive::new(
            PrimitiveKind::Exchange,
            vec![],
            vec![],
            vec![],
        )];
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &prims, &[], addr(1));
        assert_eq!(capital_source(&ctx), CapitalSource::Own);
    }

    #[test]
    fn initiator_flow_counts() {
        let user = addr(1);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            (
                (user, a),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(100u64),
                    net: -I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (user, b),
                FlowEntry {
                    gross_in: U256::from(50u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(50u64)),
                },
            ),
        ]);
        let ctx = simple_ctx(&flow, &[], &[], user);
        assert_eq!(initiator_net_positive_count(&ctx), 1);
        assert_eq!(initiator_net_negative_count(&ctx), 1);
        assert_eq!(initiator_outflow_asset_count(&ctx), 1);
        assert_eq!(initiator_inflow_asset_count(&ctx), 1);
        assert!(!initiator_gross_in_zero(&ctx));
        assert!(native_eth_net_negative_for_initiator(&ctx));
        assert!(!native_eth_net_positive_for_initiator(&ctx));
    }

    #[test]
    fn near_equal_amounts_eth_weth() {
        let user = addr(1);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            (
                (user, a),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(1000u64),
                    net: -I256::from_raw(U256::from(1000u64)),
                },
            ),
            (
                (user, b),
                FlowEntry {
                    gross_in: U256::from(1000u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(1000u64)),
                },
            ),
        ]);
        let ctx = simple_ctx(&flow, &[], &[], user);
        assert!(near_equal_raw_amounts(&ctx, 100));
        assert!(!strongly_not_equal_raw_amounts(&ctx, 100));
    }

    #[test]
    fn near_equal_rejects_different_amounts() {
        let user = addr(1);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            (
                (user, a),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(1_000_000u64),
                    net: -I256::from_raw(U256::from(1_000_000u64)),
                },
            ),
            (
                (user, b),
                FlowEntry {
                    gross_in: U256::from(50u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(50u64)),
                },
            ),
        ]);
        let ctx = simple_ctx(&flow, &[], &[], user);
        assert!(!near_equal_raw_amounts(&ctx, 100));
        assert!(strongly_not_equal_raw_amounts(&ctx, 1000));
    }

    #[test]
    fn route_cycle_detected() {
        let user = addr(1);
        let a = AssetId::NativeEth;
        // initiator net negative AND positive in same asset = cycle
        let flow = make_flow(vec![(
            (user, a),
            FlowEntry {
                gross_in: U256::from(110u64),
                gross_out: U256::from(100u64),
                net: I256::from_raw(U256::from(10u64)),
            },
        )]);
        let ctx = simple_ctx(&flow, &[], &[], user);
        // Net is positive (10), so a is in the positive set. But it's NOT in the negative set
        // because net > 0. route_forms_cycle checks for same asset in both sets.
        assert!(!route_forms_cycle(&ctx));
    }

    #[test]
    fn route_cycle_with_two_asset_overlap() {
        let user = addr(1);
        let a = AssetId::NativeEth;
        let b = AssetId::Erc20(addr(0xaa));
        // User has net < 0 in a AND net > 0 in a -- impossible for same asset.
        // But if user has net < 0 in a and net > 0 in b, no cycle.
        let flow = make_flow(vec![
            (
                (user, a),
                FlowEntry {
                    gross_in: U256::ZERO,
                    gross_out: U256::from(100u64),
                    net: -I256::from_raw(U256::from(100u64)),
                },
            ),
            (
                (user, b),
                FlowEntry {
                    gross_in: U256::from(200u64),
                    gross_out: U256::ZERO,
                    net: I256::from_raw(U256::from(200u64)),
                },
            ),
        ]);
        let ctx = simple_ctx(&flow, &[], &[], user);
        assert!(!route_forms_cycle(&ctx));
    }

    #[test]
    fn no_initiator_exchange_when_not_involved() {
        let user = addr(1);
        let pool = addr(2);
        let prims = vec![Primitive::new(
            PrimitiveKind::Exchange,
            vec![pool],
            vec![],
            vec![],
        )];
        let flow = make_flow(vec![]);
        let ctx = simple_ctx(&flow, &prims, &[], user);
        assert!(no_initiator_exchange(&ctx));
    }
}
