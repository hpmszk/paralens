//! Dedicated binary for ERC-20 ingestion (HyperSync → PostgreSQL).
//! Run with: cargo run --bin ingest_erc20

use paralens::ingest;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    ingest::run().await
}
