//! Wallet query binary: fetch a transaction by hash from HyperSync, build DAG, and classify.
//!
//! Requires `ENVIO_API_TOKEN`. Optional: `HYPERSYNC_URL` (default https://eth.hypersync.xyz).
//! For traces-heavy use, try https://eth-traces.hypersync.xyz.

use hypersync_client::Client;
use paralens::{
    classifier, dag, ingest,
    metadata::Metadata,
    query::transaction_by_hash_query,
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
    
    let block_ts = dag::parse_block_timestamp(&bundle.block.timestamp);
    let dag = dag::build_dag(
        &bundle.transaction,
        &bundle.logs,
        &bundle.traces,
        block_ts,
    );
    
    println!("Tx: {}", tx_hash);
    println!("Block: {:?}", bundle.block.number.as_ref().map(|n| u64::from(*n)));
    println!("Edges: {}", dag.edges.len());
    for e in &dag.edges {
        println!(
            "  {} -> {}  {:?}  amount={}  {:?}",
            e.from.hex(),
            e.to.hex(),
            e.asset,
            e.amount,
            e.source
        );
    }

    let subject = bundle
        .transaction
        .from
        .as_ref()
        .map(|a| format!("0x{}", hex::encode(a.as_ref())))
        .unwrap_or_else(|| "0x0".to_string());

    let meta = Metadata::empty_with_zero("0x0000000000000000000000000000000000000000");
    let builder = ingest::TxContextBuilder::new(&meta);
    let tx_ctx = builder.from_hypersync(
        ingest::HypersyncTxBundle {
            block: bundle.block.clone(),
            transaction: bundle.transaction.clone(),
            logs: bundle.logs.clone(),
            traces: bundle.traces.clone(),
        },
        subject.clone(),
    )?;
    // dbg!(&tx_ctx, &meta);
    let result = classifier::classify_tx(&tx_ctx, &meta);
    println!(
        "\nClassification: {:?}",
        result.class.map(|c| format!("{:?}", c)).unwrap_or_else(|| "Unknown".to_string())
    );
    for note in &result.notes {
        println!("  {}", note);
    }

    let deltas = paralens::delta::compute_delta(&dag.edges);
    let subject_node = dag::Node::from_slice(
        &hex::decode(subject.trim_start_matches("0x")).unwrap_or_default()[..],
    );
    let net_eth = deltas
        .get(&(subject_node, dag::Asset::ETH))
        .copied()
        .unwrap_or(0);
    println!("\nSubject {} net ETH (wei): {}", subject, net_eth);

    Ok(())
}
