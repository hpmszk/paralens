#[derive(Clone, Debug)]
pub struct DecisionCalibrationConfig {
    pub risk_alert_threshold: f64,
    pub monitor_opportunity_threshold: f64,
    pub ignore_threshold: f64,
    pub edge_opportunity_min: f64,
    pub edge_alpha_min: f64,
    pub rollback_risk_alert_rate: f64,
    pub confidence_cap_partial: f64,
    pub confidence_cap_sparse: f64,
    pub confidence_floor_coherent: f64,
    pub low_confidence_role_threshold: f64,
    pub rollout_name: String,
    pub policy_profile_version: String,
}

impl Default for DecisionCalibrationConfig {
    fn default() -> Self {
        Self {
            risk_alert_threshold: 0.70,
            monitor_opportunity_threshold: 0.55,
            ignore_threshold: 0.25,
            edge_opportunity_min: 0.58,
            edge_alpha_min: 0.50,
            rollback_risk_alert_rate: 0.35,
            confidence_cap_partial: 0.72,
            confidence_cap_sparse: 0.58,
            confidence_floor_coherent: 0.20,
            low_confidence_role_threshold: 0.50,
            rollout_name: "phase1_baseline".to_string(),
            policy_profile_version: "v2".to_string(),
        }
    }
}

impl DecisionCalibrationConfig {
    pub fn from_env() -> Self {
        let mut config = Self::default();
        if let Ok(v) = std::env::var("DECISION_RISK_ALERT_THRESHOLD") {
            if let Ok(parsed) = v.parse::<f64>() {
                config.risk_alert_threshold = parsed.clamp(0.0, 1.0);
            }
        }
        if let Ok(v) = std::env::var("DECISION_MONITOR_OPPORTUNITY_THRESHOLD") {
            if let Ok(parsed) = v.parse::<f64>() {
                config.monitor_opportunity_threshold = parsed.clamp(0.0, 1.0);
            }
        }
        if let Ok(v) = std::env::var("DECISION_IGNORE_THRESHOLD") {
            if let Ok(parsed) = v.parse::<f64>() {
                config.ignore_threshold = parsed.clamp(0.0, 1.0);
            }
        }
        if let Ok(v) = std::env::var("DECISION_EDGE_OPPORTUNITY_MIN") {
            if let Ok(parsed) = v.parse::<f64>() {
                config.edge_opportunity_min = parsed.clamp(0.0, 1.0);
            }
        }
        if let Ok(v) = std::env::var("DECISION_EDGE_ALPHA_MIN") {
            if let Ok(parsed) = v.parse::<f64>() {
                config.edge_alpha_min = parsed.clamp(0.0, 1.0);
            }
        }
        if let Ok(v) = std::env::var("DECISION_ROLLBACK_RISK_ALERT_RATE") {
            if let Ok(parsed) = v.parse::<f64>() {
                config.rollback_risk_alert_rate = parsed.clamp(0.0, 1.0);
            }
        }
        if let Ok(v) = std::env::var("DECISION_CONFIDENCE_CAP_PARTIAL") {
            if let Ok(parsed) = v.parse::<f64>() {
                config.confidence_cap_partial = parsed.clamp(0.0, 1.0);
            }
        }
        if let Ok(v) = std::env::var("DECISION_CONFIDENCE_CAP_SPARSE") {
            if let Ok(parsed) = v.parse::<f64>() {
                config.confidence_cap_sparse = parsed.clamp(0.0, 1.0);
            }
        }
        if let Ok(v) = std::env::var("DECISION_CONFIDENCE_FLOOR_COHERENT") {
            if let Ok(parsed) = v.parse::<f64>() {
                config.confidence_floor_coherent = parsed.clamp(0.0, 1.0);
            }
        }
        if let Ok(v) = std::env::var("DECISION_LOW_CONFIDENCE_ROLE_THRESHOLD") {
            if let Ok(parsed) = v.parse::<f64>() {
                config.low_confidence_role_threshold = parsed.clamp(0.0, 1.0);
            }
        }
        if let Ok(v) = std::env::var("DECISION_ROLLOUT_NAME") {
            if !v.trim().is_empty() {
                config.rollout_name = v;
            }
        }
        if let Ok(v) = std::env::var("DECISION_POLICY_PROFILE_VERSION") {
            if !v.trim().is_empty() {
                config.policy_profile_version = v;
            }
        }
        config
    }
}
