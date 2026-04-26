use alloy_primitives::B256;
use paralens::{process_transaction, ChainId, HypersyncProvider};

fn tx_hash_from_env_or_cli() -> B256 {
    if let Ok(s) = std::env::var("LIVE_TX_HASH") {
        return s.parse().expect("LIVE_TX_HASH must be a valid 32-byte hex hash");
    }
    // `cargo test --test live_integration -- --ignored --nocapture 0x...`
    // libtest forwards everything after `--` to the test binary; pick the last arg that parses as B256.
    let mut found = None;
    for arg in std::env::args().skip(1) {
        if arg.starts_with('-') {
            continue;
        }
        if let Ok(h) = arg.parse::<B256>() {
            found = Some(h);
        }
    }
    found.expect(
        "pass tx hash as last cargo-test arg (e.g. ... --nocapture 0xabc...) or set LIVE_TX_HASH",
    )
}

// Hypersync's HTTP client uses `tokio::task::block_in_place` internally; that only works on the
// multi-threaded Tokio runtime (not `#[tokio::test]`'s default current-thread runtime).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires HYPERSYNC_URL/ENVIO_API_TOKEN plus TRACE_RPC_URL or CHAINNODES_API_KEY; pass hash as trailing arg or LIVE_TX_HASH"]
async fn live_process_transaction_from_env() {
    let hash = tx_hash_from_env_or_cli();
    let provider = HypersyncProvider::from_env(ChainId::Ethereum).expect("provider");
    let transfers = process_transaction(&provider, hash).await.expect("reconstruction");
    assert!(!transfers.is_empty());
}
