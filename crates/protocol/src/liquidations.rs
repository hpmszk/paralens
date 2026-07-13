//! Feature: Liquidation Forensics — who runs liquidations, in which markets,
//! whether attempts fail, and whether liquidations hide inside batches.
//!
//! Two signals event indexers miss, both first-class here:
//! * **batch-embedded** liquidations — the `Liquidate` event fires inside a tx
//!   whose top-level intent is `Batch`, so category-level counting shows 0%;
//! * **failed attempts** — a reverted tx emits no logs, so the only fingerprint
//!   is the top-level call selector (`liquidate` = `0xd8eabcb8`).

use std::collections::{BTreeMap, BTreeSet};

use paralens::morpho::MorphoAction;
use serde::Serialize;

use crate::activity::ProtocolTx;

/// Morpho Blue `liquidate(...)` selector — catches reverted attempts.
pub const LIQUIDATE_SELECTOR: &str = "0xd8eabcb8";

#[derive(Debug, Clone, Serialize)]
pub struct LiquidatorStat {
    pub wallet: String,
    pub liquidations: usize,
    pub markets: Vec<String>,
    /// Seized-collateral USD when legs carried a priced value; never guessed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seized_usd: Option<f64>,
    pub failed_attempts: usize,
    /// failed / (failed + succeeded).
    pub revert_rate: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiquidationMarketStat {
    pub market_id: String,
    pub liquidations: usize,
    pub failed_attempts: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seized_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bad_debt_usd: Option<f64>,
    /// ≥3 failed attempts in this market during the window.
    pub failed_cluster: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiquidationForensics {
    pub total: usize,
    /// Liquidations whose top-level tx intent was `Batch` — invisible to
    /// category-level counting.
    pub batch_embedded: usize,
    /// Reverted transactions whose selector was `liquidate`.
    pub failed_attempts: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seized_usd_total: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bad_debt_usd_total: Option<f64>,
    pub by_liquidator: Vec<LiquidatorStat>,
    /// Market-level liquidation and failed-clearing facts, most material first.
    pub by_market: Vec<LiquidationMarketStat>,
    /// Any market has ≥3 failed attempts in the window.
    pub failed_cluster: bool,
}

#[derive(Default)]
struct Acc {
    liqs: usize,
    markets: BTreeSet<String>,
    seized: Option<f64>,
    failed: usize,
}

#[derive(Default)]
struct MarketAcc {
    liqs: usize,
    failed: usize,
    seized: Option<f64>,
    bad_debt: Option<f64>,
}

fn fixed_to_f64(fp: &paralens::l6_economic::policy::FixedPointAmount) -> f64 {
    let scale = 10f64.powi(fp.scale as i32);
    fp.value.to_string().parse::<f64>().unwrap_or(0.0) / scale
}

/// Build the forensics view from the protocol feed.
#[must_use]
pub fn build_liquidations(txs: &[ProtocolTx]) -> LiquidationForensics {
    let mut total = 0usize;
    let mut batch_embedded = 0usize;
    let mut failed_attempts = 0usize;
    let mut seized_total: Option<f64> = None;
    let mut bad_debt_total: Option<f64> = None;
    let mut by_wallet: BTreeMap<&str, Acc> = BTreeMap::new();
    let mut by_market: BTreeMap<String, MarketAcc> = BTreeMap::new();

    for tx in txs {
        if tx.reverted {
            // No logs on revert — the selector is the only fingerprint.
            if tx.tx_selector == LIQUIDATE_SELECTOR {
                failed_attempts += 1;
                by_wallet.entry(&tx.signer).or_default().failed += 1;
                if let Some(market_id) = &tx.reverted_market_id {
                    by_market.entry(market_id.clone()).or_default().failed += 1;
                }
            }
            continue;
        }
        let is_batch = tx.intent.starts_with("Batch") || tx.morpho_actions.len() > 1;
        for action in &tx.morpho_actions {
            if action.action != MorphoAction::Liquidate {
                continue;
            }
            total += 1;
            if is_batch {
                batch_embedded += 1;
            }
            by_market.entry(action.market_id.clone()).or_default().liqs += 1;
            let acc = by_wallet.entry(&tx.signer).or_default();
            acc.liqs += 1;
            acc.markets.insert(action.market_id.clone());
            // Seized USD only from a priced liquidation leg for this market.
            let seized = tx
                .batch_legs
                .iter()
                .find(|l| {
                    l.action == Some(MorphoAction::Liquidate)
                        && l.market_id
                            .map(|m| format!("{m:#x}") == action.market_id)
                            .unwrap_or(false)
                })
                .and_then(|l| l.seized_usd.as_ref())
                .map(|fp| {
                    let scale = 10f64.powi(fp.scale as i32);
                    fp.value.to_string().parse::<f64>().unwrap_or(0.0) / scale
                });
            if let Some(v) = seized {
                *acc.seized.get_or_insert(0.0) += v;
                *seized_total.get_or_insert(0.0) += v;
                *by_market
                    .entry(action.market_id.clone())
                    .or_default()
                    .seized
                    .get_or_insert(0.0) += v;
            }
            let bad_debt = tx
                .batch_legs
                .iter()
                .find(|l| {
                    l.action == Some(MorphoAction::Liquidate)
                        && l.market_id
                            .map(|m| format!("{m:#x}") == action.market_id)
                            .unwrap_or(false)
                })
                .and_then(|l| l.bad_debt_usd.as_ref())
                .map(fixed_to_f64);
            if let Some(v) = bad_debt {
                *bad_debt_total.get_or_insert(0.0) += v;
                *by_market
                    .entry(action.market_id.clone())
                    .or_default()
                    .bad_debt
                    .get_or_insert(0.0) += v;
            }
        }
    }

    let mut by_liquidator: Vec<LiquidatorStat> = by_wallet
        .into_iter()
        .filter(|(_, a)| a.liqs > 0 || a.failed > 0)
        .map(|(wallet, a)| LiquidatorStat {
            wallet: wallet.to_string(),
            liquidations: a.liqs,
            markets: a.markets.into_iter().collect(),
            seized_usd: a.seized,
            failed_attempts: a.failed,
            revert_rate: if a.liqs + a.failed == 0 {
                0.0
            } else {
                a.failed as f64 / (a.liqs + a.failed) as f64
            },
        })
        .collect();
    by_liquidator.sort_by(|a, b| b.liquidations.cmp(&a.liquidations));

    let mut by_market: Vec<LiquidationMarketStat> = by_market
        .into_iter()
        .map(|(market_id, a)| LiquidationMarketStat {
            market_id,
            liquidations: a.liqs,
            failed_attempts: a.failed,
            seized_usd: a.seized,
            bad_debt_usd: a.bad_debt,
            failed_cluster: a.failed >= 3,
        })
        .collect();
    by_market.sort_by(|a, b| {
        b.bad_debt_usd
            .unwrap_or(0.0)
            .total_cmp(&a.bad_debt_usd.unwrap_or(0.0))
            .then(b.failed_attempts.cmp(&a.failed_attempts))
            .then(b.liquidations.cmp(&a.liquidations))
    });
    let failed_cluster = by_market.iter().any(|m| m.failed_cluster);

    LiquidationForensics {
        total,
        batch_embedded,
        failed_attempts,
        seized_usd_total: seized_total,
        bad_debt_usd_total: bad_debt_total,
        by_liquidator,
        by_market,
        failed_cluster,
    }
}
