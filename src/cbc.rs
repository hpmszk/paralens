//! Canonical Behavior Class (CBC) classifier.
//!
//! Assigns the set of matching CBCs to each transaction based on
//! [docs/hypersync_cbc_mapping.md] and [docs/canonical_behavior_classes.md].

use crate::derived::{
    supply_delta, user_delta, user_deltas_for_assets, Asset, TxDerived,
};
use hypersync_client::format::TransactionStatus;
use hypersync_client::simple_types::Transaction;
use std::collections::HashSet;

/// All 27 canonical behavior classes (Tiers 0–7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CanonicalBehaviorClass {
    // Tier 0 — Execution Reality
    FailedExecution,
    SuccessfulExecution,
    NoOpTransaction,
    // Tier 1 — Contract Lifecycle
    ContractCreation,
    SelfDestructExecution,
    // Tier 2 — Control & Execution (Asset-Free)
    PureContractCall,
    InternalExecutionChain,
    StateMutationWithoutValue,
    // Tier 3 — Single-Asset Value Movement
    SingleAssetTransfer,
    SingleAssetReceive,
    SingleAssetLock,
    SingleAssetUnlock,
    SingleAssetMint,
    SingleAssetBurn,
    // Tier 4 — Multi-Asset Exchange
    AtomicMultiAssetExchange,
    MultiAssetExchange,
    BalancedAssetRotation,
    // Tier 5 — Basket / Receipt Algebra
    AssetBasketDeposit,
    AssetBasketWithdrawal,
    AssetBasketRebalance,
    // Tier 6 — Position Lifecycle
    PositionOpen,
    PositionIncrease,
    PositionDecrease,
    PositionClose,
    // Tier 7 — Protocol / Validator Level
    ProtocolIssuance,
    ProtocolPenalty,
    ProtocolFeeExtraction,
}

fn address_to_key(opt: &Option<hypersync_client::format::Address>) -> [u8; 20] {
    opt.as_ref()
        .map(|a| {
            let mut key = [0u8; 20];
            key.copy_from_slice(a.as_ref());
            key
        })
        .unwrap_or([0u8; 20])
}

/// Returns all CBCs that match this transaction. A tx can match multiple classes.
pub fn classify(tx: &Transaction, derived: &TxDerived) -> Vec<CanonicalBehaviorClass> {
    let mut out = Vec::new();
    let from_key = address_to_key(&tx.from);

    let is_success = tx.status == Some(TransactionStatus::Success);
    let is_failed = tx.status == Some(TransactionStatus::Failure);

    let input_empty = tx
        .input
        .as_ref()
        .map(|d| d.is_empty() || d.as_ref() == [0x00] || (d.as_ref().len() == 1 && d.as_ref()[0] == 0))
        .unwrap_or(true);
    let value_zero = tx
        .value
        .as_ref()
        .map(|q| q.as_ref().iter().all(|&b| b == 0))
        .unwrap_or(true);
    // dbg!(tx);

    // Tier 0
    if is_failed {
        out.push(CanonicalBehaviorClass::FailedExecution);
    }
    if is_success {
        out.push(CanonicalBehaviorClass::SuccessfulExecution);
    }
    // dbg!(&is_success,&input_empty,&value_zero,&derived.log_count,&derived.trace_count);
    if is_success && input_empty && value_zero && derived.log_count == 0 && derived.trace_count <= 1
    {
        out.push(CanonicalBehaviorClass::NoOpTransaction);
    }

    // Tier 1
    if derived.contract_creation {
        out.push(CanonicalBehaviorClass::ContractCreation);
    }
    if derived
        .trace_types
        .iter()
        .any(|t| t == "suicide" || t == "selfdestruct")
    {
        out.push(CanonicalBehaviorClass::SelfDestructExecution);
    }

    // User has no net asset flow (all deltas zero for tx.from)
    let user_has_no_flow = derived.assets.iter().all(|a| user_delta(derived, from_key, a) == 0);

    // Tier 2
    if !input_empty && user_has_no_flow {
        out.push(CanonicalBehaviorClass::PureContractCall);
    }
    if derived.internal_calls_present {
        out.push(CanonicalBehaviorClass::InternalExecutionChain);
    }
    if !input_empty && user_has_no_flow && derived.internal_calls_present {
        out.push(CanonicalBehaviorClass::StateMutationWithoutValue);
    }

    // Only assets the user economically touched (net non-zero delta) count.
    let asset_count = derived
        .assets
        .iter()
        .filter(|a| user_delta(derived, from_key, a) != 0)
        .count();

    // Tier 3 — Single-Asset
    if asset_count == 1 {
        let asset = derived.assets.iter().next().unwrap();
        let user_d = user_delta(derived, from_key, asset);
        let any_other_positive = derived.deltas.iter().any(|((addr, _), &d)| {
            d > 0 && *addr != from_key
        });
        let any_other_negative = derived.deltas.iter().any(|((addr, _), &d)| {
            d < 0 && *addr != from_key
        });

        if user_d < 0 && any_other_positive {
            out.push(CanonicalBehaviorClass::SingleAssetTransfer);
        }
        if user_d > 0 {
            out.push(CanonicalBehaviorClass::SingleAssetReceive);
        }
        // Lock: user sends to one contract, no other address loses this asset
        if user_d < 0 {
            let token_key = asset.as_key();
            let only_user_loses = derived
                .deltas
                .iter()
                .filter(|((_, a), d)| *a == token_key && **d < 0)
                .count()
                == 1;
            if only_user_loses {
                out.push(CanonicalBehaviorClass::SingleAssetLock);
            }
        }
        // Unlock: user receives from a contract (contract loses)
        if user_d > 0 && any_other_negative {
            out.push(CanonicalBehaviorClass::SingleAssetUnlock);
        }
        let supply_d = supply_delta(derived, asset.as_key());
        if supply_d > 0 && user_d > 0 {
            out.push(CanonicalBehaviorClass::SingleAssetMint);
        }
        if supply_d < 0 && user_d < 0 {
            out.push(CanonicalBehaviorClass::SingleAssetBurn);
        }
    }

    // Tier 4
    if is_success && asset_count == 2 {
        let mut it = derived.assets.iter();
        let a = it.next().unwrap();
        let b = it.next().unwrap();
        let da = user_delta(derived, from_key, a);
        let db = user_delta(derived, from_key, b);
        if da < 0 && db > 0 {
            out.push(CanonicalBehaviorClass::AtomicMultiAssetExchange);
        }
    }
    if is_success && asset_count >= 2 {
        let out_assets: HashSet<_> = user_deltas_for_assets(derived, from_key)
            .filter(|(_, d)| *d > 0)
            .map(|(a, _)| a)
            .collect();
        let in_assets: HashSet<_> = user_deltas_for_assets(derived, from_key)
            .filter(|(_, d)| *d < 0)
            .map(|(a, _)| a)
            .collect();
        if !in_assets.is_empty() && !out_assets.is_empty() && in_assets.is_disjoint(&out_assets) {
            out.push(CanonicalBehaviorClass::MultiAssetExchange);
        }
    }
    // BalancedAssetRotation: net zero for user, internal calls, and actual internal value movement.
    // Avoids firing on reentrancy guards, approvals, failed swaps, etc.
    let user_net_zero_all = derived
        .assets
        .iter()
        .all(|a| user_delta(derived, from_key, a) == 0);
    if user_net_zero_all
        && derived.internal_calls_present
        && !derived.assets.is_empty()
        && derived.internal_value_traces
    {
        out.push(CanonicalBehaviorClass::BalancedAssetRotation);
    }

    // Tier 5 — Basket
    let (assets_out, assets_in, receipt_out, receipt_in): (
        Vec<Asset>,
        Vec<Asset>,
        Option<Asset>,
        Option<Asset>,
    ) = {
        let mut out_a = Vec::new();
        let mut in_a = Vec::new();
        let mut rec_out = None;
        let mut rec_in = None;
        for (asset, d) in user_deltas_for_assets(derived, from_key) {
            if d < 0 {
                out_a.push(asset.clone());
            } else if d > 0 {
                in_a.push(asset.clone());
            }
        }
        // Receipt: asset that user receives (deposit) or sends (withdrawal) that is not in the other set
        for a in &in_a {
            if !out_a.contains(a) && derived.supply_deltas.get(&a.as_key()).copied().unwrap_or(0) > 0 {
                rec_in = Some(a.clone());
                break;
            }
        }
        for a in &out_a {
            if !in_a.contains(a) {
                rec_out = Some(a.clone());
                break;
            }
        }
        (out_a, in_a, rec_out, rec_in)
    };
    if assets_out.len() >= 1 && receipt_in.is_some() && !assets_out.contains(receipt_in.as_ref().unwrap()) {
        out.push(CanonicalBehaviorClass::AssetBasketDeposit);
    }
    if receipt_out.is_some() && assets_in.len() >= 1 {
        out.push(CanonicalBehaviorClass::AssetBasketWithdrawal);
    }
    if assets_out.len() >= 1 && assets_in.len() >= 1 {
        let has_receipt_zero = derived
            .assets
            .iter()
            .any(|r| user_delta(derived, from_key, r) == 0);
        if has_receipt_zero {
            out.push(CanonicalBehaviorClass::AssetBasketRebalance);
        }
    }

    // Tier 6 — Position (simplified: we don't have previous supply)
    if out.contains(&CanonicalBehaviorClass::AssetBasketDeposit) {
        if let Some(ref r) = receipt_in {
            if supply_delta(derived, r.as_key()) > 0 {
                out.push(CanonicalBehaviorClass::PositionOpen);
            } else {
                out.push(CanonicalBehaviorClass::PositionIncrease);
            }
        }
    }
    // Tier 6 — Position (Layer 1 partial). PositionClose removed: requires prior supply (undecidable at L1).
    if out.contains(&CanonicalBehaviorClass::AssetBasketWithdrawal) {
        if let Some(ref r) = receipt_out {
            let sd = supply_delta(derived, r.as_key());
            if sd < 0 {
                out.push(CanonicalBehaviorClass::PositionDecrease);
            }
        }
    }

    // Tier 7 — Protocol/validator CBCs are block-level, not tx-level; omitted at Layer 1.

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::derived::{Asset, TxDerived};

    #[test]
    fn test_classify_failed() {
        let mut tx = Transaction::default();
        tx.status = Some(TransactionStatus::Failure);
        let derived = TxDerived::default();
        let classes = classify(&tx, &derived);
        assert!(classes.contains(&CanonicalBehaviorClass::FailedExecution));
    }

    #[test]
    fn test_classify_success_single_asset_transfer() {
        let mut tx = Transaction::default();
        tx.status = Some(TransactionStatus::Success);
        tx.from = Some(hypersync_client::format::Address::from([1u8; 20]));
        tx.to = Some(hypersync_client::format::Address::from([2u8; 20]));
        let mut derived = TxDerived::default();
        derived.assets.insert(Asset::Native);
        derived.deltas.insert(([1u8; 20], [0u8; 20]), -100);
        derived.deltas.insert(([2u8; 20], [0u8; 20]), 100);
        let classes = classify(&tx, &derived);
        assert!(classes.contains(&CanonicalBehaviorClass::SuccessfulExecution));
        assert!(classes.contains(&CanonicalBehaviorClass::SingleAssetTransfer));
    }
}
