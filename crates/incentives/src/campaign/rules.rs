//! Scoring-rule validation — default-deny.

use serde_json::value::RawValue;
use serde_json::Value;

use crate::determinism::{content_id, ContentId};
use crate::refusal::IncentiveRefusals;
use crate::refusal::{Refusal, RefusalReason, Subject};

/// Compute methods known to distribute strictly in proportion to time-weighted
/// contribution — the only regime in which `reward_share == contribution_share`
/// holds, and therefore the only one derive mode may model.
///
/// Every campaign type surveyed on Ethereum and Base (`AAVE_SUPPLY`,
/// `ERC20LOGPROCESSOR`, `MORPHOCOLLATERAL`, Morpho vault supply) reports this
/// one value. A new method must arrive as a fixture, not as a wrong number.
pub const SUPPORTED_COMPUTE_METHODS: &[&str] = &["genericTimeWeighted"];

/// What the campaign's `params` says about how rewards are scored.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ScoringRules {
    pub compute_method: Option<String>,
    /// A hook gates eligibility on chain state — for example a health-factor
    /// ceiling. Reward shares then already exclude ineligible periods, so the
    /// derived position is *eligible* gross and understates the true position.
    pub eligibility_gated: bool,
    pub blacklist_len: usize,
    pub whitelist_len: usize,
    /// Rewards may be forwarded through vaults to end users, in which case a
    /// recipient need not hold the incentivized asset directly.
    pub forwarding_enabled: bool,
    pub distribution_method: Option<String>,
    pub distribution_mode: Option<String>,
    /// Morpho Blue market id, when the campaign names one.
    ///
    /// An identifier, not a measurement — the same standing as the token
    /// address verify mode takes from the opportunity. It selects *which*
    /// market to read; every number then comes off the chain.
    pub market_id: Option<String>,
    /// The token the campaign names in `params.targetToken`, when it is a
    /// well-formed address: the aToken for `AAVE_SUPPLY`, the collateral token
    /// for `MORPHOCOLLATERAL`, the loan token for Morpho supply and borrow.
    /// Like `market_id`, an identifier that selects what to read.
    pub target_token: Option<String>,
    /// Decimals Merkl publishes for the target, collateral and loan tokens.
    /// Display metadata for a position's base units — never an input to a
    /// computed figure, which stays in base units throughout.
    pub target_decimals: Option<u8>,
    pub collateral_decimals: Option<u8>,
    pub loan_decimals: Option<u8>,
    /// Content id of the raw `params`. Recorded on every run so the first
    /// sighting of a new shape becomes a fixture rather than a silent change.
    pub params_digest: ContentId,
}

/// A token's decimals as Merkl publishes them: a string (`"18"`) in every
/// campaign surveyed, accepted as a number too. Anything outside `u8`, or not
/// an integer, is absent rather than coerced.
fn decimals(value: &Value, key: &str) -> Option<u8> {
    let field = value.get(key)?;
    field
        .as_u64()
        .or_else(|| {
            field
                .as_str()
                .and_then(|text| text.trim().parse::<u64>().ok())
        })
        .and_then(|n| u8::try_from(n).ok())
}

impl ScoringRules {
    /// Parse `params` without judging it. Absent params yield a fully unknown
    /// rule set, which [`Self::refusals`] then rejects.
    #[must_use]
    pub fn parse(params: Option<&RawValue>) -> Self {
        let Some(raw) = params else {
            return Self::unknown(ContentId::from_raw("blake3:absent"));
        };
        let digest = content_id(&raw).unwrap_or_else(|_| ContentId::from_raw("blake3:unhashable"));
        let Ok(value) = serde_json::from_str::<Value>(raw.get()) else {
            return Self::unknown(digest);
        };

        let compute_method = value
            .get("computeScoreParameters")
            .and_then(|p| p.get("computeMethod"))
            .and_then(Value::as_str)
            .map(str::to_owned);

        let distribution = value.get("distributionMethodParameters");
        let distribution_method = distribution
            .and_then(|d| d.get("distributionMethod"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let distribution_mode = distribution
            .and_then(|d| d.get("distributionSettings"))
            .and_then(|s| s.get("mode"))
            .and_then(Value::as_str)
            .map(str::to_owned);

        // A hook that references a health factor gates eligibility on chain
        // state; that is the shape the flagship Aave/USDe campaign uses.
        let eligibility_gated = value
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|hooks| {
                hooks
                    .iter()
                    .any(|hook| hook.get("healthFactorThreshold").is_some())
            });

        let list_len = |key: &str| value.get(key).and_then(Value::as_array).map_or(0, Vec::len);

        Self {
            compute_method,
            eligibility_gated,
            blacklist_len: list_len("blacklist"),
            whitelist_len: list_len("whitelist"),
            forwarding_enabled: value
                .get("forwardingEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            distribution_method,
            distribution_mode,
            market_id: value
                .get("market")
                .and_then(Value::as_str)
                .filter(|id| id.len() == 66 && id.starts_with("0x"))
                .map(str::to_owned),
            target_token: value
                .get("targetToken")
                .and_then(Value::as_str)
                .filter(|address| address.parse::<alloy_primitives::Address>().is_ok())
                .map(str::to_owned),
            target_decimals: decimals(&value, "decimalsTargetToken"),
            collateral_decimals: decimals(&value, "decimalsCollateralToken"),
            loan_decimals: decimals(&value, "decimalsLoanToken"),
            params_digest: digest,
        }
    }

    fn unknown(params_digest: ContentId) -> Self {
        Self {
            compute_method: None,
            eligibility_gated: false,
            blacklist_len: 0,
            whitelist_len: 0,
            forwarding_enabled: false,
            distribution_method: None,
            distribution_mode: None,
            market_id: None,
            target_token: None,
            target_decimals: None,
            collateral_decimals: None,
            loan_decimals: None,
            params_digest,
        }
    }

    /// Whether reward share may stand in for contribution share.
    #[must_use]
    pub fn is_proportional(&self) -> bool {
        self.compute_method
            .as_deref()
            .is_some_and(|method| SUPPORTED_COMPUTE_METHODS.contains(&method))
    }

    /// Everything that disqualifies this campaign from derive-mode modelling.
    ///
    /// Empty means the campaign may be derived. Non-empty means one or more
    /// metrics must be withheld — the caller decides which, but must not
    /// proceed as though the rules were proportional.
    #[must_use]
    pub fn refusals(&self, campaign_id: &str) -> Vec<Refusal> {
        let mut out = Vec::new();

        if !self.is_proportional() {
            out.push(Refusal::non_monotonic_scoring(
                campaign_id,
                match &self.compute_method {
                    Some(method) => format!("compute method `{method}` is not in the allowlist"),
                    None => "campaign declares no compute method".to_string(),
                },
            ));
        }

        // A restricted eligibility set means the scored population is narrower
        // than the pool whose TVL we would multiply by, so every remaining
        // share is over-attributed.
        if self.blacklist_len > 0 || self.whitelist_len > 0 {
            out.push(Refusal::eligibility_list_present(
                campaign_id,
                self.blacklist_len,
                self.whitelist_len,
            ));
        }

        out
    }

    /// Advisory notes that shape bounds rather than withhold metrics.
    #[must_use]
    pub fn advisories(&self, campaign_id: &str) -> Vec<Refusal> {
        let mut out = Vec::new();
        if self.eligibility_gated {
            out.push(Refusal::new(
                RefusalReason::NonMonotonicScoring,
                Some(Subject::Campaign {
                    campaign_id: campaign_id.to_string(),
                }),
                "a health-factor hook gates eligibility, so derived positions are \
                 eligible-gross and understate the true position",
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(text: &str) -> Box<RawValue> {
        RawValue::from_string(text.to_string()).expect("raw json")
    }

    #[test]
    fn parses_the_flagship_aave_campaign_shape() {
        // Verbatim shape from /v4/campaigns for the Ethena/Aave USDe campaign.
        let params = raw(r#"{
                "hooks": [
                    {"chainId":1,"hookType":17,"protocol":0,
                     "targetBytesLike":"0x87870Bca3F3fD6335C3F4ce8392D69350B4fA4E2",
                     "healthFactorThreshold":"2"},
                    {"hookType":14,"protocol":2,"computeChainId":1}
                ],
                "blacklist": [], "whitelist": [], "forwardingEnabled": true,
                "computeScoreParameters": {"computeMethod":"genericTimeWeighted"},
                "distributionMethodParameters": {
                    "distributionMethod":"AAVE_NET_APR",
                    "distributionSettings":{"mode":"MAX_APR","side":"supply","targetAPR":"0.0475"}
                }
            }"#);
        let rules = ScoringRules::parse(Some(&params));
        assert!(rules.is_proportional());
        assert!(rules.eligibility_gated, "health-factor hook must be seen");
        assert!(rules.forwarding_enabled);
        assert_eq!(rules.distribution_mode.as_deref(), Some("MAX_APR"));
        assert!(rules.refusals("0xabc").is_empty());
        // The HF hook does not withhold the metric; it weakens its bound.
        assert_eq!(rules.advisories("0xabc").len(), 1);
    }

    #[test]
    fn non_empty_blacklist_is_refused() {
        // Real Morpho campaigns carry blacklists. Those addresses' capital is
        // in the pool TVL but out of the reward denominator, so multiplying
        // shares by pooled TVL over-attributes everyone else.
        let params = raw(r#"{"blacklist":["0x1","0x2"],"whitelist":[],
                "computeScoreParameters":{"computeMethod":"genericTimeWeighted"}}"#);
        let rules = ScoringRules::parse(Some(&params));
        assert!(rules.is_proportional());
        let refusals = rules.refusals("0xabc");
        assert_eq!(refusals.len(), 1);
        assert_eq!(refusals[0].reason, RefusalReason::EligibilityListPresent);
    }

    #[test]
    fn unknown_compute_method_is_denied_by_default() {
        let params = raw(r#"{"computeScoreParameters":{"computeMethod":"maxBalanceScoring"}}"#);
        let rules = ScoringRules::parse(Some(&params));
        assert!(!rules.is_proportional());
        assert_eq!(
            rules.refusals("0xabc")[0].reason,
            RefusalReason::NonMonotonicScoring
        );
    }

    #[test]
    fn absent_params_are_denied_rather_than_assumed_benign() {
        let rules = ScoringRules::parse(None);
        assert!(!rules.is_proportional());
        assert!(!rules.refusals("0xabc").is_empty());
    }

    #[test]
    fn params_digest_is_stable_and_shape_sensitive() {
        let a = ScoringRules::parse(Some(&raw(r#"{"blacklist":[]}"#)));
        let b = ScoringRules::parse(Some(&raw(r#"{"blacklist":[]}"#)));
        let c = ScoringRules::parse(Some(&raw(r#"{"blacklist":["0x1"]}"#)));
        assert_eq!(a.params_digest, b.params_digest);
        assert_ne!(a.params_digest, c.params_digest);
    }

    #[test]
    fn a_morpho_market_id_is_parsed_from_params() {
        // Live shape: MORPHOCOLLATERAL on Base carries `market` alongside
        // loanToken/collateralToken/LLTV.
        let raw = serde_json::value::RawValue::from_string(
            r#"{"market":"0x54cf9be57fdfa6457a660991907434ff9d295c465a603a50126ff647d50b7354",
                "LLTV":"915000000000000000","blacklist":[],"whitelist":[]}"#
                .to_string(),
        )
        .expect("raw");
        let rules = ScoringRules::parse(Some(&raw));
        assert_eq!(
            rules.market_id.as_deref(),
            Some("0x54cf9be57fdfa6457a660991907434ff9d295c465a603a50126ff647d50b7354")
        );
    }

    #[test]
    fn a_malformed_market_id_is_not_carried_forward() {
        // A truncated or non-hex value would select a reader that then reads a
        // market that does not exist.
        for bad in ["0x1234", "not-a-market", ""] {
            let json = format!(r#"{{"market":"{bad}"}}"#);
            let raw = serde_json::value::RawValue::from_string(json).expect("raw");
            assert_eq!(ScoringRules::parse(Some(&raw)).market_id, None, "{bad}");
        }
    }

    #[test]
    fn target_token_and_decimals_are_parsed_from_live_shapes() {
        // AAVE_SUPPLY: targetToken is the aToken; decimals arrive as strings.
        let raw = serde_json::value::RawValue::from_string(
            r#"{"targetToken":"0x4F5923Fc5FD4a93352581b38B7cD26943012DECF",
                "decimalsTargetToken":"18","symbolTargetToken":"aEthUSDe"}"#
                .to_string(),
        )
        .expect("raw");
        let rules = ScoringRules::parse(Some(&raw));
        assert_eq!(
            rules.target_token.as_deref(),
            Some("0x4F5923Fc5FD4a93352581b38B7cD26943012DECF")
        );
        assert_eq!(rules.target_decimals, Some(18));

        // Morpho: loan and collateral decimals differ (USDC 6, USDe 18).
        let raw = serde_json::value::RawValue::from_string(
            r#"{"decimalsLoanToken":"6","decimalsCollateralToken":18}"#.to_string(),
        )
        .expect("raw");
        let rules = ScoringRules::parse(Some(&raw));
        assert_eq!(rules.loan_decimals, Some(6));
        assert_eq!(rules.collateral_decimals, Some(18));
    }

    #[test]
    fn a_malformed_target_token_or_decimals_is_not_carried_forward() {
        let raw = serde_json::value::RawValue::from_string(
            r#"{"targetToken":"0x1234","decimalsTargetToken":"eighteen",
                "decimalsLoanToken":"300"}"#
                .to_string(),
        )
        .expect("raw");
        let rules = ScoringRules::parse(Some(&raw));
        assert_eq!(rules.target_token, None);
        assert_eq!(rules.target_decimals, None);
        assert_eq!(
            rules.loan_decimals, None,
            "300 does not fit a token's decimals"
        );
    }

    #[test]
    fn a_campaign_with_no_market_has_no_market_id() {
        let raw = serde_json::value::RawValue::from_string(r#"{"blacklist":[]}"#.to_string())
            .expect("raw");
        assert_eq!(ScoringRules::parse(Some(&raw)).market_id, None);
        assert_eq!(ScoringRules::parse(None).market_id, None);
    }
}
