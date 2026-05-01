use std::env;
use std::process;

use alloy_primitives::B256;
use anyhow::{bail, Context, Result};
use paralens::enrichment::{enrich, EnrichedTransfer};
use paralens::execution_graph::call_trace::CallTrace;
use paralens::execution_graph::{build_graph, ExecutionGraph};
use paralens::motifs::detect_motifs;
use paralens::{process_transaction_full, ChainId, ChainnodesProvider, ReconstructionOutput};
use paralens::motifs::{build_actor_set, TransferIndex};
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
    let call_trace = CallTrace::from_layers(
        &reconstruction.transfers,
        &enriched_transfers,
        &attribution,
    )?;
    let execution_graph = build_graph(&enriched_transfers, &call_trace)?;
    dbg!(&attribution.frames[0]);
    dbg!(&attribution.frames[1]);
    dbg!(&attribution.frames[2]);
    let root_eoa = attribution.frames[0].from;
    let transfer_index = TransferIndex::build(
        &execution_graph,
        &reconstruction.transfers,
        &enriched_transfers,
        root_eoa,
    );
    for cluster in &execution_graph.clusters {
        let actor_set = build_actor_set(cluster, &transfer_index, root_eoa);
        println!("Cluster {}: {actor_set:#?}", cluster.id.0);
    }
    let motifs = detect_motifs(&execution_graph, &transfer_index);
    println!("motifs {:?}",motifs);
    // Future layers should be appended here in order:
    // L4 motifs -> L5 grammar -> L6 profile -> L7 economics.
    Ok(EngineRunOutput {
        tx_hash,
        reconstruction,
        enriched_transfers,
        execution_graph,
    })
}

#[derive(Debug)]
struct EngineRunOutput {
    tx_hash: B256,
    reconstruction: ReconstructionOutput,
    enriched_transfers: Vec<EnrichedTransfer>,
    execution_graph: ExecutionGraph,
}

impl EngineRunOutput {
    fn print(&self) {
        println!("Paralens engine run");
        println!("tx_hash: {:#x}", self.tx_hash);
        println!("outcome: {:?}", self.reconstruction.outcome);
        println!("gas: {:?}", self.reconstruction.gas);
        println!("movements: {}", self.reconstruction.movements.len());
        println!("transfers: {}", self.reconstruction.transfers.len());
        println!("enriched_transfers: {}", self.enriched_transfers.len());
        println!("clusters: {}", self.execution_graph.clusters.len());
        println!("edges: {}", self.execution_graph.edges.len());
        println!();
        // println!("== L1 canonical transfers ==");
        // for (idx, transfer) in self.reconstruction.transfers.iter().enumerate() {
        //     println!("[{idx}] {transfer:#?}");
        // }
        println!();
        println!("== L2 enriched transfers == {}", self.enriched_transfers.len());
        for (idx, transfer) in self.enriched_transfers.iter().enumerate() {
            println!("[{idx}] {transfer:#?}");
        }
        println!();
        println!("== L3 execution graph clusters == {}", self.execution_graph.clusters.len());
        for (idx, cluster) in self.execution_graph.clusters.iter().enumerate() {
            println!("[{idx}] {cluster:#?}");
        }
        println!();
        println!("== L3 execution graph edges == {}", self.execution_graph.edges.len());
        for (idx, edge) in self.execution_graph.edges.iter().enumerate() {
            println!("[{idx}] {edge:#?}");
        }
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
