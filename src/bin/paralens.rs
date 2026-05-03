use std::env;
use std::process;

use alloy_primitives::{Address, B256};
use anyhow::{bail, Context, Result};
use paralens::enrichment::{enrich, EnrichedTransfer};
use paralens::profile::cosmetic_tag_reader;
use paralens::reconstruction::attribution::{CallType, ExecutionFrame};
use paralens::reconstruction::AssetId;
use paralens::{process_transaction_full, ChainId, ChainnodesProvider, ReconstructionOutput};
#[tokio::main]
async fn main() {
    if let Err(err) = run_cli().await {
        eprintln!("error: {err:#}");
        eprintln!();
        process::exit(1);
    }
}

async fn run_cli() -> Result<()> {
    dotenvy::dotenv().ok();

    let args = Args::parse(env::args().skip(1))?;
    let provider = ChainnodesProvider::from_env(args.chain_id)
        .context("failed to initialize Chainnodes provider")?;
    let output = run_current_engine(&provider, args.tx_hash).await?;
    output.print();
    Ok(())
}

async fn run_current_engine(
    provider: &ChainnodesProvider,
    tx_hash: B256,
) -> Result<EngineRunOutput> {
    let (reconstruction, attribution) = process_transaction_full(provider, tx_hash).await?;
    let enriched_transfers = enrich(&reconstruction.transfers, &attribution, None)?;
    Ok(EngineRunOutput {
        tx_hash,
        reconstruction,
        frames: attribution.frames,
        enriched_transfers,
    })
}

#[derive(Debug)]
struct EngineRunOutput {
    tx_hash: B256,
    reconstruction: ReconstructionOutput,
    frames: Vec<ExecutionFrame>,
    enriched_transfers: Vec<EnrichedTransfer>,
}

impl EngineRunOutput {
    fn print(&self) {
        let tag_reader = cosmetic_tag_reader();
        println!("Paralens engine run");
        println!("tx_hash: {:#x}", self.tx_hash);
        println!("outcome: {:?}", self.reconstruction.outcome);
        println!("gas: {:?}", self.reconstruction.gas);
        println!("movements: {}", self.reconstruction.movements.len());
        println!("transfers: {}", self.reconstruction.transfers.len());
        println!("enriched_transfers: {}", self.enriched_transfers.len());
        println!();

        println!("Frames (execution profile):");
        if self.frames.is_empty() {
            println!("  - none");
        } else {
            for frame in &self.frames {
                println!(
                    "  - [{}] {:<12} {} -> {} value={} gas={}{}",
                    frame.frame_index,
                    format_call_type(frame.call_type),
                    short_addr(frame.from),
                    frame.to.map(short_addr).unwrap_or_else(|| "none".to_string()),
                    frame.value,
                    frame.gas_used,
                    frame
                        .error
                        .as_ref()
                        .map(|err| format!(" error={err}"))
                        .unwrap_or_default()
                );
            }
        }
        println!();

        println!("Transfers (with enrichment):");
        if self.reconstruction.transfers.is_empty() {
            println!("  - none");
        } else {
            for (transfer, enriched) in self
                .reconstruction
                .transfers
                .iter()
                .zip(self.enriched_transfers.iter())
            {
                let cosmetic_hints = enriched.hints.for_cosmetic_tags(tag_reader);
                let hints_display = if cosmetic_hints.is_empty() {
                    "none".to_string()
                } else {
                    cosmetic_hints
                        .iter()
                        .map(|h| format!("{:?}@{:.2}", h.kind, h.confidence))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                println!(
                    "  - [{}] {} -> {} | {} {} | frame={} caller={} owner={} event={} | hints=[{}]",
                    transfer.transfer_id,
                    short_addr(transfer.from),
                    short_addr(transfer.to),
                    format_asset(transfer.asset),
                    transfer.amount,
                    enriched.frame_index,
                    short_addr(enriched.caller),
                    short_addr(enriched.storage_owner),
                    enriched
                        .event_signature
                        .map(|sig| format!("{sig:#x}"))
                        .unwrap_or_else(|| "none".to_string()),
                    hints_display
                );
            }
        }
        println!();
    }
}

fn short_addr(address: Address) -> String {
    let full = format!("{address:#x}");
    if full.len() <= 14 {
        return full;
    }
    format!("{}..{}", &full[..8], &full[full.len() - 6..])
}

fn format_call_type(call_type: CallType) -> &'static str {
    match call_type {
        CallType::Call => "CALL",
        CallType::StaticCall => "STATICCALL",
        CallType::DelegateCall => "DELEGATECALL",
        CallType::CallCode => "CALLCODE",
        CallType::Create => "CREATE",
        CallType::Create2 => "CREATE2",
        CallType::SelfDestruct => "SELFDESTRUCT",
        CallType::TopLevel => "TOPLEVEL",
    }
}

fn format_asset(asset: AssetId) -> String {
    match asset {
        AssetId::NativeEth => "ETH".to_string(),
        AssetId::Erc20(addr) => format!("ERC20({})", short_addr(addr)),
        AssetId::Nft(addr, token_id) => format!("NFT({}, {})", short_addr(addr), token_id),
        AssetId::Erc1155(addr, token_id) => format!("ERC1155({}, {})", short_addr(addr), token_id),
    }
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
                        .replace(arg.parse().context("invalid transaction hash")?)
                        .is_some()
                    {
                        bail!("only one transaction hash may be provided");
                    }
                }
            }
        }

        let tx_hash = tx_hash.context("missing transaction hash")?;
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
