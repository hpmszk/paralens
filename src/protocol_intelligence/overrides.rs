//! Override system — post-scoring corrections using protocol intelligence.
//!
//! Runs AFTER the structural scoring pipeline and applies high-confidence
//! corrections that structural inference alone cannot determine.
//! Overrides never fire for unknown protocols — they only activate when
//! protocol-level evidence is conclusive.

use crate::engine::AssetId;
use crate::semantic::scorer::{ClassificationConfidence, StrategyResult};
use crate::semantic::signals::ScoringContext;
use crate::SemanticStrategy;

use super::{is_receipt_token, ProtocolAction, ProtocolIntelligence};

/// Apply protocol-level overrides to the scoring result.
///
/// Returns a modified `StrategyResult` with corrections applied.
/// The original result is consumed and returned (possibly modified).
pub fn apply_overrides(
    mut result: StrategyResult,
    intel: &ProtocolIntelligence,
    ctx: &ScoringContext,
) -> StrategyResult {
    // Override 1: Protocol-confirmed liquidation forces Liquidation label
    if let Some(ProtocolAction::Liquidation) = intel.action {
        result = apply_liquidation_override(result, ctx);
    }

    // Override 2: Router-only normalization — apply only when all known protocol
    // roles in this transaction are routers (no lending/vault/staking known roles).
    if intel.has_only_router_roles() {
        result = apply_router_normalization(result, intel);
    }

    // Override 3: Receipt token correction — suppress flash loan false positives
    // when receipt tokens are involved in round-trips.
    if intel.has_receipt_tokens {
        result = apply_receipt_token_fix(result, ctx);
    }

    result
}

/// Force Liquidation label when protocol action is conclusively a liquidation.
fn apply_liquidation_override(mut result: StrategyResult, ctx: &ScoringContext) -> StrategyResult {
    let is_flash = crate::semantic::signals::is_true_flash_loan(ctx);
    let target_strategy = if is_flash {
        SemanticStrategy::FlashLoanLiquidation
    } else {
        SemanticStrategy::Liquidation
    };

    if result.label == Some(target_strategy) {
        result.confidence = ClassificationConfidence::High;
        return result;
    }

    result.label = Some(target_strategy);
    result.confidence = ClassificationConfidence::High;
    result.ambiguous = false;
    result.ambiguity_reasons.retain(|r| {
        *r != "liquidation_without_protocol_confirmation"
            && *r != "flash_liquidation_without_protocol_confirmation"
            && *r != "narrative_economic_mismatch"
    });

    let existing_score = result
        .all_scores
        .iter()
        .find(|s| s.strategy == target_strategy)
        .map(|s| s.score)
        .unwrap_or(100);
    result.primary = Some(crate::semantic::scorer::ActivatedStrategy {
        strategy: target_strategy,
        score: existing_score.max(100),
        activation_strength: existing_score.max(100) - 62,
    });

    result
}

/// When routers are detected, downgrade arbitrage/flash strategies that may be
/// misclassifying aggregator multi-hop swaps.
fn apply_router_normalization(
    mut result: StrategyResult,
    intel: &ProtocolIntelligence,
) -> StrategyResult {
    let router_addrs = intel.router_addresses();
    if router_addrs.is_empty() {
        return result;
    }

    match result.label {
        Some(SemanticStrategy::Arbitrage | SemanticStrategy::FlashLoanArbitrage) => {
            if result.confidence == ClassificationConfidence::High {
                result.confidence = ClassificationConfidence::Medium;
            }
            if !result.ambiguity_reasons.contains(&"router_involvement_detected") {
                result.ambiguity_reasons.push("router_involvement_detected");
            }
        }
        _ => {}
    }

    result
}

/// When receipt tokens are detected, suppress flash loan classification that
/// was triggered by vault/staking deposit-withdraw cycles.
fn apply_receipt_token_fix(mut result: StrategyResult, ctx: &ScoringContext) -> StrategyResult {
    let is_flash_strategy = matches!(
        result.label,
        Some(
            SemanticStrategy::FlashLoanArbitrage
            | SemanticStrategy::FlashLoanLeverage
            | SemanticStrategy::FlashLoanLiquidation
        )
    );

    if !is_flash_strategy {
        return result;
    }

    let round_trip_assets: Vec<AssetId> = ctx
        .primitives
        .iter()
        .filter(|p| p.kind == crate::engine::PrimitiveKind::RoundTripSameAsset)
        .flat_map(|p| p.involved_assets.iter().copied())
        .collect();

    let receipt_in_round_trip = round_trip_assets.iter().any(|a| {
        if let AssetId::Erc20(addr) = a {
            is_receipt_token(addr)
        } else {
            false
        }
    });

    if receipt_in_round_trip {
        let fallback = result
            .activated
            .iter()
            .filter(|a| {
                !matches!(
                    a.strategy,
                    SemanticStrategy::FlashLoanArbitrage
                        | SemanticStrategy::FlashLoanLeverage
                        | SemanticStrategy::FlashLoanLiquidation
                )
            })
            .max_by(|a, b| {
                a.activation_strength
                    .cmp(&b.activation_strength)
                    .then_with(|| a.strategy.cmp(&b.strategy))
            })
            .cloned();

        if let Some(fb) = fallback {
            result.label = Some(fb.strategy);
            result.primary = Some(fb);
            result.confidence = ClassificationConfidence::Medium;
        } else {
            result.label = None;
            result.primary = None;
            result.confidence = ClassificationConfidence::Low;
            result.ambiguous = true;
        }

        if !result.ambiguity_reasons.contains(&"receipt_token_flash_suppressed") {
            result.ambiguity_reasons.push("receipt_token_flash_suppressed");
        }
    }

    result
}
