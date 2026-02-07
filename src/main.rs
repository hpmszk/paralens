//! Enriches wallet transactions with canonical behavior classes (CBCs).
//!
//! Usage: uncomment one of the two calls below and run. Requires `ENVIO_API_TOKEN` for HyperSync.
//!
//! - check_by_wallet: stream all txs for a wallet from a block.
//! - check_by_txn: fetch and enrich a single transaction by hash.

use hypersync_client::Client;
#[allow(unused_imports)]
use paralens::run::{check_by_txn, check_by_wallet, check_dag_and_flash_loan};
use std::env;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::init();

    let client = Client::builder()
        .url("https://eth-traces.hypersync.xyz")
        .api_token(env::var("ENVIO_API_TOKEN")?)
        .build()?;

    // Build DAG and check flash-loan heuristic for this tx
    check_dag_and_flash_loan(
        &client,
        "0xfcb61443661d0e51089680cd68cb4c4e0bf225d3bf26e0b5c0a823068fe76c5d",
    )
    .await?;

    // Other runners (uncomment to use):
    // check_by_wallet(&client, None, "0xD1a923D70510814EaE7695A76326201cA06d080F", 18_773_270).await?;
    // check_by_txn(&client, "0xaf6e8e358b9d93ead36b5852c4ebb9127fa88e3f7753f73d8a3f74a552601742").await?;

    Ok(())
}
