//! Feature 2 — real protocol usage & flow intelligence.
//!
//! Aggregates the classified, protocol-scoped transactions into the "what is
//! actually happening" view: what users are doing (intent mix), when (daily
//! activity), with which assets (token flows), and how much (priced net flow) —
//! the structured picture beyond TVL.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::activity::ProtocolTx;

/// A counted, ranked key with its share of the whole.
#[derive(Debug, Clone, Serialize)]
pub struct RankedCount {
    pub key: String,
    pub count: usize,
    pub pct: f64,
}

/// One day of protocol activity.
#[derive(Debug, Clone, Serialize)]
pub struct DailyActivity {
    pub date: String,
    pub tx_count: usize,
    pub top_intent: String,
}

/// The usage & flow rollup for a protocol over the observed transactions.
#[derive(Debug, Clone, Serialize)]
pub struct ProtocolUsage {
    pub total_txs: usize,
    pub reverted_txs: usize,
    /// Distinct initiating EOAs (`signer`).
    pub unique_users: usize,
    /// Distinct elected economic actors.
    pub unique_actors: usize,
    /// Intent mix (what users are doing), ranked.
    pub intents: Vec<RankedCount>,
    /// Activity per day, most recent first.
    pub daily: Vec<DailyActivity>,
    pub top_tokens_in: Vec<RankedCount>,
    pub top_tokens_out: Vec<RankedCount>,
    /// Sum of priced net USD across transactions that could be valued.
    pub net_usd_total: Option<f64>,
    /// Share of transactions that carried a USD valuation.
    pub priced_tx_pct: f64,
}

/// Rank a frequency map into the top `limit` entries, with percentages over
/// `total`.
fn rank(counts: BTreeMap<String, usize>, total: usize, limit: usize) -> Vec<RankedCount> {
    let mut v: Vec<RankedCount> = counts
        .into_iter()
        .map(|(key, count)| RankedCount {
            key,
            count,
            pct: if total == 0 {
                0.0
            } else {
                100.0 * count as f64 / total as f64
            },
        })
        .collect();
    v.sort_by(|a, b| b.count.cmp(&a.count).then(a.key.cmp(&b.key)));
    v.truncate(limit);
    v
}

/// Build the usage rollup. `txs` should already be filtered to the protocol.
#[must_use]
pub fn build_usage(txs: &[ProtocolTx]) -> ProtocolUsage {
    let total_txs = txs.len();
    let reverted_txs = txs.iter().filter(|t| t.reverted).count();

    let mut users = std::collections::BTreeSet::new();
    let mut actors = std::collections::BTreeSet::new();
    let mut intents: BTreeMap<String, usize> = BTreeMap::new();
    let mut tokens_in: BTreeMap<String, usize> = BTreeMap::new();
    let mut tokens_out: BTreeMap<String, usize> = BTreeMap::new();
    // date -> (count, intent-histogram)
    let mut by_day: BTreeMap<String, (usize, BTreeMap<String, usize>)> = BTreeMap::new();
    let mut net_usd_total: Option<f64> = None;
    let mut priced = 0usize;

    for tx in txs {
        if !tx.signer.is_empty() {
            users.insert(tx.signer.clone());
        }
        if !tx.actor.is_empty() {
            actors.insert(tx.actor.clone());
        }
        *intents.entry(tx.intent.clone()).or_default() += 1;
        for t in &tx.tokens_in {
            *tokens_in.entry(t.clone()).or_default() += 1;
        }
        for t in &tx.tokens_out {
            *tokens_out.entry(t.clone()).or_default() += 1;
        }
        if !tx.date.is_empty() {
            let day = by_day.entry(tx.date.clone()).or_default();
            day.0 += 1;
            *day.1.entry(tx.intent.clone()).or_default() += 1;
        }
        if let Some(v) = tx.net_usd {
            net_usd_total = Some(net_usd_total.unwrap_or(0.0) + v);
            priced += 1;
        }
    }

    let mut daily: Vec<DailyActivity> = by_day
        .into_iter()
        .map(|(date, (tx_count, hist))| DailyActivity {
            date,
            tx_count,
            top_intent: hist
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
                .map(|(intent, _)| intent)
                .unwrap_or_default(),
        })
        .collect();
    daily.sort_by(|a, b| b.date.cmp(&a.date));

    ProtocolUsage {
        total_txs,
        reverted_txs,
        unique_users: users.len(),
        unique_actors: actors.len(),
        intents: rank(intents, total_txs, 20),
        daily,
        top_tokens_in: rank(tokens_in, total_txs, 15),
        top_tokens_out: rank(tokens_out, total_txs, 15),
        net_usd_total,
        priced_tx_pct: if total_txs == 0 {
            0.0
        } else {
            100.0 * priced as f64 / total_txs as f64
        },
    }
}
