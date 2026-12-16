//! HyperSync-backed reconstruction access.
//!
//! Verify mode has to scan a campaign's whole block range for `Transfer` logs,
//! and `eth_getLogs` cannot do that on public RPC tiers: Alchemy's free plan
//! caps it at 10 blocks and QuickNode's discover plan at 5, against windows tens
//! of thousands of blocks wide. HyperSync serves the range in one stream and
//! returns block timestamps with it, so the time axis costs nothing extra.
//!
//! The split is deliberate: **HyperSync for ranges, RPC for point reads.**
//! HyperSync cannot evaluate `balanceOf` — that is an `eth_call` — and the
//! anchor needs exactly a handful of those per recipient, which every tier
//! allows. Timestamps observed during a log scan are cached so a later
//! `block_timestamp` for the same block costs nothing.

use std::collections::BTreeMap;

use alloy_primitives::{Address, U256};
use async_trait::async_trait;
use paralens_txn::reconstruction::ingestion::HyperSyncProvider;
use paralens_txn::wallet_query::token_transfer_logs_query;
use tokio::sync::RwLock;

use crate::adapters::erc20::Erc20Reader;
use crate::adapters::rpc::{LogEntry, RpcClient};
use crate::adapters::AdapterError;
use crate::positions::erc20::TRANSFER_TOPIC0_HEX;
use crate::run::verify::ReconstructionAccess;

/// Reconstruction access backed by HyperSync for logs and RPC for state.
pub struct HyperSyncReconstruction {
    hypersync: HyperSyncProvider,
    rpc: RpcClient,
    /// Lower bound for timestamp-to-block search.
    search_floor: u64,
    /// Block timestamps observed during log scans, so the time axis of a
    /// reconstruction is free after the scan that produced it.
    block_times: RwLock<BTreeMap<u64, i64>>,
}

impl std::fmt::Debug for HyperSyncReconstruction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HyperSyncReconstruction")
            .field("chain_id", &self.rpc.chain_id())
            .finish_non_exhaustive()
    }
}

impl HyperSyncReconstruction {
    #[must_use]
    pub fn new(hypersync: HyperSyncProvider, rpc: RpcClient, search_floor: u64) -> Self {
        Self {
            hypersync,
            rpc,
            search_floor,
            block_times: RwLock::new(BTreeMap::new()),
        }
    }

    /// Timestamps gathered so far, for time-weighting without further calls.
    pub async fn known_block_times(&self) -> BTreeMap<u64, i64> {
        self.block_times.read().await.clone()
    }
}

#[async_trait]
impl ReconstructionAccess for HyperSyncReconstruction {
    fn chain_id(&self) -> u64 {
        self.rpc.chain_id()
    }

    async fn block_at_timestamp(&self, timestamp: i64) -> Result<u64, AdapterError> {
        Ok(self
            .rpc
            .block_at_timestamp(timestamp, self.search_floor)
            .await?
            .number)
    }

    async fn block_timestamp(&self, block: u64) -> Result<i64, AdapterError> {
        if let Some(known) = self.block_times.read().await.get(&block) {
            return Ok(*known);
        }
        let stamp = self.rpc.block_by_number(block).await?.timestamp;
        self.block_times.write().await.insert(block, stamp);
        Ok(stamp)
    }

    async fn balance_of(
        &self,
        token: Address,
        holder: Address,
        block: u64,
    ) -> Result<U256, AdapterError> {
        Erc20Reader::new(self.rpc.clone(), token)
            .balance_of(holder, block)
            .await
    }

    async fn transfer_logs(
        &self,
        token: Address,
        holder: Address,
        from_block: u64,
        to_block: u64,
    ) -> Result<Vec<LogEntry>, AdapterError> {
        let holder_topic = format!("0x{:0>64}", hex::encode(holder.as_slice()));
        let query = token_transfer_logs_query(
            &format!("{token:#x}"),
            &holder_topic,
            TRANSFER_TOPIC0_HEX,
            from_block,
            Some(to_block.saturating_add(1)),
        )
        .map_err(|error| {
            AdapterError::Rpc(crate::adapters::rpc::RpcError::Malformed(format!(
                "hypersync query: {error}"
            )))
        })?;

        let page = self
            .hypersync
            .fetch_log_page(query)
            .await
            .map_err(|error| {
                AdapterError::Rpc(crate::adapters::rpc::RpcError::Transport(format!(
                    "hypersync: {error}"
                )))
            })?;

        // Timestamps arrive with the logs; keep them so time-weighting is free.
        self.block_times
            .write()
            .await
            .extend(page.block_timestamps.iter().map(|(k, v)| (*k, *v)));

        Ok(page
            .logs
            .into_iter()
            .map(|log| LogEntry {
                block_number: log.block_number,
                log_index: log.log_index,
                topics: log.topics.into_iter().map(|topic| topic.0).collect(),
                data: log.data,
            })
            .collect())
    }

    /// Point reads go to the RPC, as `balance_of` does; HyperSync serves logs.
    fn venue_reader(
        &self,
        position: &crate::positions::venue::VenuePosition,
    ) -> Result<Box<dyn crate::positions::venue::VenuePositionReader + '_>, AdapterError> {
        crate::adapters::venue::live_venue_reader(&self.rpc, position)
    }
}
