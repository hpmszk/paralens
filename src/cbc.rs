//! Canonical Behavior Class (CBC) classifier.
//!
//! Assigns the set of matching CBCs to each transaction based on
//! [docs/hypersync_cbc_mapping.md] and [docs/canonical_behavior_classes.md].
//! Each CBC is emitted with a proof object so outputs are replayable and verifiable.

use crate::derived::{
    supply_delta, user_delta, user_deltas_for_assets, Asset, TxDerived,
};
use hypersync_client::format::{Hex, TransactionStatus};
use hypersync_client::simple_types::Transaction;
use serde::Serialize;
use std::collections::HashMap;
use std::collections::HashSet;

/// Asset key for proof serialization: "native" or token address hex.
fn asset_proof_key(asset: &Asset) -> String {
    match asset {
        Asset::Native => "native".to_string(),
        Asset::Token(addr) => addr.encode_hex(),
    }
}

/// Proof object for a single CBC. Only fields relevant to that CBC are set.
/// Enables replay and dispute resolution without trust.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct CbcProof {
    /// Execution status (0 = failed, 1 = success). For Tier 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u8>,
    /// Assets for which user has negative delta (sent). For multi-asset, basket, etc.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets_out: Option<Vec<String>>,
    /// Assets for which user has positive delta (received).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets_in: Option<Vec<String>>,
    /// Net balance deltas for tx.from per asset (proof key -> delta).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_deltas: Option<HashMap<String, i128>>,
    /// Supply delta for a single asset (mint/burn). For SingleAssetMint/Burn, position.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supply_delta: Option<i128>,
    /// Internal calls present (depth > 0). For InternalExecutionChain, BalancedAssetRotation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_calls_present: Option<bool>,
    /// Internal value movement in traces. For BalancedAssetRotation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub internal_value_traces: Option<bool>,
    /// Log count. For NoOpTransaction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_count: Option<usize>,
    /// Trace count. For NoOpTransaction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_count: Option<usize>,
}

/// A single CBC with its proof.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ClassifiedCbc {
    pub cbc: CanonicalBehaviorClass,
    pub proof: CbcProof,
}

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

/// Builds net_deltas map for the user (tx.from) for proof output.
fn proof_net_deltas(derived: &TxDerived, from_key: [u8; 20]) -> HashMap<String, i128> {
    let mut m = HashMap::new();
    for (asset, delta) in user_deltas_for_assets(derived, from_key) {
        if delta != 0 {
            m.insert(asset_proof_key(&asset), delta);
        }
    }
    m
}

/// Returns all CBCs that match this transaction, each with a proof. A tx can match multiple classes.
pub fn classify(tx: &Transaction, derived: &TxDerived) -> Vec<ClassifiedCbc> {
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

    let mut push = |cbc: CanonicalBehaviorClass, proof: CbcProof| {
        out.push(ClassifiedCbc { cbc, proof });
    };

    // Tier 0
    if is_failed {
        push(
            CanonicalBehaviorClass::FailedExecution,
            CbcProof {
                status: Some(0),
                ..Default::default()
            },
        );
    }
    if is_success {
        push(
            CanonicalBehaviorClass::SuccessfulExecution,
            CbcProof {
                status: Some(1),
                ..Default::default()
            },
        );
    }
    if is_success && input_empty && value_zero && derived.log_count == 0 && derived.trace_count <= 1
    {
        push(
            CanonicalBehaviorClass::NoOpTransaction,
            CbcProof {
                status: Some(1),
                log_count: Some(derived.log_count),
                trace_count: Some(derived.trace_count),
                ..Default::default()
            },
        );
    }

    // Tier 1
    if derived.contract_creation {
        push(CanonicalBehaviorClass::ContractCreation, CbcProof::default());
    }
    if derived
        .trace_types
        .iter()
        .any(|t| t == "suicide" || t == "selfdestruct")
    {
        push(CanonicalBehaviorClass::SelfDestructExecution, CbcProof::default());
    }

    // User has no net asset flow (all deltas zero for tx.from)
    let user_has_no_flow = derived.assets.iter().all(|a| user_delta(derived, from_key, a) == 0);

    // Tier 2
    if !input_empty && user_has_no_flow {
        push(
            CanonicalBehaviorClass::PureContractCall,
            CbcProof {
                net_deltas: Some(proof_net_deltas(derived, from_key)),
                ..Default::default()
            },
        );
    }
    if derived.internal_calls_present {
        push(
            CanonicalBehaviorClass::InternalExecutionChain,
            CbcProof {
                internal_calls_present: Some(true),
                ..Default::default()
            },
        );
    }
    if !input_empty && user_has_no_flow && derived.internal_calls_present {
        push(
            CanonicalBehaviorClass::StateMutationWithoutValue,
            CbcProof {
                internal_calls_present: Some(true),
                net_deltas: Some(proof_net_deltas(derived, from_key)),
                ..Default::default()
            },
        );
    }

    let asset_count = derived.assets.len();
    let net_deltas = proof_net_deltas(derived, from_key);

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
        let supply_d = supply_delta(derived, asset.as_key());

        if user_d < 0 && any_other_positive {
            push(
                CanonicalBehaviorClass::SingleAssetTransfer,
                CbcProof {
                    net_deltas: Some(net_deltas.clone()),
                    ..Default::default()
                },
            );
        }
        if user_d > 0 {
            push(
                CanonicalBehaviorClass::SingleAssetReceive,
                CbcProof {
                    net_deltas: Some(net_deltas.clone()),
                    ..Default::default()
                },
            );
        }
        if user_d < 0 {
            let token_key = asset.as_key();
            let only_user_loses = derived
                .deltas
                .iter()
                .filter(|((_, a), d)| *a == token_key && **d < 0)
                .count()
                == 1;
            if only_user_loses {
                push(
                    CanonicalBehaviorClass::SingleAssetLock,
                    CbcProof {
                        net_deltas: Some(net_deltas.clone()),
                        ..Default::default()
                    },
                );
            }
        }
        if user_d > 0 && any_other_negative {
            push(
                CanonicalBehaviorClass::SingleAssetUnlock,
                CbcProof {
                    net_deltas: Some(net_deltas.clone()),
                    ..Default::default()
                },
            );
        }
        if supply_d > 0 && user_d > 0 {
            push(
                CanonicalBehaviorClass::SingleAssetMint,
                CbcProof {
                    net_deltas: Some(net_deltas.clone()),
                    supply_delta: Some(supply_d),
                    ..Default::default()
                },
            );
        }
        if supply_d < 0 && user_d < 0 {
            push(
                CanonicalBehaviorClass::SingleAssetBurn,
                CbcProof {
                    net_deltas: Some(net_deltas.clone()),
                    supply_delta: Some(supply_d),
                    ..Default::default()
                },
            );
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
            push(
                CanonicalBehaviorClass::AtomicMultiAssetExchange,
                CbcProof {
                    assets_out: Some(vec![asset_proof_key(a)]),
                    assets_in: Some(vec![asset_proof_key(b)]),
                    net_deltas: Some(net_deltas.clone()),
                    ..Default::default()
                },
            );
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
            let assets_in: Vec<String> = in_assets.iter().map(asset_proof_key).collect();
            let assets_out: Vec<String> = out_assets.iter().map(asset_proof_key).collect();
            push(
                CanonicalBehaviorClass::MultiAssetExchange,
                CbcProof {
                    assets_in: Some(assets_in),
                    assets_out: Some(assets_out),
                    net_deltas: Some(net_deltas.clone()),
                    ..Default::default()
                },
            );
        }
    }
    let user_net_zero_all = derived
        .assets
        .iter()
        .all(|a| user_delta(derived, from_key, a) == 0);
    if user_net_zero_all
        && derived.internal_calls_present
        && !derived.assets.is_empty()
        && derived.internal_value_traces
    {
        push(
            CanonicalBehaviorClass::BalancedAssetRotation,
            CbcProof {
                net_deltas: Some(net_deltas.clone()),
                internal_calls_present: Some(true),
                internal_value_traces: Some(true),
                ..Default::default()
            },
        );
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
    let mut has_basket_deposit = false;
    let mut has_basket_withdrawal = false;

    if assets_out.len() >= 1 && receipt_in.is_some() && !assets_out.contains(receipt_in.as_ref().unwrap()) {
        has_basket_deposit = true;
        let assets_out_proof: Vec<String> = assets_out.iter().map(asset_proof_key).collect();
        push(
            CanonicalBehaviorClass::AssetBasketDeposit,
            CbcProof {
                assets_out: Some(assets_out_proof),
                assets_in: Some(vec![asset_proof_key(receipt_in.as_ref().unwrap())]),
                net_deltas: Some(net_deltas.clone()),
                ..Default::default()
            },
        );
    }
    if receipt_out.is_some() && assets_in.len() >= 1 {
        has_basket_withdrawal = true;
        let assets_in_proof: Vec<String> = assets_in.iter().map(asset_proof_key).collect();
        push(
            CanonicalBehaviorClass::AssetBasketWithdrawal,
            CbcProof {
                assets_out: Some(vec![asset_proof_key(receipt_out.as_ref().unwrap())]),
                assets_in: Some(assets_in_proof),
                net_deltas: Some(net_deltas.clone()),
                ..Default::default()
            },
        );
    }
    if assets_out.len() >= 1 && assets_in.len() >= 1 {
        let has_receipt_zero = derived
            .assets
            .iter()
            .any(|r| user_delta(derived, from_key, r) == 0);
        if has_receipt_zero {
            push(
                CanonicalBehaviorClass::AssetBasketRebalance,
                CbcProof {
                    assets_in: Some(assets_in.iter().map(asset_proof_key).collect()),
                    assets_out: Some(assets_out.iter().map(asset_proof_key).collect()),
                    net_deltas: Some(net_deltas.clone()),
                    ..Default::default()
                },
            );
        }
    }

    if has_basket_deposit {
        if let Some(ref r) = receipt_in {
            let sd = supply_delta(derived, r.as_key());
            if sd > 0 {
                push(
                    CanonicalBehaviorClass::PositionOpen,
                    CbcProof {
                        supply_delta: Some(sd),
                        net_deltas: Some(net_deltas.clone()),
                        ..Default::default()
                    },
                );
            } else {
                push(
                    CanonicalBehaviorClass::PositionIncrease,
                    CbcProof {
                        supply_delta: Some(sd),
                        net_deltas: Some(net_deltas.clone()),
                        ..Default::default()
                    },
                );
            }
        }
    }
    if has_basket_withdrawal {
        if let Some(ref r) = receipt_out {
            let sd = supply_delta(derived, r.as_key());
            if sd < 0 {
                push(
                    CanonicalBehaviorClass::PositionDecrease,
                    CbcProof {
                        supply_delta: Some(sd),
                        net_deltas: Some(net_deltas.clone()),
                        ..Default::default()
                    },
                );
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
        let classified = classify(&tx, &derived);
        assert!(classified.iter().any(|c| c.cbc == CanonicalBehaviorClass::FailedExecution));
        let failed = classified.iter().find(|c| c.cbc == CanonicalBehaviorClass::FailedExecution).unwrap();
        assert_eq!(failed.proof.status, Some(0));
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
        let classified = classify(&tx, &derived);
        assert!(classified.iter().any(|c| c.cbc == CanonicalBehaviorClass::SuccessfulExecution));
        assert!(classified.iter().any(|c| c.cbc == CanonicalBehaviorClass::SingleAssetTransfer));
        let multi = classified.iter().find(|c| c.cbc == CanonicalBehaviorClass::SingleAssetTransfer).unwrap();
        assert!(multi.proof.net_deltas.is_some());
    }
}
