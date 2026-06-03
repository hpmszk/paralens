use std::env;
use std::process;

use alloy_primitives::B256;
use anyhow::{bail, Context, Result};
use paralens::datastore::DataStore;
use paralens::l1_evidence::{Evidence, EvidenceTx};
use paralens::l2_ledger::build_tvfg;
use paralens::l3_structure::build_l3_structure;
use paralens::l4_meaning::{build_l4_meaning_from_evidence, L4BuildOptions};
use paralens::l5_composition::compose_intents;
use paralens::process_transaction_full;
use paralens::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens::reconstruction::{ChainId, ChainnodesProvider, ExecutionOutcome};
use paralens::registry::{load_registry_from_yaml, RegistryResolverImpl, RegistrySnapshot};

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error:#}");
        process::exit(1);
    }
}

fn empty_registry_resolver() -> RegistryResolverImpl {
    RegistryResolverImpl::new(RegistrySnapshot {
        id: String::new(),
        built_at_block: 0,
        contracts: Vec::new(),
        events: Vec::new(),
        selectors: Vec::new(),
        capabilities: Vec::new(),
        asset_relations: Vec::new(),
        factories: Vec::new(),
        bridges: Vec::new(),
        aa_entrypoints: Vec::new(),
        fingerprints: Vec::new(),
    })
}

async fn run() -> Result<()> {
    dotenvy::dotenv().ok();
    let args = Args::parse(env::args().skip(1))?;
    let chainnodes_url = trace_rpc_url_from_env().context("CHAINNODES_API_KEY or TRACE_RPC_URL")?;
    let hypersync_url = std::env::var("HYPERSYNC_URL")
        .unwrap_or_else(|_| "https://eth-traces.hypersync.xyz".to_string());
    let store = DataStore::from_env(args.chain_id, &chainnodes_url, &hypersync_url, false, false)
        .context("open paralens datastore")?;
    let provider = ChainnodesProvider::from_env_with_store(args.chain_id, Some(store))
        .context("failed to initialize provider")?;
    let (reconstruction, attribution) = process_transaction_full(&provider, args.tx_hash).await?;
    let block_number = reconstruction.block_number;
    let tx_reverted = matches!(reconstruction.outcome, ExecutionOutcome::Reverted { .. });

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
            block_number,
        },
        reconstruction.movements,
        &attribution,
    );

    let tvfg = build_tvfg(&evidence)?;
    let l3 = build_l3_structure(&evidence, &tvfg);
    let registry = if args.empty_registry {
        empty_registry_resolver()
    } else {
        load_default_registry(args.chain_id)?
    };
    let l4_meaning = build_l4_meaning_from_evidence(
        &evidence,
        &tvfg,
        &l3,
        &registry,
        &L4BuildOptions {
            registry_snapshot_id: registry.snapshot().id.clone(),
            tx_reverted,
        },
    );
    let intents = compose_intents(&l4_meaning, &l3.attribution, &evidence, 1);

    println!("=== Reconstruction (L0) ===");
    println!("tx={:#x}", args.tx_hash);
    println!("block_number={block_number}");
    println!("outcome={:?}", reconstruction.outcome);
    println!("gas={:?}", reconstruction.gas);

    println!("\n=== L1 Evidence ===");
    println!("economic_movements={}", evidence.movements.economic.len());
    println!(
        "non_economic_movements={}",
        evidence.movements.non_economic.len()
    );
    println!("execution_frames={}", evidence.frames.len());
    println!("attributed_logs={}", evidence.logs.len());
    println!("non_value_events={}", evidence.non_value_events.len());

    println!("\n=== L2 TVFG ===");
    // dbg!(&tvfg);
    println!("tvfg_edges={}", tvfg.edges.len());
    println!("tvfg_nodes={}", tvfg.nodes.len());
    println!("\n=== L3 Structure ===");
    // dbg!(&l3);
    println!("scopes={}", l3.scopes.scopes.len());
    println!("primitives={}", l3.primitives.len());

    for p in &l3.primitives {
        println!("  - {:?} scope_id={:?}", p.kind, p.scope_id);
    }

    println!("\n=== L4 Meaning ===");
    println!("motifs={}", l4_meaning.motifs.len());
    for m in &l4_meaning.motifs {
        println!(
            "  motif id={} kind={:?} status={:?} scope_id={:?}",
            m.id, m.kind, m.status, m.scope_id
        );
    }
    println!("edge_coverage_scopes={}", l4_meaning.edge_coverage.len());
    let mechanism_veto_warnings = if l4_meaning
        .motifs
        .iter()
        .any(|motif| motif.kind == paralens::l4_meaning::MotifKind::TaxExtraction)
        && l4_meaning.motifs.iter().any(|motif| {
            matches!(
                motif.kind,
                paralens::l4_meaning::MotifKind::CyclicArbitrage
                    | paralens::l4_meaning::MotifKind::CyclicExchange
                    | paralens::l4_meaning::MotifKind::ClosedValueFlow
            )
        }) {
        1
    } else {
        0
    };
    println!(
        "l4_quality structural_motifs_without_registry={} mechanism_veto_warnings={} unsupported={:?}",
        l4_meaning.quality.structural_motifs_without_registry,
        mechanism_veto_warnings,
        l4_meaning.quality.unsupported_reasons
    );
    println!("\n=== L5 Intent Composition ===");
    println!("intents={}", intents.len());
    for intent in &intents {
        println!(
            "  intent id={} kind={:?} status={:?} confidence={:?} actor={:?} primary={:?} secondary={:?}",
            intent.id,
            intent.kind,
            intent.status,
            intent.confidence,
            intent.actor,
            intent.primary_motifs,
            intent.secondary_motifs
        );
    }

    Ok(())
}

#[derive(Debug)]
struct Args {
    tx_hash: B256,
    chain_id: ChainId,
    empty_registry: bool,
}

impl Args {
    fn parse<I>(mut args: I) -> Result<Self>
    where
        I: Iterator<Item = String>,
    {
        let mut tx_hash = None;
        let mut chain_id = ChainId::Ethereum;
        let mut empty_registry = false;

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--empty-registry" => {
                    empty_registry = true;
                }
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

        let tx_hash =
            tx_hash.context("usage: paralens [--empty-registry] [--chain <chain>] <tx_hash>")?;
        Ok(Self {
            tx_hash,
            chain_id,
            empty_registry,
        })
    }
}

fn load_default_registry(chain_id: ChainId) -> Result<RegistryResolverImpl> {
    if chain_id.as_u64() != 1 {
        return Ok(empty_registry_resolver());
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("registry")
        .join("ethereum_v1.yaml");
    let snapshot = load_registry_from_yaml(&path).with_context(|| {
        format!(
            "loading default Ethereum registry snapshot at {}",
            path.display()
        )
    })?;
    Ok(RegistryResolverImpl::new(snapshot))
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
