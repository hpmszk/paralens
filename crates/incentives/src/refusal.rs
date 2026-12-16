//! Typed refusals.
//!
//! A refusal is not an error: it is a coexisting output saying *this particular
//! number has no sound basis, and here is why*. Operations that can partially
//! succeed return `(Vec<Ok>, Vec<Refusal>)` rather than `Result`, exactly as
//! [`paralens_txn::l6_economic`] does — a campaign with one unpriced asset still
//! yields every metric that does not depend on it.
//!
//! The discipline this encodes: a partial answer with an honest gap is correct;
//! a complete answer containing a guess is not.
//!
//! The shape ([`Refusal`]) is the verification kernel's; the vocabulary — what
//! an incentive measurement can be refused for, and about what — is this
//! crate's. Constructors live on [`IncentiveRefusals`].

/// What a refusal is about — the subject whose metric is being withheld.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Subject {
    /// The whole campaign.
    Campaign { campaign_id: String },
    /// One reward recipient.
    Recipient { address: String },
    /// A token that could not be valued.
    Asset { address: String },
    /// A chain with no configuration.
    Chain { chain_id: u64 },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RefusalReason {
    /// The campaign type has no state-reader adapter, so no position can be
    /// established for its participants.
    UnsupportedCampaignType,
    /// The campaign's scoring is not known to be time-weighted-proportional
    /// (caps, boosts, allow/deny lists, or an unrecognized `params` shape), so
    /// reward share cannot stand in for contribution share.
    NonMonotonicScoring,
    /// Several campaigns run concurrently over one opportunity, so the
    /// opportunity's TVL is not this campaign's scored set and
    /// `share x TVL` would over-state every position.
    TvlScopeMismatch,
    /// The campaign excludes or restricts addresses (a non-empty blacklist or
    /// whitelist), so its scored set is not the opportunity's TVL set and
    /// `share x TVL` would over-attribute every remaining participant.
    EligibilityListPresent,
    /// The recipient earned rewards but holds no position in the incentivized
    /// asset directly — typically because a vault holds it and Merkl forwarded
    /// the reward through. Leverage cannot be read from this address.
    ForwardedPosition,
    /// Budget-derived spend disagrees with the opportunity's reported daily
    /// rewards, which happens under dynamic target-APR emission.
    SpendUnreconciled,
    /// The recipient list was truncated by pagination, so shares normalized
    /// over the observed set would be inflated.
    RewardSetIncomplete,
    /// No pinned price for an asset, so no USD figure can be produced.
    UnpricedAsset,
    /// Equity is zero or negative, so leverage is undefined.
    EquityNonPositive,
    /// No protocol deployment is configured for this chain. Never fall back to
    /// another chain's addresses — the result would be silently wrong.
    UnknownChain,
    /// The campaign window has not closed far enough behind the chain tip for
    /// its figures to be final.
    InsufficientFinality,
    /// A chain state read failed, so the position behind a reward is unknown.
    StateReadFailed,
    /// Measured recipients hold too small a share of the rewards for an
    /// efficiency figure to describe the program rather than its tail.
    ///
    /// Appended last deliberately: this enum's declaration order *is* its sort
    /// order, and a sealed report's refusal list is part of its hash.
    InsufficientCoverage,
    /// Too few recipients were measured for the figure to describe a
    /// population rather than an individual.
    ///
    /// Distinct from [`Self::InsufficientCoverage`], which asks what *share* of
    /// the rewards was read. A campaign can clear that bar on a single address:
    /// one live Euler campaign has three recipients, one of them readable,
    /// holding 87% of the rewards and $173K of capital, and reports a cost of
    /// 801%. The arithmetic is sound and the coverage is fine; what is missing
    /// is anyone else. Appended after `InsufficientCoverage` for the same
    /// hash-ordering reason.
    InsufficientCohort,
}

/// One withheld metric, with the reason and enough detail to act on it.
pub type Refusal = paralens_verify::Refusal<RefusalReason, Subject>;

/// The incentive-specific refusals, each with its fixed explanation.
pub trait IncentiveRefusals: Sized {
    /// Too few measured recipients for a program-level figure.
    fn insufficient_cohort(campaign_id: impl Into<String>, measured: usize, minimum: usize)
        -> Self;

    fn unsupported_campaign_type(campaign_id: impl Into<String>, kind: &str) -> Self;

    fn non_monotonic_scoring(campaign_id: impl Into<String>, detail: impl Into<String>) -> Self;

    fn tvl_scope_mismatch(campaign_id: impl Into<String>, overlapping: usize) -> Self;

    fn reward_set_incomplete(campaign_id: impl Into<String>, observed: usize) -> Self;

    fn eligibility_list_present(
        campaign_id: impl Into<String>,
        blacklist: usize,
        whitelist: usize,
    ) -> Self;

    fn forwarded_position(address: impl Into<String>) -> Self;

    fn equity_non_positive(address: impl Into<String>) -> Self;

    fn unknown_chain(chain_id: u64, protocol: &str) -> Self;

    fn state_read_failed(address: impl Into<String>, detail: impl Into<String>) -> Self;
}

impl IncentiveRefusals for Refusal {
    /// Too few measured recipients for a program-level figure.
    fn insufficient_cohort(
        campaign_id: impl Into<String>,
        measured: usize,
        minimum: usize,
    ) -> Self {
        Refusal::new(
            RefusalReason::InsufficientCohort,
            Some(Subject::Campaign {
                campaign_id: campaign_id.into(),
            }),
            format!(
                "only {measured} recipient(s) had a readable position, below the {minimum} \
                 needed for a cost figure to describe a population rather than one address"
            ),
        )
    }

    fn unsupported_campaign_type(campaign_id: impl Into<String>, kind: &str) -> Self {
        Refusal::new(
            RefusalReason::UnsupportedCampaignType,
            Some(Subject::Campaign {
                campaign_id: campaign_id.into(),
            }),
            format!("no state-reader adapter for campaign type {kind}"),
        )
    }

    fn non_monotonic_scoring(campaign_id: impl Into<String>, detail: impl Into<String>) -> Self {
        Refusal::new(
            RefusalReason::NonMonotonicScoring,
            Some(Subject::Campaign {
                campaign_id: campaign_id.into(),
            }),
            format!(
                "reward share cannot stand in for contribution share: {}",
                detail.into()
            ),
        )
    }

    fn tvl_scope_mismatch(campaign_id: impl Into<String>, overlapping: usize) -> Self {
        Refusal::new(
            RefusalReason::TvlScopeMismatch,
            Some(Subject::Campaign {
                campaign_id: campaign_id.into(),
            }),
            format!(
                "{overlapping} campaigns share this opportunity's TVL over the window; \
                 per-campaign shares cannot be multiplied by pooled TVL"
            ),
        )
    }

    fn reward_set_incomplete(campaign_id: impl Into<String>, observed: usize) -> Self {
        Refusal::new(
            RefusalReason::RewardSetIncomplete,
            Some(Subject::Campaign {
                campaign_id: campaign_id.into(),
            }),
            format!("recipient list truncated at {observed}; shares would be inflated"),
        )
    }

    fn eligibility_list_present(
        campaign_id: impl Into<String>,
        blacklist: usize,
        whitelist: usize,
    ) -> Self {
        Refusal::new(
            RefusalReason::EligibilityListPresent,
            Some(Subject::Campaign {
                campaign_id: campaign_id.into(),
            }),
            format!(
                "campaign restricts eligibility (blacklist={blacklist}, whitelist={whitelist});                  its scored set is narrower than the opportunity TVL it would be multiplied by"
            ),
        )
    }

    fn forwarded_position(address: impl Into<String>) -> Self {
        Refusal::new(
            RefusalReason::ForwardedPosition,
            Some(Subject::Recipient {
                address: address.into(),
            }),
            "rewarded but holds no position in the incentivized asset directly;              the position sits behind a forwarder, so leverage is unreadable here",
        )
    }

    fn equity_non_positive(address: impl Into<String>) -> Self {
        Refusal::new(
            RefusalReason::EquityNonPositive,
            Some(Subject::Recipient {
                address: address.into(),
            }),
            "equity is zero or negative, so leverage is undefined",
        )
    }

    fn unknown_chain(chain_id: u64, protocol: &str) -> Self {
        Refusal::new(
            RefusalReason::UnknownChain,
            Some(Subject::Chain { chain_id }),
            format!("no {protocol} deployment configured for chain {chain_id}"),
        )
    }

    fn state_read_failed(address: impl Into<String>, detail: impl Into<String>) -> Self {
        Refusal::new(
            RefusalReason::StateReadFailed,
            Some(Subject::Recipient {
                address: address.into(),
            }),
            detail,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_ordered_and_dedupable() {
        // `Copy + Ord + Hash` on the reason is what lets callers group, sort
        // and dedupe refusals cheaply at the presentation boundary, and what
        // keeps a sealed report's refusal list deterministic.
        use std::collections::BTreeSet;
        let reasons = BTreeSet::from([
            RefusalReason::UnpricedAsset,
            RefusalReason::EquityNonPositive,
            RefusalReason::UnpricedAsset,
            RefusalReason::NonMonotonicScoring,
        ]);
        assert_eq!(reasons.len(), 3, "duplicates must collapse");
        // Declaration order is the sort order, and it is stable across runs.
        let ordered: Vec<_> = reasons.into_iter().collect();
        assert_eq!(ordered[0], RefusalReason::NonMonotonicScoring);
        assert!(ordered.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn display_line_includes_the_detail() {
        let refusal = Refusal::tvl_scope_mismatch("0xabc", 3);
        let line = refusal.display_line();
        assert!(line.starts_with("TvlScopeMismatch: "), "got {line}");
        assert!(line.contains('3'), "got {line}");
    }

    #[test]
    fn round_trips_through_json() {
        let refusal = Refusal::equity_non_positive("0xdead");
        let bytes = serde_json::to_vec(&refusal).expect("serialize");
        let back: Refusal = serde_json::from_slice(&bytes).expect("deserialize");
        assert_eq!(refusal, back);
    }
}
