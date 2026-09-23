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
pub mod morpho_blue;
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
pub struct LiveChainAccess {
    rpc: rpc::RpcClient,
    /// The reader for *this campaign's* protocol, or `None` when none applies.
    ///
    /// Held as a trait object rather than a concrete Aave reader: which
    /// protocol a position lives in is a property of the campaign, and baking
    /// in one of them is what made every non-Aave campaign unmeasurable.
    leverage: Option<Box<dyn LeverageReader>>,
    token: Option<erc20::Erc20Reader>,
    /// Lower bound for timestamp-to-block search.
    search_floor: u64,
}

impl std::fmt::Debug for LiveChainAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveChainAccess")
            .field("chain_id", &self.rpc.chain_id())
            .field(
                "leverage",
                &self.leverage.as_ref().map(|reader| reader.protocol()),
            )
            .finish_non_exhaustive()
    }
}

impl LiveChainAccess {
    /// Build access for a campaign whose protocol has already been resolved.
    ///
    /// `leverage` of `None` is a supported state, not a failure: the run still
    /// reports shares, gross and concentration, and says plainly that leverage
    /// was not measured. That is the honest answer for a vault campaign whose
    /// recipients hold no readable position.
    #[must_use]
    pub fn new(
        rpc: rpc::RpcClient,
        token: Option<Address>,
        search_floor: u64,
        leverage: Option<Box<dyn LeverageReader>>,
    ) -> Self {
        Self {
            token: token.map(|address| erc20::Erc20Reader::new(rpc.clone(), address)),
            leverage,
            rpc,
            search_floor,
        }
    }

    /// Build access for a campaign, selecting the reader from its type.
    #[must_use]
    pub fn for_campaign(
        rpc: rpc::RpcClient,
        campaign_kind: &str,
        market_id: Option<&str>,
        token: Option<Address>,
        search_floor: u64,
    ) -> Self {
        let leverage = leverage_reader_for(campaign_kind, market_id, rpc.clone());
        Self::new(rpc, token, search_floor, leverage)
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
        // No reader for this campaign's protocol is a refusal, not a zero
        // position. `UnknownChain` carries the protocol name so the run's
        // refusal says which one went unread.
        let reader = self.leverage.as_ref().ok_or(AdapterError::UnknownChain {
            protocol: "no leverage reader for this campaign type",
            chain_id: self.rpc.chain_id(),
        })?;
        reader.read(address, block).await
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

/// Choose the leverage reader a campaign's positions live in.
///
/// Selection is by campaign **type**, not by guessing from the params: a
/// `MORPHOSUPPLY` campaign's positions are Morpho market positions and an
/// `AAVE_SUPPLY` campaign's are Aave reserve positions, and reading one with
/// the other's adapter would return a confident zero rather than an error.
///
/// Returns `None` when no reader applies — a MetaMorpho vault campaign
/// (`ERC20LOGPROCESSOR`), a Euler or Dolomite market, a Uniswap position. That
/// is a coverage gap the run then reports, not a reason to substitute a reader
/// that would answer about the wrong thing.
#[must_use]
pub fn leverage_reader_for(
    campaign_kind: &str,
    market_id: Option<&str>,
    rpc: rpc::RpcClient,
) -> Option<Box<dyn LeverageReader>> {
    match campaign_kind.to_ascii_uppercase().as_str() {
        // Aave V3 reserves. `getUserAccountData` on the V3 Pool aggregates
        // them account-wide, which is why no market id is needed.
        "AAVE_SUPPLY" | "AAVE_BORROW" | "AAVE_NET_LENDING" => aave_v3::AaveV3Reader::for_chain(rpc)
            .ok()
            .map(|reader| Box::new(reader) as Box<dyn LeverageReader>),

        // Morpho Blue markets. Unlike Aave there is no account-wide view, so a
        // campaign that names no market cannot be read at all.
        "MORPHOSUPPLY" | "MORPHOCOLLATERAL" | "MORPHOBORROW" => {
            let id: alloy_primitives::B256 = market_id?.parse().ok()?;
            morpho_blue::MorphoBlueReader::for_chain(rpc, id)
                .ok()
                .map(|reader| Box::new(reader) as Box<dyn LeverageReader>)
        }

        // Everything else deliberately reads nothing. The two exclusions worth
        // naming, because both match an obvious prefix and both would return a
        // confident wrong answer:
        //
        // * `MORPHOVAULT` — a MetaMorpho vault campaign rewards holders of
        //   *vault shares*. The vault holds the Blue market position, not the
        //   recipient, so reading the recipient's Blue position returns zero.
        // * `AAVE_V4_*` — V4 is a different pool contract. Reading it through
        //   the V3 Pool returns that address's unrelated V3 position, which is
        //   not the campaign's capital at all.
        //
        // Both are coverage gaps the run reports, and both are strictly better
        // than a number about the wrong position.
        _ => None,
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    const MARKET: &str = "0x64d65c9a2d91c36d56fbc42d69e979335320169b3df63bf92789e2c8883fcc64";

    fn rpc(chain: u64) -> rpc::RpcClient {
        rpc::RpcClient::new("http://invalid".to_string(), chain)
    }

    #[test]
    fn aave_campaign_types_select_the_aave_reader() {
        for kind in ["AAVE_SUPPLY", "AAVE_NET_LENDING", "AAVE_BORROW"] {
            let reader = leverage_reader_for(kind, None, rpc(1)).expect(kind);
            assert_eq!(reader.protocol(), "aave_v3", "{kind}");
        }
    }

    #[test]
    fn morpho_campaign_types_select_the_morpho_reader() {
        for kind in ["MORPHOSUPPLY", "MORPHOCOLLATERAL", "MORPHOBORROW"] {
            let reader = leverage_reader_for(kind, Some(MARKET), rpc(1)).expect(kind);
            assert_eq!(reader.protocol(), "morpho_blue", "{kind}");
        }
    }

    #[test]
    fn a_morpho_campaign_without_a_market_id_gets_no_reader() {
        // Unlike Aave there is no account-wide view to fall back on: without a
        // market id there is nothing to read, and a reader that returned zero
        // would be worse than none.
        assert!(leverage_reader_for("MORPHOSUPPLY", None, rpc(1)).is_none());
        assert!(leverage_reader_for("MORPHOSUPPLY", Some("not-a-market"), rpc(1)).is_none());
    }

    #[test]
    fn protocols_with_no_reader_yield_none_rather_than_a_substitute() {
        // Reading a Euler or Dolomite position with the Aave adapter would
        // return a confident zero, not an error.
        for kind in [
            "ERC20LOGPROCESSOR",
            "EULER",
            "DOLOMITE_NET_LENDING",
            "UNISWAP_V4",
            "MORPHOVAULT",
            "AAVE_V4_HUB_NET_LENDING",
            "",
        ] {
            assert!(
                leverage_reader_for(kind, Some(MARKET), rpc(1)).is_none(),
                "{kind} must not select a reader"
            );
        }
    }

    #[test]
    fn selection_is_case_insensitive_on_the_campaign_type() {
        assert_eq!(
            leverage_reader_for("aave_supply", None, rpc(1))
                .expect("reader")
                .protocol(),
            "aave_v3"
        );
    }

    #[test]
    fn an_unsupported_chain_yields_no_reader_for_either_protocol() {
        assert!(leverage_reader_for("AAVE_SUPPLY", None, rpc(999_999)).is_none());
        assert!(leverage_reader_for("MORPHOSUPPLY", Some(MARKET), rpc(999_999)).is_none());
    }

    #[tokio::test]
    async fn access_without_a_reader_refuses_rather_than_reporting_zero_leverage() {
        use crate::run::derive::ChainAccess;
        let access = LiveChainAccess::for_campaign(rpc(1), "ERC20LOGPROCESSOR", None, None, 1);
        let result = access.leverage(Address::ZERO, 1).await;
        assert!(matches!(result, Err(AdapterError::UnknownChain { .. })));
    }
}
