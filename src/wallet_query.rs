//! Wallet query binary: fetch a transaction by hash from HyperSync, run the full pipeline,
//! and output the Transaction Intelligence API response as JSON.
//!
//! Usage:
//!   wallet_query <tx_hash>              — print product API JSON (compact, tiered).
//!   wallet_query --view debug <tx_hash> — print full debug API JSON (internal representation).
//!   wallet_query --view analyst <tx_hash> — print full JSON + complete output field inventory.
//!   wallet_query --view decision <tx_hash> — print decision-engine JSON (phase-1).
//!   wallet_query --debug <tx_hash>      — print debug logs then product JSON.
//!
//! Requires `ENVIO_API_TOKEN`. Optional: `HYPERSYNC_URL`, `ETH_RPC_URL` (enables L7 PnL).

use hypersync_client::Client;
use paralens::engine::AssetId;
use paralens::{
    build_decision_view, build_product_response, build_response, classify_transaction,
    fetch_asset_metadata_for_response, ingest,
    query::transaction_by_hash_query, run_with_pnl, run_with_semantic, CounterpartyRole,
    DecisionCalibrationConfig, ExecutionOutcome, JsonProtocolRegistry, TxContext,
};
use serde::Serialize;
use std::path::Path;
use std::time::Instant;

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";
const EXAMPLE_TX_HASH: &str = "0xaf6e8e358b9d93ead36b5852c4ebb9127fa88e3f7753f73d8a3f74a552601742";

#[derive(Debug, Serialize)]
struct TimingStep {
    name: String,
    ms: u64,
}

#[derive(Debug, Serialize)]
struct TimingReport {
    total_ms: u64,
    steps: Vec<TimingStep>,
}

fn elapsed_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

fn asset_display(asset: &AssetId) -> String {
    match asset {
        AssetId::NativeEth => "ETH".to_string(),
        AssetId::Erc20(a) => format!("ERC20:0x{}", hex::encode(a.as_slice())),
        AssetId::Nft(collection, token_id) => {
            format!("NFT:0x{}#{}", hex::encode(collection.as_slice()), token_id)
        }
        AssetId::Erc1155(collection, token_id) => {
            format!(
                "ERC1155:0x{}#{}",
                hex::encode(collection.as_slice()),
                token_id
            )
        }
    }
}

fn addr_display(addr: &alloy_primitives::Address) -> String {
    format!("0x{}", hex::encode(addr.as_slice()))
}

fn collect_json_field_paths(
    value: &serde_json::Value,
    prefix: &str,
    out: &mut Vec<(String, String)>,
) {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<_> = map.keys().cloned().collect();
            keys.sort();
            for key in keys {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                if let Some(next) = map.get(&key) {
                    collect_json_field_paths(next, &path, out);
                }
            }
        }
        serde_json::Value::Array(items) => {
            let array_path = format!("{prefix}[*]");
            if items.is_empty() {
                out.push((array_path, "empty_array".to_string()));
                return;
            }
            let first = &items[0];
            match first {
                serde_json::Value::Object(_) | serde_json::Value::Array(_) => {
                    collect_json_field_paths(first, &array_path, out);
                }
                _ => {
                    out.push((array_path, json_value_preview(first)));
                }
            }
        }
        _ => {
            out.push((prefix.to_string(), json_value_preview(value)));
        }
    }
}

fn json_value_preview(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "null".to_string(),
        serde_json::Value::Bool(b) => format!("bool({b})"),
        serde_json::Value::Number(n) => format!("number({n})"),
        serde_json::Value::String(s) => {
            if s.len() > 80 {
                format!("string({} chars)", s.len())
            } else {
                format!("string(\"{s}\")")
            }
        }
        serde_json::Value::Array(a) => format!("array(len={})", a.len()),
        serde_json::Value::Object(o) => format!("object(len={})", o.len()),
    }
}

fn print_analyst_output_inventory(response_value: &serde_json::Value) {
    let mut paths = Vec::new();
    collect_json_field_paths(response_value, "", &mut paths);
    paths.sort_by(|a, b| a.0.cmp(&b.0));

    println!("\n{}\nANALYST OUTPUT INVENTORY", "=".repeat(80));
    println!("total_paths={}", paths.len());
    for (path, sample) in paths {
        println!("  {path} => {sample}");
    }
}

#[allow(clippy::too_many_arguments)]
fn print_debug(
    tx_hash: &str,
    bundle_block_number: Option<u64>,
    outcome: &ExecutionOutcome,
    gas: &paralens::GasAccounting,
    transfers: &[paralens::Transfer],
    flow: &paralens::FlowState,
    primitives: &[paralens::Primitive],
    semantic: &paralens::SemanticClassification,
    class: &paralens::TransactionClass,
    pnl: Option<&paralens::TransactionPnL>,
) {
    println!("Tx: {}", tx_hash);
    println!("Block: {:?}", bundle_block_number);
    match outcome {
        ExecutionOutcome::Success { .. } => println!("Status: Success"),
        ExecutionOutcome::Reverted { .. } => {
            println!("Status: Reverted");
            println!("(No value transfers — execution reverted.)");
        }
    }
    println!(
        "Gas (metadata): used={} proposer_reward={} burned_base_fee={}",
        gas.gas_used, gas.proposer_reward, gas.burned_base_fee
    );
    println!("\nTransfers (L2): {}", transfers.len());
    for t in transfers {
        println!(
            "  from={:?} to={:?} asset={:?} amount={}",
            t.from, t.to, t.asset, t.amount
        );
    }

    println!("\nFlow state (L3):");
    println!("  flow_hash: 0x{}", hex::encode(flow.flow_hash));
    if !flow.conservation_warnings.is_empty() {
        println!("  conservation warnings:");
        for w in &flow.conservation_warnings {
            println!("    - {}", w);
        }
    }

    let mut entries: Vec<_> = flow.per_address_asset.iter().collect();
    fn sort_key(addr: &[u8; 20], asset: &AssetId) -> (Vec<u8>, u8, Vec<u8>) {
        let a = match asset {
            AssetId::NativeEth => (0u8, vec![]),
            AssetId::Erc20(c) => (1, c.0.to_vec()),
            AssetId::Nft(c, id) => {
                let mut v = c.0.to_vec();
                v.extend_from_slice(&id.to_be_bytes::<32>());
                (2, v)
            }
            AssetId::Erc1155(c, id) => {
                let mut v = c.0.to_vec();
                v.extend_from_slice(&id.to_be_bytes::<32>());
                (3, v)
            }
        };
        ((*addr).to_vec(), a.0, a.1)
    }
    entries.sort_by_cached_key(|((addr, asset), _)| sort_key(&addr.0, asset));

    println!("\n  ADDRESS | ASSET | INFLOW | OUTFLOW | NET");
    println!("  {}", "-".repeat(80));
    for ((addr, asset), e) in &entries {
        println!(
            "  {} | {} | {} | {} | {}",
            addr_display(addr),
            asset_display(asset),
            e.gross_in,
            e.gross_out,
            e.net
        );
    }

    println!("\nPrimitives (L4): {}", primitives.len());
    for p in primitives {
        println!(
            "  {:?} | addresses={} | assets={} | transfer_refs={:?}",
            p.kind,
            p.involved_addresses.len(),
            p.involved_assets.len(),
            p.transfer_refs.iter().map(|r| r.0).collect::<Vec<_>>()
        );
    }

    match class {
        paralens::TransactionClass::EconomicStrategy(s) => println!(
            "\nTransaction class: EconomicStrategy — topology={:?} outcome={:?} supply={:?}",
            s.topology, s.outcome, s.supply
        ),
        paralens::TransactionClass::SystemOperation(k) => {
            println!("\nTransaction class: SystemOperation({:?})", k)
        }
    }

    println!("\nLayer 6 — Semantic:");
    println!("  primary_primitive: {:?}", semantic.primitive);
    println!("  initiator: {}", addr_display(&semantic.initiator));
    if let Some(s) = semantic.semantic_strategy {
        println!("  semantic_strategy: {:?}", s);
    } else {
        println!("  semantic_strategy: (none)");
    }

    let sr = &semantic.strategy_result;
    println!("\n  --- SCORE v2 Multi-Activation Engine ---");
    if let Some(ref primary) = sr.primary {
        println!(
            "  PRIMARY: {:?}  (score={}, threshold reached, activation_strength={})",
            primary.strategy, primary.score, primary.activation_strength
        );
    } else {
        println!("  PRIMARY: (none — no strategy reached threshold)");
    }

    if sr.activated.len() > 1 {
        let mut sorted: Vec<_> = sr.activated.iter().collect();
        sorted.sort_by(|a, b| b.activation_strength.cmp(&a.activation_strength));
        if let Some(runner_up) = sorted.get(1) {
            let margin = sorted[0].activation_strength - runner_up.activation_strength;
            println!(
                "  RUNNER-UP: {:?}  (score={}, strength={}, margin={})",
                runner_up.strategy, runner_up.score, runner_up.activation_strength, margin
            );
        }
    }

    println!(
        "  composite: {}  complexity: {:?}",
        sr.composite, sr.composite_complexity
    );
    println!("  economic_meta:");
    println!(
        "    capital_source: {:?}",
        semantic.economic_meta.capital_source
    );
    println!(
        "    debt_lifecycle: {:?}",
        semantic.economic_meta.debt_lifecycle
    );
    println!(
        "    market_interaction: {:?}",
        semantic.economic_meta.market_interaction
    );
    println!(
        "    liquidity_interaction: {:?}",
        semantic.economic_meta.liquidity_interaction
    );

    println!("\n  --- All 14 Scorer Results ---");
    let mut all_sorted: Vec<_> = sr.all_scores.iter().collect();
    all_sorted.sort_by(|a, b| b.score.cmp(&a.score));
    for s in &all_sorted {
        let status = if s.eligible { "ACTIVATED" } else { "below" };
        println!(
            "  [{:>9}] {:?}  score={:<4} threshold={:<3} strength={:<4}",
            status, s.strategy, s.score, s.threshold, s.activation_strength
        );
        for sig in &s.signal_details {
            let mark = if sig.fired {
                if sig.points >= 0 {
                    "+"
                } else {
                    "!"
                }
            } else {
                " "
            };
            let contribution = if sig.fired { sig.points } else { 0 };
            println!(
                "             {}  {:<42} {:>+4} pts  [{:?}]{}",
                mark,
                sig.name,
                contribution,
                sig.tier,
                if sig.fired { "" } else { "  (not fired)" }
            );
        }
    }

    if !semantic.counterparty_addresses.is_empty() {
        println!(
            "  counterparty_addresses: {}",
            semantic.counterparty_addresses.len()
        );
        for a in &semantic.counterparty_addresses {
            println!("    {}", addr_display(a));
        }
    }

    let es = &semantic.economic_summary;
    println!("\nLayer 6 — Economic summary:");
    println!("  capital_cycle: {}", es.capital_cycle);
    if !es.cycle_assets.is_empty() {
        println!("  cycle_assets: {}", es.cycle_assets.len());
        for a in &es.cycle_assets {
            println!("    {}", asset_display(a));
        }
    }
    println!("  value_conserved: {}", es.value_conserved);
    if !es.asset_conversion_paths.is_empty() {
        println!(
            "  asset_conversion_paths: {}",
            es.asset_conversion_paths.len()
        );
        for (from, to) in &es.asset_conversion_paths {
            println!("    {} -> {}", asset_display(from), asset_display(to));
        }
    }
    if let Some((from, to)) = es.asset_transformation {
        println!(
            "  asset_transformation: {} -> {}",
            asset_display(&from),
            asset_display(&to)
        );
    }
    if let Some(rec) = es.primary_recipient {
        println!("  primary_recipient: {}", addr_display(&rec));
    }
    if !es.counterparty_roles.is_empty() {
        println!("  counterparty_roles: {}", es.counterparty_roles.len());
        for (addr, role) in &es.counterparty_roles {
            let role_str = match role {
                CounterpartyRole::Relay => "Relay",
                CounterpartyRole::Recipient => "Recipient",
                CounterpartyRole::Source => "Source",
                CounterpartyRole::TokenContract => "TokenContract",
                CounterpartyRole::Transformer => "Transformer",
                CounterpartyRole::BlockProposer => "BlockProposer",
            };
            println!("    {} -> {}", addr_display(addr), role_str);
        }
    }
    if !es.initiator_net_delta.is_empty() {
        println!("  initiator_net_delta: {}", es.initiator_net_delta.len());
        for (asset, net) in &es.initiator_net_delta {
            println!("    {} | {}", asset_display(asset), net);
        }
    }
    if !es.supply_changes.is_empty() {
        println!("  supply_changes: {}", es.supply_changes.len());
        for (asset, delta) in &es.supply_changes {
            println!("    {} | {}", asset_display(asset), delta);
        }
    }

    let en = &semantic.economic_narrative;
    println!("\nLayer 6 — Economic narrative:");
    println!("  core_strategy: {:?}", en.strategy.core_strategy);
    println!("  funding_strategy: {:?}", en.strategy.funding_strategy);
    println!(
        "  capital_model: borrowed_capital={} external_required={} atomic_closure={}",
        en.strategy.capital_model.borrowed_capital,
        en.strategy.capital_model.external_capital_required,
        en.strategy.capital_model.atomic_closure
    );
    println!("  supply_effect: {:?}", en.strategy.supply_effect);
    if !en.route.is_empty() {
        println!("  route: {} step(s)", en.route.len());
        for s in &en.route {
            println!(
                "    {} -> {}",
                asset_display(&s.input_asset),
                asset_display(&s.output_asset)
            );
        }
    }
    if !en.profit.is_empty() {
        println!("  profit: {} asset(s)", en.profit.len());
        for p in &en.profit {
            println!("    {} | {}", asset_display(&p.asset), p.amount);
        }
    }

    if let Some(pnl) = pnl {
        println!("\n{}", "=".repeat(80));
        println!("Layer 7 — Valuation & PnL:");
        println!("  block_number:           {}", pnl.block_number);
        println!("  block_timestamp:        {}", pnl.block_timestamp);
        println!(
            "  net_balance_change_usd: {:.6}",
            pnl.net_balance_change_usd
        );
        println!("  realized_pnl_usd:       {:.6}", pnl.realized_pnl_usd);
        println!("  execution_pnl_usd:      {:.6}", pnl.execution_pnl_usd);
        println!("  unrealized_pnl_usd:     {:.6}", pnl.unrealized_pnl_usd);
        println!(
            "  execution_capital_usd:  {:.6}",
            pnl.execution_capital_deployed_usd
        );
        println!("  is_closed_cycle:        {}", pnl.is_closed_cycle);
        println!("  gas_cost_usd:           {:.6}", pnl.gas_cost_usd);
        println!("  flash_loan_fees_usd:    {:.6}", pnl.flash_loan_fees_usd);
        println!("  contains_open_exposure: {}", pnl.contains_open_exposure);
        println!("  contains_new_debt:      {}", pnl.contains_new_debt);
        println!(
            "  valuation_confidence:   {:.4} ({:?})",
            pnl.valuation_confidence.score, pnl.valuation_confidence.tier
        );

        if !pnl.per_asset_net.is_empty() {
            println!("\n  Per-asset breakdown ({}):", pnl.per_asset_net.len());
            println!(
                "  {:<44} {:>14} {:>12} {:>12} {:>8} {:?}",
                "ASSET", "NET_AMOUNT", "PRICE_USD", "USD_VALUE", "CONF", "METHOD"
            );
            println!("  {}", "-".repeat(110));
            for a in &pnl.per_asset_net {
                println!(
                    "  {:<44} {:>14} {:>12.6} {:>12.6} {:>8.4} {:?}/{:?}",
                    asset_display(&a.asset),
                    a.net_amount,
                    a.price_used,
                    a.usd_value,
                    a.confidence,
                    a.valuation_method,
                    a.price_source,
                );
            }
        }
    } else {
        println!("\n(Layer 7 PnL skipped — set ETH_RPC_URL to enable valuation)");
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    env_logger::init();

    let args: Vec<String> = std::env::args().collect();
    let debug = args.iter().any(|a| a == "--debug" || a == "-d");
    let timings_enabled = args.iter().any(|a| a == "--timings");
    let mut view: Option<&str> = None;
    let mut tx_hash: Option<String> = None;
    let mut i = 1usize;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--view" {
            let next = args.get(i + 1).map(|s| s.as_str());
            // Backwards-compatible behavior:
            // - `--view debug <hash>` (explicit)
            // - `--view product <hash>` (explicit)
            // - `--view analyst <hash>` (explicit)
            // - `--view decision <hash>` (explicit)
            // - `--view <hash>` (treat as debug view, old behavior people used)
            match next {
                Some("debug") | Some("product") | Some("analyst") | Some("decision") => {
                    view = next;
                    i += 2;
                }
                Some(v) if v.starts_with("0x") && v.len() == 66 => {
                    view = Some("debug");
                    tx_hash = Some(v.to_string());
                    i += 2;
                }
                Some(v) => {
                    // Unknown view value; default to product but don't consume tx hash here.
                    view = Some(v);
                    i += 2;
                }
                None => {
                    // `--view` with no value => debug view
                    view = Some("debug");
                    i += 1;
                }
            }
            continue;
        }
        if a.starts_with('-') {
            i += 1;
            continue;
        }
        tx_hash = Some(args[i].clone());
        break;
    }
    let tx_hash = tx_hash.unwrap_or_else(|| EXAMPLE_TX_HASH.to_string());
    let view_debug = matches!(view, Some("debug"));
    let view_analyst = matches!(view, Some("analyst"));
    let view_decision = matches!(view, Some("decision"));
    let view_product = !view_debug && !view_analyst && !view_decision; // default product

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;

    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let client = Client::builder().url(&url).api_token(api_token).build()?;

    let overall_start = Instant::now();
    let mut steps: Vec<TimingStep> = Vec::new();

    let query = transaction_by_hash_query(&tx_hash)?;
    let t = Instant::now();
    let response = client.get(&query).await?;
    if timings_enabled {
        steps.push(TimingStep {
            name: "hypersync_get".to_string(),
            ms: elapsed_ms(t),
        });
    }

    let t = Instant::now();
    let bundle = match ingest::bundle_from_response(&response, &tx_hash) {
        Some(b) => b,
        None => {
            // Graceful handling for tx hashes that are not present in this Hypersync dataset
            // (wrong chain, wrong network, very old block range, etc.). We avoid treating this
            // as a crash and instead return a small JSON stub that callers can handle.
            let not_found = serde_json::json!({
                "tx_hash": tx_hash,
                "status": "NotFound",
                "network": url,
                "hint": "Transaction not found in Hypersync traces. Check chain / network, or try a different endpoint."
            });
            println!("{}", serde_json::to_string_pretty(&not_found)?);
            if timings_enabled {
                steps.push(TimingStep {
                    name: "ingest_bundle_from_response".to_string(),
                    ms: elapsed_ms(t),
                });
                let report = TimingReport {
                    total_ms: elapsed_ms(overall_start),
                    steps,
                };
                eprintln!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                );
            }
            return Ok(());
        }
    };
    if timings_enabled {
        steps.push(TimingStep {
            name: "ingest_bundle_from_response".to_string(),
            ms: elapsed_ms(t),
        });
    }

    let t = Instant::now();
    let raw = ingest::raw_transaction_from_bundle(&bundle)?;
    if timings_enabled {
        steps.push(TimingStep {
            name: "ingest_raw_transaction_from_bundle".to_string(),
            ms: elapsed_ms(t),
        });
    }
    let is_contract_creation = raw.to.is_none();
    let block_number = raw.block_number;
    let bundle_block_number = bundle.block.number.as_ref().map(|n| u64::from(*n));
    let block_timestamp: Option<u64> = None;

    let t = Instant::now();
    let labels_path = Path::new("labels.csv");
    let labels_fallback = labels_path.exists().then_some(labels_path);
    let registry = JsonProtocolRegistry::load_from_path_with_labels(
        "config/protocol_registry.json",
        labels_fallback,
    )
    .expect("Protocol registry is required");
    if timings_enabled {
        steps.push(TimingStep {
            name: "protocol_registry_load".to_string(),
            ms: elapsed_ms(t),
        });
    }
    log::info!(
        "Protocol registry loaded: {} addresses",
        registry.address_count()
    );

    let eth_rpc_url = std::env::var("ETH_RPC_URL")
        .ok()
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"));

    let tx_action = paralens::detect_protocol_action(&raw);
    let (outcome, gas, _movements, transfers, flow, primitives, semantic, pnl) =
        if let Some(ref rpc_url) = eth_rpc_url {
            let resolver = paralens::LayeredPriceResolver::new(rpc_url);
            let t0 = Instant::now();
            let (o, g, m, t, f, p, s, pnl) = run_with_pnl(raw, None, &resolver).await;
            if timings_enabled {
                steps.push(TimingStep {
                    name: "run_with_pnl_L0_L7_compute".to_string(),
                    ms: elapsed_ms(t0),
                });
            }
            (o, g, m, t, f, p, s, Some(pnl))
        } else {
            let t0 = Instant::now();
            let (o, g, m, t, f, p, s) = run_with_semantic(raw, None);
            if timings_enabled {
                steps.push(TimingStep {
                    name: "run_with_semantic_L0_L6_compute".to_string(),
                    ms: elapsed_ms(t0),
                });
            }
            (o, g, m, t, f, p, s, None)
        };
    let protocol_intel = paralens::ProtocolIntelligence::build(&flow, tx_action);

    let execution_quality = if let (Some(ref p), Some(ref rpc_url)) =
        (pnl.as_ref(), eth_rpc_url.as_ref())
    {
        let resolver = paralens::LayeredPriceResolver::new(rpc_url);
        let t = Instant::now();
        let q = paralens::compute_execution_quality_async(
            p,
            &transfers,
            semantic.initiator,
            Some(&registry as &dyn paralens::ProtocolRegistry),
            Some(&resolver),
            Some(&resolver),
            block_number,
            &primitives,
            &semantic,
        )
        .await;
        if timings_enabled {
            steps.push(TimingStep {
                name: "compute_execution_quality_async".to_string(),
                ms: elapsed_ms(t),
            });
        }
        Some(q)
    } else {
        None
    };

    let t = Instant::now();
    let class = classify_transaction(TxContext {
        transfers: &transfers,
        primitives: &primitives,
        deltas: &flow,
        is_contract_creation,
    });
    if timings_enabled {
        steps.push(TimingStep {
            name: "classify_transaction_L5".to_string(),
            ms: elapsed_ms(t),
        });
    }

    // Best-effort token metadata enrichment (Alchemy-backed when ETH_RPC_URL is set).
    let t = Instant::now();
    let asset_metadata_map = fetch_asset_metadata_for_response(
        eth_rpc_url.as_deref(),
        &transfers,
        &flow,
        &primitives,
        &semantic,
        pnl.as_ref(),
    )
    .await;
    if timings_enabled {
        steps.push(TimingStep {
            name: "fetch_asset_metadata_for_response".to_string(),
            ms: elapsed_ms(t),
        });
    }

    if debug {
        let t = Instant::now();
        print_debug(
            &tx_hash,
            bundle_block_number,
            &outcome,
            &gas,
            &transfers,
            &flow,
            &primitives,
            &semantic,
            &class,
            pnl.as_ref(),
        );
        println!("\n{}\n--- API OUTPUT (JSON) ---\n", "=".repeat(80));
        if timings_enabled {
            steps.push(TimingStep {
                name: "debug_print".to_string(),
                ms: elapsed_ms(t),
            });
        }
    }

    let reg_ref: &dyn paralens::ProtocolRegistry = &registry;

    if view_product {
        let t = Instant::now();
        let product_response = build_product_response(
            &tx_hash,
            &outcome,
            &gas,
            &transfers,
            &flow,
            &primitives,
            &semantic,
            pnl.as_ref(),
            &class,
            block_number,
            block_timestamp.or_else(|| pnl.as_ref().map(|p| p.block_timestamp)),
            "ethereum",
            Some(reg_ref),
        )?;
        println!("{}", serde_json::to_string_pretty(&product_response)?);
        if timings_enabled {
            steps.push(TimingStep {
                name: "build_product_response_and_serialize".to_string(),
                ms: elapsed_ms(t),
            });
        }
    } else if view_decision {
        let t = Instant::now();
        let derived = pnl
            .as_ref()
            .map(|p| paralens::pnl::derived::compute_derived(p, &semantic, &gas, &outcome));
        let calibration = DecisionCalibrationConfig::from_env();
        let decision_response = build_decision_view(
            &semantic,
            derived.as_ref(),
            pnl.as_ref(),
            &flow,
            &transfers,
            &primitives,
            &protocol_intel,
            reg_ref,
            &calibration,
        );
        println!("{}", serde_json::to_string_pretty(&decision_response)?);
        if timings_enabled {
            steps.push(TimingStep {
                name: "build_decision_view_and_serialize".to_string(),
                ms: elapsed_ms(t),
            });
        }
    } else {
        let t = Instant::now();
        let response_json = build_response(
            &tx_hash,
            &outcome,
            &gas,
            &transfers,
            &flow,
            &primitives,
            &semantic,
            &class,
            block_timestamp,
            pnl.as_ref(),
            block_number,
            reg_ref,
            execution_quality,
            Some(&asset_metadata_map),
        );
        println!("{}", serde_json::to_string_pretty(&response_json)?);
        if view_analyst {
            let response_value = serde_json::to_value(&response_json)?;
            print_analyst_output_inventory(&response_value);
        }
        if timings_enabled {
            steps.push(TimingStep {
                name: "build_response_and_serialize".to_string(),
                ms: elapsed_ms(t),
            });
        }
    }

    if timings_enabled {
        let report = TimingReport {
            total_ms: elapsed_ms(overall_start),
            steps,
        };
        eprintln!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    }
    Ok(())
}
