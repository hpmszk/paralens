use std::sync::atomic::{AtomicUsize, Ordering};

use alloy_primitives::B256;
use paralens_txn::reconstruction::attribution::{AttributedTransaction, DataQuality};
use paralens_txn::reconstruction::cache::MemoryTraceCache;
use paralens_txn::reconstruction::trace_rpc::ProviderId;

fn attr() -> AttributedTransaction {
    AttributedTransaction {
        tx_hash: B256::ZERO,
        provider_id: ProviderId::Custom("test".to_string()),
        frames: Vec::new(),
        attributed_logs: Vec::new(),
        attributed_transfers: Vec::new(),
        data_quality: DataQuality::Canonical,
    }
}

#[tokio::test]
async fn memory_cache_singleflight_coalesces_fetches() {
    let cache = MemoryTraceCache::new();
    let calls = AtomicUsize::new(0);
    let value = cache
        .get_or_fetch_attribution(B256::ZERO, || async {
            calls.fetch_add(1, Ordering::SeqCst);
            attr()
        })
        .await;
    let again = cache
        .get_or_fetch_attribution(B256::ZERO, || async {
            calls.fetch_add(1, Ordering::SeqCst);
            attr()
        })
        .await;
    assert_eq!(value.tx_hash, again.tx_hash);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
