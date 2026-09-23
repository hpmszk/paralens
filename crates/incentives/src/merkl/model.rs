//! Typed Merkl API payloads.
//!
//! Numbers arrive from the API in three shapes — quoted integer strings
//! (`"470000000000000000000000"`), bare JSON integers, and bare JSON decimals
//! (`62000103.02245547`). Every one of them is captured as
//! [`serde_json::value::RawValue`] and parsed from its **raw text**, because
//! `serde_json` would otherwise route any non-integer through `f64` before this
//! crate ever sees it, silently spending the precision the integral promises.

use alloy_primitives::U256;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::value::RawValue;

/// Parse a JSON scalar's raw text into an exact [`Decimal`].
///
/// Accepts a quoted string, a bare integer, or a bare decimal, with or without
/// an exponent. Rejects anything it cannot represent exactly rather than
/// rounding.
pub fn decimal_from_json_text(text: &str) -> Result<Decimal, DecimalParseError> {
    let trimmed = text.trim();
    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(trimmed);
    if unquoted.is_empty() || unquoted == "null" {
        return Err(DecimalParseError(text.to_string()));
    }
    if unquoted.contains(['e', 'E']) {
        return Decimal::from_scientific(unquoted).map_err(|_| DecimalParseError(text.to_string()));
    }
    Decimal::from_str_exact(unquoted).map_err(|_| DecimalParseError(text.to_string()))
}

/// Scale a raw token amount by its decimals, exactly.
///
/// Returns `None` when the value exceeds [`Decimal`]'s range, so an
/// astronomically-denominated token produces a refusal rather than a wrapped
/// number.
#[must_use]
pub fn u256_to_decimal_scaled(value: U256, decimals: u8) -> Option<Decimal> {
    let mantissa = Decimal::from_str_exact(&value.to_string()).ok()?;
    let divisor = Decimal::from_str_exact(&format!("1{}", "0".repeat(decimals as usize))).ok()?;
    mantissa.checked_div(divisor)
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cannot parse `{0}` as an exact decimal")]
pub struct DecimalParseError(String);

fn decimal_from_raw<'de, D>(deserializer: D) -> Result<Decimal, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Box::<RawValue>::deserialize(deserializer)?;
    decimal_from_json_text(raw.get()).map_err(serde::de::Error::custom)
}

fn optional_decimal_from_raw<'de, D>(deserializer: D) -> Result<Option<Decimal>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<Box<RawValue>>::deserialize(deserializer)?;
    match raw {
        None => Ok(None),
        Some(raw) => match decimal_from_json_text(raw.get()) {
            Ok(value) => Ok(Some(value)),
            // An explicit JSON `null` is "not reported", not a parse failure.
            Err(_) if raw.get().trim() == "null" => Ok(None),
            Err(error) => Err(serde::de::Error::custom(error)),
        },
    }
}

fn u256_from_raw<'de, D>(deserializer: D) -> Result<U256, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Box::<RawValue>::deserialize(deserializer)?;
    let text = raw.get().trim();
    let unquoted = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(text);
    U256::from_str_radix(unquoted, 10).map_err(serde::de::Error::custom)
}

/// One campaign, as Merkl reports it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignRow {
    pub campaign_id: String,
    pub compute_chain_id: u64,
    pub distribution_chain_id: u64,
    #[serde(rename = "type")]
    pub kind: String,
    pub opportunity_id: String,
    /// Total reward budget in the reward token's base units.
    #[serde(deserialize_with = "u256_from_raw")]
    pub amount: U256,
    pub start_timestamp: i64,
    pub end_timestamp: i64,
    #[serde(default, deserialize_with = "optional_decimal_from_raw")]
    pub daily_rewards: Option<Decimal>,
    pub creator_address: Option<String>,
    pub reward_token: Option<TokenRow>,
    /// The rule specification. Kept as raw JSON so an unrecognized shape can be
    /// digested and refused rather than silently coerced into a known one.
    pub params: Option<Box<RawValue>>,
}

impl CampaignRow {
    /// Whether this campaign's active window strictly overlaps `other`'s.
    ///
    /// Strict on purpose: Merkl re-ups most programs as back-to-back weekly
    /// epochs where one window's `end` equals the next window's `start`. Those
    /// are sequential, not concurrent, and must not trip the R1 scope check.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.start_timestamp < other.end_timestamp && other.start_timestamp < self.end_timestamp
    }

    #[must_use]
    pub fn duration_seconds(&self) -> i64 {
        (self.end_timestamp - self.start_timestamp).max(0)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenRow {
    pub address: String,
    pub symbol: Option<String>,
    pub decimals: u8,
    #[serde(default, deserialize_with = "optional_decimal_from_raw")]
    pub price: Option<Decimal>,
}

/// One opportunity — the pool or vault a campaign incentivizes.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpportunityRow {
    pub id: String,
    pub chain_id: u64,
    #[serde(rename = "type")]
    pub kind: String,
    pub identifier: String,
    pub name: String,
    pub status: String,
    #[serde(default, deserialize_with = "optional_decimal_from_raw")]
    pub tvl: Option<Decimal>,
    #[serde(default, deserialize_with = "optional_decimal_from_raw")]
    pub apr: Option<Decimal>,
    #[serde(default, deserialize_with = "optional_decimal_from_raw")]
    pub native_apr: Option<Decimal>,
    #[serde(default, deserialize_with = "optional_decimal_from_raw")]
    pub daily_rewards: Option<Decimal>,
    #[serde(default)]
    pub tokens: Vec<TokenRow>,
}

/// One daily TVL observation.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TvlRecord {
    /// Unix seconds, arriving as a quoted string.
    pub timestamp: String,
    #[serde(deserialize_with = "decimal_from_raw")]
    pub total: Decimal,
    #[serde(default, deserialize_with = "optional_decimal_from_raw")]
    pub avg: Option<Decimal>,
    #[serde(default, deserialize_with = "optional_decimal_from_raw")]
    pub min: Option<Decimal>,
    #[serde(default, deserialize_with = "optional_decimal_from_raw")]
    pub max: Option<Decimal>,
}

impl TvlRecord {
    /// The observation's timestamp, or `None` when unparseable.
    #[must_use]
    pub fn unix_seconds(&self) -> Option<i64> {
        self.timestamp.trim().parse().ok()
    }

    /// Prefer the day's average over its closing total: the metric is a time
    /// integral, and the average is the better estimator of the day's area.
    #[must_use]
    pub fn representative(&self) -> Decimal {
        self.avg.unwrap_or(self.total)
    }
}

/// One recipient's accrual, as Merkl reports it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewardRow {
    pub recipient: String,
    #[serde(deserialize_with = "u256_from_raw")]
    pub amount: U256,
    #[serde(deserialize_with = "u256_from_raw")]
    pub claimed: U256,
    #[serde(deserialize_with = "u256_from_raw")]
    pub pending: U256,
    pub reason: Option<String>,
    pub reward_token_address: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_shape_the_api_emits() {
        assert_eq!(
            decimal_from_json_text("\"470000000000000000000000\"").expect("quoted int"),
            Decimal::from_str_exact("470000000000000000000000").expect("d")
        );
        assert_eq!(
            decimal_from_json_text("62000103.02245547").expect("bare decimal"),
            Decimal::from_str_exact("62000103.02245547").expect("d")
        );
        assert_eq!(
            decimal_from_json_text("4.75").expect("apr"),
            Decimal::from_str_exact("4.75").expect("d")
        );
        assert!(decimal_from_json_text("1.5e3").is_ok());
        assert!(decimal_from_json_text("null").is_err());
        assert!(decimal_from_json_text("").is_err());
    }

    #[test]
    fn full_precision_survives_deserialization() {
        // The whole point of RawValue: this value is not representable as an
        // f64, so a plain `Decimal` deserialize would silently round it.
        #[derive(Deserialize)]
        struct Holder {
            #[serde(deserialize_with = "decimal_from_raw")]
            v: Decimal,
        }
        let holder: Holder =
            serde_json::from_str(r#"{"v": 62000103.022455471234}"#).expect("parse");
        assert_eq!(
            holder.v,
            Decimal::from_str_exact("62000103.022455471234").expect("d")
        );
    }

    #[test]
    fn u256_amounts_scale_exactly() {
        let raw = U256::from_str_radix("470000000000000000000000", 10).expect("u256");
        assert_eq!(
            u256_to_decimal_scaled(raw, 18).expect("scaled"),
            Decimal::from_str_exact("470000").expect("d")
        );
    }

    fn campaign(start: i64, end: i64) -> CampaignRow {
        CampaignRow {
            campaign_id: format!("{start}-{end}"),
            compute_chain_id: 1,
            distribution_chain_id: 1,
            kind: "AAVE_SUPPLY".into(),
            opportunity_id: "op".into(),
            amount: U256::ZERO,
            start_timestamp: start,
            end_timestamp: end,
            daily_rewards: None,
            creator_address: None,
            reward_token: None,
            params: None,
        }
    }

    #[test]
    fn back_to_back_epochs_do_not_overlap() {
        // Real shape: Merkl re-ups weekly, so end == next start. Treating that
        // as concurrent would refuse almost every campaign in the market.
        let first = campaign(1789084800, 1789689600);
        let second = campaign(1789689600, 1790294400);
        assert!(!first.overlaps(&second));
        assert!(!second.overlaps(&first));
    }

    #[test]
    fn genuinely_concurrent_campaigns_overlap() {
        let first = campaign(1789084800, 1790294400);
        let second = campaign(1789689600, 1790899200);
        assert!(first.overlaps(&second));
        assert!(second.overlaps(&first));
    }
}

/// Sum a campaign's rewards per recipient, largest first.
///
/// **Merkl returns one row per `(recipient, reason)`, not one per recipient.**
/// A single address rewarded on two legs of the same campaign comes back twice,
/// and every consumer here previously treated those as two participants. That
/// is wrong in three separate ways, all of them quiet:
///
/// * **Concentration is understated.** A whale split across two rows looks like
///   two smaller holders — and concentration is the headline behavioral figure.
/// * **Capital is double-counted.** The address's chain state is read once per
///   row and added to the running total each time, inflating independent
///   capital and understating the effective cost.
/// * **Verify mode would manufacture a divergence.** The claimed side sums both
///   rows correctly while the derived side adds the same reconstructed balance
///   twice, so every renormalized share in the run shifts.
///
/// Addresses are matched case-insensitively — Merkl returns them checksummed,
/// but nothing guarantees one casing per campaign. The first spelling seen is
/// kept, so the output still parses as an address.
///
/// Rows whose amount will not scale are dropped rather than counted as zero; a
/// zero reward is a real value and must not stand in for an unreadable one.
#[must_use]
pub fn aggregate_rewards(rows: &[RewardRow], decimals: u8) -> Vec<(String, Decimal)> {
    use std::collections::BTreeMap;

    let mut totals: BTreeMap<String, (String, Decimal)> = BTreeMap::new();
    for row in rows {
        let Some(amount) = u256_to_decimal_scaled(row.amount, decimals) else {
            continue;
        };
        let key = row.recipient.to_ascii_lowercase();
        let entry = totals
            .entry(key)
            .or_insert_with(|| (row.recipient.clone(), Decimal::ZERO));
        entry.1 += amount;
    }

    let mut out: Vec<(String, Decimal)> = totals.into_values().collect();
    // Largest reward first, ties broken by address so the order — and every
    // hash downstream of it — is deterministic.
    out.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    out
}

#[cfg(test)]
mod aggregate_tests {
    use super::*;

    fn row(recipient: &str, amount: u64) -> RewardRow {
        RewardRow {
            recipient: recipient.to_string(),
            amount: U256::from(amount),
            claimed: U256::ZERO,
            pending: U256::ZERO,
            reason: None,
            reward_token_address: None,
        }
    }

    #[test]
    fn rows_for_one_recipient_are_summed_not_counted_twice() {
        // The live shape: 100 rows, 99 distinct recipients, one address twice.
        let rows = vec![row("0xAAA", 60), row("0xBBB", 30), row("0xAAA", 10)];
        let out = aggregate_rewards(&rows, 0);
        assert_eq!(out.len(), 2, "two participants, not three");
        assert_eq!(out[0], ("0xAAA".to_string(), Decimal::from(70)));
        assert_eq!(out[1], ("0xBBB".to_string(), Decimal::from(30)));
    }

    #[test]
    fn splitting_a_whale_across_rows_no_longer_hides_it() {
        // Before aggregation this read as three 20% holders behind one 40%
        // holder; it is actually a 60% holder.
        let split = vec![
            row("0xWHALE", 20),
            row("0xWHALE", 20),
            row("0xWHALE", 20),
            row("0xOTHER", 40),
        ];
        let out = aggregate_rewards(&split, 0);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].0, "0xWHALE");
        assert_eq!(out[0].1, Decimal::from(60));
    }

    #[test]
    fn casing_does_not_split_one_address_into_two() {
        let rows = vec![row("0xAbCd", 10), row("0xabcd", 5)];
        let out = aggregate_rewards(&rows, 0);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1, Decimal::from(15));
        assert_eq!(out[0].0, "0xAbCd", "the first spelling is kept");
    }

    #[test]
    fn ordering_is_deterministic_across_equal_amounts() {
        let a = aggregate_rewards(&[row("0xBBB", 10), row("0xAAA", 10)], 0);
        let b = aggregate_rewards(&[row("0xAAA", 10), row("0xBBB", 10)], 0);
        assert_eq!(a, b);
        assert_eq!(a[0].0, "0xAAA");
    }

    #[test]
    fn decimals_are_applied_before_summing() {
        let rows = vec![row("0xAAA", 1_500_000), row("0xAAA", 500_000)];
        let out = aggregate_rewards(&rows, 6);
        assert_eq!(out[0].1, Decimal::from(2));
    }

    #[test]
    fn an_empty_set_yields_no_recipients() {
        assert!(aggregate_rewards(&[], 18).is_empty());
    }
}
