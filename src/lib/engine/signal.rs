//! Behavior signal schema (Purpose §12).

use serde::{Deserialize, Serialize};

/// Output topic for behavior signals.
pub const SIGNALS_BEHAVIOR_TOPIC: &str = "signals.behavior.v1";

/// Behavior signal emitted when a rule triggers.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BehaviorSignal {
    pub entity: String,
    pub rule_id: String,
    pub score: f64,
    pub window: String,
    pub evidence_refs: Vec<String>,
    pub timestamp: i64,
}
