use alloy_primitives::Address;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CanonicalIntent {
    Transfer,
    Swap,
    Bridge,
    ProvideLiquidity,
    WithdrawLiquidity,
    Borrow,
    Repay,
    PositionManage,
    Extract,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowPattern {
    SimpleTransfer,
    SwapFlow,
    RoundTrip,
    Composite,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StrategyClass {
    TransferLike,
    SwapLike,
    PositionManagement,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WalletPersona {
    Retail,
    SmartMoney,
    Whale,
    Bot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolRole {
    Dex,
    Aggregator,
    Bridge,
    Lending,
    Staking,
    Vault,
    Router,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolIdentity {
    Known,
    Inferred,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProtocolRoleEntry {
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_name: Option<String>,
    pub identity: ProtocolIdentity,
    pub role: ProtocolRole,
    pub confidence: f64,
    pub evidence: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PersonaClassification {
    pub persona: WalletPersona,
    pub confidence: f64,
    pub degraded_mode: bool,
    pub degraded_reasons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreBand {
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionMode {
    FullContext,
    PartialContext,
    SemanticOnly,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TxScores {
    pub risk: f64,
    pub raw_opportunity: f64,
    pub adjusted_opportunity: f64,
    pub anomaly: f64,
    pub confidence_penalty: f64,
    pub degraded_reasons: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    Risk,
    Opportunity,
    Anomaly,
    Context,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DecisionSignal {
    pub kind: SignalKind,
    pub title: String,
    pub description: String,
    pub strength: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RankedSignals {
    pub primary: DecisionSignal,
    pub secondary: Vec<DecisionSignal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionType {
    RiskAlert,
    Monitor,
    Ignore,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FinalDecision {
    pub action: ActionType,
    pub confidence: f64,
    pub priority: u8,
    pub reasoning: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DecisionViewObservability {
    pub mode: DecisionMode,
    pub missing_inputs: Vec<String>,
    pub score_band: ScoreBand,
    pub confidence_cap_applied: bool,
    pub confidence_cap_reason: Option<String>,
    pub no_edge_frequency_counter: u8,
    pub confidence_cap_hit_counter: u8,
    pub rollback_recommended: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeClass {
    None,
    Weak,
    Copyable,
    HighConviction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureMode {
    None,
    GasLoss,
    SlippageBleed,
    ValuationUncertain,
    NoAlpha,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EconomicVerdict {
    pub has_edge: bool,
    pub edge_class: EdgeClass,
    pub failure_mode: FailureMode,
    pub verdict_confidence: f64,
    pub evidence: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TxDecisionView {
    pub intent: CanonicalIntent,
    pub flow_pattern: FlowPattern,
    pub strategy_class: StrategyClass,
    pub persona: PersonaClassification,
    pub protocol_roles: Vec<ProtocolRoleEntry>,
    pub scores: TxScores,
    pub alpha_strength: f64,
    pub economic_verdict: EconomicVerdict,
    pub signals: RankedSignals,
    pub final_decision: FinalDecision,
    pub observability: DecisionViewObservability,
}

pub fn addr_hex(addr: &Address) -> String {
    format!("0x{}", hex::encode(addr.as_slice()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_intent_serializes_snake_case() {
        let json = serde_json::to_string(&CanonicalIntent::ProvideLiquidity).unwrap();
        assert_eq!(json, "\"provide_liquidity\"");
    }

    #[test]
    fn action_type_serializes_snake_case() {
        let json = serde_json::to_string(&ActionType::RiskAlert).unwrap();
        assert_eq!(json, "\"risk_alert\"");
    }

    #[test]
    fn tx_scores_serializes_with_contract_fields() {
        let scores = TxScores {
            risk: 0.5,
            raw_opportunity: 0.4,
            adjusted_opportunity: 0.6,
            anomaly: 0.2,
            confidence_penalty: 0.1,
            degraded_reasons: vec!["missing_derived".to_string()],
        };
        let json = serde_json::to_string(&scores).unwrap();
        assert!(json.contains("\"raw_opportunity\":0.4"));
        assert!(json.contains("\"adjusted_opportunity\":0.6"));
    }
}
