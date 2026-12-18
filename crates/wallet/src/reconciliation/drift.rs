//! Drift detection: computed balance vs on-chain truth, with a classified cause.
//!
//! Drift is not just an error signal — its *cause* is the roadmap. Every wallet
//! that won't reconcile points at the specific edge case the engine is missing,
//! so we classify each mismatch into the concrete gap it implies.

use std::collections::BTreeMap;

use alloy_primitives::{Address, U256};
use anyhow::Result;
use serde::{Deserialize, Serialize};

use paralens_txn::l2_ledger::tvfg::LaneId;
use paralens_txn::reconstruction::AssetId;

use super::truth::BalanceTruth;

/// What a balance mismatch most likely means — i.e. what to build next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriftCause {
    /// Native ETH mismatch — usually an un-traced internal transfer or gas gap.
    UntracedNativeEth,
    /// A rebasing token (stETH, aTokens) whose balance grew with no Transfer event.
    RebaseSuspected,
    /// A fee-on-transfer token where received ≠ sent.
    FeeOnTransferSuspected,
    /// A receipt/LP/vault token with no position adapter yet.
    UnmodeledReceiptOrLp,
    /// Cause not yet attributable — needs investigation.
    Unknown,
}

/// One reconciled mismatch for a (subject, asset, block).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drift {
    pub subject: Address,
    pub block: u64,
    /// Token address for ERC-20s; `None` for native ETH.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<Address>,
    pub native: bool,
    pub computed: U256,
    pub onchain: U256,
    /// `|computed − onchain|`, the magnitude used to rank drift.
    pub diff: U256,
    pub cause: DriftCause,
}

/// Registry-style classification of a token, decoupled from the registry itself
/// so drift classification stays pure and unit-testable. The reconcile bin wires
/// a registry-backed impl; tests use a stub.
pub trait TokenClass {
    fn is_rebasing(&self, token: Address) -> bool;
    fn is_fee_on_transfer(&self, token: Address) -> bool;
    fn is_receipt_or_lp(&self, token: Address) -> bool;
}

/// A classifier that knows nothing — every ERC-20 drift is `Unknown`. Safe default.
#[derive(Debug, Clone, Copy, Default)]
pub struct NullTokenClass;

impl TokenClass for NullTokenClass {
    fn is_rebasing(&self, _t: Address) -> bool {
        false
    }
    fn is_fee_on_transfer(&self, _t: Address) -> bool {
        false
    }
    fn is_receipt_or_lp(&self, _t: Address) -> bool {
        false
    }
}

fn classify(asset: &AssetId, classifier: &dyn TokenClass) -> DriftCause {
    match asset {
        AssetId::NativeEth => DriftCause::UntracedNativeEth,
        AssetId::Erc20(token) => {
            if classifier.is_rebasing(*token) {
                DriftCause::RebaseSuspected
            } else if classifier.is_fee_on_transfer(*token) {
                DriftCause::FeeOnTransferSuspected
            } else if classifier.is_receipt_or_lp(*token) {
                DriftCause::UnmodeledReceiptOrLp
            } else {
                DriftCause::Unknown
            }
        }
        // Non-fungible balances are not reconciled by `balanceOf` magnitude.
        AssetId::Nft(..) | AssetId::Erc1155(..) => DriftCause::Unknown,
    }
}

fn abs_diff(a: U256, b: U256) -> U256 {
    if a >= b {
        a - b
    } else {
        b - a
    }
}

/// Reconcile a subject's computed per-lane balances against on-chain truth at
/// `block`. Only fungible assets (native ETH, ERC-20) are checked. A lane whose
/// `AssetId` can't be resolved is skipped (we cannot query truth without the
/// token address). Returns the drifts, ranked largest-magnitude first.
pub async fn reconcile(
    subject: Address,
    block: u64,
    computed: &BTreeMap<LaneId, U256>,
    lane_assets: &BTreeMap<LaneId, AssetId>,
    truth: &dyn BalanceTruth,
    classifier: &dyn TokenClass,
    epsilon: U256,
) -> Result<Vec<Drift>> {
    let mut drifts = Vec::new();
    for (lane, computed_balance) in computed {
        let Some(asset) = lane_assets.get(lane) else {
            continue;
        };
        let (token, native, onchain) = match asset {
            AssetId::NativeEth => (None, true, truth.native_balance(subject, block).await?),
            AssetId::Erc20(token) => (
                Some(*token),
                false,
                truth.erc20_balance(*token, subject, block).await?,
            ),
            AssetId::Nft(..) | AssetId::Erc1155(..) => continue,
        };
        let diff = abs_diff(*computed_balance, onchain);
        if diff > epsilon {
            drifts.push(Drift {
                subject,
                block,
                token,
                native,
                computed: *computed_balance,
                onchain,
                diff,
                cause: classify(asset, classifier),
            });
        }
    }
    drifts.sort_by_key(|d| std::cmp::Reverse(d.diff));
    Ok(drifts)
}
