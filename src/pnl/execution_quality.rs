//! Execution quality metrics scaffold.
//!
//! STEP 1 SCAFFOLD ONLY:
//! - No computation logic.
//! - Not wired into existing outputs.
//! This type is additive and can be populated in later phases
//! without changing any existing DTO fields.

/// Execution quality metrics as outlined in the roadmap table.
///
/// All fields are optional to allow explicit `None` plus reason codes
/// when data is unavailable or a metric is not computed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExecutionQuality {
    /// Metric 1 — Price improvement vs reference (bps).
    pub price_improvement_bps: Option<f64>,
    /// Metric 2 — Realized slippage vs pre-trade quote (bps).
    pub realized_slippage_bps: Option<f64>,
    /// Metric 4 — Liquidity utilization ratio.
    pub liquidity_utilization_ratio: Option<f64>,
    /// Metric 7 — Gas-to-gross-alpha ratio.
    pub gas_to_gross_alpha_ratio: Option<f64>,
    /// Metric 8 — Net alpha retention (%).
    pub net_alpha_retention_pct: Option<f64>,
    /// Metric 9 — Capital efficiency (return on peak capital at risk).
    pub capital_efficiency: Option<f64>,
    /// Metric 10 — Gas competitiveness percentile within block.
    pub gas_competitiveness_percentile: Option<f64>,
    /// Optional machine-readable reason codes for missing metrics.
    pub reason_codes: Vec<String>,
}

