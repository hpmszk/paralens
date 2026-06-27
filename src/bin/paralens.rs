use std::env;
use std::io::Write;
use std::process;

use alloy_primitives::{Address, B256};
use anyhow::{bail, Context, Result};
use paralens::analysis::{analyze_transaction, AnalyzeOptions};
use paralens::datastore::DataStore;
use paralens::economic_valuation::{
    actor_after_gas_quote_value, asset_display_map, format_asset_quantity,
    format_fixed_point_amount, realized_pnl_net_quote_value,
    realized_pnl_total_gross_quote_value, subject_cost_quote_value, subject_quote_value,
    total_cost_quote_value,
};
use paralens::l6_economic::TransactionEconomicOutcome;
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::reconstruction::{ChainId, ChainProvider, ChainnodesProvider};
use paralens::registry::{load_registry_from_yaml, RegistryResolverImpl, RegistrySnapshot};

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error:#}");
        process::exit(1);
    }
}

fn progress(stage: &'static str) {
    eprintln!("… {stage}");
    let _ = std::io::stderr().flush();
}

fn empty_registry_resolver() -> RegistryResolverImpl {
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

async fn run() -> Result<()> {
    dotenvy::dotenv().ok();
    // #region agent log
    {
        use paralens::agent_debug;
        agent_debug::log(
            "H0",
            "paralens.rs:run",
            "startup: dotenv loaded",
            serde_json::json!({}),
        );
    }
    // #endregion
    let args = Args::parse(env::args().skip(1))?;
    // #region agent log
    {
        use paralens::agent_debug;
        agent_debug::log(
            "H0",
            "paralens.rs:run",
            "args parsed",
            serde_json::json!({
                "tx": format!("{:#x}", args.tx_hash),
                "chain": args.chain_id.as_u64(),
            }),
        );
    }
    // #endregion
    // The transaction-intelligence engine sources ALL tx data (tx, trace,
    // prestate, logs) from QuickNode only. HyperSync belongs to the wallet
    // engine (`bin/fetch_wallet`) and is intentionally not wired here.
    let quicknode_url = trace_rpc_url_from_env().context(
        "trace RPC URL required (QUICKNODE_RPC_URL, TRACE_RPC_URL, or CHAINNODES_API_KEY)",
    )?;
    let valuation_rpc_url =
        std::env::var("ETH_RPC_URL").unwrap_or_else(|_| quicknode_url.clone());
    // No HyperSync URL: the tx engine never issues HyperSync queries, so the
    // datastore's HyperSync cache path is unused (empty string keeps it inert).
    let store = DataStore::from_env(args.chain_id, &quicknode_url, "", false, false)
        .context("open paralens datastore")?;
    // #region agent log
    {
        use paralens::agent_debug;
        agent_debug::log(
            "H3",
            "paralens.rs:run",
            "datastore opened",
            serde_json::json!({ "data_dir": store.root().display().to_string() }),
        );
    }
    // #endregion
    let provider = ChainnodesProvider::from_env_with_store(args.chain_id, Some(store))
        .context("failed to initialize provider")?;
    // #region agent log
    {
        use paralens::agent_debug;
        agent_debug::log(
            "H0",
            "paralens.rs:run",
            "provider initialized",
            serde_json::json!({ "provider": format!("{:?}", provider.provider_id()) }),
        );
    }
    // #endregion
    let registry = if args.empty_registry {
        empty_registry_resolver()
    } else {
        load_default_registry(args.chain_id)?
    };
    // #region agent log
    {
        use paralens::agent_debug;
        agent_debug::log(
            "H1",
            "paralens.rs:run",
            "stage start: fetch_prestate_diff",
            serde_json::json!({ "tx": format!("{:#x}", args.tx_hash) }),
        );
    }
    // #endregion
    progress("fetching prestate balance diff (debug_traceTransaction, may take 1–2 min on cold cache)");
    let balance_diff = match provider.fetch_prestate_diff(args.tx_hash).await {
        Ok(diff) => diff,
        Err(err) => {
            eprintln!("warning: prestateTracer unavailable: {err}");
            None
        }
    };
    // #region agent log
    {
        use paralens::agent_debug;
        agent_debug::log(
            "H1",
            "paralens.rs:run",
            "stage done: fetch_prestate_diff",
            serde_json::json!({ "has_diff": balance_diff.is_some() }),
        );
    }
    // #endregion
    // #region agent log
    {
        use paralens::agent_debug;
        agent_debug::log(
            "H2",
            "paralens.rs:run",
            "stage start: analyze_transaction",
            serde_json::json!({}),
        );
    }
    // #endregion
    progress("analyzing transaction (trace + L0–L6 pipeline)");
    let analysis = analyze_transaction(
        &provider,
        args.tx_hash,
        AnalyzeOptions {
            chain_id: args.chain_id,
            registry: &registry,
            classifier_version: 1,
            price_rpc_url: Some(&valuation_rpc_url),
            balance_diff,
            on_stage: Some(&progress),
        },
    )
    .await?;

    if let Some(dir) = &args.dump_fixture {
        dump_fixture(dir, &provider, args.tx_hash, args.chain_id, &analysis).await?;
        println!("fixture written to {}", dir.display());
        println!("review {}/expected.json before committing", dir.display());
        return Ok(());
    }

    if matches!(args.mode, OutputMode::ReportJson) {
        let report = paralens::presentation::tx_report::tx_report(
            &analysis,
            args.chain_id.as_u64(),
            &registry,
        );
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    let block_number = analysis.reconstruction.block_number;
    let reconstruction = &analysis.reconstruction;
    let evidence = &analysis.evidence;
    let tvfg = &analysis.tvfg;
    let l3 = &analysis.l3;
    let l4_meaning = &analysis.l4;
    let intents = &analysis.intents;
    let price_snapshot = analysis.price_snapshot.as_ref();
    let economic_outcome = &analysis.economic;
    let asset_display = asset_display_map(args.chain_id.as_u64(), &evidence);

    println!("=== Reconstruction (L0) ===");
    println!("tx={:#x}", args.tx_hash);
    println!("block_number={block_number}");
    println!("outcome={:?}", reconstruction.outcome);
    println!("gas={:?}", reconstruction.gas);

    println!("\n=== L1 Evidence ===");
    println!("economic_movements={}", evidence.movements.economic.len());
    println!(
        "non_economic_movements={}",
        evidence.movements.non_economic.len()
    );
    println!("execution_frames={}", evidence.frames.len());
    println!("attributed_logs={}", evidence.logs.len());
    println!("non_value_events={}", evidence.non_value_events.len());

    println!("\n=== L2 TVFG ===");
    // dbg!(&tvfg);
    println!("tvfg_edges={}", tvfg.edges.len());
    println!("tvfg_nodes={}", tvfg.nodes.len());
    println!("\n=== L3 Structure ===");
    // dbg!(&l3);
    println!("scopes={}", l3.scopes.scopes.len());
    println!("primitives={}", l3.primitives.len());

    for p in &l3.primitives {
        println!("  - {:?} scope_id={:?}", p.kind, p.scope_id);
    }

    println!("\n=== L4 Meaning ===");
    println!("motifs={}", l4_meaning.motifs.len());
    for m in &l4_meaning.motifs {
        println!(
            "  motif id={} kind={:?} status={:?} scope_id={:?}",
            m.id, m.kind, m.status, m.scope_id
        );
    }
    println!("edge_coverage_scopes={}", l4_meaning.edge_coverage.len());
    println!(
        "l4_quality structural_motifs_without_registry={} unsupported={:?}",
        l4_meaning.quality.structural_motifs_without_registry,
        l4_meaning.quality.unsupported_reasons
    );
    println!("\n=== L5 Intent Composition ===");
    println!("intents={}", intents.len());
    for intent in intents {
        println!(
            "  intent id={} kind={:?} status={:?} confidence={:?} actor={:?} primary={:?} secondary={:?}",
            intent.id,
            intent.kind,
            intent.status,
            intent.confidence,
            intent.actor,
            intent.primary_motifs,
            intent.secondary_motifs
        );
    }

    print_clean_economic_outcome(
        &economic_outcome,
        price_snapshot,
        &asset_display,
    );

    print_behavioral_signals(&analysis.behavioral);

    Ok(())
}

/// `format!("{:?}")` truncated to the leading enum variant name.
fn variant_name<T: std::fmt::Debug>(value: &T) -> String {
    let dbg = format!("{value:?}");
    dbg.split(|c: char| c == '(' || c == '{' || c == ' ')
        .next()
        .unwrap_or(&dbg)
        .to_string()
}

fn chain_slug(chain_id: ChainId) -> String {
    match chain_id {
        ChainId::Ethereum => "ethereum".to_string(),
        ChainId::Base => "base".to_string(),
        ChainId::Arbitrum => "arbitrum".to_string(),
        ChainId::Optimism => "optimism".to_string(),
        ChainId::Polygon => "polygon".to_string(),
        ChainId::Other(id) => id.to_string(),
    }
}

/// Mint a hermetic corpus fixture from a (cached or live) run: writes the L0
/// inputs (`tx.json`, `trace.json`) plus a pre-filled `expected.json` for the
/// engineer to review/trim. See `tests/corpus/main.rs` and `CLAUDE.md`.
async fn dump_fixture<P: ChainProvider>(
    dir: &std::path::Path,
    provider: &P,
    tx_hash: B256,
    chain_id: ChainId,
    analysis: &paralens::analysis::TransactionAnalysis,
) -> Result<()> {
    std::fs::create_dir_all(dir)
        .with_context(|| format!("create fixture dir {}", dir.display()))?;

    let raw = provider
        .fetch_transaction(tx_hash)
        .await
        .context("fetch raw transaction for fixture")?;
    let trace = provider
        .fetch_trace(tx_hash)
        .await
        .context("fetch trace for fixture")?;

    std::fs::write(dir.join("tx.json"), serde_json::to_vec_pretty(&raw)?)
        .context("write tx.json")?;
    std::fs::write(dir.join("trace.json"), serde_json::to_vec_pretty(&trace)?)
        .context("write trace.json")?;

    let intent = &analysis.intent_composition.projected_intent;
    let primary_motifs: Vec<String> = analysis
        .l4
        .motifs
        .iter()
        .filter(|m| intent.primary_motifs.contains(&m.id))
        .map(|m| variant_name(&m.kind))
        .collect();
    let signer = analysis.evidence.tx.from;
    let actor_flagged = intent
        .actor
        .map(|a| paralens::registry::flagged::is_flagged(&format!("{a:#x}")))
        .unwrap_or(false);
    let actor_ne_signer = intent.actor.map(|act| act != signer).unwrap_or(false);

    let expected = serde_json::json!({
        "tx_hash": format!("{tx_hash:#x}"),
        "chain": chain_slug(chain_id),
        "category": "unknown",
        "intent_kind": variant_name(&intent.kind),
        "primary_motifs": primary_motifs,
        "flagged_actor": actor_flagged,
        "actor_ne_signer": actor_ne_signer,
        "notes": "AUTO-GENERATED by --dump-fixture; review category/expectations before committing"
    });
    std::fs::write(
        dir.join("expected.json"),
        serde_json::to_vec_pretty(&expected)?,
    )
    .context("write expected.json")?;

    Ok(())
}

fn print_behavioral_signals(signals: &paralens::analysis::BehavioralSignals) {
    println!("\n=== Behavioral Signals ===");
    let flagged_str = |tag: &Option<paralens::registry::FlaggedTag>| {
        tag.map(|t| format!("{} [{}] ({})", t.label, t.category.as_str(), t.source))
            .unwrap_or_else(|| "none".into())
    };
    println!("flagged_actor={}", flagged_str(&signals.flagged_actor));
    println!(
        "flagged_counterparty={}",
        flagged_str(&signals.flagged_counterparty)
    );
    println!(
        "top_level_selector={}",
        signals
            .top_level_selector
            .map(|s| format!("0x{}", hex::encode(s)))
            .unwrap_or_else(|| "none".into())
    );
    println!(
        "contracts_created={} {:?}",
        signals.contracts_created.len(),
        signals
            .contracts_created
            .iter()
            .map(|a| format!("{a:#x}"))
            .collect::<Vec<_>>()
    );
    println!("distinct_venues_touched={}", signals.distinct_venues_touched);
    println!("received_only={}", signals.received_only);
}

fn print_clean_economic_outcome(
    outcome: &TransactionEconomicOutcome,
    price_snapshot: Option<&paralens::l6_economic::PriceSnapshot>,
    asset_display: &std::collections::BTreeMap<paralens::l2_ledger::tvfg::LaneId, paralens::economic_valuation::AssetDisplay>,
) {
    println!("\n=== L6 Economic Outcome ===");
    let actor = outcome.subject;
    println!("actor={}", actor.map(format_address).unwrap_or_else(|| "unknown".into()));
    println!("classification_scope=single_transaction");

    if let Some(actor) = actor {
        let before_gas = subject_quote_value(outcome, actor);
        let actor_gas = subject_cost_quote_value(outcome, price_snapshot, actor);
        let tx_gas = total_cost_quote_value(outcome, price_snapshot);
        let after_gas = actor_after_gas_quote_value(outcome, price_snapshot);
        let has_unpriced_actor_assets = actor_has_unpriced_assets(outcome, actor);
        let priced_count = priced_asset_count(outcome, actor);
        println!(
            "actor_usd_before_gas={}",
            format_usd_net(before_gas.as_ref(), has_unpriced_actor_assets, priced_count)
        );
        println!("tx_gas_usd={}", format_usd(tx_gas.as_ref()));
        if actor_gas.is_none() && tx_gas.is_some() {
            println!("actor_gas_attribution=not_charged_to_actor");
        }
        println!(
            "actor_usd_after_gas={}",
            format_usd_net(after_gas.as_ref(), has_unpriced_actor_assets, priced_count)
        );
    } else {
        println!("actor_usd_before_gas=unavailable");
        println!("gas_usd=unavailable");
        println!("actor_usd_after_gas=unavailable");
    }

    // Scope the priced/total counts to the actor's distinct assets so the CLI
    // agrees with the actor-scoped figures the presentation/TUI layer shows,
    // rather than counting every participant node's deltas globally.
    let (actor_priced, actor_total) = actor
        .and_then(|actor| priced_asset_count(outcome, actor))
        .unwrap_or((outcome.priced_deltas.len(), outcome.inventory_deltas.len()));
    println!(
        "valuation={} priced_deltas={}/{}",
        valuation_label(price_snapshot.is_some(), actor_priced, actor_total),
        actor_priced,
        actor_total
    );

    if let Some(actor) = actor {
        println!("\nActor inventory deltas:");
        let actor_deltas: Vec<_> = outcome
            .inventory_deltas
            .iter()
            .filter(|delta| delta.subject == actor)
            .collect();
        if actor_deltas.is_empty() {
            println!("  none");
        }
        for delta in actor_deltas {
            let display = asset_display.get(&delta.asset);
            let label = display
                .map(|display| display.label.as_str())
                .unwrap_or("UNKNOWN_ASSET");
            let decimals = display
                .and_then(|display| display.decimals)
                .or_else(|| {
                    price_snapshot
                        .and_then(|snapshot| snapshot.price_for(delta.asset))
                        .map(|price| price.asset_decimals)
                });
            let quantity = format_asset_quantity(
                delta.quantity,
                decimals,
                8,
            );
            let sign = if delta.signed_quantity.is_negative() { "-" } else { "+" };
            let usd = outcome
                .priced_deltas
                .iter()
                .find(|priced| {
                    priced.inventory_delta.subject == delta.subject
                        && priced.inventory_delta.asset == delta.asset
                })
                .and_then(|priced| priced.quote_value.as_ref());
            // Show the on-chain price provenance: source + confidence tier when
            // priced, or the typed failure reason when not.
            let provenance = price_snapshot
                .and_then(|snapshot| {
                    snapshot
                        .price_for(delta.asset)
                        .map(|price| {
                            format!(" [{:?} via {}]", price.confidence, price.source_id)
                        })
                        .or_else(|| {
                            snapshot
                                .failure_for(delta.asset)
                                .map(|reason| format!(" [unpriced: {reason}]"))
                        })
                })
                .unwrap_or_default();
            println!(
                "  {sign}{quantity} {label}  usd={}{provenance}",
                format_usd(usd)
            );
        }
    }

    if !outcome.position_deltas.is_empty() {
        println!("\nPosition effects:");
        for delta in &outcome.position_deltas {
            println!("  {:?} {:?}", delta.effect, delta.key.kind);
        }
    }

    if !outcome.structural_profit.is_empty() {
        let actor_profit_count = actor
            .map(|actor| {
                outcome
                    .structural_profit
                    .iter()
                    .filter(|profit| profit.beneficiary == actor)
                    .count()
            })
            .unwrap_or(0);
        println!(
            "\nStructural profit: {} token-native claim(s), {} attributed to actor",
            outcome.structural_profit.len(),
            actor_profit_count
        );
        println!("  note: structural profit is not realized accounting PnL");
    }

    let missing_assets = missing_price_labels(outcome, asset_display);
    if !missing_assets.is_empty() {
        println!("\nUnpriced assets:");
        for asset in missing_assets {
            println!("  {asset}");
        }
    }

    println!("\nAccounting claims:");
    if outcome.realized_pnl.is_empty() {
        println!("  realized_pnl=unsupported_requires_multi_transaction_state");
    } else {
        let gross = realized_pnl_total_gross_quote_value(outcome, price_snapshot);
        let net = realized_pnl_net_quote_value(outcome, price_snapshot);
        println!(
            "  realized_pnl=atomic_closed_cycle gross_usd={} net_usd={}",
            format_usd(gross.as_ref()),
            format_usd(net.as_ref())
        );
        for entry in &outcome.realized_pnl {
            let display = asset_display.get(&entry.profit_asset);
            let label = display
                .map(|display| display.label.as_str())
                .unwrap_or("UNKNOWN_ASSET");
            let decimals = display.and_then(|display| display.decimals).or_else(|| {
                price_snapshot
                    .and_then(|snapshot| snapshot.price_for(entry.profit_asset))
                    .map(|price| price.asset_decimals)
            });
            let quantity = format_asset_quantity(entry.gross_amount, decimals, 8);
            println!(
                "    +{quantity} {label} to {}",
                format_address(entry.beneficiary)
            );
        }
    }
    println!("  unrealized_pnl=unsupported_requires_multi_transaction_state");
}

fn actor_has_unpriced_assets(outcome: &TransactionEconomicOutcome, actor: Address) -> bool {
    outcome.inventory_deltas.iter().any(|delta| {
        delta.subject == actor
            && !outcome.priced_deltas.iter().any(|priced| {
                priced.inventory_delta.subject == actor
                    && priced.inventory_delta.asset == delta.asset
            })
    })
}

fn valuation_label(has_snapshot: bool, priced: usize, total: usize) -> &'static str {
    if !has_snapshot {
        "token_delta_only"
    } else if priced == total {
        "full_usd_snapshot"
    } else {
        "partial_usd_snapshot"
    }
}

fn missing_price_labels(
    outcome: &TransactionEconomicOutcome,
    asset_display: &std::collections::BTreeMap<paralens::l2_ledger::tvfg::LaneId, paralens::economic_valuation::AssetDisplay>,
) -> Vec<String> {
    let mut labels = std::collections::BTreeSet::new();
    for refusal in &outcome.refusals {
        if refusal.reason != paralens::l6_economic::EconomicRefusalReason::MissingPinnedPrice {
            continue;
        }
        let Some(asset) = refusal.asset else {
            continue;
        };
        labels.insert(
            asset_display
                .get(&asset)
                .map(|display| display.label.clone())
                .unwrap_or_else(|| format!("{asset:?}")),
        );
    }
    labels.into_iter().collect()
}

fn format_usd(amount: Option<&paralens::l6_economic::policy::FixedPointAmount>) -> String {
    match amount {
        Some(amount) => format!("${}", format_fixed_point_amount(Some(amount))),
        None => "unpriced".into(),
    }
}

fn format_usd_net(
    amount: Option<&paralens::l6_economic::policy::FixedPointAmount>,
    has_unpriced_actor_assets: bool,
    priced_count: Option<(usize, usize)>,
) -> String {
    if has_unpriced_actor_assets {
        let count_label = priced_count
            .map(|(p, t)| format!(" ({p}/{t} tokens priced)"))
            .unwrap_or_default();
        match amount {
            Some(amount) => format!(
                "{}{count_label}",
                format_usd(Some(amount)),
            ),
            None => format!("unavailable_missing_prices{count_label}"),
        }
    } else {
        format_usd(amount)
    }
}

fn priced_asset_count(
    outcome: &TransactionEconomicOutcome,
    actor: Address,
) -> Option<(usize, usize)> {
    let total: std::collections::BTreeSet<_> = outcome
        .inventory_deltas
        .iter()
        .filter(|d| d.subject == actor)
        .map(|d| d.asset)
        .collect();
    let priced: std::collections::BTreeSet<_> = outcome
        .priced_deltas
        .iter()
        .filter(|p| p.inventory_delta.subject == actor)
        .map(|p| p.inventory_delta.asset)
        .collect();
    if total.is_empty() {
        None
    } else {
        Some((priced.len(), total.len()))
    }
}

fn format_address(address: Address) -> String {
    address.to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputMode {
    /// Per-layer diagnostic dump (default, unchanged).
    Diagnostic,
    /// Canonical single-transaction `TxReport` as pretty JSON.
    ReportJson,
}

#[derive(Debug)]
struct Args {
    tx_hash: B256,
    chain_id: ChainId,
    empty_registry: bool,
    mode: OutputMode,
    /// When set, write a corpus fixture (`tx.json`/`trace.json`/`expected.json`)
    /// to this directory instead of printing the diagnostic dump.
    dump_fixture: Option<std::path::PathBuf>,
}

impl Args {
    fn parse<I>(mut args: I) -> Result<Self>
    where
        I: Iterator<Item = String>,
    {
        let mut tx_hash = None;
        let mut chain_id = ChainId::Ethereum;
        let mut empty_registry = false;
        let mut mode = OutputMode::Diagnostic;
        let mut dump_fixture = None;

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--empty-registry" => {
                    empty_registry = true;
                }
                "--dump-fixture" => {
                    let value = args
                        .next()
                        .context("--dump-fixture requires a directory path")?;
                    dump_fixture = Some(std::path::PathBuf::from(value));
                }
                _ if arg.starts_with("--dump-fixture=") => {
                    let value = arg.split_once('=').map(|(_, v)| v).unwrap_or_default();
                    dump_fixture = Some(std::path::PathBuf::from(value));
                }
                "--report" => {
                    mode = OutputMode::ReportJson;
                }
                "--format" => {
                    let value = args
                        .next()
                        .context("--format requires a value (json)")?;
                    mode = parse_output_mode(&value)?;
                }
                _ if arg.starts_with("--format=") => {
                    let value = arg.split_once('=').map(|(_, v)| v).unwrap_or_default();
                    mode = parse_output_mode(value)?;
                }
                "--chain" => {
                    let value = args
                        .next()
                        .context("--chain requires a value, e.g. --chain ethereum or --chain 1")?;
                    chain_id = parse_chain_id(&value)?;
                }
                _ if arg.starts_with("--chain=") => {
                    let value = arg
                        .split_once('=')
                        .map(|(_, value)| value)
                        .unwrap_or_default();
                    chain_id = parse_chain_id(value)?;
                }
                _ if arg.starts_with('-') => bail!("unknown flag `{arg}`"),
                _ => {
                    if tx_hash
                        .replace(arg.parse().context("invalid tx hash")?)
                        .is_some()
                    {
                        bail!("only one transaction hash may be provided");
                    }
                }
            }
        }

        let tx_hash = tx_hash.context(
            "usage: paralens [--empty-registry] [--chain <chain>] [--report | --format json] <tx_hash>",
        )?;
        Ok(Self {
            tx_hash,
            chain_id,
            empty_registry,
            mode,
            dump_fixture,
        })
    }
}

fn parse_output_mode(value: &str) -> Result<OutputMode> {
    match value.trim().to_ascii_lowercase().as_str() {
        "json" | "report" => Ok(OutputMode::ReportJson),
        "diagnostic" | "text" => Ok(OutputMode::Diagnostic),
        other => bail!("unsupported --format `{other}` (expected `json`)"),
    }
}

fn load_default_registry(chain_id: ChainId) -> Result<RegistryResolverImpl> {
    if chain_id.as_u64() != 1 {
        return Ok(empty_registry_resolver());
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("registry")
        .join("ethereum_v1.yaml");
    let snapshot = load_registry_from_yaml(&path).with_context(|| {
        format!(
            "loading default Ethereum registry snapshot at {}",
            path.display()
        )
    })?;
    Ok(RegistryResolverImpl::new(snapshot))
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
