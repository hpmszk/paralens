//! Serializable projection of a risk [`Assessment`] for delivery (API, alerts,
//! audit trail). Keeps the pure risk types free of presentation concerns and
//! gives a stable, snake-cased JSON shape an operator dashboard can consume.

use serde::{Deserialize, Serialize};

use super::risk::{Assessment, Severity, Verdict};

/// The full Tripwire output for one transaction: the pre-sign verdict, the
/// always-present plain-English feed entry, and any high-precision alerts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TripwireReport {
    /// "sign" | "caution" | "block" — the Gatekeeper decision.
    pub verdict: String,
    pub feed: FeedReport,
    pub alerts: Vec<AlertReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedReport {
    pub watched: String,
    pub intent_kind: String,
    pub headline: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_usd: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertReport {
    pub rule: String,
    pub severity: String,
    pub title: String,
    pub reason: String,
    pub evidence: Vec<String>,
}

fn verdict_str(v: Verdict) -> &'static str {
    match v {
        Verdict::Sign => "sign",
        Verdict::Caution => "caution",
        Verdict::Block => "block",
    }
}

fn severity_str(s: Severity) -> &'static str {
    match s {
        Severity::Caution => "caution",
        Severity::Critical => "critical",
    }
}

impl TripwireReport {
    /// Build the delivery projection from a completed assessment.
    #[must_use]
    pub fn from_assessment(assessment: &Assessment) -> Self {
        Self {
            verdict: verdict_str(assessment.verdict()).to_string(),
            feed: FeedReport {
                watched: format!("{:#x}", assessment.feed.watched),
                intent_kind: format!("{:?}", assessment.feed.intent_kind),
                headline: assessment.feed.headline.clone(),
                net_usd: assessment.feed.net_usd_display.clone(),
                notes: assessment.feed.notes.clone(),
            },
            alerts: assessment
                .alerts
                .iter()
                .map(|a| AlertReport {
                    rule: a.rule.as_str().to_string(),
                    severity: severity_str(a.severity).to_string(),
                    title: a.title.clone(),
                    reason: a.reason.clone(),
                    evidence: a.evidence.clone(),
                })
                .collect(),
        }
    }
}
