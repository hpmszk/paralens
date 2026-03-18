//! Validation layer: enforces tier schemas, summary constraints, value invariants.

use thiserror::Error;

use crate::product_api::contract::*;

const SUMMARY_MAX_LEN: usize = 120;
const VALUE_TOLERANCE: f64 = 1e-6;

#[derive(Error, Debug)]
pub enum ValidationError {
    #[error("summary exceeds {SUMMARY_MAX_LEN} chars: {0}")]
    SummaryTooLong(usize),
    #[error("value.net_usd ({net}) != sum(components) ({sum})")]
    ValueInvariantViolation { net: f64, sum: f64 },
    #[error("tier {tier} has forbidden field or missing required field: {msg}")]
    TierSchemaViolation { tier: u8, msg: String },
}

/// Validate product response before returning. Fail fast on violations.
pub fn validate_product_response(r: &ProductTxResponse) -> Result<(), ValidationError> {
    // Summary length
    if r.summary.len() > SUMMARY_MAX_LEN {
        return Err(ValidationError::SummaryTooLong(r.summary.len()));
    }

    // Value invariant: net_usd ≈ sum(components)
    let sum = r.value.components.asset_flow_usd
        + r.value.components.gas_usd
        + r.value.components.protocol_fees_usd
        + r.value.components.other_fees_usd;
    if (r.value.net_usd - sum).abs() > VALUE_TOLERANCE {
        return Err(ValidationError::ValueInvariantViolation {
            net: r.value.net_usd,
            sum,
        });
    }

    // Tier consistency
    if r.complexity_tier < 1 || r.complexity_tier > 4 {
        return Err(ValidationError::TierSchemaViolation {
            tier: r.complexity_tier,
            msg: "complexity_tier must be 1–4".to_string(),
        });
    }

    match (&r.details, r.complexity_tier) {
        (TierDetails::Tier1(_), 1) => {}
        (TierDetails::Tier2(_), 2) => {}
        (TierDetails::Tier3(_), 3) => {}
        (TierDetails::Tier4(_), 4) => {}
        (d, t) => {
            return Err(ValidationError::TierSchemaViolation {
                tier: t,
                msg: format!(
                    "details variant {:?} does not match complexity_tier {}",
                    match d {
                        TierDetails::Tier1(_) => "Tier1",
                        TierDetails::Tier2(_) => "Tier2",
                        TierDetails::Tier3(_) => "Tier3",
                        TierDetails::Tier4(_) => "Tier4",
                    },
                    r.complexity_tier
                ),
            });
        }
    }

    Ok(())
}
