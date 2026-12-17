//! HyperSync-backed [`ChainProvider`]: serves tx + receipt/logs + traces + block
//! from a single Envio HyperSync query, replacing the four-to-five Geth JSON-RPC
//! round-trips of [`super::chainnodes`].
//!
//! HyperSync returns flat, Parity-style traces plus an unanchored log list; the
//! nested call tree the engine expects is rebuilt by
//! [`crate::reconstruction::trace_rpc::build_call_tree`]. The one thing HyperSync
//! cannot serve — `prestateTracer` balance diffs — is delegated to an optional
//! inner Geth client (typically QuickNode), used *only* for
//! [`ChainProvider::fetch_prestate_diff`].
//!
//! For the wallet flow, [`HyperSyncProvider::ingest_chunk`] preloads the in-memory
//! index from a bulk `wallet_enrichment_query` stream so per-tx classification is
//! served entirely from local data; single-tx callers fall back to a live
//! per-hash query (`HyperSyncProvider::live_fetch`).

use std::collections::HashMap;
use std::sync::Arc;

use alloy_primitives::{Address, B256, U256};
use async_trait::async_trait;
use hypersync_client::format::{Address as HsAddress, Data, Hash as HsHash, Quantity};
use hypersync_client::simple_types::{Block, Log, Trace, Transaction};
use hypersync_client::{Client, StreamConfig};
use tokio::sync::RwLock;

use crate::datastore::{DataStore, HyperSyncWalletManifest, StoredHyperSyncChunk, SCHEMA_VERSION};
use crate::l1_evidence::BalanceDiff;
use crate::reconstruction::attribution::CallType;
use crate::reconstruction::boundary::{sort_logs_by_index, RawLog, RawTransaction};
use crate::reconstruction::error::ReconstructionError;
use crate::reconstruction::ingestion::{ChainId, ChainProvider};
use crate::reconstruction::trace_rpc::{
    build_call_tree, synthesize_raw_traces, trace_provider_id_for_url, trace_rpc_url_from_env,
    FlatTrace, GethTraceClient, NormalizedCallFrame, ProviderId,
};
use crate::wallet_query::{
    chain_enrichment_query, transaction_by_hash_query, transaction_by_hash_query_from,
    wallet_enrichment_query,
};

/// Built L0 inputs for one transaction, ready to serve without further I/O.
struct TxEnrichment {
    raw: RawTransaction,
    root: NormalizedCallFrame,
}

pub struct HyperSyncProvider {
    chain_id: ChainId,
    client: Option<Arc<Client>>,
    /// Optional Geth client (e.g. QuickNode) used solely for `prestateTracer`.
    geth_prestate: Option<GethTraceClient>,
    cache: Arc<RwLock<HashMap<B256, Arc<TxEnrichment>>>>,
    /// Block of the transactions this provider will be asked for, when known:
    /// the live fetch then reads one block instead of scanning the chain.
    block_hint: Option<u64>,
}

impl HyperSyncProvider {
    /// A provider for one chain with an explicit endpoint and token, and no
    /// prestate client (`fetch_prestate_diff` returns `Ok(None)`).
    pub fn new(
        chain_id: ChainId,
        url: &str,
        api_token: String,
    ) -> Result<Self, ReconstructionError> {
        let client = Client::builder()
            .url(url)
            .api_token(api_token)
            .build()
            .map_err(|err| ReconstructionError::Provider(format!("hypersync client: {err}")))?;
        Ok(Self {
            chain_id,
            client: Some(Arc::new(client)),
            geth_prestate: None,
            cache: Arc::new(RwLock::new(HashMap::new())),
            block_hint: None,
        })
    }

    /// Restrict live single-transaction fetches to `block`.
    #[must_use]
    pub fn with_block_hint(mut self, block: Option<u64>) -> Self {
        self.block_hint = block;
        self
    }

    /// The endpoint's chain id, for the chain-identity check (I10).
    pub async fn endpoint_chain_id(&self) -> Result<u64, ReconstructionError> {
        let client = self
            .client
            .as_ref()
            .ok_or_else(|| ReconstructionError::Provider("no HyperSync client".into()))?;
        client
            .get_chain_id()
            .await
            .map_err(|err| ReconstructionError::Provider(format!("hypersync chain id: {err}")))
    }

    /// Build from environment: `HYPERSYNC_URL` + `ENVIO_API_TOKEN` for data, and
    /// (if configured) a Geth trace URL for prestate balance diffs.
    ///
    /// The prestate client is optional — without it, `fetch_prestate_diff`
    /// returns `Ok(None)` and L6 simply skips the fee-on-transfer/rebasing guard.
    pub fn from_env(
        chain_id: ChainId,
        store: Option<Arc<DataStore>>,
    ) -> Result<Self, ReconstructionError> {
        let url = std::env::var("HYPERSYNC_URL")
            .unwrap_or_else(|_| chain_id.default_hypersync_url().to_string());
        let api_token = std::env::var("ENVIO_API_TOKEN").map_err(|_| {
            ReconstructionError::Provider(
                "ENVIO_API_TOKEN not set. Get one at https://envio.dev/app/api-tokens".to_string(),
            )
        })?;
        let client = Client::builder()
            .url(&url)
            .api_token(api_token)
            .build()
            .map_err(|err| ReconstructionError::Provider(format!("hypersync client: {err}")))?;

        let geth_prestate = match trace_rpc_url_from_env() {
            Some(geth_url) => {
                let provider_id = trace_provider_id_for_url(&geth_url);
                Some(GethTraceClient::new(geth_url, provider_id)?.with_store(store))
            }
            None => None,
        };

        Ok(Self {
            chain_id,
            client: Some(Arc::new(client)),
            geth_prestate,
            cache: Arc::new(RwLock::new(HashMap::new())),
            block_hint: None,
        })
    }

    /// In-memory provider with no network client, fed solely via [`Self::ingest_chunk`].
    /// Used by tests and by callers that preload a complete bulk stream.
    pub fn in_memory(chain_id: ChainId) -> Self {
        Self {
            chain_id,
            client: None,
            geth_prestate: None,
            cache: Arc::new(RwLock::new(HashMap::new())),
            block_hint: None,
        }
    }

    /// Preload the per-tx index from one bulk-stream chunk (`wallet_enrichment_query`).
    /// Malformed/rootless transactions are skipped with a warning rather than
    /// aborting the whole wallet.
    pub async fn ingest_chunk(&self, chunk: &StoredHyperSyncChunk) {
        let built = build_enrichments(
            &chunk.transactions,
            &chunk.logs,
            &chunk.traces,
            &chunk.blocks,
        );
        let mut cache = self.cache.write().await;
        for (hash, enrichment) in built {
            cache.entry(hash).or_insert_with(|| Arc::new(enrichment));
        }
    }

    /// Bulk-prefetch the wallet's enrichment (tx + logs + traces + blocks) for a
    /// block range in one `JoinAll` HyperSync stream, persisting chunks to `store`
    /// and loading the per-tx index into memory. Replaces N×(4–5) Geth round-trips
    /// with a handful of streamed chunks. Re-runs read the cached chunks offline.
    ///
    /// Returns the number of transactions indexed. A `reverse=false` query id keeps
    /// these chunks namespaced apart from the wallet *index* chunks (`reverse=true`).
    pub async fn prefetch(
        &self,
        store: &DataStore,
        addresses: Vec<String>,
        from_block: u64,
        to_block_excl: Option<u64>,
    ) -> Result<usize, ReconstructionError> {
        let key_addr = addresses.first().cloned().unwrap_or_default();
        let query_id = store.hypersync_wallet_query_id(&key_addr, from_block, to_block_excl, false);

        // Offline path: replay cached enrichment chunks when the stream completed before.
        if let Ok(Some(manifest)) = store.load_hypersync_wallet_manifest(&query_id).await {
            if manifest.completed {
                if let Ok(indices) = store.list_hypersync_chunk_indices(&query_id).await {
                    let mut count = 0usize;
                    for idx in indices {
                        if let Ok(Some(chunk)) = store.load_hypersync_chunk(&query_id, idx).await {
                            self.ingest_chunk(&chunk).await;
                            count += chunk.transactions.iter().map(Vec::len).sum::<usize>();
                        }
                    }
                    return Ok(count);
                }
            }
        }

        let client = self.client.as_ref().ok_or_else(|| {
            ReconstructionError::Provider("HyperSync client unavailable for prefetch".to_string())
        })?;
        let query = wallet_enrichment_query(addresses.clone(), from_block, to_block_excl)
            .map_err(|err| ReconstructionError::Provider(format!("enrichment query: {err}")))?;
        let mut receiver = client
            .stream(query, StreamConfig::default())
            .await
            .map_err(|err| ReconstructionError::Provider(format!("hypersync stream: {err}")))?;

        let mut chunk_idx = 0u64;
        let mut tx_count = 0usize;
        while let Some(chunk) = receiver.recv().await {
            let chunk = chunk
                .map_err(|err| ReconstructionError::Provider(format!("stream chunk: {err}")))?;
            chunk_idx += 1;
            let stored = StoredHyperSyncChunk::from(&chunk);
            let _ = store
                .store_hypersync_chunk(&query_id, chunk_idx, &stored)
                .await;
            tx_count += stored.transactions.iter().map(Vec::len).sum::<usize>();
            self.ingest_chunk(&stored).await;
        }

        let manifest = HyperSyncWalletManifest {
            schema_version: SCHEMA_VERSION,
            kind: "wallet_enrichment".to_string(),
            address: key_addr,
            from_block,
            to_block_excl,
            reverse: false,
            endpoint_id: store.hypersync_endpoint_id().to_string(),
            chunk_count: chunk_idx,
            completed: true,
            limit: 0,
        };
        let _ = store
            .store_hypersync_wallet_manifest(&query_id, &manifest)
            .await;
        Ok(tx_count)
    }

    /// Chain-scoped analogue of [`Self::prefetch`]: streams the **whole-block**
    /// enrichment (every tx + its logs + traces + block) for a block range in one
    /// `JoinAll` HyperSync stream with no address filter, persisting chunks under
    /// the chain-scoped storage prefix and loading the per-tx index into memory.
    ///
    /// This is the production L0 seam for chain-wide classification. Milestone 1
    /// ingests a single block slice (~100 blocks ≈ 1.5–2.5k txs), which fits in
    /// the in-memory cache comfortably; a later fleet phase adds windowed replay
    /// over the persisted chunks (`load_hypersync_chain_chunk`) rather than eager
    /// ingest of every chunk for whole-mainnet ranges.
    ///
    /// Returns the number of transactions indexed.
    pub async fn chain_prefetch(
        &self,
        store: &DataStore,
        from_block: u64,
        to_block_excl: Option<u64>,
    ) -> Result<usize, ReconstructionError> {
        let query_id =
            store.hypersync_chain_query_id("chain_enrichment", from_block, to_block_excl);

        // Offline path: replay cached enrichment chunks when the stream completed before.
        if let Ok(Some(manifest)) = store.load_hypersync_chain_manifest(&query_id).await {
            if manifest.completed {
                if let Ok(indices) = store.list_hypersync_chain_chunk_indices(&query_id).await {
                    let mut count = 0usize;
                    for idx in indices {
                        if let Ok(Some(chunk)) =
                            store.load_hypersync_chain_chunk(&query_id, idx).await
                        {
                            self.ingest_chunk(&chunk).await;
                            count += chunk.transactions.iter().map(Vec::len).sum::<usize>();
                        }
                    }
                    return Ok(count);
                }
            }
        }

        let client = self.client.as_ref().ok_or_else(|| {
            ReconstructionError::Provider(
                "HyperSync client unavailable for chain_prefetch".to_string(),
            )
        })?;
        let query = chain_enrichment_query(from_block, to_block_excl);
        let mut receiver = client
            .stream(query, StreamConfig::default())
            .await
            .map_err(|err| ReconstructionError::Provider(format!("hypersync stream: {err}")))?;

        let mut chunk_idx = 0u64;
        let mut tx_count = 0usize;
        while let Some(chunk) = receiver.recv().await {
            let chunk = chunk
                .map_err(|err| ReconstructionError::Provider(format!("stream chunk: {err}")))?;
            chunk_idx += 1;
            let stored = StoredHyperSyncChunk::from(&chunk);
            let _ = store
                .store_hypersync_chain_chunk(&query_id, chunk_idx, &stored)
                .await;
            tx_count += stored.transactions.iter().map(Vec::len).sum::<usize>();
            self.ingest_chunk(&stored).await;
        }

        let manifest = HyperSyncWalletManifest {
            schema_version: SCHEMA_VERSION,
            kind: "chain_enrichment".to_string(),
            address: String::new(),
            from_block,
            to_block_excl,
            reverse: false,
            endpoint_id: store.hypersync_endpoint_id().to_string(),
            chunk_count: chunk_idx,
            completed: true,
            limit: 0,
        };
        let _ = store
            .store_hypersync_chain_manifest(&query_id, &manifest)
            .await;
        Ok(tx_count)
    }

    /// Ordered `(block, tx_index, hash)` refs for a chain-prefetched range, read
    /// back from the persisted chunks — the classify loop's work list. Sorted by
    /// `(block_number, tx_index)` so classification proceeds in canonical order.
    pub async fn chain_tx_index(
        &self,
        store: &DataStore,
        from_block: u64,
        to_block_excl: Option<u64>,
    ) -> Vec<crate::datastore::WalletTxRef> {
        let query_id =
            store.hypersync_chain_query_id("chain_enrichment", from_block, to_block_excl);
        let mut refs: Vec<crate::datastore::WalletTxRef> = Vec::new();
        if let Ok(indices) = store.list_hypersync_chain_chunk_indices(&query_id).await {
            for idx in indices {
                if let Ok(Some(chunk)) = store.load_hypersync_chain_chunk(&query_id, idx).await {
                    refs.extend(crate::datastore::wallet_txs_from_stored_chunk(&chunk));
                }
            }
        }
        refs.sort_by_key(|r| (r.block_number, r.tx_index));
        refs.dedup_by(|a, b| a.hash == b.hash);
        refs
    }

    /// Distinct ERC-20 token addresses that *moved* in a chain-prefetched range,
    /// read from the cached chunks' `Transfer` logs — **zero RPC**. An ERC-20
    /// `Transfer(address,address,uint256)` has topic0 = the transfer signature
    /// and exactly three topics (from, to indexed; value in data); ERC-721 uses
    /// four (tokenId indexed) and is excluded. This is the asset set a batch
    /// pricer feeds to `build_price_snapshot_for_assets` so the whole window is
    /// priced once instead of per transaction.
    pub async fn chain_erc20_assets(
        &self,
        store: &DataStore,
        from_block: u64,
        to_block_excl: Option<u64>,
    ) -> Vec<Address> {
        // keccak256("Transfer(address,address,uint256)")
        const TRANSFER_TOPIC0: [u8; 32] = [
            0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37,
            0x8d, 0xaa, 0x95, 0x2b, 0xa7, 0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d,
            0xf5, 0x23, 0xb3, 0xef,
        ];
        let query_id =
            store.hypersync_chain_query_id("chain_enrichment", from_block, to_block_excl);
        let mut tokens: std::collections::BTreeSet<Address> = std::collections::BTreeSet::new();
        if let Ok(indices) = store.list_hypersync_chain_chunk_indices(&query_id).await {
            for idx in indices {
                if let Ok(Some(chunk)) = store.load_hypersync_chain_chunk(&query_id, idx).await {
                    for batch in &chunk.logs {
                        for log in batch {
                            let topics: Vec<&_> = log.topics.iter().flatten().collect();
                            if topics.len() == 3
                                && topics[0].as_ref() == TRANSFER_TOPIC0
                                && log.address.is_some()
                            {
                                if let Some(a) = log.address.as_ref() {
                                    tokens.insert(hs_addr(a));
                                }
                            }
                        }
                    }
                }
            }
        }
        tokens.into_iter().collect()
    }

    /// Block-number → unix-timestamp map for a chain-prefetched range, read back
    /// from the persisted chunks — **zero RPC**. Chain enrichment selects the
    /// block timestamp, so the worker can stamp facts and dates without the
    /// per-block `eth_getBlockByNumber` round-trips the wallet path uses.
    pub async fn chain_block_timestamps(
        &self,
        store: &DataStore,
        from_block: u64,
        to_block_excl: Option<u64>,
    ) -> std::collections::BTreeMap<u64, u64> {
        let query_id =
            store.hypersync_chain_query_id("chain_enrichment", from_block, to_block_excl);
        let mut map = std::collections::BTreeMap::new();
        if let Ok(indices) = store.list_hypersync_chain_chunk_indices(&query_id).await {
            for idx in indices {
                if let Ok(Some(chunk)) = store.load_hypersync_chain_chunk(&query_id, idx).await {
                    for batch in &chunk.blocks {
                        for block in batch {
                            if let (Some(number), Some(ts)) =
                                (block.number, block.timestamp.as_ref())
                            {
                                map.insert(number, q_to_u256(ts).saturating_to::<u64>());
                            }
                        }
                    }
                }
            }
        }
        map
    }

    /// Run a log-selecting query and return the logs with their block times.
    ///
    /// The wide-range alternative to `eth_getLogs`: public RPC tiers cap that
    /// method at a handful of blocks, which makes scanning a campaign window
    /// infeasible, while HyperSync serves the whole range in one stream and
    /// returns block timestamps alongside — so the time axis of a
    /// reconstruction costs no extra round-trips.
    ///
    /// # Errors
    /// Returns [`ReconstructionError::Provider`] when no client is configured
    /// or the stream fails.
    pub async fn fetch_log_page(
        &self,
        query: hypersync_client::net_types::query::Query,
    ) -> Result<LogPage, ReconstructionError> {
        let client = self.client.as_ref().ok_or_else(|| {
            ReconstructionError::Provider("HyperSync client unavailable".to_string())
        })?;
        let response = client
            .collect(query, StreamConfig::default())
            .await
            .map_err(|err| ReconstructionError::Provider(summarize_hypersync_error(&err)))?;

        let mut block_timestamps = std::collections::BTreeMap::new();
        for batch in &response.data.blocks {
            for block in batch {
                if let (Some(number), Some(ts)) = (block.number, block.timestamp.as_ref()) {
                    block_timestamps.insert(
                        number,
                        i64::try_from(q_to_u256(ts).saturating_to::<u64>()).unwrap_or(i64::MAX),
                    );
                }
            }
        }

        let mut logs = Vec::new();
        for batch in &response.data.logs {
            for log in batch {
                let (Some(block_number), Some(log_index)) = (log.block_number, log.log_index)
                else {
                    continue;
                };
                let Some(address) = log.address.as_ref() else {
                    continue;
                };
                logs.push(LogRecord {
                    block_number: u64::from(block_number),
                    log_index: u32::try_from(u64::from(log_index)).unwrap_or(u32::MAX),
                    address: Address::from_slice(address.as_ref()),
                    topics: log
                        .topics
                        .iter()
                        .flatten()
                        .map(|topic| B256::from_slice(topic.as_ref()))
                        .collect(),
                    data: log
                        .data
                        .as_ref()
                        .map(|data| data.as_ref().to_vec())
                        .unwrap_or_default(),
                });
            }
        }
        // Deterministic order regardless of how the stream batched.
        logs.sort_by_key(|log| (log.block_number, log.log_index));

        Ok(LogPage {
            logs,
            block_timestamps,
        })
    }

    async fn get_or_fetch(&self, tx_hash: B256) -> Result<Arc<TxEnrichment>, ReconstructionError> {
        if let Some(hit) = self.cache.read().await.get(&tx_hash).cloned() {
            return Ok(hit);
        }
        let enrichment = Arc::new(self.live_fetch(tx_hash).await?);
        self.cache.write().await.insert(tx_hash, enrichment.clone());
        Ok(enrichment)
    }

    /// Single-tx live query against HyperSync (cache miss / single-tx binary path).
    async fn live_fetch(&self, tx_hash: B256) -> Result<TxEnrichment, ReconstructionError> {
        let client = self.client.as_ref().ok_or_else(|| {
            ReconstructionError::Provider(format!(
                "transaction {tx_hash:#x} not preloaded and HyperSync client unavailable"
            ))
        })?;
        let hash = format!("{tx_hash:#x}");
        let query = match self.block_hint {
            Some(b) => transaction_by_hash_query_from(&hash, b, Some(b + 1)),
            None => transaction_by_hash_query(&hash),
        }
        .map_err(|err| ReconstructionError::Provider(format!("hypersync query: {err}")))?;
        let response = client
            .collect(query, StreamConfig::default())
            .await
            .map_err(|err| ReconstructionError::Provider(format!("hypersync collect: {err}")))?;
        let mut built = build_enrichments(
            &response.data.transactions,
            &response.data.logs,
            &response.data.traces,
            &response.data.blocks,
        );
        built
            .remove(&tx_hash)
            .ok_or(ReconstructionError::TransactionNotFound(tx_hash))
    }
}

#[async_trait]
impl ChainProvider for HyperSyncProvider {
    fn chain_id(&self) -> ChainId {
        self.chain_id
    }

    fn provider_id(&self) -> ProviderId {
        ProviderId::Custom("hypersync".to_string())
    }

    async fn fetch_transaction(
        &self,
        tx_hash: B256,
    ) -> Result<RawTransaction, ReconstructionError> {
        Ok(self.get_or_fetch(tx_hash).await?.raw.clone())
    }

    async fn fetch_trace(&self, tx_hash: B256) -> Result<NormalizedCallFrame, ReconstructionError> {
        Ok(self.get_or_fetch(tx_hash).await?.root.clone())
    }

    async fn fetch_prestate_diff(
        &self,
        tx_hash: B256,
    ) -> Result<Option<BalanceDiff>, ReconstructionError> {
        match &self.geth_prestate {
            Some(geth) => geth
                .prestate_diff(tx_hash)
                .await
                .map(Some)
                .map_err(ReconstructionError::from),
            None => Ok(None),
        }
    }
}

/// Build one [`TxEnrichment`] per transaction from batched HyperSync data.
fn build_enrichments(
    txs: &[Vec<Transaction>],
    logs: &[Vec<Log>],
    traces: &[Vec<Trace>],
    blocks: &[Vec<Block>],
) -> HashMap<B256, TxEnrichment> {
    // Index blocks by number and group logs/traces by transaction hash.
    let mut block_by_number: HashMap<u64, &Block> = HashMap::new();
    for batch in blocks {
        for block in batch {
            if let Some(number) = block.number {
                block_by_number.entry(number).or_insert(block);
            }
        }
    }
    let mut logs_by_tx: HashMap<B256, Vec<&Log>> = HashMap::new();
    for batch in logs {
        for log in batch {
            if let Some(hash) = log.transaction_hash.as_ref() {
                logs_by_tx.entry(hs_hash(hash)).or_default().push(log);
            }
        }
    }
    let mut traces_by_tx: HashMap<B256, Vec<&Trace>> = HashMap::new();
    for batch in traces {
        for trace in batch {
            if let Some(hash) = trace.transaction_hash.as_ref() {
                traces_by_tx.entry(hs_hash(hash)).or_default().push(trace);
            }
        }
    }

    let mut out = HashMap::new();
    for batch in txs {
        for tx in batch {
            let Some(hash_raw) = tx.hash.as_ref() else {
                continue;
            };
            let hash = hs_hash(hash_raw);
            if out.contains_key(&hash) {
                continue;
            }
            let block = tx
                .block_number
                .and_then(|n| block_by_number.get(&u64::from(n)).copied());
            let tx_logs = logs_by_tx.get(&hash).map(Vec::as_slice).unwrap_or(&[]);
            let tx_traces = traces_by_tx.get(&hash).map(Vec::as_slice).unwrap_or(&[]);
            match build_one(hash, tx, tx_logs, tx_traces, block) {
                Ok(enrichment) => {
                    out.insert(hash, enrichment);
                }
                Err(err) => {
                    tracing::warn!(tx = %format!("{hash:#x}"), error = %err, "skip hypersync tx");
                }
            }
        }
    }
    out
}

fn build_one(
    hash: B256,
    tx: &Transaction,
    tx_logs: &[&Log],
    tx_traces: &[&Trace],
    block: Option<&Block>,
) -> Result<TxEnrichment, String> {
    let from = tx.from.as_ref().map(hs_addr).unwrap_or(Address::ZERO);
    let to = tx.to.as_ref().map(hs_addr);
    let value = tx.value.as_ref().map(q_to_u256).unwrap_or(U256::ZERO);

    let mut logs: Vec<RawLog> = tx_logs.iter().map(|log| raw_log(log)).collect();
    sort_logs_by_index(&mut logs);

    // Rebuild the nested call tree from flat traces; synthesize a root from the
    // tx itself when the provider returned no traces (e.g. plain value transfer).
    let flats: Vec<FlatTrace> = tx_traces.iter().map(|t| flat_trace(t)).collect();
    let root = if flats.is_empty() {
        synthetic_root(from, to, value, tx.input.as_ref())
    } else {
        build_call_tree(flats, &logs)?
    };
    let traces = synthesize_raw_traces(&root);

    let raw = RawTransaction {
        hash,
        block_number: tx.block_number.map(u64::from).unwrap_or(0),
        tx_index: tx
            .transaction_index
            .map(|i| u64::from(i).min(u32::MAX as u64) as u32)
            .unwrap_or(0),
        from,
        to,
        value,
        gas_used: tx.gas_used.as_ref().map(q_to_u256).unwrap_or(U256::ZERO),
        effective_gas_price: tx
            .effective_gas_price
            .as_ref()
            .or(tx.gas_price.as_ref())
            .map(q_to_u256)
            .unwrap_or(U256::ZERO),
        base_fee: block
            .and_then(|b| b.base_fee_per_gas.as_ref())
            .map(q_to_u256),
        miner: block.and_then(|b| b.miner.as_ref()).map(hs_addr),
        // Success unless the provider explicitly reports failure; reverted txs
        // carry status 0 and suppress success-only movements downstream.
        status: tx.status.as_ref().map(|s| s.to_u8()).unwrap_or(1),
        logs,
        traces,
    };

    Ok(TxEnrichment { raw, root })
}

/// Synthetic single-frame tree for a transaction HyperSync returned no traces for.
fn synthetic_root(
    from: Address,
    to: Option<Address>,
    value: U256,
    input: Option<&Data>,
) -> NormalizedCallFrame {
    let input = input.map(|d| d.as_ref().to_vec()).unwrap_or_default();
    let sighash = (input.len() >= 4).then(|| input[..4].try_into().expect("4 bytes"));
    NormalizedCallFrame {
        call_type: CallType::TopLevel,
        from,
        to,
        value,
        sighash,
        input: None,
        gas: U256::ZERO,
        gas_used: U256::ZERO,
        error: None,
        revert_reason: None,
        calls: Vec::new(),
        logs: Vec::new(),
    }
}

fn flat_trace(t: &Trace) -> FlatTrace {
    let kind = t.type_.as_deref().unwrap_or("call");
    let is_create = kind == "create";
    let is_suicide = kind == "suicide" || kind == "selfdestruct";

    let call_type = if is_create {
        CallType::Create
    } else if is_suicide {
        CallType::SelfDestruct
    } else {
        match t.call_type.as_deref() {
            Some("staticcall") => CallType::StaticCall,
            Some("delegatecall") => CallType::DelegateCall,
            Some("callcode") => CallType::CallCode,
            _ => CallType::Call,
        }
    };

    // Effective callee: called addr / created contract / self-destruct refund target.
    let to = if is_create {
        t.action_address
            .as_ref()
            .or(t.address.as_ref())
            .map(hs_addr)
    } else if is_suicide {
        t.refund_address.as_ref().or(t.to.as_ref()).map(hs_addr)
    } else {
        t.to.as_ref().map(hs_addr)
    };

    let value = if is_suicide {
        t.balance.as_ref().map(q_to_u256).unwrap_or(U256::ZERO)
    } else {
        t.value.as_ref().map(q_to_u256).unwrap_or(U256::ZERO)
    };

    let input = if is_create {
        t.init
            .as_ref()
            .map(|d| d.as_ref().to_vec())
            .unwrap_or_default()
    } else {
        t.input
            .as_ref()
            .map(|d| d.as_ref().to_vec())
            .unwrap_or_default()
    };

    FlatTrace {
        trace_address: t
            .trace_address
            .as_ref()
            .map(|a| a.iter().map(|&x| x.min(u32::MAX as u64) as u32).collect())
            .unwrap_or_default(),
        call_type,
        from: t.from.as_ref().map(hs_addr).unwrap_or(Address::ZERO),
        to,
        value,
        gas: t.gas.as_ref().map(q_to_u256).unwrap_or(U256::ZERO),
        gas_used: t.gas_used.as_ref().map(q_to_u256).unwrap_or(U256::ZERO),
        input,
        error: t.error.clone(),
    }
}

fn raw_log(log: &Log) -> RawLog {
    let mut topics = Vec::with_capacity(4);
    for topic in log.topics.iter().flatten() {
        let bytes: [u8; 32] = topic.as_ref().try_into().unwrap_or([0u8; 32]);
        topics.push(bytes);
    }
    RawLog {
        address: log.address.as_ref().map(hs_addr).unwrap_or(Address::ZERO),
        topics,
        data: log
            .data
            .as_ref()
            .map(|d| d.as_ref().to_vec())
            .unwrap_or_default(),
        log_index: log
            .log_index
            .map(|i| u64::from(i).min(u32::MAX as u64) as u32)
            .unwrap_or(0),
    }
}

fn hs_addr(a: &HsAddress) -> Address {
    Address::from_slice(a.as_ref())
}

fn hs_hash(h: &HsHash) -> B256 {
    B256::from_slice(h.as_ref())
}

/// Reduce a HyperSync failure to one actionable line.
///
/// The client retries internally and each attempt appends its own message, so
/// the raw chain repeats the same body a dozen times. An auth failure in
/// particular deserves to say what to do about it rather than scroll.
fn summarize_hypersync_error(error: &anyhow::Error) -> String {
    let full = format!("{error:#}");
    if full.contains("token has been revoked") {
        return "ENVIO_API_TOKEN has been revoked — create a new one at \
                https://app.envio.dev/api-tokens and update .env"
            .to_string();
    }
    if full.contains("401") || full.contains("403") {
        return "HyperSync rejected the credentials — check ENVIO_API_TOKEN".to_string();
    }
    // Otherwise keep the first link of the chain; the repeats add nothing.
    let first = full
        .split(": http response status code")
        .next()
        .unwrap_or(&full);
    format!("hypersync: {}", first.chars().take(300).collect::<String>())
}

/// One log, reduced to what balance reconstruction needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRecord {
    pub block_number: u64,
    pub log_index: u32,
    pub address: Address,
    pub topics: Vec<B256>,
    pub data: Vec<u8>,
}

/// Logs plus the timestamps of the blocks they landed in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogPage {
    pub logs: Vec<LogRecord>,
    pub block_timestamps: std::collections::BTreeMap<u64, i64>,
}

/// Big-endian `Quantity` → `U256`, truncating to the low 32 bytes if oversized.
fn q_to_u256(q: &Quantity) -> U256 {
    let bytes = q.as_ref();
    if bytes.len() > 32 {
        U256::from_be_slice(&bytes[bytes.len() - 32..])
    } else {
        U256::from_be_slice(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datastore::StoredHyperSyncChunk;
    use hypersync_client::format::{Address as FmtAddress, Hash as FmtHash};

    fn addr(byte: u8) -> FmtAddress {
        [byte; 20].into()
    }
    fn hsh(byte: u8) -> FmtHash {
        [byte; 32].into()
    }

    /// A whole-block chunk (the shape `chain_enrichment_query` streams): two plain
    /// value transfers in block 100, each with a block carrying a timestamp.
    fn chain_chunk() -> StoredHyperSyncChunk {
        let block = Block {
            number: Some(100),
            timestamp: Some(vec![0x65u8].into()),
            ..Default::default()
        };
        let tx1 = Transaction {
            hash: Some(hsh(1)),
            from: Some(addr(0xaa)),
            to: Some(addr(0xbb)),
            value: Some(vec![7u8].into()),
            block_number: Some(100u64.into()),
            transaction_index: Some(0u64.into()),
            ..Default::default()
        };
        let tx2 = Transaction {
            hash: Some(hsh(2)),
            from: Some(addr(0xcc)),
            to: Some(addr(0xdd)),
            value: Some(vec![9u8].into()),
            block_number: Some(100u64.into()),
            transaction_index: Some(1u64.into()),
            ..Default::default()
        };
        StoredHyperSyncChunk {
            schema_version: SCHEMA_VERSION,
            archive_height: None,
            next_block: 101,
            total_execution_time: 0,
            blocks: vec![vec![block]],
            transactions: vec![vec![tx1, tx2]],
            logs: vec![Vec::new()],
            traces: vec![Vec::new()],
        }
    }

    #[tokio::test]
    async fn ingested_chain_chunk_serves_every_tx() {
        // Guards the chain ingest path `chain_prefetch` reuses: a whole-block
        // chunk ingested in memory serves each tx's L0 back for classification.
        let provider = HyperSyncProvider::in_memory(ChainId::Ethereum);
        provider.ingest_chunk(&chain_chunk()).await;

        let raw1 = provider
            .fetch_transaction(B256::from_slice(hsh(1).as_ref()))
            .await
            .unwrap();
        assert_eq!(raw1.from, Address::from([0xaa; 20]));
        assert_eq!(raw1.to, Some(Address::from([0xbb; 20])));
        assert_eq!(raw1.value, U256::from(7));

        // Every tx in the chunk is served (no participant filter dropped one).
        let raw2 = provider
            .fetch_transaction(B256::from_slice(hsh(2).as_ref()))
            .await
            .unwrap();
        assert_eq!(raw2.from, Address::from([0xcc; 20]));
        // And its trace (synthetic root for a plain transfer) is available.
        let trace2 = provider
            .fetch_trace(B256::from_slice(hsh(2).as_ref()))
            .await
            .unwrap();
        assert_eq!(trace2.from, Address::from([0xcc; 20]));
    }
}
