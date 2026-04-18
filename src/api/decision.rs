//! Target decision API shape from `issues/5.md` §4 — pure projection from [`crate::TxAnalysis`]
//! and [`crate::decision::TxDecisionView`] (no extra classification).

use serde::Serialize;

use crate::decision::{ActionType, RankedSignals, SignalKind, TxDecisionView};
use crate::semantic::Intent;
use crate::semantic::SemanticStrategy;
use crate::stratergy_topology::{TransactionClass, TopologyKind};
use crate::TxAnalysis;

#[derive(Clone, Debug, Serialize)]
pub struct DecisionResponse {
    pub tx_hash: String,
    pub chain_id: u64,
    pub block_number: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_timestamp: Option<u64>,
    pub status: TxStatus,
    pub tx_class: TxClassLabel,
    pub intent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strategy: Option<String>,
    pub topology: String,
    pub confidence: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_score_agreement: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_attribution_confidence: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub arbitration_reason_codes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub economics: Option<EconSummary>,
    pub action: Action,
    pub category: DecisionCategory,
    pub reason: String,
    pub signals: Vec<SignalItem>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TxStatus {
    Success,
    Reverted,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TxClassLabel {
    Economic,
    SystemOperation,
}

#[derive(Clone, Debug, Serialize)]
pub struct EconSummary {
    pub capital_deployed_usd: f64,
    pub strategy_net_after_costs_usd: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub atomic_profit_usd: Option<f64>,
    pub gas_usd: f64,
    pub net_usd: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Ignore,
    Monitor,
    Alert,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionCategory {
    Risk,
    Opportunity,
    Neutral,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKindLabel {
    Risk,
    Opportunity,
    Anomaly,
}

#[derive(Clone, Debug, Serialize)]
pub struct SignalItem {
    #[serde(rename = "type")]
    pub kind: SignalKindLabel,
    pub strength: f64,
    pub title: String,
}

pub(crate) fn tx_hash_hex(h: alloy_primitives::B256) -> String {
    format!("0x{}", hex::encode(h.as_slice()))
}

pub(crate) fn intent_label(i: Intent) -> &'static str {
    match i {
        Intent::Transfer => "transfer",
        Intent::Swap => "swap",
        Intent::Bridge => "bridge",
        Intent::ProvideLiquidity => "provide_liquidity",
        Intent::WithdrawLiquidity => "withdraw_liquidity",
        Intent::Borrow => "borrow",
        Intent::Repay => "repay",
        Intent::ManagePosition => "manage_position",
        Intent::Extract => "extract",
        Intent::Unknown => "unknown",
    }
}

pub(crate) fn strategy_label(s: SemanticStrategy) -> &'static str {
    match s {
        SemanticStrategy::SpotTrade => "spot_trade",
        SemanticStrategy::LiquidityProvision => "liquidity_provision",
        SemanticStrategy::LiquidityRemoval => "liquidity_removal",
        SemanticStrategy::Borrow => "borrow",
        SemanticStrategy::Repay => "repay",
        SemanticStrategy::LeverageLoop => "leverage_loop",
        SemanticStrategy::OneSidedOutflow => "one_sided_outflow",
        SemanticStrategy::Wrap => "wrap",
        SemanticStrategy::Unwrap => "unwrap",
        SemanticStrategy::Arbitrage => "arbitrage",
        SemanticStrategy::FlashLoanArbitrage => "flash_loan_arbitrage",
        SemanticStrategy::Liquidation => "liquidation",
        SemanticStrategy::FlashLoanLiquidation => "flash_loan_liquidation",
        SemanticStrategy::FlashLoanLeverage => "flash_loan_leverage",
    }
}

pub(crate) fn topology_label(class: &TransactionClass) -> String {
    match class {
        TransactionClass::EconomicStrategy(s) => match s.topology {
            TopologyKind::PureTransfer => "pure_transfer",
            TopologyKind::MultiTransfer => "multi_transfer",
            TopologyKind::SingleExchange => "single_exchange",
            TopologyKind::MultiExchange => "multi_exchange",
            TopologyKind::RoundTrip => "round_trip",
            TopologyKind::Complex => "complex",
        }
        .to_string(),
        TransactionClass::SystemOperation(_) => "system_operation".to_string(),
    }
}

fn decision_category(signals: &RankedSignals) -> DecisionCategory {
    let mut best_kind = signals.primary.kind;
    let mut best_strength = signals.primary.strength;
    for s in &signals.secondary {
        if s.strength > best_strength {
            best_strength = s.strength;
            best_kind = s.kind;
        }
    }
    match best_kind {
        SignalKind::Risk | SignalKind::Anomaly => DecisionCategory::Risk,
        SignalKind::Opportunity => DecisionCategory::Opportunity,
        SignalKind::Context => DecisionCategory::Neutral,
    }
}

fn map_action(a: ActionType) -> Action {
    match a {
        ActionType::Ignore => Action::Ignore,
        ActionType::Monitor => Action::Monitor,
        ActionType::RiskAlert => Action::Alert,
    }
}

fn map_signal_kind(k: SignalKind) -> Option<SignalKindLabel> {
    match k {
        SignalKind::Risk => Some(SignalKindLabel::Risk),
        SignalKind::Opportunity => Some(SignalKindLabel::Opportunity),
        SignalKind::Anomaly => Some(SignalKindLabel::Anomaly),
        SignalKind::Context => None,
    }
}

fn collect_signals_filtered(signals: &RankedSignals, max: Option<usize>) -> Vec<SignalItem> {
    let mut out: Vec<SignalItem> = Vec::new();
    if let Some(k) = map_signal_kind(signals.primary.kind) {
        out.push(SignalItem {
            kind: k,
            strength: signals.primary.strength,
            title: signals.primary.title.clone(),
        });
    }
    for s in &signals.secondary {
        if let Some(k) = map_signal_kind(s.kind) {
            out.push(SignalItem {
                kind: k,
                strength: s.strength,
                title: s.title.clone(),
            });
        }
    }
    out.sort_by(|a, b| {
        b.strength
            .partial_cmp(&a.strength)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if let Some(n) = max {
        out.truncate(n);
    }
    out
}

fn build_signals(signals: &RankedSignals) -> Vec<SignalItem> {
    collect_signals_filtered(signals, Some(3))
}

/// All ranked signals for analytics (§5), excluding `Context`, sorted by strength.
pub fn all_decision_signals(signals: &RankedSignals) -> Vec<SignalItem> {
    collect_signals_filtered(signals, None)
}

/// Serialize the §4 decision DTO. Classification confidence uses L6 `intent_confidence`.
pub fn serialize_decision(analysis: &TxAnalysis, view: &TxDecisionView) -> DecisionResponse {
    let (tx_class, economics) = match &analysis.tx_class {
        TransactionClass::SystemOperation(_) => {
            (TxClassLabel::SystemOperation, None)
        }
        TransactionClass::EconomicStrategy(_) => {
            let econ = analysis.economics().map(|e| EconSummary {
                capital_deployed_usd: analysis.pnl.as_ref().map(|p| p.execution_capital_deployed_usd).unwrap_or(0.0),
                strategy_net_after_costs_usd: e.strategy_net_after_costs_usd,
                atomic_profit_usd: e.atomic_profit_usd,
                gas_usd: e.gas_cost_usd,
                net_usd: e.net_usd,
            });
            (TxClassLabel::Economic, econ)
        }
    };

    let strategy = analysis
        .strategy()
        .map(|s| strategy_label(s.label).to_string());

    DecisionResponse {
        tx_hash: tx_hash_hex(analysis.identity.tx_hash),
        chain_id: analysis.identity.chain_id.unwrap_or(1),
        block_number: analysis.identity.block_number,
        block_timestamp: analysis.identity.block_timestamp,
        status: if analysis.outcome.is_success() {
            TxStatus::Success
        } else {
            TxStatus::Reverted
        },
        tx_class,
        intent: intent_label(analysis.semantic.intent).to_string(),
        strategy,
        topology: topology_label(&analysis.tx_class),
        confidence: analysis.confidence().score,
        label_source: Some(match analysis.semantic.label_source {
            crate::LabelSource::Scorer => "scorer",
            crate::LabelSource::EconomicState => "economic_state",
            crate::LabelSource::ScorerFallback => "scorer_fallback",
        }
        .to_string()),
        state_score_agreement: Some(match analysis.semantic.state_score_agreement {
            crate::LabelAgreement::Match => "match",
            crate::LabelAgreement::Conflict => "conflict",
            crate::LabelAgreement::StateOnly => "state_only",
            crate::LabelAgreement::ScorerOnly => "scorer_only",
            crate::LabelAgreement::Neither => "neither",
        }
        .to_string()),
        actor_attribution_confidence: Some(analysis.semantic.user_boundary_confidence),
        arbitration_reason_codes: analysis.semantic.arbitration_reason_codes.clone(),
        economics,
        action: map_action(view.final_decision.action),
        category: decision_category(&view.signals),
        reason: view.final_decision.reasoning.clone(),
        signals: build_signals(&view.signals),
    }
}
