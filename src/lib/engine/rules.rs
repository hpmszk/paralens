//! Rule config and evaluation.

use crate::engine::signal::BehaviorSignal;
use rust_decimal::Decimal;
use std::str::FromStr;

/// In-code rule config (can be loaded from DB).
#[derive(Clone, Debug)]
pub struct RuleConfig {
    pub rule_id: String,
    pub version: String,
    pub window: String,
    pub window_secs: i64,
    pub severity_min: f64,
    pub severity_max: f64,
    pub enabled: bool,
}

impl RuleConfig {
    pub fn rule_key(&self) -> String {
        format!("{}_{}", self.rule_id, self.version.replace('.', "_"))
    }
}

/// Parse window string (e.g. "1h", "24h") to seconds.
pub fn parse_window_secs(window: &str) -> i64 {
    let s = window.trim().to_lowercase();
    if s.ends_with('h') {
        let n: i64 = s.trim_end_matches('h').parse().unwrap_or(1);
        n * 3600
    } else if s.ends_with('d') {
        let n: i64 = s.trim_end_matches('d').parse().unwrap_or(1);
        n * 86400
    } else {
        3600
    }
}

/// Evaluate SWAP_FREQ rule: high transfer count in window -> score.
/// Count actions in window; score = min(severity_max, severity_min + (count - threshold) * 0.1).
fn eval_swap_freq(
    rule: &RuleConfig,
    count: usize,
    evidence_refs: Vec<String>,
    now_secs: i64,
    entity: &str,
) -> Option<BehaviorSignal> {
    const THRESHOLD: usize = 10;
    if count < THRESHOLD {
        return None;
    }
    let excess = (count - THRESHOLD) as f64;
    let score = (rule.severity_min + excess * 0.05).min(rule.severity_max);
    Some(BehaviorSignal {
        entity: entity.to_owned(),
        rule_id: rule.rule_key(),
        score,
        window: rule.window.clone(),
        evidence_refs,
        timestamp: now_secs,
    })
}

/// Evaluate all enabled rules for the given windowed actions. Returns signals that fire.
pub fn evaluate_rules(
    rules: &[RuleConfig],
    entity: &str,
    actions_in_window: &[(i64, String)],
    now_secs: i64,
) -> Vec<BehaviorSignal> {
    let mut signals = Vec::new();
    let evidence_refs: Vec<String> = actions_in_window.iter().map(|(_, tx)| tx.clone()).collect();
    let count = actions_in_window.len();
    for rule in rules {
        if !rule.enabled {
            continue;
        }
        if rule.rule_id == "SWAP_FREQ" {
            if let Some(sig) = eval_swap_freq(rule, count, evidence_refs.clone(), now_secs, entity)
            {
                signals.push(sig);
            }
        }
    }
    signals
}

/// Build RuleConfig from DB row (RuleMetadata).
pub fn rule_config_from_metadata(
    rule_id: &str,
    version: &str,
    _description: Option<&str>,
    window: &str,
    severity_min: Decimal,
    severity_max: Decimal,
    enabled: bool,
) -> RuleConfig {
    RuleConfig {
        rule_id: rule_id.to_owned(),
        version: version.to_owned(),
        window: window.to_owned(),
        window_secs: parse_window_secs(window),
        severity_min: f64::from_str(severity_min.to_string().as_str()).unwrap_or(0.6),
        severity_max: f64::from_str(severity_max.to_string().as_str()).unwrap_or(0.9),
        enabled,
    }
}
