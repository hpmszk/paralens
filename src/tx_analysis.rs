//! Canonical assembled view of a processed transaction (Phase 5).
//!
//! This module performs **pure data assembly** only: it slots existing L6/L7 outputs into one
//! struct. It does not classify, score, or price. The shape follows the `TxAnalysis` direction in
//! `issues/5.md`; fields still use today's `SemanticClassification` / `TransactionClass` types until
//! those are narrowed in later phases.

use alloy_primitives::{Address, B256};

use crate::engine::{
    ExecutionOutcome, FlowState, GasAccounting, Primitive, RawTransaction, Transfer,
};
use crate::pnl::derived::{compute_derived, DerivedMetrics};
use crate::pnl::TransactionPnL;
use crate::semantic::SemanticClassification;
use crate::stratergy_topology::TransactionClass;

/// Identity and block context for a transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxIdentity {
    pub tx_hash: B256,
    pub block_number: u64,
    pub initiator: Address,
    /// Set when the ingest path provides chain id (e.g. future `RawTransaction` field).
    pub chain_id: Option<u64>,
    /// Wall-clock block time when known from L7 pricing metadata.
    pub block_timestamp: Option<u64>,
}

/// L0–L4 engine artifacts. Passed **with** [`TxAnalysis`] to analytics/evidence serializers; not part
/// of the narrowed analysis bundle.
#[derive(Clone, Debug)]
pub struct EngineOutput {
    pub flow: FlowState,
    pub transfers: Vec<Transfer>,
    pub primitives: Vec<Primitive>,
}

impl EngineOutput {
    pub fn new(flow: FlowState, transfers: Vec<Transfer>, primitives: Vec<Primitive>) -> Self {
        Self {
            flow,
            transfers,
            primitives,
        }
    }
}

/// Single bundle passed toward decision and API layers.
#[derive(Clone, Debug)]
pub struct TxAnalysis {
    pub identity: TxIdentity,
    pub outcome: ExecutionOutcome,
    /// L1 gas metadata (not part of value-flow); used by PnL, derived metrics, evidence API.
    pub gas: GasAccounting,
    pub tx_class: TransactionClass,
    pub semantic: SemanticClassification,
    /// Present after the async L7 path; `None` for L6-only assembly.
    pub pnl: Option<TransactionPnL>,
}

impl TxAnalysis {
    /// Build from raw tx + pipeline outputs. No logic beyond copying fields.
    ///
    /// `block_timestamp` is taken from `pnl` when it is non-zero.
    pub fn assemble(
        raw: &RawTransaction,
        outcome: &ExecutionOutcome,
        gas: &GasAccounting,
        tx_class: &TransactionClass,
        semantic: &SemanticClassification,
        pnl: Option<&TransactionPnL>,
    ) -> Self {
        let block_timestamp = pnl
            .map(|p| p.block_timestamp)
            .filter(|&t| t != 0);
        Self {
            identity: TxIdentity {
                tx_hash: raw.hash,
                block_number: raw.block_number,
                initiator: raw.from,
                chain_id: Some(1), // Default to mainnet
                block_timestamp,
            },
            outcome: outcome.clone(),
            gas: gas.clone(),
            tx_class: tx_class.clone(),
            semantic: semantic.clone(),
            pnl: pnl.cloned(),
        }
    }

    /// Layer 8 derived metrics when L7 [`TransactionPnL`] is present; otherwise `None`.
    #[inline]
    pub fn derived_metrics(&self) -> Option<DerivedMetrics> {
        self.pnl.as_ref().map(|p| compute_derived(p, &self.semantic, &self.gas, &self.outcome))
    }

    /// Get canonical strategy unifying semantic_strategy, capital_source, and composite flag.
    pub fn strategy(&self) -> Option<Strategy> {
        self.semantic
            .semantic_strategy
            .as_ref()
            .map(|label| Strategy {
                label: *label,
                funding: self.semantic.economic_meta.capital_source,
                is_composite: self.semantic.strategy_result.composite,
            })
    }

    /// Get canonical confidence unifying intent_confidence, strategy_confidence, and decision_ambiguous.
    pub fn confidence(&self) -> Confidence {
        Confidence {
            score: self.semantic.intent_confidence,
            tier: match self.semantic.strategy_result.confidence {
                crate::ClassificationConfidence::High => ConfidenceTier::High,
                crate::ClassificationConfidence::Medium => ConfidenceTier::Medium,
                crate::ClassificationConfidence::Low => ConfidenceTier::Low,
            },
            degraded: self.semantic.decision_ambiguous,
        }
    }

    /// Get canonical economics unifying PnL fields with computed net_usd.
    pub fn economics(&self) -> Option<Economics> {
        let p = self.pnl.as_ref()?;
        let derived = self.derived_metrics()?;
        let roi = if derived.roi_decimal.is_finite() {
            Some(derived.roi_decimal)
        } else {
            None
        };
        let capital_efficiency = if derived.gas_efficiency_ratio.is_finite() {
            Some(derived.gas_efficiency_ratio)
        } else {
            None
        };
        Some(Economics {
            strategy_net_after_costs_usd: p.strategy_net_after_costs_usd,
            atomic_profit_usd: p.atomic_profit_usd,
            gas_cost_usd: p.gas_cost_usd,
            flash_fees_usd: p.flash_loan_fees_usd,
            net_usd: p.strategy_net_after_costs_usd,
            roi,
            capital_efficiency,
            execution_quality: None,
        })
    }
}

/// Canonical strategy type unifying intent, funding source, and composition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strategy {
    pub label: crate::SemanticStrategy,
    pub funding: crate::CapitalSourceKind,
    pub is_composite: bool,
}

/// Canonical confidence type unifying intent, strategy, and ambiguity state.
#[derive(Clone, Debug, PartialEq)]
pub struct Confidence {
    pub score: f64,
    pub tier: ConfidenceTier,
    pub degraded: bool,
}

/// Canonical economics type with computed net_usd and efficiency metrics.
#[derive(Clone, Debug, PartialEq)]
pub struct Economics {
    /// L7 strategy net after gas and (when applicable) flash fees.
    pub strategy_net_after_costs_usd: f64,
    /// Atomic / closed-loop surplus when meaningful; `None` for typical swaps and position changes.
    pub atomic_profit_usd: Option<f64>,
    pub gas_cost_usd: f64,
    pub flash_fees_usd: f64,
    /// Same as `strategy_net_after_costs_usd` (costs already netted in L7).
    pub net_usd: f64,
    pub roi: Option<f64>,
    pub capital_efficiency: Option<f64>,
    pub execution_quality: Option<f64>,
}

/// Confidence tier for canonical type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfidenceTier {
    High,
    Medium,
    Low,
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{GasAccounting, PrimitiveKind};
    use crate::semantic::{
        EconomicMeta, EconomicSummary, Intent, SemanticClassification, StrategyResult,
    };
    use crate::{
        ClassificationConfidence, CompositeComplexity, ExecutionGraphMetadata, StrategyClassification,
        StructuralRegime, SupplyEffect, TopologyKind,
    };
    use alloy_primitives::Address;

    #[test]
    fn assemble_round_trip_identity() {
        let raw = RawTransaction {
            hash: B256::from([7u8; 32]),
            block_number: 12_345,
            tx_index: 0,
            from: Address::from([1u8; 20]),
            to: None,
            value: alloy_primitives::U256::ZERO,
            gas_used: alloy_primitives::U256::ZERO,
            effective_gas_price: alloy_primitives::U256::ZERO,
            base_fee: None,
            miner: None,
            status: 1,
            logs: vec![],
            traces: vec![],
        };
        let outcome = ExecutionOutcome::Success {
            gas_used: alloy_primitives::U256::ZERO,
        };
        let tx_class = TransactionClass::SystemOperation(
            crate::SystemOperationKind::EmptyCall,
        );
        let semantic = SemanticClassification {
            primitive: PrimitiveKind::Unclassified,
            initiator: raw.from,
            effective_initiator: raw.from,
            user_boundary_address: raw.from,
            user_boundary_confidence: 1.0,
            user_boundary_derivation: crate::semantic::UserBoundaryDerivationKind::SignerIsActor,
            semantic_strategy: None,
            structural_profile: StrategyClassification {
                topology: TopologyKind::PureTransfer,
                outcome: crate::OutcomeKind::Neutral,
                supply: SupplyEffect::None,
                regime: StructuralRegime::General,
            },
            execution_graph: ExecutionGraphMetadata {
                component_count: 0,
                largest_component_size: 0,
                has_cycle: false,
                relay_like_addresses: vec![],
            },
            strategy_result: StrategyResult {
                label: None,
                primary: None,
                activated: vec![],
                all_scores: vec![],
                evidence_breakdown: vec![],
                composite: false,
                composite_complexity: CompositeComplexity::None,
                hybrid: false,
                ambiguous: false,
                confidence: ClassificationConfidence::High,
                ambiguity_reasons: vec![],
            },
            decision_confidence: ClassificationConfidence::High,
            decision_ambiguous: false,
            decision_ambiguity_reasons: vec![],
            economic_meta: EconomicMeta {
                capital_source: crate::CapitalSourceKind::Own,
                debt_lifecycle: crate::DebtLifecycle::None,
                market_interaction: crate::MarketInteraction::None,
                liquidity_interaction: crate::LiquidityInteraction::None,
            },
            counterparty_addresses: vec![],
            economic_summary: EconomicSummary::default(),
            economic_narrative: crate::EconomicNarrative {
                strategy: crate::StrategyDimensions {
                    funding_strategy: crate::FundingStrategy::None,
                    capital_model: crate::CapitalModel {
                        borrowed_capital: false,
                        external_capital_required: false,
                        atomic_closure: false,
                    },
                    supply_effect: crate::NarrativeSupplyEffect::None,
                },
                route: vec![],
                profit: vec![],
                liquidation_shaped: false,
            },
            block_miner: None,
            intent: Intent::Unknown,
            intent_confidence: 0.0,
            label_source: crate::LabelSource::Scorer,
            state_score_agreement: crate::LabelAgreement::Neither,
            economic_state_strategy: None,
            scorer_strategy: None,
            economic_state_confidence: 0.0,
            arbitration_reason_codes: vec![],
            tx_roles: crate::TransactionRoles::fallback(raw.from),
        };
        let a = TxAnalysis::assemble(
            &raw,
            &outcome,
            &GasAccounting::default(),
            &tx_class,
            &semantic,
            None,
        );
        assert_eq!(a.identity.tx_hash, raw.hash);
        assert_eq!(a.identity.block_number, 12_345);
        assert_eq!(a.identity.initiator, raw.from);
        assert!(a.pnl.is_none());
        assert_eq!(a.semantic.intent, Intent::Unknown);
        assert!(a.derived_metrics().is_none());
    }

    #[test]
    fn tx_analysis_canonical_helpers_compute_expected_values() {
        let raw = RawTransaction {
            hash: B256::from([7u8; 32]),
            block_number: 12_345,
            tx_index: 0,
            from: Address::from([1u8; 20]),
            to: None,
            value: alloy_primitives::U256::ZERO,
            gas_used: alloy_primitives::U256::ZERO,
            effective_gas_price: alloy_primitives::U256::ZERO,
            base_fee: None,
            miner: None,
            status: 1,
            logs: vec![],
            traces: vec![],
        };
        let outcome = ExecutionOutcome::Success {
            gas_used: alloy_primitives::U256::ZERO,
        };
        let gas = GasAccounting {
            gas_used: alloy_primitives::U256::ZERO,
            base_fee: None,
            priority_fee_per_gas: alloy_primitives::U256::ZERO,
            proposer_reward: alloy_primitives::U256::ZERO,
            burned_base_fee: alloy_primitives::U256::ZERO,
        };

        let semantic = SemanticClassification {
            primitive: PrimitiveKind::Unclassified,
            initiator: raw.from,
            effective_initiator: raw.from,
            user_boundary_address: raw.from,
            user_boundary_confidence: 1.0,
            user_boundary_derivation: crate::semantic::UserBoundaryDerivationKind::SignerIsActor,
            semantic_strategy: Some(crate::SemanticStrategy::FlashLoanArbitrage),
            structural_profile: StrategyClassification {
                topology: TopologyKind::PureTransfer,
                outcome: crate::OutcomeKind::Neutral,
                supply: SupplyEffect::None,
                regime: StructuralRegime::General,
            },
            execution_graph: ExecutionGraphMetadata {
                component_count: 0,
                largest_component_size: 0,
                has_cycle: false,
                relay_like_addresses: vec![],
            },
            strategy_result: StrategyResult {
                label: None,
                primary: None,
                activated: vec![],
                all_scores: vec![],
                evidence_breakdown: vec![],
                composite: true,
                composite_complexity: CompositeComplexity::None,
                hybrid: false,
                ambiguous: false,
                confidence: ClassificationConfidence::High,
                ambiguity_reasons: vec![],
            },
            decision_confidence: ClassificationConfidence::High,
            decision_ambiguous: true,
            decision_ambiguity_reasons: vec![],
            economic_meta: EconomicMeta {
                capital_source: crate::CapitalSourceKind::Flash,
                debt_lifecycle: crate::DebtLifecycle::None,
                market_interaction: crate::MarketInteraction::None,
                liquidity_interaction: crate::LiquidityInteraction::None,
            },
            counterparty_addresses: vec![],
            economic_summary: EconomicSummary::default(),
            economic_narrative: crate::EconomicNarrative {
                strategy: crate::StrategyDimensions {
                    funding_strategy: crate::FundingStrategy::None,
                    capital_model: crate::CapitalModel {
                        borrowed_capital: false,
                        external_capital_required: false,
                        atomic_closure: false,
                    },
                    supply_effect: crate::NarrativeSupplyEffect::None,
                },
                route: vec![],
                profit: vec![],
                liquidation_shaped: false,
            },
            block_miner: None,
            intent: Intent::Unknown,
            intent_confidence: 0.85,
            label_source: crate::LabelSource::Scorer,
            state_score_agreement: crate::LabelAgreement::Neither,
            economic_state_strategy: None,
            scorer_strategy: Some(crate::SemanticStrategy::FlashLoanArbitrage),
            economic_state_confidence: 0.0,
            arbitration_reason_codes: vec![],
            tx_roles: crate::TransactionRoles::fallback(raw.from),
        };

        let pnl = crate::pnl::types::TransactionPnL {
            block_number: 12_345,
            block_timestamp: 1_700_000_000,
            net_balance_change_usd: 0.0,
            strategy_net_after_costs_usd: 94.0,
            atomic_profit_usd: Some(94.0),
            execution_pnl_usd: 0.0,
            unrealized_pnl_usd: 0.0,
            execution_capital_deployed_usd: 200.0,
            is_closed_cycle: true,
            gas_cost_usd: 5.0,
            flash_loan_fees_usd: 1.0,
            proposer_payment_usd: 0.0,
            per_asset_net: vec![],
            contains_open_exposure: false,
            contains_new_debt: false,
            valuation_confidence: crate::pnl::types::ValuationConfidence {
                tier: crate::pnl::types::ConfidenceTier::High,
                score: 0.95,
            },
            valuation_warnings: vec![],
            net_flow_usd: 0.0,
            trusted_flow_usd: 0.0,
            untrusted_flow_usd: 0.0,
        };

        let analysis = TxAnalysis::assemble(
            &raw,
            &outcome,
            &gas,
            &crate::TransactionClass::SystemOperation(crate::SystemOperationKind::Other),
            &semantic,
            Some(&pnl),
        );

        assert_eq!(analysis.identity.chain_id, Some(1));

        let strategy = analysis.strategy().expect("expected strategy");
        assert_eq!(strategy.label, crate::SemanticStrategy::FlashLoanArbitrage);
        assert_eq!(strategy.funding, crate::CapitalSourceKind::Flash);
        assert!(strategy.is_composite);

        let confidence = analysis.confidence();
        assert_eq!(confidence.score, 0.85);
        assert_eq!(confidence.tier, ConfidenceTier::High);
        assert!(confidence.degraded);

        let economics = analysis.economics().expect("expected economics");
        assert_eq!(economics.net_usd, 94.0);
    }
}
