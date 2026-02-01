//! API response contract (Purpose §17).

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct BehaviorSummary {
    pub entity: String,
    pub timeframe: String,
    pub risk_level: String,
    pub confidence: f64,
    pub tags: Vec<Tag>,
    pub clusters: Vec<serde_json::Value>,
    pub explainability: Explainability,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Tag {
    pub tag: String,
    pub score: f64,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Explainability {
    pub rules: Vec<String>,
    pub evidence: Vec<String>,
}
