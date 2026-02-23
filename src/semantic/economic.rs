//! Layer 6A — Economic Strategy Engine (label-free).
//!
//! Strategy inference uses only flow invariants: token deltas, mint/burn semantics,
//! PrimitiveKind, and flow topology. No address labels or registry.
//!
//! Labels are used only in Layer 6B (actor attribution) to answer "who did this?", not "what happened?".

use std::collections::HashMap;

use alloy_primitives::{Address, I256};

use crate::engine::{AssetId, FlowState, Primitive, PrimitiveKind};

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
    pub token_deltas: HashMap<Address, HashMap<AssetId, I256>>,
    /// Mint events (recipient, asset) derived from Mint primitives.
    pub mints: Vec<MintEvent>,
    /// Burn events (from, asset) derived from Burn primitives.
    pub burns: Vec<BurnEvent>,
    /// tx.from — the only address that can be initiator. Do not derive from flow.
    pub initiator: Address,
}

/// Build label-free economic context from flow and primitives. No registry required.
/// Token deltas per (address, asset) net. Grouped by address. Label-free.
fn token_deltas_by_address(flow: &FlowState) -> HashMap<Address, HashMap<AssetId, I256>> {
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

pub fn build_economic_context<'a>(
    flow: &'a FlowState,
    primitives: &'a [Primitive],
    initiator: Address,
) -> EconomicContext<'a> {
    let token_deltas = token_deltas_by_address(flow);
    let mints = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Mint)
        .flat_map(|p| {
            p.involved_addresses.iter().filter_map(|&addr| {
                p.involved_assets.first().copied().map(|asset| MintEvent {
                    recipient: addr,
                    asset,
                })
            })
        })
        .collect();
    let burns = primitives
        .iter()
        .filter(|p| p.kind == PrimitiveKind::Burn)
        .flat_map(|p| {
            p.involved_addresses.iter().filter_map(|&addr| {
                p.involved_assets.first().copied().map(|asset| BurnEvent {
                    from: addr,
                    asset,
                })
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
fn initiator_has_round_trip(ctx: &EconomicContext<'_>) -> bool {
    ctx.primitives.iter().any(|p| {
        p.kind == PrimitiveKind::RoundTripSameAsset && p.involved_addresses.contains(&ctx.initiator)
    })
}

/// Infer semantic strategy from economic context only. No labels.
/// Strategy is pattern-based: an ordered list of patterns (required primitives, net signs, asset counts); first matching pattern wins.
pub fn infer_strategy_from_economic(ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
    for d in strategy_pattern_order().iter() {
        if let Some(s) = d.detect(ctx) {
            return Some(s);
        }
    }
    None
}

/// Detector trait for label-free strategy inference. Operates only on EconomicContext.
/// Each detector implements one strategy pattern (required primitives, net signs, etc.).
pub trait EconomicStrategyDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy>;
}

/// Ordered list of strategy patterns. Order defines precedence (most specific first). First match wins.
fn strategy_pattern_order() -> Vec<Box<dyn EconomicStrategyDetector>> {
    // Order: most specific first. FlashLoan before Arbitrage; Wrap before LiquidityProvision; Unwrap before Repay.
    vec![
        Box::new(LiquidationDetector),
        Box::new(FlashLoanDetector),
        Box::new(ArbitrageDetector),
        Box::new(LeverageLoopDetector),
        Box::new(WrapDetector),
        Box::new(LiquidityProvisionDetector),
        Box::new(LiquidityRemovalDetector),
        Box::new(BorrowDetector),
        Box::new(UnwrapDetector),
        Box::new(RepayDetector),
        Box::new(OneSidedOutflowDetector),
        Box::new(SpotTradeDetector),
    ]
}

// --- Label-free detectors: only token deltas, primitives, mints, burns, topology ---

struct LiquidationDetector;
impl EconomicStrategyDetector for LiquidationDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        let has_burn = ctx.primitives.iter().any(|p| p.kind == PrimitiveKind::Burn);
        if !has_burn {
            return None;
        }
        let initiator_net: Option<&HashMap<AssetId, I256>> = ctx.token_deltas.get(&ctx.initiator);
        let initiator_net_positive = initiator_net
            .map(|nets| nets.values().any(|n| *n > I256::ZERO))
            .unwrap_or(false);
        let burn_from_other = ctx.primitives.iter().filter(|p| p.kind == PrimitiveKind::Burn).any(|p| {
            p.involved_addresses.iter().any(|a| *a != ctx.initiator)
        });
        if burn_from_other && initiator_net_positive {
            return Some(SemanticStrategy::Liquidation);
        }
        None
    }
}

/// Flash loan: initiator has RoundTripSameAsset (same-tx borrow and repay in one asset).
struct FlashLoanDetector;
impl EconomicStrategyDetector for FlashLoanDetector {
    fn detect(&self, ctx: &EconomicContext<'_>) -> Option<SemanticStrategy> {
        if initiator_has_round_trip(ctx) {
            return Some(SemanticStrategy::FlashLoan);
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

        // Multi-exchange arbitrage: initiator involved in >= 2 Exchange primitives and net positive.
        if initiator_exchanges >= 2 && initiator_net_positive {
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
        let only_positive_is_minted = positive_assets.len() == 1 && minted_to_initiator.contains(&positive_assets[0]);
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
        let initiator_positive_in = |asset: &AssetId| initiator_net.get(asset).map_or(false, |n| *n > I256::ZERO);
        let initiator_negative_in_some_other = initiator_net.values().any(|n| *n < I256::ZERO);
        let mint_to_initiator_with_positive = ctx.mints.iter().any(|m| {
            m.recipient == ctx.initiator && initiator_positive_in(&m.asset)
        });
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
        let burn_from_initiator = ctx
            .burns
            .iter()
            .any(|b| b.from == ctx.initiator);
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
        let burn_from_initiator = ctx
            .burns
            .iter()
            .any(|b| b.from == ctx.initiator);
        let has_outflow = ctx.primitives.iter().any(|p| {
            matches!(
                p.kind,
                PrimitiveKind::SingleAssetOutflow | PrimitiveKind::Exchange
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
            .any(|p| p.kind == PrimitiveKind::SingleAssetOutflow);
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
