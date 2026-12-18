//! `classify.behaviour`: contracts that move approvers' tokens away from them
//! in transactions the approvers did not send.
//!
//! The signal, per partition (`paralens_features::ApprovedPull`):
//!
//! - at least [`MIN_PULLED_APPROVERS`] distinct approvers had tokens moved
//!   by transactions that called this contract but were sent by someone else;
//! - the moved tokens went to at most [`MAX_RECIPIENTS`] addresses, which are
//!   neither the approvers nor the contract;
//! - the contract's code at the end of the partition implements no
//!   interface ParaLens recognises and is not a proxy.
//!
//! Legitimate relayed and meta-transaction flows can produce the same
//! footprint, which is why the finding is inferred, carries every pull it
//! relies on as evidence, and has a fixed confidence of [`CONFIDENCE_BPS`]
//! that is **not calibrated**. Calibration needs labelled drainers in the
//! evaluation set (ADR 0003); until then, treat it as a lead, not a verdict.

use std::collections::BTreeSet;

use alloy_primitives::Address;
use paralens_bytecode::Analysis;
use paralens_features::{ApprovedPull, ContractActivity};
use paralens_findings::{Basis, Confidence, Evidence, Family, Finding, Producer, Subject};

pub const JOB: &str = "classify.behaviour";
pub const VERSION: &str = "0.1.1";

pub const MIN_PULLED_APPROVERS: u64 = 3;
pub const MAX_RECIPIENTS: u64 = 2;
/// Fixed and uncalibrated; see the module documentation.
pub const CONFIDENCE_BPS: u16 = 5_000;
/// Evidence transactions cited per finding.
pub const MAX_EVIDENCE: usize = 5;

#[must_use]
pub fn producer() -> Producer {
    Producer {
        job: JOB.into(),
        version: VERSION.into(),
    }
}

/// Is this contract worth a code read? Cheap test on activity alone.
#[must_use]
pub fn is_candidate(activity: &ContractActivity) -> bool {
    activity.pulled_approvers >= MIN_PULLED_APPROVERS && activity.pull_recipients <= MAX_RECIPIENTS
}

/// Assess one candidate. `code` is the contract's analysis at `as_of_block`
/// (the partition's last block); `pulls` are the partition's pulls by it.
#[must_use]
pub fn assess(
    subject: Subject,
    code: &Analysis,
    activity: &ContractActivity,
    pulls: &[ApprovedPull],
    as_of_block: u64,
) -> Option<Finding> {
    if !is_candidate(activity)
        || code.size == 0
        || code.proxy.is_some()
        || !code.interfaces.is_empty()
    {
        return None;
    }
    let mine: Vec<&ApprovedPull> = pulls
        .iter()
        .filter(|p| p.spender == subject.address)
        .collect();
    let recipients: BTreeSet<Address> = mine.iter().map(|p| p.recipient).collect();
    if recipients.contains(&subject.address) || recipients.len() as u64 > MAX_RECIPIENTS {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut evidence = vec![Evidence::Bytecode {
        code_hash: code.code_hash,
        detail: format!(
            "runtime code at block {as_of_block} implements none of the interfaces ParaLens recognises and is not a proxy"
        ),
    }];
    for p in &mine {
        if evidence.len() > MAX_EVIDENCE || !seen.insert(p.approver) {
            continue;
        }
        evidence.push(Evidence::Transaction {
            tx_hash: p.tx_hash,
            block_number: p.block_number,
            detail: format!(
                "moved {} tokens of {} from {} (which had approved this contract) to {} in a transaction sent by {}",
                p.standard.as_str(),
                p.token,
                p.approver,
                p.recipient,
                p.caller
            ),
        });
    }
    let confidence = Confidence::from_bp(CONFIDENCE_BPS).expect("constant is in range");
    Finding::new(
        subject,
        Family::Drainer,
        Basis::Inferred { confidence },
        evidence,
        producer(),
        as_of_block,
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{B256, U256};
    use paralens_decode::Standard;

    fn pull(approver: u8, recipient: u8) -> ApprovedPull {
        ApprovedPull {
            block_number: 10,
            tx_hash: B256::repeat_byte(approver),
            tx_index: 0,
            log_index: 0,
            batch_index: 0,
            spender: Address::repeat_byte(0x5c),
            token: Address::repeat_byte(0x70),
            standard: Standard::Erc20,
            approver: Address::repeat_byte(approver),
            recipient: Address::repeat_byte(recipient),
            caller: Address::repeat_byte(0xee),
            amount: U256::from(1),
        }
    }

    fn activity(pulled: u64, recipients: u64) -> ContractActivity {
        ContractActivity {
            address: Address::repeat_byte(0x5c),
            pulled_approvers: pulled,
            pull_recipients: recipients,
            approved_pulls: pulled,
            ..ContractActivity::default()
        }
    }

    fn plain_code() -> Analysis {
        paralens_bytecode::analyze(&[0x60, 0x00, 0x60, 0x00, 0xfd])
    }

    fn subject() -> Subject {
        Subject {
            chain_id: 1,
            address: Address::repeat_byte(0x5c),
        }
    }

    #[test]
    fn flags_concentrated_third_party_pulls_from_an_unrecognised_contract() {
        let pulls = vec![pull(1, 0xd0), pull(2, 0xd0), pull(3, 0xd1)];
        let f = assess(subject(), &plain_code(), &activity(3, 2), &pulls, 99).unwrap();
        assert_eq!(f.family(), Family::Drainer);
        assert!(matches!(f.basis(), Basis::Inferred { .. }));
        assert_eq!(f.evidence().len(), 4, "code plus one pull per approver");
    }

    #[test]
    fn abstains_below_the_threshold_or_on_known_shapes() {
        let pulls = vec![pull(1, 0xd0), pull(2, 0xd0)];
        assert!(assess(subject(), &plain_code(), &activity(2, 1), &pulls, 99).is_none());
        // Spread across many recipients: looks like routing, not collection.
        let spread: Vec<_> = (1..=4).map(|i| pull(i, 0xd0 + i)).collect();
        assert!(assess(subject(), &plain_code(), &activity(4, 4), &spread, 99).is_none());
        // A recognised interface (here ERC-20) abstains.
        let mut erc20 = plain_code();
        erc20.interfaces = vec![paralens_bytecode::Interface::Erc20];
        let pulls = vec![pull(1, 0xd0), pull(2, 0xd0), pull(3, 0xd0)];
        assert!(assess(subject(), &erc20, &activity(3, 1), &pulls, 99).is_none());
        // No code at the block: nothing to say.
        assert!(assess(
            subject(),
            &paralens_bytecode::analyze(&[]),
            &activity(3, 1),
            &pulls,
            99
        )
        .is_none());
    }
}
