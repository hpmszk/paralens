//! HyperSync stream chunk and wallet-index result persistence.

use std::path::{Path, PathBuf};

use hypersync_client::simple_types::{Block, Log, Trace, Transaction};
use hypersync_client::QueryResponse;
use serde::{Deserialize, Serialize};

use super::key;
use super::wallet_index::WalletTxRef;
use super::DataStore;
use super::SCHEMA_VERSION;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredHyperSyncChunk {
    pub schema_version: u32,
    pub archive_height: Option<u64>,
    pub next_block: u64,
    pub total_execution_time: u64,
    pub blocks: Vec<Vec<Block>>,
    pub transactions: Vec<Vec<Transaction>>,
    pub logs: Vec<Vec<Log>>,
    pub traces: Vec<Vec<Trace>>,
}

impl From<&QueryResponse> for StoredHyperSyncChunk {
    fn from(response: &QueryResponse) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            archive_height: response.archive_height,
            next_block: response.next_block,
            total_execution_time: response.total_execution_time,
            blocks: response.data.blocks.clone(),
            transactions: response.data.transactions.clone(),
            logs: response.data.logs.clone(),
            traces: response.data.traces.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HyperSyncWalletManifest {
    pub schema_version: u32,
    pub kind: String,
    pub address: String,
    pub from_block: u64,
    pub to_block_excl: Option<u64>,
    pub reverse: bool,
    pub endpoint_id: String,
    pub chunk_count: u64,
    pub completed: bool,
    pub limit: usize,
}

impl DataStore {
    pub fn hypersync_wallet_query_id(
        &self,
        address: &str,
        from_block: u64,
        to_block_excl: Option<u64>,
        reverse: bool,
    ) -> String {
        key::hypersync_wallet_query_id(
            &self.hypersync_endpoint_id,
            address,
            from_block,
            to_block_excl,
            reverse,
        )
    }

    pub fn hypersync_wallet_query_dir(&self, query_id: &str) -> PathBuf {
        self.root
            .join("hypersync")
            .join(&self.chain_segment)
            .join("wallet_index")
            .join(query_id)
    }

    pub fn load_hypersync_wallet_result(
        &self,
        query_id: &str,
    ) -> std::io::Result<Option<Vec<WalletTxRef>>> {
        if self.refresh_hypersync {
            return Ok(None);
        }
        let path = self
            .hypersync_wallet_query_dir(query_id)
            .join("result.json");
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = std::fs::read(&path)?;
        let txs: Vec<WalletTxRef> = serde_json::from_slice(&bytes).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("decode {}: {err}", path.display()),
            )
        })?;
        Ok(Some(txs))
    }

    pub fn store_hypersync_wallet_result(
        &self,
        query_id: &str,
        txs: &[WalletTxRef],
    ) -> std::io::Result<()> {
        let path = self
            .hypersync_wallet_query_dir(query_id)
            .join("result.json");
        write_json_atomic(&path, txs)
    }

    pub fn load_hypersync_wallet_manifest(
        &self,
        query_id: &str,
    ) -> std::io::Result<Option<HyperSyncWalletManifest>> {
        let path = self
            .hypersync_wallet_query_dir(query_id)
            .join("manifest.json");
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = std::fs::read(&path)?;
        serde_json::from_slice(&bytes).map(Some).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("decode {}: {err}", path.display()),
            )
        })
    }

    pub fn store_hypersync_wallet_manifest(
        &self,
        query_id: &str,
        manifest: &HyperSyncWalletManifest,
    ) -> std::io::Result<()> {
        let path = self
            .hypersync_wallet_query_dir(query_id)
            .join("manifest.json");
        write_json_atomic(&path, manifest)
    }

    pub fn load_hypersync_chunk(
        &self,
        query_id: &str,
        chunk_index: u64,
    ) -> std::io::Result<Option<StoredHyperSyncChunk>> {
        let path = self.hypersync_chunk_path(query_id, chunk_index);
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = std::fs::read(&path)?;
        serde_json::from_slice(&bytes).map(Some).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("decode {}: {err}", path.display()),
            )
        })
    }

    pub fn store_hypersync_chunk(
        &self,
        query_id: &str,
        chunk_index: u64,
        chunk: &StoredHyperSyncChunk,
    ) -> std::io::Result<()> {
        let path = self.hypersync_chunk_path(query_id, chunk_index);
        write_json_atomic(&path, chunk)
    }

    pub fn list_hypersync_chunk_indices(&self, query_id: &str) -> std::io::Result<Vec<u64>> {
        let dir = self.hypersync_wallet_query_dir(query_id).join("chunks");
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut indices = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if let Some(stem) = name.strip_suffix(".json") {
                if let Ok(idx) = stem.parse::<u64>() {
                    indices.push(idx);
                }
            }
        }
        indices.sort_unstable();
        Ok(indices)
    }

    fn hypersync_chunk_path(&self, query_id: &str, chunk_index: u64) -> PathBuf {
        self.hypersync_wallet_query_dir(query_id)
            .join("chunks")
            .join(format!("{chunk_index:08}.json"))
    }
}

fn write_json_atomic<T: Serialize + ?Sized>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(value).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("encode {}: {err}", path.display()),
        )
    })?;
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}
