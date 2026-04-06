//! Run the semantic engine on benchmark CSV tx hashes (label-free discovery).
//!
//! Reads CSVs with columns: tx_hash, chain, protocol_hint, notes.
//! For each tx_hash: fetches (or replays from JSON), runs run_with_semantic, records
//! inferred strategy and narrative. Does not use Dune/Flipside labels for classification.
//!
//! Usage (fetch from HyperSync; requires ENVIO_API_TOKEN):
//!   cargo run --bin tx_benchmark_runner -- --input tests/fixtures/semantic_benchmarks/flashloan_sample.csv
//!   cargo run --bin tx_benchmark_runner -- --input flashloan_sample.csv --report csv
//!
//! Usage (replay from existing JSON fixture; no network):
//!   cargo run --bin tx_benchmark_runner -- --input flashloan_sample.csv --replay tests/fixtures/replay/txs.json
//!
//! Optional manifest (per-tx expected strategy overrides):
//!   cargo run --bin tx_benchmark_runner -- --input flashloan_sample.csv --manifest tests/fixtures/semantic_benchmarks/manifests/expected_strategy.json

use hypersync_client::Client;
use paralens::{
    ingest, query::transaction_by_hash_query, run_with_semantic, ExecutionOutcome, FundingStrategy,
    SemanticClassification, TopologyKind,
};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";

/// Compact narrative shape label (replaces removed `CoreStrategy` debug in CSV output).
fn narrative_shape_label(semantic: &SemanticClassification) -> String {
    let en = &semantic.economic_narrative;
    if en.liquidation_shaped {
        "Liquidation".to_string()
    } else if !en.profit.is_empty() {
        "Arbitrage".to_string()
    } else if !en.route.is_empty() {
        "Swap".to_string()
    } else {
        match semantic.structural_profile.topology {
            TopologyKind::SingleExchange | TopologyKind::MultiExchange => "Swap".to_string(),
            TopologyKind::PureTransfer | TopologyKind::MultiTransfer => "TransferOnly".to_string(),
            TopologyKind::RoundTrip | TopologyKind::Complex => "MultiHopTrade".to_string(),
        }
    }
}

/// One row from the benchmark CSV (minimal schema). chain/protocol_hint/notes are for debugging only.
#[allow(dead_code)]
#[derive(Debug, Clone)]
struct BenchmarkRow {
    tx_hash: String,
    chain: Option<String>,
    protocol_hint: Option<String>,
    notes: Option<String>,
}

/// Normalize hash to 0x-prefixed lowercase for lookup.
fn normalize_hash(h: &str) -> String {
    let h = h.trim().trim_start_matches("0x");
    if h.len() >= 64 {
        format!("0x{}", h.to_lowercase())
    } else {
        format!("0x{}", h)
    }
}

fn load_benchmark_csv(path: &Path) -> Vec<BenchmarkRow> {
    let mut rdr = match csv::Reader::from_path(path) {
        Ok(r) => r,
        Err(_) => return vec![],
    };
    let mut rows = Vec::new();
    for result in rdr.deserialize() {
        let record: HashMap<String, String> = match result {
            Ok(r) => r,
            Err(_) => continue,
        };
        let tx_hash = record
            .get("tx_hash")
            .map(|s| normalize_hash(s))
            .filter(|s| s.len() >= 66);
        let tx_hash = match tx_hash {
            Some(h) => h,
            None => continue,
        };
        rows.push(BenchmarkRow {
            tx_hash,
            chain: record.get("chain").filter(|s| !s.is_empty()).cloned(),
            protocol_hint: record
                .get("protocol_hint")
                .filter(|s| !s.is_empty())
                .cloned(),
            notes: record.get("notes").filter(|s| !s.is_empty()).cloned(),
        });
    }
    rows
}

/// Expected strategy from manifest (optional fields).
#[derive(Debug, Clone, serde::Deserialize)]
struct ExpectedStrategy {
    #[serde(rename = "semantic_strategy")]
    pub semantic_strategy: Option<String>,
    #[serde(rename = "core_strategy")]
    pub core_strategy: Option<String>,
    #[serde(rename = "funding")]
    pub funding: Option<String>,
}

fn load_manifest(path: &Path) -> HashMap<String, ExpectedStrategy> {
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return HashMap::new(),
    };
    let map: HashMap<String, ExpectedStrategy> = match serde_json::from_str(&content) {
        Ok(m) => m,
        Err(_) => return HashMap::new(),
    };
    map.into_iter()
        .map(|(k, v)| (normalize_hash(&k), v))
        .collect()
}

#[derive(Debug, Clone)]
struct BenchmarkResult {
    tx_hash: String,
    expected_semantic: Option<String>,
    expected_core: Option<String>,
    expected_funding: Option<String>,
    outcome: String,
    transfer_count: usize,
    primitive_kinds: Vec<String>,
    semantic_strategy: Option<String>,
    core_strategy: String,
    funding: String,
    conservation_warnings: usize,
    status: String,
    error: Option<String>,
    activation_strength: Option<i32>,
    runner_up: Option<String>,
    runner_up_strength: Option<i32>,
    margin: Option<i32>,
    activated_count: usize,
    composite: bool,
    decision_confidence: String,
    decision_ambiguous: bool,
    ambiguity_reasons: String,
}

fn run_one(
    raw: &paralens::engine::RawTransaction,
    expected_semantic: Option<&str>,
    expected_core: Option<&str>,
    expected_funding: Option<&str>,
) -> BenchmarkResult {
    let hash_hex = format!("0x{}", hex::encode(raw.hash.0));
    let (outcome, _gas, _movements, transfers, flow, primitives, semantic, _) =
        run_with_semantic(raw.clone(), None);

    let outcome_str = match outcome {
        ExecutionOutcome::Success { .. } => "Success",
        ExecutionOutcome::Reverted { .. } => "Reverted",
    };
    let primitive_kinds: Vec<String> = primitives.iter().map(|p| format!("{:?}", p.kind)).collect();
    let semantic_strategy = semantic.semantic_strategy.map(|s| format!("{:?}", s));
    let core_strategy = narrative_shape_label(&semantic);
    let funding = match &semantic.economic_narrative.strategy.funding_strategy {
        FundingStrategy::None => "None",
        FundingStrategy::FlashLoan { .. } => "FlashLoan",
        FundingStrategy::PreFunded => "PreFunded",
        FundingStrategy::Mixed => "Mixed",
    }
    .to_string();
    let conservation_warnings = flow.conservation_warnings.len();

    let sr = &semantic.strategy_result;
    let activation_strength = sr.primary.as_ref().map(|a| a.activation_strength);
    let mut sorted_activated: Vec<_> = sr.activated.iter().collect();
    sorted_activated.sort_by(|a, b| b.activation_strength.cmp(&a.activation_strength));
    let runner_up = sorted_activated.get(1).map(|a| format!("{:?}", a.strategy));
    let runner_up_strength = sorted_activated.get(1).map(|a| a.activation_strength);
    let margin = match (activation_strength, runner_up_strength) {
        (Some(p), Some(r)) => Some(p - r),
        _ => None,
    };
    let activated_count = sr.activated.len();
    let composite = sr.composite;
    let decision_confidence = format!("{:?}", sr.confidence);
    let decision_ambiguous = sr.ambiguous;
    let ambiguity_reasons = sr.ambiguity_reasons.join(";");

    let status = match (expected_semantic, expected_core, expected_funding) {
        (None, None, None) => "OK",
        _ => {
            let sem_ok = expected_semantic
                .map(|e| semantic_strategy.as_deref().unwrap_or("") == e)
                .unwrap_or(true);
            let core_ok = expected_core.map(|e| core_strategy == e).unwrap_or(true);
            let fund_ok = expected_funding.map(|e| funding == e).unwrap_or(true);
            if sem_ok && core_ok && fund_ok {
                "OK"
            } else {
                "MISMATCH"
            }
        }
    };

    BenchmarkResult {
        tx_hash: hash_hex,
        expected_semantic: expected_semantic.map(String::from),
        expected_core: expected_core.map(String::from),
        expected_funding: expected_funding.map(String::from),
        outcome: outcome_str.to_string(),
        transfer_count: transfers.len(),
        primitive_kinds,
        semantic_strategy,
        core_strategy,
        funding,
        conservation_warnings,
        status: status.to_string(),
        error: None,
        activation_strength,
        runner_up,
        runner_up_strength,
        margin,
        activated_count,
        composite,
        decision_confidence,
        decision_ambiguous,
        ambiguity_reasons,
    }
}

fn error_result(
    tx_hash: String,
    expected_semantic: Option<String>,
    expected_core: Option<String>,
    expected_funding: Option<String>,
    error: String,
) -> BenchmarkResult {
    BenchmarkResult {
        tx_hash,
        expected_semantic,
        expected_core,
        expected_funding,
        outcome: "?".to_string(),
        transfer_count: 0,
        primitive_kinds: vec![],
        semantic_strategy: None,
        core_strategy: "?".to_string(),
        funding: "?".to_string(),
        conservation_warnings: 0,
        status: "ERROR".to_string(),
        error: Some(error),
        activation_strength: None,
        runner_up: None,
        runner_up_strength: None,
        margin: None,
        activated_count: 0,
        composite: false,
        decision_confidence: "Low".to_string(),
        decision_ambiguous: false,
        ambiguity_reasons: String::new(),
    }
}

#[derive(Debug, Clone, Default)]
struct SemanticMetrics {
    labeled_total: usize,
    labeled_correct: usize,
    accuracy: f64,
    macro_precision: f64,
    macro_recall: f64,
    macro_f1: f64,
    per_class: Vec<ClassMetrics>,
    confusion: Vec<((String, String), usize)>,
}

#[derive(Debug, Clone, Default)]
struct LiquidationMetrics {
    labeled_total: usize,
    non_liquidation_labeled: usize,
    liquidation_labeled: usize,
    false_positive_count: usize,
    true_positive_count: usize,
    false_negative_count: usize,
    false_positive_rate: f64,
    liquidation_recall: f64,
    ambiguity_rate: f64,
}

#[derive(Debug, Clone, Default)]
struct ClassMetrics {
    class_name: String,
    precision: f64,
    recall: f64,
    f1: f64,
    support: usize,
}

fn compute_semantic_metrics(rows: &[BenchmarkResult]) -> SemanticMetrics {
    let labeled: Vec<_> = rows
        .iter()
        .filter(|r| r.status != "ERROR" && r.expected_semantic.is_some())
        .collect();
    if labeled.is_empty() {
        return SemanticMetrics::default();
    }

    let mut classes: BTreeSet<String> = BTreeSet::new();
    let mut confusion: HashMap<(String, String), usize> = HashMap::new();
    let mut labeled_correct = 0usize;

    for r in &labeled {
        let expected = r
            .expected_semantic
            .clone()
            .unwrap_or_else(|| "(none)".to_string());
        let predicted = r
            .semantic_strategy
            .clone()
            .unwrap_or_else(|| "(none)".to_string());
        if expected == predicted {
            labeled_correct += 1;
        }
        classes.insert(expected.clone());
        classes.insert(predicted.clone());
        *confusion.entry((expected, predicted)).or_insert(0) += 1;
    }

    let mut per_class = Vec::new();
    let mut precision_sum = 0.0f64;
    let mut recall_sum = 0.0f64;
    let mut f1_sum = 0.0f64;
    for class_name in &classes {
        let tp = *confusion
            .get(&(class_name.clone(), class_name.clone()))
            .unwrap_or(&0) as f64;
        let fp: f64 = classes
            .iter()
            .filter(|expected| *expected != class_name)
            .map(|expected| {
                *confusion
                    .get(&(expected.clone(), class_name.clone()))
                    .unwrap_or(&0) as f64
            })
            .sum();
        let fn_: f64 = classes
            .iter()
            .filter(|pred| *pred != class_name)
            .map(|pred| {
                *confusion
                    .get(&(class_name.clone(), pred.clone()))
                    .unwrap_or(&0) as f64
            })
            .sum();
        let support = (tp + fn_) as usize;
        let precision = if tp + fp > 0.0 { tp / (tp + fp) } else { 0.0 };
        let recall = if tp + fn_ > 0.0 { tp / (tp + fn_) } else { 0.0 };
        let f1 = if precision + recall > 0.0 {
            2.0 * precision * recall / (precision + recall)
        } else {
            0.0
        };
        precision_sum += precision;
        recall_sum += recall;
        f1_sum += f1;
        per_class.push(ClassMetrics {
            class_name: class_name.clone(),
            precision,
            recall,
            f1,
            support,
        });
    }
    per_class.sort_by(|a, b| b.support.cmp(&a.support));

    let class_count = classes.len() as f64;
    let mut confusion_rows: Vec<_> = confusion.into_iter().collect();
    confusion_rows.sort_by(|a, b| b.1.cmp(&a.1));
    SemanticMetrics {
        labeled_total: labeled.len(),
        labeled_correct,
        accuracy: labeled_correct as f64 / labeled.len() as f64,
        macro_precision: precision_sum / class_count,
        macro_recall: recall_sum / class_count,
        macro_f1: f1_sum / class_count,
        per_class,
        confusion: confusion_rows,
    }
}

fn is_liquidation_family(label: &str) -> bool {
    matches!(label, "Liquidation" | "FlashLoanLiquidation")
}

fn compute_liquidation_metrics(rows: &[BenchmarkResult]) -> LiquidationMetrics {
    let labeled: Vec<_> = rows
        .iter()
        .filter(|r| r.status != "ERROR" && r.expected_core.is_some())
        .collect();
    if labeled.is_empty() {
        return LiquidationMetrics::default();
    }

    let mut non_liquidation_labeled = 0usize;
    let mut liquidation_labeled = 0usize;
    let mut false_positive_count = 0usize;
    let mut true_positive_count = 0usize;
    let mut false_negative_count = 0usize;
    let mut ambiguous_count = 0usize;

    for row in &labeled {
        let expected_is_liq = row
            .expected_core
            .as_deref()
            .map(|c| c.eq_ignore_ascii_case("Liquidation"))
            .unwrap_or(false);
        let predicted_is_liq = row
            .semantic_strategy
            .as_deref()
            .map(is_liquidation_family)
            .unwrap_or(false);
        if row.decision_ambiguous {
            ambiguous_count += 1;
        }
        if expected_is_liq {
            liquidation_labeled += 1;
            if predicted_is_liq {
                true_positive_count += 1;
            } else {
                false_negative_count += 1;
            }
        } else {
            non_liquidation_labeled += 1;
            if predicted_is_liq {
                false_positive_count += 1;
            }
        }
    }

    let false_positive_rate = if non_liquidation_labeled == 0 {
        0.0
    } else {
        false_positive_count as f64 / non_liquidation_labeled as f64
    };
    let liquidation_recall = if liquidation_labeled == 0 {
        0.0
    } else {
        true_positive_count as f64 / liquidation_labeled as f64
    };
    let ambiguity_rate = ambiguous_count as f64 / labeled.len() as f64;

    LiquidationMetrics {
        labeled_total: labeled.len(),
        non_liquidation_labeled,
        liquidation_labeled,
        false_positive_count,
        true_positive_count,
        false_negative_count,
        false_positive_rate,
        liquidation_recall,
        ambiguity_rate,
    }
}

async fn fetch_one(
    client: &Client,
    hash: &str,
    expected_semantic: Option<&str>,
    expected_core: Option<&str>,
    expected_funding: Option<&str>,
) -> BenchmarkResult {
    let query = match transaction_by_hash_query(hash) {
        Ok(q) => q,
        Err(e) => {
            return error_result(
                hash.to_string(),
                expected_semantic.map(String::from),
                expected_core.map(String::from),
                expected_funding.map(String::from),
                format!("query: {}", e),
            );
        }
    };
    let response = match client.get(&query).await {
        Ok(r) => r,
        Err(e) => {
            return error_result(
                hash.to_string(),
                expected_semantic.map(String::from),
                expected_core.map(String::from),
                expected_funding.map(String::from),
                format!("fetch: {}", e),
            );
        }
    };
    let bundle = match ingest::bundle_from_response(&response, hash) {
        Some(b) => b,
        None => {
            return error_result(
                hash.to_string(),
                expected_semantic.map(String::from),
                expected_core.map(String::from),
                expected_funding.map(String::from),
                "tx not in response".to_string(),
            );
        }
    };
    let raw = match ingest::raw_transaction_from_bundle(&bundle) {
        Ok(r) => r,
        Err(e) => {
            return error_result(
                hash.to_string(),
                expected_semantic.map(String::from),
                expected_core.map(String::from),
                expected_funding.map(String::from),
                format!("boundary: {}", e),
            );
        }
    };

    run_one(&raw, expected_semantic, expected_core, expected_funding)
}

fn print_report_csv(rows: &[BenchmarkResult]) {
    println!(
        "tx_hash,expected_semantic,expected_core,expected_funding,outcome,transfer_count,primitives,\
         semantic_strategy,core_strategy,funding,conservation_warnings,status,error,\
         activation_strength,runner_up,runner_up_strength,margin,activated_count,composite,\
         decision_confidence,decision_ambiguous,ambiguity_reasons"
    );
    for r in rows {
        let expected_sem = r.expected_semantic.as_deref().unwrap_or("");
        let expected_core = r.expected_core.as_deref().unwrap_or("");
        let expected_fund = r.expected_funding.as_deref().unwrap_or("");
        let prims = r.primitive_kinds.join(";");
        let sem = r.semantic_strategy.as_deref().unwrap_or("");
        let error = r.error.as_deref().unwrap_or("");
        let act_str = r
            .activation_strength
            .map(|v| v.to_string())
            .unwrap_or_default();
        let ru = r.runner_up.as_deref().unwrap_or("");
        let ru_str = r
            .runner_up_strength
            .map(|v| v.to_string())
            .unwrap_or_default();
        let margin_str = r.margin.map(|v| v.to_string()).unwrap_or_default();
        println!(
            "{},{},{},{},{},{},\"{}\",\"{}\",\"{}\",\"{}\",{},{},\"{}\",{},\"{}\",{},{},{},{},\"{}\",{},\"{}\"",
            r.tx_hash,
            expected_sem,
            expected_core,
            expected_fund,
            r.outcome,
            r.transfer_count,
            prims,
            sem,
            r.core_strategy,
            r.funding,
            r.conservation_warnings,
            r.status,
            error,
            act_str,
            ru,
            ru_str,
            margin_str,
            r.activated_count,
            r.composite,
            r.decision_confidence,
            r.decision_ambiguous,
            r.ambiguity_reasons,
        );
    }
}

fn print_report_human(rows: &[BenchmarkResult]) {
    for r in rows {
        println!("--- {}", r.tx_hash);
        if r.expected_semantic.is_some()
            || r.expected_core.is_some()
            || r.expected_funding.is_some()
        {
            println!(
                "  expected: semantic={:?} core={:?} funding={:?}",
                r.expected_semantic, r.expected_core, r.expected_funding
            );
        }
        println!("  outcome: {}", r.outcome);
        println!("  transfers: {}", r.transfer_count);
        println!("  primitives: {:?}", r.primitive_kinds);
        println!(
            "  semantic_strategy: {}",
            r.semantic_strategy.as_deref().unwrap_or("(none)")
        );
        println!("  core_strategy: {}", r.core_strategy);
        println!("  funding: {}", r.funding);
        println!("  conservation_warnings: {}", r.conservation_warnings);
        println!(
            "  activation_strength: {}",
            r.activation_strength
                .map(|v| v.to_string())
                .unwrap_or_else(|| "(none)".to_string())
        );
        if let Some(ru) = &r.runner_up {
            println!(
                "  runner_up: {} (strength={})",
                ru,
                r.runner_up_strength
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "?".to_string())
            );
        }
        if let Some(m) = r.margin {
            println!("  margin: {}", m);
        }
        println!("  activated_count: {}", r.activated_count);
        println!("  composite: {}", r.composite);
        println!("  decision_confidence: {}", r.decision_confidence);
        println!("  decision_ambiguous: {}", r.decision_ambiguous);
        if !r.ambiguity_reasons.is_empty() {
            println!("  ambiguity_reasons: {}", r.ambiguity_reasons);
        }
        println!("  status: {}", r.status);
        if let Some(e) = &r.error {
            println!("  error: {}", e);
        }
        println!();
    }
    let ok = rows.iter().filter(|r| r.status == "OK").count();
    let mismatch = rows.iter().filter(|r| r.status == "MISMATCH").count();
    let err = rows.iter().filter(|r| r.status == "ERROR").count();
    println!("Summary: OK={} MISMATCH={} ERROR={}", ok, mismatch, err);
}

fn print_semantic_metrics(metrics: &SemanticMetrics) {
    if metrics.labeled_total == 0 {
        println!("No labeled semantic rows found; skipping semantic metrics.");
        return;
    }
    println!(
        "Semantic metrics: labeled={} correct={} accuracy={:.4} macro_precision={:.4} macro_recall={:.4} macro_f1={:.4}",
        metrics.labeled_total,
        metrics.labeled_correct,
        metrics.accuracy,
        metrics.macro_precision,
        metrics.macro_recall,
        metrics.macro_f1
    );
    println!("Per-class metrics:");
    for c in &metrics.per_class {
        println!(
            "  {:<28} support={:<4} precision={:.4} recall={:.4} f1={:.4}",
            c.class_name, c.support, c.precision, c.recall, c.f1
        );
    }
    println!("Top confusion pairs:");
    for ((expected, predicted), count) in metrics.confusion.iter().take(12) {
        if expected != predicted {
            println!(
                "  expected={:<24} predicted={:<24} count={}",
                expected, predicted, count
            );
        }
    }
}

fn print_liquidation_metrics(metrics: &LiquidationMetrics) {
    if metrics.labeled_total == 0 {
        println!("No expected_core labels found; skipping liquidation-specific metrics.");
        return;
    }
    println!(
        "Liquidation metrics: labeled={} non_liq={} liq={} fp={} tp={} fn={} fp_rate={:.4} liq_recall={:.4} ambiguity_rate={:.4}",
        metrics.labeled_total,
        metrics.non_liquidation_labeled,
        metrics.liquidation_labeled,
        metrics.false_positive_count,
        metrics.true_positive_count,
        metrics.false_negative_count,
        metrics.false_positive_rate,
        metrics.liquidation_recall,
        metrics.ambiguity_rate,
    );
}

// Reuse replay fixture types and conversion from replay_audit (inline minimal copy for independence).
#[derive(serde::Deserialize)]
struct ReplayTxSchema {
    hash: String,
    block_number: u64,
    tx_index: u32,
    from: String,
    to: Option<String>,
    value: String,
    gas_used: String,
    effective_gas_price: String,
    base_fee: Option<String>,
    #[serde(default)]
    miner: Option<String>,
    status: u8,
    logs: Vec<ReplayLogSchema>,
    traces: Vec<ReplayTraceSchema>,
}

#[derive(serde::Deserialize)]
struct ReplayLogSchema {
    address: String,
    topics: Vec<String>,
    data: String,
    log_index: u32,
}

#[derive(serde::Deserialize)]
struct ReplayTraceSchema {
    from: String,
    to: Option<String>,
    value: String,
    trace_address: Vec<u32>,
    error: Option<String>,
    trace_type: Option<String>,
    call_type: Option<String>,
    created_address: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    reward_type: Option<String>,
    #[serde(default)]
    refund_address: Option<String>,
    #[serde(default)]
    balance: Option<String>,
}

fn hex_to_bytes(s: &str) -> Vec<u8> {
    let s = s.trim_start_matches("0x");
    hex::decode(s).unwrap_or_default()
}

fn replay_tx_to_raw(r: &ReplayTxSchema) -> paralens::engine::RawTransaction {
    use alloy_primitives::{Address, B256, U256};
    use paralens::engine::{RawLog, RawTrace, RawTransaction};

    fn to_b256(s: &str) -> B256 {
        let b = hex_to_bytes(s);
        if b.len() >= 32 {
            B256::from_slice(&b[b.len() - 32..])
        } else {
            B256::ZERO
        }
    }
    fn to_addr(s: &str) -> Address {
        let b = hex_to_bytes(s);
        if b.len() >= 20 {
            Address::from_slice(&b[b.len() - 20..])
        } else {
            Address::ZERO
        }
    }
    fn to_u256(s: &str) -> U256 {
        let b = hex_to_bytes(s);
        if b.is_empty() {
            return U256::ZERO;
        }
        let b = if b.len() > 32 {
            &b[b.len() - 32..]
        } else {
            b.as_slice()
        };
        U256::from_be_slice(b)
    }
    fn to_topic(s: &str) -> [u8; 32] {
        let b = hex_to_bytes(s);
        let mut out = [0u8; 32];
        if b.len() >= 32 {
            out.copy_from_slice(&b[b.len() - 32..]);
        } else if !b.is_empty() {
            out[32 - b.len()..].copy_from_slice(&b);
        }
        out
    }

    let mut raw_logs: Vec<RawLog> = r
        .logs
        .iter()
        .map(|l| RawLog {
            address: to_addr(&l.address),
            topics: l.topics.iter().map(|t| to_topic(t)).collect(),
            data: hex_to_bytes(&l.data),
            log_index: l.log_index,
        })
        .collect();
    raw_logs.sort_by_key(|l| l.log_index);

    let mut raw_traces: Vec<RawTrace> = r
        .traces
        .iter()
        .map(|t| RawTrace {
            from: to_addr(&t.from),
            to: t.to.as_deref().map(|s| to_addr(s)),
            value: to_u256(&t.value),
            trace_address: t.trace_address.clone(),
            error: t.error.clone(),
            trace_type: t.trace_type.clone(),
            call_type: t.call_type.clone(),
            created_address: t.created_address.as_deref().map(|s| to_addr(s)),
            author: t.author.as_deref().map(|s| to_addr(s)),
            reward_type: t.reward_type.clone(),
            refund_address: t.refund_address.as_deref().map(|s| to_addr(s)),
            balance: t.balance.as_deref().map(|s| to_u256(s)),
        })
        .collect();
    raw_traces.sort_by(|a, b| {
        use std::cmp::Ordering;
        let n = a.trace_address.len().min(b.trace_address.len());
        for i in 0..n {
            match a.trace_address[i].cmp(&b.trace_address[i]) {
                Ordering::Equal => {}
                o => return o,
            }
        }
        a.trace_address.len().cmp(&b.trace_address.len())
    });

    RawTransaction {
        hash: to_b256(&r.hash),
        block_number: r.block_number,
        tx_index: r.tx_index,
        from: to_addr(&r.from),
        to: r.to.as_deref().map(|s| to_addr(s)),
        value: to_u256(&r.value),
        gas_used: to_u256(&r.gas_used),
        effective_gas_price: to_u256(&r.effective_gas_price),
        base_fee: r.base_fee.as_deref().map(|s| to_u256(s)),
        miner: r.miner.as_deref().map(|s| to_addr(s)),
        status: r.status,
        logs: raw_logs,
        traces: raw_traces,
    }
}

fn load_replay_fixture(path: &Path) -> HashMap<String, paralens::engine::RawTransaction> {
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return HashMap::new(),
    };
    let entries: Vec<ReplayTxSchema> = match serde_json::from_str(&content) {
        Ok(e) => e,
        Err(_) => return HashMap::new(),
    };
    entries
        .into_iter()
        .map(|r| {
            let raw = replay_tx_to_raw(&r);
            let hash = format!("0x{}", hex::encode(raw.hash.0));
            (normalize_hash(&hash), raw)
        })
        .collect()
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::init();

    let mut args = std::env::args().skip(1);
    let mut input_path: Option<std::path::PathBuf> = None;
    let mut replay_path: Option<std::path::PathBuf> = None;
    let mut manifest_path: Option<std::path::PathBuf> = None;
    let mut report = "human".to_string();
    let mut min_accuracy: Option<f64> = None;
    let mut min_macro_f1: Option<f64> = None;
    let mut max_liquidation_fp_rate: Option<f64> = None;
    let mut min_liquidation_recall: Option<f64> = None;
    let mut max_ambiguity_rate: Option<f64> = None;

    while let Some(a) = args.next() {
        if a == "--input" {
            if let Some(p) = args.next() {
                input_path = Some(std::path::PathBuf::from(p));
            }
        } else if a == "--replay" {
            if let Some(p) = args.next() {
                replay_path = Some(std::path::PathBuf::from(p));
            }
        } else if a == "--manifest" {
            if let Some(p) = args.next() {
                manifest_path = Some(std::path::PathBuf::from(p));
            }
        } else if a == "--report" {
            if let Some(r) = args.next() {
                report = r;
            }
        } else if a == "--min-accuracy" {
            if let Some(v) = args.next() {
                min_accuracy = v.parse::<f64>().ok();
            }
        } else if a == "--min-macro-f1" {
            if let Some(v) = args.next() {
                min_macro_f1 = v.parse::<f64>().ok();
            }
        } else if a == "--max-liquidation-fp-rate" {
            if let Some(v) = args.next() {
                max_liquidation_fp_rate = v.parse::<f64>().ok();
            }
        } else if a == "--min-liquidation-recall" {
            if let Some(v) = args.next() {
                min_liquidation_recall = v.parse::<f64>().ok();
            }
        } else if a == "--max-ambiguity-rate" {
            if let Some(v) = args.next() {
                max_ambiguity_rate = v.parse::<f64>().ok();
            }
        }
    }

    let path = match &input_path {
        Some(p) => p.clone(),
        None => {
            let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
            std::path::PathBuf::from(manifest)
                .join("tests/fixtures/semantic_benchmarks/flashloan_sample.csv")
        }
    };

    let rows = load_benchmark_csv(&path);
    if rows.is_empty() {
        eprintln!(
            "No rows in {} (or file missing). CSV must have tx_hash column.",
            path.display()
        );
        std::process::exit(1);
    }

    let manifest = manifest_path
        .as_ref()
        .map(|p| load_manifest(p))
        .unwrap_or_default();

    let mut results = Vec::new();

    if let Some(replay) = replay_path {
        let replay_path_resolved = if replay.is_absolute() {
            replay
        } else {
            let manifest_dir =
                std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
            std::path::PathBuf::from(manifest_dir).join(replay)
        };
        let by_hash = load_replay_fixture(&replay_path_resolved);
        eprintln!(
            "Benchmark: {} rows from CSV, replay from {} ({} txs loaded)",
            rows.len(),
            replay_path_resolved.display(),
            by_hash.len()
        );
        for row in &rows {
            let raw = match by_hash.get(&row.tx_hash) {
                Some(r) => r,
                None => {
                    results.push(error_result(
                        row.tx_hash.clone(),
                        None,
                        None,
                        None,
                        "tx not in replay fixture".to_string(),
                    ));
                    continue;
                }
            };
            let exp = manifest.get(&row.tx_hash);
            let r = run_one(
                raw,
                exp.and_then(|e| e.semantic_strategy.as_deref()),
                exp.and_then(|e| e.core_strategy.as_deref()),
                exp.and_then(|e| e.funding.as_deref()),
            );
            results.push(r);
        }
    } else {
        let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
            anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens, or use --replay <json> for offline run.")
        })?;
        let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
        let client = Client::builder().url(&url).api_token(api_token).build()?;
        eprintln!(
            "Benchmark: {} rows from {}, fetching via HyperSync",
            rows.len(),
            path.display()
        );
        for row in &rows {
            let exp = manifest.get(&row.tx_hash);
            let r = fetch_one(
                &client,
                &row.tx_hash,
                exp.and_then(|e| e.semantic_strategy.as_deref()),
                exp.and_then(|e| e.core_strategy.as_deref()),
                exp.and_then(|e| e.funding.as_deref()),
            )
            .await;
            results.push(r);
        }
    }

    if report.eq_ignore_ascii_case("csv") {
        print_report_csv(&results);
    } else {
        print_report_human(&results);
    }

    let semantic_metrics = compute_semantic_metrics(&results);
    print_semantic_metrics(&semantic_metrics);
    let liquidation_metrics = compute_liquidation_metrics(&results);
    print_liquidation_metrics(&liquidation_metrics);

    let mut failed = false;
    if let Some(min) = min_accuracy {
        if semantic_metrics.labeled_total == 0 || semantic_metrics.accuracy < min {
            eprintln!(
                "Threshold failed: accuracy {:.4} < required {:.4}",
                semantic_metrics.accuracy, min
            );
            failed = true;
        }
    }
    if let Some(min) = min_macro_f1 {
        if semantic_metrics.labeled_total == 0 || semantic_metrics.macro_f1 < min {
            eprintln!(
                "Threshold failed: macro_f1 {:.4} < required {:.4}",
                semantic_metrics.macro_f1, min
            );
            failed = true;
        }
    }
    if let Some(max) = max_liquidation_fp_rate {
        if liquidation_metrics.labeled_total == 0 || liquidation_metrics.false_positive_rate > max {
            eprintln!(
                "Threshold failed: liquidation fp_rate {:.4} > allowed {:.4}",
                liquidation_metrics.false_positive_rate, max
            );
            failed = true;
        }
    }
    if let Some(min) = min_liquidation_recall {
        if liquidation_metrics.labeled_total == 0 || liquidation_metrics.liquidation_recall < min {
            eprintln!(
                "Threshold failed: liquidation recall {:.4} < required {:.4}",
                liquidation_metrics.liquidation_recall, min
            );
            failed = true;
        }
    }
    if let Some(max) = max_ambiguity_rate {
        if liquidation_metrics.labeled_total == 0 || liquidation_metrics.ambiguity_rate > max {
            eprintln!(
                "Threshold failed: ambiguity rate {:.4} > allowed {:.4}",
                liquidation_metrics.ambiguity_rate, max
            );
            failed = true;
        }
    }
    if failed {
        std::process::exit(2);
    }

    Ok(())
}
