//! Protocol state readers.
//!
//! Derive mode needs two different questions answered, and conflating them is
//! the mistake this module is shaped to prevent:
//!
//! * **Does this address hold the incentivized asset directly?**
//!   Campaign-scoped, answered by [`erc20`]. A recipient with rewards but no
//!   holding is behind a forwarder, and its leverage is unreadable here.
//! * **How levered is this address?** Account-scoped, answered by [`aave_v3`].
//!   Aave reports collateral and debt across every reserve the address touches,
//!   which is a property of the address, not of the campaign position — hence
//!   [`crate::economics::equity::AccountScope`].
//!
//! Both are point-in-time `eth_call`s. No event reconstruction happens here;
//! that is verify mode's job.

pub mod aave_v3;
pub mod erc20;
pub mod hypersync;
pub mod rpc;

use alloy_primitives::Address;
use async_trait::async_trait;

use crate::economics::equity::AccountState;

#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error(transparent)]
    Rpc(#[from] rpc::RpcError),
    #[error("{protocol} has no deployment configured for chain {chain_id}")]
    UnknownChain {
        protocol: &'static str,
        chain_id: u64,
    },
    #[error("{protocol} returned {bytes} bytes for {call}, expected at least {expected}")]
    ShortReturn {
        protocol: &'static str,
        call: &'static str,
        bytes: usize,
        expected: usize,
    },
}

/// Reads an address's collateral and debt from a lending protocol.
#[async_trait]
pub trait LeverageReader: Send + Sync {
    /// Human-readable protocol name, for refusal details.
    fn protocol(&self) -> &'static str;

    /// Collateral and debt at `block`.
    async fn read(&self, address: Address, block: u64) -> Result<AccountState, AdapterError>;
}

/// Live chain access: an RPC endpoint plus the readers derive mode needs.
///
/// The incentivized token is optional — a campaign whose target is not an ERC-20
/// simply cannot answer "does this address hold it directly", and says so rather
/// than guessing.
#[derive(Debug, Clone)]
pub struct LiveChainAccess {
    rpc: rpc::RpcClient,
    aave: aave_v3::AaveV3Reader,
    token: Option<erc20::Erc20Reader>,
    /// Lower bound for timestamp-to-block search.
    search_floor: u64,
}

impl LiveChainAccess {
    /// # Errors
    /// Returns [`AdapterError::UnknownChain`] when the chain has no configured
    /// Aave deployment.
    pub fn new(
        rpc: rpc::RpcClient,
        token: Option<Address>,
        search_floor: u64,
    ) -> Result<Self, AdapterError> {
        let aave = aave_v3::AaveV3Reader::for_chain(rpc.clone())?;
        Ok(Self {
            token: token.map(|address| erc20::Erc20Reader::new(rpc.clone(), address)),
            aave,
            rpc,
            search_floor,
        })
    }
}

#[async_trait]
impl crate::run::derive::ChainAccess for LiveChainAccess {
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

    async fn leverage(&self, address: Address, block: u64) -> Result<AccountState, AdapterError> {
        self.aave.read(address, block).await
    }

    async fn holds_incentivized_asset(
        &self,
        address: Address,
        block: u64,
    ) -> Result<bool, AdapterError> {
        let Some(token) = &self.token else {
            return Ok(false);
        };
        Ok(!token.balance_of(address, block).await?.is_zero())
    }
}

#[async_trait]
impl crate::run::verify::ReconstructionAccess for LiveChainAccess {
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
        Ok(self.rpc.block_by_number(block).await?.timestamp)
    }

    async fn balance_of(
        &self,
        token: Address,
        holder: Address,
        block: u64,
    ) -> Result<alloy_primitives::U256, AdapterError> {
        erc20::Erc20Reader::new(self.rpc.clone(), token)
            .balance_of(holder, block)
            .await
    }

    async fn transfer_logs(
        &self,
        token: Address,
        holder: Address,
        from_block: u64,
        to_block: u64,
    ) -> Result<Vec<rpc::LogEntry>, AdapterError> {
        crate::positions::erc20::fetch_transfer_logs(&self.rpc, token, holder, from_block, to_block)
            .await
    }
}
