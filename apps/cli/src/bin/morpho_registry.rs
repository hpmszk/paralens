//! `morpho_registry` — build/refresh `market_registry.json` for market labels.
//!
//! Two passes, both idempotent (existing entries are merged, never dropped):
//!
//! 1. **CreateMarket scan** — every Morpho Blue market is announced by one
//!    `CreateMarket` log on the singleton. Default is a HyperSync log-only
//!    query (seconds, free tier); `--offline` instead scans the already-cached
//!    HyperSync chunks in the local datastore, costing zero network but only
//!    seeing what a prior fetch captured.
//! 2. **Symbol resolution** — `symbol()` eth_calls for every distinct
//!    loan/collateral token that has no cached symbol yet. Resolved symbols are
//!    persisted into the JSON so subsequent runs and `morpho --markets` label
//!    rendering are fully offline. Unresolvable tokens stay absent — labels
//!    degrade honestly to "unresolved", never guessed.
//!
//! Usage:
//!   morpho_registry --out tmp/morpho-blue/market_registry.json
//!                   [--offline] [--no-symbols] [--from-block N]
//!
//! Env: ENVIO_API_TOKEN + HYPERSYNC_URL (live scan), ETH_RPC_URL (symbols).

use std::path::PathBuf;
use std::process;

use alloy_primitives::{Address, B256};
use anyhow::{bail, Context, Result};
use hypersync_client::net_types::{log::LogField, query::Query, LogFilter};
use hypersync_client::{Client, StreamConfig};

use paralens::datastore::{data_dir_from_env, DataStore, HyperSyncWalletManifest};
use paralens::morpho::{
    create_metamorpho_topic0, MarketRegistry, VaultRegistry, CREATE_MARKET_TOPIC0,
    METAMORPHO_FACTORY_ADDRESSES, MORPHO_BLUE_ADDRESS,
};
use paralens::reconstruction::attribution::types::AttributedLog;
use paralens::reconstruction::ingestion::ChainId;

const DEFAULT_HYPERSYNC_URL: &str = "https://eth-traces.hypersync.xyz";
/// Morpho Blue deployment block on Ethereum mainnet (first CreateMarket ≥ here).
const MORPHO_DEPLOY_BLOCK: u64 = 18883124;
/// `symbol()` selector.
const SYMBOL_SELECTOR: [u8; 4] = [0x95, 0xd8, 0x9b, 0x41];

struct Args {
    out: PathBuf,
    offline: bool,
    symbols: bool,
    from_block: u64,
}

fn parse_args() -> Result<Args> {
    let mut out = None;
    let mut offline = false;
    let mut symbols = true;
    let mut from_block = MORPHO_DEPLOY_BLOCK;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = Some(PathBuf::from(it.next().context("--out needs a path")?)),
            "--offline" => offline = true,
            "--no-symbols" => symbols = false,
            "--from-block" => {
                from_block = it
                    .next()
                    .context("--from-block needs a number")?
                    .parse()
                    .context("invalid --from-block")?
            }
            "-h" | "--help" => {
                eprintln!(
                    "morpho_registry --out <market_registry.json> [--offline] [--no-symbols] [--from-block N]\n\
                     \n\
                     Scans Morpho Blue CreateMarket logs (HyperSync; --offline uses the\n\
                     local datastore cache) and resolves token symbols via ETH_RPC_URL,\n\
                     merging into an existing registry at --out when present."
                );
                process::exit(0);
            }
            other => bail!("unexpected argument `{other}`"),
        }
    }
    Ok(Args {
        out: out.context("--out <market_registry.json> is required")?,
        offline,
        symbols,
        from_block,
    })
}

fn main() {
    dotenvy::dotenv().ok();
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        process::exit(1);
    }
}

#[tokio::main]
async fn run() -> Result<()> {
    let args = parse_args()?;

    let mut registry = if args.out.exists() {
        let existing = MarketRegistry::load_json(&args.out)
            .with_context(|| format!("load existing {}", args.out.display()))?;
        eprintln!(
            "morpho_registry: merging into existing registry ({} market(s), {} symbol(s))",
            existing.markets.len(),
            existing.tokens.len()
        );
        existing
    } else {
        MarketRegistry::new()
    };
    let before = registry.markets.len();

    if args.offline {
        scan_cached_chunks(&mut registry).await?;
    } else {
        scan_hypersync(&mut registry, args.from_block).await?;
    }
    eprintln!(
        "morpho_registry: {} market(s) indexed ({} new)",
        registry.markets.len(),
        registry.markets.len() - before
    );

    if args.symbols {
        resolve_symbols(&mut registry).await?;
    }

    let unresolved = registry.unresolved_tokens().len();
    registry.save_json(&args.out)?;
    eprintln!(
        "morpho_registry: wrote {} — {} market(s), {} token symbol(s), {} token(s) unresolved",
        args.out.display(),
        registry.markets.len(),
        registry.tokens.len(),
        unresolved
    );

    // Vault discovery: CreateMetaMorpho factory logs → vault_registry.json
    // (sibling of the market registry). Offline chunks are scoped to the
    // singleton and never carry factory logs, so this pass is live-only.
    if args.offline {
        eprintln!(
            "morpho_registry: skipping vault scan (--offline; cached chunks hold singleton logs only)"
        );
        return Ok(());
    }
    let vaults_out = args
        .out
        .parent()
        .map(|dir| dir.join("vault_registry.json"))
        .unwrap_or_else(|| PathBuf::from("vault_registry.json"));
    let mut vaults = if vaults_out.exists() {
        VaultRegistry::load_json(&vaults_out)
            .with_context(|| format!("load existing {}", vaults_out.display()))?
    } else {
        VaultRegistry::new()
    };
    let before = vaults.vaults.len();
    scan_vaults_hypersync(&mut vaults, args.from_block).await?;
    vaults.save_json(&vaults_out)?;
    eprintln!(
        "morpho_registry: wrote {} — {} vault(s) indexed ({} new)",
        vaults_out.display(),
        vaults.vaults.len(),
        vaults.vaults.len() - before
    );
    Ok(())
}

// ── CreateMarket scan: live HyperSync log-only query ────────────────────────

async fn scan_hypersync(registry: &mut MarketRegistry, from_block: u64) -> Result<()> {
    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;
    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_HYPERSYNC_URL.to_string());
    let client = Client::builder().url(&url).api_token(api_token).build()?;

    let query = Query::new()
        .from_block(from_block)
        .where_logs(
            LogFilter::all()
                .and_address([MORPHO_BLUE_ADDRESS])?
                .and_topic0([CREATE_MARKET_TOPIC0])?,
        )
        .select_log_fields([
            LogField::Address,
            LogField::Topic0,
            LogField::Topic1,
            LogField::Topic2,
            LogField::Topic3,
            LogField::Data,
            LogField::LogIndex,
        ]);

    eprintln!(
        "morpho_registry: HyperSync CreateMarket scan endpoint={url} from_block={from_block}"
    );
    let mut receiver = client
        .stream(query, StreamConfig::default())
        .await
        .context("hypersync stream")?;
    let mut logs_seen = 0usize;
    while let Some(chunk) = receiver.recv().await {
        let chunk = chunk.context("hypersync stream chunk")?;
        for log in chunk.data.logs.iter().flatten() {
            logs_seen += 1;
            if let Some(l) = to_attributed(log) {
                registry.ingest_create_market(&l);
            }
        }
    }
    eprintln!("morpho_registry: scan complete ({logs_seen} CreateMarket log(s) seen)");
    Ok(())
}

// ── CreateMetaMorpho scan: live HyperSync log-only query on the factories ───

async fn scan_vaults_hypersync(registry: &mut VaultRegistry, from_block: u64) -> Result<()> {
    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;
    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_HYPERSYNC_URL.to_string());
    let client = Client::builder().url(&url).api_token(api_token).build()?;

    let topic0 = format!("{:#x}", create_metamorpho_topic0());
    let query = Query::new()
        .from_block(from_block)
        .where_logs(
            LogFilter::all()
                .and_address(METAMORPHO_FACTORY_ADDRESSES)?
                .and_topic0([topic0.as_str()])?,
        )
        .select_log_fields([
            LogField::Address,
            LogField::Topic0,
            LogField::Topic1,
            LogField::Topic2,
            LogField::Topic3,
            LogField::Data,
            LogField::LogIndex,
        ]);

    eprintln!(
        "morpho_registry: HyperSync CreateMetaMorpho scan endpoint={url} from_block={from_block}"
    );
    let mut receiver = client
        .stream(query, StreamConfig::default())
        .await
        .context("hypersync stream")?;
    let mut logs_seen = 0usize;
    while let Some(chunk) = receiver.recv().await {
        let chunk = chunk.context("hypersync stream chunk")?;
        for log in chunk.data.logs.iter().flatten() {
            logs_seen += 1;
            if let Some(l) = to_attributed(log) {
                registry.ingest_create_metamorpho(&l);
            }
        }
    }
    eprintln!("morpho_registry: vault scan complete ({logs_seen} CreateMetaMorpho log(s) seen)");
    Ok(())
}

// ── CreateMarket scan: cached datastore chunks (offline) ────────────────────

async fn scan_cached_chunks(registry: &mut MarketRegistry) -> Result<()> {
    let store = DataStore::from_env(ChainId::Ethereum, "offline", "offline", false, false)
        .context("open local datastore")?;
    let index_dir = data_dir_from_env().join("hypersync/ethereum/wallet_index");
    let entries = std::fs::read_dir(&index_dir)
        .with_context(|| format!("read {} (run a fetch first?)", index_dir.display()))?;

    let mut scanned_queries = 0usize;
    for entry in entries.flatten() {
        let query_id = entry.file_name().to_string_lossy().to_string();
        let Some(manifest): Option<HyperSyncWalletManifest> =
            store.load_hypersync_wallet_manifest(&query_id).await?
        else {
            continue;
        };
        // Only enrichment fetches carry logs; the Morpho singleton is the scope.
        if manifest.kind != "wallet_enrichment"
            || !manifest.address.eq_ignore_ascii_case(MORPHO_BLUE_ADDRESS)
        {
            continue;
        }
        scanned_queries += 1;
        let indices = store.list_hypersync_chunk_indices(&query_id).await?;
        eprintln!(
            "morpho_registry: scanning cached query {query_id} ({} chunk(s), blocks {}..{})",
            indices.len(),
            manifest.from_block,
            manifest
                .to_block_excl
                .map(|b| b.to_string())
                .unwrap_or_else(|| "tip".into())
        );
        for idx in indices {
            let Some(chunk) = store.load_hypersync_chunk(&query_id, idx).await? else {
                continue;
            };
            for log in chunk.logs.iter().flatten() {
                if let Some(l) = to_attributed(log) {
                    registry.ingest_create_market(&l);
                }
            }
        }
    }
    if scanned_queries == 0 {
        bail!(
            "no cached Morpho enrichment fetches found under {} — run fetch_wallet on the singleton first, or drop --offline",
            index_dir.display()
        );
    }
    Ok(())
}

fn to_attributed(log: &hypersync_client::simple_types::Log) -> Option<AttributedLog> {
    let address = Address::from_slice(log.address.as_ref()?.as_ref());
    let topics = log
        .topics
        .iter()
        .flatten()
        .map(|t| B256::from_slice(t.as_ref()))
        .collect();
    Some(AttributedLog {
        log_index: log
            .log_index
            .map(|i| u64::from(i).min(u32::MAX as u64) as u32)
            .unwrap_or(0),
        frame_index: 0,
        address,
        topics,
        data: log.data.as_ref().map(|d| d.as_ref().to_vec()).unwrap_or_default(),
    })
}

// ── Symbol resolution: `symbol()` eth_calls, persisted into the registry ────

async fn resolve_symbols(registry: &mut MarketRegistry) -> Result<()> {
    let pending = registry.unresolved_tokens();
    if pending.is_empty() {
        eprintln!("morpho_registry: all token symbols already cached");
        return Ok(());
    }
    let rpc_url = std::env::var("ETH_RPC_URL")
        .context("ETH_RPC_URL not set (needed for symbol() calls; use --no-symbols to skip)")?;
    let client = reqwest::Client::new();
    eprintln!(
        "morpho_registry: resolving {} token symbol(s) via {rpc_url}",
        pending.len()
    );

    let mut resolved = 0usize;
    for token in pending {
        match eth_call_symbol(&client, &rpc_url, token).await {
            Ok(Some(symbol)) => {
                registry.tokens.insert(token, symbol);
                resolved += 1;
            }
            Ok(None) => {}
            Err(e) => eprintln!("morpho_registry: symbol({token:#x}) failed: {e:#}"),
        }
    }
    eprintln!("morpho_registry: {resolved} symbol(s) resolved");
    Ok(())
}

async fn eth_call_symbol(
    client: &reqwest::Client,
    rpc_url: &str,
    token: Address,
) -> Result<Option<String>> {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "eth_call",
        "params": [
            { "to": format!("{token:#x}"), "data": format!("0x{}", hex::encode(SYMBOL_SELECTOR)) },
            "latest"
        ]
    });
    let value: serde_json::Value = client
        .post(rpc_url)
        .json(&body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    if value.get("error").is_some() {
        // Reverting symbol() (non-ERC20, weird proxy) — honestly unresolved.
        return Ok(None);
    }
    let Some(result) = value["result"].as_str() else {
        return Ok(None);
    };
    let bytes = hex::decode(result.strip_prefix("0x").unwrap_or(result))?;
    Ok(decode_symbol(&bytes))
}

/// Decode a `symbol()` return: ABI dynamic string, or the legacy bytes32 form
/// (MKR-style). Rejects empty/garbage so a bad decode never becomes a label.
fn decode_symbol(bytes: &[u8]) -> Option<String> {
    let text = if bytes.len() >= 64 {
        // Dynamic string: word0 = offset, word[offset] = len, then the bytes.
        let offset = usize::try_from(u64::from_be_bytes(bytes[24..32].try_into().ok()?)).ok()?;
        let len_word = bytes.get(offset..offset + 32)?;
        let len = usize::try_from(u64::from_be_bytes(len_word[24..32].try_into().ok()?)).ok()?;
        let data = bytes.get(offset + 32..offset + 32 + len)?;
        String::from_utf8(data.to_vec()).ok()?
    } else if bytes.len() == 32 {
        // bytes32: right-padded with zeros.
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(32);
        String::from_utf8(bytes[..end].to_vec()).ok()?
    } else {
        return None;
    };
    let text = text.trim();
    if text.is_empty()
        || text.len() > 32
        || !text.chars().all(|c| c.is_ascii_graphic() || c == ' ')
    {
        return None;
    }
    Some(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::decode_symbol;

    fn abi_string(s: &str) -> Vec<u8> {
        let mut out = vec![0u8; 32];
        out[31] = 32; // offset
        let mut len_word = [0u8; 32];
        len_word[24..].copy_from_slice(&(s.len() as u64).to_be_bytes());
        out.extend_from_slice(&len_word);
        let mut data = s.as_bytes().to_vec();
        data.resize(s.len().div_ceil(32) * 32, 0);
        out.extend_from_slice(&data);
        out
    }

    #[test]
    fn decodes_dynamic_string_symbol() {
        assert_eq!(decode_symbol(&abi_string("wstETH")).as_deref(), Some("wstETH"));
    }

    #[test]
    fn decodes_bytes32_symbol() {
        let mut b = [0u8; 32];
        b[..3].copy_from_slice(b"MKR");
        assert_eq!(decode_symbol(&b).as_deref(), Some("MKR"));
    }

    #[test]
    fn rejects_empty_and_garbage() {
        assert_eq!(decode_symbol(&[0u8; 32]), None);
        assert_eq!(decode_symbol(&[]), None);
        let mut b = [0u8; 32];
        b[0] = 0xff;
        assert_eq!(decode_symbol(&b), None);
    }
}
