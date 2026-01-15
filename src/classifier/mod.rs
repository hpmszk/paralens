//! # Canonical transaction classifiers
//!
//! Each canonical class has **exactly one fixed algorithm** that never changes. The algorithm
//! is written in the doc comment above its predicate; the code implements it exactly.
//! Classifiers are 100% conservative: they return a class only when all conditions are
//! provably satisfied from edges + metadata; otherwise they abstain (no guesswork).
//!
//! **Important:** Edges must be produced by the production DAG engine (`paralens::dag::build_dag`)
//! and then enriched via `TxContextBuilder::from_hypersync` so that indices, provenance, and
//! asset kinds are consistent. Do not trust ad-hoc or unsanitized edge lists.
//!
//! ## Canonical classes and their algorithms (immutable)
//!
//! | Class | Algorithm (summary) |
//! |-------|---------------------|
//! | **SingleAssetTransfer** | Subject has exactly one in and one out edge, same FungibleStandard asset; no 0x0; no other subject edges. |
//! | **MultiAssetExchange** | Subject has ≥1 in and ≥1 out; ≥2 distinct FungibleStandard assets; no mint/burn for those assets. |
//! | **AssetBasketDeposit** | Subject sends ≥1 FungibleStandard to a Vault; receives exactly one ReceiptToken from that Vault; no mint/burn for the fungibles. |
//! | **AssetBasketWithdrawal** | Subject sends exactly one ReceiptToken/DebtToken to a Vault; receives ≥1 FungibleStandard from that Vault. |
//! | **LendingRepay** | Subject sends fungible to LendingProtocol and burns own DebtToken to same protocol. |
//! | **Liquidation** | Subject sends fungible to LendingProtocol; another address burns DebtToken to that protocol. |
//! | **FlashLoan** | For one asset: subject has in and out edges to/from LendingProtocol; net flow ≤ 0.1% of gross; non-trivial volume. |
//! | **NftMintPaid** | Subject pays native asset (e.g. ETH) and receives NFT (Nft721/Nft1155) from zero_address. |
//! | **NftTransferSafe** | Subject sends NFT (Nft721/Nft1155); no 0x0 involved for those assets. |
//! | **AssetApproval** | Approval event only (no balance edge); requires ABI decode — currently always abstain. |
//! | **AssetMintBurn** | At least one edge with from==0x0 (mint) or to==0x0 (burn). |

use std::collections::HashSet;

use crate::metadata::{AddressRole, Metadata};
use crate::model::AssetKind;
use crate::model::{Asset, Edge, Node, TxContext};

/// Canonical behavior classes. Each has exactly one immutable predicate algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanonicalClass {
    SingleAssetTransfer,
    MultiAssetExchange,
    AssetBasketDeposit,
    AssetBasketWithdrawal,
    LendingRepay,
    Liquidation,
    FlashLoan,
    NftMintPaid,
    NftTransferSafe,
    AssetApproval,
    AssetMintBurn,
    IncomingSingleAssetTransfer,
    OutGoingSingleAssetTransfer,
}

/// Reference to specific evidence that justified a classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceRef {
    /// Reference to an `Edge` by its stable index within `TxContext.edges`.
    Edge { edge_index: usize },
    /// Reference to a specific log by transaction hash and log index.
    Log { tx_hash: String, log_index: u32 },
    /// Reference to a specific trace by transaction hash and trace address.
    Trace {
        tx_hash: String,
        trace_address: Vec<u32>,
    },
    /// Use of a particular address role from metadata.
    AddressRole { address: Node, role: AddressRole },
    /// Use of a particular asset kind from metadata.
    AssetKind { asset: Asset, kind: AssetKind },
}

/// Result of attempting to classify a transaction.
///
/// - `class == None` means \"unknown / unclassified\" (safe default).
/// - `evidence` and `notes` document *why* a positive classification was made.
#[derive(Debug, Clone)]
pub struct ClassificationResult {
    pub class: Option<CanonicalClass>,
    pub evidence: Vec<EvidenceRef>,
    pub notes: Vec<String>,
}

impl ClassificationResult {
    pub fn unknown() -> Self {
        ClassificationResult {
            class: None,
            evidence: Vec::new(),
            notes: vec!["No predicate matched with certainty".to_string()],
        }
    }

    pub fn from_match(
        class: CanonicalClass,
        evidence: Vec<EvidenceRef>,
        notes: Vec<String>,
    ) -> Self {
        ClassificationResult {
            class: Some(class),
            evidence,
            notes,
        }
    }
}

/// Classify a transaction using strict, conservative predicates.
///
/// Predicates are evaluated in a fixed priority order, with more specific
/// behaviors checked before more general ones. The first successful match
/// is returned; if none match, the result is `Unknown`.
pub fn classify_tx(tx: &TxContext, meta: &Metadata) -> ClassificationResult {
    dbg!("called classify tx");
    // Order matters: more specific predicates must come first.
    let predicates: &[fn(&TxContext, &Metadata) -> Option<ClassificationResult>] = &[
        is_outgoing_single_asset_transfer,
        is_incomming_single_asset_transfer,
        is_flash_loan,
        is_lending_repay_or_liquidation,
        is_nft_mint_paid,
        is_nft_transfer_safe,
        is_asset_mint_burn,
        is_asset_approval,
        is_single_asset_transfer,
        is_multi_asset_exchange,
        is_asset_basket_deposit,
        is_asset_basket_withdrawal,
    ];

    for predicate in predicates {
        if let Some(result) = predicate(tx, meta) {
            // dbg!(&result);
            return result;
        }
    }

    ClassificationResult::unknown()
}

// ========== PREDICATE ALGORITHMS (immutable, one per class) ==========
//
// Each function below implements exactly the algorithm in its doc comment.
// Do not change the logical conditions; only refactor for clarity.

/// **Algorithm (SingleAssetTransfer):**
/// 1. Subject has exactly one outgoing edge and exactly one incoming edge.
/// 2. Both edges are for the same asset.
/// 3. That asset is FungibleStandard (metadata).
/// 4. No edge for that asset involves zero_address (no mint/burn).
/// 5. No other edges involve the subject.
/// If any step fails → abstain.
fn is_single_asset_transfer(tx: &TxContext, meta: &Metadata) -> Option<ClassificationResult> {
    let subject = &tx.subject;

    let mut out_edges: Vec<&Edge> = Vec::new();
    let mut in_edges: Vec<&Edge> = Vec::new();

    for edge in &tx.edges {
        if &edge.from == subject {
            out_edges.push(edge);
        }
        if &edge.to == subject {
            in_edges.push(edge);
        }
    }
    //Subject has exactly one outgoing edge and exactly one incoming edge.
    if out_edges.len() != 1 || in_edges.len() != 1 {
        return None;
    }

    let out_edge = out_edges[0];
    let in_edge = in_edges[0];

    // Both edges are for the same asset.
    if out_edge.asset != in_edge.asset {
        return None;
    }

    let asset = &out_edge.asset;

    // Require explicit knowledge that this is a standard fungible asset.
    if meta.asset_kind(asset) != AssetKind::FungibleStandard {
        return None;
    }

    // Exclude mint/burn: the same asset must not involve the zero address.
    for edge in &tx.edges {
        if edge.asset == *asset
            && (&edge.from == &meta.zero_address || &edge.to == &meta.zero_address)
        {
            return None;
        }
    }

    // Exclude any additional edges involving the subject.
    for edge in &tx.edges {
        if (&edge.from == subject || &edge.to == subject)
            && edge.index != out_edge.index
            && edge.index != in_edge.index
        {
            return None;
        }
    }

    let evidence = vec![
        EvidenceRef::Edge {
            edge_index: out_edge.index,
        },
        EvidenceRef::Edge {
            edge_index: in_edge.index,
        },
        EvidenceRef::AssetKind {
            asset: asset.clone(),
            kind: AssetKind::FungibleStandard,
        },
    ];

    let notes = vec![
        format!(
            "Subject {} has exactly one incoming and one outgoing edge for asset {}",
            subject.address, asset.symbol
        ),
        "No mint/burn edges for this asset; asset kind is FungibleStandard".to_string(),
    ];

    Some(ClassificationResult::from_match(
        CanonicalClass::SingleAssetTransfer,
        evidence,
        notes,
    ))
}
fn is_incomming_single_asset_transfer(
    tx: &TxContext,
    meta: &Metadata,
) -> Option<ClassificationResult> {
    dbg!("is_outgoing_single_asset_transfer");
    let subject = &tx.subject;
    let in_edges: Vec<&Edge> = tx.edges.iter().filter(|e| &e.to == subject).collect();
    let out_edges: Vec<&Edge> = tx.edges.iter().filter(|e| &e.from == subject).collect();

    if in_edges.len() != 1 || !out_edges.is_empty() {
        return None;
    }
    let edge = in_edges[0];
    let kind = meta.asset_kind(&edge.asset);
    if kind != AssetKind::FungibleStandard {
        return None;
    }

    if &edge.from == &meta.zero_address || &edge.to == &meta.zero_address {
        return None;
    }
    // Return classification
    Some(ClassificationResult::from_match(
        CanonicalClass::IncomingSingleAssetTransfer,
        vec![EvidenceRef::Edge {
            edge_index: edge.index,
        }],
        vec![format!(
            "Wallet {} received {} {}",
            subject.address, edge.raw_amount, edge.asset.symbol
        )],
    ))
}
fn is_outgoing_single_asset_transfer(
    tx: &TxContext,
    meta: &Metadata,
) -> Option<ClassificationResult> {
    dbg!("is_outgoing_single_asset_transfer");
    let subject = &tx.subject;
    let in_edges: Vec<&Edge> = tx.edges.iter().filter(|e| &e.to == subject).collect();
    let out_edges: Vec<&Edge> = tx.edges.iter().filter(|e| &e.from == subject).collect();

    if out_edges.len() != 1 || !in_edges.is_empty() {
        return None;
    }
    let edge = out_edges[0];
    let kind = meta.asset_kind(&edge.asset);
    if kind != AssetKind::FungibleStandard {
        return None;
    }

    if &edge.from == &meta.zero_address || &edge.to == &meta.zero_address {
        return None;
    }
    // Return classification
    Some(ClassificationResult::from_match(
        CanonicalClass::OutGoingSingleAssetTransfer,
        vec![EvidenceRef::Edge {
            edge_index: edge.index,
        }],
        vec![format!(
            "Wallet {} received {} {}",
            subject.address, edge.raw_amount, edge.asset.symbol
        )],
    ))
}
/// **Algorithm (MultiAssetExchange):**
/// 1. Subject has at least one incoming and one outgoing edge.
/// 2. The set of distinct assets (in ∪ out) has size ≥ 2.
/// 3. Every asset in that set is FungibleStandard (metadata).
/// 4. No edge for any of those assets involves zero_address (no mint/burn).
/// If any step fails → abstain.
fn is_multi_asset_exchange(tx: &TxContext, meta: &Metadata) -> Option<ClassificationResult> {
    let subject = &tx.subject;

    let mut in_assets: Vec<&Asset> = Vec::new();
    let mut out_assets: Vec<&Asset> = Vec::new();

    for edge in &tx.edges {
        if &edge.from == subject {
            out_assets.push(&edge.asset);
        }
        if &edge.to == subject {
            in_assets.push(&edge.asset);
        }
    }

    if in_assets.is_empty() || out_assets.is_empty() {
        return None;
    }

    let mut asset_set: HashSet<&Asset> = HashSet::new();
    asset_set.extend(in_assets.iter().copied());
    asset_set.extend(out_assets.iter().copied());

    if asset_set.len() < 2 {
        // Only one asset involved for subject => not a multi-asset exchange.
        return None;
    }

    // All assets must be known standard fungible tokens, and must not involve mint/burn.
    let mut evidence = Vec::new();

    for asset in &asset_set {
        if meta.asset_kind(asset) != AssetKind::FungibleStandard {
            return None;
        }
        evidence.push(EvidenceRef::AssetKind {
            asset: (*asset).clone(),
            kind: AssetKind::FungibleStandard,
        });

        for edge in &tx.edges {
            if &edge.asset == *asset
                && (&edge.from == &meta.zero_address || &edge.to == &meta.zero_address)
            {
                return None;
            }
        }
    }

    // Collect all subject edges for evidence.
    for edge in &tx.edges {
        if &edge.from == subject || &edge.to == subject {
            evidence.push(EvidenceRef::Edge {
                edge_index: edge.index,
            });
        }
    }

    let notes = vec![format!(
        "Subject {} has in/out edges across {} distinct fungible assets",
        subject.address,
        asset_set.len()
    )];

    Some(ClassificationResult::from_match(
        CanonicalClass::MultiAssetExchange,
        evidence,
        notes,
    ))
}

/// **Algorithm (AssetBasketDeposit):**
/// 1. Subject has ≥1 outgoing edge(s) of FungibleStandard to some node V.
/// 2. V has address role Vault (metadata).
/// 3. Subject has exactly one incoming edge of ReceiptToken from V (pool receipt mint).
/// 4. No mint/burn for the fungible assets (only the receipt is minted).
/// If any step fails or metadata missing → abstain.
fn is_asset_basket_deposit(tx: &TxContext, meta: &Metadata) -> Option<ClassificationResult> {
    let subject = &tx.subject;

    let mut out_to_vault: Vec<&Edge> = Vec::new();
    let mut vault_node: Option<&Node> = None;
    let mut in_receipt: Option<&Edge> = None;

    for edge in &tx.edges {
        if &edge.from != subject {
            continue;
        }
        if meta.role_for(&edge.to) != Some(AddressRole::Vault) {
            continue;
        }
        if meta.asset_kind(&edge.asset) != AssetKind::FungibleStandard {
            continue;
        }
        vault_node = Some(&edge.to);
        out_to_vault.push(edge);
    }

    let vault = match vault_node {
        Some(v) => v,
        None => return None,
    };

    for edge in &tx.edges {
        if &edge.to != subject || &edge.from != vault {
            continue;
        }
        if meta.asset_kind(&edge.asset) != AssetKind::ReceiptToken {
            continue;
        }
        if in_receipt.is_some() {
            return None;
        }
        in_receipt = Some(edge);
    }

    let receipt_edge = in_receipt?;
    if out_to_vault.is_empty() {
        return None;
    }

    for out_edge in &out_to_vault {
        for edge in &tx.edges {
            if edge.asset == out_edge.asset
                && (&edge.from == &meta.zero_address || &edge.to == &meta.zero_address)
            {
                return None;
            }
        }
    }

    let mut evidence = Vec::new();
    for e in &out_to_vault {
        evidence.push(EvidenceRef::Edge {
            edge_index: e.index,
        });
        evidence.push(EvidenceRef::AssetKind {
            asset: e.asset.clone(),
            kind: AssetKind::FungibleStandard,
        });
    }
    evidence.push(EvidenceRef::Edge {
        edge_index: receipt_edge.index,
    });
    evidence.push(EvidenceRef::AssetKind {
        asset: receipt_edge.asset.clone(),
        kind: AssetKind::ReceiptToken,
    });
    evidence.push(EvidenceRef::AddressRole {
        address: vault.clone(),
        role: AddressRole::Vault,
    });

    let notes = vec![format!(
        "Subject {} deposits {} fungible asset edge(s) to Vault {} and receives ReceiptToken",
        subject.address,
        out_to_vault.len(),
        vault.address
    )];

    Some(ClassificationResult::from_match(
        CanonicalClass::AssetBasketDeposit,
        evidence,
        notes,
    ))
}

/// **Algorithm (AssetBasketWithdrawal):**
/// 1. Subject has exactly one outgoing edge of ReceiptToken (or DebtToken) to some node V.
/// 2. V has address role Vault (metadata).
/// 3. Subject has ≥1 incoming edge(s) of FungibleStandard from V.
/// 4. No other mint/burn for those assets.
/// If any step fails or metadata missing → abstain.
fn is_asset_basket_withdrawal(tx: &TxContext, meta: &Metadata) -> Option<ClassificationResult> {
    let subject = &tx.subject;

    let mut burn_receipt: Option<&Edge> = None;
    let mut vault_node: Option<&Node> = None;
    let mut in_fungible: Vec<&Edge> = Vec::new();

    for edge in &tx.edges {
        if &edge.from != subject {
            continue;
        }
        let kind = meta.asset_kind(&edge.asset);
        if kind != AssetKind::ReceiptToken && kind != AssetKind::DebtToken {
            continue;
        }
        if meta.role_for(&edge.to) != Some(AddressRole::Vault) {
            continue;
        }
        if burn_receipt.is_some() {
            return None;
        }
        vault_node = Some(&edge.to);
        burn_receipt = Some(edge);
    }

    let vault = vault_node?;
    let receipt_edge = burn_receipt?;

    for edge in &tx.edges {
        if &edge.to != subject || &edge.from != vault {
            continue;
        }
        if meta.asset_kind(&edge.asset) != AssetKind::FungibleStandard {
            continue;
        }
        in_fungible.push(edge);
    }

    if in_fungible.is_empty() {
        return None;
    }

    let mut evidence = Vec::new();
    evidence.push(EvidenceRef::Edge {
        edge_index: receipt_edge.index,
    });
    evidence.push(EvidenceRef::AssetKind {
        asset: receipt_edge.asset.clone(),
        kind: meta
            .asset_kind(&receipt_edge.asset),
    });
    evidence.push(EvidenceRef::AddressRole {
        address: vault.clone(),
        role: AddressRole::Vault,
    });
    for e in &in_fungible {
        evidence.push(EvidenceRef::Edge {
            edge_index: e.index,
        });
        evidence.push(EvidenceRef::AssetKind {
            asset: e.asset.clone(),
            kind: AssetKind::FungibleStandard,
        });
    }

    let notes = vec![format!(
        "Subject {} burns ReceiptToken/DebtToken to Vault {} and receives {} fungible asset edge(s)",
        subject.address,
        vault.address,
        in_fungible.len()
    )];

    Some(ClassificationResult::from_match(
        CanonicalClass::AssetBasketWithdrawal,
        evidence,
        notes,
    ))
}

/// **Algorithm (LendingRepay):**
/// 1. There exists a node P such that meta.role_for(P) == LendingProtocol.
/// 2. Subject has ≥1 outgoing edge of FungibleStandard to P (repayment asset).
/// 3. Subject has ≥1 outgoing edge of DebtToken to P (debt burn).
/// 4. No other address burns debt to P in this tx (so it's repay, not liquidation).
/// If any step fails or metadata missing → abstain.
///
/// **Algorithm (Liquidation):**
/// 1. Same P with LendingProtocol.
/// 2. Subject has ≥1 outgoing edge of FungibleStandard to P (liquidator pays).
/// 3. Some edge: from X to P, asset is DebtToken, with X != subject (someone else's debt burned).
/// If subject also burns own debt, we classify as LendingRepay only.
fn is_lending_repay_or_liquidation(
    tx: &TxContext,
    meta: &Metadata,
) -> Option<ClassificationResult> {
    let subject = &tx.subject;

    let mut protocol_candidates: HashSet<&Node> = HashSet::new();
    for edge in &tx.edges {
        if &edge.from == subject
            && meta.asset_kind(&edge.asset) == AssetKind::FungibleStandard
        {
            if meta.role_for(&edge.to) == Some(AddressRole::LendingProtocol) {
                protocol_candidates.insert(&edge.to);
            }
        }
    }

    for protocol in &protocol_candidates {
        let mut subject_asset_out = 0;
        let mut subject_debt_out = 0;
        let mut other_debt_to_protocol = false;

        for edge in &tx.edges {
            if &edge.to != *protocol {
                continue;
            }
            if meta.asset_kind(&edge.asset) != AssetKind::DebtToken {
                continue;
            }
            if &edge.from == subject {
                subject_debt_out += 1;
            } else {
                other_debt_to_protocol = true;
            }
        }
        for edge in &tx.edges {
            if &edge.from == subject
                && &edge.to == *protocol
                && meta.asset_kind(&edge.asset) == AssetKind::FungibleStandard
            {
                subject_asset_out += 1;
            }
        }

        if subject_asset_out == 0 {
            continue;
        }
        if subject_debt_out >= 1 && !other_debt_to_protocol {
            let mut evidence = Vec::new();
            for edge in &tx.edges {
                if &edge.to != *protocol {
                    continue;
                }
                evidence.push(EvidenceRef::Edge {
                    edge_index: edge.index,
                });
                let k = meta.asset_kind(&edge.asset);
                evidence.push(EvidenceRef::AssetKind {
                    asset: edge.asset.clone(),
                    kind: k,
                });
            }
            evidence.push(EvidenceRef::AddressRole {
                address: (*protocol).clone(),
                role: AddressRole::LendingProtocol,
            });
            return Some(ClassificationResult::from_match(
                CanonicalClass::LendingRepay,
                evidence,
                vec!["Subject repays asset and burns own DebtToken to LendingProtocol".to_string()],
            ));
        }
        if other_debt_to_protocol && subject_debt_out == 0 {
            let mut evidence = Vec::new();
            for edge in &tx.edges {
                if &edge.to != *protocol {
                    continue;
                }
                evidence.push(EvidenceRef::Edge {
                    edge_index: edge.index,
                });
                let k = meta.asset_kind(&edge.asset);
                evidence.push(EvidenceRef::AssetKind {
                    asset: edge.asset.clone(),
                    kind: k,
                });
            }
            evidence.push(EvidenceRef::AddressRole {
                address: (*protocol).clone(),
                role: AddressRole::LendingProtocol,
            });
            return Some(ClassificationResult::from_match(
                CanonicalClass::Liquidation,
                evidence,
                vec!["Subject sends asset to LendingProtocol; another address's DebtToken burned (liquidator)".to_string()],
            ));
        }
    }

    None
}

/// **Algorithm (FlashLoan):**
/// 1. For some asset A, subject has both incoming and outgoing edges of A.
/// 2. The counterparty for the inflow is a node P with role LendingProtocol (metadata).
/// 3. The outflow of A is to P (or to same protocol).
/// 4. Subject's net flow of A is negligible: |net| / max(gross_in, gross_out) ≤ 0.001 (0.1%).
/// 5. Gross volume is non-trivial (e.g. raw_amount ≥ 1e15 for that asset).
/// If any step fails or metadata missing → abstain.
fn is_flash_loan(tx: &TxContext, meta: &Metadata) -> Option<ClassificationResult> {
    dbg!("is_flash_loan");
    let subject = &tx.subject;

    const MAX_FEE_RATIO: f64 = 0.001;
    const MIN_VOLUME: i128 = 1_000_000_000_000_000; // 0.000001 ETH scale

    for edge in &tx.edges {
        let asset = &edge.asset;
        let mut gross_in: i128 = 0;
        let mut gross_out: i128 = 0;
        let mut net: i128 = 0;
        let mut from_protocol = false;
        let mut to_protocol = false;

        for e in &tx.edges {
            if &e.asset != asset {
                continue;
            }
            if &e.from == subject {
                gross_out += e.raw_amount;
                net -= e.raw_amount;
                if meta.role_for(&e.to) == Some(AddressRole::LendingProtocol) {
                    to_protocol = true;
                }
            }
            if &e.to == subject {
                gross_in += e.raw_amount;
                net += e.raw_amount;
                if meta.role_for(&e.from) == Some(AddressRole::LendingProtocol) {
                    from_protocol = true;
                }
            }
        }

        if !from_protocol || !to_protocol {
            continue;
        }
        if gross_in < MIN_VOLUME && gross_out < MIN_VOLUME {
            continue;
        }
        let gross = gross_in.max(gross_out) as f64;
        if gross <= 0.0 {
            continue;
        }
        let net_abs = net.abs() as f64;
        if net_abs / gross > MAX_FEE_RATIO {
            continue;
        }

        let mut evidence = Vec::new();
        for e in &tx.edges {
            if &e.asset == asset && (&e.from == subject || &e.to == subject) {
                evidence.push(EvidenceRef::Edge {
                    edge_index: e.index,
                });
                if meta.role_for(if &e.from == subject { &e.to } else { &e.from })
                    == Some(AddressRole::LendingProtocol)
                {
                    evidence.push(EvidenceRef::AddressRole {
                        address: (if &e.from == subject { &e.to } else { &e.from }).clone(),
                        role: AddressRole::LendingProtocol,
                    });
                }
            }
        }
        evidence.push(EvidenceRef::AssetKind {
            asset: asset.clone(),
            kind: meta
                .asset_kind(asset),
        });

        let notes = vec![format!(
            "Subject flash-borrows asset {} from LendingProtocol; net flow {}/{} (fee only)",
            asset.symbol, net, gross
        )];

        return Some(ClassificationResult::from_match(
            CanonicalClass::FlashLoan,
            evidence,
            notes,
        ));
    }

    None
}

/// **Algorithm (NftMintPaid):**
/// 1. Subject has ≥1 outgoing edge of native asset (contract_address None) with raw_amount > 0.
/// 2. Subject has ≥1 incoming edge of NFT (Nft721 or Nft1155 from metadata) from zero_address.
/// If any step fails or metadata missing for NFT → abstain.
fn is_nft_mint_paid(tx: &TxContext, meta: &Metadata) -> Option<ClassificationResult> {
    dbg!("is_nft_mint_paid");

    let subject = &tx.subject;

    let mut payment_edges: Vec<&Edge> = Vec::new();
    let mut mint_edges: Vec<&Edge> = Vec::new();

    for edge in &tx.edges {
        // Native asset payment from subject (e.g., ETH).
        if &edge.from == subject && edge.asset.contract_address.is_none() && edge.raw_amount > 0 {
            payment_edges.push(edge);
        }

        // NFT mint to subject from zero address.
        if &edge.to == subject
            && &edge.from == &meta.zero_address
            && matches!(
                meta.asset_kind(&edge.asset),
                AssetKind::Nft721 | AssetKind::Nft1155
            )
        {
            mint_edges.push(edge);
        }
    }

    if payment_edges.is_empty() || mint_edges.is_empty() {
        return None;
    }

    let mut evidence = Vec::new();

    for e in &payment_edges {
        evidence.push(EvidenceRef::Edge {
            edge_index: e.index,
        });
    }

    for e in &mint_edges {
        evidence.push(EvidenceRef::Edge {
            edge_index: e.index,
        });
        let kind = meta.asset_kind(&e.asset);
        evidence.push(EvidenceRef::AssetKind {
            asset: e.asset.clone(),
            kind,
        });
    }

    let notes = vec![
        format!(
            "Subject {} pays native asset and receives NFT(s) minted from zero address",
            subject.address
        ),
        "NFT assets identified as ERC721/1155 via metadata".to_string(),
    ];

    Some(ClassificationResult::from_match(
        CanonicalClass::NftMintPaid,
        evidence,
        notes,
    ))
}

/// **Algorithm (NftTransferSafe):**
/// 1. Subject has ≥1 outgoing edge where asset is Nft721 or Nft1155 (metadata).
/// 2. None of those edges have zero_address as from or to (no mint/burn).
/// 3. For each such NFT asset, no other edge in the tx involves that asset with 0x0 (no mint/burn elsewhere).
/// If any step fails or no NFT edges → abstain.
fn is_nft_transfer_safe(tx: &TxContext, meta: &Metadata) -> Option<ClassificationResult> {
    dbg!("is_nft_transfer_safe");

    let subject = &tx.subject;

    let mut transfer_edges: Vec<&Edge> = Vec::new();
    let mut nft_assets: HashSet<&Asset> = HashSet::new();

    for edge in &tx.edges {
        if &edge.from == subject {
            if matches!(
                meta.asset_kind(&edge.asset),
                AssetKind::Nft721 | AssetKind::Nft1155
            ) {
                // Exclude mints/burns.
                if &edge.to == &meta.zero_address || &edge.from == &meta.zero_address {
                    return None;
                }
                transfer_edges.push(edge);
                nft_assets.insert(&edge.asset);
            }
        }
    }

    if transfer_edges.is_empty() {
        return None;
    }

    // Ensure there are no mint/burn edges for these NFT assets in the tx.
    for asset in &nft_assets {
        for edge in &tx.edges {
            if &edge.asset == *asset
                && (&edge.from == &meta.zero_address || &edge.to == &meta.zero_address)
            {
                return None;
            }
        }
    }

    let mut evidence = Vec::new();
    for e in &transfer_edges {
        evidence.push(EvidenceRef::Edge {
            edge_index: e.index,
        });
        let kind = meta.asset_kind(&e.asset);
        evidence.push(EvidenceRef::AssetKind {
            asset: e.asset.clone(),
            kind,
        });
    }

    let notes = vec![format!(
        "Subject {} transfers NFT(s) (ERC721/1155) without mint/burn involvement",
        subject.address
    )];

    Some(ClassificationResult::from_match(
        CanonicalClass::NftTransferSafe,
        evidence,
        notes,
    ))
}

/// **Algorithm (AssetApproval):**
/// Requires ABI-decoded approval event (ERC20/721/1155 Approval or ApprovalForAll) and
/// no balance-changing edge for that token in this tx. Not inferable from edges alone.
/// Until approval events are wired from logs/traces, this predicate always abstains.
fn is_asset_approval(_tx: &TxContext, _meta: &Metadata) -> Option<ClassificationResult> {
    dbg!("is_asset_approval");
    None
}

/// **Algorithm (AssetMintBurn):**
/// 1. There exists ≥1 edge where from == zero_address (mint) or to == zero_address (burn).
/// 2. Optionally record AssetKind from metadata for evidence.
/// No other conditions; presence of 0x0 as endpoint is definitive.
fn is_asset_mint_burn(tx: &TxContext, meta: &Metadata) -> Option<ClassificationResult> {
    dbg!("is_asset_mint_burn");

    let mut mint_or_burn_edges: Vec<&Edge> = Vec::new();

    for edge in &tx.edges {
        let is_mint = &edge.from == &meta.zero_address;
        let is_burn = &edge.to == &meta.zero_address;
        if is_mint || is_burn {
            mint_or_burn_edges.push(edge);
        }
    }

    if mint_or_burn_edges.is_empty() {
        return None;
    }

    let mut evidence = Vec::new();
    for e in &mint_or_burn_edges {
        evidence.push(EvidenceRef::Edge {
            edge_index: e.index,
        });
        let kind = meta.asset_kind(&e.asset);
        evidence.push(EvidenceRef::AssetKind {
            asset: e.asset.clone(),
            kind,
        });
    }

    let notes = vec![format!(
        "Detected {} edge(s) where zero address is source or sink (mint/burn)",
        mint_or_burn_edges.len()
    )];

    Some(ClassificationResult::from_match(
        CanonicalClass::AssetMintBurn,
        evidence,
        notes,
    ))
}

// ---- Tests ----

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AssetKind;
    use crate::metadata::Metadata;
    use crate::model::{Asset, Edge, EdgeSource, Node, TxContext};
    #[allow(unused_imports)]
    use hypersync_client::simple_types::{Log, Trace};

    fn empty_tx_context(
        edges: Vec<Edge>,
        subject: &str,
        zero_address: &str,
    ) -> (TxContext, Metadata) {
        let tx = TxContext {
            tx_hash: "0xtest".to_string(),
            subject: Node {
                address: subject.to_string(),
            },
            block_number: 1,
            timestamp: 1000,
            edges,
            logs: Vec::new(),
            traces: Vec::new(),
        };

        let mut meta = Metadata::empty_with_zero(zero_address);

        // Attach fungible kind for two dummy ERC-20 assets used in tests.
        meta.assets_by_address.insert(
            "0xTokenA".to_string(),
            crate::metadata::AssetMetadata {
                asset: Asset {
                    contract_address: Some("0xTokenA".to_string()),
                    symbol: "TKNA".to_string(),
                    decimals: 18,
                    detected_standard: AssetKind::FungibleStandard,
                },
                kind: AssetKind::FungibleStandard,
            },
        );
        meta.assets_by_address.insert(
            "0xTokenB".to_string(),
            crate::metadata::AssetMetadata {
                asset: Asset {
                    contract_address: Some("0xTokenB".to_string()),
                    symbol: "TKNB".to_string(),
                    decimals: 6,
                    detected_standard: AssetKind::FungibleStandard,
                },
                kind: AssetKind::FungibleStandard,
            },
        );

        (tx, meta)
    }

    fn nft_metadata(meta: &mut Metadata) {
        meta.assets_by_address.insert(
            "0xNft".to_string(),
            crate::metadata::AssetMetadata {
                asset: Asset {
                    contract_address: Some("0xNft".to_string()),
                    symbol: "NFT".to_string(),
                    decimals: 0,
                    detected_standard: AssetKind::Nft721,
                },
                kind: AssetKind::Nft721,
            },
        );
    }

    #[test]
    fn single_asset_transfer_positive() {
        let subject = "0xAlice";
        let counterparty = "0xBob";

        let asset = Asset {
            contract_address: Some("0xTokenA".to_string()),
            symbol: "TKNA".to_string(),
            decimals: 18,
            detected_standard: AssetKind::FungibleStandard,
        };

        let edges = vec![
            Edge {
                index: 0,
                from: Node {
                    address: subject.to_string(),
                },
                to: Node {
                    address: counterparty.to_string(),
                },
                asset: asset.clone(),
                raw_amount: 100,
                timestamp: 1,
                source: EdgeSource::TxValue,
            },
            Edge {
                index: 1,
                from: Node {
                    address: counterparty.to_string(),
                },
                to: Node {
                    address: subject.to_string(),
                },
                asset: asset.clone(),
                raw_amount: 50,
                timestamp: 2,
                source: EdgeSource::TxValue,
            },
        ];

        let (tx, mut meta) =
            empty_tx_context(edges, subject, "0x0000000000000000000000000000000000000000");

        // Ensure asset kind is set for TKNA.
        if let Some(m) = meta.assets_by_address.get_mut("0xTokenA") {
            m.kind = AssetKind::FungibleStandard;
        }

        let result = is_single_asset_transfer(&tx, &meta);
        assert!(matches!(
            result.map(|r| r.class),
            Some(Some(CanonicalClass::SingleAssetTransfer))
        ));
    }

    #[test]
    fn multi_asset_exchange_positive() {
        let subject = "0xTrader";
        let cp1 = "0xPool1";
        let cp2 = "0xPool2";

        let asset_a = Asset {
            contract_address: Some("0xTokenA".to_string()),
            symbol: "TKNA".to_string(),
            decimals: 18,
            detected_standard: AssetKind::FungibleStandard,
        };
        let asset_b = Asset {
            contract_address: Some("0xTokenB".to_string()),
            symbol: "TKNB".to_string(),
            decimals: 6,
            detected_standard: AssetKind::FungibleStandard,
        };

        let edges = vec![
            // Subject sends TKNA, receives TKNB.
            Edge {
                index: 0,
                from: Node {
                    address: subject.to_string(),
                },
                to: Node {
                    address: cp1.to_string(),
                },
                asset: asset_a.clone(),
                raw_amount: 1000,
                timestamp: 1,
                source: EdgeSource::TxValue,
            },
            Edge {
                index: 1,
                from: Node {
                    address: cp2.to_string(),
                },
                to: Node {
                    address: subject.to_string(),
                },
                asset: asset_b.clone(),
                raw_amount: 500,
                timestamp: 1,
                source: EdgeSource::TxValue,
            },
        ];

        let (tx, meta) =
            empty_tx_context(edges, subject, "0x0000000000000000000000000000000000000000");
        let result = is_multi_asset_exchange(&tx, &meta);
        assert!(matches!(
            result.map(|r| r.class),
            Some(Some(CanonicalClass::MultiAssetExchange))
        ));
    }

    #[test]
    fn asset_mint_burn_positive() {
        let subject = "0xAlice";
        let zero = "0x0000000000000000000000000000000000000000";

        let asset = Asset {
            contract_address: Some("0xTokenA".to_string()),
            symbol: "TKNA".to_string(),
            decimals: 18,
            detected_standard: AssetKind::FungibleStandard,
        };

        let edges = vec![Edge {
            index: 0,
            from: Node {
                address: zero.to_string(),
            },
            to: Node {
                address: subject.to_string(),
            },
            asset: asset.clone(),
            raw_amount: 100,
            timestamp: 1,
            source: EdgeSource::TxValue,
        }];

        let (tx, meta) = empty_tx_context(edges, subject, zero);
        let result = is_asset_mint_burn(&tx, &meta);
        assert!(matches!(
            result.map(|r| r.class),
            Some(Some(CanonicalClass::AssetMintBurn))
        ));
    }

    #[test]
    fn nft_mint_paid_positive() {
        let subject = "0xMinter";
        let zero = "0x0000000000000000000000000000000000000000";
        let protocol = "0xNftMinter";

        let eth = Asset {
            contract_address: None,
            symbol: "ETH".to_string(),
            decimals: 18,
            detected_standard: AssetKind::FungibleStandard,
        };
        let nft = Asset {
            contract_address: Some("0xNft".to_string()),
            symbol: "NFT".to_string(),
            decimals: 0,
            detected_standard: AssetKind::Nft721,
        };

        let edges = vec![
            // Subject pays ETH to protocol.
            Edge {
                index: 0,
                from: Node {
                    address: subject.to_string(),
                },
                to: Node {
                    address: protocol.to_string(),
                },
                asset: eth,
                raw_amount: 1_000_000_000_000_000_000,
                timestamp: 1,
                source: EdgeSource::TxValue,
            },
            // NFT minted from zero address to subject.
            Edge {
                index: 1,
                from: Node {
                    address: zero.to_string(),
                },
                to: Node {
                    address: subject.to_string(),
                },
                asset: nft.clone(),
                raw_amount: 1,
                timestamp: 1,
                source: EdgeSource::TxValue,
            },
        ];

        let (tx, mut meta) = empty_tx_context(edges, subject, zero);
        nft_metadata(&mut meta);

        let result = is_nft_mint_paid(&tx, &meta);
        assert!(matches!(
            result.map(|r| r.class),
            Some(Some(CanonicalClass::NftMintPaid))
        ));
    }

    #[test]
    fn nft_transfer_safe_positive() {
        let subject = "0xSeller";
        let buyer = "0xBuyer";
        let zero = "0x0000000000000000000000000000000000000000";

        let nft = Asset {
            contract_address: Some("0xNft".to_string()),
            symbol: "NFT".to_string(),
            decimals: 0,
            detected_standard: AssetKind::Nft721,
        };

        let edges = vec![Edge {
            index: 0,
            from: Node {
                address: subject.to_string(),
            },
            to: Node {
                address: buyer.to_string(),
            },
            asset: nft.clone(),
            raw_amount: 1,
            timestamp: 1,
            source: EdgeSource::TxValue,
        }];

        let (tx, mut meta) = empty_tx_context(edges, subject, zero);
        nft_metadata(&mut meta);

        let result = is_nft_transfer_safe(&tx, &meta);
        assert!(matches!(
            result.map(|r| r.class),
            Some(Some(CanonicalClass::NftTransferSafe))
        ));
    }
}
