//! HyperSync stream chunk and wallet-index result persistence.

use hypersync_client::simple_types::{Block, Log, Trace, Transaction};
use hypersync_client::QueryResponse;
use serde::{Deserialize, Serialize};

use super::key;
use super::parquet_l0::{decode_chunk, encode_chunk, ChunkMeta, ParquetChunk};
use super::wallet_index::WalletTxRef;
use super::DataStore;
use super::SCHEMA_VERSION;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredHyperSyncChunkMeta {
    schema_version: u32,
    archive_height: Option<u64>,
    next_block: u64,
    total_execution_time: u64,
}

impl From<&StoredHyperSyncChunk> for StoredHyperSyncChunkMeta {
    fn from(chunk: &StoredHyperSyncChunk) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            archive_height: chunk.archive_height,
            next_block: chunk.next_block,
            total_execution_time: chunk.total_execution_time,
        }
    }
}

impl From<StoredHyperSyncChunkMeta> for ChunkMeta {
    fn from(meta: StoredHyperSyncChunkMeta) -> Self {
        Self {
            archive_height: meta.archive_height,
            next_block: meta.next_block,
            total_execution_time: meta.total_execution_time,
        }
    }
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

    /// Query id for the deep-activity discovery stream (tx ∪ log-participant ∪
    /// trace-participant). Distinct from the index-only id so the two chunk
    /// shapes can never be misread as one another.
    pub fn hypersync_wallet_activity_query_id(
        &self,
        address: &str,
        from_block: u64,
        to_block_excl: Option<u64>,
        reverse: bool,
    ) -> String {
        key::hypersync_wallet_kind_query_id(
            &self.hypersync_endpoint_id,
            "wallet_activity",
            address,
            from_block,
            to_block_excl,
            reverse,
        )
    }

    pub fn hypersync_wallet_query_prefix(&self, query_id: &str) -> String {
        format!("hypersync/{}/wallet_index/{query_id}", self.chain_segment)
    }

    /// Query id for a chain-scoped (address-free, whole-block) enrichment stream.
    pub fn hypersync_chain_query_id(
        &self,
        kind: &str,
        from_block: u64,
        to_block_excl: Option<u64>,
    ) -> String {
        key::hypersync_chain_query_id(&self.hypersync_endpoint_id, kind, from_block, to_block_excl)
    }

    /// Storage prefix for chain-scoped chunks — a sibling of `wallet_index`, so
    /// whole-chain L0 is physically separated from wallet-scoped L0.
    pub fn hypersync_chain_query_prefix(&self, query_id: &str) -> String {
        format!("hypersync/{}/chain_index/{query_id}", self.chain_segment)
    }

    pub async fn load_hypersync_chain_manifest(
        &self,
        query_id: &str,
    ) -> std::io::Result<Option<HyperSyncWalletManifest>> {
        read_json_blob(
            self,
            &format!(
                "{}/manifest.json",
                self.hypersync_chain_query_prefix(query_id)
            ),
        )
        .await
    }

    pub async fn store_hypersync_chain_manifest(
        &self,
        query_id: &str,
        manifest: &HyperSyncWalletManifest,
    ) -> std::io::Result<()> {
        write_json_blob(
            self,
            &format!(
                "{}/manifest.json",
                self.hypersync_chain_query_prefix(query_id)
            ),
            manifest,
        )
        .await
    }

    pub async fn load_hypersync_chain_chunk(
        &self,
        query_id: &str,
        chunk_index: u64,
    ) -> std::io::Result<Option<StoredHyperSyncChunk>> {
        self.load_chunk_at(&self.hypersync_chain_query_prefix(query_id), chunk_index)
            .await
    }

    pub async fn store_hypersync_chain_chunk(
        &self,
        query_id: &str,
        chunk_index: u64,
        chunk: &StoredHyperSyncChunk,
    ) -> std::io::Result<()> {
        self.store_chunk_at(
            &self.hypersync_chain_query_prefix(query_id),
            chunk_index,
            chunk,
        )
        .await
    }

    pub async fn list_hypersync_chain_chunk_indices(
        &self,
        query_id: &str,
    ) -> std::io::Result<Vec<u64>> {
        self.list_chunk_indices_at(&self.hypersync_chain_query_prefix(query_id))
            .await
    }

    pub async fn load_hypersync_wallet_result(
        &self,
        query_id: &str,
    ) -> std::io::Result<Option<Vec<WalletTxRef>>> {
        if self.refresh_hypersync {
            return Ok(None);
        }
        read_json_blob(
            self,
            &format!(
                "{}/result.json",
                self.hypersync_wallet_query_prefix(query_id)
            ),
        )
        .await
    }

    pub async fn store_hypersync_wallet_result(
        &self,
        query_id: &str,
        txs: &[WalletTxRef],
    ) -> std::io::Result<()> {
        write_json_blob(
            self,
            &format!(
                "{}/result.json",
                self.hypersync_wallet_query_prefix(query_id)
            ),
            txs,
        )
        .await
    }

    pub async fn load_hypersync_wallet_manifest(
        &self,
        query_id: &str,
    ) -> std::io::Result<Option<HyperSyncWalletManifest>> {
        read_json_blob(
            self,
            &format!(
                "{}/manifest.json",
                self.hypersync_wallet_query_prefix(query_id)
            ),
        )
        .await
    }

    pub async fn store_hypersync_wallet_manifest(
        &self,
        query_id: &str,
        manifest: &HyperSyncWalletManifest,
    ) -> std::io::Result<()> {
        write_json_blob(
            self,
            &format!(
                "{}/manifest.json",
                self.hypersync_wallet_query_prefix(query_id)
            ),
            manifest,
        )
        .await
    }

    pub async fn load_hypersync_chunk(
        &self,
        query_id: &str,
        chunk_index: u64,
    ) -> std::io::Result<Option<StoredHyperSyncChunk>> {
        self.load_chunk_at(&self.hypersync_wallet_query_prefix(query_id), chunk_index)
            .await
    }

    /// Prefix-based chunk load shared by wallet and chain scopes. `query_prefix`
    /// is the full storage prefix (`hypersync/{chain}/{wallet_index|chain_index}/{id}`).
    async fn load_chunk_at(
        &self,
        query_prefix: &str,
        chunk_index: u64,
    ) -> std::io::Result<Option<StoredHyperSyncChunk>> {
        let prefix = format!("{query_prefix}/chunks/{chunk_index:08}");
        let Some(meta): Option<StoredHyperSyncChunkMeta> =
            read_json_blob(self, &format!("{prefix}/meta.json")).await?
        else {
            return Ok(None);
        };
        let Some(blocks) = self.blob().get(format!("{prefix}/blocks.parquet")).await? else {
            return Ok(None);
        };
        let Some(transactions) = self
            .blob()
            .get(format!("{prefix}/transactions.parquet"))
            .await?
        else {
            return Ok(None);
        };
        let Some(logs) = self.blob().get(format!("{prefix}/logs.parquet")).await? else {
            return Ok(None);
        };
        let Some(traces) = self.blob().get(format!("{prefix}/traces.parquet")).await? else {
            return Ok(None);
        };

        decode_chunk(
            meta.into(),
            ParquetChunk {
                blocks: blocks.to_vec(),
                transactions: transactions.to_vec(),
                logs: logs.to_vec(),
                traces: traces.to_vec(),
            },
        )
        .map(Some)
    }

    pub async fn store_hypersync_chunk(
        &self,
        query_id: &str,
        chunk_index: u64,
        chunk: &StoredHyperSyncChunk,
    ) -> std::io::Result<()> {
        self.store_chunk_at(
            &self.hypersync_wallet_query_prefix(query_id),
            chunk_index,
            chunk,
        )
        .await
    }

    async fn store_chunk_at(
        &self,
        query_prefix: &str,
        chunk_index: u64,
        chunk: &StoredHyperSyncChunk,
    ) -> std::io::Result<()> {
        let prefix = format!("{query_prefix}/chunks/{chunk_index:08}");
        let parquet = encode_chunk(chunk)?;
        write_json_blob(
            self,
            &format!("{prefix}/meta.json"),
            &StoredHyperSyncChunkMeta::from(chunk),
        )
        .await?;
        self.blob()
            .put(format!("{prefix}/blocks.parquet"), parquet.blocks)
            .await?;
        self.blob()
            .put(
                format!("{prefix}/transactions.parquet"),
                parquet.transactions,
            )
            .await?;
        self.blob()
            .put(format!("{prefix}/logs.parquet"), parquet.logs)
            .await?;
        self.blob()
            .put(format!("{prefix}/traces.parquet"), parquet.traces)
            .await
    }

    pub async fn list_hypersync_chunk_indices(&self, query_id: &str) -> std::io::Result<Vec<u64>> {
        self.list_chunk_indices_at(&self.hypersync_wallet_query_prefix(query_id))
            .await
    }

    async fn list_chunk_indices_at(&self, query_prefix: &str) -> std::io::Result<Vec<u64>> {
        let prefix = format!("{query_prefix}/chunks");
        let keys = self.blob().list(&prefix).await?;
        let mut indices = Vec::new();
        for key in keys {
            let rest = key.trim_start_matches(&prefix).trim_start_matches('/');
            if let Some(first_segment) = rest.split('/').next() {
                if let Ok(idx) = first_segment.parse::<u64>() {
                    indices.push(idx);
                }
            }
        }
        indices.sort_unstable();
        indices.dedup();
        Ok(indices)
    }
}

async fn write_json_blob<T: Serialize + ?Sized>(
    store: &DataStore,
    key: &str,
    value: &T,
) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("encode {key}: {err}"),
        )
    })?;
    store.blob().put(key, bytes).await
}

async fn read_json_blob<T: for<'de> Deserialize<'de>>(
    store: &DataStore,
    key: &str,
) -> std::io::Result<Option<T>> {
    let Some(bytes) = store.blob().get(key).await? else {
        return Ok(None);
    };
    serde_json::from_slice(&bytes).map(Some).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("decode {key}: {err}"),
        )
    })
}
