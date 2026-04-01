//! Layer 6A — Economic Strategy Engine (label-free).
//!
//! Strategy inference uses only flow invariants: token deltas, mint/burn semantics,
//! PrimitiveKind, and flow topology. No address labels or registry.
//!
//! Labels are used only in Layer 6B (actor attribution) to answer "who did this?", not "what happened?".

use std::collections::HashSet;

use ahash::AHashMap;
use alloy_primitives::{Address, I256};

use crate::engine::{AssetId, AssetSortKey, FlowState, Primitive, PrimitiveKind};

use super::types::SemanticStrategy;

/// One mint event: recipient and asset. Derived from PrimitiveKind::Mint + flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MintEvent {
    pub recipient: Address,
    pub asset: AssetId,
}

/// One burn event: source address and asset. Derived from PrimitiveKind::Burn + flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BurnEvent {
    pub from: Address,
    pub asset: AssetId,
}

/// Label-free context for economic strategy inference.
///
/// Built only from flow state and primitives; no registry or address labels.
/// Strategy inference operates solely on this.
#[derive(Clone, Debug)]
pub struct EconomicContext<'a> {
    /// Primary primitive kind for the tx (first non-Unclassified by execution order).
    pub primary_primitive: PrimitiveKind,
    /// All primitives in the tx (for topology: exchange count, mint/burn presence, etc.).
    pub primitives: &'a [Primitive],
    /// Net token deltas per address: `address -> (asset -> net)`.
    pub token_deltas: AHashMap<Address, AHashMap<AssetId, I256>>,
    /// Mint events (recipient, asset) derived from Mint primitives.
    pub mints: Vec<MintEvent>,
    /// Burn events (from, asset) derived from Burn primitives.
    pub burns: Vec<BurnEvent>,
    /// tx.from — the only address that can be initiator. Do not derive from flow.
    pub initiator: Address,
    /// Block proposer / fee recipient (from block header when available).
    pub block_miner: Option<Address>,
}

/// Build label-free economic context from flow and primitives. No registry required.
/// Token deltas per (address, asset) net. Grouped by address. Label-free.
fn token_deltas_by_address(flow: &FlowState) -> AHashMap<Address, AHashMap<AssetId, I256>> {
    let mut by_addr: AHashMap<Address, AHashMap<AssetId, I256>> = AHashMap::new();
    for ((addr, asset), entry) in &flow.per_address_asset {
        if entry.net == I256::ZERO {
            continue;
        }
        by_addr.entry(*addr).or_default().insert(*asset, entry.net);
    }
    by_addr
}

pub fn build_economic_context<'a>(
    flow: &'a FlowState,
    primitives: &'a [Primitive],
    initiator: Address,
    block_miner: Option<Address>,
) -> EconomicContext<'a> {
    build_economic_context_with_token_deltas(
        flow,
        primitives,
        initiator,
        block_miner,
        token_deltas_by_address(flow),
    )
}

/// Same as [`build_economic_context`] but reuses precomputed `token_deltas` (one flow scan).
pub(crate) fn build_economic_context_with_token_deltas<'a>(
    _flow: &'a FlowState,
    primitives: &'a [Primitive],
    initiator: Address,
    block_miner: Option<Address>,
    token_deltas: AHashMap<Address, AHashMap<AssetId, I256>>,
) -> EconomicContext<'a> {
    // Mint: involved_addresses = [ZERO, recipient]; only emit event for actual recipient (exclude ZERO).
    let mints = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Mint)
        .flat_map(|p| {
            p.involved_addresses
                .iter()
                .filter(|addr| **addr != Address::ZERO)
                .filter_map(|&addr| {
                    p.involved_assets.first().copied().map(|asset| MintEvent {
                        recipient: addr,
                        asset,
                    })
                })
        })
        .collect();
    // Burn: involved_addresses = [sender, ZERO]; only emit event for actual sender (exclude ZERO).
    let burns = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Burn)
        .flat_map(|p| {
            p.involved_addresses
                .iter()
                .filter(|addr| **addr != Address::ZERO)
                .filter_map(|&addr| {
                    p.involved_assets
                        .first()
                        .copied()
                        .map(|asset| BurnEvent { from: addr, asset })
                })
        })
        .collect();
    let primary_primitive = primary_primitive_kind(primitives);
    EconomicContext {
        primary_primitive,
        primitives,
        token_deltas,
        mints,
        burns,
        initiator,
        block_miner,
    }
}

fn primary_primitive_kind(primitives: &[Primitive]) -> PrimitiveKind {
    let mut ordered: Vec<_> = primitives
        .iter()
        .filter(|p| p.kind != PrimitiveKind::Unclassified)
        .collect();
    ordered.sort_by_cached_key(|p| p.execution_order.unwrap_or(u32::MAX));
    ordered
        .first()
        .map(|p| p.kind)
        .unwrap_or(PrimitiveKind::Unclassified)
}

/// Number of Exchange primitives that involve the initiator (not global count).
fn initiator_exchange_count(ctx: &EconomicContext<'_>) -> usize {
    ctx.primitives
        .iter()
        .filter(|p| {
            p.kind == PrimitiveKind::Exchange && p.involved_addresses.contains(&ctx.initiator)
        })
        .count()
}

/// Initiator has at least one RoundTripSameAsset primitive where initiator is involved.
pub fn initiator_has_round_trip(ctx: &EconomicContext<'_>) -> bool {
    ctx.primitives.iter().any(|p| {
        p.kind == PrimitiveKind::RoundTripSameAsset && p.involved_addresses.contains(&ctx.initiator)
    })
}

/// Initiator net delta is zero in all assets (e.g. flash arbitrage).
pub fn initiator_net_near_zero(ctx: &EconomicContext<'_>) -> bool {
    // token_deltas_by_address stores only non-zero entries, so "near zero in all assets"
    // means the initiator has no net entries at all.
    !ctx.token_deltas.contains_key(&ctx.initiator)
}

/// True when initiator has round-trip same asset and net ≈ 0 (capital cycle).
pub fn capital_cycle(ctx: &EconomicContext<'_>) -> bool {
    initiator_has_round_trip(ctx) && initiator_net_near_zero(ctx)
}

/// Assets involved in round-trip (from RoundTripSameAsset primitives involving initiator).
pub fn cycle_assets(ctx: &EconomicContext<'_>) -> Vec<AssetId> {
    use std::collections::HashSet;
    let mut assets: HashSet<AssetId> = HashSet::new();
    for p in ctx
        .primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::RoundTripSameAsset)
    {
        if p.involved_addresses.contains(&ctx.initiator) {
            for a in &p.involved_assets {
                assets.insert(*a);
            }
        }
    }
    let mut out: Vec<AssetId> = assets.into_iter().collect();
    out.sort_by_key(|a| AssetSortKey::from_asset(a));
    out
}

/// True if the same asset is minted to initiator and burned from initiator (flash repay).
fn initiator_mint_asset_equals_burn_asset(ctx: &EconomicContext<'_>) -> bool {
    let minted: Vec<AssetId> = ctx
        .mints
        .iter()
        .filter(|m| m.recipient == ctx.initiator)
        .map(|m| m.asset)
        .collect();
    let burned: Vec<AssetId> = ctx
        .burns
        .iter()
        .filter(|b| b.from == ctx.initiator)
        .map(|b| b.asset)
        .collect();
    minted.iter().any(|a| burned.contains(a))
}

/// Detector trait for label-free strategy inference. Operates only on EconomicContext.
/// Each detector implements one strategy pattern (required primitives, net signs, etc.).
pub trait EconomicStrategyDetector: Sync {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy>;
}

// --- Label-free detectors: only token deltas, primitives, mints, burns, topology ---

struct LiquidationDetector;
impl EconomicStrategyDetector for LiquidationDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let has_burn = ctx.primitives.iter().any(|p| p.kind == PrimitiveKind::Burn);
        if !has_burn {
            return None;
        }
        let initiator_net: Option<&AHashMap<AssetId, I256>> = ctx.token_deltas.get(&ctx.initiator);
        let initiator_net_positive = initiator_net
            .map(|nets| nets.values().any(|n| *n > I256::ZERO))
            .unwrap_or(false);
        // Burn primitive has involved_addresses = [sender, ZERO]; only sender (first) can be "other".
        let burn_from_other = ctx
            .primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::Burn)
            .any(|p| {
                p.involved_addresses
                    .first()
                    .map_or(false, |a| *a != ctx.initiator)
            });
        let global_exchanges = ctx
            .primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::Exchange)
            .count();
        let is_relay = initiator_exchange_count(ctx) == 0 && global_exchanges >= 2;
        if burn_from_other && initiator_net_positive && !is_relay {
            return Some(SemanticStrategy::Liquidation);
        }
        None
    }
}

/// FlashLoanLiquidation: Mint + Exchange + repayment (Burn from non-initiator); initiator profits.
/// Requires burn_from_other (sender != initiator) so unwrap/repay with initiator burn don't match.
struct FlashLoanLiquidationDetector;
impl EconomicStrategyDetector for FlashLoanLiquidationDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let has_mint = ctx.primitives.iter().any(|p| p.kind == PrimitiveKind::Mint);
        let has_exchange = ctx
            .primitives
            .iter()
            .any(|p| p.kind == PrimitiveKind::Exchange);
        let has_burn = ctx.primitives.iter().any(|p| p.kind == PrimitiveKind::Burn);
        let burn_from_non_initiator = ctx
            .primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::Burn)
            .any(|p| {
                p.involved_addresses
                    .first()
                    .map_or(false, |a| *a != ctx.initiator)
            });
        let initiator_positive = ctx
            .token_deltas
            .get(&ctx.initiator)
            .map(|n| n.values().any(|v| *v > I256::ZERO))
            .unwrap_or(false);
        let global_exchanges = ctx
            .primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::Exchange)
            .count();
        let is_relay = initiator_exchange_count(ctx) == 0 && global_exchanges >= 2;
        if initiator_has_round_trip(ctx)
            && has_mint
            && has_exchange
            && has_burn
            && burn_from_non_initiator
            && initiator_positive
            && !is_relay
        {
            return Some(SemanticStrategy::FlashLoanLiquidation);
        }
        None
    }
}

/// FlashLoanArbitrage: Mint + ≥2 Exchange + same asset minted and repaid; initiator net ≈ 0.
struct FlashLoanArbitrageDetector;
impl EconomicStrategyDetector for FlashLoanArbitrageDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        if !initiator_has_round_trip(ctx) {
            return None;
        }
        let has_mint = ctx.primitives.iter().any(|p| p.kind == PrimitiveKind::Mint);
        if !has_mint {
            return None;
        }
        if initiator_exchange_count(ctx) < 2 {
            return None;
        }
        if !initiator_mint_asset_equals_burn_asset(ctx) {
            return None;
        }
        if !initiator_net_near_zero(ctx) {
            return None;
        }
        Some(SemanticStrategy::FlashLoanArbitrage)
    }
}

/// FlashLoanLeverage: Mint + asset used to open position (initiator positive in minted asset, negative in other).
struct FlashLoanLeverageDetector;
impl EconomicStrategyDetector for FlashLoanLeverageDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        if !initiator_has_round_trip(ctx) {
            return None;
        }
        let initiator_net = match ctx.token_deltas.get(&ctx.initiator) {
            Some(n) => n,
            None => return None,
        };
        let initiator_positive_in =
            |asset: &AssetId| initiator_net.get(asset).map_or(false, |n| *n > I256::ZERO);
        let initiator_negative_in_some = initiator_net.values().any(|n| *n < I256::ZERO);
        let mint_to_initiator_with_positive = ctx
            .mints
            .iter()
            .any(|m| m.recipient == ctx.initiator && initiator_positive_in(&m.asset));
        if mint_to_initiator_with_positive && initiator_negative_in_some {
            return Some(SemanticStrategy::FlashLoanLeverage);
        }
        None
    }
}

struct ArbitrageDetector;
impl EconomicStrategyDetector for ArbitrageDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let initiator_exchanges = initiator_exchange_count(ctx);
        let initiator_net = ctx.token_deltas.get(&ctx.initiator);
        let initiator_net_positive = initiator_net
            .map(|nets| nets.values().any(|n| *n > I256::ZERO))
            .unwrap_or(false);
        let initiator_nonzero_assets = initiator_net
            .map(|nets| nets.values().filter(|n| *n != &I256::ZERO).count())
            .unwrap_or(0);

        // Cyclic capital flow: same asset appears as both initiator input (negative) and output (positive).
        let route_has_cycle = initiator_net.map_or(false, |nets| {
            let in_assets: HashSet<_> = nets
                .iter()
                .filter(|(_, n)| **n < I256::ZERO)
                .map(|(a, _)| *a)
                .collect();
            let out_assets: HashSet<_> = nets
                .iter()
                .filter(|(_, n)| **n > I256::ZERO)
                .map(|(a, _)| *a)
                .collect();
            !in_assets.is_disjoint(&out_assets)
        });

        // Multi-exchange arbitrage: >= 2 exchanges, net positive, and cyclic flow (not just multi-hop swap).
        if initiator_exchanges >= 2 && initiator_net_positive && route_has_cycle {
            return Some(SemanticStrategy::Arbitrage);
        }
        // Triangular arbitrage: one Exchange + initiator RoundTrip (intermediate asset) + net positive.
        if initiator_exchanges == 1
            && initiator_has_round_trip(ctx)
            && initiator_net_positive
            && initiator_nonzero_assets >= 2
        {
            return Some(SemanticStrategy::Arbitrage);
        }
        None
    }
}

/// Relay/aggregator arbitrage: Mint + ≥2 Exchange primitives in tx, initiator (flow actor) has net
/// positive but is not in any Exchange.involved_addresses (pools are). Matches flash-loan relay txs.
struct RelayArbitrageDetector;
impl EconomicStrategyDetector for RelayArbitrageDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let has_mint = ctx.primitives.iter().any(|p| p.kind == PrimitiveKind::Mint);
        let global_exchanges = ctx
            .primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::Exchange)
            .count();
        let initiator_exchanges = initiator_exchange_count(ctx);
        let initiator_net_positive = ctx
            .token_deltas
            .get(&ctx.initiator)
            .map(|n| n.values().any(|v| *v > I256::ZERO))
            .unwrap_or(false);
        if has_mint && global_exchanges >= 2 && initiator_exchanges == 0 && initiator_net_positive {
            return Some(SemanticStrategy::Arbitrage);
        }
        None
    }
}

/// LeverageLoop: RoundTripSameAsset + mint + multiple Exchange primitives.
struct LeverageLoopDetector;
impl EconomicStrategyDetector for LeverageLoopDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let has_round_trip = ctx
            .primitives
            .iter()
            .any(|p| p.kind == PrimitiveKind::RoundTripSameAsset);
        let has_mint = ctx.primitives.iter().any(|p| p.kind == PrimitiveKind::Mint);
        let exchange_count = ctx
            .primitives
            .iter()
            .filter(|p| p.kind == PrimitiveKind::Exchange)
            .count();
        if has_round_trip && has_mint && exchange_count >= 2 {
            return Some(SemanticStrategy::LeverageLoop);
        }
        None
    }
}

/// Wrap: one Mint to initiator, exactly two assets for initiator (one neg, one pos), only positive is minted, no burns.
/// E.g. deposit ETH → WETH.
struct WrapDetector;
impl EconomicStrategyDetector for WrapDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        if !ctx.burns.is_empty() {
            return None;
        }
        let initiator_net = match ctx.token_deltas.get(&ctx.initiator) {
            Some(n) => n,
            None => return None,
        };
        let positive_assets: Vec<AssetId> = initiator_net
            .iter()
            .filter(|(_, n)| **n > I256::ZERO)
            .map(|(a, _)| *a)
            .collect();
        let minted_to_initiator: Vec<AssetId> = ctx
            .mints
            .iter()
            .filter(|m| m.recipient == ctx.initiator)
            .map(|m| m.asset)
            .collect();
        if minted_to_initiator.is_empty() {
            return None;
        }
        let initiator_negative_in_one = initiator_net.values().any(|n| *n < I256::ZERO);
        let only_positive_is_minted =
            positive_assets.len() == 1 && minted_to_initiator.contains(&positive_assets[0]);
        let exactly_two_assets = initiator_net.len() == 2;
        if initiator_negative_in_one && only_positive_is_minted && exactly_two_assets {
            return Some(SemanticStrategy::Wrap);
        }
        None
    }
}

/// Borrow: minted_token to initiator AND initiator net positive in minted_token AND
/// initiator net negative in some other asset (collateral / debt relationship).
struct BorrowDetector;
impl EconomicStrategyDetector for BorrowDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let initiator_net = match ctx.token_deltas.get(&ctx.initiator) {
            Some(n) => n,
            None => return None,
        };
        let initiator_positive_in =
            |asset: &AssetId| initiator_net.get(asset).map_or(false, |n| *n > I256::ZERO);
        let initiator_negative_in_some_other = initiator_net.values().any(|n| *n < I256::ZERO);
        let mint_to_initiator_with_positive = ctx
            .mints
            .iter()
            .any(|m| m.recipient == ctx.initiator && initiator_positive_in(&m.asset));
        if mint_to_initiator_with_positive && initiator_negative_in_some_other {
            return Some(SemanticStrategy::Borrow);
        }
        None
    }
}

/// Unwrap: Burn from initiator, exactly two assets (one neg = burned, one pos), no other negatives.
/// E.g. burn WETH → receive ETH.
struct UnwrapDetector;
impl EconomicStrategyDetector for UnwrapDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let burn_from_initiator = ctx.burns.iter().any(|b| b.from == ctx.initiator);
        if !burn_from_initiator {
            return None;
        }
        let initiator_net = match ctx.token_deltas.get(&ctx.initiator) {
            Some(n) => n,
            None => return None,
        };
        let negative_count = initiator_net.values().filter(|n| *n < &I256::ZERO).count();
        let positive_count = initiator_net.values().filter(|n| *n > &I256::ZERO).count();
        let exactly_two_assets = initiator_net.len() == 2;
        if exactly_two_assets && negative_count == 1 && positive_count == 1 {
            return Some(SemanticStrategy::Unwrap);
        }
        None
    }
}

struct RepayDetector;
impl EconomicStrategyDetector for RepayDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let burn_from_initiator = ctx.burns.iter().any(|b| b.from == ctx.initiator);
        if burn_from_initiator {
            return Some(SemanticStrategy::Repay);
        }
        None
    }
}

/// LiquidityProvision: minted_token to initiator AND initiator net negative in >=1 asset AND
/// minted_token is the only asset where initiator has positive delta AND no burn events.
struct LiquidityProvisionDetector;
impl EconomicStrategyDetector for LiquidityProvisionDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        if !ctx.burns.is_empty() {
            return None;
        }
        let initiator_net = match ctx.token_deltas.get(&ctx.initiator) {
            Some(n) => n,
            None => return None,
        };
        let positive_assets: Vec<AssetId> = initiator_net
            .iter()
            .filter(|(_, n)| **n > I256::ZERO)
            .map(|(a, _)| *a)
            .collect();
        let minted_to_initiator: Vec<AssetId> = ctx
            .mints
            .iter()
            .filter(|m| m.recipient == ctx.initiator)
            .map(|m| m.asset)
            .collect();
        if minted_to_initiator.is_empty() {
            return None;
        }
        let initiator_negative_in_at_least_one = initiator_net.values().any(|n| *n < I256::ZERO);
        let only_positive_deltas_are_minted = positive_assets
            .iter()
            .all(|a| minted_to_initiator.contains(a));
        if initiator_negative_in_at_least_one
            && only_positive_deltas_are_minted
            && !positive_assets.is_empty()
        {
            return Some(SemanticStrategy::LiquidityProvision);
        }
        None
    }
}

struct LiquidityRemovalDetector;
impl EconomicStrategyDetector for LiquidityRemovalDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let burn_from_initiator = ctx.burns.iter().any(|b| b.from == ctx.initiator);
        let has_outflow = ctx.primitives.iter().any(|p| {
            matches!(
                p.kind,
                PrimitiveKind::SingleAssetOutflow
                    | PrimitiveKind::MultiAssetOutflow
                    | PrimitiveKind::Exchange
            )
        });
        if burn_from_initiator && has_outflow {
            return Some(SemanticStrategy::LiquidityRemoval);
        }
        None
    }
}

/// One-sided outflow: SingleAssetOutflow + initiator net negative. Structurally same as
/// donation, CEX deposit, or bridge; 6B enriches as bridge when counterparty is BridgeContract.
struct OneSidedOutflowDetector;
impl EconomicStrategyDetector for OneSidedOutflowDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let has_outflow = ctx
            .primitives
            .iter()
            .any(|p| {
                p.kind == PrimitiveKind::SingleAssetOutflow
                    || p.kind == PrimitiveKind::MultiAssetOutflow
            });
        let initiator_net = ctx.token_deltas.get(&ctx.initiator);
        let initiator_net_negative = initiator_net
            .map(|nets| nets.values().any(|n| *n < I256::ZERO))
            .unwrap_or(false);
        if has_outflow && initiator_net_negative {
            return Some(SemanticStrategy::OneSidedOutflow);
        }
        None
    }
}

/// SpotTrade: initiator involved in exactly one Exchange primitive, net in exactly two assets, no mint/burn.
/// Uses initiator-scoped exchange count (pool exchanges do not inflate).
struct SpotTradeDetector;
impl EconomicStrategyDetector for SpotTradeDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        if initiator_exchange_count(ctx) != 1 {
            return None;
        }
        if !ctx.mints.is_empty() || !ctx.burns.is_empty() {
            return None;
        }
        let initiator_net = match ctx.token_deltas.get(&ctx.initiator) {
            Some(n) => n,
            None => return None,
        };
        let non_zero_count = initiator_net.values().filter(|n| *n != &I256::ZERO).count();
        if non_zero_count == 2 {
            return Some(SemanticStrategy::SpotTrade);
        }
        None
    }
}

/// Ordered detectors: strict priority, first match wins (zero allocation).
static ECONOMIC_STRATEGY_DETECTORS: &[&dyn EconomicStrategyDetector] = &[
    &FlashLoanLiquidationDetector,
    &FlashLoanArbitrageDetector,
    &FlashLoanLeverageDetector,
    &LiquidationDetector,
    &ArbitrageDetector,
    &RelayArbitrageDetector,
    &LeverageLoopDetector,
    &LiquidityProvisionDetector,
    &LiquidityRemovalDetector,
    &WrapDetector,
    &UnwrapDetector,
    &BorrowDetector,
    &RepayDetector,
    &OneSidedOutflowDetector,
    &SpotTradeDetector,
];

/// Infer semantic strategy from economic context only. No labels.
/// Strategy is pattern-based: first matching pattern in [`ECONOMIC_STRATEGY_DETECTORS`] wins.
pub fn infer_strategy_from_economic(ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
    for d in ECONOMIC_STRATEGY_DETECTORS {
        if let Some(s) = d.detect(ctx) {
            return Some(s);
        }
    }
    None
}
