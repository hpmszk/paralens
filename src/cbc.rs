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

    // Tier 0 — Failed: early exit (no other classes apply).
    if tx.status == Some(TransactionStatus::Failure) {
        out.push(CanonicalBehaviorClass::FailedExecution);
        return out;
    }
    if is_success {
        out.push(CanonicalBehaviorClass::SuccessfulExecution);
    }

    // User-visible assets only (net non-zero delta).
    let has_any_flow = derived
        .assets
        .iter()
        .any(|a| user_delta(derived, from_key, a) != 0);
    let input_empty = tx.input.as_ref().map_or(true, |d| {
        let b = d.as_ref();
        b.is_empty() || b == [0x00] || (b.len() == 1 && b[0] == 0)
    });

    // Tier 0 — NoOp: strict (no internal calls, top-level only).
    let no_op = is_success
        && input_empty
        && !has_any_flow
        && derived.log_count == 0
        && !derived.internal_calls_present
        && derived.trace_count <= 1;
    if no_op {
        out.push(CanonicalBehaviorClass::NoOpTransaction);
        return out;
    }

    // Tier 1
    if derived.contract_creation {
        out.push(CanonicalBehaviorClass::ContractCreation);
    }
    if derived.has_self_destruct {
        out.push(CanonicalBehaviorClass::SelfDestructExecution);
    }

    let user_has_no_flow = !has_any_flow;

    // Tier 2
    if !input_empty && user_has_no_flow {
        out.push(CanonicalBehaviorClass::PureContractCall);
    }
    if derived.internal_calls_present {
        out.push(CanonicalBehaviorClass::InternalExecutionChain);
    }
    // Best-effort: StateMutationWithoutValue (storage writes not available at L1).
    if !input_empty && user_has_no_flow && derived.internal_calls_present {
        out.push(CanonicalBehaviorClass::StateMutationWithoutValue);
    }

    // Single-asset: only assets the user economically touched (non-zero delta).
    let user_deltas: Vec<(Asset, i128)> = user_deltas_for_assets(derived, from_key)
        .filter(|(_, d)| *d != 0)
        .collect();
    let asset_count = user_deltas.len();

    // Tier 3 — Single-Asset (exclusive: mint/burn first, then lock|transfer, then unlock|receive).
    if user_deltas.len() == 1 {
        let (ref asset, user_d) = user_deltas[0];
        let supply_d = supply_delta(derived, asset.as_key());

        if supply_d > 0 && user_d > 0 {
            out.push(CanonicalBehaviorClass::SingleAssetMint);
        } else if supply_d < 0 && user_d < 0 {
            out.push(CanonicalBehaviorClass::SingleAssetBurn);
        } else if user_d < 0 {
            let token_key = asset.as_key();
            let only_user_loses = derived
                .deltas
                .iter()
                .filter(|((_, a), d)| *a == token_key && **d < 0)
                .count()
                == 1;
            if only_user_loses {
                out.push(CanonicalBehaviorClass::SingleAssetLock);
            } else {
                out.push(CanonicalBehaviorClass::SingleAssetTransfer);
            }
        } else if user_d > 0 {
            let any_other_negative = derived.deltas.iter().any(
                |((addr, a), d)| *a == asset.as_key() && *d < 0 && *addr != from_key,
            );
            if any_other_negative {
                out.push(CanonicalBehaviorClass::SingleAssetUnlock);
            } else {
                out.push(CanonicalBehaviorClass::SingleAssetReceive);
            }
        }
    }

    // Tier 4
    if is_success && asset_count == 2 {
        let da = user_deltas[0].1;
        let db = user_deltas[1].1;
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
        assert_eq!(classes.len(), 1);
        assert!(classes.contains(&CanonicalBehaviorClass::FailedExecution));
    }

    #[test]
    fn test_classify_success_single_asset_lock() {
        // User sends ETH to one address; only user loses → Lock.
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
        assert!(classes.contains(&CanonicalBehaviorClass::SingleAssetLock));
    }

    #[test]
    fn test_classify_success_single_asset_transfer() {
        // User and another address both send (two losers) → Transfer.
        let mut tx = Transaction::default();
        tx.status = Some(TransactionStatus::Success);
        tx.from = Some(hypersync_client::format::Address::from([1u8; 20]));
        tx.to = Some(hypersync_client::format::Address::from([2u8; 20]));
        let mut derived = TxDerived::default();
        derived.assets.insert(Asset::Native);
        derived.deltas.insert(([1u8; 20], [0u8; 20]), -100);
        derived.deltas.insert(([2u8; 20], [0u8; 20]), -50);
        derived.deltas.insert(([3u8; 20], [0u8; 20]), 150);
        let classes = classify(&tx, &derived);
        assert!(classes.contains(&CanonicalBehaviorClass::SuccessfulExecution));
        assert!(classes.contains(&CanonicalBehaviorClass::SingleAssetTransfer));
    }

    #[test]
    fn test_classify_weth_deposit_multi_asset_exchange() {
        // User sends ETH and receives WETH (Deposit): ETH -100, WETH +100 → MultiAssetExchange.
        let mut tx = Transaction::default();
        tx.status = Some(TransactionStatus::Success);
        tx.from = Some(hypersync_client::format::Address::from([1u8; 20]));
        tx.to = Some(hypersync_client::format::Address::from([2u8; 20]));
        let mut derived = TxDerived::default();
        derived.assets.insert(Asset::Native);
        derived.assets.insert(Asset::Token(hypersync_client::format::Address::from([2u8; 20])));
        derived.deltas.insert(([1u8; 20], [0u8; 20]), -100);
        derived.deltas.insert(([1u8; 20], [2u8; 20]), 100);
        derived.supply_deltas.insert([2u8; 20], 100);
        let classes = classify(&tx, &derived);
        assert!(classes.contains(&CanonicalBehaviorClass::SuccessfulExecution));
        assert!(classes.contains(&CanonicalBehaviorClass::MultiAssetExchange));
    }
}
