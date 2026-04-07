//! Thin HTTP-style DTOs and serializers (`issues/5.md` §4–5). Pure projection from [`crate::TxAnalysis`]
//! plus existing decision output where needed — no new classification.
//!
//! **Intent strings** follow [`crate::semantic::Intent`] snake_case (e.g. `provide_liquidity`), not the
//! legacy `api_views` vocabulary (`add_liquidity`). Migrate callers when switching off `DecisionApiResponse`.

mod analytics;
mod decision;
mod evidence;

pub use analytics::{
    serialize_analytics, AnalyticsResponse, AssetItem, CounterpartyItem, ExecutionQualityBlock,
    FullEconomics, GasDetail, RouteItem, StructuralDetail,
};
pub use decision::{
    all_decision_signals, serialize_decision, Action, DecisionCategory, DecisionResponse,
    EconSummary, SignalItem, SignalKindLabel, TxClassLabel, TxStatus,
};
pub use evidence::{
    serialize_evidence, EvidenceExecutionGraph, EvidenceGas, EvidencePnl, EvidencePrimitive,
    EvidenceRegistryIntent, EvidenceResponse, EvidenceTransfer,
};
