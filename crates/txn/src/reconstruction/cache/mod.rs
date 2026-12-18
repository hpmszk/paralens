//! Attribution and movement caches.

use std::sync::Arc;

use alloy_primitives::B256;
use async_trait::async_trait;

use crate::reconstruction::attribution::{AttributedTransaction, DataQuality};
use crate::reconstruction::Movement;

pub mod error;
pub mod memory;

pub use error::CacheError;
pub use memory::MemoryTraceCache;

#[async_trait]
pub trait TraceCache: Send + Sync {
    async fn get_attribution(&self, tx: B256) -> Option<Arc<AttributedTransaction>>;
    async fn put_attribution(&self, tx: B256, value: AttributedTransaction);
    async fn get_movements(&self, key: (B256, u32)) -> Option<Arc<Vec<Movement>>>;
    async fn put_movements(&self, key: (B256, u32), value: Vec<Movement>);
    async fn mark_unavailable(&self, tx: B256);
    async fn data_quality(&self, tx: B256) -> Option<DataQuality>;
}
