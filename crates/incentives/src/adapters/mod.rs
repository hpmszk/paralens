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
pub mod dolomite;
pub mod endpoints;
pub mod erc20;
pub mod erc4626;
pub mod hypersync;
pub mod morpho_blue;
pub mod rpc;
pub mod uniswap_v4;
pub mod venue;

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
    /// The market exists as an id but carries no parameters on this chain.
    ///
    /// Distinct from [`Self::ShortReturn`] because the two demand different
    /// responses and used to be indistinguishable: a short return is a broken
    /// endpoint, while an unset market is almost always a *correct* response to
    /// the *wrong question* — most often a market id from another chain. The
    /// shared variant reported that case as "returned 160 bytes, expected at
    /// least 160", which is both self-contradictory and points at the endpoint
    /// rather than at the mismatch.
    #[error(
        "{protocol} has no market {market_id} on chain {chain_id}; \
         the id is well-formed but unset there, which usually means it belongs to another chain"
    )]
    MarketUnknown {
        protocol: &'static str,
        market_id: String,
        chain_id: u64,
    },
    /// A reader was asked for on a chain that is not the campaign's.
    ///
    /// The engine's rule is that a position is never read from a chain the
    /// campaign does not compute on. This is that rule as a type: the reader is
    /// not constructed at all, so there is no path on which a wrong-chain read
    /// can be attempted and no chance of a same-id collision returning a
    /// confident wrong number.
    #[error(
        "campaign computes on chain {campaign_chain} but the configured RPC serves chain \
         {rpc_chain}; refusing to read another chain's contracts"
    )]
    ChainMismatch { campaign_chain: u64, rpc_chain: u64 },
    /// The address a vault campaign names does not behave like an ERC-4626 vault.
    #[error("{vault} is not an ERC-4626 vault: {detail}")]
    NotAVault { vault: String, detail: &'static str },
}

/// Reads an address's collateral and debt from a lending protocol.
#[async_trait]
pub trait LeverageReader: Send + Sync {
    /// Human-readable protocol name, for refusal details.
    fn protocol(&self) -> &'static str;

    /// Collateral and debt at `block`.
    async fn read(&self, address: Address, block: u64) -> Result<AccountState, AdapterError>;

    /// Collateral and debt at `block`, across every position the reward rows
    /// routed to this recipient.
    ///
    /// Most venues key a position by address alone and ignore `routes`.
    /// Dolomite and Uniswap do not: an owner holds many numbered accounts or
    /// many liquidity NFTs, and Merkl's reward `reason` names each one. Two
    /// distinct failures follow from ignoring them — reading the owner's
    /// default account finds nothing (72% of Dolomite rows), and reading one
    /// handle of several values a fraction of the position (14 of 27 Uniswap
    /// recipients hold more than one, between them 74% of that campaign's
    /// reward weight).
    ///
    /// `routes` is sorted and deduplicated by the caller, so a reader that sums
    /// over it produces the same total every run.
    async fn read_routed(
        &self,
        address: Address,
        _routes: &[&str],
        block: u64,
    ) -> Result<AccountState, AdapterError> {
        self.read(address, block).await
    }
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

    /// Build chain access for a campaign, selecting the reader from its type
    /// and refusing a wrong-chain endpoint.
    ///
    /// # Errors
    /// [`AdapterError::ChainMismatch`] when the RPC does not serve
    /// `campaign_chain`.
    pub fn for_campaign(
        rpc: rpc::RpcClient,
        campaign_kind: &str,
        market_id: Option<&str>,
        token: Option<Address>,
        search_floor: u64,
        campaign_chain: u64,
    ) -> Result<Self, AdapterError> {
        let leverage = leverage_reader_for(campaign_kind, market_id, rpc.clone(), campaign_chain)?;
        Ok(Self::new(rpc, token, search_floor, leverage))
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

    async fn leverage(
        &self,
        address: Address,
        routes: &[&str],
        block: u64,
    ) -> Result<AccountState, AdapterError> {
        // No reader for this campaign's protocol is a refusal, not a zero
        // position. `UnknownChain` carries the protocol name so the run's
        // refusal says which one went unread.
        let reader = self.leverage.as_ref().ok_or(AdapterError::UnknownChain {
            protocol: "no leverage reader for this campaign type",
            chain_id: self.rpc.chain_id(),
        })?;
        reader.read_routed(address, routes, block).await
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

    fn venue_reader(
        &self,
        position: &crate::positions::venue::VenuePosition,
    ) -> Result<Box<dyn crate::positions::venue::VenuePositionReader + '_>, AdapterError> {
        venue::live_venue_reader(&self.rpc, position)
    }
}

/// Choose the leverage reader a campaign's positions live in, on the campaign's
/// own chain.
///
/// Selection is by campaign **type**, not by guessing from the params: a
/// `MORPHOSUPPLY` campaign's positions are Morpho market positions and an
/// `AAVE_SUPPLY` campaign's are Aave reserve positions, and reading one with
/// the other's adapter would return a confident zero rather than an error.
///
/// `campaign_chain` is **required**, and a mismatch against the RPC's chain
/// refuses before any reader exists. This is the rule "never read a chain the
/// campaign does not compute on" expressed as a type rather than as discipline.
/// It is not hypothetical: a live Base campaign was run against an Ethereum
/// endpoint and its Morpho market id simply did not exist there, which the
/// unset-market guard caught — by luck. Had the id collided with a real mainnet
/// market, the run would have reported that unrelated market's positions as the
/// campaign's, with correct-looking lineage and a reproducible hash. A wrong
/// number that re-derives is the worst thing this engine can emit.
///
/// Returns `Ok(None)` when no reader applies — a MetaMorpho vault campaign
/// (`ERC20LOGPROCESSOR`), a Euler or Dolomite market, a Uniswap position. That
/// is a coverage gap the run reports, not a reason to substitute a reader that
/// would answer about the wrong thing.
///
/// # Errors
/// [`AdapterError::ChainMismatch`] when the RPC does not serve the campaign's
/// compute chain.
pub fn leverage_reader_for(
    campaign_kind: &str,
    venue_id: Option<&str>,
    rpc: rpc::RpcClient,
    campaign_chain: u64,
) -> Result<Option<Box<dyn LeverageReader>>, AdapterError> {
    leverage_reader_with(campaign_kind, venue_id, rpc, campaign_chain, None)
}

/// Reader selection, with an optional pre-built reader for venues the generic
/// selector cannot construct on its own.
///
/// Uniswap V4 is the one such venue: valuing a liquidity position needs the
/// pool manager's address and a price for each of the pool's two currencies,
/// neither of which this signature carries. The caller assembles it from the
/// campaign's params and hands it in; everything else is still chosen by type.
///
/// # Errors
/// [`AdapterError::ChainMismatch`] when the RPC does not serve the campaign's
/// compute chain.
pub fn leverage_reader_with(
    campaign_kind: &str,
    venue_id: Option<&str>,
    rpc: rpc::RpcClient,
    campaign_chain: u64,
    injected: Option<Box<dyn LeverageReader>>,
) -> Result<Option<Box<dyn LeverageReader>>, AdapterError> {
    if rpc.chain_id() != campaign_chain {
        return Err(AdapterError::ChainMismatch {
            campaign_chain,
            rpc_chain: rpc.chain_id(),
        });
    }
    if campaign_kind.eq_ignore_ascii_case("UNISWAP_V4") {
        return Ok(injected);
    }
    Ok(leverage_reader_on_chain(campaign_kind, venue_id, rpc))
}

/// Reader selection once the chain is known to match.
fn leverage_reader_on_chain(
    campaign_kind: &str,
    venue_id: Option<&str>,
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
            let id: alloy_primitives::B256 = venue_id?.parse().ok()?;
            morpho_blue::MorphoBlueReader::for_chain(rpc, id)
                .ok()
                .map(|reader| Box::new(reader) as Box<dyn LeverageReader>)
        }

        // ERC-4626 vault shares. The recipient holds shares; the vault holds
        // the market position. `convertToAssets(balanceOf(holder))` prices the
        // former, which is the only thing the recipient actually owns.
        //
        // The venue id here is the vault address, from the opportunity's
        // `identifier` rather than the campaign's params — a vault campaign
        // names no market.
        // Dolomite aggregates an account across every market into a USD
        // supply/borrow pair, so no venue id is needed — the same reason Aave
        // needs none.
        "DOLOMITE_NET_LENDING" | "DOLOMITE_SUPPLY" | "DOLOMITE_BORROW" => {
            dolomite::DolomiteReader::for_chain(rpc)
                .ok()
                .map(|reader| Box::new(reader) as Box<dyn LeverageReader>)
        }

        // ERC-4626 shares. Euler's EVK vaults conform, so a Euler campaign is
        // read the same way as a MetaMorpho one — verified against the live
        // eHYBOND-1 vault, which answers `asset`, `totalAssets` and
        // `convertToAssets` correctly.
        "ERC20LOGPROCESSOR" | "MORPHOVAULT" | "EULER" => {
            let vault: Address = venue_id?.parse().ok()?;
            Some(Box::new(erc4626::Erc4626Reader::new(rpc, vault)) as Box<dyn LeverageReader>)
        }

        // Everything else deliberately reads nothing. The exclusion worth
        // naming, because it matches an obvious prefix and would return a
        // confident wrong answer:
        //
        // * `AAVE_V4_*` — V4 is a different pool contract. Reading it through
        //   the V3 Pool returns that address's unrelated V3 position, which is
        //   not the campaign's capital at all.
        //
        // These are coverage gaps the run reports, and strictly better than a
        // number about the wrong position.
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

    /// Select a reader on an RPC that already serves the campaign's chain.
    fn on_chain(kind: &str, market: Option<&str>, chain: u64) -> Option<Box<dyn LeverageReader>> {
        leverage_reader_for(kind, market, rpc(chain), chain).expect("chains match")
    }

    #[test]
    fn aave_campaign_types_select_the_aave_reader() {
        for kind in ["AAVE_SUPPLY", "AAVE_NET_LENDING", "AAVE_BORROW"] {
            let reader = on_chain(kind, None, 1).expect(kind);
            assert_eq!(reader.protocol(), "aave_v3", "{kind}");
        }
    }

    #[test]
    fn morpho_campaign_types_select_the_morpho_reader() {
        for kind in ["MORPHOSUPPLY", "MORPHOCOLLATERAL", "MORPHOBORROW"] {
            let reader = on_chain(kind, Some(MARKET), 1).expect(kind);
            assert_eq!(reader.protocol(), "morpho_blue", "{kind}");
        }
    }

    const VAULT: &str = "0x6dC58a0FdfC8D694e571DC59B9A52EEEa780E6bf";

    #[test]
    fn vault_campaign_types_select_the_erc4626_reader() {
        // The change that made $25.5M of live vault spend measurable: the
        // recipient holds shares, not the underlying market position.
        for kind in ["ERC20LOGPROCESSOR", "MORPHOVAULT"] {
            let reader = on_chain(kind, Some(VAULT), 1).expect(kind);
            assert_eq!(reader.protocol(), "erc4626", "{kind}");
        }
    }

    #[test]
    fn a_vault_campaign_without_a_vault_address_gets_no_reader() {
        assert!(on_chain("ERC20LOGPROCESSOR", None, 1).is_none());
        assert!(on_chain("ERC20LOGPROCESSOR", Some("not-an-address"), 1).is_none());
        // A Morpho market id is 32 bytes and is not an address; a vault
        // campaign handed one must not quietly truncate it.
        assert!(on_chain("ERC20LOGPROCESSOR", Some(MARKET), 1).is_none());
    }

    #[test]
    fn a_morpho_campaign_without_a_market_id_gets_no_reader() {
        // Unlike Aave there is no account-wide view to fall back on: without a
        // market id there is nothing to read, and a reader that returned zero
        // would be worse than none.
        assert!(on_chain("MORPHOSUPPLY", None, 1).is_none());
        assert!(on_chain("MORPHOSUPPLY", Some("not-a-market"), 1).is_none());
    }

    #[test]
    fn protocols_with_no_reader_yield_none_rather_than_a_substitute() {
        // Reading a Euler or Dolomite position with the Aave adapter would
        // return a confident zero, not an error.
        for kind in ["UNISWAP_V4", "AAVE_V4_HUB_NET_LENDING", ""] {
            assert!(
                on_chain(kind, Some(MARKET), 1).is_none(),
                "{kind} must not select a reader"
            );
        }
    }

    #[test]
    fn selection_is_case_insensitive_on_the_campaign_type() {
        assert_eq!(
            on_chain("aave_supply", None, 1).expect("reader").protocol(),
            "aave_v3"
        );
    }

    #[test]
    fn an_unsupported_chain_yields_no_reader_for_either_protocol() {
        // The campaign really does compute on 999_999; the refusal is that no
        // deployment is configured there, not that the endpoint is wrong.
        assert!(on_chain("AAVE_SUPPLY", None, 999_999).is_none());
        assert!(on_chain("MORPHOSUPPLY", Some(MARKET), 999_999).is_none());
    }

    #[test]
    fn a_campaign_on_another_chain_refuses_before_a_reader_exists() {
        // The live failure this pins: a Base campaign (8453) was run against an
        // Ethereum endpoint. Its Morpho market id did not exist on mainnet, so
        // the unset-market guard caught it — by luck. A colliding id would have
        // reported an unrelated mainnet market as the campaign's position, with
        // correct lineage and a reproducible hash.
        // `expect_err` is unavailable: the Ok type is a trait object and not
        // `Debug`, so the refusal is matched directly.
        match leverage_reader_for("MORPHOCOLLATERAL", Some(MARKET), rpc(1), 8453) {
            Err(AdapterError::ChainMismatch {
                campaign_chain: 8453,
                rpc_chain: 1,
            }) => {}
            Err(other) => panic!("wrong refusal: {other}"),
            Ok(_) => panic!("a Base campaign on an Ethereum endpoint must refuse"),
        }
    }

    #[test]
    fn the_chain_guard_runs_before_reader_selection() {
        // Even a campaign type that would select no reader anyway must report
        // the mismatch: "no reader for this type" and "wrong chain entirely"
        // call for different fixes, and collapsing them hides the second.
        for kind in ["ERC20LOGPROCESSOR", "EULER", "AAVE_SUPPLY", ""] {
            assert!(
                matches!(
                    leverage_reader_for(kind, None, rpc(1), 8453),
                    Err(AdapterError::ChainMismatch { .. })
                ),
                "{kind} on the wrong chain must report the mismatch"
            );
        }
    }

    #[test]
    fn a_matching_chain_passes_the_guard_for_every_supported_chain() {
        for chain in [1_u64, 8453] {
            assert!(leverage_reader_for("AAVE_SUPPLY", None, rpc(chain), chain).is_ok());
        }
    }

    #[test]
    fn the_mismatch_message_names_both_chains() {
        // The message is the whole value of the variant: the previous failure
        // read "returned 160 bytes, expected at least 160", which pointed at
        // the endpoint rather than at the chain.
        let text = match leverage_reader_for("MORPHOSUPPLY", Some(MARKET), rpc(1), 8453) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("mismatch must refuse"),
        };
        assert!(text.contains("8453"), "{text}");
        assert!(text.contains("chain 1"), "{text}");
    }

    #[tokio::test]
    async fn access_without_a_reader_refuses_rather_than_reporting_zero_leverage() {
        use crate::run::derive::ChainAccess;
        let access =
            LiveChainAccess::for_campaign(rpc(1), "EULER", None, None, 1, 1).expect("chains match");
        let result = access.leverage(Address::ZERO, &[], 1).await;
        assert!(matches!(result, Err(AdapterError::UnknownChain { .. })));
    }

    #[test]
    fn chain_access_cannot_be_built_against_the_wrong_chain() {
        match LiveChainAccess::for_campaign(rpc(1), "AAVE_SUPPLY", None, None, 1, 8453) {
            Err(AdapterError::ChainMismatch {
                campaign_chain: 8453,
                rpc_chain: 1,
            }) => {}
            Err(other) => panic!("wrong refusal: {other}"),
            Ok(_) => panic!("wrong-chain access must not be constructible"),
        }
    }
}
