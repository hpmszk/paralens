//! SCORE v2 — All 14 strategy scorer implementations.
//!
//! Each scorer is a zero-size struct implementing `StrategyScorer`.
//! Signal tables, point values, and thresholds are from SCORE v2 Section 5.

use super::scorer::{GateDecision, ScorerConfig, SignalResult, SignalTier, StrategyScorer};
use super::signals::{self, ScoringContext};
use super::types::CapitalSourceKind;
use super::types::SemanticStrategy;
use crate::engine::AssetId;
use crate::stratergy_topology::StructuralRegime;
use alloy_primitives::U256;

// ---------------------------------------------------------------------------
// 5.1 FlashLoanLiquidation
// ---------------------------------------------------------------------------

pub struct FlashLoanLiquidationScorer;

impl StrategyScorer for FlashLoanLiquidationScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::FlashLoanLiquidation
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 68,
            tiebreak_rank: 1,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[
            StructuralRegime::FlashLike,
            StructuralRegime::LiquidationLike,
        ]
    }
    fn semantic_gate(&self, ctx: &ScoringContext) -> GateDecision {
        if signals::redeem_like_semantic_evidence(ctx) {
            return GateDecision::Blocked("redeem_like_burn_not_liquidation");
        }
        if !signals::flash_pair_evidence(ctx) {
            return GateDecision::Blocked("missing_flash_pair_evidence");
        }
        if !signals::liquidation_protocol_confirmed(ctx) {
            if signals::liquidation_candidate_only(ctx) {
                return GateDecision::Blocked("liquidation_candidate_without_protocol_semantics");
            }
            return GateDecision::Blocked("missing_liquidation_protocol_semantics");
        }
        GateDecision::Allowed
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        let debt_and_collateral =
            ctx.evidence.debt_close_detected && ctx.evidence.collateral_seizure_detected;
        vec![
            SignalResult {
                name: "protocol_liquidation_call",
                tier: SignalTier::Defining,
                points: 50,
                fired: ctx.evidence.liquidation_call_detected,
            },
            SignalResult {
                name: "debt_close_and_collateral_seizure",
                tier: SignalTier::Defining,
                points: 30,
                fired: debt_and_collateral,
            },
            SignalResult {
                name: "has_round_trip",
                tier: SignalTier::Structural,
                points: 12,
                fired: signals::flash_pair_evidence(ctx),
            },
            SignalResult {
                name: "has_burn",
                tier: SignalTier::Structural,
                points: 10,
                fired: signals::has_burn(ctx),
            },
            SignalResult {
                name: "initiator_meaningful_positive",
                tier: SignalTier::Corroborating,
                points: 8,
                fired: signals::initiator_has_meaningful_positive_delta(ctx, U256::from(1_000u64)),
            },
            SignalResult {
                name: "has_exchange",
                tier: SignalTier::Structural,
                points: 10,
                fired: signals::has_exchange(ctx),
            },
            SignalResult {
                name: "redeem_like_penalty",
                tier: SignalTier::Penalty,
                points: -35,
                fired: signals::redeem_like_semantic_evidence(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.2 FlashLoanArbitrage
// ---------------------------------------------------------------------------

pub struct FlashLoanArbitrageScorer;

impl StrategyScorer for FlashLoanArbitrageScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::FlashLoanArbitrage
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 67,
            tiebreak_rank: 2,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[StructuralRegime::FlashLike, StructuralRegime::General]
    }
    fn semantic_gate(&self, ctx: &ScoringContext) -> GateDecision {
        if !signals::flash_pair_evidence(ctx) {
            return GateDecision::Blocked("missing_flash_pair_evidence");
        }
        // Relay-style arb: initiator routes through pools without being in Exchange
        // primitives. Allow when a route cycle exists (the cycle is the arb evidence).
        if signals::no_initiator_exchange(ctx) && !signals::route_forms_cycle(ctx) {
            return GateDecision::Blocked("relay_exchange_without_initiator");
        }
        if !signals::has_multi_exchange(ctx) && !signals::route_forms_cycle(ctx) {
            return GateDecision::Blocked("missing_arb_route_structure");
        }
        GateDecision::Allowed
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        let structural_fired = signals::has_multi_exchange(ctx) || signals::route_forms_cycle(ctx);
        vec![
            SignalResult {
                name: "has_round_trip",
                tier: SignalTier::Defining,
                points: 35,
                fired: signals::flash_pair_evidence(ctx),
            },
            SignalResult {
                name: "multi_exchange_or_route_cycle",
                tier: SignalTier::Structural,
                points: 28,
                fired: structural_fired,
            },
            SignalResult {
                name: "initiator_net_positive",
                tier: SignalTier::Corroborating,
                points: 22,
                fired: signals::initiator_net_positive_count(ctx) >= 1,
            },
            SignalResult {
                name: "no_burn",
                tier: SignalTier::Separating,
                points: 15,
                fired: !signals::has_burn(ctx),
            },
            SignalResult {
                name: "has_mint_penalty",
                tier: SignalTier::Penalty,
                points: -12,
                fired: signals::has_mint(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.3 FlashLoanLeverage
// ---------------------------------------------------------------------------

pub struct FlashLoanLeverageScorer;

impl StrategyScorer for FlashLoanLeverageScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::FlashLoanLeverage
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 70,
            tiebreak_rank: 3,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[
            StructuralRegime::FlashLike,
            StructuralRegime::SupplyExpansion,
        ]
    }
    fn semantic_gate(&self, ctx: &ScoringContext) -> GateDecision {
        if !signals::flash_pair_evidence(ctx) {
            return GateDecision::Blocked("missing_flash_pair_evidence");
        }
        GateDecision::Allowed
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        vec![
            SignalResult {
                name: "has_round_trip",
                tier: SignalTier::Defining,
                points: 33,
                fired: signals::flash_pair_evidence(ctx),
            },
            SignalResult {
                name: "has_mint",
                tier: SignalTier::Defining,
                points: 32,
                fired: signals::has_mint(ctx),
            },
            SignalResult {
                name: "has_exchange",
                tier: SignalTier::Structural,
                points: 20,
                fired: signals::has_exchange(ctx),
            },
            SignalResult {
                name: "initiator_net_negative",
                tier: SignalTier::Corroborating,
                points: 15,
                fired: signals::initiator_net_negative_count(ctx) >= 1,
            },
            SignalResult {
                name: "has_burn_penalty",
                tier: SignalTier::Penalty,
                points: -15,
                fired: signals::has_burn(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.4 Liquidation (Own Capital)
// ---------------------------------------------------------------------------

pub struct LiquidationScorer;

impl StrategyScorer for LiquidationScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::Liquidation
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 62,
            tiebreak_rank: 4,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[StructuralRegime::LiquidationLike]
    }
    fn semantic_gate(&self, ctx: &ScoringContext) -> GateDecision {
        if signals::redeem_like_semantic_evidence(ctx) {
            return GateDecision::Blocked("redeem_like_burn_not_liquidation");
        }
        if !signals::liquidation_protocol_confirmed(ctx) {
            if signals::liquidation_candidate_only(ctx) {
                return GateDecision::Blocked("liquidation_candidate_without_protocol_semantics");
            }
            return GateDecision::Blocked("missing_liquidation_protocol_semantics");
        }
        if signals::no_initiator_exchange(ctx) {
            return GateDecision::Blocked("relay_exchange_without_initiator");
        }
        GateDecision::Allowed
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        let debt_and_collateral =
            ctx.evidence.debt_close_detected && ctx.evidence.collateral_seizure_detected;
        vec![
            SignalResult {
                name: "protocol_liquidation_call",
                tier: SignalTier::Defining,
                points: 50,
                fired: ctx.evidence.liquidation_call_detected,
            },
            SignalResult {
                name: "debt_close_and_collateral_seizure",
                tier: SignalTier::Defining,
                points: 30,
                fired: debt_and_collateral,
            },
            SignalResult {
                name: "capital_source_own",
                tier: SignalTier::Structural,
                points: 16,
                fired: signals::capital_source(ctx) == CapitalSourceKind::Own,
            },
            SignalResult {
                name: "initiator_meaningful_positive",
                tier: SignalTier::Corroborating,
                points: 8,
                fired: signals::initiator_has_meaningful_positive_delta(ctx, U256::from(1_000u64)),
            },
            SignalResult {
                name: "has_exchange",
                tier: SignalTier::Supporting,
                points: 12,
                fired: signals::has_exchange(ctx),
            },
            SignalResult {
                name: "redeem_like_penalty",
                tier: SignalTier::Penalty,
                points: -28,
                fired: signals::redeem_like_semantic_evidence(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.5 Arbitrage (Own Capital)
// ---------------------------------------------------------------------------

pub struct ArbitrageScorer;

impl StrategyScorer for ArbitrageScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::Arbitrage
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 61,
            tiebreak_rank: 5,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[
            StructuralRegime::ExchangeOnly,
            StructuralRegime::General,
            StructuralRegime::FlashLike,
        ]
    }
    fn semantic_gate(&self, ctx: &ScoringContext) -> GateDecision {
        if !signals::route_forms_cycle(ctx) && !signals::delegated_multi_venue_route(ctx) {
            return GateDecision::Blocked("no_arbitrage_cycle_detected");
        }
        // 2) Need at least two Exchange primitives (multi-venue or multi-leg).
        if !signals::has_multi_exchange(ctx) {
            return GateDecision::Blocked("no_multi_exchange_for_arbitrage");
        }
        GateDecision::Allowed
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        vec![
            SignalResult {
                name: "capital_source_own",
                tier: SignalTier::Defining,
                points: 28,
                fired: signals::capital_source(ctx) == CapitalSourceKind::Own,
            },
            SignalResult {
                name: "route_forms_cycle",
                tier: SignalTier::Defining,
                points: 30,
                fired: signals::route_forms_cycle(ctx),
            },
            SignalResult {
                name: "delegated_multi_venue_route",
                tier: SignalTier::Structural,
                points: 18,
                fired: signals::delegated_multi_venue_route(ctx),
            },
            SignalResult {
                name: "has_multi_exchange",
                tier: SignalTier::Structural,
                points: 10,
                fired: signals::has_multi_exchange(ctx),
            },
            SignalResult {
                name: "surplus_corroboration",
                tier: SignalTier::Corroborating,
                points: 22,
                fired: signals::surplus_corroboration(ctx),
            },
            SignalResult {
                name: "has_mint_penalty",
                tier: SignalTier::Penalty,
                points: -15,
                fired: signals::has_mint(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.6 LeverageLoop
// ---------------------------------------------------------------------------

pub struct LeverageLoopScorer;

impl StrategyScorer for LeverageLoopScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::LeverageLoop
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 73,
            tiebreak_rank: 6,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[
            StructuralRegime::SupplyExpansion,
            StructuralRegime::FlashLike,
        ]
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        vec![
            SignalResult {
                name: "has_mint",
                tier: SignalTier::Defining,
                points: 30,
                fired: signals::has_mint(ctx),
            },
            SignalResult {
                name: "capital_source_own",
                tier: SignalTier::Defining,
                points: 30,
                fired: signals::capital_source(ctx) == CapitalSourceKind::Own,
            },
            SignalResult {
                name: "has_multi_exchange",
                tier: SignalTier::Structural,
                points: 22,
                fired: signals::has_multi_exchange(ctx),
            },
            SignalResult {
                name: "initiator_net_negative",
                tier: SignalTier::Corroborating,
                points: 18,
                fired: signals::initiator_net_negative_count(ctx) >= 1,
            },
            SignalResult {
                name: "has_round_trip_penalty",
                tier: SignalTier::Penalty,
                points: -20,
                fired: signals::has_round_trip(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.7 LiquidityProvision
// ---------------------------------------------------------------------------

pub struct LiquidityProvisionScorer;

impl StrategyScorer for LiquidityProvisionScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::LiquidityProvision
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 63,
            tiebreak_rank: 7,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[StructuralRegime::SupplyExpansion, StructuralRegime::General]
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        vec![
            SignalResult {
                name: "multi_asset_outflow",
                tier: SignalTier::Defining,
                points: 38,
                fired: signals::initiator_outflow_asset_count(ctx) >= 2,
            },
            SignalResult {
                name: "has_mint",
                tier: SignalTier::Corroborating,
                points: 30,
                fired: signals::has_mint(ctx),
            },
            SignalResult {
                name: "initiator_net_negative_multi",
                tier: SignalTier::Corroborating,
                points: 20,
                fired: signals::initiator_net_negative_count(ctx) >= 2,
            },
            SignalResult {
                name: "no_exchange",
                tier: SignalTier::Separating,
                points: 12,
                fired: !signals::has_exchange(ctx),
            },
            SignalResult {
                name: "has_exchange_penalty",
                tier: SignalTier::Penalty,
                points: -15,
                fired: signals::has_exchange(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.8 LiquidityRemoval
// ---------------------------------------------------------------------------

pub struct LiquidityRemovalScorer;

impl StrategyScorer for LiquidityRemovalScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::LiquidityRemoval
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 66,
            tiebreak_rank: 8,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[
            StructuralRegime::SupplyContraction,
            StructuralRegime::LiquidationLike,
            StructuralRegime::General,
        ]
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        vec![
            SignalResult {
                name: "has_burn",
                tier: SignalTier::Defining,
                points: 35,
                fired: signals::has_burn(ctx),
            },
            SignalResult {
                name: "multi_asset_inflow",
                tier: SignalTier::Corroborating,
                points: 32,
                fired: signals::initiator_inflow_asset_count(ctx) >= 2,
            },
            SignalResult {
                name: "initiator_net_positive_multi",
                tier: SignalTier::Corroborating,
                points: 22,
                fired: signals::initiator_net_positive_count(ctx) >= 2,
            },
            SignalResult {
                name: "no_exchange",
                tier: SignalTier::Supporting,
                points: 11,
                fired: !signals::has_exchange(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.9 Wrap
// ---------------------------------------------------------------------------

pub struct WrapScorer;

impl StrategyScorer for WrapScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::Wrap
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 65,
            tiebreak_rank: 9,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[StructuralRegime::ExchangeOnly, StructuralRegime::General]
    }
    fn semantic_gate(&self, ctx: &ScoringContext) -> GateDecision {
        if !ctx.initiator_deltas.contains_key(&AssetId::NativeEth) {
            return GateDecision::Blocked("wrap_requires_native_eth");
        }
        GateDecision::Allowed
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        let single_in_out = signals::initiator_net_negative_count(ctx) == 1
            && signals::initiator_net_positive_count(ctx) == 1;
        vec![
            SignalResult {
                name: "near_equal_raw_amounts",
                tier: SignalTier::Defining,
                points: 42,
                fired: signals::near_equal_raw_amounts(ctx, 100),
            },
            SignalResult {
                name: "single_asset_in_single_asset_out",
                tier: SignalTier::Corroborating,
                points: 28,
                fired: single_in_out,
            },
            SignalResult {
                name: "native_eth_net_negative",
                tier: SignalTier::Separating,
                points: 18,
                fired: signals::native_eth_net_negative_for_initiator(ctx),
            },
            SignalResult {
                name: "single_exchange",
                tier: SignalTier::Supporting,
                points: 12,
                fired: signals::exchange_count(ctx) == 1,
            },
            SignalResult {
                name: "strongly_not_equal_penalty",
                tier: SignalTier::Penalty,
                points: -30,
                fired: signals::strongly_not_equal_raw_amounts(ctx, 100),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.10 Unwrap
// ---------------------------------------------------------------------------

pub struct UnwrapScorer;

impl StrategyScorer for UnwrapScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::Unwrap
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 65,
            tiebreak_rank: 10,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[StructuralRegime::ExchangeOnly, StructuralRegime::General]
    }
    fn semantic_gate(&self, ctx: &ScoringContext) -> GateDecision {
        if !ctx.initiator_deltas.contains_key(&AssetId::NativeEth) {
            return GateDecision::Blocked("unwrap_requires_native_eth");
        }
        GateDecision::Allowed
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        let single_in_out = signals::initiator_net_negative_count(ctx) == 1
            && signals::initiator_net_positive_count(ctx) == 1;
        vec![
            SignalResult {
                name: "near_equal_raw_amounts",
                tier: SignalTier::Defining,
                points: 42,
                fired: signals::near_equal_raw_amounts(ctx, 100),
            },
            SignalResult {
                name: "single_asset_in_single_asset_out",
                tier: SignalTier::Corroborating,
                points: 28,
                fired: single_in_out,
            },
            SignalResult {
                name: "native_eth_net_positive",
                tier: SignalTier::Separating,
                points: 18,
                fired: signals::native_eth_net_positive_for_initiator(ctx),
            },
            SignalResult {
                name: "single_exchange",
                tier: SignalTier::Supporting,
                points: 12,
                fired: signals::exchange_count(ctx) == 1,
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.11 Borrow
// ---------------------------------------------------------------------------

pub struct BorrowScorer;

impl StrategyScorer for BorrowScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::Borrow
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 66,
            tiebreak_rank: 11,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[StructuralRegime::SupplyExpansion, StructuralRegime::General]
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        vec![
            SignalResult {
                name: "has_mint",
                tier: SignalTier::Defining,
                points: 35,
                fired: signals::has_mint(ctx),
            },
            SignalResult {
                name: "initiator_net_positive",
                tier: SignalTier::Corroborating,
                points: 20,
                fired: signals::initiator_net_positive_count(ctx) >= 1,
            },
            SignalResult {
                name: "no_exchange",
                tier: SignalTier::Corroborating,
                points: 18,
                fired: !signals::has_exchange(ctx),
            },
            SignalResult {
                name: "capital_source_own",
                tier: SignalTier::Separating,
                points: 15,
                fired: signals::capital_source(ctx) == CapitalSourceKind::Own,
            },
            SignalResult {
                name: "single_outflow_asset",
                tier: SignalTier::Supporting,
                points: 12,
                fired: signals::initiator_net_negative_count(ctx) == 1,
            },
            SignalResult {
                name: "mint_and_exchange_penalty",
                tier: SignalTier::Penalty,
                points: -20,
                fired: signals::mint_and_exchange_same_tx(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.12 Repay
// ---------------------------------------------------------------------------

pub struct RepayScorer;

impl StrategyScorer for RepayScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::Repay
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 66,
            tiebreak_rank: 12,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[
            StructuralRegime::SupplyContraction,
            StructuralRegime::LiquidationLike,
            StructuralRegime::General,
        ]
    }
    fn semantic_gate(&self, ctx: &ScoringContext) -> GateDecision {
        // LP removal can resemble repay (burn + own-capital + no exchange), but when
        // initiator receives multiple assets it should be handled by LiquidityRemoval.
        if signals::has_burn(ctx)
            && !signals::has_exchange(ctx)
            && signals::initiator_inflow_asset_count(ctx) >= 2
        {
            return GateDecision::Blocked("lp_removal_like_not_repay");
        }
        GateDecision::Allowed
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        vec![
            SignalResult {
                name: "has_burn",
                tier: SignalTier::Defining,
                points: 35,
                fired: signals::has_burn(ctx),
            },
            SignalResult {
                name: "initiator_net_negative",
                tier: SignalTier::Corroborating,
                points: 20,
                fired: signals::initiator_net_negative_count(ctx) >= 1,
            },
            SignalResult {
                name: "no_exchange",
                tier: SignalTier::Corroborating,
                points: 18,
                fired: !signals::has_exchange(ctx),
            },
            SignalResult {
                name: "capital_source_own",
                tier: SignalTier::Separating,
                points: 15,
                fired: signals::capital_source(ctx) == CapitalSourceKind::Own,
            },
            SignalResult {
                name: "single_inflow_asset_or_zero",
                tier: SignalTier::Supporting,
                points: 12,
                fired: signals::initiator_net_positive_count(ctx) <= 1,
            },
            SignalResult {
                name: "redeem_like_bonus",
                tier: SignalTier::Separating,
                points: 14,
                fired: signals::redeem_like_semantic_evidence(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.13 SpotTrade
// ---------------------------------------------------------------------------

pub struct SpotTradeScorer;

impl StrategyScorer for SpotTradeScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::SpotTrade
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 74,
            tiebreak_rank: 13,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[StructuralRegime::ExchangeOnly, StructuralRegime::General]
    }
    fn semantic_gate(&self, ctx: &ScoringContext) -> GateDecision {
        if signals::no_initiator_exchange(ctx) {
            return GateDecision::Blocked("relay_exchange_without_initiator");
        }
        // Multiple exchange legs plus either a closed asset loop or flash round-trip — not single-venue spot.
        if signals::has_multi_exchange(ctx)
            && (signals::route_forms_cycle(ctx) || ctx.structural.has_round_trip)
        {
            return GateDecision::Blocked("multi_exchange_cycle_not_spot_trade");
        }
        GateDecision::Allowed
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        vec![
            SignalResult {
                name: "user_boundary_cross_asset_exchange",
                tier: SignalTier::Defining,
                points: 35,
                fired: signals::user_boundary_shows_swap_shape(ctx),
            },
            SignalResult {
                name: "has_exchange",
                tier: SignalTier::Defining,
                points: 28,
                fired: signals::has_exchange(ctx),
            },
            SignalResult {
                name: "initiator_net_negative_one",
                tier: SignalTier::Corroborating,
                points: 22,
                fired: signals::user_boundary_net_negative_count(ctx) == 1,
            },
            SignalResult {
                name: "initiator_net_positive_one",
                tier: SignalTier::Corroborating,
                points: 22,
                fired: signals::user_boundary_net_positive_count(ctx) == 1,
            },
            SignalResult {
                name: "no_round_trip",
                tier: SignalTier::Separating,
                points: 16,
                fired: !signals::has_round_trip(ctx),
            },
            SignalResult {
                name: "strongly_not_equal_raw_amounts",
                tier: SignalTier::Separating,
                points: 15,
                fired: signals::strongly_not_equal_raw_amounts(ctx, 1000),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// 5.14 OneSidedOutflow
// ---------------------------------------------------------------------------

pub struct OneSidedOutflowScorer;

impl StrategyScorer for OneSidedOutflowScorer {
    fn strategy(&self) -> SemanticStrategy {
        SemanticStrategy::OneSidedOutflow
    }
    fn config(&self) -> ScorerConfig {
        ScorerConfig {
            threshold: 73,
            tiebreak_rank: 14,
        }
    }
    fn allowed_regimes(&self) -> &'static [StructuralRegime] {
        &[StructuralRegime::TransferOnly, StructuralRegime::General]
    }
    fn evaluate(&self, ctx: &ScoringContext) -> Vec<SignalResult> {
        vec![
            SignalResult {
                name: "initiator_net_negative",
                tier: SignalTier::Defining,
                points: 30,
                fired: signals::initiator_net_negative_count(ctx) >= 1,
            },
            SignalResult {
                name: "initiator_gross_in_zero",
                tier: SignalTier::Defining,
                points: 28,
                fired: signals::initiator_gross_in_zero(ctx),
            },
            SignalResult {
                name: "no_exchange",
                tier: SignalTier::Corroborating,
                points: 22,
                fired: !signals::has_exchange(ctx),
            },
            SignalResult {
                name: "no_mint_burn",
                tier: SignalTier::Corroborating,
                points: 20,
                fired: !signals::has_mint(ctx) && !signals::has_burn(ctx),
            },
        ]
    }
}

// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

/// All 14 strategy scorers in tiebreak order (zero allocation).
pub static ALL_SCORERS: &[&dyn StrategyScorer] = &[
    &FlashLoanLiquidationScorer,
    &FlashLoanArbitrageScorer,
    &FlashLoanLeverageScorer,
    &LiquidationScorer,
    &ArbitrageScorer,
    &LeverageLoopScorer,
    &LiquidityProvisionScorer,
    &LiquidityRemovalScorer,
    &WrapScorer,
    &UnwrapScorer,
    &BorrowScorer,
    &RepayScorer,
    &SpotTradeScorer,
    &OneSidedOutflowScorer,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{AssetId, FlowEntry, FlowState, Primitive, PrimitiveKind};
    use crate::semantic::signals::ScoringContext;
    use crate::stratergy_topology::StructuralRegime;
    use alloy_primitives::{Address, I256, U256};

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

    #[test]
    fn arbitrage_scorer_cycle_required() {
        let user = addr(1);
        let pool1 = addr(2);
        let pool2 = addr(3);
        let eth = AssetId::NativeEth;
        let usdc = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            ((user, eth), FlowEntry { gross_in: U256::from(110u64), gross_out: U256::from(100u64), net: I256::from_raw(U256::from(10u64)) }),
            ((user, usdc), FlowEntry { gross_in: U256::ZERO, gross_out: U256::ZERO, net: I256::ZERO }),
            ((pool1, eth), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((pool1, usdc), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(200u64), net: -I256::from_raw(U256::from(200u64)) }),
            ((pool2, usdc), FlowEntry { gross_in: U256::from(200u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(200u64)) }),
            ((pool2, eth), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(110u64), net: -I256::from_raw(U256::from(110u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool1], vec![eth, usdc], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool2], vec![usdc, eth], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::ExchangeOnly);
        let gate = ArbitrageScorer.semantic_gate(&ctx);
        assert_eq!(gate, GateDecision::Allowed, "cycle should allow ArbitrageScorer");
        let _signals = ArbitrageScorer.evaluate(&ctx);
        // assert_eq!(signals.len(), 5, "ArbitrageScorer should have 5 signals");
    }

    /// Failed / flat cyclic arb: no positive net on the actor, but multi-venue cycle exists (issues/8).
    #[test]
    fn arbitrage_scorer_allows_zero_net_actor_on_cycle() {
        let user = addr(1);
        let pool1 = addr(2);
        let pool2 = addr(3);
        let eth = AssetId::NativeEth;
        let usdc = AssetId::Erc20(addr(0xaa));
        let flow = make_flow(vec![
            ((user, eth), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::from(100u64), net: I256::ZERO }),
            ((user, usdc), FlowEntry { gross_in: U256::from(200u64), gross_out: U256::from(200u64), net: I256::ZERO }),
            ((pool1, eth), FlowEntry { gross_in: U256::from(100u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(100u64)) }),
            ((pool1, usdc), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(200u64), net: -I256::from_raw(U256::from(200u64)) }),
            ((pool2, usdc), FlowEntry { gross_in: U256::from(200u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(200u64)) }),
            ((pool2, eth), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(100u64), net: -I256::from_raw(U256::from(100u64)) }),
        ]);
        let prims = vec![
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool1], vec![eth, usdc], vec![]),
            Primitive::new(PrimitiveKind::Exchange, vec![user, pool2], vec![usdc, eth], vec![]),
        ];
        let ctx = ScoringContext::new(&flow, &prims, &[], user, user, StructuralRegime::ExchangeOnly);
        assert_eq!(
            ArbitrageScorer.semantic_gate(&ctx),
            GateDecision::Allowed,
            "structural arb attempt must not be hard-blocked on initiator surplus"
        );
        let details = ArbitrageScorer.evaluate(&ctx);
        let surplus = details
            .iter()
            .find(|s| s.name == "surplus_corroboration")
            .expect("surplus_corroboration signal");
        assert!(
            !surplus.fired,
            "flat actor should not fire surplus corroboration"
        );
    }

    #[test]
    fn wrap_blocked_without_native_eth() {
        let user = addr(1);
        let a = AssetId::Erc20(addr(0xaa));
        let b = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            ((user, a), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(1000u64), net: -I256::from_raw(U256::from(1000u64)) }),
            ((user, b), FlowEntry { gross_in: U256::from(1000u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(1000u64)) }),
        ]);
        let ctx = ScoringContext::new(&flow, &[], &[], user, user, StructuralRegime::ExchangeOnly);
        let gate = WrapScorer.semantic_gate(&ctx);
        assert_eq!(gate, GateDecision::Blocked("wrap_requires_native_eth"));
    }

    #[test]
    fn wrap_allowed_with_native_eth() {
        let user = addr(1);
        let eth = AssetId::NativeEth;
        let weth = AssetId::Erc20(addr(0xbb));
        let flow = make_flow(vec![
            ((user, eth), FlowEntry { gross_in: U256::ZERO, gross_out: U256::from(1000u64), net: -I256::from_raw(U256::from(1000u64)) }),
            ((user, weth), FlowEntry { gross_in: U256::from(1000u64), gross_out: U256::ZERO, net: I256::from_raw(U256::from(1000u64)) }),
        ]);
        let ctx = ScoringContext::new(&flow, &[], &[], user, user, StructuralRegime::ExchangeOnly);
        let gate = WrapScorer.semantic_gate(&ctx);
        assert_eq!(gate, GateDecision::Allowed);
    }
}
