use alloy_primitives::B256;
use paralens_txn::{process_transaction, ChainId, ChainnodesProvider};

fn tx_hash_from_env_or_cli() -> B256 {
    if let Ok(s) = std::env::var("LIVE_TX_HASH") {
        return s
            .parse()
            .expect("LIVE_TX_HASH must be a valid 32-byte hex hash");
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires trace RPC (TRACE_RPC_URL, QUICKNODE_RPC_URL, or CHAINNODES_API_KEY); pass hash as trailing arg or LIVE_TX_HASH"]
async fn live_process_transaction_from_env() {
    let hash = tx_hash_from_env_or_cli();
    let provider = ChainnodesProvider::from_env(ChainId::Ethereum).expect("provider");
    let transfers = process_transaction(&provider, hash)
        .await
        .expect("reconstruction");
    assert!(!transfers.is_empty());
}
