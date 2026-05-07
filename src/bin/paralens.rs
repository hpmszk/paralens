use std::env;
use std::process;

use alloy_primitives::B256;
use anyhow::{bail, Context, Result};
use paralens::l1_evidence::{Evidence, EvidenceTx};
use paralens::l2_ledger::build_tvfg;
use paralens::l3_structure::build_l3_structure;
use paralens::process_transaction_full;
use paralens::reconstruction::{ChainId, ChainnodesProvider};

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error:#}");
        process::exit(1);
    }
}

async fn run() -> Result<()> {
    dotenvy::dotenv().ok();
    let args = Args::parse(env::args().skip(1))?;
    let provider =
        ChainnodesProvider::from_env(args.chain_id).context("failed to initialize provider")?;
    let (reconstruction, attribution) = process_transaction_full(&provider, args.tx_hash).await?;
    let evidence = Evidence::from_parts(
        EvidenceTx {
            hash: args.tx_hash,
            from: attribution
                .frames
                .first()
                .map(|frame| frame.from)
                .unwrap_or_default(),
            to: attribution.frames.first().and_then(|frame| frame.to),
            chain_id: args.chain_id.as_u64(),
        },
        reconstruction.movements,
        &attribution,
    );
    let tvfg = build_tvfg(&evidence)?;
    let l3 = build_l3_structure(&evidence, &tvfg);

    println!("tx={:#x}", args.tx_hash);
    println!("economic_movements={}", evidence.movements.economic.len());
    println!(
        "non_economic_movements={}",
        evidence.movements.non_economic.len()
    );
    println!("tvfg_edges={}", tvfg.edges.len());
    println!("scopes={}", l3.scopes.scopes.len());
    println!("primitives={}", l3.primitives.len());
    println!("l3={:#?}", l3);
    Ok(())
}

#[derive(Debug)]
struct Args {
    tx_hash: B256,
    chain_id: ChainId,
}

impl Args {
    fn parse<I>(mut args: I) -> Result<Self>
    where
        I: Iterator<Item = String>,
    {
        let mut tx_hash = None;
        let mut chain_id = ChainId::Ethereum;

        while let Some(arg) = args.next() {
            match arg.as_str() {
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

        let tx_hash = tx_hash.context("usage: paralens [--chain <chain>] <tx_hash>")?;
        Ok(Self { tx_hash, chain_id })
    }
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
