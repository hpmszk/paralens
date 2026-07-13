//! Feature: Market Intelligence — per-`marketId` rollups, concentration, and
//! withdrawal velocity. The wedge view: not "how much TVL" but *which market is
//! being entered or abandoned, by whom, and how concentrated the exit is*.
//!
//! USD attribution policy (honest, never guessed):
//! 1. a leg carries its own USD (priced at classify time) → use it;
//! 2. a tx with exactly one Morpho action and a priced tx-level net → use
//!    `|net_usd|` for that action;
//! 3. otherwise the action counts (and is flagged unpriced in `data_quality`).

use std::collections::{BTreeMap, BTreeSet};

use paralens::morpho::MorphoAction;
use serde::Serialize;

use crate::activity::ProtocolTx;

/// Inflow to the protocol (supply-side) vs outflow (exit/borrow-side).
fn is_outflow(action: MorphoAction) -> bool {
    matches!(
        action,
        MorphoAction::Withdraw | MorphoAction::WithdrawCollateral | MorphoAction::Borrow
    )
}

fn is_withdrawish(action: MorphoAction) -> bool {
    matches!(
        action,
        MorphoAction::Withdraw | MorphoAction::WithdrawCollateral
    )
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MarketActionStat {
    pub count: usize,
    /// USD attributed under the policy above; `None` when nothing priced.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MarketConcentration {
    /// Share (0–100) of withdraw-side flow from the single largest wallet.
    pub top1_withdraw_pct: f64,
    pub top3_withdraw_pct: f64,
    pub top5_withdraw_pct: f64,
    pub top10_withdraw_pct: f64,
    /// Wallets contributing the withdraw-side flow.
    pub withdrawing_wallets: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct WithdrawalVelocity {
    /// Withdraw-side flow on the most recent active day (USD when priced,
    /// else action count).
    pub last_day: f64,
    /// Mean over the earlier days of the window.
    pub trailing_mean: f64,
    /// `last_day / trailing_mean` — in-window ratio, not a baseline z-score
    /// (true baselines land with the deviation product).
    pub ratio: f64,
    pub unit: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct MarketRollup {
    /// bytes32 market id, lowercase hex.
    pub market_id: String,
    /// Human label when resolvable (`wstETH/USDC · 86%`), else a truncated id.
    pub label: String,
    /// "resolved" | "unresolved" — a raw id is never dressed as a name.
    pub label_confidence: String,
    pub actions_total: usize,
    pub unique_users: usize,
    pub actions: BTreeMap<String, MarketActionStat>,
    /// inflow − outflow, over USD-attributed actions only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_flow_usd: Option<f64>,
    /// Vault-attributed withdraw-side flow offset by same-tx vault supplies.
    /// This is allocator rotation, not user exit pressure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebalance_withdraw_usd: Option<f64>,
    /// Share (0–100) of this market's actions that carried a USD value.
    pub usd_attributed_pct: f64,
    pub concentration: MarketConcentration,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub withdrawal_velocity: Option<WithdrawalVelocity>,
    /// "growing" | "stable" | "cooling" from in-window flow balance.
    pub trend: String,
    /// Wallets moving the most value (or actions) in this market, largest first.
    pub top_movers: Vec<String>,
    /// Withdraw-side flow per day (USD when priced, else action count) — the
    /// series baselines and deviation detection run on.
    pub daily_withdraw: BTreeMap<String, f64>,
}

/// One market-attributed action occurrence, flattened from a tx.
pub(crate) struct Occurrence<'a> {
    pub(crate) market_id: &'a str,
    pub(crate) action: MorphoAction,
    pub(crate) signer: &'a str,
    pub(crate) on_behalf: Option<&'a str>,
    pub(crate) date: &'a str,
    pub(crate) usd: Option<f64>,
}

/// Flatten a tx into occurrences under the USD-attribution policy.
pub(crate) fn occurrences(tx: &ProtocolTx) -> Vec<Occurrence<'_>> {
    let single_action_usd = if tx.morpho_actions.len() == 1 {
        tx.net_usd.map(f64::abs)
    } else {
        None
    };
    tx.morpho_actions
        .iter()
        .map(|a| {
            // Prefer the leg's own priced USD (matched by market + action).
            let leg_usd = tx
                .batch_legs
                .iter()
                .find(|l| {
                    l.action == Some(a.action)
                        && l.market_id
                            .map(|m| format!("{m:#x}") == a.market_id)
                            .unwrap_or(false)
                })
                .and_then(|l| l.usd.as_ref())
                .map(|fp| {
                    let scale = 10f64.powi(fp.scale as i32);
                    // I256 → f64 via string; display-grade precision is fine here.
                    fp.value.to_string().parse::<f64>().unwrap_or(0.0) / scale
                });
            Occurrence {
                market_id: &a.market_id,
                action: a.action,
                signer: &tx.signer,
                on_behalf: a.on_behalf.as_deref(),
                date: &tx.date,
                usd: leg_usd.or(single_action_usd).map(f64::abs),
            }
        })
        .collect()
}

/// Build per-market rollups from the protocol feed. `label_of` resolves a
/// market id to a human label (from a `MarketRegistry`); return `None` to mark
/// it unresolved.
#[must_use]
pub fn build_markets(
    txs: &[ProtocolTx],
    label_of: &dyn Fn(&str) -> Option<String>,
    known_vaults: &BTreeSet<String>,
) -> Vec<MarketRollup> {
    struct Acc<'a> {
        actions: BTreeMap<String, MarketActionStat>,
        users: BTreeSet<&'a str>,
        total: usize,
        priced: usize,
        inflow: f64,
        outflow: f64,
        any_usd: bool,
        withdraw_by_wallet: BTreeMap<&'a str, f64>,
        withdraw_by_date: BTreeMap<&'a str, f64>,
        rebalance_withdraw: f64,
        any_rebalance_usd: bool,
        mover_weight: BTreeMap<&'a str, f64>,
    }
    let mut by_market: BTreeMap<&str, Acc> = BTreeMap::new();

    for tx in txs {
        if tx.reverted {
            continue; // a reverted action moved nothing; forensics counts it separately
        }
        let occs = occurrences(tx);
        let rebalancing_vaults: BTreeSet<&str> = occs
            .iter()
            .filter_map(|occ| {
                let owner = occ.on_behalf?;
                let has_supply = occs.iter().any(|other| {
                    other.on_behalf == Some(owner)
                        && matches!(
                            other.action,
                            MorphoAction::Supply | MorphoAction::SupplyCollateral
                        )
                });
                (known_vaults.contains(owner) && is_withdrawish(occ.action) && has_supply)
                    .then_some(owner)
            })
            .collect();
        for occ in occs {
            let acc = by_market.entry(occ.market_id).or_insert_with(|| Acc {
                actions: BTreeMap::new(),
                users: BTreeSet::new(),
                total: 0,
                priced: 0,
                inflow: 0.0,
                outflow: 0.0,
                any_usd: false,
                withdraw_by_wallet: BTreeMap::new(),
                withdraw_by_date: BTreeMap::new(),
                rebalance_withdraw: 0.0,
                any_rebalance_usd: false,
                mover_weight: BTreeMap::new(),
            });
            acc.total += 1;
            acc.users.insert(occ.signer);
            let stat = acc.actions.entry(occ.action.as_str().to_string()).or_default();
            stat.count += 1;
            // Weight: USD when priced, else 1 action — consistent within a market
            // because pcts are shares of the same weighting.
            let weight = occ.usd.unwrap_or(1.0);
            if let Some(usd) = occ.usd {
                acc.priced += 1;
                acc.any_usd = true;
                *stat.usd.get_or_insert(0.0) += usd;
                if is_outflow(occ.action) {
                    acc.outflow += usd;
                } else {
                    acc.inflow += usd;
                }
            }
            *acc.mover_weight.entry(occ.signer).or_default() += weight;
            if is_withdrawish(occ.action) {
                if occ
                    .on_behalf
                    .is_some_and(|owner| rebalancing_vaults.contains(owner))
                {
                    acc.rebalance_withdraw += weight;
                    if occ.usd.is_some() {
                        acc.any_rebalance_usd = true;
                    }
                } else {
                    *acc.withdraw_by_wallet.entry(occ.signer).or_default() += weight;
                    if !occ.date.is_empty() {
                        *acc.withdraw_by_date.entry(occ.date).or_default() += weight;
                    }
                }
            }
        }
    }

    let top_share = |sorted: &[f64], k: usize, total: f64| -> f64 {
        if total <= 0.0 {
            return 0.0;
        }
        100.0 * sorted.iter().take(k).sum::<f64>() / total
    };

    let mut rollups: Vec<MarketRollup> = by_market
        .into_iter()
        .map(|(id, acc)| {
            let mut w: Vec<f64> = acc.withdraw_by_wallet.values().copied().collect();
            w.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
            let w_total: f64 = w.iter().sum();
            let concentration = MarketConcentration {
                top1_withdraw_pct: top_share(&w, 1, w_total),
                top3_withdraw_pct: top_share(&w, 3, w_total),
                top5_withdraw_pct: top_share(&w, 5, w_total),
                top10_withdraw_pct: top_share(&w, 10, w_total),
                withdrawing_wallets: w.len(),
            };

            let daily_withdraw: BTreeMap<String, f64> = acc
                .withdraw_by_date
                .iter()
                .map(|(d, v)| ((*d).to_string(), *v))
                .collect();
            let withdrawal_velocity = if acc.withdraw_by_date.len() >= 2 {
                let mut days: Vec<(&str, f64)> =
                    acc.withdraw_by_date.iter().map(|(d, v)| (*d, *v)).collect();
                days.sort_by_key(|(d, _)| *d);
                let (_, last) = days[days.len() - 1];
                let prior: Vec<f64> = days[..days.len() - 1].iter().map(|(_, v)| *v).collect();
                let mean = prior.iter().sum::<f64>() / prior.len() as f64;
                (mean > 0.0).then(|| WithdrawalVelocity {
                    last_day: last,
                    trailing_mean: mean,
                    ratio: last / mean,
                    unit: if acc.any_usd { "usd" } else { "actions" },
                })
            } else {
                None
            };

            let net_flow_usd = acc.any_usd.then(|| acc.inflow - acc.outflow);
            let rebalance_withdraw_usd = acc.any_rebalance_usd.then_some(acc.rebalance_withdraw);
            let trend = match net_flow_usd {
                Some(n) if n > 0.0 && acc.outflow > 0.0 => "growing",
                Some(n) if n < 0.0 => "cooling",
                Some(_) => "growing",
                None => "stable",
            }
            .to_string();

            let mut movers: Vec<(&str, f64)> =
                acc.mover_weight.iter().map(|(s, v)| (*s, *v)).collect();
            movers.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

            let (label, label_confidence) = match label_of(id) {
                Some(l) => (l, "resolved".to_string()),
                None => (
                    format!("{}…{}", &id[..10.min(id.len())], &id[id.len().saturating_sub(4)..]),
                    "unresolved".to_string(),
                ),
            };

            MarketRollup {
                market_id: id.to_string(),
                label,
                label_confidence,
                actions_total: acc.total,
                unique_users: acc.users.len(),
                actions: acc.actions,
                net_flow_usd,
                rebalance_withdraw_usd,
                usd_attributed_pct: if acc.total == 0 {
                    0.0
                } else {
                    100.0 * acc.priced as f64 / acc.total as f64
                },
                concentration,
                withdrawal_velocity,
                trend,
                top_movers: movers.into_iter().take(5).map(|(s, _)| s.to_string()).collect(),
                daily_withdraw,
            }
        })
        .collect();

    rollups.sort_by(|a, b| b.actions_total.cmp(&a.actions_total));
    rollups
}
