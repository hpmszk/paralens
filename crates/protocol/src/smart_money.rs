//! Feature 1 — smart money & top wallet activity.
//!
//! Groups protocol activity by the initiating user (EOA) and ranks them, so a
//! team can see *who* their important users are and what they do. Known-bad
//! (flagged) addresses and infrastructure (block builders) are excluded so the
//! leaderboard reflects real users. Ranking prefers realized PnL when the report
//! was priced, and falls back to activity when it was not — it never fabricates a
//! number.

use std::collections::BTreeMap;

use paralens::registry::{is_flagged, is_infrastructure_address};
use serde::Serialize;

use crate::activity::ProtocolTx;
use crate::ProtocolDefinition;

/// One ranked protocol user.
#[derive(Debug, Clone, Serialize)]
pub struct SmartMoneyEntry {
    pub wallet: String,
    pub tx_count: usize,
    /// Summed realized PnL in USD across the window, when priced.
    pub realized_pnl_usd: Option<f64>,
    /// Summed priced net USD flow, when priced.
    pub net_usd: Option<f64>,
    pub first_block: u64,
    pub last_block: u64,
    /// The user's dominant intent in this protocol.
    pub top_intent: String,
    /// Behavioral tags observed for this user (union, capped).
    pub tags: Vec<String>,
}

#[derive(Default)]
struct Acc {
    tx_count: usize,
    realized_pnl: Option<f64>,
    net_usd: Option<f64>,
    first_block: u64,
    last_block: u64,
    intents: BTreeMap<String, usize>,
    tags: BTreeMap<String, usize>,
}

/// Rank protocol users, excluding flagged, infrastructure, and the protocol's own
/// contracts. Returns the top `limit`.
#[must_use]
pub fn build_smart_money(
    txs: &[ProtocolTx],
    def: &ProtocolDefinition,
    limit: usize,
) -> Vec<SmartMoneyEntry> {
    let mut by_wallet: BTreeMap<String, Acc> = BTreeMap::new();

    for tx in txs {
        let wallet = &tx.signer;
        if wallet.is_empty()
            || is_flagged(wallet)
            || is_infrastructure_address(wallet)
            || def.contains(wallet)
        {
            continue;
        }
        let acc = by_wallet.entry(wallet.clone()).or_default();
        acc.tx_count += 1;
        if let Some(v) = tx.realized_pnl_usd {
            acc.realized_pnl = Some(acc.realized_pnl.unwrap_or(0.0) + v);
        }
        if let Some(v) = tx.net_usd {
            acc.net_usd = Some(acc.net_usd.unwrap_or(0.0) + v);
        }
        if acc.first_block == 0 || tx.block < acc.first_block {
            acc.first_block = tx.block;
        }
        if tx.block > acc.last_block {
            acc.last_block = tx.block;
        }
        *acc.intents.entry(tx.intent.clone()).or_default() += 1;
        for tag in &tx.behavioral_tags {
            *acc.tags.entry(tag.clone()).or_default() += 1;
        }
    }

    let mut entries: Vec<SmartMoneyEntry> = by_wallet
        .into_iter()
        .map(|(wallet, acc)| {
            let top_intent = acc
                .intents
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
                .map(|(k, _)| k.clone())
                .unwrap_or_default();
            let mut tags: Vec<(String, usize)> = acc.tags.into_iter().collect();
            tags.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            SmartMoneyEntry {
                wallet,
                tx_count: acc.tx_count,
                realized_pnl_usd: acc.realized_pnl,
                net_usd: acc.net_usd,
                first_block: acc.first_block,
                last_block: acc.last_block,
                top_intent,
                tags: tags.into_iter().take(5).map(|(t, _)| t).collect(),
            }
        })
        .collect();

    // Rank: realized PnL first (priced users lead), then net flow, then activity.
    // When nothing is priced this collapses cleanly to a by-activity ranking.
    entries.sort_by(|a, b| {
        let key = |e: &SmartMoneyEntry| {
            (
                e.realized_pnl_usd.unwrap_or(f64::NEG_INFINITY),
                e.net_usd.unwrap_or(f64::NEG_INFINITY),
                e.tx_count as f64,
            )
        };
        let (ka, kb) = (key(a), key(b));
        kb.partial_cmp(&ka).unwrap_or(std::cmp::Ordering::Equal)
    });
    entries.truncate(limit);
    entries
}
