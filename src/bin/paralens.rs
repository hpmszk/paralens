use std::env;
use std::process;
use std::{collections::BTreeMap, fmt::Write as _};

use alloy_primitives::{Address, B256};
use anyhow::{bail, Context, Result};
use paralens::enrichment::{enrich, EnrichedTransfer};
use paralens::execution_graph::call_trace::CallTrace;
use paralens::execution_graph::causal::{CausalEdge, EdgeKind};
use paralens::execution_graph::cluster::{Cluster, ClusterId};
use paralens::execution_graph::{build_graph, ExecutionGraph};
use paralens::motifs::detect_motifs;
use paralens::motifs::{build_actor_set, TopologicalMotif, TransferIndex};
use paralens::reconstruction::attribution::{CallType, ExecutionFrame};
use paralens::reconstruction::{AssetId, Transfer};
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
    let call_trace = CallTrace::from_layers(
        &reconstruction.transfers,
        &enriched_transfers,
        &attribution,
    )?;
    let execution_graph = build_graph(&enriched_transfers, &call_trace)?;
    let root_eoa = attribution.frames[0].from;
    let transfer_index = TransferIndex::build(
        &execution_graph,
        &reconstruction.transfers,
        &enriched_transfers,
        root_eoa,
    );
    let actor_sets: BTreeMap<ClusterId, _> = execution_graph
        .clusters
        .iter()
        .map(|cluster| (cluster.id, build_actor_set(cluster, &transfer_index, root_eoa)))
        .collect();
    let motifs = detect_motifs(&execution_graph, &transfer_index);
    Ok(EngineRunOutput {
        tx_hash,
        reconstruction,
        frames: attribution.frames,
        enriched_transfers,
        execution_graph,
        motifs,
        actor_sets,
    })
}

#[derive(Debug)]
struct EngineRunOutput {
    tx_hash: B256,
    reconstruction: ReconstructionOutput,
    frames: Vec<ExecutionFrame>,
    enriched_transfers: Vec<EnrichedTransfer>,
    execution_graph: ExecutionGraph,
    motifs: Vec<TopologicalMotif>,
    actor_sets: BTreeMap<ClusterId, paralens::motifs::ActorSet>,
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
        println!("motifs: {}", self.motifs.len());
        println!();
        println!("== Cluster debug view ==");
        for cluster in &self.execution_graph.clusters {
            self.print_cluster_debug_view(cluster);
        }
    }

    fn print_cluster_debug_view(&self, cluster: &Cluster) {
        let actor_set = self
            .actor_sets
            .get(&cluster.id)
            .expect("actor set must exist for each cluster");
        let motifs_for_cluster: Vec<&TopologicalMotif> = self
            .motifs
            .iter()
            .filter(|motif| motif.span().all_clusters().contains(&cluster.id))
            .collect();
        let edges_in: Vec<&CausalEdge> = self
            .execution_graph
            .edges
            .iter()
            .filter(|edge| edge.to == cluster.id)
            .collect();
        let edges_out: Vec<&CausalEdge> = self
            .execution_graph
            .edges
            .iter()
            .filter(|edge| edge.from == cluster.id)
            .collect();

        println!("=== Cluster {} =================================", cluster.id.0);
        println!(
            "Trace: {:?} | Frame span: [{}..{}) | Transfers: {}",
            cluster.trace_path_prefix.0,
            cluster.frame_span.0,
            cluster.frame_span.1,
            cluster.transfer_refs.len()
        );

        println!("Frames:");
        let frame_slice = self
            .frames
            .get(cluster.frame_span.0..cluster.frame_span.1)
            .unwrap_or(&[]);
        if frame_slice.is_empty() {
            println!("  - none");
        } else {
            for frame in frame_slice {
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

        println!("Transfers:");
        if cluster.transfer_refs.is_empty() {
            println!("  - none");
        } else {
            for transfer_ref in &cluster.transfer_refs {
                let transfer = &self.reconstruction.transfers[transfer_ref.0];
                let enriched = &self.enriched_transfers[transfer_ref.0];
                println!(
                    "  - [{}] {} -> {} | {} {} | frame={} caller={} owner={} event={}",
                    transfer_ref.0,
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
                        .unwrap_or_else(|| "none".to_string())
                );
            }
        }

        println!("Actors:");
        println!("  - primary: {}", short_addr(actor_set.primary));
        println!(
            "  - execution_hub: {}",
            short_addr(actor_set.execution_hub)
        );
        println!("  - initiator: {}", short_addr(actor_set.initiator));
        println!("  - root_eoa: {}", short_addr(actor_set.root_eoa));
        println!("  - hub: {}", short_addr(actor_set.hub));
        println!("  - intermediated: {}", actor_set.is_intermediated);

        println!("Derived topology:");
        let topology = derive_topology(cluster, actor_set.primary, &self.reconstruction.transfers);
        println!(
            "  - shape: {}_in:{}_out:{}_mint:{}_burn",
            topology.in_count, topology.out_count, topology.mint_count, topology.burn_count
        );
        println!(
            "  - counterparties: {}",
            if topology.counterparties.is_empty() {
                "none".to_string()
            } else {
                topology.counterparties.join(", ")
            }
        );

        println!("Edges:");
        if edges_in.is_empty() && edges_out.is_empty() {
            println!("  - none");
        } else {
            for edge in edges_in {
                println!("  - <- {}", format_edge(edge, cluster.id));
            }
            for edge in edges_out {
                println!("  - -> {}", format_edge(edge, cluster.id));
            }
        }

        println!("Motifs:");
        if motifs_for_cluster.is_empty() {
            println!("  - none");
        } else {
            for motif in &motifs_for_cluster {
                println!("  - {}", motif_name(motif));
                if let Some(reason) = motif_reason(motif) {
                    println!("    why: {reason}");
                }
            }
        }

        println!("Checks:");
        if cluster.transfer_refs.is_empty() {
            println!("  - WARN no transfers in cluster");
        } else {
            println!("  - transfer_presence: ok");
        }
        let has_ambiguous = motifs_for_cluster
            .iter()
            .any(|m| matches!(m, TopologicalMotif::AmbiguousFlow { .. }));
        println!(
            "  - ambiguous_flow: {}",
            if has_ambiguous { "yes" } else { "no" }
        );
        println!();
    }
}

#[derive(Default)]
struct TopologyStats {
    in_count: usize,
    out_count: usize,
    mint_count: usize,
    burn_count: usize,
    counterparties: Vec<String>,
}

fn derive_topology(cluster: &Cluster, primary: Address, transfers: &[Transfer]) -> TopologyStats {
    let mut stats = TopologyStats::default();
    let mut counterparties = BTreeMap::<Address, ()>::new();
    for transfer_ref in &cluster.transfer_refs {
        let transfer = &transfers[transfer_ref.0];
        if transfer.to == primary {
            stats.in_count += 1;
            if transfer.from != primary {
                counterparties.insert(transfer.from, ());
            }
        }
        if transfer.from == primary {
            stats.out_count += 1;
            if transfer.to != primary {
                counterparties.insert(transfer.to, ());
            }
        }
        if transfer.from == Address::ZERO {
            stats.mint_count += 1;
        }
        if transfer.to == Address::ZERO {
            stats.burn_count += 1;
        }
    }
    stats.counterparties = counterparties
        .keys()
        .copied()
        .map(short_addr)
        .collect::<Vec<_>>();
    stats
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

fn format_edge(edge: &CausalEdge, cluster_id: ClusterId) -> String {
    let peer = if edge.from == cluster_id {
        edge.to
    } else {
        edge.from
    };
    match edge.kind {
        EdgeKind::FrameContains => format!("cluster {} frame_contains", peer.0),
        EdgeKind::AssetHandoff { asset, via } => format!(
            "cluster {} asset_handoff {} via {}",
            peer.0,
            format_asset(asset),
            short_addr(via)
        ),
    }
}

fn motif_name(motif: &TopologicalMotif) -> &'static str {
    match motif {
        TopologicalMotif::BinaryExchange { .. } => "BinaryExchange",
        TopologicalMotif::MultiAssetExchange { .. } => "MultiAssetExchange",
        TopologicalMotif::MintAgainstAsset { .. } => "MintAgainstAsset",
        TopologicalMotif::BurnForAsset { .. } => "BurnForAsset",
        TopologicalMotif::ThirdPartyBurnRedemption { .. } => "ThirdPartyBurnRedemption",
        TopologicalMotif::RoundTrip { .. } => "RoundTrip",
        TopologicalMotif::LinearTransfer { .. } => "LinearTransfer",
        TopologicalMotif::PassThrough { .. } => "PassThrough",
        TopologicalMotif::AmbiguousFlow { .. } => "AmbiguousFlow",
    }
}

fn motif_reason(motif: &TopologicalMotif) -> Option<String> {
    match motif {
        TopologicalMotif::AmbiguousFlow {
            reason,
            signature,
            participating_addresses,
            asset_set,
            transfer_count,
            ..
        } => {
            let mut text = String::new();
            let _ = write!(
                text,
                "{} | shape={} | transfers={} | participants={} | assets={}",
                format_ambiguity_reason(reason),
                signature.shape_descriptor,
                transfer_count,
                participating_addresses.len(),
                asset_set.len()
            );
            Some(text)
        }
        _ => None,
    }
}

fn format_ambiguity_reason(reason: &paralens::motifs::AmbiguityReason) -> String {
    use paralens::motifs::AmbiguityReason;
    match reason {
        AmbiguityReason::MultipleCounterparties => "multiple counterparties".to_string(),
        AmbiguityReason::OverlappingAssets => "overlapping assets".to_string(),
        AmbiguityReason::MintBurnCoexistence => "mint and burn coexist".to_string(),
        AmbiguityReason::StandaloneMintBurn => "standalone mint/burn".to_string(),
        AmbiguityReason::ActorNormTie => "actor normalization tie".to_string(),
        AmbiguityReason::CrossClusterFragmentation => "cross-cluster fragmentation".to_string(),
        AmbiguityReason::HiddenAccounting => "hidden accounting".to_string(),
        AmbiguityReason::ReentrantHookCollision => "reentrant hook collision".to_string(),
        AmbiguityReason::RouterCollapse => "router collapse".to_string(),
        AmbiguityReason::StructuralGap {
            frame_span_size,
            observed_transfers,
        } => format!(
            "structural gap (frame_span_size={}, observed_transfers={})",
            frame_span_size, observed_transfers
        ),
        AmbiguityReason::ExcessiveRoundTripCardinality => {
            "excessive round trip cardinality".to_string()
        }
        AmbiguityReason::Other { context } => format!("other ({context})"),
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
