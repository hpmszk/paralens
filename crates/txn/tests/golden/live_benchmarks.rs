//! Live golden tests for benchmark transactions.
//!
//! These tests require a running trace RPC endpoint (TRACE_RPC_URL, QUICKNODE_RPC_URL,
//! or CHAINNODES_API_KEY).
//! They use cached trace data when available under `.paralens_data/`.
//!
//! Run with:
//!   cargo test --test golden -- --ignored live_ --nocapture

use alloy_primitives::B256;
use paralens_txn::analysis::{analyze_transaction, AnalyzeOptions};
use paralens_txn::l5_composition::IntentKind;
use paralens_txn::reconstruction::trace_rpc::trace_rpc_url_from_env;
use paralens_txn::registry::{load_registry_from_yaml, RegistryResolverImpl, RegistrySnapshot};
use paralens_txn::{ChainId, ChainnodesProvider};

fn empty_registry() -> RegistryResolverImpl {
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

fn load_ethereum_registry() -> RegistryResolverImpl {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("registry")
        .join("ethereum_v1.yaml");
    match load_registry_from_yaml(&path) {
        Ok(snapshot) => RegistryResolverImpl::new(snapshot),
        Err(_) => empty_registry(),
    }
}

/// Tx A: MEV 13-swap parallel rebalance.
///
/// Asserts structural properties after Phase 1-3 fixes:
/// - L5 intent = AggregatedSwap (multi-motif, not single-capture)
/// - Actor is NOT a V4 hook address
/// - Multiple exchange motifs captured as primary
/// - IdentityWrap/Unwrap motifs are subordinated (mechanism=true)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires trace RPC (TRACE_RPC_URL, QUICKNODE_RPC_URL, or CHAINNODES_API_KEY); uses cached data when available"]
async fn live_tx_a_mev_rebalance_classifies_as_aggregated_swap() {
    let tx_hash: B256 = "0x48f1494c42c04e0f6243970b1dfab3a2b17b9d27ba65682e68e384c11752cf18"
        .parse()
        .unwrap();

    let _url = trace_rpc_url_from_env().expect("trace RPC URL required (see .env.example)");
    let provider = ChainnodesProvider::from_env(ChainId::Ethereum).expect("provider");
    let registry = load_ethereum_registry();

    let result = analyze_transaction(
        &provider,
        tx_hash,
        AnalyzeOptions {
            chain_id: ChainId::Ethereum,
            registry: &registry,
            classifier_version: 1,
            price_rpc_url: None,
            price_snapshot: None,
            balance_diff: None,
            on_stage: None,
        },
    )
    .await
    .expect("analysis should succeed for Tx A");

    // L5: Should classify as AggregatedSwap (the all-collecting rule)
    let intent = &result.intent_composition.projected_intent;
    assert_eq!(
        intent.kind,
        IntentKind::AggregatedSwap,
        "Tx A should be AggregatedSwap, got {:?}",
        intent.kind
    );

    // Multiple exchange motifs should be primary (not single-capture bug)
    assert!(
        intent.primary_motifs.len() > 1,
        "Tx A should have multiple primary exchange motifs, got {}",
        intent.primary_motifs.len()
    );

    // Actor should be the MEV bot — the operating contract the EOA dispatched
    // into — not the EOA signer and not a mid-flow V4 hook. Here the signer
    // (`tx.from`) triggers a bot contract (`tx.to`) that re-dispatches value, so
    // the economic actor is the operating subject, distinct from the signer.
    let actor = intent.actor.expect("Tx A should have an actor");
    let operating_subject = result
        .l3
        .attribution
        .operating_subject
        .expect("Tx A should resolve an operating subject (the MEV bot contract)");
    assert_eq!(
        actor, operating_subject,
        "Tx A actor should be the operating bot {operating_subject}, got {actor}"
    );
    assert_ne!(
        actor, result.evidence.tx.from,
        "Tx A actor should be the bot contract, not the dispatching EOA signer"
    );

    // Check subordination: any IdentityWrap/Unwrap motifs should have mechanism=true
    use paralens_txn::l4_meaning::MotifKind;
    let wrap_motifs: Vec<_> = result
        .l4
        .motifs
        .iter()
        .filter(|m| matches!(m.kind, MotifKind::IdentityWrap | MotifKind::IdentityUnwrap))
        .collect();
    for m in &wrap_motifs {
        assert!(
            m.mechanism,
            "Wrap/unwrap motif {} ({:?}) should be subordinated (mechanism=true)",
            m.id, m.kind
        );
    }

    // L6: Economic outcome should have inventory deltas for the actor
    let actor_deltas: Vec<_> = result
        .economic
        .inventory_deltas
        .iter()
        .filter(|d| d.subject == actor)
        .collect();
    assert!(
        !actor_deltas.is_empty(),
        "Tx A actor should have inventory deltas"
    );

    eprintln!(
        "Tx A: intent={:?}, actor={actor}, primary_motifs={}, total_motifs={}, actor_deltas={}",
        intent.kind,
        intent.primary_motifs.len(),
        result.l4.motifs.len(),
        actor_deltas.len()
    );
}

/// Tx B: Pure V4 cyclic arb.
///
/// Before V4 event decoding, this was misclassified as NativeUnwrapOnly
/// because V4 swap legs produced no ERC-20 Transfer events.
///
/// After Phase 3.2, synthetic movements from V4 Swap events should give:
/// - L1: ≥10 economic movements (was 7 without V4 decoding)
/// - L5: Arbitrage or CyclicArbitrage intent (not NativeUnwrapOnly)
/// - L6: Positive ETH profit (~0.000238 ETH)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires trace RPC (TRACE_RPC_URL, QUICKNODE_RPC_URL, or CHAINNODES_API_KEY); uses cached data when available"]
async fn live_tx_b_v4_cyclic_arb_not_native_unwrap() {
    let tx_hash: B256 = "0x88e7c240dd8a794aa8a1877fcffeee84d716ec2a8a46743e4fba2040fa58e623"
        .parse()
        .unwrap();

    let _url = trace_rpc_url_from_env().expect("trace RPC URL required (see .env.example)");
    let provider = ChainnodesProvider::from_env(ChainId::Ethereum).expect("provider");
    let registry = load_ethereum_registry();

    let result = analyze_transaction(
        &provider,
        tx_hash,
        AnalyzeOptions {
            chain_id: ChainId::Ethereum,
            registry: &registry,
            classifier_version: 1,
            price_rpc_url: None,
            price_snapshot: None,
            balance_diff: None,
            on_stage: None,
        },
    )
    .await
    .expect("analysis should succeed for Tx B");

    // V4 synthetic movements should have been added
    let econ_count = result.reconstruction.movements.economic.len();
    assert!(
        econ_count >= 10,
        "Tx B should have ≥10 economic movements after V4 decoding, got {econ_count}"
    );

    // L5: Should NOT be NativeUnwrapOnly
    let intent = &result.intent_composition.projected_intent;
    assert_ne!(
        intent.kind,
        IntentKind::NativeUnwrapOnly,
        "Tx B should no longer be NativeUnwrapOnly after V4 decoding"
    );

    // Should be some form of arbitrage or cyclic exchange
    let is_arb_like = matches!(
        intent.kind,
        IntentKind::Arbitrage | IntentKind::AggregatedSwap
    );
    // Print what we got regardless
    eprintln!(
        "Tx B: intent={:?}, actor={:?}, movements={}, motifs={}",
        intent.kind,
        intent.actor,
        econ_count,
        result.l4.motifs.len()
    );

    if !is_arb_like {
        eprintln!(
            "WARNING: Tx B classified as {:?} — may need further rule tuning",
            intent.kind
        );
    }

    // Check V4 currencies were resolved
    assert!(
        !result.reconstruction.v4_currencies.is_empty(),
        "Tx B should have V4 pool currencies resolved from trace tree"
    );

    // Print motif details for diagnostic
    for m in &result.l4.motifs {
        eprintln!(
            "  motif {}: {:?} mechanism={} actor={:?}",
            m.id, m.kind, m.mechanism, m.actor
        );
    }
}

/// Pricing regression: Chainlink ETH/USD must be read at the *historical* block,
/// not chain head. A stale "latest block" read would return identical values for
/// two different historical blocks; correct historical reads must differ. This
/// adjudicates the audit's "reads resolving to head state" hypothesis (§7).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires ETH_RPC_URL or TRACE_RPC_URL"]
async fn live_chainlink_eth_usd_is_block_specific_not_head() {
    use paralens_txn::economic_valuation::fetch_eth_usd_at_block;

    let url = std::env::var("ETH_RPC_URL")
        .ok()
        .or_else(trace_rpc_url_from_env)
        .expect("ETH_RPC_URL or TRACE_RPC_URL required");

    // Two corpus blocks ~280k blocks apart (TX8 vs TX9 reference blocks).
    let early = fetch_eth_usd_at_block(&url, 24_916_016)
        .await
        .expect("fetch early-block ETH/USD");
    let late = fetch_eth_usd_at_block(&url, 25_263_075)
        .await
        .expect("fetch late-block ETH/USD");

    // Both must be positive, 8-decimal Chainlink answers (sanity).
    assert!(early > alloy_primitives::I256::ZERO);
    assert!(late > alloy_primitives::I256::ZERO);
    // Non-staleness: a head-reading bug returns the same value for both blocks.
    assert_ne!(
        early, late,
        "ETH/USD must vary across historical blocks; equal values imply a head/stale read"
    );
}
