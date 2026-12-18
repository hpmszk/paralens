//! Persistent cache for Chainnodes JSON-RPC and HyperSync stream responses.
//!
//! Local development stores blobs under [`DEFAULT_DATA_DIR`] (override with
//! `PARALENS_DATA_DIR`). Production can point the same object keys at S3/R2/
//! Supabase Storage via `PARALENS_STORAGE_BACKEND`.
//!
//! ```text
//! .paralens_data/
//!   meta.json
//!   chainnodes/{chain}/{endpoint_id}/rpc/{request_id}.json
//!   chainnodes/{chain}/{endpoint_id}/trace/{tx_hash}.json
//!   hypersync/{chain}/wallet_index/{query_id}/manifest.json
//!   hypersync/{chain}/wallet_index/{query_id}/chunks/00000001/{blocks,transactions,logs,traces}.parquet
//!   hypersync/{chain}/wallet_index/{query_id}/result.json
//! ```
//!
//! RPC files still store the full JSON-RPC request and response bodies as JSON.
//! HyperSync chunk files store the decoded chunk payload as Parquet. A completed
//! wallet index also writes `result.json` for fast replay without re-walking chunks.

mod blob;
mod hypersync;
mod key;
mod parquet_l0;
mod rpc;
pub mod wallet_index;

pub use blob::BlobStore;
pub use hypersync::{HyperSyncWalletManifest, StoredHyperSyncChunk};
pub use rpc::RpcRecord;
pub use wallet_index::{
    dedupe_wallet_transactions, sort_wallet_transactions_recent_first, take_recent,
    unique_wallet_transaction_count, wallet_txs_from_stored_chunk,
    wallet_txs_from_transaction_batches, WalletTxRef,
};

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::reconstruction::ingestion::ChainId;

pub const SCHEMA_VERSION: u32 = 2;
pub const DEFAULT_DATA_DIR: &str = ".paralens_data";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoreMeta {
    schema_version: u32,
    created_at_ms: u64,
}

/// On-disk store rooted at `root`. Thread-safe when wrapped in [`Arc`].
#[derive(Debug, Clone)]
pub struct DataStore {
    root: PathBuf,
    blob: BlobStore,
    chain_segment: String,
    endpoint_id: String,
    hypersync_endpoint_id: String,
    refresh_chainnodes: bool,
    refresh_hypersync: bool,
}

impl DataStore {
    pub fn open(
        root: impl AsRef<Path>,
        chain_id: ChainId,
        chainnodes_url: &str,
        hypersync_url: &str,
        refresh_chainnodes: bool,
        refresh_hypersync: bool,
    ) -> std::io::Result<Arc<Self>> {
        let root = root.as_ref().to_path_buf();
        std::fs::create_dir_all(&root)?;
        let meta_path = root.join("meta.json");
        if !meta_path.is_file() {
            let meta = StoreMeta {
                schema_version: SCHEMA_VERSION,
                created_at_ms: unix_ms_now(),
            };
            let bytes = serde_json::to_vec_pretty(&meta).map_err(std::io::Error::other)?;
            std::fs::write(&meta_path, bytes)?;
        } else {
            // Clean break: v1 JSON chunk caches are ignored by v2 code. Rewrite
            // only the metadata marker; old files can remain until deleted.
            let meta = StoreMeta {
                schema_version: SCHEMA_VERSION,
                created_at_ms: unix_ms_now(),
            };
            let bytes = serde_json::to_vec_pretty(&meta).map_err(std::io::Error::other)?;
            std::fs::write(&meta_path, bytes)?;
        }
        let blob = BlobStore::from_env(&root)?;
        Ok(Arc::new(Self {
            root,
            blob,
            chain_segment: chain_segment(chain_id),
            endpoint_id: key::endpoint_id(chainnodes_url),
            hypersync_endpoint_id: key::endpoint_id(hypersync_url),
            refresh_chainnodes,
            refresh_hypersync,
        }))
    }

    pub fn from_env(
        chain_id: ChainId,
        chainnodes_url: &str,
        hypersync_url: &str,
        refresh_chainnodes: bool,
        refresh_hypersync: bool,
    ) -> std::io::Result<Arc<Self>> {
        Self::open(
            data_dir_from_env(),
            chain_id,
            chainnodes_url,
            hypersync_url,
            refresh_chainnodes,
            refresh_hypersync,
        )
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn blob(&self) -> &BlobStore {
        &self.blob
    }

    pub fn refresh_chainnodes(&self) -> bool {
        self.refresh_chainnodes
    }

    pub fn refresh_hypersync(&self) -> bool {
        self.refresh_hypersync
    }

    pub fn endpoint_id(&self) -> &str {
        &self.endpoint_id
    }

    pub fn hypersync_endpoint_id(&self) -> &str {
        &self.hypersync_endpoint_id
    }
}

pub fn data_dir_from_env() -> PathBuf {
    std::env::var("PARALENS_DATA_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_DATA_DIR))
}

fn chain_segment(chain_id: ChainId) -> String {
    match chain_id {
        ChainId::Ethereum => "ethereum".to_string(),
        ChainId::Base => "base".to_string(),
        ChainId::Arbitrum => "arbitrum".to_string(),
        ChainId::Optimism => "optimism".to_string(),
        ChainId::Polygon => "polygon".to_string(),
        ChainId::Other(id) => format!("chain_{id}"),
    }
}

fn unix_ms_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
