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
    /// The operating contract: `tx.to` when it is a non-infrastructure contract
    /// that re-dispatches value (an MEV bot, DCA executor, private settlement
    /// contract). Populated by [`crate::l3_structure::build_l3_structure_with_registry`].
    /// The EOA only triggers such a contract; the contract is the economic actor.
    pub operating_subject: Option<Address>,
    /// True when `tx.to` is registered infrastructure (a router/aggregator/gateway).
    /// Such a contract is a pass-through, never the economic actor — even when a
    /// protocol event names it (e.g. an Aave `Withdraw` whose `to` is the ETH
    /// gateway). Set in `build_l3_structure_with_registry`; defaults `false`.
    pub tx_to_is_infrastructure: bool,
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
        operating_subject: None,
        tx_to_is_infrastructure: false,
        unsupported_reasons: Vec::new(),
    }
}
