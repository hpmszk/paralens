use std::env;
use std::process;

use alloy_primitives::B256;
use anyhow::{Context, Result};
use paralens::l1_evidence::{Evidence, EvidenceTx};
use paralens::l2_ledger::build_tvfg;
use paralens::l3_structure::build_l3_structure;
use paralens::reconstruction::{ChainId, ChainnodesProvider};
use paralens::process_transaction_full;

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error:#}");
        process::exit(1);
    }
}

async fn run() -> Result<()> {
    dotenvy::dotenv().ok();
    let tx_hash: B256 = env::args()
        .nth(1)
        .context("usage: paralens <tx_hash>")?
        .parse()
        .context("invalid tx hash")?;
    let provider = ChainnodesProvider::from_env(ChainId::Ethereum)
        .context("failed to initialize provider")?;
    let (reconstruction, attribution) = process_transaction_full(&provider, tx_hash).await?;
    let evidence = Evidence::from_parts(
        EvidenceTx {
            hash: tx_hash,
            from: attribution.frames.first().map(|frame| frame.from).unwrap_or_default(),
            to: attribution.frames.first().and_then(|frame| frame.to),
            chain_id: ChainId::Ethereum.as_u64(),
        },
        reconstruction.movements,
        &attribution,
    );
    let tvfg = build_tvfg(&evidence)?;
    let l3 = build_l3_structure(&evidence, &tvfg);

    println!("tx={tx_hash:#x}");
    println!("economic_movements={}", evidence.movements.economic.len());
    println!("non_economic_movements={}", evidence.movements.non_economic.len());
    println!("tvfg_edges={}", tvfg.edges.len());
    println!("scopes={}", l3.scopes.scopes.len());
    println!("primitives={}", l3.primitives.len());
    Ok(())
}
