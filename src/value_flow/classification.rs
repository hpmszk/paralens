//! Conservative L3 attribution and intent classification.
//!
//! This module intentionally prefers explicit uncertainty over plausible labels. The TVFG remains
//! the ledger spine; this layer records who can be proven from execution evidence and which intent
//! motifs can be emitted without guessing.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use alloy_primitives::{address, Address, B256};
use serde::{Deserialize, Serialize};

use crate::enrichment::{ChainSpecTag, EnrichedTransfer, TransferRef};
use crate::reconstruction::attribution::AttributedTransaction;
use crate::value_flow::tvfg::{EdgeKind, TransactionValueFlow, TxContext};

const USER_OPERATION_EVENT_TOPIC0: B256 = B256::new([
    0x49, 0x62, 0x8f, 0xd1, 0x47, 0x10, 0x06, 0xc1, 0x48, 0x2d, 0xa8, 0x80, 0x28, 0xe9, 0xce, 0x4d,
    0xbb, 0x08, 0x0b, 0x81, 0x5c, 0x9b, 0x03, 0x44, 0xd3, 0x9e, 0x5a, 0x8e, 0x6e, 0xc1, 0x41, 0x9f,
]);

const ENTRYPOINT_V06: Address = address!("5ff137d4b0fdcd49dca30c7cf57e578a026d2789");
const ENTRYPOINT_V07: Address = address!("0000000071727de22e5e9d8baf0edac6f37da032");
const ENTRYPOINT_V08: Address = address!("0x4337084D9E255Ff0702461CF8895CE9E3b5Ff108");
const ENTRYPOINT_V09: Address = address!("0x433709009B8330FDa32311DF1C2AFA402eD8D009");
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClassificationStatus {
    Complete,
    Partial,
    Unknown,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum UnknownReason {
    NoSpecificIntentEvidence,
    EconomicInitiatorUnproven,
    MultipleUserOperationsUnsupported,
    AccountAbstractionContextMissing,
    EventOnlyLedgerNoStateDiff,
    ProtocolClassifierMissing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttributionConfidence {
    Proven,
    Candidate,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvidenceRef {
    Transfer(TransferRef),
    Edge(u32),
    Log(u32),
    Frame(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntentKind {
    Transfer,
    Wrap,
    Unwrap,
    Batch,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentObject {
    pub kind: IntentKind,
    pub status: ClassificationStatus,
    pub confidence: AttributionConfidence,
    pub evidence_refs: Vec<EvidenceRef>,
    pub unknown_reasons: Vec<UnknownReason>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserOperationAttribution {
    pub sender: Address,
    pub paymaster: Option<Address>,
    pub user_op_hash: B256,
    pub log_index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct L3Attribution {
    pub tx_signer: Address,
    pub economic_initiator: Option<Address>,
    pub operator: Option<Address>,
    pub gas_payer: Option<Address>,
    pub aa_sender: Option<Address>,
    pub aa_paymaster: Option<Address>,
    pub beneficiary_candidates: Vec<Address>,
    pub confidence: AttributionConfidence,
    pub unknown_reasons: Vec<UnknownReason>,
    pub user_operations: Vec<UserOperationAttribution>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct L3ClassificationReport {
    pub status: ClassificationStatus,
    pub attribution: L3Attribution,
    pub intents: Vec<IntentObject>,
    pub unknown_reasons: Vec<UnknownReason>,
}

#[must_use]
pub fn tx_context_from_attribution(attr: &AttributedTransaction, chain_id: u64) -> TxContext {
    let root = attr.frames.first();
    let tx_from = root.map(|f| f.from).unwrap_or(Address::ZERO);
    let tx_to = root.and_then(|f| f.to);
    let user_ops = extract_user_operations(attr);

    let (is_eip4337, aa_sender, aa_paymaster) = match user_ops.as_slice() {
        [op] => (true, Some(op.sender), op.paymaster),
        _ => (false, None, None),
    };

    TxContext {
        tx_from,
        tx_to,
        chain_id,
        is_eip4337,
        aa_sender,
        aa_paymaster,
    }
}

#[must_use]
pub fn classify_l3_transaction(
    attr: &AttributedTransaction,
    enriched: &[EnrichedTransfer],
    tvfg: &TransactionValueFlow,
) -> L3ClassificationReport {
    let tx_signer = attr.frames.first().map(|f| f.from).unwrap_or(Address::ZERO);
    let user_operations = extract_user_operations(attr);
    let mut unknown = BTreeSet::new();

    let (economic_initiator, operator, gas_payer, aa_sender, aa_paymaster, confidence) =
        match user_operations.as_slice() {
            [op] => (
                Some(op.sender),
                Some(tx_signer),
                op.paymaster.or(Some(op.sender)),
                Some(op.sender),
                op.paymaster,
                AttributionConfidence::Proven,
            ),
            [] => {
                if entrypoint_was_called(attr) {
                    unknown.insert(UnknownReason::AccountAbstractionContextMissing);
                    unknown.insert(UnknownReason::EconomicInitiatorUnproven);
                }
                (
                    Some(tx_signer),
                    None,
                    Some(tx_signer),
                    None,
                    None,
                    AttributionConfidence::Candidate,
                )
            }
            _ => {
                unknown.insert(UnknownReason::MultipleUserOperationsUnsupported);
                unknown.insert(UnknownReason::EconomicInitiatorUnproven);
                (
                    None,
                    Some(tx_signer),
                    None,
                    None,
                    None,
                    AttributionConfidence::Unknown,
                )
            }
        };

    unknown.insert(UnknownReason::EventOnlyLedgerNoStateDiff);

    let intents = classify_intents(enriched, tvfg);
    if intents.is_empty() {
        unknown.insert(UnknownReason::NoSpecificIntentEvidence);
        unknown.insert(UnknownReason::ProtocolClassifierMissing);
    }

    let status = if unknown.contains(&UnknownReason::MultipleUserOperationsUnsupported) {
        ClassificationStatus::Unsupported
    } else if !unknown.is_empty() {
        ClassificationStatus::Partial
    } else {
        ClassificationStatus::Complete
    };

    L3ClassificationReport {
        status,
        attribution: L3Attribution {
            tx_signer,
            economic_initiator,
            operator,
            gas_payer,
            aa_sender,
            aa_paymaster,
            beneficiary_candidates: beneficiary_candidates(tvfg),
            confidence,
            unknown_reasons: unknown.iter().copied().collect(),
            user_operations,
        },
        intents: if intents.is_empty() {
            vec![IntentObject {
                kind: IntentKind::Unknown,
                status: ClassificationStatus::Unknown,
                confidence: AttributionConfidence::Unknown,
                evidence_refs: Vec::new(),
                unknown_reasons: vec![
                    UnknownReason::NoSpecificIntentEvidence,
                    UnknownReason::ProtocolClassifierMissing,
                ],
            }]
        } else {
            intents
        },
        unknown_reasons: unknown.into_iter().collect(),
    }
}

#[must_use]
pub fn extract_user_operations(attr: &AttributedTransaction) -> Vec<UserOperationAttribution> {
    let mut ops = Vec::new();
    for log in &attr.attributed_logs {
        if !is_entrypoint(log.address) {
            continue;
        }
        if log.topics.first().copied() != Some(USER_OPERATION_EVENT_TOPIC0) {
            continue;
        }
        if log.topics.len() < 3 {
            continue;
        }
        let user_op_hash = log.topics[1];
        let sender = topic_address(log.topics[2]);
        if sender.is_zero() {
            continue;
        }
        let paymaster = log
            .topics
            .get(3)
            .copied()
            .map(topic_address)
            .filter(|a| !a.is_zero());
        ops.push(UserOperationAttribution {
            sender,
            paymaster,
            user_op_hash,
            log_index: log.log_index,
        });
    }
    ops
}

fn classify_intents(
    enriched: &[EnrichedTransfer],
    tvfg: &TransactionValueFlow,
) -> Vec<IntentObject> {
    let mut out = Vec::new();
    for edge in &tvfg.edges {
        let kind = match edge.edge_kind {
            EdgeKind::Wrap => IntentKind::Wrap,
            EdgeKind::Unwrap => IntentKind::Unwrap,
            EdgeKind::Transfer => continue,
        };
        let mut refs = vec![
            EvidenceRef::Edge(edge.id),
            EvidenceRef::Transfer(edge.transfer_ref),
        ];
        if let Some(row) = enriched
            .iter()
            .find(|row| row.transfer_ref == edge.transfer_ref)
            .filter(|row| {
                row.chain_spec_tags.iter().any(|tag| {
                    matches!(
                        tag,
                        ChainSpecTag::WrappedNativeDeposit | ChainSpecTag::WrappedNativeWithdraw
                    )
                })
            })
        {
            refs.push(EvidenceRef::Frame(row.frame_index));
        }
        out.push(IntentObject {
            kind,
            status: ClassificationStatus::Complete,
            confidence: AttributionConfidence::Proven,
            evidence_refs: refs,
            unknown_reasons: Vec::new(),
        });
    }
    out
}

fn beneficiary_candidates(tvfg: &TransactionValueFlow) -> Vec<Address> {
    tvfg.nodes
        .values()
        .filter(|node| {
            node.id != tvfg.mint_source_node_id
                && node.id != tvfg.burn_sink_node_id
                && node.delta.values().any(|d| d.is_positive())
        })
        .map(|node| node.canonical_address)
        .collect()
}

fn entrypoint_was_called(attr: &AttributedTransaction) -> bool {
    attr.frames
        .iter()
        .any(|frame| frame.to.is_some_and(is_entrypoint))
        || attr
            .attributed_logs
            .iter()
            .any(|log| is_entrypoint(log.address))
}

fn is_entrypoint(address: Address) -> bool {
    address == ENTRYPOINT_V06
        || address == ENTRYPOINT_V07
        || address == ENTRYPOINT_V08
        || address == ENTRYPOINT_V09
}

fn topic_address(topic: B256) -> Address {
    Address::from_slice(&topic.as_slice()[12..32])
}
