//! Wallet query binary: fetch a transaction by hash from HyperSync, run the L1–L3 engine, and print transfers/flow.
//!
//! Requires `ENVIO_API_TOKEN`. Optional: `HYPERSYNC_URL` (default https://eth.hypersync.xyz).
//! For traces-heavy use, try https://eth-traces.hypersync.xyz.

use hypersync_client::Client;
use paralens::engine::AssetId;
use paralens::{
    classify_transaction, ingest, query::transaction_by_hash_query, run_with_semantic,
    AddressRegistry, ExecutionOutcome, TxContext,
};
use std::path::Path;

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

    let registry: Option<AddressRegistry> = std::env::var("ADDRESS_REGISTRY")
        .ok()
        .and_then(|path| AddressRegistry::load_from_path(Path::new(&path)).ok())
        .or_else(|| {
            let default = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/address_labels/registry.csv");
            AddressRegistry::load_from_path(&default).ok()
        });
    let (outcome, gas, _movements, transfers, flow, primitives, semantic) = run_with_semantic(
        raw,
        None,
        registry.as_ref(),
    );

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
    println!("  initiator_actor_type: {:?}", semantic.initiator_actor_type);
    if let Some(s) = semantic.semantic_strategy {
        println!("  semantic_strategy: {:?}", s);
    } else {
        println!("  semantic_strategy: (none)");
    }
    if !semantic.counterparties.is_empty() {
        println!("  counterparties: {}", semantic.counterparties.len());
        for c in &semantic.counterparties {
            println!(
                "    0x{} category={:?} role={:?}",
                hex::encode(c.address.as_slice()),
                c.category,
                c.role
            );
        }
    }

    Ok(())
}
