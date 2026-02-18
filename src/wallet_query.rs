//! Wallet query binary: fetch a transaction by hash from HyperSync, run the L1–L3 engine, and print transfers/flow.
//!
//! Requires `ENVIO_API_TOKEN`. Optional: `HYPERSYNC_URL` (default https://eth.hypersync.xyz).
//! For traces-heavy use, try https://eth-traces.hypersync.xyz.

use hypersync_client::Client;
use paralens::{ingest, query::transaction_by_hash_query, run};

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
    let (_movements, transfers, flow) = run(raw);

    println!("Tx: {}", tx_hash);
    println!(
        "Block: {:?}",
        bundle.block.number.as_ref().copied()
    );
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
    println!("  per_address_asset entries: {}", flow.per_address_asset.len());

    Ok(())
}
