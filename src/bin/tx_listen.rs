//! Live Ethereum block listener: subscribes to `newHeads` over QuickNode WSS,
//! classifies every transaction in each block through the ParaLens engine, and
//! prints a compact one-line summary per tx.

use std::env;
use std::process;
use std::sync::Arc;
use std::time::Duration;

use alloy_primitives::B256;
use anyhow::{bail, Context, Result};
use futures::{SinkExt, StreamExt};
use paralens::analysis::{analyze_transaction, AnalyzeOptions, TransactionAnalysis};
use paralens::datastore::DataStore;
use paralens::economic_valuation::{
    actor_after_gas_quote_value, format_fixed_point_amount, format_usd_summary,
    total_cost_quote_value,
};
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::reconstruction::{ChainId, ChainnodesProvider};
use paralens::registry::{load_registry_from_yaml, RegistryResolverImpl, RegistrySnapshot};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::Semaphore;
use tokio_tungstenite::{connect_async, tungstenite::Message};

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error:#}");
        process::exit(1);
    }
}

struct Config {
    wss_url: String,
    chain_id: ChainId,
    concurrency: usize,
    max_txs_per_block: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct RpcEnvelope {
    result: Option<Value>,
    error: Option<RpcError>,
}

#[derive(Debug, Deserialize)]
struct RpcError {
    message: String,
}

#[derive(Debug, Deserialize)]
struct NewHead {
    number: String,
    hash: String,
}

fn parse_config() -> Result<Config> {
    dotenvy::dotenv().ok();

    let wss_url = env::var("QUICKNODE_WSS_URL")
        .context("QUICKNODE_WSS_URL is required (QuickNode WSS endpoint)")?
        .trim()
        .to_string();
    if !wss_url.starts_with("ws://") && !wss_url.starts_with("wss://") {
        bail!("QUICKNODE_WSS_URL must start with ws:// or wss://");
    }

    let mut concurrency = 3usize;
    let mut max_txs_per_block = None;
    let mut chain_id = ChainId::Ethereum;

    for arg in env::args().skip(1) {
        if let Some(n) = arg.strip_prefix("--concurrency=") {
            concurrency = n
                .parse()
                .with_context(|| format!("invalid --concurrency `{n}`"))?;
        } else if let Some(n) = arg.strip_prefix("--max-txs=") {
            max_txs_per_block = Some(
                n.parse()
                    .with_context(|| format!("invalid --max-txs `{n}`"))?,
            );
        } else if arg == "--help" || arg == "-h" {
            print_help();
            process::exit(0);
        } else {
            chain_id = parse_chain_id(&arg)?;
        }
    }

    Ok(Config {
        wss_url,
        chain_id,
        concurrency: concurrency.max(1),
        max_txs_per_block,
    })
}

fn print_help() {
    println!(
        "tx_listen — classify live Ethereum blocks via QuickNode WSS\n\
         \n\
         Usage: cargo run --bin tx_listen [--concurrency=N] [--max-txs=N] [chain]\n\
         \n\
         Env:\n\
           QUICKNODE_WSS_URL   WebSocket endpoint (eth_subscribe)\n\
           QUICKNODE_RPC_URL   HTTP RPC for traces + block fetch\n\
           ETH_RPC_URL         USD valuation RPC (optional)\n\
         \n\
         Defaults: ethereum mainnet, concurrency=3"
    );
}

fn parse_chain_id(value: &str) -> Result<ChainId> {
    let normalized = value.trim().to_ascii_lowercase();
    Ok(match normalized.as_str() {
        "ethereum" | "mainnet" | "eth" | "1" => ChainId::Ethereum,
        "base" | "8453" => ChainId::Base,
        "arbitrum" | "arb" | "42161" => ChainId::Arbitrum,
        "optimism" | "op" | "10" => ChainId::Optimism,
        "polygon" | "matic" | "137" => ChainId::Polygon,
        other => ChainId::Other(
            other
                .parse()
                .with_context(|| format!("unsupported chain id `{value}`"))?,
        ),
    })
}

fn load_registry(chain_id: ChainId) -> Result<RegistryResolverImpl> {
    if chain_id.as_u64() != 1 {
        return Ok(empty_registry());
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("registry")
        .join("ethereum_v1.yaml");
    let snapshot = load_registry_from_yaml(&path)
        .with_context(|| format!("load registry at {}", path.display()))?;
    Ok(RegistryResolverImpl::new(snapshot))
}

fn empty_registry() -> RegistryResolverImpl {
    RegistryResolverImpl::new(RegistrySnapshot {
        id: String::new(),
        built_at_block: 0,
        contracts: Vec::new(),
        events: Vec::new(),
        selectors: Vec::new(),
        capabilities: Vec::new(),
        asset_relations: Vec::new(),
        factories: Vec::new(),
        bridges: Vec::new(),
        aa_entrypoints: Vec::new(),
        fingerprints: Vec::new(),
    })
}

async fn post_rpc(http: &reqwest::Client, url: &str, method: &str, params: Value) -> Result<Value> {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params,
    });
    let response = http
        .post(url)
        .json(&body)
        .send()
        .await
        .context("HTTP RPC request")?
        .error_for_status()
        .context("HTTP RPC status")?
        .json::<RpcEnvelope>()
        .await
        .context("parse HTTP RPC response")?;
    if let Some(error) = response.error {
        bail!("RPC {method} failed: {}", error.message);
    }
    response.result.context(format!("RPC {method} returned no result"))
}

async fn fetch_block_tx_hashes(
    http: &reqwest::Client,
    url: &str,
    block_number: u64,
) -> Result<Vec<B256>> {
    let block = post_rpc(
        http,
        url,
        "eth_getBlockByNumber",
        json!([format!("0x{block_number:x}"), false]),
    )
    .await?;
    let txs = block
        .get("transactions")
        .and_then(Value::as_array)
        .context("block missing transactions array")?;
    let mut hashes = Vec::with_capacity(txs.len());
    for tx in txs {
        let hash_str = tx
            .as_str()
            .context("transaction entry is not a hash string")?;
        let hash = hash_str
            .parse::<B256>()
            .with_context(|| format!("invalid tx hash `{hash_str}`"))?;
        hashes.push(hash);
    }
    Ok(hashes)
}

fn parse_block_number(hex: &str) -> Result<u64> {
    let stripped = hex.strip_prefix("0x").unwrap_or(hex);
    u64::from_str_radix(stripped, 16).with_context(|| format!("invalid block number `{hex}`"))
}

fn intent_label(analysis: &TransactionAnalysis) -> String {
    format!("{:?}", analysis.intent_composition.projected_intent.kind)
}

fn format_usd_opt(amount: Option<&paralens::l6_economic::policy::FixedPointAmount>) -> String {
    format_fixed_point_amount(amount)
}

fn print_tx_line(
    block: u64,
    tx_hash: B256,
    tx_index: usize,
    tx_total: usize,
    analysis: &TransactionAnalysis,
) {
    let intent = intent_label(analysis);
    let outcome = &analysis.reconstruction.outcome;
    let economic = &analysis.economic;
    let price_snapshot = analysis.price_snapshot.as_ref();

    let actor_net = actor_after_gas_quote_value(economic, price_snapshot);
    let gas_usd = total_cost_quote_value(economic, price_snapshot);
    let motifs: Vec<String> = analysis
        .l4
        .motifs
        .iter()
        .take(3)
        .map(|m| format!("{:?}", m.kind))
        .collect();

    let flagged = analysis
        .behavioral
        .flagged_actor
        .as_ref()
        .map(|t| t.label)
        .unwrap_or("-");

    println!(
        "block={block} tx={tx_index}/{tx_total} hash={hash:#x} outcome={outcome:?} intent={intent} \
         actor_usd_after_gas={actor_net} gas_usd={gas_usd} motifs=[{motifs}] flagged={flagged} \
         {summary}",
        hash = tx_hash,
        actor_net = format_usd_opt(actor_net.as_ref()),
        gas_usd = format_usd_opt(gas_usd.as_ref()),
        motifs = motifs.join(","),
        summary = format_usd_summary(economic),
    );
}

async fn classify_block(
    rpc_http: Arc<reqwest::Client>,
    rpc_url: Arc<String>,
    provider: Arc<ChainnodesProvider>,
    registry: Arc<RegistryResolverImpl>,
    valuation_rpc_url: Arc<String>,
    chain_id: ChainId,
    block_number: u64,
    block_hash: &str,
    concurrency: usize,
    max_txs: Option<usize>,
) -> Result<()> {
    let mut tx_hashes = fetch_block_tx_hashes(rpc_http.as_ref(), &rpc_url, block_number).await?;
    if let Some(limit) = max_txs {
        tx_hashes.truncate(limit);
    }
    let tx_total = tx_hashes.len();
    if tx_total == 0 {
        println!("block={block_number} hash={block_hash} txs=0 (empty block)");
        return Ok(());
    }

    println!(
        "block={block_number} hash={block_hash} txs={tx_total} — classifying…"
    );

    let semaphore = Arc::new(Semaphore::new(concurrency));
    let mut tasks = Vec::with_capacity(tx_total);

    for (idx, tx_hash) in tx_hashes.into_iter().enumerate() {
        let permit = semaphore.clone().acquire_owned().await?;
        let provider = Arc::clone(&provider);
        let registry = Arc::clone(&registry);
        let valuation_rpc_url = Arc::clone(&valuation_rpc_url);

        tasks.push(tokio::spawn(async move {
            let _permit = permit;
            let result = analyze_transaction(
                provider.as_ref(),
                tx_hash,
                AnalyzeOptions {
                    chain_id,
                    registry: registry.as_ref(),
                    classifier_version: 1,
                    price_rpc_url: Some(valuation_rpc_url.as_str()),
                    balance_diff: None,
                    on_stage: None,
                },
            )
            .await;

            match result {
                Ok(analysis) => {
                    print_tx_line(block_number, tx_hash, idx + 1, tx_total, &analysis)
                }
                Err(err) => eprintln!(
                    "block={block_number} tx={}/{} hash={:#x} error: {err:#}",
                    idx + 1,
                    tx_total,
                    tx_hash
                ),
            }
        }));
    }

    for task in tasks {
        let _ = task.await;
    }

    println!("block={block_number} done ({tx_total} txs)");
    Ok(())
}

async fn listen_session(config: &Config, state: &AppState) -> Result<()> {
    eprintln!("connecting to {}", config.wss_url);
    let (mut ws, _) = connect_async(&config.wss_url)
        .await
        .context("WebSocket connect")?;
    eprintln!("connected — subscribing to newHeads");

    let subscribe = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "eth_subscribe",
        "params": ["newHeads"],
    });
    ws.send(Message::Text(subscribe.to_string().into()))
        .await
        .context("send eth_subscribe")?;

    let mut subscribed = false;
    while !subscribed {
        let msg = ws
            .next()
            .await
            .context("WebSocket closed before subscribe ack")??;
        if let Message::Text(text) = msg {
            let value: Value = serde_json::from_str(&text).context("parse subscribe response")?;
            if value.get("id") == Some(&json!(1)) {
                if value.get("error").is_some() {
                    bail!("eth_subscribe rejected: {text}");
                }
                let sub_id = value
                    .get("result")
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                eprintln!("subscribed (id={sub_id}) — waiting for blocks…");
                subscribed = true;
            }
        }
    }

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                eprintln!("\nshutting down");
                return Ok(());
            }
            msg = ws.next() => {
                let Some(msg) = msg else {
                    bail!("WebSocket stream ended");
                };
                let msg = msg.context("WebSocket read")?;
                if let Message::Text(text) = msg {
                    handle_notification(&text, config, state).await?;
                } else if matches!(msg, Message::Ping(_)) {
                    // tungstenite handles pong automatically
                } else if matches!(msg, Message::Close(_)) {
                    bail!("WebSocket closed by server");
                }
            }
        }
    }
}

async fn handle_notification(text: &str, config: &Config, state: &AppState) -> Result<()> {
    let value: Value = serde_json::from_str(text).context("parse subscription message")?;
    if value.get("method") != Some(&json!("eth_subscription")) {
        return Ok(());
    }

    let result = value
        .pointer("/params/result")
        .context("subscription missing result")?;
    let head: NewHead = serde_json::from_value(result.clone()).context("parse newHead")?;
    let block_number = parse_block_number(&head.number)?;

    {
        let mut last = state.last_block.lock().await;
        if *last >= block_number {
            return Ok(());
        }
        *last = block_number;
    }

    classify_block(
        Arc::clone(&state.rpc_http),
        Arc::clone(&state.rpc_url),
        Arc::clone(&state.provider),
        Arc::clone(&state.registry),
        Arc::clone(&state.valuation_rpc_url),
        config.chain_id,
        block_number,
        &head.hash,
        config.concurrency,
        config.max_txs_per_block,
    )
    .await
}

struct AppState {
    rpc_http: Arc<reqwest::Client>,
    rpc_url: Arc<String>,
    provider: Arc<ChainnodesProvider>,
    registry: Arc<RegistryResolverImpl>,
    valuation_rpc_url: Arc<String>,
    last_block: tokio::sync::Mutex<u64>,
}

async fn run() -> Result<()> {
    let config = parse_config()?;

    let quicknode_url = trace_rpc_url_from_env().context(
        "trace RPC URL required (QUICKNODE_RPC_URL, TRACE_RPC_URL, or CHAINNODES_API_KEY)",
    )?;
    let valuation_rpc_url = env::var("ETH_RPC_URL").unwrap_or_else(|_| quicknode_url.clone());

    let rpc_http = Arc::new(
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .context("build HTTP RPC client")?,
    );
    let rpc_url = Arc::new(quicknode_url.clone());

    let store = DataStore::from_env(config.chain_id, &quicknode_url, "", false, false)
        .context("open paralens datastore")?;
    let provider = Arc::new(
        ChainnodesProvider::from_env_with_store(config.chain_id, Some(store))
            .context("initialize chain provider")?,
    );
    let registry = Arc::new(load_registry(config.chain_id)?);

    let state = AppState {
        rpc_http,
        rpc_url,
        provider,
        registry,
        valuation_rpc_url: Arc::new(valuation_rpc_url),
        last_block: tokio::sync::Mutex::new(0),
    };

    eprintln!(
        "tx_listen chain={} concurrency={} wss={}",
        config.chain_id.as_u64(),
        config.concurrency,
        config.wss_url
    );

    let mut backoff = Duration::from_secs(3);
    loop {
        match listen_session(&config, &state).await {
            Ok(()) => return Ok(()),
            Err(err) => {
                eprintln!("listener error: {err:#} — reconnecting in {}s", backoff.as_secs());
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(60));
            }
        }
    }
}
