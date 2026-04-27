use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use alloy_primitives::B256;
use async_trait::async_trait;
use tokio::sync::{Mutex, OnceCell, RwLock};

use crate::reconstruction::attribution::{AttributedTransaction, DataQuality};
use crate::reconstruction::Movement;

use super::TraceCache;

#[derive(Default)]
pub struct MemoryTraceCache {
    attributions: RwLock<HashMap<B256, Arc<AttributedTransaction>>>,
    movements: RwLock<HashMap<(B256, u32), Arc<Vec<Movement>>>>,
    qualities: RwLock<HashMap<B256, DataQuality>>,
    attribution_singleflight: Mutex<HashMap<B256, Arc<OnceCell<Arc<AttributedTransaction>>>>>,
}

impl MemoryTraceCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get_or_fetch_attribution<F, Fut>(
        &self,
        tx: B256,
        loader: F,
    ) -> Arc<AttributedTransaction>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = AttributedTransaction>,
    {
        if let Some(existing) = self.get_attribution(tx).await {
            return existing;
        }

        let cell = {
            let mut in_flight = self.attribution_singleflight.lock().await;
            in_flight
                .entry(tx)
                .or_insert_with(|| Arc::new(OnceCell::new()))
                .clone()
        };

        let value = cell
            .get_or_init(|| async {
                let value = Arc::new(loader().await);
                self.put_attribution(tx, (*value).clone()).await;
                value
            })
            .await
            .clone();

        let mut in_flight = self.attribution_singleflight.lock().await;
        in_flight.remove(&tx);
        value
    }
}

#[async_trait]
impl TraceCache for MemoryTraceCache {
    async fn get_attribution(&self, tx: B256) -> Option<Arc<AttributedTransaction>> {
        self.attributions.read().await.get(&tx).cloned()
    }

    async fn put_attribution(&self, tx: B256, value: AttributedTransaction) {
        self.qualities.write().await.insert(tx, value.data_quality);
        self.attributions.write().await.insert(tx, Arc::new(value));
    }

    async fn get_movements(&self, key: (B256, u32)) -> Option<Arc<Vec<Movement>>> {
        self.movements.read().await.get(&key).cloned()
    }

    async fn put_movements(&self, key: (B256, u32), value: Vec<Movement>) {
        self.movements.write().await.insert(key, Arc::new(value));
    }

    async fn mark_unavailable(&self, tx: B256) {
        self.qualities
            .write()
            .await
            .insert(tx, DataQuality::Unavailable);
    }

    async fn data_quality(&self, tx: B256) -> Option<DataQuality> {
        self.qualities.read().await.get(&tx).copied()
    }
}
