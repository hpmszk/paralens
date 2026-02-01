//! Paralens default entrypoint: runs ERC-20 ingestion.
//! Use `cargo run --bin ingest_erc20` for the same behavior.

use paralens::ingest;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    ingest::run().await
}
