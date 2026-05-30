//! Wallet-level analysis: fetch txs from Envio, classify each via the paralens pipeline.
//!
//! Usage:
//!   cargo run --bin fetch_wallet -- <address>
//!   cargo run --bin fetch_wallet -- --refresh <address>
//!
//! Caches:
//!   .cache/wallets/<address>.json  — transaction hashes (+ block metadata)
//!   .cache/txns/<tx_hash>.json     — Chainnodes-fetched transaction + trace
//!
//! Environment:
//!   ENVIO_API_TOKEN (required)
//!   CHAINNODES_RPC_URL or similar (see paralens ChainnodesProvider)
//!   HYPERSYNC_URL (optional)

#[path = "query.rs"]
mod query;

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::future::Future;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{Duration, Instant};

use alloy_primitives::{Address, B256, U256};
use anyhow::Context;
use async_trait::async_trait;
use hypersync_client::{Client, StreamConfig};
use paralens::l1_evidence::{Evidence, EvidenceTx};
use paralens::l2_ledger::build_tvfg;
use paralens::l3_structure::build_l3_structure;
use paralens::l4_meaning::{build_l4_meaning_from_evidence, L4BuildOptions, L4Meaning, MotifKind};
use paralens::l5_composition::{compose_intents, Intent, IntentKind};
use paralens::process_transaction_full;
use paralens::reconstruction::attribution::CallType;
use paralens::reconstruction::boundary::{RawLog, RawTrace, RawTransaction};
use paralens::reconstruction::ingestion::{ChainId, ChainProvider, ChainnodesProvider};
use paralens::reconstruction::trace_rpc::{
    NormalizedCallFrame, NormalizedCallFrameLog, ProviderId,
};
use paralens::reconstruction::{ExecutionOutcome, ReconstructionError};
use paralens::registry::{load_registry_from_yaml, RegistryResolverImpl};
use query::{
    dedupe_wallet_transactions, take_recent, wallet_enrichment_query,
    wallet_transactions_from_response, WalletTxRef,
};
use serde::{Deserialize, Serialize};

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";
const DEFAULT_LIMIT: usize = 1000;
const CACHE_DIR: &str = ".cache";
const PROGRESS_TICK_SECS: u64 = 10;

fn progress(message: impl AsRef<str>) {
    eprintln!("fetch_wallet: {}", message.as_ref());
    let _ = io::stderr().flush();
}

async fn progress_while<T, E, F>(label: impl AsRef<str>, future: F) -> Result<T, E>
where
    F: Future<Output = Result<T, E>>,
{
    let label = label.as_ref().to_string();
    let started = Instant::now();
    progress(format!("{label} …"));
    tokio::pin!(future);
    loop {
        tokio::select! {
            result = &mut future => {
                match &result {
                    Ok(_) => progress(format!("{label} done in {} ms", started.elapsed().as_millis())),
                    Err(_) => progress(format!("{label} failed after {} ms", started.elapsed().as_millis())),
                }
                return result;
            }
            () = tokio::time::sleep(Duration::from_secs(PROGRESS_TICK_SECS)) => {
                progress(format!("{label} still running ({} ms elapsed)", started.elapsed().as_millis()));
            }
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct WalletCacheFile {
    address: String,
    transactions: Vec<WalletTxRef>,
}

#[derive(Debug, Serialize, Deserialize)]
struct TxnCacheFile {
    raw: CachedRawTx,
    trace: CachedTraceFrame,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedRawTx {
    hash: String,
    block_number: u64,
    tx_index: u32,
    from: String,
    to: Option<String>,
    value: String,
    gas_used: String,
    effective_gas_price: String,
    base_fee: Option<String>,
    miner: Option<String>,
    status: u8,
    logs: Vec<CachedRawLog>,
    traces: Vec<CachedRawTrace>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedRawLog {
    address: String,
    topics: Vec<String>,
    data: String,
    log_index: u32,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedRawTrace {
    frame_index: u32,
    from: String,
    to: Option<String>,
    value: String,
    trace_address: Vec<u32>,
    error: Option<String>,
    trace_type: Option<String>,
    call_type: Option<String>,
    created_address: Option<String>,
    author: Option<String>,
    reward_type: Option<String>,
    refund_address: Option<String>,
    balance: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedTraceFrame {
    call_type: String,
    from: String,
    to: Option<String>,
    value: String,
    sighash: Option<String>,
    gas: String,
    gas_used: String,
    error: Option<String>,
    revert_reason: Option<String>,
    calls: Vec<CachedTraceFrame>,
    logs: Vec<CachedTraceFrameLog>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedTraceFrameLog {
    address: String,
    topics: Vec<String>,
    data: String,
    index: u32,
    position: u32,
}

struct Cli {
    address: String,
    from_block: u64,
    to_block_excl: Option<u64>,
    limit: usize,
    refresh_wallet: bool,
    refresh_txns: bool,
}

fn print_usage() {
    eprintln!(
        "\
fetch_wallet — classify recent wallet transactions

Usage:
  fetch_wallet <address>
  fetch_wallet --address <address>
  fetch_wallet --refresh <address>
  fetch_wallet --limit 500 <address>

Note: pass the address without a leading `--` (not `--0x...`).

Options:
  --address <addr>       Wallet address (alternative to positional)
  --from-block <n>       Inclusive start (default: 0)
  --to-block-excl <n>    Exclusive end (default: chain tip)
  --limit <n>            Max transactions to classify (default: {DEFAULT_LIMIT})
  --refresh              Re-fetch wallet tx list from Envio
  --refresh-txns         Re-fetch transaction details from Chainnodes

Environment: ENVIO_API_TOKEN, HYPERSYNC_URL, Chainnodes RPC env (see paralens)
"
    );
}

fn parse_cli() -> anyhow::Result<Option<Cli>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return Ok(None);
    }

    let mut from_block: u64 = 0;
    let mut to_block_excl: Option<u64> = None;
    let mut limit = DEFAULT_LIMIT;
    let mut refresh_wallet = false;
    let mut refresh_txns = false;
    let mut positionals: Vec<String> = Vec::new();

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--refresh" => {
                refresh_wallet = true;
                i += 1;
            }
            "--refresh-txns" => {
                refresh_txns = true;
                i += 1;
            }
            "--from-block" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--from-block requires a number"))?;
                from_block = v.parse().context("--from-block")?;
                i += 2;
            }
            "--to-block-excl" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--to-block-excl requires a number"))?;
                to_block_excl = Some(v.parse().context("--to-block-excl")?);
                i += 2;
            }
            "--limit" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--limit requires a number"))?;
                limit = v.parse().context("--limit")?;
                i += 2;
            }
            "--address" | "--wallet" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| anyhow::anyhow!("--address requires a wallet address"))?;
                positionals.push(normalize_address(v));
                i += 2;
            }
            a if a.starts_with('-') => {
                if let Some(addr) = parse_address_arg(a) {
                    positionals.push(addr);
                    i += 1;
                } else {
                    anyhow::bail!(
                        "unknown option {a:?} (try --help). Pass the wallet as a positional address, e.g. fetch_wallet 0xabc..."
                    );
                }
            }
            _ => {
                positionals.push(normalize_address(&args[i]));
                i += 1;
            }
        }
    }

    let address = positionals
        .first()
        .ok_or_else(|| anyhow::anyhow!("missing <address> (try --help)"))?;
    if positionals.len() > 1 {
        anyhow::bail!("too many arguments: {:?}", &positionals[1..]);
    }

    Ok(Some(Cli {
        address: normalize_address(address),
        from_block,
        to_block_excl,
        limit,
        refresh_wallet,
        refresh_txns,
    }))
}

fn normalize_address(s: &str) -> String {
    let s = s.trim().to_lowercase();
    if s.starts_with("0x") {
        s
    } else {
        format!("0x{s}")
    }
}

/// Accept `--0xabc...`, `--address=0xabc...`, or a plain positional address.
fn parse_address_arg(arg: &str) -> Option<String> {
    let trimmed = arg.trim();
    if let Some(rest) = trimmed.strip_prefix("--") {
        if let Some((key, value)) = rest.split_once('=') {
            if matches!(key, "address" | "wallet") && !value.is_empty() {
                return Some(normalize_address(value));
            }
        }
        if rest.starts_with("0x") || looks_like_raw_address(rest) {
            return Some(normalize_address(rest));
        }
        return None;
    }
    if trimmed.starts_with("0x") || looks_like_raw_address(trimmed) {
        return Some(normalize_address(trimmed));
    }
    None
}

fn looks_like_raw_address(s: &str) -> bool {
    s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn wallet_cache_path(address: &str) -> PathBuf {
    Path::new(CACHE_DIR)
        .join("wallets")
        .join(format!("{address}.json"))
}

fn txn_cache_path(hash: &str) -> PathBuf {
    let name = hash.trim_start_matches("0x").to_lowercase();
    Path::new(CACHE_DIR)
        .join("txns")
        .join(format!("{name}.json"))
}

fn load_wallet_cache(path: &Path) -> anyhow::Result<Option<WalletCacheFile>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    Ok(Some(serde_json::from_slice(&bytes)?))
}

fn save_wallet_cache(path: &Path, cache: &WalletCacheFile) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec_pretty(cache)?)?;
    Ok(())
}

fn load_txn_cache(path: &Path) -> anyhow::Result<Option<TxnCacheFile>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    Ok(Some(serde_json::from_slice(&bytes)?))
}

fn save_txn_cache(path: &Path, cache: &TxnCacheFile) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec_pretty(cache)?)?;
    Ok(())
}

async fn fetch_wallet_transactions(
    address: &str,
    from_block: u64,
    to_block_excl: Option<u64>,
) -> anyhow::Result<Vec<WalletTxRef>> {
    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;
    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let client = Client::builder().url(&url).api_token(api_token).build()?;
    let query = wallet_enrichment_query(vec![address.to_string()], from_block, to_block_excl)?;
    progress(format!(
        "HyperSync endpoint={url} address={address} from_block={from_block} to_block_excl={}",
        to_block_excl
            .map(|block| block.to_string())
            .unwrap_or_else(|| "tip".to_string())
    ));
    let response = progress_while("HyperSync collect wallet transactions", async {
        client
            .collect(query, StreamConfig::default())
            .await
            .context("hypersync collect")
    })
    .await?;
    let transactions = dedupe_wallet_transactions(wallet_transactions_from_response(&response));
    progress(format!(
        "HyperSync returned {} deduped transactions for {address}",
        transactions.len()
    ));
    Ok(transactions)
}

struct FileCachedProvider {
    inner: ChainnodesProvider,
    refresh_txns: bool,
    /// In-memory trace roots loaded from disk for the current tx.
    trace_by_hash: std::sync::Mutex<BTreeMap<B256, NormalizedCallFrame>>,
}

impl FileCachedProvider {
    fn new(inner: ChainnodesProvider, refresh_txns: bool) -> Self {
        Self {
            inner,
            refresh_txns,
            trace_by_hash: std::sync::Mutex::new(BTreeMap::new()),
        }
    }

    fn cache_path_for(&self, tx_hash: B256) -> PathBuf {
        txn_cache_path(&format!("{tx_hash:#x}"))
    }

    fn load_from_disk(
        &self,
        tx_hash: B256,
    ) -> anyhow::Result<Option<(RawTransaction, NormalizedCallFrame)>> {
        let path = self.cache_path_for(tx_hash);
        let Some(file) = load_txn_cache(&path)? else {
            return Ok(None);
        };
        let raw = cached_raw_to_raw(&file.raw)?;
        let trace = cached_trace_to_normalized(&file.trace)?;
        Ok(Some((raw, trace)))
    }

    fn save_to_disk(
        &self,
        raw: &RawTransaction,
        trace: &NormalizedCallFrame,
    ) -> anyhow::Result<()> {
        let path = self.cache_path_for(raw.hash);
        let file = TxnCacheFile {
            raw: raw_to_cached(raw)?,
            trace: normalized_to_cached(trace)?,
        };
        save_txn_cache(&path, &file)
    }
}

#[async_trait]
impl ChainProvider for FileCachedProvider {
    fn chain_id(&self) -> ChainId {
        self.inner.chain_id()
    }

    fn provider_id(&self) -> ProviderId {
        self.inner.provider_id()
    }

    async fn fetch_transaction(
        &self,
        tx_hash: B256,
    ) -> Result<RawTransaction, ReconstructionError> {
        if !self.refresh_txns {
            match self.load_from_disk(tx_hash) {
                Ok(Some((raw, trace))) => {
                    progress(format!("tx {tx_hash:#x}: cache hit"));
                    self.trace_by_hash
                        .lock()
                        .expect("trace cache lock")
                        .insert(tx_hash, trace);
                    return Ok(raw);
                }
                Ok(None) => progress(format!("tx {tx_hash:#x}: cache miss")),
                Err(err) => progress(format!("tx {tx_hash:#x}: cache read failed: {err:#}")),
            }
        } else {
            progress(format!(
                "tx {tx_hash:#x}: refresh-txns enabled, bypassing cache"
            ));
        }

        let raw = progress_while(
            format!("tx {tx_hash:#x}: fetch transaction"),
            self.inner.fetch_transaction(tx_hash),
        )
        .await?;
        let trace = progress_while(
            format!("tx {tx_hash:#x}: fetch trace"),
            self.inner.fetch_trace(tx_hash),
        )
        .await?;
        self.trace_by_hash
            .lock()
            .expect("trace cache lock")
            .insert(tx_hash, trace.clone());
        if let Err(err) = self.save_to_disk(&raw, &trace) {
            progress(format!("warning: failed to cache {tx_hash:#x}: {err:#}"));
        } else {
            progress(format!("tx {tx_hash:#x}: cached transaction + trace"));
        }
        Ok(raw)
    }

    async fn fetch_trace(&self, tx_hash: B256) -> Result<NormalizedCallFrame, ReconstructionError> {
        if let Some(trace) = self
            .trace_by_hash
            .lock()
            .expect("trace cache lock")
            .get(&tx_hash)
            .cloned()
        {
            progress(format!("tx {tx_hash:#x}: trace memory-cache hit"));
            return Ok(trace);
        }
        progress_while(
            format!("tx {tx_hash:#x}: fetch trace fallback"),
            self.inner.fetch_trace(tx_hash),
        )
        .await
    }
}

fn load_default_registry() -> anyhow::Result<RegistryResolverImpl> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("registry")
        .join("ethereum_v1.yaml");
    let snapshot = load_registry_from_yaml(&path)
        .with_context(|| format!("loading registry at {}", path.display()))?;
    Ok(RegistryResolverImpl::new(snapshot))
}

struct ClassifyOutcome {
    classification: String,
    unclassified: bool,
    debug: Option<ClassifyDebug>,
}

/// Extra motif/intent detail for grammar labels that are hard to eyeball.
struct ClassifyDebug {
    rule: &'static str,
    grammar_check: String,
    intent_primary: Vec<u32>,
    intent_secondary: Vec<u32>,
    motif_kinds: BTreeMap<String, usize>,
    motifs: Vec<String>,
}

impl fmt::Display for ClassifyDebug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "  rule: {}", self.rule)?;
        writeln!(f, "  grammar_check: {}", self.grammar_check)?;
        writeln!(f, "  intent_primary: {:?}", self.intent_primary)?;
        writeln!(f, "  intent_secondary: {:?}", self.intent_secondary)?;
        writeln!(f, "  motif_kinds: {:?}", self.motif_kinds)?;
        writeln!(f, "  motifs:")?;
        for line in &self.motifs {
            writeln!(f, "    {line}")?;
        }
        Ok(())
    }
}

async fn classify_transaction(
    provider: &FileCachedProvider,
    registry: &RegistryResolverImpl,
    tx_hash: B256,
    chain_id: ChainId,
) -> ClassifyOutcome {
    match classify_transaction_inner(provider, registry, tx_hash, chain_id).await {
        Ok(outcome) => outcome,
        Err(err) => ClassifyOutcome {
            classification: format!("error: {err:#}"),
            unclassified: true,
            debug: None,
        },
    }
}

async fn classify_transaction_inner(
    provider: &FileCachedProvider,
    registry: &RegistryResolverImpl,
    tx_hash: B256,
    chain_id: ChainId,
) -> anyhow::Result<ClassifyOutcome> {
    let started = Instant::now();
    progress(format!("tx {tx_hash:#x}: classify start"));
    let (reconstruction, attribution) =
        progress_while(format!("tx {tx_hash:#x}: L0 reconstruction"), async {
            process_transaction_full(provider, tx_hash).await
        })
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let tx_reverted = matches!(reconstruction.outcome, ExecutionOutcome::Reverted { .. });
    progress(format!(
        "tx {tx_hash:#x}: L0 done block={} outcome={:?}",
        reconstruction.block_number, reconstruction.outcome
    ));

    progress(format!("tx {tx_hash:#x}: build L1 evidence"));
    let evidence = Evidence::from_parts(
        EvidenceTx {
            hash: tx_hash,
            from: attribution
                .frames
                .first()
                .map(|frame| frame.from)
                .unwrap_or_default(),
            to: attribution.frames.first().and_then(|frame| frame.to),
            chain_id: chain_id.as_u64(),
            block_number: reconstruction.block_number,
        },
        reconstruction.movements,
        &attribution,
    );
    progress(format!(
        "tx {tx_hash:#x}: L1 evidence movements={} frames={} logs={} non_value_events={}",
        evidence.movements.economic.len(),
        evidence.frames.len(),
        evidence.logs.len(),
        evidence.non_value_events.len()
    ));

    progress(format!("tx {tx_hash:#x}: build L2 TVFG"));
    let tvfg = build_tvfg(&evidence)?;
    progress(format!(
        "tx {tx_hash:#x}: L2 TVFG edges={} nodes={}",
        tvfg.edges.len(),
        tvfg.nodes.len()
    ));
    progress(format!("tx {tx_hash:#x}: build L3 structure"));
    let l3 = build_l3_structure(&evidence, &tvfg);
    progress(format!(
        "tx {tx_hash:#x}: L3 scopes={} primitives={}",
        l3.scopes.scopes.len(),
        l3.primitives.len()
    ));
    progress(format!("tx {tx_hash:#x}: build L4 meaning"));
    let l4_meaning = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        registry,
        &L4BuildOptions {
            registry_snapshot_id: registry.snapshot().id.clone(),
            tx_reverted,
        },
    );
    progress(format!(
        "tx {tx_hash:#x}: L4 motifs={} coverage_scopes={}",
        l4_meaning.motifs.len(),
        l4_meaning.edge_coverage.len()
    ));
    progress(format!("tx {tx_hash:#x}: compose L5 intents"));
    let intents = compose_intents(&l4_meaning, &l3.attribution, &evidence, 1);
    progress(format!(
        "tx {tx_hash:#x}: L5 intents={} done in {} ms",
        intents.len(),
        started.elapsed().as_millis()
    ));
    Ok(classification_from_intents(&intents, &l4_meaning))
}

fn classification_from_intents(intents: &[Intent], l4: &L4Meaning) -> ClassifyOutcome {
    if intents.is_empty() {
        return ClassifyOutcome {
            classification: "unclassified".to_string(),
            unclassified: true,
            debug: None,
        };
    }

    let labels: Vec<String> = intents
        .iter()
        .map(|intent| format!("{:?}", intent.kind))
        .collect();
    let unclassified = intents
        .iter()
        .all(|intent| intent.kind == IntentKind::UnknownComplexFlow);

    let classification = labels.join(" + ");
    let debug = intents.first().and_then(|intent| {
        if matches!(
            intent.kind,
            IntentKind::ApprovalAndAction | IntentKind::Batch
        ) {
            Some(classify_debug_detail(l4, intent))
        } else {
            None
        }
    });

    ClassifyOutcome {
        classification,
        unclassified,
        debug,
    }
}

fn is_approval_motif_kind(kind: MotifKind) -> bool {
    matches!(
        kind,
        MotifKind::ApprovalGrant
            | MotifKind::ApprovalRevoke
            | MotifKind::ApprovalForAllGrant
            | MotifKind::Permit
    )
}

fn is_value_motif_kind(kind: MotifKind) -> bool {
    !is_approval_motif_kind(kind) && kind != MotifKind::TransactionReverted
}

fn classify_debug_detail(l4: &L4Meaning, intent: &Intent) -> ClassifyDebug {
    let approvals: Vec<_> = l4
        .motifs
        .iter()
        .filter(|m| is_approval_motif_kind(m.kind))
        .collect();
    let values: Vec<_> = l4
        .motifs
        .iter()
        .filter(|m| is_value_motif_kind(m.kind))
        .collect();

    let (rule, grammar_check) = match intent.kind {
        IntentKind::ApprovalAndAction => (
            "rule_approval_and_action",
            format!(
                "approvals={} (need ≥1), value_motifs={} (need ≥1); primary=value, secondary=approval",
                approvals.len(),
                values.len()
            ),
        ),
        IntentKind::Batch => (
            "rule_batch",
            format!(
                "value_motifs={} (need >1), approval_motifs={} (secondary)",
                values.len(),
                approvals.len()
            ),
        ),
        _ => ("", String::new()),
    };

    let mut motif_kinds: BTreeMap<String, usize> = BTreeMap::new();
    for motif in &l4.motifs {
        *motif_kinds.entry(format!("{:?}", motif.kind)).or_default() += 1;
    }

    let motifs: Vec<String> = l4
        .motifs
        .iter()
        .map(|m| {
            format!(
                "#{} {:?} scope={} actor={:?} status={:?}",
                m.id, m.kind, m.scope_id, m.actor, m.status
            )
        })
        .collect();

    ClassifyDebug {
        rule,
        grammar_check,
        intent_primary: intent.primary_motifs.clone(),
        intent_secondary: intent.secondary_motifs.clone(),
        motif_kinds,
        motifs,
    }
}

fn hex_bytes(data: &[u8]) -> String {
    format!("0x{}", hex::encode(data))
}

fn parse_hex_bytes(value: &str) -> anyhow::Result<Vec<u8>> {
    let raw = value.trim().strip_prefix("0x").unwrap_or(value);
    hex::decode(raw).context("hex decode")
}

fn parse_address(value: &str) -> anyhow::Result<Address> {
    value.parse().context("address parse")
}

fn parse_b256(value: &str) -> anyhow::Result<B256> {
    B256::from_str(value).context("b256 parse")
}

fn u256_hex(v: U256) -> String {
    format!("{v:#x}")
}

fn parse_u256(value: &str) -> anyhow::Result<U256> {
    let normalized = value.trim();
    if let Ok(v) = U256::from_str(normalized) {
        return Ok(v);
    }
    let bytes = parse_hex_bytes(normalized)?;
    Ok(U256::from_be_slice(if bytes.len() > 32 {
        &bytes[bytes.len() - 32..]
    } else {
        &bytes
    }))
}

fn call_type_to_str(ct: CallType) -> &'static str {
    match ct {
        CallType::Call => "Call",
        CallType::StaticCall => "StaticCall",
        CallType::DelegateCall => "DelegateCall",
        CallType::CallCode => "CallCode",
        CallType::Create => "Create",
        CallType::Create2 => "Create2",
        CallType::SelfDestruct => "SelfDestruct",
        CallType::TopLevel => "TopLevel",
    }
}

fn call_type_from_str(s: &str) -> anyhow::Result<CallType> {
    Ok(match s {
        "Call" => CallType::Call,
        "StaticCall" => CallType::StaticCall,
        "DelegateCall" => CallType::DelegateCall,
        "CallCode" => CallType::CallCode,
        "Create" => CallType::Create,
        "Create2" => CallType::Create2,
        "SelfDestruct" => CallType::SelfDestruct,
        "TopLevel" => CallType::TopLevel,
        other => anyhow::bail!("unknown call type {other}"),
    })
}

fn raw_to_cached(raw: &RawTransaction) -> anyhow::Result<CachedRawTx> {
    Ok(CachedRawTx {
        hash: format!("{:#x}", raw.hash),
        block_number: raw.block_number,
        tx_index: raw.tx_index,
        from: format!("{:#x}", raw.from),
        to: raw.to.map(|a| format!("{:#x}", a)),
        value: u256_hex(raw.value),
        gas_used: u256_hex(raw.gas_used),
        effective_gas_price: u256_hex(raw.effective_gas_price),
        base_fee: raw.base_fee.map(u256_hex),
        miner: raw.miner.map(|a| format!("{:#x}", a)),
        status: raw.status,
        logs: raw
            .logs
            .iter()
            .map(|log| {
                Ok(CachedRawLog {
                    address: format!("{:#x}", log.address),
                    topics: log.topics.iter().map(|t| hex_bytes(t)).collect(),
                    data: hex_bytes(&log.data),
                    log_index: log.log_index,
                })
            })
            .collect::<anyhow::Result<_>>()?,
        traces: raw
            .traces
            .iter()
            .map(|t| {
                Ok(CachedRawTrace {
                    frame_index: t.frame_index,
                    from: format!("{:#x}", t.from),
                    to: t.to.map(|a| format!("{:#x}", a)),
                    value: u256_hex(t.value),
                    trace_address: t.trace_address.clone(),
                    error: t.error.clone(),
                    trace_type: t.trace_type.clone(),
                    call_type: t.call_type.clone(),
                    created_address: t.created_address.map(|a| format!("{:#x}", a)),
                    author: t.author.map(|a| format!("{:#x}", a)),
                    reward_type: t.reward_type.clone(),
                    refund_address: t.refund_address.map(|a| format!("{:#x}", a)),
                    balance: t.balance.map(u256_hex),
                })
            })
            .collect::<anyhow::Result<_>>()?,
    })
}

fn cached_raw_to_raw(c: &CachedRawTx) -> anyhow::Result<RawTransaction> {
    Ok(RawTransaction {
        hash: parse_b256(&c.hash)?,
        block_number: c.block_number,
        tx_index: c.tx_index,
        from: parse_address(&c.from)?,
        to: c.to.as_deref().map(parse_address).transpose()?,
        value: parse_u256(&c.value)?,
        gas_used: parse_u256(&c.gas_used)?,
        effective_gas_price: parse_u256(&c.effective_gas_price)?,
        base_fee: c.base_fee.as_deref().map(parse_u256).transpose()?,
        miner: c.miner.as_deref().map(parse_address).transpose()?,
        status: c.status,
        logs: c
            .logs
            .iter()
            .map(|log| {
                Ok(RawLog {
                    address: parse_address(&log.address)?,
                    topics: log
                        .topics
                        .iter()
                        .map(|t| {
                            let bytes = parse_hex_bytes(t)?;
                            if bytes.len() != 32 {
                                anyhow::bail!("expected 32-byte topic");
                            }
                            let mut arr = [0u8; 32];
                            arr.copy_from_slice(&bytes);
                            Ok(arr)
                        })
                        .collect::<anyhow::Result<_>>()?,
                    data: parse_hex_bytes(&log.data)?,
                    log_index: log.log_index,
                })
            })
            .collect::<anyhow::Result<_>>()?,
        traces: c
            .traces
            .iter()
            .map(|t| {
                Ok(RawTrace {
                    frame_index: t.frame_index,
                    from: parse_address(&t.from)?,
                    to: t.to.as_deref().map(parse_address).transpose()?,
                    value: parse_u256(&t.value)?,
                    trace_address: t.trace_address.clone(),
                    error: t.error.clone(),
                    trace_type: t.trace_type.clone(),
                    call_type: t.call_type.clone(),
                    created_address: t
                        .created_address
                        .as_deref()
                        .map(parse_address)
                        .transpose()?,
                    author: t.author.as_deref().map(parse_address).transpose()?,
                    reward_type: t.reward_type.clone(),
                    refund_address: t.refund_address.as_deref().map(parse_address).transpose()?,
                    balance: t.balance.as_deref().map(parse_u256).transpose()?,
                })
            })
            .collect::<anyhow::Result<_>>()?,
    })
}

fn normalized_to_cached(frame: &NormalizedCallFrame) -> anyhow::Result<CachedTraceFrame> {
    Ok(CachedTraceFrame {
        call_type: call_type_to_str(frame.call_type).to_string(),
        from: format!("{:#x}", frame.from),
        to: frame.to.map(|a| format!("{:#x}", a)),
        value: u256_hex(frame.value),
        sighash: frame.sighash.map(|s| hex_bytes(&s)),
        gas: u256_hex(frame.gas),
        gas_used: u256_hex(frame.gas_used),
        error: frame.error.clone(),
        revert_reason: frame.revert_reason.clone(),
        calls: frame
            .calls
            .iter()
            .map(normalized_to_cached)
            .collect::<anyhow::Result<_>>()?,
        logs: frame
            .logs
            .iter()
            .map(|log| {
                Ok(CachedTraceFrameLog {
                    address: format!("{:#x}", log.address),
                    topics: log.topics.iter().map(|t| format!("{t:#x}")).collect(),
                    data: hex_bytes(&log.data),
                    index: log.index,
                    position: log.position,
                })
            })
            .collect::<anyhow::Result<_>>()?,
    })
}

fn cached_trace_to_normalized(c: &CachedTraceFrame) -> anyhow::Result<NormalizedCallFrame> {
    Ok(NormalizedCallFrame {
        call_type: call_type_from_str(&c.call_type)?,
        from: parse_address(&c.from)?,
        to: c.to.as_deref().map(parse_address).transpose()?,
        value: parse_u256(&c.value)?,
        sighash: match c.sighash.as_deref() {
            None => None,
            Some(s) => {
                let bytes = parse_hex_bytes(s)?;
                let arr: [u8; 4] = bytes
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("invalid sighash length"))?;
                Some(arr)
            }
        },
        gas: parse_u256(&c.gas)?,
        gas_used: parse_u256(&c.gas_used)?,
        error: c.error.clone(),
        revert_reason: c.revert_reason.clone(),
        calls: c
            .calls
            .iter()
            .map(cached_trace_to_normalized)
            .collect::<anyhow::Result<_>>()?,
        logs: c
            .logs
            .iter()
            .map(|log| {
                Ok(NormalizedCallFrameLog {
                    address: parse_address(&log.address)?,
                    topics: log
                        .topics
                        .iter()
                        .map(|t| parse_b256(t))
                        .collect::<anyhow::Result<_>>()?,
                    data: parse_hex_bytes(&log.data)?,
                    index: log.index,
                    position: log.position,
                })
            })
            .collect::<anyhow::Result<_>>()?,
    })
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();

    let Some(cli) = parse_cli()? else {
        return Ok(());
    };
    progress(format!(
        "start wallet={} from_block={} to_block_excl={} limit={} refresh_wallet={} refresh_txns={}",
        cli.address,
        cli.from_block,
        cli.to_block_excl
            .map(|block| block.to_string())
            .unwrap_or_else(|| "tip".to_string()),
        cli.limit,
        cli.refresh_wallet,
        cli.refresh_txns
    ));

    let wallet_cache_path = wallet_cache_path(&cli.address);
    let transactions = if cli.refresh_wallet {
        progress("wallet cache bypassed by --refresh");
        None
    } else {
        progress(format!(
            "checking wallet cache {}",
            wallet_cache_path.display()
        ));
        load_wallet_cache(&wallet_cache_path)?
            .filter(|c| c.address == cli.address)
            .map(|c| c.transactions)
    };

    let transactions = match transactions {
        Some(txs) => {
            eprintln!(
                "fetch_wallet: loaded {} txs from cache {}",
                txs.len(),
                wallet_cache_path.display()
            );
            txs
        }
        None => {
            let txs =
                fetch_wallet_transactions(&cli.address, cli.from_block, cli.to_block_excl).await?;
            let cache = WalletCacheFile {
                address: cli.address.clone(),
                transactions: txs.clone(),
            };
            save_wallet_cache(&wallet_cache_path, &cache)?;
            eprintln!(
                "fetch_wallet: cached {} txs at {}",
                txs.len(),
                wallet_cache_path.display()
            );
            txs
        }
    };

    let to_classify = take_recent(transactions, cli.limit);
    eprintln!(
        "fetch_wallet: classifying {} most recent transactions (limit {})",
        to_classify.len(),
        cli.limit
    );

    let chain_id = ChainId::Ethereum;
    progress("initializing Chainnodes provider");
    let inner = ChainnodesProvider::from_env(chain_id)
        .map_err(|e| anyhow::anyhow!("Chainnodes provider: {e}"))?;
    let provider = FileCachedProvider::new(inner, cli.refresh_txns);
    progress("loading semantic registry");
    let registry = load_default_registry()?;
    progress(format!(
        "registry loaded snapshot={} contracts={} events={} selectors={}",
        registry.snapshot().id,
        registry.snapshot().contracts.len(),
        registry.snapshot().events.len(),
        registry.snapshot().selectors.len()
    ));

    let started = Instant::now();
    let mut summary: BTreeMap<String, usize> = BTreeMap::new();
    let mut unclassified_count = 0usize;

    for (i, tx) in to_classify.iter().enumerate() {
        progress(format!(
            "classify tx {}/{} hash={} block={}",
            i + 1,
            to_classify.len(),
            tx.hash,
            tx.block_number
        ));
        let tx_hash: B256 = tx
            .hash
            .parse()
            .with_context(|| format!("invalid tx hash {}", tx.hash))?;
        let outcome = classify_transaction(&provider, &registry, tx_hash, chain_id).await;
        if outcome.unclassified {
            unclassified_count += 1;
        }
        *summary.entry(outcome.classification.clone()).or_default() += 1;
        println!(
            "{:>4}. {}  block={}  {}",
            i + 1,
            tx.hash,
            tx.block_number,
            outcome.classification
        );
        if let Some(debug) = outcome.debug {
            progress(format!(
                "fetch_wallet debug {} {}:\n{debug}",
                tx.hash, outcome.classification
            ));
        }
        progress(format!(
            "completed tx {}/{} classification={}",
            i + 1,
            to_classify.len(),
            outcome.classification
        ));
    }

    eprintln!("\n=== Summary ===");
    eprintln!("classified: {}", to_classify.len());
    eprintln!("unclassified: {unclassified_count}");
    for (label, count) in &summary {
        eprintln!("  {count:>5}  {label}");
    }
    eprintln!("elapsed: {} ms", started.elapsed().as_millis());

    Ok(())
}
