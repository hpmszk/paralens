//! Wallet-level cross-transaction intelligence for debugging / analyst workflows.
//!
//! Aggregates per-transaction [`WalletClassifyRowV4`] rows into temporal patterns,
//! protocol affinity, token continuity, execution fingerprints, and archetype
//! hypotheses. Emits machine-readable JSON, a pre-digested markdown brief, an HTML
//! analytics dashboard, episode CSV, and a refined AI analyst prompt.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::presentation::intel_row::WalletClassifyRowV4;
use paralens::registry::{flagged, infra};

use super::{build_summary, ReportMeta};

/// Paths for all wallet report artifacts written by [`super::write_report`].
#[derive(Debug, Clone)]
pub struct WalletReportPaths {
    pub intel_json: std::path::PathBuf,
}

/// Cross-transaction intelligence bundle derived from classified rows.
#[derive(Debug, Clone, Serialize)]
pub struct WalletIntelReport {
    pub schema_version: u32,
    pub wallet: String,
    pub chain: String,
    pub generated: String,
    pub observation: ObservationWindow,
    pub kpis: WalletKpis,
    pub archetype_hypotheses: Vec<ArchetypeHypothesis>,
    pub temporal: TemporalAnalysis,
    pub protocols: ProtocolAnalysis,
    pub tokens: TokenFlowAnalysis,
    pub execution: ExecutionFingerprint,
    pub mev_signals: MevSignals,
    pub intent_sequences: Vec<IntentSequence>,
    pub token_continuity: TokenContinuityAnalysis,
    pub episodes: Vec<ActivityEpisode>,
    pub data_quality: DataQualityNotes,
}

#[derive(Debug, Clone, Serialize)]
pub struct ObservationWindow {
    pub tx_count: usize,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    pub block_start: u64,
    pub block_end: u64,
    pub span_blocks: u64,
    pub span_days: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WalletKpis {
    pub classified_pct: f64,
    pub flagged_pct: f64,
    pub unique_intents: usize,
    pub unique_protocols: usize,
    pub unique_tokens_touched: usize,
    pub unique_actors: usize,
    pub unique_signers: usize,
    pub actor_ne_signer_pct: f64,
    pub one_tx_per_block_pct: f64,
    pub median_blocks_between_txs: f64,
    pub total_gas_usd: f64,
    pub total_net_usd: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchetypeHypothesis {
    pub archetype: String,
    pub confidence_pct: u8,
    pub supporting_evidence: Vec<String>,
    pub contradicting_evidence: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TemporalAnalysis {
    pub txs_per_day: Vec<DailyActivity>,
    pub burst_clusters: Vec<BurstCluster>,
    pub active_weekdays: Vec<(String, usize)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DailyActivity {
    pub date: String,
    pub tx_count: usize,
    pub top_intent: String,
    pub flash_loan_txs: usize,
    pub arb_tagged_txs: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct BurstCluster {
    pub start_block: u64,
    pub end_block: u64,
    pub tx_count: usize,
    pub span_blocks: u64,
    pub dominant_intent: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProtocolAnalysis {
    pub top_protocols: Vec<RankedCount>,
    pub top_routers: Vec<RankedCount>,
    pub top_contracts_called: Vec<RankedCount>,
    pub protocol_pairs: Vec<ProtocolPair>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RankedCount {
    pub label: String,
    pub count: usize,
    pub pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProtocolPair {
    pub a: String,
    pub b: String,
    pub co_occurrence_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenFlowAnalysis {
    pub top_tokens_in: Vec<RankedCount>,
    pub top_tokens_out: Vec<RankedCount>,
    pub settlement_candidates: Vec<RankedCount>,
    pub inventory_tokens: Vec<RankedCount>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExecutionFingerprint {
    pub primary_signer: String,
    pub primary_actor: String,
    pub primary_tx_to: String,
    pub median_gas_used: f64,
    pub median_unique_contracts: f64,
    pub median_economic_movements: f64,
    pub median_call_depth: f64,
    pub reverted_tx_pct: f64,
    pub unpriced_tx_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MevSignals {
    pub flash_loan_tx_pct: f64,
    pub cyclic_arbitrage_tx_pct: f64,
    pub cross_pool_convergence_tx_pct: f64,
    pub closed_value_flow_tx_pct: f64,
    pub arbitrage_intent_pct: f64,
    pub aggregated_swap_pct: f64,
    pub liquidation_intent_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IntentSequence {
    pub sequence: String,
    pub count: usize,
    pub example_tx_hashes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenContinuityAnalysis {
    pub consecutive_pairs: usize,
    pub inventory_carry_pct: f64,
    pub top_carry_tokens: Vec<RankedCount>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActivityEpisode {
    pub episode_id: u32,
    pub start_block: u64,
    pub end_block: u64,
    pub tx_count: usize,
    pub intents: Vec<String>,
    pub protocols: Vec<String>,
    pub tokens_in: Vec<String>,
    pub tokens_out: Vec<String>,
    pub flash_loan: bool,
    pub cyclic_arbitrage: bool,
    pub tx_hashes: Vec<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DataQualityNotes {
    pub rows_missing_date: usize,
    pub rows_missing_v4_fields: usize,
    pub analysis_caveats: Vec<String>,
}

const SCHEMA_VERSION: u32 = 1;

/// Build the cross-transaction intelligence report from classified rows.
#[must_use]
pub fn build_wallet_intel(meta: &ReportMeta, rows: &[WalletClassifyRowV4]) -> WalletIntelReport {
    let summary = build_summary(rows);
    let ordered = chronological_indices(rows);

    let observation = observation_window(rows, &ordered, &summary);
    let kpis = wallet_kpis(rows, &ordered, &summary);
    let temporal = temporal_analysis(rows, &ordered);
    let protocols = protocol_analysis(rows);
    let tokens = token_flow_analysis(rows);
    let execution = execution_fingerprint(rows);
    let mev_signals = mev_signals(rows);
    let intent_sequences = intent_sequences(rows, &ordered);
    let token_continuity = token_continuity_analysis(rows, &ordered);
    let episodes = activity_episodes(rows, &ordered);
    let exploit = exploit_signals(&meta.wallet, rows);
    let archetype_hypotheses = score_archetypes(
        &meta.wallet,
        &kpis,
        &mev_signals,
        &execution,
        &tokens,
        &protocols,
        &temporal,
        &exploit,
    );
    let data_quality = data_quality_notes(rows);

    WalletIntelReport {
        schema_version: SCHEMA_VERSION,
        wallet: meta.wallet.clone(),
        chain: meta.chain.clone(),
        generated: meta.generated.clone(),
        observation,
        kpis,
        archetype_hypotheses,
        temporal,
        protocols,
        tokens,
        execution,
        mev_signals,
        intent_sequences,
        token_continuity,
        episodes,
        data_quality,
    }
}

#[must_use]
pub fn render_intel_json(intel: &WalletIntelReport) -> String {
    serde_json::to_string_pretty(intel).unwrap_or_else(|_| "{}".to_string())
}

// ---------------------------------------------------------------------------
// Aggregation helpers
// ---------------------------------------------------------------------------

fn chronological_indices(rows: &[WalletClassifyRowV4]) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..rows.len()).collect();
    indices.sort_by(|&a, &b| {
        rows[a]
            .block_number
            .cmp(&rows[b].block_number)
            .then_with(|| tx_index_u32(&rows[a]).cmp(&tx_index_u32(&rows[b])))
    });
    indices
}

fn tx_index_u32(row: &WalletClassifyRowV4) -> u32 {
    row.tx_index.parse().unwrap_or(0)
}

fn observation_window(
    rows: &[WalletClassifyRowV4],
    ordered: &[usize],
    summary: &super::WalletReportSummary,
) -> ObservationWindow {
    let block_start = ordered.first().map(|&i| rows[i].block_number).unwrap_or(0);
    let block_end = ordered.last().map(|&i| rows[i].block_number).unwrap_or(0);
    let ts_start = ordered
        .first()
        .and_then(|&i| (rows[i].block_timestamp > 0).then_some(rows[i].block_timestamp));
    let ts_end = ordered
        .last()
        .and_then(|&i| (rows[i].block_timestamp > 0).then_some(rows[i].block_timestamp));
    let span_days = match (ts_start, ts_end) {
        (Some(a), Some(b)) if b >= a => Some((b - a) as f64 / 86_400.0),
        _ => None,
    };
    ObservationWindow {
        tx_count: rows.len(),
        period_start: summary.period_start.clone(),
        period_end: summary.period_end.clone(),
        block_start,
        block_end,
        span_blocks: block_end.saturating_sub(block_start),
        span_days,
    }
}

fn wallet_kpis(
    rows: &[WalletClassifyRowV4],
    ordered: &[usize],
    summary: &super::WalletReportSummary,
) -> WalletKpis {
    let total = rows.len().max(1);
    let classified_pct = (summary.classified_txs as f64 / total as f64) * 100.0;
    let flagged_pct = (summary.flagged_txs as f64 / total as f64) * 100.0;

    let mut actors = BTreeMap::<String, usize>::new();
    let mut signers = BTreeMap::<String, usize>::new();
    let mut actor_ne_signer = 0usize;
    let mut blocks_between = Vec::new();
    let mut txs_per_block: BTreeMap<u64, usize> = BTreeMap::new();
    let mut intents = BTreeMap::<String, usize>::new();
    let mut protocols = BTreeMap::<String, usize>::new();
    let mut tokens = BTreeMap::<String, usize>::new();

    for row in rows {
        if row.actor != "—" {
            *actors.entry(row.actor.clone()).or_default() += 1;
        }
        if row.signer != "—" {
            *signers.entry(row.signer.clone()).or_default() += 1;
        }
        if row.actor != "—" && row.signer != "—" && row.actor != row.signer {
            actor_ne_signer += 1;
        }
        *intents.entry(row.intent.clone()).or_default() += 1;
        for p in split_pipe(&row.protocols) {
            *protocols.entry(p.to_string()).or_default() += 1;
        }
        for t in split_pipe(&row.token_in_syms)
            .into_iter()
            .chain(split_pipe(&row.token_out_syms))
        {
            *tokens.entry(t.to_string()).or_default() += 1;
        }
        *txs_per_block.entry(row.block_number).or_default() += 1;
    }

    for pair in ordered.windows(2) {
        let prev = rows[pair[0]].block_number;
        let next = rows[pair[1]].block_number;
        if next > prev {
            blocks_between.push((next - prev) as f64);
        }
    }

    let one_tx_per_block = txs_per_block.values().filter(|&&c| c == 1).count();
    let one_tx_per_block_pct =
        (one_tx_per_block as f64 / txs_per_block.len().max(1) as f64) * 100.0;

    WalletKpis {
        classified_pct,
        flagged_pct,
        unique_intents: intents.len(),
        unique_protocols: protocols.len(),
        unique_tokens_touched: tokens.len(),
        unique_actors: actors.len(),
        unique_signers: signers.len(),
        actor_ne_signer_pct: (actor_ne_signer as f64 / total as f64) * 100.0,
        one_tx_per_block_pct,
        median_blocks_between_txs: median(&blocks_between),
        total_gas_usd: summary.gas_usd,
        total_net_usd: summary.net_usd,
    }
}

fn temporal_analysis(rows: &[WalletClassifyRowV4], ordered: &[usize]) -> TemporalAnalysis {
    let mut by_day: BTreeMap<String, DailyActivity> = BTreeMap::new();
    let mut weekday_counts: BTreeMap<u32, usize> = BTreeMap::new();

    for &i in ordered {
        let row = &rows[i];
        let date = if row.date.is_empty() {
            "unknown".to_string()
        } else {
            row.date.clone()
        };
        let entry = by_day.entry(date).or_insert_with(|| DailyActivity {
            date: row.date.clone(),
            tx_count: 0,
            top_intent: String::new(),
            flash_loan_txs: 0,
            arb_tagged_txs: 0,
        });
        entry.tx_count += 1;
        if row.has_flash_loan_motif == "true" {
            entry.flash_loan_txs += 1;
        }
        if row.behavioral_tags.contains("arbitrage") || row.has_cyclic_arbitrage == "true" {
            entry.arb_tagged_txs += 1;
        }
        if !row.date.is_empty() {
            if let Some(wd) = weekday_from_ymd(&row.date) {
                *weekday_counts.entry(wd).or_default() += 1;
            }
        }
    }

    for entry in by_day.values_mut() {
        entry.top_intent = top_intent_for_day(rows, &entry.date);
    }

    let mut txs_per_day: Vec<DailyActivity> = by_day.into_values().collect();
    txs_per_day.sort_by(|a, b| a.date.cmp(&b.date));

    let weekday_names = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let active_weekdays: Vec<(String, usize)> = weekday_counts
        .into_iter()
        .map(|(wd, count)| (weekday_names[wd as usize % 7].to_string(), count))
        .collect();

    TemporalAnalysis {
        txs_per_day,
        burst_clusters: detect_bursts(rows, ordered),
        active_weekdays,
    }
}

fn top_intent_for_day(rows: &[WalletClassifyRowV4], date: &str) -> String {
    let mut counts = BTreeMap::<String, usize>::new();
    for row in rows {
        if row.date == date {
            *counts.entry(row.intent.clone()).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(k, _)| k)
        .unwrap_or_default()
}

fn detect_bursts(rows: &[WalletClassifyRowV4], ordered: &[usize]) -> Vec<BurstCluster> {
    const MIN_TXS: usize = 3;
    const MAX_SPAN: u64 = 50;
    let mut bursts = Vec::new();
    let mut start = 0usize;
    while start < ordered.len() {
        let mut end = start;
        let start_block = rows[ordered[start]].block_number;
        while end + 1 < ordered.len() {
            let next_block = rows[ordered[end + 1]].block_number;
            if next_block.saturating_sub(start_block) <= MAX_SPAN {
                end += 1;
            } else {
                break;
            }
        }
        let count = end - start + 1;
        if count >= MIN_TXS {
            let end_block = rows[ordered[end]].block_number;
            let mut intent_counts = BTreeMap::<String, usize>::new();
            for &i in &ordered[start..=end] {
                *intent_counts.entry(rows[i].intent.clone()).or_default() += 1;
            }
            let dominant_intent = intent_counts
                .into_iter()
                .max_by_key(|(_, c)| *c)
                .map(|(k, _)| k)
                .unwrap_or_default();
            bursts.push(BurstCluster {
                start_block,
                end_block,
                tx_count: count,
                span_blocks: end_block.saturating_sub(start_block),
                dominant_intent,
            });
        }
        start = end + 1;
    }
    bursts
}

fn protocol_analysis(rows: &[WalletClassifyRowV4]) -> ProtocolAnalysis {
    let total = rows.len().max(1);
    let top_protocols = ranked_from_map(count_field(rows, |r| split_pipe(&r.protocols)), total);
    let top_routers = ranked_from_map(count_field(rows, |r| split_pipe(&r.routers)), total);
    let top_contracts = ranked_from_map(
        count_field(rows, |r| split_pipe(&r.contracts_called)),
        total,
    );
    let protocol_pairs = protocol_co_occurrence(rows);
    ProtocolAnalysis {
        top_protocols,
        top_routers,
        top_contracts_called: top_contracts,
        protocol_pairs,
    }
}

fn token_flow_analysis(rows: &[WalletClassifyRowV4]) -> TokenFlowAnalysis {
    let total = rows.len().max(1);
    let top_tokens_in = ranked_from_map(count_field(rows, |r| split_pipe(&r.token_in_syms)), total);
    let top_tokens_out =
        ranked_from_map(count_field(rows, |r| split_pipe(&r.token_out_syms)), total);
    let settlement_candidates = top_tokens_out.clone();
    let inventory_tokens = ranked_from_map(
        count_field(rows, |r| {
            split_pipe(&r.token_in_syms)
                .into_iter()
                .chain(split_pipe(&r.token_out_syms))
                .collect::<Vec<_>>()
        }),
        total,
    );
    TokenFlowAnalysis {
        top_tokens_in,
        top_tokens_out,
        settlement_candidates,
        inventory_tokens,
    }
}

fn execution_fingerprint(rows: &[WalletClassifyRowV4]) -> ExecutionFingerprint {
    let total = rows.len().max(1);
    let primary_signer = mode_field(rows, |r| r.signer.clone());
    let primary_actor = mode_field(rows, |r| r.actor.clone());
    let primary_tx_to = mode_field(rows, |r| r.tx_to.clone());
    let mut gas_used = Vec::new();
    let mut contracts = Vec::new();
    let mut movements = Vec::new();
    let mut depths = Vec::new();
    let mut reverted = 0usize;
    let mut unpriced = 0usize;
    for row in rows {
        if let Ok(v) = row.gas_used.parse::<f64>() {
            gas_used.push(v);
        }
        if let Ok(v) = row.unique_contracts_count.parse::<f64>() {
            contracts.push(v);
        }
        if let Ok(v) = row.economic_movements.parse::<f64>() {
            movements.push(v);
        }
        if let Ok(v) = row.max_call_depth.parse::<f64>() {
            depths.push(v);
        }
        if row.reverted {
            reverted += 1;
        }
        if !row.unpriced_assets.is_empty() {
            unpriced += 1;
        }
    }
    ExecutionFingerprint {
        primary_signer,
        primary_actor,
        primary_tx_to,
        median_gas_used: median(&gas_used),
        median_unique_contracts: median(&contracts),
        median_economic_movements: median(&movements),
        median_call_depth: median(&depths),
        reverted_tx_pct: (reverted as f64 / total as f64) * 100.0,
        unpriced_tx_pct: (unpriced as f64 / total as f64) * 100.0,
    }
}

fn mev_signals(rows: &[WalletClassifyRowV4]) -> MevSignals {
    let total = rows.len().max(1) as f64;
    let pct = |n: usize| (n as f64 / total) * 100.0;
    let is_true = |field: &str| field == "true";
    let mut flash = 0usize;
    let mut cyclic = 0usize;
    let mut cross_pool = 0usize;
    let mut closed = 0usize;
    let mut arb_intent = 0usize;
    let mut agg_swap = 0usize;
    let mut liq = 0usize;
    for row in rows {
        if is_true(&row.has_flash_loan_motif) {
            flash += 1;
        }
        if is_true(&row.has_cyclic_arbitrage) {
            cyclic += 1;
        }
        if is_true(&row.has_cross_pool_convergence) {
            cross_pool += 1;
        }
        if is_true(&row.has_closed_value_flow) {
            closed += 1;
        }
        if matches!(
            row.intent.as_str(),
            "Arbitrage"
                | "AtomicArbitrage"
                | "FlashFundedArbitrage"
                | "LiquidationArbitrage"
                | "MevBundle"
        ) {
            arb_intent += 1;
        }
        if row.intent == "AggregatedSwap" {
            agg_swap += 1;
        }
        if row.intent == "Liquidation" {
            liq += 1;
        }
    }
    MevSignals {
        flash_loan_tx_pct: pct(flash),
        cyclic_arbitrage_tx_pct: pct(cyclic),
        cross_pool_convergence_tx_pct: pct(cross_pool),
        closed_value_flow_tx_pct: pct(closed),
        arbitrage_intent_pct: pct(arb_intent),
        aggregated_swap_pct: pct(agg_swap),
        liquidation_intent_pct: pct(liq),
    }
}

fn intent_sequences(rows: &[WalletClassifyRowV4], ordered: &[usize]) -> Vec<IntentSequence> {
    if ordered.len() < 3 {
        return Vec::new();
    }
    let mut counts: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();
    for window in ordered.windows(3) {
        let seq = window
            .iter()
            .map(|&i| rows[i].intent.clone())
            .collect::<Vec<_>>()
            .join(" → ");
        let entry = counts.entry(seq).or_insert((0, Vec::new()));
        entry.0 += 1;
        if entry.1.len() < 3 {
            entry.1.push(rows[window[0]].hash.clone());
        }
    }
    let mut out: Vec<IntentSequence> = counts
        .into_iter()
        .map(|(sequence, (count, hashes))| IntentSequence {
            sequence,
            count,
            example_tx_hashes: hashes,
        })
        .collect();
    out.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.sequence.cmp(&b.sequence))
    });
    out.truncate(15);
    out
}

fn token_continuity_analysis(
    rows: &[WalletClassifyRowV4],
    ordered: &[usize],
) -> TokenContinuityAnalysis {
    if ordered.len() < 2 {
        return TokenContinuityAnalysis {
            consecutive_pairs: 0,
            inventory_carry_pct: 0.0,
            top_carry_tokens: Vec::new(),
        };
    }
    let mut carries = 0usize;
    let mut carry_tokens: BTreeMap<String, usize> = BTreeMap::new();
    for pair in ordered.windows(2) {
        let out_tokens: BTreeMap<String, ()> = token_set(rows, pair[0], true)
            .into_iter()
            .map(|t| (t, ()))
            .collect();
        let in_tokens = token_set(rows, pair[1], false);
        let mut matched = false;
        for t in in_tokens {
            if out_tokens.contains_key(&t) {
                matched = true;
                *carry_tokens.entry(t).or_default() += 1;
            }
        }
        if matched {
            carries += 1;
        }
    }
    let pairs = ordered.len() - 1;
    let top_carry_tokens = ranked_from_map(carry_tokens, pairs.max(1));
    TokenContinuityAnalysis {
        consecutive_pairs: pairs,
        inventory_carry_pct: (carries as f64 / pairs as f64) * 100.0,
        top_carry_tokens,
    }
}

fn token_set(rows: &[WalletClassifyRowV4], row_index: usize, outflow: bool) -> Vec<String> {
    let row = &rows[row_index];
    if outflow {
        split_pipe(&row.token_out_syms)
            .into_iter()
            .map(str::to_string)
            .collect()
    } else {
        split_pipe(&row.token_in_syms)
            .into_iter()
            .map(str::to_string)
            .collect()
    }
}

fn activity_episodes(rows: &[WalletClassifyRowV4], ordered: &[usize]) -> Vec<ActivityEpisode> {
    const MAX_GAP: u64 = 12;
    if ordered.is_empty() {
        return Vec::new();
    }
    let mut episodes = Vec::new();
    let mut group_start = 0usize;
    let mut episode_id = 1u32;
    for idx in 1..ordered.len() {
        let prev_block = rows[ordered[idx - 1]].block_number;
        let curr_block = rows[ordered[idx]].block_number;
        if curr_block.saturating_sub(prev_block) > MAX_GAP {
            episodes.push(build_episode(episode_id, rows, &ordered[group_start..idx]));
            episode_id += 1;
            group_start = idx;
        }
    }
    episodes.push(build_episode(episode_id, rows, &ordered[group_start..]));
    episodes
}

fn build_episode(id: u32, rows: &[WalletClassifyRowV4], indices: &[usize]) -> ActivityEpisode {
    let mut intents = BTreeMap::<String, usize>::new();
    let mut protocols = BTreeMap::<String, usize>::new();
    let mut tokens_in = BTreeMap::<String, usize>::new();
    let mut tokens_out = BTreeMap::<String, usize>::new();
    let mut flash = false;
    let mut cyclic = false;
    let mut hashes = Vec::new();
    let start_block = rows[indices[0]].block_number;
    let end_block = rows[*indices.last().unwrap()].block_number;

    for &i in indices {
        let row = &rows[i];
        *intents.entry(row_category(row)).or_default() += 1;
        for p in split_pipe(&row.protocols) {
            *protocols.entry(p.to_string()).or_default() += 1;
        }
        for t in split_pipe(&row.token_in_syms) {
            *tokens_in.entry(t.to_string()).or_default() += 1;
        }
        for t in split_pipe(&row.token_out_syms) {
            *tokens_out.entry(t.to_string()).or_default() += 1;
        }
        flash |= row.has_flash_loan_motif == "true";
        cyclic |= row.has_cyclic_arbitrage == "true";
        hashes.push(row.hash.clone());
    }

    let intent_list = top_n_keys(&intents, 5);
    let top_intent = intents
        .iter()
        .max_by_key(|(_, c)| *c)
        .map(|(k, _)| k.as_str())
        .unwrap_or("?");
    let top_protocol = protocols
        .iter()
        .max_by_key(|(_, c)| *c)
        .map(|(k, _)| k.as_str())
        .unwrap_or("?");
    let summary = format!(
        "{top_intent} ×{} via {top_protocol}{}",
        indices.len(),
        if flash { " +flash" } else { "" }
    );

    ActivityEpisode {
        episode_id: id,
        start_block,
        end_block,
        tx_count: indices.len(),
        intents: intent_list,
        protocols: top_n_keys(&protocols, 5),
        tokens_in: top_n_keys(&tokens_in, 5),
        tokens_out: top_n_keys(&tokens_out, 5),
        flash_loan: flash,
        cyclic_arbitrage: cyclic,
        tx_hashes: hashes,
        summary,
    }
}

fn row_category(row: &WalletClassifyRowV4) -> String {
    if row.intent_label.is_empty() {
        row.intent.clone()
    } else {
        row.intent_label.clone()
    }
}

fn score_archetypes(
    wallet: &str,
    kpis: &WalletKpis,
    mev: &MevSignals,
    exec: &ExecutionFingerprint,
    tokens: &TokenFlowAnalysis,
    protocols: &ProtocolAnalysis,
    temporal: &TemporalAnalysis,
    exploit: &ExploitSignals,
) -> Vec<ArchetypeHypothesis> {
    let mut hypotheses = vec![
        score_exploiter(wallet, kpis, mev, exec, tokens, exploit),
        score_mev_searcher(kpis, mev, exec, protocols, temporal),
        score_aggregator_router(kpis, mev, exec, protocols),
        score_retail_trader(kpis, mev, exec),
        score_liquidator(mev, exec),
        score_treasury(kpis, mev),
    ];
    hypotheses.sort_by(|a, b| b.confidence_pct.cmp(&a.confidence_pct));
    hypotheses
}

fn score_mev_searcher(
    kpis: &WalletKpis,
    mev: &MevSignals,
    exec: &ExecutionFingerprint,
    protocols: &ProtocolAnalysis,
    temporal: &TemporalAnalysis,
) -> ArchetypeHypothesis {
    let mut score = 0u8;
    let mut support = Vec::new();
    let mut contra = Vec::new();

    if kpis.actor_ne_signer_pct > 50.0 {
        score += 25;
        support.push(format!(
            "{:.1}% txs have actor ≠ signer (controller/executor pattern)",
            kpis.actor_ne_signer_pct
        ));
    }
    if kpis.one_tx_per_block_pct > 70.0 {
        score += 20;
        support.push(format!(
            "{:.1}% of active blocks have exactly one tx (bot cadence)",
            kpis.one_tx_per_block_pct
        ));
    }
    if mev.flash_loan_tx_pct > 5.0 {
        score += 15;
        support.push(format!(
            "{:.1}% flash-loan motif txs",
            mev.flash_loan_tx_pct
        ));
    }
    if mev.cyclic_arbitrage_tx_pct > 3.0 || mev.closed_value_flow_tx_pct > 3.0 {
        score += 15;
        support.push("structural arb motifs (cyclic/closed flow) present".to_string());
    }
    if mev.aggregated_swap_pct > 40.0 {
        score += 10;
        support.push(format!(
            "{:.1}% AggregatedSwap intents (searcher routing)",
            mev.aggregated_swap_pct
        ));
    }
    if protocols.top_protocols.len() >= 4 {
        score += 10;
        support.push(format!(
            "{} distinct protocols touched (cross-venue activity)",
            protocols.top_protocols.len()
        ));
    }
    if !temporal.burst_clusters.is_empty() {
        score += 5;
        support.push(format!(
            "{} burst clusters (≥3 txs / 50 blocks)",
            temporal.burst_clusters.len()
        ));
    }
    if mev.arbitrage_intent_pct < 5.0 && mev.aggregated_swap_pct < 20.0 {
        contra.push("low arbitrage / aggregated-swap intent rate".to_string());
    }
    if exec.primary_tx_to.is_empty() {
        contra.push("no dominant entry contract (tx_to)".to_string());
    }

    ArchetypeHypothesis {
        archetype: "MEV Searcher / automated arbitrage".to_string(),
        confidence_pct: score.min(95),
        supporting_evidence: support,
        contradicting_evidence: contra,
    }
}

fn score_aggregator_router(
    kpis: &WalletKpis,
    mev: &MevSignals,
    exec: &ExecutionFingerprint,
    protocols: &ProtocolAnalysis,
) -> ArchetypeHypothesis {
    let mut score = 0u8;
    let mut support = Vec::new();
    let mut contra = Vec::new();
    if mev.aggregated_swap_pct > 50.0 {
        score += 35;
        support.push(format!(
            "{:.1}% AggregatedSwap intents",
            mev.aggregated_swap_pct
        ));
    }
    if protocols.top_routers.len() >= 2 {
        score += 20;
        support.push(format!(
            "{} distinct routers used",
            protocols.top_routers.len()
        ));
    }
    if kpis.unique_protocols >= 5 {
        score += 15;
        support.push(format!(
            "{} protocols (multi-venue routing)",
            kpis.unique_protocols
        ));
    }
    if exec.median_unique_contracts >= 8.0 {
        score += 10;
        support.push(format!(
            "median {:.0} unique contracts/tx (complex routing)",
            exec.median_unique_contracts
        ));
    }
    if mev.flash_loan_tx_pct > 20.0 {
        contra.push(
            "high flash-loan rate suggests capital-efficient arb over simple routing".to_string(),
        );
    }
    ArchetypeHypothesis {
        archetype: "Aggregator-routed swapper / routing bot".to_string(),
        confidence_pct: score.min(90),
        supporting_evidence: support,
        contradicting_evidence: contra,
    }
}

fn score_retail_trader(
    kpis: &WalletKpis,
    mev: &MevSignals,
    exec: &ExecutionFingerprint,
) -> ArchetypeHypothesis {
    let mut score = 0u8;
    let mut support = Vec::new();
    let mut contra = Vec::new();
    if kpis.actor_ne_signer_pct < 10.0 {
        score += 25;
        support.push("actor usually equals signer (EOA-direct)".to_string());
    }
    if kpis.one_tx_per_block_pct < 40.0 {
        score += 15;
        support.push("irregular block cadence (human-like)".to_string());
    }
    if mev.flash_loan_tx_pct < 1.0 && mev.cyclic_arbitrage_tx_pct < 1.0 {
        score += 20;
        support.push("no MEV structural motifs".to_string());
    }
    if exec.median_unique_contracts < 5.0 {
        score += 10;
        support.push("simpler contract touch sets per tx".to_string());
    }
    if kpis.median_blocks_between_txs < 5.0 {
        contra.push("very high frequency — atypical retail".to_string());
    }
    ArchetypeHypothesis {
        archetype: "Retail / discretionary trader".to_string(),
        confidence_pct: score.min(80),
        supporting_evidence: support,
        contradicting_evidence: contra,
    }
}

fn score_liquidator(mev: &MevSignals, exec: &ExecutionFingerprint) -> ArchetypeHypothesis {
    let mut score = 0u8;
    let mut support = Vec::new();
    if mev.liquidation_intent_pct > 10.0 {
        score += 40;
        support.push(format!(
            "{:.1}% Liquidation intents",
            mev.liquidation_intent_pct
        ));
    }
    if mev.flash_loan_tx_pct > 10.0 && mev.liquidation_intent_pct > 5.0 {
        score += 20;
        support.push("flash loans co-occur with liquidation class".to_string());
    }
    if exec.median_call_depth > 6.0 {
        score += 10;
        support.push("deep call stacks (protocol callbacks)".to_string());
    }
    ArchetypeHypothesis {
        archetype: "Liquidation searcher".to_string(),
        confidence_pct: score.min(85),
        supporting_evidence: support,
        contradicting_evidence: Vec::new(),
    }
}

fn score_treasury(kpis: &WalletKpis, mev: &MevSignals) -> ArchetypeHypothesis {
    let mut score = 0u8;
    let mut support = Vec::new();
    if kpis.median_blocks_between_txs > 500.0 {
        score += 25;
        support.push("sparse activity (low-frequency ops)".to_string());
    }
    if mev.aggregated_swap_pct < 10.0 && mev.arbitrage_intent_pct < 5.0 {
        score += 15;
        support.push("minimal swap/arb intents".to_string());
    }
    ArchetypeHypothesis {
        archetype: "Treasury / operational wallet".to_string(),
        confidence_pct: score.min(70),
        supporting_evidence: support,
        contradicting_evidence: Vec::new(),
    }
}

/// Structural signals that distinguish exploit-proceeds / drainer / funds-movement
/// wallets from ordinary traders. Computed from per-row counterparties and ETH values.
#[derive(Debug, Clone, Default)]
struct ExploitSignals {
    /// Number of outbound native-ETH transfers ≥ 100 ETH.
    large_eth_transfers: usize,
    /// Largest single native-ETH transfer (in ETH).
    max_eth_transfer: f64,
    /// Total native ETH moved out (in ETH).
    total_eth_out: f64,
    /// Outbound transfers that are an exact whole number of ETH ≥ 1 (round-number hops).
    round_eth_transfers: usize,
    /// Distinct counterparties (tx_to) excluding self.
    unique_counterparties: usize,
    /// Distinct counterparties that are publicly flagged.
    distinct_flagged_counterparties: usize,
    /// Txs whose counterparty is publicly flagged.
    flagged_counterparty_txs: usize,
    /// Share of txs that settle out to native ETH (0..=100).
    eth_out_share: f64,
    /// EIP-7702-style delegated-EOA hint: signer == wallet but actor differs.
    delegated_eoa: bool,
    /// Txs whose counterparty is known execution infrastructure (a block builder /
    /// coinbase recipient). These are block-inclusion payments, not value
    /// distribution, and are excluded from the economic counterparty fan-out.
    infra_counterparty_txs: usize,
}

const WEI_PER_ETH: f64 = 1e18;

fn exploit_signals(wallet: &str, rows: &[WalletClassifyRowV4]) -> ExploitSignals {
    let self_addr = wallet.trim().to_ascii_lowercase();
    let mut s = ExploitSignals::default();
    let mut counterparties: BTreeMap<String, usize> = BTreeMap::new();
    let mut flagged_cps: BTreeMap<String, usize> = BTreeMap::new();
    let mut eth_out_txs = 0usize;
    let total = rows.len().max(1) as f64;

    for r in rows {
        // Native ETH value moved (tx_value_wei is a decimal wei string).
        if let Ok(wei) = r.tx_value_wei.trim().parse::<u128>() {
            if wei > 0 {
                let eth = wei as f64 / WEI_PER_ETH;
                s.total_eth_out += eth;
                if eth > s.max_eth_transfer {
                    s.max_eth_transfer = eth;
                }
                if eth >= 100.0 {
                    s.large_eth_transfers += 1;
                }
                // Exact whole-ETH amount ≥ 1 (round-number consolidation hops).
                if eth >= 1.0 && wei % (WEI_PER_ETH as u128) == 0 {
                    s.round_eth_transfers += 1;
                }
            }
        }
        // Counterparty (tx_to), excluding self / empty placeholders.
        let to = r.tx_to.trim().to_ascii_lowercase();
        if !to.is_empty() && to != "—" && to != self_addr {
            // Known execution infrastructure (block builders / coinbase recipients):
            // ETH here is a block-inclusion payment, not value distribution. Keep it
            // out of the economic counterparty/cluster fan-out and count separately.
            if infra::is_infrastructure_address(&to) {
                s.infra_counterparty_txs += 1;
            } else {
                *counterparties.entry(to.clone()).or_default() += 1;
                if let Some(tag) = flagged::flagged_label(&to) {
                    let _ = tag;
                    *flagged_cps.entry(to).or_default() += 1;
                    s.flagged_counterparty_txs += 1;
                }
            }
        }
        if r.token_out.eq_ignore_ascii_case("ETH") {
            eth_out_txs += 1;
        }
        if !r.intent_actor_matches_signer && r.signer.trim().eq_ignore_ascii_case(&self_addr) {
            s.delegated_eoa = true;
        }
    }

    s.unique_counterparties = counterparties.len();
    s.distinct_flagged_counterparties = flagged_cps.len();
    s.eth_out_share = (eth_out_txs as f64 / total) * 100.0;
    s
}

/// Score the "Exploit / Funds Movement (flagged)" archetype.
///
/// Two evidence channels: (1) public attribution — the wallet itself or its
/// counterparties are flagged — which yields high confidence; and (2) structural —
/// large round-number ETH fan-out, ETH-only settlement, EOA-direct control — which
/// yields a moderate, registry-independent score so the class generalizes to
/// un-labelled drainers.
fn score_exploiter(
    wallet: &str,
    kpis: &WalletKpis,
    mev: &MevSignals,
    _exec: &ExecutionFingerprint,
    _tokens: &TokenFlowAnalysis,
    sig: &ExploitSignals,
) -> ArchetypeHypothesis {
    let mut score = 0u8;
    let mut support = Vec::new();
    let mut contra = Vec::new();

    // (1) Public attribution.
    let flagged_self = flagged::flagged_label(wallet);
    if let Some(tag) = flagged_self {
        score = score.saturating_add(70);
        support.push(format!(
            "publicly flagged: {} ({}; via {})",
            tag.label,
            tag.category.as_str(),
            tag.source
        ));
    }
    if sig.distinct_flagged_counterparties > 0 {
        score = score.saturating_add(20);
        support.push(format!(
            "transacts with {} flagged sibling address(es) across {} txs",
            sig.distinct_flagged_counterparties, sig.flagged_counterparty_txs
        ));
    }

    // (2) Structural funds-movement fingerprint.
    if sig.large_eth_transfers > 0 {
        score = score.saturating_add(15);
        support.push(format!(
            "{} outbound transfer(s) ≥ 100 ETH (max {:.0} ETH; {:.0} ETH total moved)",
            sig.large_eth_transfers, sig.max_eth_transfer, sig.total_eth_out
        ));
    }
    if sig.round_eth_transfers >= 3 {
        score = score.saturating_add(10);
        support.push(format!(
            "{} round-number whole-ETH hops (consolidation/dispersion pattern)",
            sig.round_eth_transfers
        ));
    }
    if sig.eth_out_share > 80.0 && kpis.actor_ne_signer_pct < 10.0 {
        score = score.saturating_add(10);
        support.push(format!(
            "{:.0}% native-ETH settlement, EOA-direct — pure value movement, not trading",
            sig.eth_out_share
        ));
    }
    if sig.delegated_eoa {
        score = score.saturating_add(5);
        support.push("EIP-7702 delegated EOA (smart-account execution)".to_string());
    }

    // Contradictions: genuine trading / DeFi structure argues against a pure drainer.
    if mev.aggregated_swap_pct > 20.0 || mev.cyclic_arbitrage_tx_pct > 1.0 {
        contra.push("non-trivial swap/arb structure (more trader than drainer)".to_string());
    }
    if flagged_self.is_none()
        && sig.distinct_flagged_counterparties == 0
        && sig.large_eth_transfers == 0
    {
        contra.push("no public flag and no large ETH movement".to_string());
    }
    if sig.infra_counterparty_txs > 0 {
        contra.push(format!(
            "{} tx(s) pay a known block builder (coinbase/block-inclusion payment, not value distribution)",
            sig.infra_counterparty_txs
        ));
    }

    ArchetypeHypothesis {
        archetype: "Exploit / Funds Movement (flagged)".to_string(),
        confidence_pct: score.min(98),
        supporting_evidence: support,
        contradicting_evidence: contra,
    }
}

fn data_quality_notes(rows: &[WalletClassifyRowV4]) -> DataQualityNotes {
    let missing_date = rows.iter().filter(|r| r.date.is_empty()).count();
    let missing_v4 = rows
        .iter()
        .filter(|r| r.protocols.is_empty() && r.behavioral_tags.is_empty())
        .count();
    let mut caveats = vec![
        "Per-tx `net_usd` / `received_usd` are transaction-local quotes, not wallet-level profit.".to_string(),
        "Cross-tx strategy inference is heuristic — episodes and continuity are proximity-based, not causal.".to_string(),
    ];
    if missing_date > 0 {
        caveats.push(format!(
            "{missing_date} rows missing resolved dates (block timestamps unavailable)."
        ));
    }
    if missing_v4 > rows.len() / 2 {
        caveats.push(format!(
            "{missing_v4} rows appear to lack v4 intel columns — re-run with `fetch_wallet --report` on current binary."
        ));
    }
    DataQualityNotes {
        rows_missing_date: missing_date,
        rows_missing_v4_fields: missing_v4,
        analysis_caveats: caveats,
    }
}

// ---------------------------------------------------------------------------
// Small utilities
// ---------------------------------------------------------------------------

fn split_pipe(value: &str) -> Vec<&str> {
    if value.is_empty() {
        Vec::new()
    } else {
        value.split('|').filter(|s| !s.is_empty()).collect()
    }
}

fn count_field<'a, I>(
    rows: &'a [WalletClassifyRowV4],
    f: impl Fn(&'a WalletClassifyRowV4) -> I,
) -> BTreeMap<String, usize>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut counts = BTreeMap::new();
    for row in rows {
        for item in f(row) {
            *counts.entry(item.to_string()).or_default() += 1;
        }
    }
    counts
}

fn ranked_from_map(counts: BTreeMap<String, usize>, total: usize) -> Vec<RankedCount> {
    let mut items: Vec<_> = counts.into_iter().collect();
    items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    items
        .into_iter()
        .take(20)
        .map(|(label, count)| RankedCount {
            pct: (count as f64 / total as f64) * 100.0,
            label,
            count,
        })
        .collect()
}

fn protocol_co_occurrence(rows: &[WalletClassifyRowV4]) -> Vec<ProtocolPair> {
    let mut pair_counts = BTreeMap::<(String, String), usize>::new();
    for row in rows {
        let mut protos: Vec<String> = split_pipe(&row.protocols)
            .into_iter()
            .map(str::to_string)
            .collect();
        protos.sort();
        protos.dedup();
        for i in 0..protos.len() {
            for j in (i + 1)..protos.len() {
                *pair_counts
                    .entry((protos[i].clone(), protos[j].clone()))
                    .or_default() += 1;
            }
        }
    }
    let mut pairs: Vec<ProtocolPair> = pair_counts
        .into_iter()
        .map(|((a, b), co_occurrence_count)| ProtocolPair {
            a,
            b,
            co_occurrence_count,
        })
        .collect();
    pairs.sort_by(|a, b| b.co_occurrence_count.cmp(&a.co_occurrence_count));
    pairs.truncate(15);
    pairs
}

fn mode_field(rows: &[WalletClassifyRowV4], f: impl Fn(&WalletClassifyRowV4) -> String) -> String {
    let mut counts = BTreeMap::<String, usize>::new();
    for row in rows {
        let v = f(row);
        if !v.is_empty() && v != "—" {
            *counts.entry(v).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(k, _)| k)
        .unwrap_or_default()
}

fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = v.len() / 2;
    if v.len() % 2 == 0 {
        (v[mid - 1] + v[mid]) / 2.0
    } else {
        v[mid]
    }
}

fn top_n_keys(map: &BTreeMap<String, usize>, n: usize) -> Vec<String> {
    let mut items: Vec<_> = map.iter().collect();
    items.sort_by(|a, b| b.1.cmp(a.1));
    items.into_iter().take(n).map(|(k, _)| k.clone()).collect()
}

fn weekday_from_ymd(date: &str) -> Option<u32> {
    let mut parts = date.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    Some(weekday_civil(y, m, d))
}

fn weekday_civil(y: i32, m: u32, d: u32) -> u32 {
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    let k = y % 100;
    let j = y / 100;
    let h = (d as i32 + (13 * (m as i32 + 1)) / 5 + k + k / 4 + j / 4 - 2 * j) % 7;
    ((h + 6) % 7) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use paralens::presentation::economic::DisplayMoney;

    fn sample_row(intent: &str, block: u64, idx: u32) -> WalletClassifyRowV4 {
        WalletClassifyRowV4 {
            schema_version: 4,
            hash: format!("0x{block:064x}"),
            intent: intent.to_string(),
            intent_label: intent.to_string(),
            intent_status: "Proven".to_string(),
            intent_confidence: "High".to_string(),
            signer: "0xsigner".to_string(),
            actor: "0xactor".to_string(),
            block_number: block,
            block_timestamp: 1_700_000_000 + block,
            date: "2023-11-14".to_string(),
            reverted: false,
            token_in: String::new(),
            token_out: String::new(),
            fee_usd: DisplayMoney::zero(),
            received_usd: DisplayMoney::zero(),
            net_tx_usd: DisplayMoney::zero(),
            priced: "2/2".to_string(),
            flags: vec![],
            motifs: String::new(),
            fragments: String::new(),
            gas_native: String::new(),
            etherscan_url: String::new(),
            unpriced_assets: Vec::new(),
            warnings: Vec::new(),
            refusals: Vec::new(),
            legacy_pnl_usd: None,
            protocols: "Uniswap".to_string(),
            routers: "0xrouter".to_string(),
            contracts_called: String::new(),
            semantic_scopes: String::new(),
            token_in_syms: "WETH".to_string(),
            token_in_amts: "1".to_string(),
            token_in_addrs: String::new(),
            token_out_syms: "USDC".to_string(),
            token_out_amts: "1000".to_string(),
            token_out_addrs: String::new(),
            unique_tokens_count: "2".to_string(),
            unique_contracts_count: "10".to_string(),
            frame_count: "20".to_string(),
            max_call_depth: "5".to_string(),
            economic_movements: "8".to_string(),
            tvfg_edges: String::new(),
            registry_coverage_pct: String::new(),
            unknown_contracts: String::new(),
            registry_snapshot_id: String::new(),
            flash_loan_provider: String::new(),
            bridge_contract: String::new(),
            gas_used: "150000".to_string(),
            priority_fee_per_gas: String::new(),
            has_flash_loan_motif: "false".to_string(),
            has_cyclic_arbitrage: "false".to_string(),
            has_cross_pool_convergence: "false".to_string(),
            has_closed_value_flow: "false".to_string(),
            asset_relations: String::new(),
            contracts_created: String::new(),
            internal_eth_transfer_count: String::new(),
            non_economic_movements: String::new(),
            tvfg_nodes: String::new(),
            protocol_fees_native: String::new(),
            flash_loan_fees_native: String::new(),
            structural_motifs_without_registry: String::new(),
            registry_conflicts_count: String::new(),
            nft_assets: String::new(),
            v4_pools: String::new(),
            structural_proof: String::new(),
            secondary_motif_ids: String::new(),
            fragment_details: String::new(),
            wallet_address: "0xwallet".to_string(),
            tx_index: idx.to_string(),
            tx_selector: String::new(),
            tx_to: "0xbot".to_string(),
            tx_value_wei: String::new(),
            execution_outcome: "Success".to_string(),
            intent_actor_matches_signer: false,
            matched_rule: String::new(),
            motif_details: String::new(),
            behavioral_tags: "swap".to_string(),
            primary_motif_ids: String::new(),
            net_usd_before_gas: DisplayMoney::zero(),
            structural_profit_usd: DisplayMoney::zero(),
            structural_profit_native: String::new(),
            realized_pnl_native: String::new(),
            realized_pnl_usd: DisplayMoney::zero(),
            realized_pnl_basis: String::new(),
            price_snapshot_id: String::new(),
            review_reasons: String::new(),
        }
    }

    #[test]
    fn builds_intel_with_episodes_and_sequences() {
        let rows = vec![
            sample_row("Swap", 100, 0),
            sample_row("Swap", 101, 1),
            sample_row("AggregatedSwap", 102, 2),
            sample_row("Swap", 200, 3),
        ];
        let meta = ReportMeta {
            wallet: "0xwallet".to_string(),
            chain: "Ethereum".to_string(),
            generated: "2026-06-15".to_string(),
        };
        let intel = build_wallet_intel(&meta, &rows);
        assert_eq!(intel.observation.tx_count, 4);
        assert!(!intel.episodes.is_empty());
        assert!(!intel.intent_sequences.is_empty());
        assert!(!intel.archetype_hypotheses.is_empty());
    }

    #[test]
    fn renders_intel_json() {
        let rows = vec![sample_row("AggregatedSwap", 1, 0)];
        let meta = ReportMeta {
            wallet: "0xabc".to_string(),
            chain: "Ethereum".to_string(),
            generated: "2026-06-15".to_string(),
        };
        let intel = build_wallet_intel(&meta, &rows);
        let json = render_intel_json(&intel);
        assert!(json.contains("archetype_hypotheses"));
    }
}
