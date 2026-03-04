//! Wallet query binary: fetch a transaction by hash from HyperSync, run the L1–L3 engine, and print transfers/flow.
//!
//! Requires `ENVIO_API_TOKEN`. Optional: `HYPERSYNC_URL` (default https://eth.hypersync.xyz).
//! For traces-heavy use, try https://eth-traces.hypersync.xyz.

use hypersync_client::Client;
use paralens::engine::AssetId;
use paralens::{
    classify_transaction, ingest, query::transaction_by_hash_query, run_with_semantic,
    CounterpartyRole, ExecutionOutcome, TxContext,
};

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";
const EXAMPLE_TX_HASH: &str = "0xaf6e8e358b9d93ead36b5852c4ebb9127fa88e3f7753f73d8a3f74a552601742";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::init();

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;

    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let client = Client::builder()
        .url(&url)
        .api_token(api_token)
        .build()?;

    let tx_hash = std::env::args()
        .nth(1)
        .unwrap_or_else(|| EXAMPLE_TX_HASH.to_string());

    let query = transaction_by_hash_query(&tx_hash)?;
    let response = client.get(&query).await?;

    let bundle = match ingest::bundle_from_response(&response, &tx_hash) {
        Some(b) => b,
        None => {
            anyhow::bail!(
                "Transaction {} not found in response (check hash or try eth-traces.hypersync.xyz for traces)",
                tx_hash
            );
        }
    };

    let raw = ingest::raw_transaction_from_bundle(&bundle)?;
    let is_contract_creation = raw.to.is_none();

    let (outcome, gas, _movements, transfers, flow, primitives, semantic) =
        run_with_semantic(raw, None);

    println!("Tx: {}", tx_hash);
    println!(
        "Block: {:?}",
        bundle.block.number.as_ref().copied()
    );
    match &outcome {
        ExecutionOutcome::Success { .. } => println!("Status: Success"),
        ExecutionOutcome::Reverted { .. } => {
            println!("Status: Reverted");
            println!("(No value transfers — execution reverted.)");
        }
    }
    println!("Gas (metadata): used={} miner_reward={} burned_base_fee={}", gas.gas_used, gas.miner_reward, gas.burned_base_fee);
    println!("\nTransfers (L2): {}", transfers.len());
    for t in &transfers {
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

    fn asset_display(asset: &AssetId) -> String {
        match asset {
            AssetId::NativeEth => "ETH".to_string(),
            AssetId::Erc20(a) => format!("ERC20:0x{}", hex::encode(a.as_slice())),
            AssetId::Nft(collection, token_id) => {
                format!("NFT:0x{}#{}", hex::encode(collection.as_slice()), token_id)
            }
            AssetId::Erc1155(collection, token_id) => {
                format!("ERC1155:0x{}#{}", hex::encode(collection.as_slice()), token_id)
            }
        }
    }
    fn addr_display(addr: &alloy_primitives::Address) -> String {
        format!("0x{}", hex::encode(addr.as_slice()))
    }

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
    for p in &primitives {
        println!(
            "  {:?} | addresses={} | assets={} | transfer_refs={:?}",
            p.kind,
            p.involved_addresses.len(),
            p.involved_assets.len(),
            p.transfer_refs.iter().map(|r| r.0).collect::<Vec<_>>()
        );
    }

    let class = classify_transaction(TxContext {
        transfers: &transfers,
        primitives: &primitives,
        deltas: &flow,
        is_contract_creation,
    });
    match &class {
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
    println!("  initiator: 0x{}", hex::encode(semantic.initiator.as_slice()));
    if let Some(s) = semantic.semantic_strategy {
        println!("  semantic_strategy: {:?}", s);
    } else {
        println!("  semantic_strategy: (none)");
    }

    let sr = &semantic.strategy_result;
    println!("\n  --- SCORE v2 Multi-Activation Engine ---");
    if let Some(ref primary) = sr.primary {
        println!("  PRIMARY: {:?}  (score={}, threshold reached, activation_strength={})",
            primary.strategy, primary.score, primary.activation_strength);
    } else {
        println!("  PRIMARY: (none — no strategy reached threshold)");
    }

    if sr.activated.len() > 1 {
        let mut sorted: Vec<_> = sr.activated.iter().collect();
        sorted.sort_by(|a, b| b.activation_strength.cmp(&a.activation_strength));
        if let Some(runner_up) = sorted.get(1) {
            let margin = sorted[0].activation_strength - runner_up.activation_strength;
            println!("  RUNNER-UP: {:?}  (score={}, strength={}, margin={})",
                runner_up.strategy, runner_up.score, runner_up.activation_strength, margin);
        }
    }

    println!("  composite: {}  complexity: {:?}", sr.composite, sr.composite_complexity);
    println!("  economic_meta:");
    println!("    capital_source: {:?}", semantic.economic_meta.capital_source);
    println!("    debt_lifecycle: {:?}", semantic.economic_meta.debt_lifecycle);
    println!("    market_interaction: {:?}", semantic.economic_meta.market_interaction);
    println!("    liquidity_interaction: {:?}", semantic.economic_meta.liquidity_interaction);

    println!("\n  --- All 14 Scorer Results ---");
    let mut all_sorted: Vec<_> = sr.all_scores.iter().collect();
    all_sorted.sort_by(|a, b| b.score.cmp(&a.score));
    for s in &all_sorted {
        let status = if s.eligible { "ACTIVATED" } else { "below" };
        println!("  [{:>9}] {:?}  score={:<4} threshold={:<3} strength={:<4}",
            status, s.strategy, s.score, s.threshold, s.activation_strength);
        for sig in &s.signal_details {
            let mark = if sig.fired {
                if sig.points >= 0 { "+" } else { "!" }
            } else { " " };
            let contribution = if sig.fired { sig.points } else { 0 };
            println!("             {}  {:<42} {:>+4} pts  [{:?}]{}",
                mark, sig.name, contribution, sig.tier,
                if sig.fired { "" } else { "  (not fired)" });
        }
    }

    if !semantic.counterparty_addresses.is_empty() {
        println!("  counterparty_addresses: {}", semantic.counterparty_addresses.len());
        for a in &semantic.counterparty_addresses {
            println!("    0x{}", hex::encode(a.as_slice()));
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
        println!("  asset_conversion_paths: {}", es.asset_conversion_paths.len());
        for (from, to) in &es.asset_conversion_paths {
            println!("    {} -> {}", asset_display(from), asset_display(to));
        }
    }
    if let Some((from, to)) = es.asset_transformation {
        println!("  asset_transformation: {} -> {}", asset_display(&from), asset_display(&to));
    }
    if let Some(rec) = es.primary_recipient {
        println!("  primary_recipient: 0x{}", hex::encode(rec.as_slice()));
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
            };
            println!("    0x{} -> {}", hex::encode(addr.as_slice()), role_str);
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
    println!("  capital_model: borrowed_capital={} external_required={} atomic_closure={}",
        en.strategy.capital_model.borrowed_capital,
        en.strategy.capital_model.external_capital_required,
        en.strategy.capital_model.atomic_closure);
    println!("  supply_effect: {:?}", en.strategy.supply_effect);
    if !en.route.is_empty() {
        println!("  route: {} step(s)", en.route.len());
        for s in &en.route {
            println!("    {} -> {}", asset_display(&s.input_asset), asset_display(&s.output_asset));
        }
    }
    if !en.profit.is_empty() {
        println!("  profit: {} asset(s)", en.profit.len());
        for p in &en.profit {
            println!("    {} | {}", asset_display(&p.asset), p.amount);
        }
    }

    Ok(())
}
