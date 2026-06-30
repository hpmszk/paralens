//! Build a [`RiskInput`] from a live `TransactionAnalysis`.
//!
//! This is the only place that reaches into the engine's rich output; it distils
//! exactly the facts the pure [`super::risk`] rules act on, for one *watched*
//! address. Everything price-dependent is passed through as-is (`Option`), so the
//! risk layer can withhold dollar-grounded rules when valuation was unavailable.
//!
//! External entity intelligence the engine does not have (source-code
//! verification, prior history) is supplied through the [`CounterpartyOracle`]
//! seam, which the state layer implements. An unknown answer is `None` and is
//! never treated as risk.

use std::collections::BTreeSet;

use alloy_primitives::{Address, B256};

use crate::analysis::TransactionAnalysis;
use crate::economic_valuation::{format_fixed_point_amount, subject_quote_value};
use crate::l4_meaning::motif::MotifKind;
use crate::l4_meaning::semantic::is_unlimited_approval_amount;
use crate::l1_evidence::EvidenceRef;
use crate::l6_economic::delta::InventoryDirection;
use crate::presentation::report::intent_label;
use crate::reconstruction::attribution::types::AttributedLog;
use crate::reconstruction::ExecutionOutcome;
use crate::registry::flagged::flagged_label;

use super::risk::{ApprovalFact, Counterparty, RiskInput};

/// Supplies external, cross-transaction entity intelligence the single-tx engine
/// lacks. Implemented by the Tripwire state layer (Etherscan source-verification
/// cache + first-seen table). Returning `None` means "unknown" — and unknown is
/// never used as evidence of risk.
pub trait CounterpartyOracle {
    /// `Some(true)` if the contract's source is verified, `Some(false)` if it is
    /// confirmed unverified, `None` if unknown / not a contract / not yet looked
    /// up.
    fn source_verified(&self, address: Address) -> Option<bool>;
}

/// An oracle that knows nothing — used offline, in tests, and as a safe default.
/// Every lookup is `None`, so no rule can fire on verification status.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoOracle;

impl CounterpartyOracle for NoOracle {
    fn source_verified(&self, _address: Address) -> Option<bool> {
        None
    }
}

/// Extract the 20-byte address packed in the low bytes of a 32-byte log topic
/// (how `indexed address` parameters are encoded).
fn address_from_topic(topic: &B256) -> Address {
    Address::from_slice(&topic.as_slice()[12..])
}

/// Build the risk view of `analysis` from the perspective of `watched`.
#[must_use]
pub fn risk_input_from_analysis(
    analysis: &TransactionAnalysis,
    watched: Address,
    oracle: &dyn CounterpartyOracle,
) -> RiskInput {
    let intent_kind = analysis.intent_composition.projected_intent.kind;
    let reverted = matches!(analysis.reconstruction.outcome, ExecutionOutcome::Reverted { .. });

    // Net USD to the watched subject before gas, when priced. `None` ⇒ withhold
    // dollar-grounded rules.
    let net = subject_quote_value(&analysis.economic, watched);
    let net_usd_display = net
        .as_ref()
        .map(|amount| format!("${}", format_fixed_point_amount(Some(amount))));

    // Token-native value direction for the watched subject — price-independent, so
    // structural rules work even with no valuation.
    let mut value_out = false;
    let mut value_in = false;
    for delta in &analysis.economic.inventory_deltas {
        if delta.subject != watched {
            continue;
        }
        match delta.direction {
            InventoryDirection::Outflow => value_out = true,
            InventoryDirection::Inflow => value_in = true,
        }
    }

    // Contracts deployed by this very transaction — a recipient/spender that is one
    // of these is "brand new", hard tx-local evidence.
    let created_in_tx: BTreeSet<Address> =
        analysis.behavioral.contracts_created.iter().copied().collect();

    let annotate = |address: Address| -> Counterparty {
        Counterparty {
            address,
            flagged_label: flagged_label(&format!("{address:#x}")).map(|t| t.label.to_string()),
            created_in_tx: created_in_tx.contains(&address),
            source_verified: oracle.source_verified(address),
        }
    };

    // Recipients of value *from* the watched wallet: distinct `to` of economic
    // movements whose `from` is the watched address.
    let mut recipient_addrs: BTreeSet<Address> = BTreeSet::new();
    for movement in &analysis.evidence.movements.economic {
        if movement.from == watched && movement.to != watched {
            recipient_addrs.insert(movement.to);
        }
    }
    let value_recipients: Vec<Counterparty> = recipient_addrs.into_iter().map(annotate).collect();

    // Approvals the watched wallet granted: decode owner/spender/amount from the
    // log each approval motif points at. Only ERC-20 `Approval` and `ApprovalForAll`
    // are handled here (Permit2 layouts vary and are deferred to avoid misreads).
    let logs_by_index = |idx: u32| -> Option<&AttributedLog> {
        analysis.evidence.logs.iter().find(|l| l.log_index == idx)
    };
    let mut approvals = Vec::new();
    for motif in &analysis.l4.motifs {
        let (is_for_all, is_grant) = match motif.kind {
            MotifKind::ApprovalGrant => (false, true),
            MotifKind::ApprovalForAllGrant => (true, true),
            _ => (false, false),
        };
        if !is_grant {
            continue;
        }
        let Some(log_index) = motif.evidence.iter().find_map(|e| match e {
            EvidenceRef::Log(idx) => Some(*idx),
            _ => None,
        }) else {
            continue;
        };
        let Some(log) = logs_by_index(log_index) else {
            continue;
        };
        // topics: [sig, owner, spender]. Require the owner to be the watched wallet.
        if log.topics.len() < 3 {
            continue;
        }
        let owner = address_from_topic(&log.topics[1]);
        if owner != watched {
            continue;
        }
        let spender = address_from_topic(&log.topics[2]);
        let unlimited = is_for_all || is_unlimited_approval_amount(&log.data);
        approvals.push(ApprovalFact {
            spender: annotate(spender),
            unlimited,
        });
    }

    let headline = build_headline(analysis, watched, intent_kind, value_out, value_in);

    RiskInput {
        watched,
        intent_kind,
        reverted,
        net_usd_before_gas: net,
        value_out,
        value_in,
        value_recipients,
        approvals,
        flagged_actor: analysis
            .behavioral
            .flagged_actor
            .as_ref()
            .map(|t| t.label.to_string()),
        net_usd_display,
        headline,
    }
}

/// A short, plain-English description for the feed channel.
fn build_headline(
    _analysis: &TransactionAnalysis,
    _watched: Address,
    intent_kind: crate::l5_composition::intent::IntentKind,
    value_out: bool,
    value_in: bool,
) -> String {
    let label = intent_label(intent_kind);
    let flow = match (value_out, value_in) {
        (true, true) => " (value in and out)",
        (true, false) => " (value out)",
        (false, true) => " (value in)",
        (false, false) => "",
    };
    format!("{label}{flow}")
}
