//! Per-wallet behavioral profiles — the drill-down artifact behind the
//! leaderboard.
//!
//! A `WalletProfile` is the protocol-scoped answer to "who is this wallet and
//! how does it behave here": cohort + a lite scored archetype (with evidence,
//! never certain), activity cadence and episodes, market rotation, intent
//! sequences, and priced economics. It is computed purely from the classified
//! feed (`ProtocolTx`), grouped per signer in one pass — deliberately *not* the
//! wallet crate's full cross-protocol report, which requires a wallet-scoped
//! fetch. Everything unpriced or unverifiable stays absent or carries a caveat.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::activity::ProtocolTx;
use crate::cohort::{classify_cohort, profile as signer_facts, Cohort};
use crate::markets::occurrences;
use crate::usage::RankedCount;
use crate::ProtocolDefinition;

/// Episodes group a wallet's txs whose block gap is at most this (matches the
/// wallet crate's activity-episode clustering).
const EPISODE_MAX_GAP_BLOCKS: u64 = 12;
/// A lite archetype call never exceeds this confidence — the feed view is
/// protocol-scoped, so certainty is structurally impossible.
const ARCHETYPE_CONFIDENCE_CAP: u8 = 90;
/// Sequences shorter than this many occurrences are noise, not a pattern.
const MIN_SEQUENCE_COUNT: usize = 2;

/// One day of a wallet's activity (sparkline data).
#[derive(Debug, Clone, Serialize)]
pub struct DailyWalletActivity {
    pub date: String,
    pub tx_count: usize,
    /// Σ|net_usd| over the day's priced txs.
    pub flow_usd: f64,
}

/// The wallet's engagement with one market over the window.
#[derive(Debug, Clone, Serialize)]
pub struct MarketStint {
    pub market_id: String,
    /// Human label when resolvable, else the truncated id.
    pub label: String,
    pub first_date: String,
    pub last_date: String,
    pub supplies: usize,
    pub withdraws: usize,
    pub borrows: usize,
    pub repays: usize,
    pub liquidations: usize,
    /// inflow − outflow over USD-attributed actions in this market.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_usd: Option<f64>,
}

/// A scored behavioral archetype with the facts that produced it.
#[derive(Debug, Clone, Serialize)]
pub struct ArchetypeCall {
    pub archetype: String,
    /// 0–90; the protocol-scoped view can never be certain.
    pub confidence_pct: u8,
    pub evidence: Vec<String>,
}

/// Reconciliation verdict summary (set when a reconcile run exists for this
/// wallet — see the `--reconcile-dir` flow).
#[derive(Debug, Clone, Serialize)]
pub struct ReconcileSummary {
    /// "verified" | "drift".
    pub status: String,
    pub drifted_assets: usize,
    pub note: String,
}

/// The full per-wallet drill-down artifact.
#[derive(Debug, Clone, Serialize)]
pub struct WalletProfile {
    // ── identity ──
    pub wallet: String,
    pub cohort: Cohort,
    pub cohort_evidence: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archetype: Option<ArchetypeCall>,
    // ── activity ──
    pub tx_count: usize,
    pub reverted_count: usize,
    pub first_block: u64,
    pub last_block: u64,
    pub first_date: String,
    pub last_date: String,
    pub active_days: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median_blocks_between_txs: Option<u64>,
    /// Share (0–100) of active blocks holding exactly one of the wallet's txs.
    pub one_tx_per_block_pct: f64,
    pub daily_activity: Vec<DailyWalletActivity>,
    /// Multi-tx bursts (block gap ≤ 12) — strategy-shaped activity.
    pub episodes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_episode_summary: Option<String>,
    // ── markets ──
    pub markets_touched: usize,
    /// Per-market engagement, largest attributed USD first.
    pub market_rotation: Vec<MarketStint>,
    // ── behavior ──
    pub intent_mix: Vec<RankedCount>,
    /// Recurring intent 3-grams ("Borrow → Repay → Borrow" × 12).
    pub top_sequences: Vec<(String, usize)>,
    pub behavioral_tags: Vec<RankedCount>,
    /// Share (0–100) of txs that were batches / multi-action.
    pub batch_pct: f64,
    /// Distinct position owners this wallet acted on behalf of.
    pub on_behalf_distinct: usize,
    // ── economics ──
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub net_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realized_pnl_usd: Option<f64>,
    pub top_counterparties: Vec<RankedCount>,
    // ── verification + honesty ──
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reconcile: Option<ReconcileSummary>,
    pub caveats: Vec<String>,
}

/// Build profiles for `wallets` (lowercase addresses) from the protocol feed,
/// one pass grouped by signer. `label_of` resolves market ids to human labels
/// (same closure `build_v2` uses); `priced_tx_pct` feeds the honesty caveat.
#[must_use]
pub fn build_wallet_profiles(
    txs: &[ProtocolTx],
    def: &ProtocolDefinition,
    wallets: &[String],
    label_of: &dyn Fn(&str) -> Option<String>,
    priced_tx_pct: f64,
) -> Vec<WalletProfile> {
    let wanted: BTreeSet<&str> = wallets.iter().map(String::as_str).collect();
    let mut by_signer: BTreeMap<&str, Vec<&ProtocolTx>> = BTreeMap::new();
    for tx in txs {
        if wanted.contains(tx.signer.as_str()) && tx.touches(def) {
            by_signer.entry(tx.signer.as_str()).or_default().push(tx);
        }
    }
    // Preserve the caller's ranking order.
    wallets
        .iter()
        .filter_map(|w| {
            let rows = by_signer.get(w.as_str())?;
            Some(build_one(w, rows, def, label_of, priced_tx_pct))
        })
        .collect()
}

fn build_one(
    wallet: &str,
    rows: &[&ProtocolTx],
    _def: &ProtocolDefinition,
    label_of: &dyn Fn(&str) -> Option<String>,
    priced_tx_pct: f64,
) -> WalletProfile {
    let mut rows: Vec<&ProtocolTx> = rows.to_vec();
    rows.sort_by_key(|t| t.block);

    let cohort_call = classify_cohort(&rows);
    let facts = signer_facts(&rows);

    // ── activity ──
    let (mut first_block, mut last_block) = (u64::MAX, 0u64);
    let (mut first_date, mut last_date) = (String::new(), String::new());
    let mut daily: BTreeMap<&str, (usize, f64)> = BTreeMap::new();
    let mut blocks: Vec<u64> = Vec::new();
    let mut reverted_count = 0usize;
    let (mut flow, mut net, mut pnl): (Option<f64>, Option<f64>, Option<f64>) = (None, None, None);
    let mut intents: BTreeMap<&str, usize> = BTreeMap::new();
    let mut tags: BTreeMap<&str, usize> = BTreeMap::new();
    let mut counterparties: BTreeMap<&str, usize> = BTreeMap::new();
    for tx in &rows {
        first_block = first_block.min(tx.block);
        last_block = last_block.max(tx.block);
        blocks.push(tx.block);
        if tx.reverted {
            reverted_count += 1;
        }
        if !tx.date.is_empty() {
            if first_date.is_empty() {
                first_date = tx.date.clone();
            }
            last_date = tx.date.clone();
            let d = daily.entry(tx.date.as_str()).or_default();
            d.0 += 1;
            d.1 += tx.net_usd.map(f64::abs).unwrap_or(0.0);
        }
        if let Some(v) = tx.net_usd {
            *flow.get_or_insert(0.0) += v.abs();
            *net.get_or_insert(0.0) += v;
        }
        if let Some(v) = tx.realized_pnl_usd {
            *pnl.get_or_insert(0.0) += v;
        }
        *intents.entry(tx.intent_label_or_raw()).or_default() += 1;
        for t in &tx.behavioral_tags {
            *tags.entry(t.as_str()).or_default() += 1;
        }
        for a in &tx.morpho_actions {
            if let Some(cp) = &a.counterparty {
                *counterparties.entry(cp.as_str()).or_default() += 1;
            }
        }
    }

    // Cadence: gaps between consecutive txs, and block-timing discipline.
    let mut gaps: Vec<u64> = blocks.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort_unstable();
    let median_gap = (!gaps.is_empty()).then(|| gaps[gaps.len() / 2]);
    let mut per_block: BTreeMap<u64, usize> = BTreeMap::new();
    for b in &blocks {
        *per_block.entry(*b).or_default() += 1;
    }
    let one_tx_per_block_pct = 100.0 * per_block.values().filter(|&&c| c == 1).count() as f64
        / per_block.len().max(1) as f64;

    // ── episodes (block-gap clustering) ──
    let mut episodes: Vec<(u64, u64, usize)> = Vec::new(); // (start, end, txs)
    for b in &blocks {
        match episodes.last_mut() {
            Some((_, end, count)) if *b - *end <= EPISODE_MAX_GAP_BLOCKS => {
                *end = *b;
                *count += 1;
            }
            _ => episodes.push((*b, *b, 1)),
        }
    }
    let top_episode = episodes.iter().max_by_key(|(_, _, c)| *c).filter(|(_, _, c)| *c > 1);
    let top_episode_summary = top_episode.map(|(start, end, count)| {
        let dominant = intents
            .iter()
            .max_by_key(|(_, c)| **c)
            .map(|(k, _)| *k)
            .unwrap_or("activity");
        format!("{count} txs within {} blocks ({start}–{end}), mostly {dominant}", end - start)
    });

    // ── market rotation (USD-attributed via the shared occurrence policy) ──
    struct Stint {
        first_date: String,
        last_date: String,
        supplies: usize,
        withdraws: usize,
        borrows: usize,
        repays: usize,
        liquidations: usize,
        net_usd: Option<f64>,
    }
    let mut stints: BTreeMap<String, Stint> = BTreeMap::new();
    for tx in &rows {
        for occ in occurrences(tx) {
            let s = stints.entry(occ.market_id.to_string()).or_insert_with(|| Stint {
                first_date: occ.date.to_string(),
                last_date: occ.date.to_string(),
                supplies: 0,
                withdraws: 0,
                borrows: 0,
                repays: 0,
                liquidations: 0,
                net_usd: None,
            });
            if !occ.date.is_empty() {
                if s.first_date.is_empty() || occ.date < s.first_date.as_str() {
                    s.first_date = occ.date.to_string();
                }
                if occ.date > s.last_date.as_str() {
                    s.last_date = occ.date.to_string();
                }
            }
            use paralens::morpho::MorphoAction as A;
            let (bucket, sign) = match occ.action {
                A::Supply | A::SupplyCollateral => (&mut s.supplies, 1.0),
                A::Withdraw | A::WithdrawCollateral => (&mut s.withdraws, -1.0),
                A::Borrow => (&mut s.borrows, -1.0),
                A::Repay => (&mut s.repays, 1.0),
                A::Liquidate => (&mut s.liquidations, 0.0),
            };
            *bucket += 1;
            if let (Some(usd), true) = (occ.usd, sign != 0.0) {
                *s.net_usd.get_or_insert(0.0) += sign * usd;
            }
        }
    }
    let mut market_rotation: Vec<MarketStint> = stints
        .into_iter()
        .map(|(id, s)| MarketStint {
            label: label_of(&id).unwrap_or_else(|| truncate_id(&id)),
            market_id: id,
            first_date: s.first_date,
            last_date: s.last_date,
            supplies: s.supplies,
            withdraws: s.withdraws,
            borrows: s.borrows,
            repays: s.repays,
            liquidations: s.liquidations,
            net_usd: s.net_usd,
        })
        .collect();
    market_rotation.sort_by(|a, b| {
        let key = |m: &MarketStint| {
            (
                m.net_usd.map(f64::abs).unwrap_or(0.0),
                (m.supplies + m.withdraws + m.borrows + m.repays + m.liquidations) as f64,
            )
        };
        key(b).partial_cmp(&key(a)).unwrap_or(std::cmp::Ordering::Equal)
    });

    // ── intent sequences (3-grams over block order) ──
    let ordered_intents: Vec<&str> = rows.iter().map(|t| t.intent_label_or_raw()).collect();
    let mut sequences: BTreeMap<String, usize> = BTreeMap::new();
    for w in ordered_intents.windows(3) {
        *sequences.entry(w.join(" → ")).or_default() += 1;
    }
    let mut top_sequences: Vec<(String, usize)> = sequences
        .into_iter()
        .filter(|(_, c)| *c >= MIN_SEQUENCE_COUNT)
        .collect();
    top_sequences.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    top_sequences.truncate(5);

    let batch_pct = 100.0 * facts.batch_txs as f64 / facts.tx_count.max(1) as f64;

    // ── lite archetype (evidence-backed, capped) ──
    let archetype = score_archetype(
        &facts,
        &cohort_call.cohort,
        one_tx_per_block_pct,
        median_gap,
        batch_pct,
        flow,
        rows.len(),
    );

    // ── caveats: always present, always honest ──
    let mut caveats = vec![
        format!(
            "{priced_tx_pct:.1}% of the feed's txs are priced — flow/net figures cover priced \
             activity only"
        ),
        "protocol-scoped view: this wallet's activity outside Morpho is not observed".to_string(),
    ];
    if pnl.is_some() {
        caveats.push(
            "realized PnL uses in-window FIFO basis; positions opened before the window \
             read as full proceeds"
                .to_string(),
        );
    }

    WalletProfile {
        wallet: wallet.to_string(),
        cohort: cohort_call.cohort,
        cohort_evidence: cohort_call.evidence,
        archetype,
        tx_count: rows.len(),
        reverted_count,
        first_block: if first_block == u64::MAX { 0 } else { first_block },
        last_block,
        first_date,
        last_date,
        active_days: daily.len(),
        median_blocks_between_txs: median_gap,
        one_tx_per_block_pct,
        daily_activity: daily
            .into_iter()
            .map(|(date, (tx_count, flow_usd))| DailyWalletActivity {
                date: date.to_string(),
                tx_count,
                flow_usd,
            })
            .collect(),
        episodes: episodes.iter().filter(|(_, _, c)| *c > 1).count(),
        top_episode_summary,
        markets_touched: market_rotation.len(),
        market_rotation,
        intent_mix: ranked(intents, rows.len()),
        top_sequences,
        behavioral_tags: ranked(tags, rows.len()),
        batch_pct,
        on_behalf_distinct: facts.on_behalf_owners.len(),
        flow_usd: flow,
        net_usd: net,
        realized_pnl_usd: pnl,
        top_counterparties: ranked(counterparties, rows.len()),
        reconcile: None,
        caveats,
    }
}

impl ProtocolTx {
    /// The customer-facing intent when present, else the raw kind.
    fn intent_label_or_raw(&self) -> &str {
        if self.intent_label.is_empty() {
            &self.intent
        } else {
            &self.intent_label
        }
    }
}

fn truncate_id(id: &str) -> String {
    if id.len() > 14 {
        format!("{}…{}", &id[..10], &id[id.len() - 4..])
    } else {
        id.to_string()
    }
}

fn ranked(map: BTreeMap<&str, usize>, total: usize) -> Vec<RankedCount> {
    let mut v: Vec<RankedCount> = map
        .into_iter()
        .map(|(key, count)| RankedCount {
            key: key.to_string(),
            count,
            pct: 100.0 * count as f64 / total.max(1) as f64,
        })
        .collect();
    v.sort_by(|a, b| b.count.cmp(&a.count).then(a.key.cmp(&b.key)));
    v.truncate(8);
    v
}

/// Lite archetype scorer over feed-visible signals. Mirrors the wallet crate's
/// scorer structure (accumulate score + evidence, cap the confidence), but
/// reads only protocol-grain facts. Returns `None` when no pattern clears the
/// floor — absence beats a confident wrong label.
fn score_archetype(
    facts: &crate::cohort::SignerProfile,
    cohort: &Cohort,
    one_tx_per_block_pct: f64,
    median_gap: Option<u64>,
    batch_pct: f64,
    flow_usd: Option<f64>,
    tx_count: usize,
) -> Option<ArchetypeCall> {
    use paralens::morpho::MorphoAction as A;
    let liqs = facts.actions.get(&A::Liquidate).copied().unwrap_or(0);
    let mut calls: Vec<ArchetypeCall> = Vec::new();

    // Liquidation searcher: liquidations plus bot-shaped timing.
    if liqs >= 2 || facts.failed_liq_attempts >= 2 {
        let mut score = 40u8;
        let mut evidence = vec![format!(
            "{liqs} liquidation(s), {} failed attempt(s)",
            facts.failed_liq_attempts
        )];
        if one_tx_per_block_pct > 70.0 {
            score += 20;
            evidence.push(format!("{one_tx_per_block_pct:.0}% one-tx-per-block timing"));
        }
        if facts.markets.len() >= 3 {
            score += 15;
            evidence.push(format!("hunts across {} markets", facts.markets.len()));
        }
        if facts.failed_liq_attempts > 0 {
            score += 10;
            evidence.push("tolerates reverts (competitive racing)".to_string());
        }
        calls.push(ArchetypeCall {
            archetype: "Liquidation Searcher".to_string(),
            confidence_pct: score,
            evidence,
        });
    }

    // Curator / allocator: broad, two-sided, sustained rebalancing.
    if *cohort == Cohort::CuratorAllocator {
        let mut score = 45u8;
        let mut evidence = vec![format!(
            "rebalances across {} markets in {} txs",
            facts.markets.len(),
            facts.tx_count
        )];
        if facts.markets.len() >= 8 {
            score += 20;
            evidence.push("very broad market coverage".to_string());
        }
        if let Some(f) = flow_usd {
            if f >= 10_000_000.0 {
                score += 15;
                evidence.push(format!("${:.0}M priced flow", f / 1_000_000.0));
            }
        }
        calls.push(ArchetypeCall {
            archetype: "Curator / Allocator".to_string(),
            confidence_pct: score,
            evidence,
        });
    }

    // Batch integrator: routes for many owners, mostly in batches.
    if facts.on_behalf_owners.len() >= 3 && batch_pct >= 50.0 {
        calls.push(ArchetypeCall {
            archetype: "Batch Integrator".to_string(),
            confidence_pct: 55 + if facts.on_behalf_owners.len() >= 10 { 20 } else { 0 },
            evidence: vec![
                format!("acts for {} distinct position owners", facts.on_behalf_owners.len()),
                format!("{batch_pct:.0}% batch transactions"),
            ],
        });
    }

    // Automated executor: dense bot cadence without a liquidation business.
    if tx_count >= 20 && one_tx_per_block_pct > 85.0 {
        if let Some(gap) = median_gap {
            if gap <= 300 {
                calls.push(ArchetypeCall {
                    archetype: "Automated Executor".to_string(),
                    confidence_pct: 50,
                    evidence: vec![
                        format!("median {gap} blocks between txs over {tx_count} txs"),
                        format!("{one_tx_per_block_pct:.0}% one-tx-per-block timing"),
                    ],
                });
            }
        }
    }

    // Whale depositor: large one-directional supply, sparse cadence.
    if *cohort == Cohort::WhaleSupplier {
        calls.push(ArchetypeCall {
            archetype: "Whale Depositor".to_string(),
            confidence_pct: 55,
            evidence: vec![format!(
                "${:.1}M priced supply-side flow in {} tx(s)",
                facts.supply_flow_usd / 1_000_000.0,
                facts.tx_count
            )],
        });
    }

    // Retail: sparse, small, manual-shaped — only when nothing else fired.
    if calls.is_empty() && tx_count >= 3 {
        let sparse = median_gap.map_or(true, |g| g > 1_000);
        let small = flow_usd.map_or(true, |f| f < 100_000.0);
        if sparse && small {
            calls.push(ArchetypeCall {
                archetype: "Retail User".to_string(),
                confidence_pct: 40,
                evidence: vec![
                    format!("{tx_count} txs at irregular cadence"),
                    "no bot timing, batching, or liquidation pattern".to_string(),
                ],
            });
        }
    }

    calls.sort_by(|a, b| b.confidence_pct.cmp(&a.confidence_pct));
    calls.into_iter().next().map(|mut c| {
        c.confidence_pct = c.confidence_pct.min(ARCHETYPE_CONFIDENCE_CAP);
        c
    })
}
