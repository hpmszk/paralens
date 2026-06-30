//! Tripwire risk engine — the two-channel "no false positives" core.
//!
//! Given the structured meaning of one transaction (a [`RiskInput`], extracted
//! from a `TransactionAnalysis` for a *watched* address), this module produces an
//! [`Assessment`] with **two channels**:
//!
//! * a [`FeedEntry`] — emitted for **every** watched transaction. It is a
//!   plain-English, dollar-denominated description. It never asserts danger, so
//!   it cannot be a false positive. Completeness is its job.
//! * zero or more [`Alert`]s — emitted **only** when a structurally unambiguous,
//!   dollar-grounded danger pattern holds. The alert channel is tuned for *zero
//!   false positives and accepts false negatives*: when the evidence is missing
//!   or merely suggestive, no alert fires.
//!
//! Every alert rule is a conjunction of facts the engine proves deterministically
//! (intent kind, direction of value, motif presence) plus registry/state facts
//! (flagged, unverified, newly-deployed, unlimited). There is no ML, no
//! threshold masquerading as certainty, and no inference from *absence* of data:
//! an unknown is treated as unknown, never as guilt.
//!
//! This module is intentionally pure — it depends only on the `IntentKind`
//! vocabulary and primitive value types, so it is trivially unit-testable with
//! synthetic inputs and runs identically over a confirmed transaction (Sentry)
//! or a simulated one (Gatekeeper). The adapter that builds a [`RiskInput`] from
//! a live `TransactionAnalysis` lives in [`super::adapter`].

use alloy_primitives::Address;

use crate::l5_composition::intent::IntentKind;
use crate::l6_economic::policy::FixedPointAmount;

/// Per-organization tuning. Deliberately minimal: the only knob that affects the
/// alert channel is the dollar floor below which a net-value-exit is not worth
/// paging a human about. Structural rules (drains, dangerous approvals, flagged
/// counterparties) do not depend on a threshold — they are dangerous at any size.
#[derive(Debug, Clone)]
pub struct WatchConfig {
    /// Net USD a watched wallet must *lose* (whole dollars) before a
    /// [`RuleId::NetValueExit`] alert is eligible to fire. Structural rules
    /// ignore this.
    pub net_outflow_alert_usd: u64,
}

impl Default for WatchConfig {
    fn default() -> Self {
        // $10k: large enough that a treasury operator wants to know, small enough
        // to catch a meaningful drain early. Tunable per watchlist entry.
        Self {
            net_outflow_alert_usd: 10_000,
        }
    }
}

/// A counterparty the watched wallet interacted with, annotated with exactly the
/// facts the alert rules are allowed to act on. `None`/unknown fields never count
/// as evidence of risk.
#[derive(Debug, Clone)]
pub struct Counterparty {
    pub address: Address,
    /// Public flag label (e.g. a known exploiter/drainer) when the address is in
    /// the curated flagged set. `Some` is hard evidence of risk.
    pub flagged_label: Option<String>,
    /// `true` when this address was deployed by *this same transaction*. A brand
    /// new contract receiving value or an unlimited approval is a hallmark of a
    /// drain; this is hard, tx-local evidence.
    pub created_in_tx: bool,
    /// Source-code verification status from external state (e.g. Etherscan).
    /// `Some(false)` is positive evidence of risk; `None` (unknown) is *not*.
    pub source_verified: Option<bool>,
}

impl Counterparty {
    /// Bare counterparty with no known risk signal. Used by the feed channel and
    /// as a test/default starting point.
    #[must_use]
    pub fn plain(address: Address) -> Self {
        Self {
            address,
            flagged_label: None,
            created_in_tx: false,
            source_verified: None,
        }
    }

    /// Positive, structural evidence that this counterparty is risky. The
    /// deliberate omission: an *unknown* verification status (`None`) is never
    /// risk — only a confirmed `Some(false)`, a flag, or in-tx creation is.
    #[must_use]
    pub fn is_high_risk(&self) -> bool {
        self.flagged_label.is_some() || self.created_in_tx || self.source_verified == Some(false)
    }
}

/// An ERC-20/721 approval granted by the watched wallet in this transaction.
#[derive(Debug, Clone)]
pub struct ApprovalFact {
    /// The address being granted spending power.
    pub spender: Counterparty,
    /// `true` when the granted allowance is effectively unbounded
    /// (`type(uint256).max` or a near-max sentinel), or an `ApprovalForAll`.
    /// This is what separates a routine, bounded approval from the dangerous kind
    /// most thefts ride on.
    pub unlimited: bool,
}

/// The minimal, typed projection of one transaction's meaning that the risk rules
/// operate on, relative to a single `watched` address. Built from a live
/// `TransactionAnalysis` by [`super::adapter::risk_input_from_analysis`], or
/// constructed directly in tests.
#[derive(Debug, Clone)]
pub struct RiskInput {
    /// The wallet we are protecting; all judgements are from its point of view.
    pub watched: Address,
    /// What the transaction was, per L5 composition.
    pub intent_kind: IntentKind,
    /// Whether execution reverted (a reverted tx moved no value; never alerts).
    pub reverted: bool,
    /// Net USD to the watched wallet before gas, when priced. `None` means the
    /// engine could not value the movement — in which case dollar-grounded rules
    /// are *withheld*, not guessed.
    pub net_usd_before_gas: Option<FixedPointAmount>,
    /// Token-native: did value leave the watched wallet? (Price-independent, so
    /// structural rules work even when USD pricing is unavailable.)
    pub value_out: bool,
    /// Token-native: did value enter the watched wallet?
    pub value_in: bool,
    /// Counterparties that *received* value from the watched wallet.
    pub value_recipients: Vec<Counterparty>,
    /// Approvals the watched wallet granted in this transaction.
    pub approvals: Vec<ApprovalFact>,
    /// Public flag on the transaction signer/actor, if any (surfaced in the feed).
    pub flagged_actor: Option<String>,
    /// Pre-rendered "net $X" string for the feed channel (display only).
    pub net_usd_display: Option<String>,
    /// One-line, plain-English summary for the feed channel (display only).
    pub headline: String,
}

/// How loud an alert is. Maps directly onto the Gatekeeper verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Worth a human glance; does not by itself block a signature.
    Caution,
    /// Money is in danger right now; block the signature / page on-call.
    Critical,
}

/// The high-precision rules. Each is documented at its construction site in
/// [`assess`]; the enum is the stable identifier alerts are keyed by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleId {
    /// Large net value left the wallet with nothing of value coming back, in a
    /// transaction shape where a one-way outflow is anomalous.
    NetValueExit,
    /// Value left to a flagged / brand-new / unverified contract with nothing
    /// returned — the structural shape of a drain.
    DrainShape,
    /// An unlimited approval was granted to a flagged / brand-new / unverified
    /// spender — the usual precursor to a theft.
    DangerousApproval,
    /// The wallet transacted with a curated, known-bad counterparty.
    FlaggedCounterparty,
}

impl RuleId {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            RuleId::NetValueExit => "net_value_exit",
            RuleId::DrainShape => "drain_shape",
            RuleId::DangerousApproval => "dangerous_approval",
            RuleId::FlaggedCounterparty => "flagged_counterparty",
        }
    }
}

/// A single fired alert: which rule, how loud, and the plain-English reasoning a
/// non-engineer can act on. `evidence` lists the concrete facts that made the
/// rule fire, so the verdict is always explainable.
#[derive(Debug, Clone)]
pub struct Alert {
    pub rule: RuleId,
    pub severity: Severity,
    pub title: String,
    pub reason: String,
    pub evidence: Vec<String>,
}

/// The always-emitted, never-dangerous description of a watched transaction.
#[derive(Debug, Clone)]
pub struct FeedEntry {
    pub watched: Address,
    pub intent_kind: IntentKind,
    pub headline: String,
    pub net_usd_display: Option<String>,
    /// Surfaced as context only — e.g. "signer is a flagged address". Never an
    /// assertion of danger on its own.
    pub notes: Vec<String>,
}

/// The Gatekeeper decision for a pending transaction, derived purely from the
/// alert channel: any Critical → Block, any Caution → Caution, else Sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Sign,
    Caution,
    Block,
}

/// The full output of one assessment: the feed entry (always) and the alerts (zero
/// or more). Sentry surfaces both; Gatekeeper additionally maps to a [`Verdict`].
#[derive(Debug, Clone)]
pub struct Assessment {
    pub feed: FeedEntry,
    pub alerts: Vec<Alert>,
}

impl Assessment {
    /// The pre-sign verdict. Block on any Critical, Caution on any Caution,
    /// otherwise Sign. Withheld alerts (missing evidence) simply don't contribute,
    /// which is the whole point: we never block on a guess.
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        if self.alerts.iter().any(|a| a.severity == Severity::Critical) {
            Verdict::Block
        } else if self.alerts.iter().any(|a| a.severity == Severity::Caution) {
            Verdict::Caution
        } else {
            Verdict::Sign
        }
    }

    /// True when the alert channel stayed silent — the common, benign case.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.alerts.is_empty()
    }
}

/// Intents for which a one-way net outflow from a treasury is *anomalous* enough
/// to be alert-eligible. Two-sided protocol actions (swaps, LP, lending, bridges,
/// NFT trades, arbitrage, …) are deliberately excluded: a wallet sending value
/// into them and receiving a position/token back is normal, and the engine may
/// not always price the return leg — so alerting there would risk false positives.
/// We only consider the shapes where value plainly leaves custody.
fn net_exit_eligible(kind: IntentKind) -> bool {
    matches!(
        kind,
        IntentKind::SimpleTransfer
            | IntentKind::BatchTransfer
            | IntentKind::TreasurySweep
            | IntentKind::ContractInteraction
            | IntentKind::UnknownComplexFlow
    )
}

/// `true` when `amount` represents a net loss of at least `threshold_usd` whole
/// dollars (i.e. `amount <= -threshold`). Comparison is exact in the fixed-point
/// domain; we never go through floating point.
fn is_loss_at_least(amount: &FixedPointAmount, threshold_usd: u64) -> bool {
    use alloy_primitives::I256;
    // A loss is a negative value; anything >= 0 is not an outflow.
    if amount.value >= I256::ZERO {
        return false;
    }
    // threshold scaled into the amount's fixed-point domain: threshold * 10^scale.
    let mut scaled = I256::try_from(threshold_usd).unwrap_or(I256::MAX);
    for _ in 0..amount.scale {
        scaled = scaled.saturating_mul(I256::try_from(10).unwrap_or(I256::ZERO));
    }
    // loss magnitude = -value; fire when magnitude >= threshold.
    amount.value <= -scaled
}

/// Assess one watched transaction. Pure: same input always yields the same
/// feed + alerts. This is the single chokepoint both Sentry and Gatekeeper call.
#[must_use]
pub fn assess(input: &RiskInput, config: &WatchConfig) -> Assessment {
    let mut notes = Vec::new();
    if let Some(label) = &input.flagged_actor {
        notes.push(format!("signer is a flagged address: {label}"));
    }
    let feed = FeedEntry {
        watched: input.watched,
        intent_kind: input.intent_kind,
        headline: input.headline.clone(),
        net_usd_display: input.net_usd_display.clone(),
        notes,
    };

    // A reverted transaction moved no value and changed no state — it can never be
    // a real loss. Feed only, no alerts.
    if input.reverted {
        return Assessment {
            feed,
            alerts: Vec::new(),
        };
    }

    let mut alerts = Vec::new();

    // ── Rule: FlaggedCounterparty ───────────────────────────────────────────
    // The wallet interacted with a curated, known-bad address. Highest-confidence
    // signal we have. Requires the interaction to be economically real (value
    // moved or an approval was granted) so a mere read does not page anyone.
    {
        let flagged: Vec<String> = input
            .flagged_counterparty_labels()
            .into_iter()
            .collect();
        let interacted = input.value_out || !input.approvals.is_empty();
        if interacted && !flagged.is_empty() {
            alerts.push(Alert {
                rule: RuleId::FlaggedCounterparty,
                severity: Severity::Critical,
                title: "Interaction with a known-bad counterparty".to_string(),
                reason: format!(
                    "This wallet is transacting with an address on the flagged list ({}). \
                     Treat any value leaving as compromised.",
                    flagged.join(", ")
                ),
                evidence: flagged
                    .iter()
                    .map(|l| format!("flagged counterparty: {l}"))
                    .collect(),
            });
        }
    }

    // ── Rule: DangerousApproval ─────────────────────────────────────────────
    // Most thefts ride on a malicious `approve`: an *unlimited* allowance to a
    // spender that is flagged, freshly deployed, or known-unverified. Bounded
    // approvals, and approvals to known/verified spenders, never fire.
    for approval in &input.approvals {
        if approval.unlimited && approval.spender.is_high_risk() {
            let why = high_risk_reason(&approval.spender);
            alerts.push(Alert {
                rule: RuleId::DangerousApproval,
                severity: Severity::Critical,
                title: "Unlimited approval to a risky spender".to_string(),
                reason: format!(
                    "This grants unlimited spending power over your tokens to {} ({why}). \
                     A malicious spender can drain the whole balance later.",
                    approval.spender.address
                ),
                evidence: vec![
                    format!("unlimited approval to {}", approval.spender.address),
                    format!("spender risk: {why}"),
                ],
            });
        }
    }

    // ── Rule: DrainShape ────────────────────────────────────────────────────
    // Value left the wallet, nothing came back, and a recipient is flagged /
    // brand-new / unverified — the structural fingerprint of a drain. This is
    // price-independent (it works even when USD valuation is unavailable).
    if input.value_out && !input.value_in {
        let risky_recipient = input.value_recipients.iter().find(|c| c.is_high_risk());
        if let Some(recipient) = risky_recipient {
            if net_exit_eligible(input.intent_kind) {
                let why = high_risk_reason(recipient);
                alerts.push(Alert {
                    rule: RuleId::DrainShape,
                    severity: Severity::Critical,
                    title: "Value leaving to a risky contract with nothing returned"
                        .to_string(),
                    reason: format!(
                        "Tokens are leaving this wallet to {} ({why}) and nothing is coming \
                         back. This matches a drain pattern.",
                        recipient.address
                    ),
                    evidence: vec![
                        "net outflow with no return value".to_string(),
                        format!("recipient risk: {why}"),
                    ],
                });
            }
        }
    }

    // ── Rule: NetValueExit ──────────────────────────────────────────────────
    // A large net dollar loss in a one-way-outflow shape, with nothing of value
    // returned. Dollar-grounded, so it is *withheld entirely* when the movement
    // could not be priced (`net_usd_before_gas` is `None`). Caution, not Critical:
    // a big transfer can be legitimate; it warrants a look, not an auto-block —
    // unless DrainShape also fired, which it independently would.
    if net_exit_eligible(input.intent_kind) && !input.value_in {
        if let Some(net) = &input.net_usd_before_gas {
            if is_loss_at_least(net, config.net_outflow_alert_usd) {
                alerts.push(Alert {
                    rule: RuleId::NetValueExit,
                    severity: Severity::Caution,
                    title: "Large net value leaving the wallet".to_string(),
                    reason: format!(
                        "A net {} left this wallet with nothing of value returned. Confirm \
                         this outflow was intended.",
                        input.net_usd_display.as_deref().unwrap_or("(large amount)")
                    ),
                    evidence: vec![format!(
                        "net loss ≥ ${} with no offsetting inflow",
                        config.net_outflow_alert_usd
                    )],
                });
            }
        }
    }

    Assessment { feed, alerts }
}

impl RiskInput {
    /// Flag labels gathered from every counterparty the wallet sent value to and
    /// every approval spender. Drives [`RuleId::FlaggedCounterparty`].
    fn flagged_counterparty_labels(&self) -> Vec<String> {
        let mut labels = Vec::new();
        for cp in &self.value_recipients {
            if let Some(l) = &cp.flagged_label {
                labels.push(l.clone());
            }
        }
        for a in &self.approvals {
            if let Some(l) = &a.spender.flagged_label {
                labels.push(l.clone());
            }
        }
        labels.sort();
        labels.dedup();
        labels
    }
}

/// Human phrase explaining *why* a counterparty counts as high-risk, for alert
/// `reason`/`evidence`. Prefers the strongest, most specific signal.
fn high_risk_reason(cp: &Counterparty) -> String {
    if let Some(label) = &cp.flagged_label {
        format!("flagged: {label}")
    } else if cp.created_in_tx {
        "a contract created in this same transaction".to_string()
    } else if cp.source_verified == Some(false) {
        "an unverified contract".to_string()
    } else {
        "risky".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{Address, I256};

    fn addr(byte: u8) -> Address {
        Address::from([byte; 20])
    }

    /// USD fixed-point at the engine's scale (8). Positive = inflow, negative = loss.
    fn usd(whole_dollars: i64) -> FixedPointAmount {
        let mut value = I256::try_from(whole_dollars).unwrap();
        for _ in 0..8 {
            value *= I256::try_from(10).unwrap();
        }
        FixedPointAmount { value, scale: 8 }
    }

    /// A baseline benign transfer: watched wallet sends value to a plain, known
    /// counterparty. The starting point every test perturbs.
    fn benign_transfer(net: Option<FixedPointAmount>) -> RiskInput {
        RiskInput {
            watched: addr(0x11),
            intent_kind: IntentKind::SimpleTransfer,
            reverted: false,
            net_usd_before_gas: net,
            value_out: true,
            value_in: false,
            value_recipients: vec![Counterparty::plain(addr(0x22))],
            approvals: Vec::new(),
            flagged_actor: None,
            net_usd_display: Some("$500".to_string()),
            headline: "Sent tokens".to_string(),
        }
    }

    #[test]
    fn benign_transfer_is_clean() {
        // A small, ordinary transfer to a plain counterparty must never alert —
        // the feed still describes it.
        let input = benign_transfer(Some(usd(-500)));
        let a = assess(&input, &WatchConfig::default());
        assert!(a.is_clean(), "benign transfer should raise no alerts");
        assert_eq!(a.verdict(), Verdict::Sign);
        assert_eq!(a.feed.intent_kind, IntentKind::SimpleTransfer);
    }

    #[test]
    fn swap_with_no_priced_return_is_clean() {
        // A swap where the engine could not price the received leg must not be
        // mistaken for a one-way loss. Swaps are excluded from net-exit entirely.
        let mut input = benign_transfer(Some(usd(-50_000)));
        input.intent_kind = IntentKind::Swap;
        input.value_in = false; // return leg unpriced/unseen
        let a = assess(&input, &WatchConfig::default());
        assert!(a.is_clean(), "swap must not trip net-value-exit");
    }

    #[test]
    fn unknown_verification_never_alerts() {
        // The core zero-FP discipline: an *unknown* (None) verification status of
        // a recipient is not evidence of risk. No drain alert may fire.
        let input = benign_transfer(Some(usd(-50_000)));
        let a = assess(&input, &WatchConfig::default());
        assert!(
            !a.alerts.iter().any(|x| x.rule == RuleId::DrainShape),
            "unknown counterparty must not trigger drain shape"
        );
    }

    #[test]
    fn net_value_exit_withheld_when_unpriced() {
        // Big one-way outflow but USD unavailable → the dollar rule is withheld,
        // never guessed.
        let input = benign_transfer(None);
        let a = assess(&input, &WatchConfig::default());
        assert!(
            !a.alerts.iter().any(|x| x.rule == RuleId::NetValueExit),
            "net-value-exit must be withheld when net USD is unknown"
        );
    }

    #[test]
    fn net_value_exit_fires_over_threshold() {
        let input = benign_transfer(Some(usd(-50_000)));
        let a = assess(&input, &WatchConfig::default());
        let hit = a.alerts.iter().find(|x| x.rule == RuleId::NetValueExit);
        assert!(hit.is_some(), "large priced one-way loss should caution");
        assert_eq!(hit.unwrap().severity, Severity::Caution);
        assert_eq!(a.verdict(), Verdict::Caution);
    }

    #[test]
    fn net_value_exit_silent_under_threshold() {
        let input = benign_transfer(Some(usd(-500)));
        let a = assess(&input, &WatchConfig::default());
        assert!(!a.alerts.iter().any(|x| x.rule == RuleId::NetValueExit));
    }

    #[test]
    fn drain_shape_fires_to_new_contract() {
        // Value leaves to a contract created in this very tx, nothing returns.
        let mut input = benign_transfer(None);
        input.value_recipients = vec![Counterparty {
            address: addr(0x33),
            flagged_label: None,
            created_in_tx: true,
            source_verified: None,
        }];
        let a = assess(&input, &WatchConfig::default());
        let hit = a.alerts.iter().find(|x| x.rule == RuleId::DrainShape);
        assert!(hit.is_some(), "outflow to brand-new contract is a drain shape");
        assert_eq!(hit.unwrap().severity, Severity::Critical);
        assert_eq!(a.verdict(), Verdict::Block);
    }

    #[test]
    fn drain_shape_silent_when_value_returns() {
        // Same risky recipient, but value also comes back → not a one-way drain.
        let mut input = benign_transfer(None);
        input.value_in = true;
        input.value_recipients = vec![Counterparty {
            address: addr(0x33),
            flagged_label: None,
            created_in_tx: true,
            source_verified: None,
        }];
        let a = assess(&input, &WatchConfig::default());
        assert!(!a.alerts.iter().any(|x| x.rule == RuleId::DrainShape));
    }

    #[test]
    fn dangerous_approval_requires_unlimited_and_risk() {
        // Unlimited approval to an unverified spender → critical.
        let mut input = benign_transfer(None);
        input.value_out = false;
        input.intent_kind = IntentKind::ApprovalOnly;
        input.approvals = vec![ApprovalFact {
            spender: Counterparty {
                address: addr(0x44),
                flagged_label: None,
                created_in_tx: false,
                source_verified: Some(false),
            },
            unlimited: true,
        }];
        let a = assess(&input, &WatchConfig::default());
        assert!(a.alerts.iter().any(|x| x.rule == RuleId::DangerousApproval));
        assert_eq!(a.verdict(), Verdict::Block);
    }

    #[test]
    fn bounded_approval_is_clean() {
        // A bounded approval, even to an unverified spender, does not alert.
        let mut input = benign_transfer(None);
        input.value_out = false;
        input.intent_kind = IntentKind::ApprovalOnly;
        input.approvals = vec![ApprovalFact {
            spender: Counterparty {
                address: addr(0x44),
                flagged_label: None,
                created_in_tx: false,
                source_verified: Some(false),
            },
            unlimited: false,
        }];
        let a = assess(&input, &WatchConfig::default());
        assert!(a.is_clean(), "bounded approval must not alert");
    }

    #[test]
    fn unlimited_approval_to_verified_spender_is_clean() {
        // Unlimited approval to a known *verified* spender (e.g. a real router) is
        // routine and must not alert.
        let mut input = benign_transfer(None);
        input.value_out = false;
        input.intent_kind = IntentKind::ApprovalOnly;
        input.approvals = vec![ApprovalFact {
            spender: Counterparty {
                address: addr(0x44),
                flagged_label: None,
                created_in_tx: false,
                source_verified: Some(true),
            },
            unlimited: true,
        }];
        let a = assess(&input, &WatchConfig::default());
        assert!(a.is_clean(), "unlimited approval to verified spender must not alert");
    }

    #[test]
    fn flagged_counterparty_fires() {
        let mut input = benign_transfer(None);
        input.value_recipients = vec![Counterparty {
            address: addr(0x55),
            flagged_label: Some("JaredFromSubway Exploiter 1".to_string()),
            created_in_tx: false,
            source_verified: None,
        }];
        let a = assess(&input, &WatchConfig::default());
        assert!(a.alerts.iter().any(|x| x.rule == RuleId::FlaggedCounterparty));
        assert_eq!(a.verdict(), Verdict::Block);
    }

    #[test]
    fn reverted_tx_is_always_clean() {
        // A reverted transaction moved no value; even with a flagged recipient it
        // cannot be a real loss.
        let mut input = benign_transfer(Some(usd(-50_000)));
        input.reverted = true;
        input.value_recipients = vec![Counterparty {
            address: addr(0x55),
            flagged_label: Some("known bad".to_string()),
            created_in_tx: true,
            source_verified: Some(false),
        }];
        let a = assess(&input, &WatchConfig::default());
        assert!(a.is_clean(), "reverted tx must never alert");
        assert_eq!(a.verdict(), Verdict::Sign);
    }
}
