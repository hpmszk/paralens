//! Wallet query binary: fetch a transaction by hash from HyperSync, run the full pipeline,
//! and output the Transaction Intelligence API response as JSON.
//!
//! Usage:
//!   wallet_query <tx_hash>                 — print decision JSON ([`paralens::DecisionResponse`], default).
//!   wallet_query --view decision_v2 <hash> — same decision shape (explicit alias).
//!   wallet_query --view analyst <tx_hash>  — print analytics JSON ([`paralens::AnalyticsResponse`]).
//!   wallet_query --view evidence <tx_hash> — print evidence JSON ([`paralens::EvidenceResponse`]).
//!   wallet_query --view debug <tx_hash>    — print full pipeline dump, then decision, analytics,
//!                                            and evidence JSON (all views for debugging).
//!   wallet_query --debug <tx_hash>         — print pipeline dump + decision JSON (default view).
//!
//! Requires `ENVIO_API_TOKEN`. Optional: `HYPERSYNC_URL`, `ETH_RPC_URL` (enables L7 PnL).

use hypersync_client::Client;
use paralens::engine::AssetId;
use paralens::{
    classify_truth_requirement, ingest, query::transaction_by_hash_query, run_with_pnl,
    run_with_semantic, run_with_semantic_traced, EngineOutput, JsonProtocolRegistry, TxAnalysis,
};
use serde::Serialize;
use std::path::Path;
use std::time::Instant;

const DEFAULT_URL: &str = "https://eth-traces.hypersync.xyz";
const EXAMPLE_TX_HASH: &str = "0xaf6e8e358b9d93ead36b5852c4ebb9127fa88e3f7753f73d8a3f74a552601742";

#[derive(Debug, Serialize)]
struct TimingStep {
    name: String,
    ms: u64,
}

#[derive(Debug, Serialize)]
struct TimingReport {
    total_ms: u64,
    steps: Vec<TimingStep>,
}

fn elapsed_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

fn asset_display(asset: &AssetId) -> String {
    match asset {
        AssetId::NativeEth => "ETH".to_string(),
        AssetId::Erc20(a) => format!("ERC20:0x{}", hex::encode(a.as_slice())),
        AssetId::Nft(collection, token_id) => {
            format!("NFT:0x{}#{}", hex::encode(collection.as_slice()), token_id)
        }
        AssetId::Erc1155(collection, token_id) => {
            format!(
                "ERC1155:0x{}#{}",
                hex::encode(collection.as_slice()),
                token_id
            )
        }
    }
}

fn addr_display(addr: &alloy_primitives::Address) -> String {
    format!("0x{}", hex::encode(addr.as_slice()))
}

#[allow(clippy::too_many_arguments)]
fn print_debug(
    transfers: &[paralens::Transfer],
    flow: &paralens::FlowState,
    primitives: &[paralens::Primitive],
    l1: &paralens::L1ReconstructionProvenance,
    truth: paralens::TruthRequirement,
) {
    println!(
        "L1 / trace path — classifier: {truth:?}\n  {}",
        l1
    );
    println!("\nTransfers (L2): {}", transfers.len());
    for t in transfers {
        println!(
            "  from={:?} to={:?} asset={:?} amount={} index={}" ,
            t.from, t.to, t.asset, t.amount , t.execution_index
        );
    }

    println!("\nFlow state (L3):");
    println!("  flow_hash: 0x{}", hex::encode(flow.flow_hash));
    if !flow.conservation_warnings.is_empty() {
        println!("  conservation warnings:");
        for w in &flow.conservation_warnings {
            println!("    - {}", w);
        }
    }

    let mut entries: Vec<_> = flow.per_address_asset.iter().collect();
    fn sort_key(addr: &[u8; 20], asset: &AssetId) -> (Vec<u8>, u8, Vec<u8>) {
        let a = match asset {
            AssetId::NativeEth => (0u8, vec![]),
            AssetId::Erc20(c) => (1, c.0.to_vec()),
            AssetId::Nft(c, id) => {
                let mut v = c.0.to_vec();
                v.extend_from_slice(&id.to_be_bytes::<32>());
                (2, v)
            }
            AssetId::Erc1155(c, id) => {
                let mut v = c.0.to_vec();
                v.extend_from_slice(&id.to_be_bytes::<32>());
                (3, v)
            }
        };
        ((*addr).to_vec(), a.0, a.1)
    }
    entries.sort_by_cached_key(|((addr, asset), _)| sort_key(&addr.0, asset));

    println!("\n  ADDRESS | ASSET | INFLOW | OUTFLOW | NET");
    println!("  {}", "-".repeat(80));
    for ((addr, asset), e) in &entries {
        println!(
            "  {} | {} | {} | {} | {}",
            addr_display(addr),
            asset_display(asset),
            e.gross_in,
            e.gross_out,
            e.net
        );
    }

    println!("\nPrimitives (L4): {}", primitives.len());
    for p in primitives {
        println!(
            "  {:?} | addresses={} | assets={} | transfer_refs={:?}",
            p.kind,
            p.involved_addresses.len(),
            p.involved_assets.len(),
            p.transfer_refs.iter().map(|r| r.0).collect::<Vec<_>>()
        );
    }

}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    env_logger::init();

    let args: Vec<String> = std::env::args().collect();
    let debug = args.iter().any(|a| a == "--debug" || a == "-d");
    let timings_enabled = args.iter().any(|a| a == "--timings");
    let mut view: Option<&str> = None;
    let mut tx_hash: Option<String> = None;
    let mut i = 1usize;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--view" {
            let next = args.get(i + 1).map(|s| s.as_str());
            // Backwards-compatible behavior:
            // - `--view debug <hash>` (explicit)
            // - `--view analyst <hash>` (explicit)
            // - `--view decision` / `decision_v2` / `product` <hash> (explicit)
            // - `--view evidence <hash>` (explicit)
            // - `--view <hash>` (treat as debug view, old behavior people used)
            match next {
                Some("debug") | Some("analyst") | Some("decision") | Some("decision_v2")
                | Some("evidence") | Some("product") => {
                    view = next;
                    i += 2;
                }
                Some(v) if v.starts_with("0x") && v.len() == 66 => {
                    view = Some("debug");
                    tx_hash = Some(v.to_string());
                    i += 2;
                }
                Some(v) => {
                    // Unknown view value; default to product but don't consume tx hash here.
                    view = Some(v);
                    i += 2;
                }
                None => {
                    // `--view` with no value => debug view
                    view = Some("debug");
                    i += 1;
                }
            }
            continue;
        }
        if a.starts_with('-') {
            i += 1;
            continue;
        }
        tx_hash = Some(args[i].clone());
        break;
    }
    let tx_hash = tx_hash.unwrap_or_else(|| EXAMPLE_TX_HASH.to_string());
    let view_debug = matches!(view, Some("debug"));
    let _view_analyst = matches!(view, Some("analyst"));
    let _view_decision = matches!(view, Some("decision") | Some("decision_v2"));
    let _view_evidence = matches!(view, Some("evidence"));
    // `product` is kept as legacy alias for decision.
    let _view_default_or_product = view.is_none() || matches!(view, Some("product"));

    let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
        anyhow::anyhow!("ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens")
    })?;

    let url = std::env::var("HYPERSYNC_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let client = Client::builder().url(&url).api_token(api_token).build()?;

    let overall_start = Instant::now();
    let mut steps: Vec<TimingStep> = Vec::new();

    let query = transaction_by_hash_query(&tx_hash)?;
    let t = Instant::now();
    let response = client.get(&query).await?;
    if timings_enabled {
        steps.push(TimingStep {
            name: "hypersync_get".to_string(),
            ms: elapsed_ms(t),
        });
    }

    let t = Instant::now();
    let bundle = match ingest::bundle_from_response(&response, &tx_hash) {
        Some(b) => b,
        None => {
            // Graceful handling for tx hashes that are not present in this Hypersync dataset
            // (wrong chain, wrong network, very old block range, etc.). We avoid treating this
            // as a crash and instead return a small JSON stub that callers can handle.
            let not_found = serde_json::json!({
                "tx_hash": tx_hash,
                "status": "NotFound",
                "network": url,
                "hint": "Transaction not found in Hypersync traces. Check chain / network, or try a different endpoint."
            });
            println!("{}", serde_json::to_string_pretty(&not_found)?);
            if timings_enabled {
                steps.push(TimingStep {
                    name: "ingest_bundle_from_response".to_string(),
                    ms: elapsed_ms(t),
                });
                let report = TimingReport {
                    total_ms: elapsed_ms(overall_start),
                    steps,
                };
                eprintln!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                );
            }
            return Ok(());
        }
    };
    if timings_enabled {
        steps.push(TimingStep {
            name: "ingest_bundle_from_response".to_string(),
            ms: elapsed_ms(t),
        });
    }

    let t = Instant::now();
    let raw = ingest::raw_transaction_from_bundle(&bundle)?;
    let raw_for_analysis = raw.clone();
    if timings_enabled {
        steps.push(TimingStep {
            name: "ingest_raw_transaction_from_bundle".to_string(),
            ms: elapsed_ms(t),
        });
    }
    let block_number = raw.block_number;
    let t = Instant::now();
    let labels_path = Path::new("labels.csv");
    let labels_fallback = labels_path.exists().then_some(labels_path);
    let registry = JsonProtocolRegistry::load_from_path_with_labels(
        "config/protocol_registry.json",
        labels_fallback,
    )
    .expect("Protocol registry is required");
    if timings_enabled {
        steps.push(TimingStep {
            name: "protocol_registry_load".to_string(),
            ms: elapsed_ms(t),
        });
    }
    log::info!(
        "Protocol registry loaded: {} addresses",
        registry.address_count()
    );

    let eth_rpc_url = std::env::var("ETH_RPC_URL")
        .ok()
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"));

    let tx_action = paralens::detect_protocol_action(&raw);
    let (outcome, gas, _movements, transfers, flow, primitives, semantic, class, pnl, l1) =
        if let Some(ref rpc_url) = eth_rpc_url {
            let resolver = paralens::LayeredPriceResolver::new(rpc_url);
            let t0 = Instant::now();
            let (o, g, m, t, f, p, s, c, pnl, _analysis, l1) =
                run_with_pnl(raw, None, &resolver).await;
            if timings_enabled {
                steps.push(TimingStep {
                    name: "run_with_pnl_L0_L7_compute".to_string(),
                    ms: elapsed_ms(t0),
                });
            }
            (o, g, m, t, f, p, s, c, Some(pnl), l1)
        } else {
            let t0 = Instant::now();
            let (o, g, m, t, f, p, s, c, l1) = if paralens::trace_rpc_url_from_env().is_some() {
                run_with_semantic_traced(raw, None).await
            } else {
                let (o, g, m, t, f, p, s, c) = run_with_semantic(raw, None);
                (
                    o,
                    g,
                    m,
                    t,
                    f,
                    p,
                    s,
                    c,
                    paralens::L1ReconstructionProvenance::HypersyncHeuristic,
                )
            };
            if timings_enabled {
                steps.push(TimingStep {
                    name: "run_with_semantic_L0_L6_compute".to_string(),
                    ms: elapsed_ms(t0),
                });
            }
            (o, g, m, t, f, p, s, c, None, l1)
        };
    let l7 = pnl.as_ref().map(paralens::L7Hints::from);
    let semantic = paralens::recompute_intent_with_context(
        semantic,
        Some(&registry as &dyn paralens::ProtocolRegistry),
        &transfers,
        &flow,
        &primitives,
        l7.as_ref(),
    );
    let _analysis = TxAnalysis::assemble(
        &raw_for_analysis,
        &outcome,
        &gas,
        &class,
        &semantic,
        pnl.as_ref(),
    );
    let engine = EngineOutput::new(flow, transfers, primitives);
    let _protocol_intel = paralens::ProtocolIntelligence::build(&engine.flow, tx_action);

    let _execution_quality = if let (Some(ref p), Some(ref rpc_url)) =
        (pnl.as_ref(), eth_rpc_url.as_ref())
    {
        let resolver = paralens::LayeredPriceResolver::new(rpc_url);
        let t = Instant::now();
        let q = paralens::compute_execution_quality_async(
            p,
            &engine.transfers,
            semantic.initiator,
            Some(&registry as &dyn paralens::ProtocolRegistry),
            Some(&resolver),
            Some(&resolver),
            block_number,
            &engine.primitives,
            &semantic,
        )
        .await;
        if timings_enabled {
            steps.push(TimingStep {
                name: "compute_execution_quality_async".to_string(),
                ms: elapsed_ms(t),
            });
        }
        Some(q)
    } else {
        None
    };

    if debug || view_debug {
        let t = Instant::now();
        print_debug(
            &engine.transfers,
            &engine.flow,
            &engine.primitives,
            &l1,
            classify_truth_requirement(&raw_for_analysis),
        );
        if timings_enabled {
            steps.push(TimingStep {
                name: "debug_print".to_string(),
                ms: elapsed_ms(t),
            });
        }
    }

    // Legacy: `--debug` with a single JSON view prints a separator before that JSON.
    // if debug && !view_debug {
    //     println!("\n{}\n--- API OUTPUT (JSON) ---\n", "=".repeat(80));
    // }

    // let reg_ref: &dyn paralens::ProtocolRegistry = &registry;

    // if debug && !view_debug {
    //     let t = Instant::now();
    //     let derived = analysis.derived_metrics();
    //     let calibration = DecisionCalibrationConfig::from_env();
    //     let decision_response = build_decision_view_from_analysis(
    //         &analysis,
    //         derived.as_ref(),
    //         &protocol_intel,
    //         reg_ref,
    //         &calibration,
    //     );
    //     let decision_json = serialize_decision(&analysis, &decision_response);
    //     let analyst_json = serialize_analytics(
    //         &analysis,
    //         &engine,
    //         &decision_response,
    //         reg_ref,
    //         execution_quality.as_ref(),
    //     );
    //     let evidence_json = serialize_evidence(&analysis, &engine, reg_ref);
    //     print_json_section("DECISION (JSON)", &decision_json)?;
    //     print_json_section("ANALYTICS (JSON)", &analyst_json)?;
    //     print_json_section("EVIDENCE (JSON)", &evidence_json)?;
    //     if timings_enabled {
    //         steps.push(TimingStep {
    //             name: "serialize_all_api_layers".to_string(),
    //             ms: elapsed_ms(t),
    //         });
    //     }
    // } else if view_decision || view_default_or_product {
    //     let t = Instant::now();
    //     let derived = analysis.derived_metrics();
    //     let calibration = DecisionCalibrationConfig::from_env();
    //     let decision_response = build_decision_view_from_analysis(
    //         &analysis,
    //         derived.as_ref(),
    //         &protocol_intel,
    //         reg_ref,
    //         &calibration,
    //     );
    //     let api_response = serialize_decision(&analysis, &decision_response);
    //     println!("{}", serde_json::to_string_pretty(&api_response)?);
    //     if timings_enabled {
    //         steps.push(TimingStep {
    //             name: "serialize_decision".to_string(),
    //             ms: elapsed_ms(t),
    //         });
    //     }
    // } else if view_analyst {
    //     let t = Instant::now();
    //     let derived = analysis.derived_metrics();
    //     let calibration = DecisionCalibrationConfig::from_env();
    //     let decision_response = build_decision_view_from_analysis(
    //         &analysis,
    //         derived.as_ref(),
    //         &protocol_intel,
    //         reg_ref,
    //         &calibration,
    //     );
    //     let analyst_response = serialize_analytics(
    //         &analysis,
    //         &engine,
    //         &decision_response,
    //         reg_ref,
    //         execution_quality.as_ref(),
    //     );
    //     println!("{}", serde_json::to_string_pretty(&analyst_response)?);
    //     if timings_enabled {
    //         steps.push(TimingStep {
    //             name: "serialize_analytics".to_string(),
    //             ms: elapsed_ms(t),
    //         });
    //     }
    // } else if view_evidence {
    //     let t = Instant::now();
    //     let evidence_response = serialize_evidence(&analysis, &engine, reg_ref);
    //     println!("{}", serde_json::to_string_pretty(&evidence_response)?);
    //     if timings_enabled {
    //         steps.push(TimingStep {
    //             name: "serialize_evidence".to_string(),
    //             ms: elapsed_ms(t),
    //         });
    //     }
    // } else {
    //     anyhow::bail!(
    //         "unknown view {:?}. expected one of: decision, decision_v2, analyst, evidence, debug, product",
    //         view
    //     );
    // }

    if timings_enabled {
        let report = TimingReport {
            total_ms: elapsed_ms(overall_start),
            steps,
        };
        eprintln!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    }
    Ok(())
}
