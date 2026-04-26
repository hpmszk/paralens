use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use alloy_primitives::B256;
use paralens::attribution::{AttributedTransaction, DataQuality};
use paralens::{MemoryTraceCache, ProviderId};

fn attribution(tx: B256) -> AttributedTransaction {
    AttributedTransaction {
        tx_hash: tx,
        provider_id: ProviderId::Custom("test".to_string()),
        frames: vec![],
        attributed_logs: vec![],
        attributed_transfers: vec![],
        data_quality: DataQuality::Canonical,
    }
}

#[tokio::test]
async fn memory_cache_singleflight_coalesces_fetches() {
    let cache = Arc::new(MemoryTraceCache::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let tx = B256::from([7u8; 32]);

    let mut handles = Vec::new();
    for _ in 0..16 {
        let cache = cache.clone();
        let calls = calls.clone();
        handles.push(tokio::spawn(async move {
            cache
                .get_or_fetch_attribution(tx, || async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                    attribution(tx)
                })
                .await
        }));
    }

    for handle in handles {
        assert_eq!(handle.await.unwrap().tx_hash, tx);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
