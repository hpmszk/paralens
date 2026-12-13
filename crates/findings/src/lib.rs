//! The findings schema: the one shape every ParaLens intelligence job writes
//! and every API returns.
//!
//! The design doc's rules are enforced here, in the types, rather than left to
//! documentation:
//!
//! * **Observed fact or inference, always stated.** [`Basis::Observed`] is for
//!   what the data shows directly (these bytes are an EIP-1167 proxy).
//!   [`Basis::Inferred`] is for what a model or heuristic concludes, and must
//!   carry a confidence.
//! * **No finding without evidence.** A [`Finding`] cannot be built, or
//!   deserialized, with an empty evidence list.
//! * **Contracts and behaviour, never people.** A finding's claim comes from the
//!   closed [`Family`] vocabulary. There is no free-text label field, so an API
//!   built on this crate has no way to call an address "criminal".
//! * **Every finding names the job version that produced it**, so history can
//!   be reprocessed and findings compared across versions.
//!
//! A finding's [`Finding::id`] is the content id of its canonical JSON, so two
//! runs that reach the same conclusion from the same evidence produce the same id.

use alloy_primitives::{Address, B256};
use paralens_verify::{content_id, ContentId};
use serde::{Deserialize, Serialize};

/// What a contract is, in the closed vocabulary findings and labels share.
///
/// This is the draft family list from the design doc (ADR 0002). Adding a
/// family is a schema change: add it here, describe it in `eval/README.md`,
/// and label examples of it before any classifier may emit it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    /// Fungible token implementing the ERC-20 interface.
    Erc20Token,
    /// Non-fungible token collection implementing the ERC-721 interface.
    Erc721Collection,
    /// Multi-token contract implementing the ERC-1155 interface.
    Erc1155Collection,
    /// EIP-1167 minimal proxy (clone) delegating to a fixed implementation.
    MinimalProxy,
    /// Upgradeable proxy using EIP-1967 storage slots.
    UpgradeableProxy,
    /// Automated market maker pool.
    DexPool,
    /// Router or aggregator that executes swaps across pools.
    DexRouter,
    /// Lending or borrowing market (deposit, borrow, liquidate).
    LendingMarket,
    /// Privacy pool built on commitments, nullifiers and a proof verifier.
    ZkPrivacyPool,
    /// Multi-signature or smart-account wallet.
    SmartWallet,
    /// Contract built to pull approved assets from users who interact with it.
    Drainer,
    /// Token or contract that lets users buy or deposit but blocks exit.
    Honeypot,
    /// The family is not known. A finding with this family must still describe
    /// observed behaviour in its evidence.
    Unknown,
}

impl Family {
    /// Every family, in declaration order.
    pub const ALL: [Family; 13] = [
        Family::Erc20Token,
        Family::Erc721Collection,
        Family::Erc1155Collection,
        Family::MinimalProxy,
        Family::UpgradeableProxy,
        Family::DexPool,
        Family::DexRouter,
        Family::LendingMarket,
        Family::ZkPrivacyPool,
        Family::SmartWallet,
        Family::Drainer,
        Family::Honeypot,
        Family::Unknown,
    ];

    /// The wire name (`snake_case`), as used in JSON and in label files.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Family::Erc20Token => "erc20_token",
            Family::Erc721Collection => "erc721_collection",
            Family::Erc1155Collection => "erc1155_collection",
            Family::MinimalProxy => "minimal_proxy",
            Family::UpgradeableProxy => "upgradeable_proxy",
            Family::DexPool => "dex_pool",
            Family::DexRouter => "dex_router",
            Family::LendingMarket => "lending_market",
            Family::ZkPrivacyPool => "zk_privacy_pool",
            Family::SmartWallet => "smart_wallet",
            Family::Drainer => "drainer",
            Family::Honeypot => "honeypot",
            Family::Unknown => "unknown",
        }
    }
}

impl std::fmt::Display for Family {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Family {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Family::ALL
            .into_iter()
            .find(|family| family.as_str() == s)
            .ok_or_else(|| format!("unknown family `{s}`"))
    }
}

/// The contract a finding is about. Chain id is part of identity: the same
/// address on two chains is two subjects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Subject {
    pub chain_id: u64,
    pub address: Address,
}

/// Confidence of an inference, in basis points (1..=10_000).
///
/// Integer basis points rather than a float keep content ids stable: the same
/// confidence always serializes to the same bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct Confidence(u16);

impl Confidence {
    pub const MAX_BP: u16 = 10_000;

    /// # Errors
    /// Rejects zero (that is not an inference) and anything above 10 000.
    pub fn from_bp(bp: u16) -> Result<Self, FindingError> {
        if bp == 0 || bp > Self::MAX_BP {
            return Err(FindingError::ConfidenceOutOfRange(bp));
        }
        Ok(Self(bp))
    }

    #[must_use]
    pub fn bp(self) -> u16 {
        self.0
    }
}

impl TryFrom<u16> for Confidence {
    type Error = FindingError;
    fn try_from(bp: u16) -> Result<Self, Self::Error> {
        Self::from_bp(bp)
    }
}

impl From<Confidence> for u16 {
    fn from(c: Confidence) -> u16 {
        c.0
    }
}

/// Whether a finding is something the data shows directly or a conclusion
/// drawn from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "basis", rename_all = "snake_case")]
pub enum Basis {
    /// Directly checkable from the cited evidence by anyone, with no model.
    Observed,
    /// A model's or heuristic's conclusion, with its confidence.
    Inferred { confidence: Confidence },
}

/// One piece of evidence a reader can check for themselves.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Evidence {
    /// The deployed code, identified by its keccak-256 hash (what
    /// `EXTCODEHASH` returns), and what in it supports the claim.
    Bytecode { code_hash: B256, detail: String },
    /// A transaction that shows the behaviour.
    Transaction {
        tx_hash: B256,
        block_number: u64,
        detail: String,
    },
}

impl Evidence {
    fn detail(&self) -> &str {
        match self {
            Evidence::Bytecode { detail, .. } | Evidence::Transaction { detail, .. } => detail,
        }
    }
}

/// The job and version that produced a finding.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Producer {
    /// Stable job name, e.g. `classify.rules`.
    pub job: String,
    /// Version of the job's logic. Bump it whenever its output could change.
    pub version: String,
}

/// A validated finding. Build one with [`Finding::new`]; deserialization runs
/// the same checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "FindingWire")]
pub struct Finding {
    subject: Subject,
    family: Family,
    #[serde(flatten)]
    basis: Basis,
    evidence: Vec<Evidence>,
    producer: Producer,
    /// The block the evidence was read at. Findings can change as a contract's
    /// state or code (through a proxy) changes, so every finding is dated.
    as_of_block: u64,
}

#[derive(Deserialize)]
struct FindingWire {
    subject: Subject,
    family: Family,
    #[serde(flatten)]
    basis: Basis,
    evidence: Vec<Evidence>,
    producer: Producer,
    as_of_block: u64,
}

impl TryFrom<FindingWire> for Finding {
    type Error = FindingError;
    fn try_from(w: FindingWire) -> Result<Self, Self::Error> {
        Finding::new(
            w.subject,
            w.family,
            w.basis,
            w.evidence,
            w.producer,
            w.as_of_block,
        )
    }
}

impl Finding {
    /// # Errors
    /// * [`FindingError::NoEvidence`] when `evidence` is empty.
    /// * [`FindingError::EmptyDetail`] when a piece of evidence does not say
    ///   what it shows.
    /// * [`FindingError::MissingProducer`] when the job or version is blank.
    pub fn new(
        subject: Subject,
        family: Family,
        basis: Basis,
        evidence: Vec<Evidence>,
        producer: Producer,
        as_of_block: u64,
    ) -> Result<Self, FindingError> {
        if evidence.is_empty() {
            return Err(FindingError::NoEvidence);
        }
        if evidence.iter().any(|e| e.detail().trim().is_empty()) {
            return Err(FindingError::EmptyDetail);
        }
        if producer.job.trim().is_empty() || producer.version.trim().is_empty() {
            return Err(FindingError::MissingProducer);
        }
        Ok(Self {
            subject,
            family,
            basis,
            evidence,
            producer,
            as_of_block,
        })
    }

    /// Content id of this finding's canonical JSON.
    ///
    /// # Panics
    /// Never in practice: every field serializes to JSON (no maps with
    /// non-string keys, no floats).
    #[must_use]
    pub fn id(&self) -> ContentId {
        content_id(self).expect("a Finding always serializes to canonical JSON")
    }

    #[must_use]
    pub fn subject(&self) -> Subject {
        self.subject
    }
    #[must_use]
    pub fn family(&self) -> Family {
        self.family
    }
    #[must_use]
    pub fn basis(&self) -> Basis {
        self.basis
    }
    #[must_use]
    pub fn evidence(&self) -> &[Evidence] {
        &self.evidence
    }
    #[must_use]
    pub fn producer(&self) -> &Producer {
        &self.producer
    }
    #[must_use]
    pub fn as_of_block(&self) -> u64 {
        self.as_of_block
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FindingError {
    #[error("a finding needs at least one piece of evidence")]
    NoEvidence,
    #[error("every piece of evidence must say what it shows")]
    EmptyDetail,
    #[error("a finding must name the job and version that produced it")]
    MissingProducer,
    #[error("confidence must be 1..=10000 basis points, got {0}")]
    ConfidenceOutOfRange(u16),
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{address, b256};

    fn subject() -> Subject {
        Subject {
            chain_id: 1,
            address: address!("00000000000000000000000000000000000000aa"),
        }
    }

    fn code_evidence() -> Evidence {
        Evidence::Bytecode {
            code_hash: b256!("1111111111111111111111111111111111111111111111111111111111111111"),
            detail: "runtime code is the EIP-1167 template".into(),
        }
    }

    fn producer() -> Producer {
        Producer {
            job: "classify.rules".into(),
            version: "0.1.0".into(),
        }
    }

    fn observed() -> Finding {
        Finding::new(
            subject(),
            Family::MinimalProxy,
            Basis::Observed,
            vec![code_evidence()],
            producer(),
            21_000_000,
        )
        .unwrap()
    }

    #[test]
    fn a_finding_needs_evidence() {
        let err = Finding::new(
            subject(),
            Family::Unknown,
            Basis::Observed,
            vec![],
            producer(),
            1,
        )
        .unwrap_err();
        assert_eq!(err, FindingError::NoEvidence);
    }

    #[test]
    fn evidence_must_say_what_it_shows() {
        let blank = Evidence::Bytecode {
            code_hash: B256::ZERO,
            detail: "  ".into(),
        };
        let err = Finding::new(
            subject(),
            Family::Unknown,
            Basis::Observed,
            vec![blank],
            producer(),
            1,
        )
        .unwrap_err();
        assert_eq!(err, FindingError::EmptyDetail);
    }

    #[test]
    fn a_finding_names_its_producer() {
        let anonymous = Producer {
            job: "classify.rules".into(),
            version: String::new(),
        };
        let err = Finding::new(
            subject(),
            Family::Unknown,
            Basis::Observed,
            vec![code_evidence()],
            anonymous,
            1,
        )
        .unwrap_err();
        assert_eq!(err, FindingError::MissingProducer);
    }

    #[test]
    fn confidence_is_bounded() {
        assert!(Confidence::from_bp(0).is_err());
        assert!(Confidence::from_bp(10_001).is_err());
        assert_eq!(Confidence::from_bp(9_000).unwrap().bp(), 9_000);
    }

    #[test]
    fn deserialization_runs_the_same_checks() {
        let mut json = serde_json::to_value(observed()).unwrap();
        json["evidence"] = serde_json::json!([]);
        let err = serde_json::from_value::<Finding>(json).unwrap_err();
        assert!(err.to_string().contains("evidence"), "{err}");

        let mut json = serde_json::to_value(observed()).unwrap();
        json["basis"] = "inferred".into();
        json["confidence"] = 0.into();
        assert!(serde_json::from_value::<Finding>(json).is_err());
    }

    #[test]
    fn round_trips_and_keeps_its_id() {
        let finding = observed();
        let text = serde_json::to_string(&finding).unwrap();
        let back: Finding = serde_json::from_str(&text).unwrap();
        assert_eq!(back, finding);
        assert_eq!(back.id(), finding.id());
    }

    #[test]
    fn different_conclusions_have_different_ids() {
        let inferred = Finding::new(
            subject(),
            Family::MinimalProxy,
            Basis::Inferred {
                confidence: Confidence::from_bp(8_000).unwrap(),
            },
            vec![code_evidence()],
            producer(),
            21_000_000,
        )
        .unwrap();
        assert_ne!(inferred.id(), observed().id());
    }

    /// The wire format is the API contract. Changing it breaks every stored
    /// finding's id, so this test must only change together with a version
    /// bump and a migration note.
    #[test]
    fn wire_format_is_pinned() {
        let json = serde_json::to_value(observed()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "subject": {"chain_id": 1, "address": "0x00000000000000000000000000000000000000aa"},
                "family": "minimal_proxy",
                "basis": "observed",
                "evidence": [{
                    "kind": "bytecode",
                    "code_hash": "0x1111111111111111111111111111111111111111111111111111111111111111",
                    "detail": "runtime code is the EIP-1167 template"
                }],
                "producer": {"job": "classify.rules", "version": "0.1.0"},
                "as_of_block": 21000000
            })
        );
    }

    #[test]
    fn family_names_round_trip() {
        for family in Family::ALL {
            assert_eq!(family.as_str().parse::<Family>().unwrap(), family);
            assert_eq!(
                serde_json::to_value(family).unwrap(),
                serde_json::Value::String(family.as_str().into())
            );
        }
    }
}
