#![forbid(unsafe_code)]

use alloy_primitives::Address;

use crate::l1_evidence::Evidence;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AuthorityStatus {
    TxSignerOnly,
    SingleUserOperationSender,
    MultipleUserOperationsUnsupported,
    SmartAccountOwnerUnverified,
    ForwarderUnverified,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AttributionContext {
    pub tx_signer: Address,
    pub tx_to: Option<Address>,
    pub gas_payer: Address,
    pub account_sender: Option<Address>,
    pub operator: Option<Address>,
    pub paymaster: Option<Address>,
    pub authority_subject: Option<Address>,
    pub authority_status: AuthorityStatus,
    pub beneficiary_candidates: Vec<Address>,
    pub unsupported_reasons: Vec<crate::l3_structure::L3UnsupportedReason>,
}

#[must_use]
pub fn attribution_context_from_evidence(evidence: &Evidence) -> AttributionContext {
    let beneficiary_candidates = evidence.tx.to.into_iter().collect();
    AttributionContext {
        tx_signer: evidence.tx.from,
        tx_to: evidence.tx.to,
        gas_payer: evidence.tx.from,
        account_sender: None,
        operator: None,
        paymaster: None,
        authority_subject: Some(evidence.tx.from),
        authority_status: AuthorityStatus::TxSignerOnly,
        beneficiary_candidates,
        unsupported_reasons: Vec::new(),
    }
}
