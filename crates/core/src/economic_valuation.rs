//! CLI-side valuation snapshot construction.
//!
//! This module performs the live price fetch that ParaLens Core intentionally
//! does not perform. The fetched prices are converted into a pinned snapshot and
//! then passed into L6 as deterministic input.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use alloy_primitives::{Address, B256, I256, U256};
use tiny_keccak::{Hasher, Keccak};

use crate::l1_evidence::Evidence;
use crate::l2_ledger::asset_lane_id;
use crate::l2_ledger::tvfg::LaneId;
use crate::l6_economic::policy::{FixedPointAmount, PinnedPrice, PriceConfidence, PriceSnapshot};
use crate::l6_economic::{EconomicCost, RealizedPnl, TransactionEconomicOutcome};
use crate::pricing::PriceFailure;
use crate::reconstruction::{AssetId, MovementSource};
use crate::registry::types::AssetRelationKind;
use crate::registry::RegistryResolver;

/// Outcome of pricing a single asset: a pinned price, or a typed reason it
/// could not be priced. Distinct from the outer `Result`, which is reserved for
/// fatal RPC failures that should abort the whole snapshot.
type PriceResult = Result<PinnedPrice, PriceFailure>;

/// Max recursion depth when deriving a derivative's price from its underlying
/// (e.g. wstETH → stETH → ETH). Guards against cyclic registry relations.
const MAX_DERIVATION_DEPTH: u8 = 4;

const USD_PRICE_SCALE: u32 = 8;
const USD_QUOTE_LANE: [u8; 32] = [b'U'; 32];
const CHAINLINK_ETH_USD: &str = "0x5f4ec3df9cbd43714fe2740f5e3616155c5b8419";
const WETH: &str = "0xc02aaa39b223fe8d0a0e5c4f27ead9083c756cc2";
const USDC: &str = "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48";
const USDT: &str = "0xdac17f958d2ee523a2206206994597c13d831ec7";
const DAI: &str = "0x6b175474e89094c44da98b954eedeac495271d0f";
const WBTC: &str = "0x2260fac5e5542a773aa44fbcfedf7c193bc2c599";
/// Per-asset Chainlink USD price feeds (token address -> aggregator address),
/// all mainnet, lowercased to skip EIP-55 checksum validation. WBTC anchors to
/// the BTC/USD feed; the rest are high-liquidity tokens whose oracle price is
/// far more reliable than thin DEX pools.
const CHAINLINK_TOKEN_FEEDS: &[(&str, &str)] = &[
    // WBTC -> BTC/USD
    (WBTC, "0xf4030086522a5beea4988f8ca5b36dbc97bee88c"),
    // LINK -> LINK/USD
    (
        "0x514910771af9ca656af840dff83e8264ecf986ca",
        "0x2c1d072e956affc0d435cb7ac38ef18d24d9127c",
    ),
    // UNI -> UNI/USD
    (
        "0x1f9840a85d5af5bf1d1762f925bdaddc4201f984",
        "0x553303d460ee0afb37edff9be42922d8ff63220e",
    ),
    // AAVE -> AAVE/USD
    (
        "0x7fc66500c84a76ad7e9c93437bfc5ac33e2ddae9",
        "0x547a514d5e3769680ce22b2361c10ea13619e8a9",
    ),
    // COMP -> COMP/USD
    (
        "0xc00e94cb662c3520282e6f5717214004a7f26888",
        "0xdbd020caef83efd542f4de03e3cf0c28a4428bd5",
    ),
];
const UNISWAP_V2_FACTORY: &str = "0x5C69bEe701ef814a2B6a3EDD4B1652CB9cc5aA6f";
const UNISWAP_V3_FACTORY: &str = "0x1F98431c8aD98523631AE4a59f267346ea31F984";
const UNISWAP_V2_INIT_CODE_HASH: [u8; 32] =
    hex32("96e8ac4277198ff8b6f785478aa9a39f403cb768dd02cbee326c3e7da348845f");
const UNISWAP_V3_INIT_CODE_HASH: [u8; 32] =
    hex32("e34f199b19b2b4f47f68442619d555527d244f78a3297ea89325f843f87b8b54");
const V3_FEE_TIERS: [u32; 3] = [500, 3_000, 10_000];
// Quote anchors for DEX discovery. WETH gives the TOKEN→WETH→USD hop via the
// ETH/USD oracle; DAI extends coverage to tokens that only pair against DAI.
const QUOTE_TOKENS: [&str; 4] = [USDC, USDT, DAI, WETH];
const MIN_V3_RAW_LIQUIDITY: u128 = 10_000;
/// Minimum quote-side USD depth a V3 pool must hold to be trusted. This is the
/// real filter (raw in-range liquidity `L` is not comparable across pools);
/// pools below it degrade to unpriced rather than producing a manipulable price.
const MIN_V3_QUOTE_LIQUIDITY_USD: f64 = 25_000.0;
const MIN_V2_QUOTE_LIQUIDITY_USD: f64 = 10_000.0;
const MAX_REASONABLE_TOKEN_PRICE_USD: f64 = 1_000_000.0;
const V3_TWAP_SECONDS: u32 = 360;
const SEL_GET_RESERVES: [u8; 4] = [0x09, 0x02, 0xf1, 0xac];
const SEL_OBSERVE: [u8; 4] = [0x88, 0x3b, 0xde, 0xf5];
const SEL_DECIMALS: [u8; 4] = [0x31, 0x3c, 0xe5, 0x67];
const SEL_BALANCE_OF: [u8; 4] = [0x70, 0xa0, 0x82, 0x31];
const SEL_LIQUIDITY: [u8; 4] = [0x1a, 0x68, 0x65, 0x02];
const SEL_LATEST_ROUND_DATA: [u8; 4] = [0xfe, 0xaf, 0x96, 0x8c];

const fn hex32(value: &str) -> [u8; 32] {
    let bytes = value.as_bytes();
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = (hex_nibble(bytes[i * 2]) << 4) | hex_nibble(bytes[i * 2 + 1]);
        i += 1;
    }
    out
}

const fn hex_nibble(value: u8) -> u8 {
    match value {
        b'0'..=b'9' => value - b'0',
        b'a'..=b'f' => value - b'a' + 10,
        b'A'..=b'F' => value - b'A' + 10,
        _ => panic!("invalid hex"),
    }
}

// ── Base mainnet (chain_id 8453) pricing anchors ────────────────────────────
// Lowercased to skip EIP-55 checksum validation, matching the mainnet consts.
const BASE_CHAINLINK_ETH_USD: &str = "0x71041dddad3595f9ced3dccfbe3d1f4b0a16bb70";
const BASE_WETH: &str = "0x4200000000000000000000000000000000000006";
const BASE_USDC: &str = "0x833589fcd6edb6e08f4c7c32d4f71b54bda02913";
const BASE_USDBC: &str = "0xd9aaec86b65d86f6a7b5b1b0c42ffa531710b6ca";
const BASE_USDT: &str = "0xfde4c96c8593536e31f229ea8f37b2ada2699bb2";
const BASE_DAI: &str = "0x50c5725949a6f0c72e6c4a641f24049a917db0cb";
const BASE_CBBTC: &str = "0xcbb7c0000ab88b473b1f5afd9ef808440eed33bf";
const BASE_CHAINLINK_BTC_USD: &str = "0x64c911996d3c6ac71f9b455b1e8e7266bcbd848f";
/// Canonical Uniswap V3 factory on Base. The V3 pool `init code hash` is
/// identical across every V3 deployment, so `UNISWAP_V3_INIT_CODE_HASH` is
/// reused unchanged.
const BASE_UNISWAP_V3_FACTORY: &str = "0x33128a8fc17869897dce68ed026d694621f6fdfd";

/// A CREATE2-derivable constant-product AMM (Uniswap V2 shape).
struct DexV2 {
    factory: Address,
    init_code_hash: [u8; 32],
}

/// A CREATE2-derivable concentrated-liquidity AMM (Uniswap V3 shape).
struct DexV3 {
    factory: Address,
    init_code_hash: [u8; 32],
}

/// Per-chain pricing anchors. Everything that differs between chains — the
/// native wrapper, the stablecoin set, oracle feed addresses, and the AMM
/// factories/init-code-hashes used for pool discovery — lives here so the
/// pricing engine itself stays chain-generic.
pub struct PricingConfig {
    weth: Address,
    /// `(address, decimals)` for tokens treated as a hard $1 USD peg.
    stablecoins: Vec<(Address, u8)>,
    eth_usd_feed: Address,
    /// `(token, Chainlink USD aggregator)` direct-feed table for high-liquidity
    /// tokens whose oracle price beats thin DEX pools.
    token_feeds: Vec<(Address, Address)>,
    v2: Option<DexV2>,
    v3: Option<DexV3>,
    /// Quote anchors for DEX discovery, in priority order.
    quote_tokens: Vec<Address>,
    /// Display labels for well-known assets (cosmetic only).
    labels: Vec<(Address, &'static str)>,
}

impl PricingConfig {
    /// Pricing config for a chain, or `None` when live USD pricing is not yet
    /// supported there (the caller degrades to token-delta-only valuation).
    #[must_use]
    pub fn for_chain(chain_id: u64) -> Option<Self> {
        match chain_id {
            1 => Some(Self::ethereum()),
            8453 => Some(Self::base()),
            _ => None,
        }
    }

    fn ethereum() -> Self {
        let a = |s: &str| parse_address(s).expect("valid mainnet pricing address");
        Self {
            weth: a(WETH),
            stablecoins: vec![(a(USDC), 6), (a(USDT), 6), (a(DAI), 18)],
            eth_usd_feed: a(CHAINLINK_ETH_USD),
            token_feeds: CHAINLINK_TOKEN_FEEDS
                .iter()
                .map(|(token, feed)| (a(token), a(feed)))
                .collect(),
            v2: Some(DexV2 {
                factory: a(UNISWAP_V2_FACTORY),
                init_code_hash: UNISWAP_V2_INIT_CODE_HASH,
            }),
            v3: Some(DexV3 {
                factory: a(UNISWAP_V3_FACTORY),
                init_code_hash: UNISWAP_V3_INIT_CODE_HASH,
            }),
            quote_tokens: QUOTE_TOKENS.iter().map(|t| a(t)).collect(),
            labels: vec![
                (a(WETH), "WETH"),
                (a(USDC), "USDC"),
                (a(USDT), "USDT"),
                (a(DAI), "DAI"),
            ],
        }
    }

    fn base() -> Self {
        let a = |s: &str| parse_address(s).expect("valid base pricing address");
        Self {
            weth: a(BASE_WETH),
            stablecoins: vec![
                (a(BASE_USDC), 6),
                (a(BASE_USDBC), 6),
                (a(BASE_USDT), 6),
                (a(BASE_DAI), 18),
            ],
            eth_usd_feed: a(BASE_CHAINLINK_ETH_USD),
            token_feeds: vec![(a(BASE_CBBTC), a(BASE_CHAINLINK_BTC_USD))],
            // Uniswap V2 is not wired for Base yet; V3 + oracle + registry +
            // implied pricing cover the common cases. Leaving V2 unset avoids
            // computing pool addresses against an unverified init-code hash.
            v2: None,
            v3: Some(DexV3 {
                factory: a(BASE_UNISWAP_V3_FACTORY),
                init_code_hash: UNISWAP_V3_INIT_CODE_HASH,
            }),
            quote_tokens: vec![
                a(BASE_USDC),
                a(BASE_USDBC),
                a(BASE_USDT),
                a(BASE_DAI),
                a(BASE_WETH),
            ],
            labels: vec![
                (a(BASE_WETH), "WETH"),
                (a(BASE_USDC), "USDC"),
                (a(BASE_USDBC), "USDbC"),
                (a(BASE_USDT), "USDT"),
                (a(BASE_DAI), "DAI"),
            ],
        }
    }

    fn is_stablecoin(&self, token: Address) -> bool {
        self.stablecoins.iter().any(|(addr, _)| *addr == token)
    }

    fn stablecoin_decimals(&self, token: Address) -> Option<u8> {
        self.stablecoins
            .iter()
            .find(|(addr, _)| *addr == token)
            .map(|(_, decimals)| *decimals)
    }

    /// Compile-time-known decimals for the native wrapper and stablecoins, so
    /// pool math never needs an RPC round-trip for these.
    fn known_decimals(&self, token: Address) -> Option<u8> {
        if token == self.weth {
            Some(18)
        } else {
            self.stablecoin_decimals(token)
        }
    }

    fn token_feed(&self, token: Address) -> Option<Address> {
        self.token_feeds
            .iter()
            .find(|(candidate, _)| *candidate == token)
            .map(|(_, feed)| *feed)
    }

    fn label_for(&self, token: Address) -> Option<&'static str> {
        self.labels
            .iter()
            .find(|(addr, _)| *addr == token)
            .map(|(_, label)| *label)
    }

    /// Uniswap-V2 pair address for a token pair, or `None` when the chain has no
    /// configured V2 deployment.
    fn v2_pair(&self, token_a: Address, token_b: Address) -> Option<Address> {
        let dex = self.v2.as_ref()?;
        let (token0, token1) = sorted_pair(token_a, token_b);
        let mut inner = Vec::with_capacity(40);
        inner.extend_from_slice(token0.as_slice());
        inner.extend_from_slice(token1.as_slice());
        let salt = keccak256(&inner);
        Some(create2(dex.factory, &salt, &dex.init_code_hash))
    }

    /// Uniswap-V3 pool address for a token pair + fee tier, or `None` when the
    /// chain has no configured V3 deployment.
    fn v3_pool(&self, token_a: Address, token_b: Address, fee: u32) -> Option<Address> {
        let dex = self.v3.as_ref()?;
        let (token0, token1) = sorted_pair(token_a, token_b);
        let mut inner = [0u8; 96];
        inner[12..32].copy_from_slice(token0.as_slice());
        inner[44..64].copy_from_slice(token1.as_slice());
        inner[93] = (fee & 0xff) as u8;
        inner[92] = ((fee >> 8) & 0xff) as u8;
        inner[91] = ((fee >> 16) & 0xff) as u8;
        let salt = keccak256(&inner);
        Some(create2(dex.factory, &salt, &dex.init_code_hash))
    }
}

fn sorted_pair(token_a: Address, token_b: Address) -> (Address, Address) {
    if token_a < token_b {
        (token_a, token_b)
    } else {
        (token_b, token_a)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetDisplay {
    pub label: String,
    pub decimals: Option<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum ValuationSnapshotError {
    #[error(
        "valuation snapshot supports Ethereum mainnet only for live USD pricing, got chain {0}"
    )]
    UnsupportedChain(u64),
    #[error("RPC call failed: {0}")]
    Rpc(String),
    #[error("invalid address constant: {0}")]
    InvalidAddress(String),
}

#[derive(Clone)]
struct RpcClient {
    client: reqwest::Client,
    url: String,
}

impl RpcClient {
    fn new(url: &str) -> Self {
        Self {
            client: reqwest::Client::new(),
            url: url.to_owned(),
        }
    }

    async fn eth_call(
        &self,
        to: Address,
        data: &[u8],
        block_number: u64,
    ) -> Result<Vec<u8>, ValuationSnapshotError> {
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "eth_call",
            "params": [
                {
                    "to": format!("0x{}", hex::encode(to.as_slice())),
                    "data": format!("0x{}", hex::encode(data)),
                },
                format!("0x{block_number:x}")
            ]
        });

        let response = self
            .client
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .map_err(|error| ValuationSnapshotError::Rpc(error.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| ValuationSnapshotError::Rpc(error.to_string()))?;
        if !status.is_success() {
            return Err(ValuationSnapshotError::Rpc(format!(
                "HTTP {status}: {}",
                &text[..text.len().min(200)]
            )));
        }

        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| ValuationSnapshotError::Rpc(error.to_string()))?;
        if let Some(error) = value.get("error") {
            return Err(ValuationSnapshotError::Rpc(error.to_string()));
        }
        let result = value["result"]
            .as_str()
            .ok_or_else(|| ValuationSnapshotError::Rpc("missing result".into()))?;
        hex::decode(result.strip_prefix("0x").unwrap_or(result))
            .map_err(|error| ValuationSnapshotError::Rpc(error.to_string()))
    }

    async fn block_timestamp(&self, block_number: u64) -> Result<u64, ValuationSnapshotError> {
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "eth_getBlockByNumber",
            "params": [format!("0x{block_number:x}"), false]
        });

        let response = self
            .client
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .map_err(|error| ValuationSnapshotError::Rpc(error.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| ValuationSnapshotError::Rpc(error.to_string()))?;
        if !status.is_success() {
            return Err(ValuationSnapshotError::Rpc(format!(
                "HTTP {status}: {}",
                &text[..text.len().min(200)]
            )));
        }
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| ValuationSnapshotError::Rpc(error.to_string()))?;
        if let Some(error) = value.get("error") {
            return Err(ValuationSnapshotError::Rpc(error.to_string()));
        }
        let timestamp = value["result"]["timestamp"]
            .as_str()
            .ok_or_else(|| ValuationSnapshotError::Rpc("missing block timestamp".into()))?;
        u64::from_str_radix(timestamp.strip_prefix("0x").unwrap_or(timestamp), 16)
            .map_err(|error| ValuationSnapshotError::Rpc(error.to_string()))
    }
}

#[must_use]
pub fn usd_quote_lane_id() -> LaneId {
    B256::from(USD_QUOTE_LANE)
}

/// Resolve `block_number -> unix_timestamp` for a set of blocks via
/// `eth_getBlockByNumber`. Used by the wallet report to attach a human-readable
/// date to each transaction without threading timestamps through the engine.
///
/// Blocks that fail to resolve are simply omitted from the returned map; callers
/// treat a missing entry as "date unavailable".
#[must_use]
pub async fn fetch_block_timestamps(
    rpc_url: &str,
    blocks: impl IntoIterator<Item = u64>,
) -> BTreeMap<u64, u64> {
    let rpc = RpcClient::new(rpc_url);
    let mut unique: BTreeSet<u64> = BTreeSet::new();
    unique.extend(blocks);
    let mut out = BTreeMap::new();
    for block in unique {
        if let Ok(ts) = rpc.block_timestamp(block).await {
            out.insert(block, ts);
        }
    }
    out
}

pub async fn build_usd_price_snapshot(
    rpc_url: &str,
    chain_id: u64,
    block_number: u64,
    evidence: &Evidence,
    registry: &dyn RegistryResolver,
) -> Result<PriceSnapshot, ValuationSnapshotError> {
    let assets = unique_assets(evidence);
    let mut snapshot =
        build_price_snapshot_for_assets(rpc_url, chain_id, block_number, &assets, registry).await?;

    // Second pass: price any remaining tokens from the swaps they took part in.
    // This is the unique on-chain lever — the engine already knows the legs. It
    // is evidence-specific, so it only runs on the per-tx path, not the batch one.
    let config = PricingConfig::for_chain(chain_id)
        .ok_or(ValuationSnapshotError::UnsupportedChain(chain_id))?;
    let rpc = RpcClient::new(rpc_url);
    apply_transaction_implied_prices(
        &rpc,
        &config,
        chain_id,
        block_number,
        evidence,
        &mut snapshot.prices,
        &mut snapshot.failures,
    )
    .await?;
    snapshot.snapshot_id = snapshot_id(block_number, &snapshot.prices);
    Ok(snapshot)
}

/// Price an explicit **set of assets** at one block into a pinned snapshot — the
/// batch primitive. A chain-scale caller collects every asset in a block window
/// (e.g. from HyperSync transfer logs) and prices them all in a single bounded
/// burst of RPC, then injects the snapshot into every transaction's L6 via
/// [`crate::analysis::AnalyzeOptions::price_snapshot`] — turning O(txs × assets)
/// pool/feed `eth_call`s into O(distinct assets). No transaction-implied second
/// pass here (that needs per-tx evidence); assets that only price via swap legs
/// simply stay unpriced in the batch snapshot.
pub async fn build_price_snapshot_for_assets(
    rpc_url: &str,
    chain_id: u64,
    block_number: u64,
    assets: &[AssetId],
    registry: &dyn RegistryResolver,
) -> Result<PriceSnapshot, ValuationSnapshotError> {
    // Per-chain pricing config. An unsupported chain degrades gracefully: the
    // caller maps the error to a `None` snapshot, L6 runs under TokenDeltaOnly,
    // and the transaction still classifies (just without USD) instead of failing.
    let config = PricingConfig::for_chain(chain_id)
        .ok_or(ValuationSnapshotError::UnsupportedChain(chain_id))?;

    let rpc = RpcClient::new(rpc_url);
    // A failed ETH/USD fetch must not collapse the whole snapshot: stablecoins
    // ($1 peg) and USDC/USDT-quoted pools can still price without it. Assets
    // that genuinely require ETH/USD (native ETH, WETH, WETH-quoted pools)
    // degrade to unpriced individually.
    let eth_usd = fetch_eth_usd_price(&rpc, config.eth_usd_feed, block_number)
        .await
        .ok();
    let block_timestamp = rpc.block_timestamp(block_number).await.unwrap_or(0);
    let mut prices = BTreeMap::new();
    let mut failures: BTreeMap<LaneId, String> = BTreeMap::new();

    for asset in assets {
        let lane = asset_lane_id(chain_id, asset);
        if prices.contains_key(&lane) {
            continue;
        }
        match price_for_asset(
            &rpc,
            registry,
            &config,
            chain_id,
            block_number,
            block_timestamp,
            asset,
            eth_usd,
            0,
        )
        .await?
        {
            Ok(price) => {
                prices.insert(lane, price);
                failures.remove(&lane);
            }
            Err(failure) => {
                failures
                    .entry(lane)
                    .or_insert_with(|| format!("{}: {failure}", failure.code()));
            }
        }
    }

    let snapshot_id = snapshot_id(block_number, &prices);
    Ok(PriceSnapshot {
        snapshot_id,
        prices,
        failures,
    })
}

/// Implied USD unit price of the lone unpriced leg of a swap, by value
/// conservation: the priced legs' net USD value must offset the unpriced leg's,
/// so `unit = -priced_value_sum / unpriced_net_whole`. Returns `None` unless the
/// result is finite and positive.
fn implied_unit_price(priced_value_sum: f64, unpriced_net_whole: f64) -> Option<f64> {
    if unpriced_net_whole == 0.0 || !unpriced_net_whole.is_finite() {
        return None;
    }
    let unit = -priced_value_sum / unpriced_net_whole;
    (unit.is_finite() && unit > 0.0).then_some(unit)
}

/// Price tokens that have no oracle/registry/DEX route by deriving them from the
/// transaction's own swap legs. For each counterparty (pool, router, or the
/// trader), if priced tokens flow one way and exactly one *unpriced* token flows
/// the other, the unpriced token's USD price is implied by value conservation.
async fn apply_transaction_implied_prices(
    rpc: &RpcClient,
    config: &PricingConfig,
    chain_id: u64,
    block_number: u64,
    evidence: &Evidence,
    prices: &mut BTreeMap<LaneId, PinnedPrice>,
    failures: &mut BTreeMap<LaneId, String>,
) -> Result<(), ValuationSnapshotError> {
    // Net signed amount per (counterparty, lane), from the counterparty's view:
    // received (+) when it is `to`, sent (-) when it is `from`.
    let mut by_counterparty: BTreeMap<Address, BTreeMap<LaneId, (AssetId, I256)>> = BTreeMap::new();
    for movement in &evidence.movements.economic {
        if !matches!(
            movement.movement_source,
            MovementSource::Log | MovementSource::Trace
        ) {
            continue;
        }
        let amount = I256::try_from(movement.amount).unwrap_or(I256::ZERO);
        if amount.is_zero() {
            continue;
        }
        let lane = asset_lane_id(chain_id, &movement.asset);
        if !movement.to.is_zero() {
            let entry = by_counterparty
                .entry(movement.to)
                .or_default()
                .entry(lane)
                .or_insert((movement.asset.clone(), I256::ZERO));
            entry.1 += amount;
        }
        if !movement.from.is_zero() {
            let entry = by_counterparty
                .entry(movement.from)
                .or_default()
                .entry(lane)
                .or_insert((movement.asset.clone(), I256::ZERO));
            entry.1 -= amount;
        }
    }

    for legs in by_counterparty.values() {
        let mut priced_value_sum = 0.0_f64;
        let mut received = false;
        let mut sent = false;
        let mut unpriced: Vec<(AssetId, LaneId, I256)> = Vec::new();
        for (lane, (asset, net)) in legs {
            if *net > I256::ZERO {
                received = true;
            } else if *net < I256::ZERO {
                sent = true;
            }
            if let Some(price) = prices.get(lane) {
                let whole = i256_scaled_to_f64(*net, u32::from(price.asset_decimals));
                let unit = i256_scaled_to_f64(price.price.value, price.price.scale);
                priced_value_sum += whole * unit;
            } else {
                unpriced.push((asset.clone(), *lane, *net));
            }
        }
        // Require a genuine exchange shape (something in, something out), exactly
        // one unpriced leg, and a non-trivial priced side to imply against.
        if !(received && sent) || unpriced.len() != 1 || priced_value_sum.abs() < 1.0 {
            continue;
        }
        let (asset, lane, net) = &unpriced[0];
        if prices.contains_key(lane) {
            continue;
        }
        let AssetId::Erc20(token) = asset else {
            continue;
        };
        let Ok(decimals) = fetch_decimals(rpc, config, *token, block_number).await else {
            continue;
        };
        let net_whole = i256_scaled_to_f64(*net, u32::from(decimals));
        let Some(unit) = implied_unit_price(priced_value_sum, net_whole) else {
            continue;
        };
        if let Some(price) = pinned_erc20_price(
            chain_id,
            block_number,
            *token,
            decimals,
            unit,
            format!("tx-implied:value-conservation:{token:?}"),
            PriceConfidence::Medium,
            None,
        )? {
            prices.insert(*lane, price);
            failures.remove(lane);
        }
    }
    Ok(())
}

#[must_use]
pub fn net_quote_value(outcome: &TransactionEconomicOutcome) -> Option<FixedPointAmount> {
    sum_fixed_point_values(
        outcome
            .priced_deltas
            .iter()
            .filter_map(|priced| priced.quote_value.as_ref()),
    )
}

#[must_use]
pub fn subject_quote_value(
    outcome: &TransactionEconomicOutcome,
    subject: Address,
) -> Option<FixedPointAmount> {
    sum_fixed_point_values(
        outcome
            .priced_deltas
            .iter()
            .filter(|priced| priced.inventory_delta.subject == subject)
            .filter_map(|priced| priced.quote_value.as_ref()),
    )
}

/// Sum of priced inflows for `subject` (positive inventory deltas only).
#[must_use]
pub fn subject_received_quote_value(
    outcome: &TransactionEconomicOutcome,
    subject: Address,
) -> Option<FixedPointAmount> {
    sum_fixed_point_values(
        outcome
            .priced_deltas
            .iter()
            .filter(|priced| priced.inventory_delta.subject == subject)
            .filter_map(|priced| {
                let value = priced.quote_value.as_ref()?;
                (value.value > I256::ZERO).then_some(value)
            }),
    )
}

#[must_use]
pub fn subject_cost_quote_value(
    outcome: &TransactionEconomicOutcome,
    price_snapshot: Option<&PriceSnapshot>,
    subject: Address,
) -> Option<FixedPointAmount> {
    let snapshot = price_snapshot?;
    sum_owned_fixed_point_values(outcome.costs.iter().filter_map(|cost| {
        if cost.payer != Some(subject) {
            return None;
        }
        cost_quote_value(cost, snapshot)
    }))
}

#[must_use]
pub fn total_cost_quote_value(
    outcome: &TransactionEconomicOutcome,
    price_snapshot: Option<&PriceSnapshot>,
) -> Option<FixedPointAmount> {
    let snapshot = price_snapshot?;
    sum_owned_fixed_point_values(
        outcome
            .costs
            .iter()
            .filter_map(|cost| cost_quote_value(cost, snapshot)),
    )
}

#[must_use]
pub fn actor_after_gas_quote_value(
    outcome: &TransactionEconomicOutcome,
    price_snapshot: Option<&PriceSnapshot>,
) -> Option<FixedPointAmount> {
    let subject = outcome.subject?;
    let mut net = subject_quote_value(outcome, subject)?;
    if let Some(cost) = subject_cost_quote_value(outcome, price_snapshot, subject) {
        if net.scale == cost.scale {
            net.value -= cost.value;
        }
    }
    Some(net)
}

/// Token-native gross surplus for a realized-PnL entry, valued in the snapshot
/// quote asset. Returns `None` when the profit lane has no pinned price.
#[must_use]
pub fn realized_pnl_gross_quote_value(
    entry: &RealizedPnl,
    price_snapshot: Option<&PriceSnapshot>,
) -> Option<FixedPointAmount> {
    let snapshot = price_snapshot?;
    let price = snapshot.price_for(entry.profit_asset)?;
    let signed_quantity = I256::try_from(entry.gross_amount).ok()?;
    Some(quote_value_for_signed_quantity(signed_quantity, price))
}

/// Value an arbitrary `(asset, amount)` pair in the snapshot quote asset.
///
/// Returns `None` when there is no snapshot or the asset has no pinned price.
/// Used by per-step presentation (the execution timeline) where each step's USD
/// must be priced from its own moved amount rather than a net per-subject delta.
#[must_use]
pub fn amount_quote_value(
    asset: LaneId,
    amount: U256,
    price_snapshot: Option<&PriceSnapshot>,
) -> Option<FixedPointAmount> {
    let snapshot = price_snapshot?;
    let price = snapshot.price_for(asset)?;
    let signed_quantity = I256::try_from(amount).ok()?;
    Some(quote_value_for_signed_quantity(signed_quantity, price))
}

/// Sum of gross realized PnL across all entries, valued in the quote asset.
#[must_use]
pub fn realized_pnl_total_gross_quote_value(
    outcome: &TransactionEconomicOutcome,
    price_snapshot: Option<&PriceSnapshot>,
) -> Option<FixedPointAmount> {
    sum_owned_fixed_point_values(
        outcome
            .realized_pnl
            .iter()
            .filter_map(|entry| realized_pnl_gross_quote_value(entry, price_snapshot)),
    )
}

/// Net realized PnL = total gross surplus − total transaction gas, valued in the
/// quote asset. Returns `None` unless the gross surplus is priced; gas is only
/// subtracted when it shares the gross value's fixed-point scale.
#[must_use]
pub fn realized_pnl_net_quote_value(
    outcome: &TransactionEconomicOutcome,
    price_snapshot: Option<&PriceSnapshot>,
) -> Option<FixedPointAmount> {
    let mut net = realized_pnl_total_gross_quote_value(outcome, price_snapshot)?;
    if let Some(gas) = total_cost_quote_value(outcome, price_snapshot) {
        if net.scale == gas.scale {
            net.value -= gas.value;
        }
    }
    Some(net)
}

#[must_use]
pub fn asset_display_map(chain_id: u64, evidence: &Evidence) -> BTreeMap<LaneId, AssetDisplay> {
    let config = PricingConfig::for_chain(chain_id);
    let mut labels = BTreeMap::new();
    for asset in unique_assets(evidence) {
        labels.insert(
            asset_lane_id(chain_id, &asset),
            display_for_asset(config.as_ref(), &asset),
        );
    }
    labels
}

#[must_use]
pub fn format_asset_quantity(
    quantity: U256,
    decimals: Option<u8>,
    max_fraction_digits: usize,
) -> String {
    let Some(decimals) = decimals else {
        return quantity.to_string();
    };
    let decimals = decimals as usize;
    let raw = quantity.to_string();
    if decimals == 0 {
        return raw;
    }
    let (whole, fraction) = if raw.len() <= decimals {
        let zeros = "0".repeat(decimals - raw.len());
        ("0".to_string(), format!("{zeros}{raw}"))
    } else {
        let split = raw.len() - decimals;
        (raw[..split].to_string(), raw[split..].to_string())
    };
    let fraction = fraction
        .trim_end_matches('0')
        .chars()
        .take(max_fraction_digits)
        .collect::<String>();
    if fraction.is_empty() {
        whole
    } else {
        format!("{whole}.{fraction}")
    }
}

#[must_use]
pub fn format_fixed_point_amount(amount: Option<&FixedPointAmount>) -> String {
    let Some(amount) = amount else {
        return "unpriced".into();
    };
    let scale = amount.scale as usize;
    let sign = if amount.value.is_negative() { "-" } else { "" };
    let raw = amount.value.unsigned_abs().to_string();
    if scale == 0 {
        return format!("{sign}{raw}");
    }
    if raw.len() <= scale {
        let zeros = "0".repeat(scale - raw.len());
        format!("{sign}0.{zeros}{raw}")
    } else {
        let split = raw.len() - scale;
        format!("{sign}{}.{}", &raw[..split], &raw[split..])
    }
}

#[must_use]
pub fn format_usd_summary(outcome: &TransactionEconomicOutcome) -> String {
    let has_unpriced_actor_assets = outcome
        .subject
        .is_some_and(|subject| actor_has_unpriced_assets(outcome, subject));
    let usd_net = outcome
        .subject
        .and_then(|subject| subject_quote_value(outcome, subject));
    let usd_display = if has_unpriced_actor_assets {
        match usd_net.as_ref() {
            Some(value) => format!(
                "unavailable_missing_prices(priced_subtotal={})",
                format_fixed_point_amount(Some(value))
            ),
            None => "unavailable_missing_prices".into(),
        }
    } else {
        format_fixed_point_amount(usd_net.as_ref())
    };
    format!(
        "actor_usd:{} inv:{} pos:{} profit:{} costs:{} refusals:{}",
        usd_display,
        outcome.inventory_deltas.len(),
        outcome.position_deltas.len(),
        outcome.structural_profit.len(),
        outcome.costs.len(),
        outcome.refusals.len()
    )
}

#[must_use]
pub fn actor_has_unpriced_assets(outcome: &TransactionEconomicOutcome, actor: Address) -> bool {
    outcome.inventory_deltas.iter().any(|delta| {
        delta.subject == actor
            && !outcome.priced_deltas.iter().any(|priced| {
                priced.inventory_delta.subject == actor
                    && priced.inventory_delta.asset == delta.asset
            })
    })
}

/// Rescale a fixed-point integer from one decimal scale to another. Scaling up
/// is exact; scaling down truncates toward zero. Used to align mismatched
/// scales before summing so values are never silently dropped.
fn rescale_value(value: I256, from: u32, to: u32) -> I256 {
    use std::cmp::Ordering;
    match to.cmp(&from) {
        Ordering::Equal => value,
        Ordering::Greater => {
            let factor = I256::try_from(pow10_u32(to - from)).expect("scale factor fits in I256");
            value.saturating_mul(factor)
        }
        Ordering::Less => {
            let factor = I256::try_from(pow10_u32(from - to)).expect("scale factor fits in I256");
            value / factor
        }
    }
}

/// Add two fixed-point amounts, aligning to the larger scale so amounts with
/// differing scales are summed correctly instead of being silently discarded.
pub fn add_fixed_point(acc: FixedPointAmount, value: &FixedPointAmount) -> FixedPointAmount {
    if acc.scale == value.scale {
        return FixedPointAmount {
            value: acc.value + value.value,
            scale: acc.scale,
        };
    }
    let target = acc.scale.max(value.scale);
    FixedPointAmount {
        value: rescale_value(acc.value, acc.scale, target)
            + rescale_value(value.value, value.scale, target),
        scale: target,
    }
}

fn sum_fixed_point_values<'a>(
    values: impl Iterator<Item = &'a FixedPointAmount>,
) -> Option<FixedPointAmount> {
    let mut total: Option<FixedPointAmount> = None;
    for value in values {
        total = Some(match total {
            None => value.clone(),
            Some(current) => add_fixed_point(current, value),
        });
    }
    total
}

fn sum_owned_fixed_point_values(
    values: impl Iterator<Item = FixedPointAmount>,
) -> Option<FixedPointAmount> {
    let mut total: Option<FixedPointAmount> = None;
    for value in values {
        total = Some(match total {
            None => value,
            Some(current) => add_fixed_point(current, &value),
        });
    }
    total
}

fn cost_quote_value(cost: &EconomicCost, snapshot: &PriceSnapshot) -> Option<FixedPointAmount> {
    let price = snapshot.price_for(cost.asset)?;
    let signed_quantity = I256::try_from(cost.amount).ok()?;
    Some(quote_value_for_signed_quantity(signed_quantity, price))
}

fn quote_value_for_signed_quantity(signed_quantity: I256, price: &PinnedPrice) -> FixedPointAmount {
    let divisor = I256::try_from(pow10(price.asset_decimals)).expect("10^decimals fits in I256");
    FixedPointAmount {
        value: signed_quantity
            .checked_mul(price.price.value)
            .expect("fixed-point quote multiplication overflow")
            / divisor,
        scale: price.price.scale,
    }
}

fn pow10(decimals: u8) -> U256 {
    pow10_u32(u32::from(decimals))
}

fn pow10_u32(decimals: u32) -> U256 {
    let mut value = U256::from(1u8);
    for _ in 0..decimals {
        value = value.saturating_mul(U256::from(10u8));
    }
    value
}

fn unique_assets(evidence: &Evidence) -> Vec<AssetId> {
    let mut assets = BTreeMap::new();
    assets.insert(asset_sort_key(&AssetId::NativeEth), AssetId::NativeEth);
    for movement in &evidence.movements.economic {
        // Log-backed and trace-backed movements are both valid for valuation.
        if matches!(
            movement.movement_source,
            MovementSource::Log | MovementSource::Trace
        ) {
            assets.insert(asset_sort_key(&movement.asset), movement.asset);
        }
    }
    assets.into_values().collect()
}

#[allow(clippy::too_many_arguments)]
async fn price_for_asset(
    rpc: &RpcClient,
    registry: &dyn RegistryResolver,
    config: &PricingConfig,
    chain_id: u64,
    block_number: u64,
    block_timestamp: u64,
    asset: &AssetId,
    eth_usd: Option<I256>,
    depth: u8,
) -> Result<PriceResult, ValuationSnapshotError> {
    let quote_asset = usd_quote_lane_id();
    match asset {
        AssetId::NativeEth => Ok(eth_usd
            .map(|eth_usd| PinnedPrice {
                asset: asset_lane_id(chain_id, asset),
                quote_asset,
                asset_decimals: 18,
                price: FixedPointAmount {
                    value: eth_usd,
                    scale: USD_PRICE_SCALE,
                },
                source_id: "chainlink:eth-usd:latestRoundData".into(),
                as_of_block: block_number,
                confidence: PriceConfidence::High,
                liquidity_usd: None,
            })
            .ok_or(PriceFailure::EthUsdUnavailable)),
        AssetId::Erc20(address) if *address == config.weth => Ok(eth_usd
            .map(|eth_usd| PinnedPrice {
                asset: asset_lane_id(chain_id, asset),
                quote_asset,
                asset_decimals: 18,
                price: FixedPointAmount {
                    value: eth_usd,
                    scale: USD_PRICE_SCALE,
                },
                source_id: "weth:eth-parity+chainlink:eth-usd".into(),
                as_of_block: block_number,
                confidence: PriceConfidence::High,
                liquidity_usd: None,
            })
            .ok_or(PriceFailure::EthUsdUnavailable)),
        AssetId::Erc20(address) if config.is_stablecoin(*address) => Ok(Ok(PinnedPrice {
            asset: asset_lane_id(chain_id, asset),
            quote_asset,
            asset_decimals: config.stablecoin_decimals(*address).unwrap_or(18),
            price: FixedPointAmount {
                value: I256::try_from(100_000_000i64).expect("1e8 fits in I256"),
                scale: USD_PRICE_SCALE,
            },
            source_id: "known-stablecoin-usd-peg".into(),
            as_of_block: block_number,
            confidence: PriceConfidence::High,
            liquidity_usd: None,
        })),
        AssetId::Erc20(address) => {
            // Direct Chainlink USD feed first (WBTC, LINK, UNI, AAVE, COMP):
            // authoritative and far more reliable than thin DEX pools.
            if let Some(price) =
                try_chainlink_token_price(rpc, config, chain_id, block_number, *address).await?
            {
                return Ok(Ok(price));
            }
            // Registry-derived pricing next: it resolves to authoritative
            // anchors (stables, ETH) and is both cheaper and more reliable than
            // DEX discovery. DEX is the fallback for tokens with no relation.
            if let Some(price) = try_registry_derived_price(
                rpc,
                registry,
                config,
                chain_id,
                block_number,
                block_timestamp,
                asset,
                eth_usd,
                depth,
            )
            .await?
            {
                return Ok(Ok(price));
            }
            resolve_erc20_price(
                rpc,
                config,
                chain_id,
                block_number,
                block_timestamp,
                *address,
                eth_usd,
            )
            .await
        }
        AssetId::Nft(..) | AssetId::Erc1155(..) => Ok(Err(PriceFailure::UnsupportedAssetKind)),
    }
}

async fn resolve_erc20_price(
    rpc: &RpcClient,
    config: &PricingConfig,
    chain_id: u64,
    block_number: u64,
    block_timestamp: u64,
    token: Address,
    eth_usd: Option<I256>,
) -> Result<PriceResult, ValuationSnapshotError> {
    if !is_safe_token_address(token) {
        return Ok(Err(PriceFailure::NoLiquidPool));
    }

    let token_decimals = match fetch_decimals(rpc, config, token, block_number).await {
        Ok(decimals) => decimals,
        Err(_) => return Ok(Err(PriceFailure::DecimalsUnavailable)),
    };

    if let Some(price) = try_uniswap_v3_price(
        rpc,
        config,
        chain_id,
        block_number,
        block_timestamp,
        token,
        token_decimals,
        eth_usd,
    )
    .await?
    {
        return Ok(Ok(price));
    }

    if let Some(price) = try_uniswap_v2_price(
        rpc,
        config,
        chain_id,
        block_number,
        token,
        token_decimals,
        eth_usd,
    )
    .await?
    {
        return Ok(Ok(price));
    }

    Ok(Err(PriceFailure::NoLiquidPool))
}

/// First 4 bytes of `keccak256(signature)` — an ABI function selector computed
/// at runtime so we never hardcode the wrong bytes.
fn selector(signature: &str) -> [u8; 4] {
    let hash = keccak256(signature.as_bytes());
    [hash[0], hash[1], hash[2], hash[3]]
}

/// Call a zero-argument view returning a single `uint256`. Returns `None` on
/// revert, short response, or RPC error so callers can fall back gracefully.
async fn call_uint256(rpc: &RpcClient, to: Address, selector: [u8; 4], block: u64) -> Option<U256> {
    match rpc.eth_call(to, &selector, block).await {
        Ok(bytes) if bytes.len() >= 32 => {
            let value = U256::from_be_slice(&bytes[..32]);
            (!value.is_zero()).then_some(value)
        }
        _ => None,
    }
}

/// USD price-per-whole-token and decimals of a registry `underlying` key
/// (`usd`, `native:<chain>`, or a token address). Recurses through
/// [`price_for_asset`] for token underlyings, terminating at an anchor.
async fn underlying_usd_and_decimals(
    rpc: &RpcClient,
    registry: &dyn RegistryResolver,
    config: &PricingConfig,
    chain_id: u64,
    block_number: u64,
    block_timestamp: u64,
    key: &str,
    eth_usd: Option<I256>,
    depth: u8,
) -> Result<Option<(f64, u8)>, ValuationSnapshotError> {
    if key.eq_ignore_ascii_case("usd") {
        return Ok(Some((1.0, 18)));
    }
    if let Some(rest) = key.strip_prefix("native:") {
        let _ = rest;
        return Ok(eth_usd.map(|value| (i256_scaled_to_f64(value, USD_PRICE_SCALE), 18u8)));
    }
    let Ok(address) = Address::from_str(key) else {
        return Ok(None);
    };
    let asset = AssetId::Erc20(address);
    // Box the recursive future: price_for_asset → derivation → here → price_for_asset.
    let priced = Box::pin(price_for_asset(
        rpc,
        registry,
        config,
        chain_id,
        block_number,
        block_timestamp,
        &asset,
        eth_usd,
        depth + 1,
    ))
    .await?;
    let Ok(price) = priced else {
        return Ok(None);
    };
    let usd = i256_scaled_to_f64(price.price.value, price.price.scale);
    Ok(Some((usd, price.asset_decimals)))
}

/// Derive an ERC-20's USD price from a curated registry asset relation
/// (stables, native wrappers, staked derivatives, collateral receipts),
/// resolving to an on-chain anchor. Returns `None` when there is no usable
/// relation so the caller can fall back to DEX discovery.
#[allow(clippy::too_many_arguments)]
async fn try_registry_derived_price(
    rpc: &RpcClient,
    registry: &dyn RegistryResolver,
    config: &PricingConfig,
    chain_id: u64,
    block_number: u64,
    block_timestamp: u64,
    asset: &AssetId,
    eth_usd: Option<I256>,
    depth: u8,
) -> Result<Option<PinnedPrice>, ValuationSnapshotError> {
    if depth >= MAX_DERIVATION_DEPTH {
        return Ok(None);
    }
    let AssetId::Erc20(token) = asset else {
        return Ok(None);
    };
    let evidence = registry.resolve_asset(chain_id, *asset, block_number);
    let Some((relation_evidence, kind)) = evidence
        .iter()
        .find_map(|item| registry.asset_relation_kind(item).map(|kind| (item, kind)))
    else {
        return Ok(None);
    };
    let lane = asset_lane_id(chain_id, asset);
    let token = *token;

    match kind {
        AssetRelationKind::KnownStableUsd => {
            let Ok(decimals) = fetch_decimals(rpc, config, token, block_number).await else {
                return Ok(None);
            };
            Ok(Some(PinnedPrice {
                asset: lane,
                quote_asset: usd_quote_lane_id(),
                asset_decimals: decimals,
                price: FixedPointAmount {
                    value: I256::try_from(100_000_000i64).expect("1e8 fits in I256"),
                    scale: USD_PRICE_SCALE,
                },
                source_id: "registry:known-stable-usd".into(),
                as_of_block: block_number,
                confidence: PriceConfidence::High,
                liquidity_usd: None,
            }))
        }
        AssetRelationKind::RebasingToken => {
            // stETH and peers track the native asset ~1:1 by design.
            let Some(eth) = eth_usd else {
                return Ok(None);
            };
            let Ok(decimals) = fetch_decimals(rpc, config, token, block_number).await else {
                return Ok(None);
            };
            Ok(Some(PinnedPrice {
                asset: lane,
                quote_asset: usd_quote_lane_id(),
                asset_decimals: decimals,
                price: FixedPointAmount {
                    value: eth,
                    scale: USD_PRICE_SCALE,
                },
                source_id: "registry:rebasing->native-parity".into(),
                as_of_block: block_number,
                confidence: PriceConfidence::Medium,
                liquidity_usd: None,
            }))
        }
        AssetRelationKind::StakedDerivative => {
            let Some(eth) = eth_usd else {
                return Ok(None);
            };
            let controller = registry
                .asset_relation_controller(relation_evidence)
                .unwrap_or(token);
            // wstETH exposes stEthPerToken() on its controller; rETH exposes
            // getExchangeRate() on the token itself. Both return underlying
            // (≈ETH) per whole token scaled by 1e18.
            let rate = call_uint256(rpc, controller, selector("stEthPerToken()"), block_number)
                .await
                .or(call_uint256(rpc, token, selector("getExchangeRate()"), block_number).await);
            let Some(rate) = rate else {
                return Ok(None);
            };
            let Ok(decimals) = fetch_decimals(rpc, config, token, block_number).await else {
                return Ok(None);
            };
            let eth_f = i256_scaled_to_f64(eth, USD_PRICE_SCALE);
            let price_usd = eth_f * u256_to_f64(rate) / 1e18;
            pinned_erc20_price(
                chain_id,
                block_number,
                token,
                decimals,
                price_usd,
                "registry:staked-derivative*exchange-rate".into(),
                PriceConfidence::Medium,
                None,
            )
        }
        AssetRelationKind::CollateralReceipt => {
            let underlying_keys = registry.asset_relation_underlying(relation_evidence);
            let Some(key) = underlying_keys.first() else {
                return Ok(None);
            };
            let Some((underlying_usd, underlying_decimals)) = underlying_usd_and_decimals(
                rpc,
                registry,
                config,
                chain_id,
                block_number,
                block_timestamp,
                key,
                eth_usd,
                depth,
            )
            .await?
            else {
                return Ok(None);
            };
            let Ok(receipt_decimals) = fetch_decimals(rpc, config, token, block_number).await
            else {
                return Ok(None);
            };
            let protocol = registry.protocol(relation_evidence).unwrap_or_default();
            if protocol == "compound_v2" {
                // cToken: underlying-per-whole-cToken = exchangeRateStored / 10^(10 + underlyingDecimals).
                let Some(rate) =
                    call_uint256(rpc, token, selector("exchangeRateStored()"), block_number).await
                else {
                    return Ok(None);
                };
                let divisor = 10_f64.powi(10 + i32::from(underlying_decimals));
                let price_usd = underlying_usd * u256_to_f64(rate) / divisor;
                pinned_erc20_price(
                    chain_id,
                    block_number,
                    token,
                    receipt_decimals,
                    price_usd,
                    "registry:collateral-receipt*exchange-rate".into(),
                    PriceConfidence::Medium,
                    None,
                )
            } else {
                // Aave aTokens and Compound III base balances track the
                // underlying 1:1 in present-value terms.
                pinned_erc20_price(
                    chain_id,
                    block_number,
                    token,
                    receipt_decimals,
                    underlying_usd,
                    "registry:collateral-receipt-1:1".into(),
                    PriceConfidence::High,
                    None,
                )
            }
        }
        // Native wrappers resolve to ETH/WETH which are already anchored;
        // other relation kinds are not yet derivable on-chain.
        _ => Ok(None),
    }
}

async fn fetch_decimals(
    rpc: &RpcClient,
    config: &PricingConfig,
    token: Address,
    block_number: u64,
) -> Result<u8, ValuationSnapshotError> {
    if let Some(decimals) = config.known_decimals(token) {
        return Ok(decimals);
    }
    let result = rpc.eth_call(token, &SEL_DECIMALS, block_number).await?;
    if result.len() < 32 {
        return Err(ValuationSnapshotError::Rpc(
            "decimals() response too short".into(),
        ));
    }
    let decimals = result[31];
    if decimals > 36 {
        return Err(ValuationSnapshotError::Rpc(format!(
            "unsafe token decimals: {decimals}"
        )));
    }
    Ok(decimals)
}

async fn try_uniswap_v3_price(
    rpc: &RpcClient,
    config: &PricingConfig,
    chain_id: u64,
    block_number: u64,
    block_timestamp: u64,
    token: Address,
    token_decimals: u8,
    eth_usd: Option<I256>,
) -> Result<Option<PinnedPrice>, ValuationSnapshotError> {
    let Some((pool, quote, fee, liquidity_usd)) =
        select_v3_pool(rpc, config, token, eth_usd, block_number).await?
    else {
        return Ok(None);
    };
    let tick = match twap_tick(rpc, pool, block_timestamp, block_number).await {
        Ok(tick) => tick,
        Err(_) => return Ok(None),
    };
    let quote_decimals = config.known_decimals(quote).unwrap_or(18);
    let quote_usd = quote_usd_f64(config, quote, eth_usd)?;

    let token_is_token0 = token < quote;
    let dec0 = if token_is_token0 {
        token_decimals
    } else {
        quote_decimals
    };
    let dec1 = if token_is_token0 {
        quote_decimals
    } else {
        token_decimals
    };
    let price_ratio = (1.0001_f64).powf(tick as f64);
    let decimal_adjustment = 10_f64.powi(dec0 as i32 - dec1 as i32);
    let token0_in_token1 = price_ratio * decimal_adjustment;
    if token0_in_token1 <= 0.0 || !token0_in_token1.is_finite() {
        return Ok(None);
    }
    let price_usd = if token_is_token0 {
        token0_in_token1 * quote_usd
    } else {
        (1.0 / token0_in_token1) * quote_usd
    };
    pinned_erc20_price(
        chain_id,
        block_number,
        token,
        token_decimals,
        price_usd,
        format!("uniswap-v3-twap:pool:{pool:?}:quote:{quote:?}:fee:{fee}"),
        PriceConfidence::Medium,
        Some(liquidity_usd),
    )
}

async fn try_uniswap_v2_price(
    rpc: &RpcClient,
    config: &PricingConfig,
    chain_id: u64,
    block_number: u64,
    token: Address,
    token_decimals: u8,
    eth_usd: Option<I256>,
) -> Result<Option<PinnedPrice>, ValuationSnapshotError> {
    for quote in config.quote_tokens.iter().copied() {
        if quote == token {
            continue;
        }
        let Some(pair) = config.v2_pair(token, quote) else {
            // Chain has no configured Uniswap-V2 deployment.
            return Ok(None);
        };
        let Ok((reserve0, reserve1)) = get_v2_reserves(rpc, pair, block_number).await else {
            continue;
        };
        if reserve0.is_zero() || reserve1.is_zero() {
            continue;
        }
        let token_is_token0 = token < quote;
        let (reserve_token, reserve_quote) = if token_is_token0 {
            (reserve0, reserve1)
        } else {
            (reserve1, reserve0)
        };
        let quote_decimals = config.known_decimals(quote).unwrap_or(18);
        let quote_usd = quote_usd_f64(config, quote, eth_usd)?;
        let quote_liquidity_usd =
            u256_to_f64(reserve_quote) / 10_f64.powi(quote_decimals as i32) * quote_usd;
        if quote_liquidity_usd < MIN_V2_QUOTE_LIQUIDITY_USD {
            continue;
        }

        let numerator = u256_to_f64(reserve_quote) * 10_f64.powi(token_decimals as i32);
        let denominator = u256_to_f64(reserve_token) * 10_f64.powi(quote_decimals as i32);
        if denominator <= 0.0 {
            continue;
        }
        let price_usd = (numerator / denominator) * quote_usd;
        if let Some(price) = pinned_erc20_price(
            chain_id,
            block_number,
            token,
            token_decimals,
            price_usd,
            format!("uniswap-v2-reserves:pair:{pair:?}:quote:{quote:?}"),
            PriceConfidence::Low,
            Some(quote_liquidity_usd as u64),
        )? {
            return Ok(Some(price));
        }
    }
    Ok(None)
}

fn pinned_erc20_price(
    chain_id: u64,
    block_number: u64,
    token: Address,
    token_decimals: u8,
    price_usd: f64,
    source_id: String,
    confidence: PriceConfidence,
    liquidity_usd: Option<u64>,
) -> Result<Option<PinnedPrice>, ValuationSnapshotError> {
    if price_usd <= 0.0 || !price_usd.is_finite() || price_usd > MAX_REASONABLE_TOKEN_PRICE_USD {
        return Ok(None);
    }
    let scaled = (price_usd * 10_f64.powi(USD_PRICE_SCALE as i32)).round();
    if scaled <= 0.0 || scaled > i64::MAX as f64 {
        return Ok(None);
    }
    Ok(Some(PinnedPrice {
        asset: asset_lane_id(chain_id, &AssetId::Erc20(token)),
        quote_asset: usd_quote_lane_id(),
        asset_decimals: token_decimals,
        price: FixedPointAmount {
            value: I256::try_from(scaled as i64).expect("validated scaled price fits"),
            scale: USD_PRICE_SCALE,
        },
        source_id,
        as_of_block: block_number,
        confidence,
        liquidity_usd,
    }))
}

/// Select the V3 pool with the greatest quote-side USD depth across all
/// quote tokens and fee tiers — not the first match by quote priority. Returns
/// the pool, quote token, fee, and the pool's quote-side USD liquidity.
async fn select_v3_pool(
    rpc: &RpcClient,
    config: &PricingConfig,
    token: Address,
    eth_usd: Option<I256>,
    block_number: u64,
) -> Result<Option<(Address, Address, u32, u64)>, ValuationSnapshotError> {
    let mut best: Option<(u64, Address, Address, u32)> = None;
    for quote in config.quote_tokens.iter().copied() {
        if quote == token {
            continue;
        }
        let quote_decimals = config.known_decimals(quote).unwrap_or(18);
        let quote_usd = quote_usd_f64(config, quote, eth_usd)?;
        if quote_usd <= 0.0 {
            // e.g. WETH-quoted pool when ETH/USD is unavailable.
            continue;
        }
        for fee in V3_FEE_TIERS {
            let Some(pool) = config.v3_pool(token, quote, fee) else {
                // Chain has no configured Uniswap-V3 deployment.
                return Ok(None);
            };
            let liquidity = query_v3_liquidity(rpc, pool, block_number)
                .await
                .unwrap_or(0);
            if liquidity < MIN_V3_RAW_LIQUIDITY {
                continue;
            }
            // Real USD depth = quote-token balance the pool actually holds.
            let Some(quote_balance) = erc20_balance_of(rpc, quote, pool, block_number).await else {
                continue;
            };
            let liquidity_usd =
                u256_to_f64(quote_balance) / 10_f64.powi(quote_decimals as i32) * quote_usd;
            if liquidity_usd < MIN_V3_QUOTE_LIQUIDITY_USD {
                continue;
            }
            let liquidity_usd = liquidity_usd as u64;
            if best
                .as_ref()
                .is_none_or(|(best_usd, ..)| liquidity_usd > *best_usd)
            {
                best = Some((liquidity_usd, pool, quote, fee));
            }
        }
    }
    Ok(best.map(|(liquidity_usd, pool, quote, fee)| (pool, quote, fee, liquidity_usd)))
}

/// `balanceOf(holder)` for an ERC-20, or `None` on revert/short/error.
async fn erc20_balance_of(
    rpc: &RpcClient,
    token: Address,
    holder: Address,
    block_number: u64,
) -> Option<U256> {
    let mut data = Vec::with_capacity(36);
    data.extend_from_slice(&SEL_BALANCE_OF);
    data.extend_from_slice(&[0u8; 12]);
    data.extend_from_slice(holder.as_slice());
    let result = rpc.eth_call(token, &data, block_number).await.ok()?;
    if result.len() < 32 {
        return None;
    }
    Some(U256::from_be_slice(&result[..32]))
}

async fn query_v3_liquidity(
    rpc: &RpcClient,
    pool: Address,
    block_number: u64,
) -> Result<u128, ValuationSnapshotError> {
    let result = rpc.eth_call(pool, &SEL_LIQUIDITY, block_number).await?;
    if result.len() < 32 {
        return Ok(0);
    }
    Ok(U256::from_be_slice(&result[..32]).to::<u128>())
}

async fn twap_tick(
    rpc: &RpcClient,
    pool: Address,
    _block_timestamp: u64,
    block_number: u64,
) -> Result<i32, ValuationSnapshotError> {
    let mut calldata = Vec::with_capacity(4 + 32 + 32 + 64);
    calldata.extend_from_slice(&SEL_OBSERVE);
    calldata.extend_from_slice(&[0u8; 31]);
    calldata.push(0x20);
    calldata.extend_from_slice(&[0u8; 31]);
    calldata.push(0x02);
    let mut el0 = [0u8; 32];
    el0[28..32].copy_from_slice(&V3_TWAP_SECONDS.to_be_bytes());
    calldata.extend_from_slice(&el0);
    calldata.extend_from_slice(&[0u8; 32]);

    let result = rpc.eth_call(pool, &calldata, block_number).await?;
    if result.len() < 192 {
        return Err(ValuationSnapshotError::Rpc(
            "observe() response too short".into(),
        ));
    }
    let ticks_offset = U256::from_be_slice(&result[0..32]).to::<usize>();
    if result.len() < ticks_offset.saturating_add(96) {
        return Err(ValuationSnapshotError::Rpc(
            "observe() ticks out of bounds".into(),
        ));
    }
    // tickCumulative grows unbounded over a pool's lifetime, so it must be kept
    // as full I256 until *after* the difference is taken. Narrowing each
    // cumulative to i64 first (the old bug) truncates for mature pools and
    // corrupts the average. The per-360s delta is bounded (|tick| <= 887272,
    // ×360 ≈ 3.2e8) and fits i64 once differenced.
    let tick_cum_0 = i256_word(&result[ticks_offset + 32..ticks_offset + 64]);
    let tick_cum_1 = i256_word(&result[ticks_offset + 64..ticks_offset + 96]);
    let seconds = I256::try_from(V3_TWAP_SECONDS).expect("twap window fits in I256");
    let avg_tick = (tick_cum_1 - tick_cum_0) / seconds;
    Ok(avg_tick.as_i64() as i32)
}

async fn get_v2_reserves(
    rpc: &RpcClient,
    pair: Address,
    block_number: u64,
) -> Result<(U256, U256), ValuationSnapshotError> {
    let result = rpc.eth_call(pair, &SEL_GET_RESERVES, block_number).await?;
    if result.len() < 96 {
        return Err(ValuationSnapshotError::Rpc(
            "getReserves() response too short".into(),
        ));
    }
    Ok((
        U256::from_be_slice(&result[0..32]),
        U256::from_be_slice(&result[32..64]),
    ))
}

fn quote_usd_f64(
    config: &PricingConfig,
    quote: Address,
    eth_usd: Option<I256>,
) -> Result<f64, ValuationSnapshotError> {
    if config.is_stablecoin(quote) {
        return Ok(1.0);
    }
    if quote == config.weth {
        // WETH-quoted pools are unpriceable when the ETH/USD feed is unavailable.
        // 0.0 makes the pool fail the liquidity gate and degrade to unpriced.
        return Ok(eth_usd.map_or(0.0, |value| i256_scaled_to_f64(value, USD_PRICE_SCALE)));
    }
    Ok(0.0)
}

fn create2(deployer: Address, salt: &[u8; 32], init_code_hash: &[u8; 32]) -> Address {
    let mut bytes = Vec::with_capacity(85);
    bytes.push(0xff);
    bytes.extend_from_slice(deployer.as_slice());
    bytes.extend_from_slice(salt);
    bytes.extend_from_slice(init_code_hash);
    let hash = keccak256(&bytes);
    Address::from_slice(&hash[12..32])
}

fn keccak256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Keccak::v256();
    let mut out = [0u8; 32];
    hasher.update(bytes);
    hasher.finalize(&mut out);
    out
}

/// Decode a 32-byte big-endian word as a full `I256`. Unlike a narrowing
/// conversion, this preserves unbounded values (e.g. Uniswap V3 `tickCumulative`)
/// so differences can be taken exactly before any narrowing.
fn i256_word(bytes: &[u8]) -> I256 {
    let word: [u8; 32] = bytes.try_into().unwrap_or([0u8; 32]);
    I256::from_be_bytes(word)
}

fn u256_to_f64(value: U256) -> f64 {
    let bytes = value.to_be_bytes::<32>();
    let hi = u128::from_be_bytes(bytes[0..16].try_into().unwrap_or([0u8; 16]));
    let lo = u128::from_be_bytes(bytes[16..32].try_into().unwrap_or([0u8; 16]));
    (hi as f64) * 2.0_f64.powi(128) + lo as f64
}

fn i256_scaled_to_f64(value: I256, scale: u32) -> f64 {
    let is_negative = value.is_negative();
    let abs = value.unsigned_abs();
    let raw = u256_to_f64(abs) / 10_f64.powi(scale as i32);
    if is_negative {
        -raw
    } else {
        raw
    }
}

fn is_safe_token_address(token: Address) -> bool {
    !token.is_zero()
}

fn display_for_asset(config: Option<&PricingConfig>, asset: &AssetId) -> AssetDisplay {
    match asset {
        AssetId::NativeEth => AssetDisplay {
            label: "ETH".into(),
            decimals: Some(18),
        },
        AssetId::Erc20(address) => {
            let label = config
                .and_then(|config| config.label_for(*address))
                .map(str::to_string)
                .unwrap_or_else(|| format!("ERC20({})", short_address(*address)));
            AssetDisplay {
                label,
                decimals: config.and_then(|config| config.known_decimals(*address)),
            }
        }
        AssetId::Nft(address, token_id) => AssetDisplay {
            label: format!("NFT({} #{token_id})", short_address(*address)),
            decimals: Some(0),
        },
        AssetId::Erc1155(address, token_id) => AssetDisplay {
            label: format!("ERC1155({} #{token_id})", short_address(*address)),
            decimals: Some(0),
        },
    }
}

fn short_address(address: Address) -> String {
    let text = address.to_string();
    format!("{}...{}", &text[..8], &text[text.len() - 6..])
}

/// Fetch the Chainlink ETH/USD answer at a specific historical block.
///
/// Exposed for regression tests that assert pricing reads *block-specific*
/// (historical) state rather than chain head — the engine's ETH price must vary
/// across historical blocks, which rules out a stale "latest block" read.
pub async fn fetch_eth_usd_at_block(
    rpc_url: &str,
    block_number: u64,
) -> Result<I256, ValuationSnapshotError> {
    let rpc = RpcClient::new(rpc_url);
    let feed = parse_address(CHAINLINK_ETH_USD)?;
    fetch_eth_usd_price(&rpc, feed, block_number).await
}

/// Look up a direct Chainlink USD price for `token` from the curated feed table,
/// scaled to `USD_PRICE_SCALE`. Returns `None` when the token has no feed, the
/// round is stale/invalid, or decimals cannot be read.
async fn try_chainlink_token_price(
    rpc: &RpcClient,
    config: &PricingConfig,
    chain_id: u64,
    block_number: u64,
    token: Address,
) -> Result<Option<PinnedPrice>, ValuationSnapshotError> {
    let Some(feed) = config.token_feed(token) else {
        return Ok(None);
    };
    let Some(answer_scaled) = fetch_chainlink_usd_scaled(rpc, feed, block_number).await else {
        return Ok(None);
    };
    let Ok(token_decimals) = fetch_decimals(rpc, config, token, block_number).await else {
        return Ok(None);
    };
    Ok(Some(PinnedPrice {
        asset: asset_lane_id(chain_id, &AssetId::Erc20(token)),
        quote_asset: usd_quote_lane_id(),
        asset_decimals: token_decimals,
        price: FixedPointAmount {
            value: answer_scaled,
            scale: USD_PRICE_SCALE,
        },
        source_id: format!("chainlink:{feed:?}:latestRoundData"),
        as_of_block: block_number,
        confidence: PriceConfidence::High,
        liquidity_usd: None,
    }))
}

/// Read `latestRoundData()` from a Chainlink aggregator, validate freshness, and
/// rescale the answer to `USD_PRICE_SCALE`. Returns `None` (not an error) so a
/// missing/stale feed degrades to other price sources instead of aborting.
async fn fetch_chainlink_usd_scaled(
    rpc: &RpcClient,
    feed: Address,
    block_number: u64,
) -> Option<I256> {
    let result = rpc
        .eth_call(feed, &SEL_LATEST_ROUND_DATA, block_number)
        .await
        .ok()?;
    if result.len() < 160 {
        return None;
    }
    let round_id = U256::from_be_slice(&result[0..32]);
    let answer = I256::from_be_bytes(<[u8; 32]>::try_from(&result[32..64]).ok()?);
    let updated_at = U256::from_be_slice(&result[96..128]);
    let answered_in_round = U256::from_be_slice(&result[128..160]);
    // Staleness guard: a complete, positive round only.
    if answer <= I256::ZERO || updated_at.is_zero() || answered_in_round < round_id {
        return None;
    }
    // USD feeds are 8-decimal, but read decimals() to be exact across feeds.
    let feed_decimals = match rpc.eth_call(feed, &SEL_DECIMALS, block_number).await {
        Ok(bytes) if bytes.len() >= 32 && bytes[31] <= 36 => u32::from(bytes[31]),
        _ => 8,
    };
    Some(rescale_value(answer, feed_decimals, USD_PRICE_SCALE))
}

async fn fetch_eth_usd_price(
    rpc: &RpcClient,
    feed: Address,
    block_number: u64,
) -> Result<I256, ValuationSnapshotError> {
    let result = rpc
        .eth_call(feed, &SEL_LATEST_ROUND_DATA, block_number)
        .await?;
    if result.len() < 160 {
        return Err(ValuationSnapshotError::Rpc(
            "Chainlink ETH/USD response too short".into(),
        ));
    }
    let answer_bytes: [u8; 32] = result[32..64]
        .try_into()
        .map_err(|_| ValuationSnapshotError::Rpc("bad Chainlink answer".into()))?;
    let answer = I256::from_be_bytes(answer_bytes);
    if answer <= I256::ZERO {
        return Err(ValuationSnapshotError::Rpc(
            "Chainlink ETH/USD non-positive answer".into(),
        ));
    }
    Ok(answer)
}

fn snapshot_id(block_number: u64, prices: &BTreeMap<LaneId, PinnedPrice>) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&block_number.to_be_bytes());
    for (lane, price) in prices {
        hasher.update(lane.as_slice());
        hasher.update(price.quote_asset.as_slice());
        hasher.update(&price.asset_decimals.to_be_bytes());
        hasher.update(&price.price.value.to_be_bytes::<32>());
        hasher.update(&price.price.scale.to_be_bytes());
        hasher.update(price.source_id.as_bytes());
        hasher.update(&price.as_of_block.to_be_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

fn parse_address(value: &str) -> Result<Address, ValuationSnapshotError> {
    Address::from_str(value).map_err(|_| ValuationSnapshotError::InvalidAddress(value.into()))
}

fn asset_sort_key(asset: &AssetId) -> Vec<u8> {
    match asset {
        AssetId::NativeEth => vec![0],
        AssetId::Erc20(address) => {
            let mut key = vec![1];
            key.extend_from_slice(address.as_slice());
            key
        }
        AssetId::Nft(address, token_id) => {
            let mut key = vec![2];
            key.extend_from_slice(address.as_slice());
            key.extend_from_slice(&token_id.to_be_bytes::<32>());
            key
        }
        AssetId::Erc1155(address, token_id) => {
            let mut key = vec![3];
            key.extend_from_slice(address.as_slice());
            key.extend_from_slice(&token_id.to_be_bytes::<32>());
            key
        }
    }
}

#[cfg(test)]
mod valuation_math_tests {
    use super::*;

    fn fp(value: i64, scale: u32) -> FixedPointAmount {
        FixedPointAmount {
            value: I256::try_from(value).unwrap(),
            scale,
        }
    }

    #[test]
    fn rescale_up_is_exact() {
        // 1.23 at scale 2 (value 123) becomes 1.23000000 at scale 8 (value 123_000_000).
        let scaled = rescale_value(I256::try_from(123).unwrap(), 2, 8);
        assert_eq!(scaled, I256::try_from(123_000_000i64).unwrap());
    }

    #[test]
    fn rescale_down_truncates_toward_zero() {
        // 0.01234567 at scale 8 truncates to 0.01 at scale 2 (value 1).
        let scaled = rescale_value(I256::try_from(1_234_567i64).unwrap(), 8, 2);
        assert_eq!(scaled, I256::try_from(1i64).unwrap());
    }

    #[test]
    fn add_fixed_point_same_scale_adds_directly() {
        let sum = add_fixed_point(fp(100, 8), &fp(50, 8));
        assert_eq!(sum, fp(150, 8));
    }

    #[test]
    fn add_fixed_point_aligns_mismatched_scales_instead_of_dropping() {
        // Regression: previously a scale mismatch silently dropped the addend.
        // $1.00 at scale 2 (value 100) + $2.00 at scale 8 (value 200_000_000)
        // must equal $3.00 at scale 8, not be discarded.
        let sum = add_fixed_point(fp(100, 2), &fp(200_000_000, 8));
        assert_eq!(sum.scale, 8);
        assert_eq!(sum.value, I256::try_from(300_000_000i64).unwrap());
    }

    #[test]
    fn sum_fixed_point_values_handles_mixed_scales() {
        let values = vec![fp(100, 2), fp(50_000_000, 8), fp(1, 0)];
        let total = sum_fixed_point_values(values.iter()).unwrap();
        // 1.00 + 0.50 + 1.00 = 2.50 at scale 8.
        assert_eq!(total.scale, 8);
        assert_eq!(total.value, I256::try_from(250_000_000i64).unwrap());
    }

    #[test]
    fn twap_average_is_exact_for_mature_pool_cumulatives() {
        // A long-lived pool's tickCumulative far exceeds i64 range. The fix
        // keeps it as I256 and differences before narrowing.
        let mut base_bytes = [0u8; 32];
        base_bytes[6] = 1; // 2^200, far beyond i64::MAX
        let base = I256::from_be_bytes(base_bytes);
        assert!(
            base > I256::try_from(i64::MAX).unwrap(),
            "fixture must exceed i64"
        );

        let seconds = I256::try_from(V3_TWAP_SECONDS).unwrap();
        let avg_tick = 123_i64;
        let c0 = base;
        let c1 = base + seconds * I256::try_from(avg_tick).unwrap();

        let computed = ((c1 - c0) / seconds).as_i64();
        assert_eq!(computed, avg_tick);
    }

    #[test]
    fn i256_word_round_trips_large_value() {
        let mut bytes = [0u8; 32];
        bytes[6] = 1; // 2^200
        let decoded = i256_word(&bytes);
        assert_eq!(decoded, I256::from_be_bytes(bytes));
    }

    #[test]
    fn implied_price_recovers_unit_from_swap_legs() {
        // Pool received +$469 of priced USDC and sent -100 units of an unpriced
        // token; the implied unit price must be $4.69.
        let unit = implied_unit_price(469.0, -100.0).expect("priced");
        assert!((unit - 4.69).abs() < 1e-9);
    }

    #[test]
    fn implied_price_handles_inverted_leg_direction() {
        // Pool sent -$469 of priced token and received +100 of the unpriced one.
        let unit = implied_unit_price(-469.0, 100.0).expect("priced");
        assert!((unit - 4.69).abs() < 1e-9);
    }

    #[test]
    fn implied_price_rejects_degenerate_inputs() {
        assert!(implied_unit_price(100.0, 0.0).is_none());
        // Same-sign legs would imply a negative price — reject it.
        assert!(implied_unit_price(469.0, 100.0).is_none());
        assert!(implied_unit_price(f64::NAN, 1.0).is_none());
    }

    #[test]
    fn chainlink_feed_table_is_well_formed() {
        // Every token/feed address parses, and WBTC anchors to a BTC/USD feed.
        for (token, feed) in CHAINLINK_TOKEN_FEEDS {
            assert!(parse_address(token).is_ok(), "token {token} parses");
            assert!(parse_address(feed).is_ok(), "feed {feed} parses");
        }
        assert!(CHAINLINK_TOKEN_FEEDS
            .iter()
            .any(|(token, _)| *token == WBTC));
    }

    #[test]
    fn quote_tokens_include_dai_anchor() {
        let config = PricingConfig::ethereum();
        assert!(config.quote_tokens.contains(&parse_address(DAI).unwrap()));
        assert_eq!(config.quote_tokens.len(), 4);
    }

    #[test]
    fn base_pricing_config_has_native_weth_and_usdc() {
        let config = PricingConfig::for_chain(8453).expect("base config");
        assert_eq!(config.weth, parse_address(BASE_WETH).unwrap());
        assert!(config.is_stablecoin(parse_address(BASE_USDC).unwrap()));
        assert_eq!(
            config.known_decimals(parse_address(BASE_USDC).unwrap()),
            Some(6)
        );
        assert_eq!(
            config.eth_usd_feed,
            parse_address(BASE_CHAINLINK_ETH_USD).unwrap()
        );
        // Uniswap V3 is wired for Base; V2 intentionally is not.
        assert!(config
            .v3_pool(config.weth, parse_address(BASE_USDC).unwrap(), 500)
            .is_some());
        assert!(config
            .v2_pair(config.weth, parse_address(BASE_USDC).unwrap())
            .is_none());
    }

    #[test]
    fn unsupported_chain_has_no_pricing_config() {
        assert!(PricingConfig::for_chain(42161).is_none());
    }

    #[test]
    fn add_fixed_point_supports_negative_addend_for_gas_subtraction() {
        // net_after_gas subtracts cost via a negated addend.
        let net = add_fixed_point(fp(500_000_000, 8), &fp(-30_000_000, 8));
        assert_eq!(net, fp(470_000_000, 8));
    }
}

#[cfg(test)]
mod registry_derivation_tests {
    use super::*;
    use crate::registry::{load_registry_from_yaml, RegistryResolver, RegistryResolverImpl};

    fn load_registry() -> RegistryResolverImpl {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("registry")
            .join("ethereum_v1.yaml");
        RegistryResolverImpl::new(load_registry_from_yaml(&path).expect("registry loads"))
    }

    #[test]
    fn selector_matches_known_decimals_selector() {
        // Cross-check the runtime keccak selector against the hardcoded
        // decimals() selector; this validates the mechanism used to derive
        // stEthPerToken()/getExchangeRate()/exchangeRateStored() selectors.
        assert_eq!(selector("decimals()"), SEL_DECIMALS);
    }

    fn relation_kind(registry: &RegistryResolverImpl, asset: AssetId) -> Option<AssetRelationKind> {
        registry
            .resolve_asset(1, asset, 21_000_000)
            .iter()
            .find_map(|e| registry.asset_relation_kind(e))
    }

    #[test]
    fn known_stables_resolve_to_stable_relation() {
        let registry = load_registry();
        // FRAX — not in the hardcoded is_stablecoin set; only registry knows it.
        let frax = AssetId::Erc20(
            Address::from_str("0x853d955aCEf822Db058eb8505911ED77F175b99e").unwrap(),
        );
        assert_eq!(
            relation_kind(&registry, frax),
            Some(AssetRelationKind::KnownStableUsd)
        );
    }

    #[test]
    fn wsteth_is_staked_derivative_with_controller() {
        let registry = load_registry();
        let wsteth = AssetId::Erc20(
            Address::from_str("0x7f39C581F595B53c5cb19bD0b3f8dA6c935E2Ca0").unwrap(),
        );
        let evidence = registry.resolve_asset(1, wsteth, 21_000_000);
        let relation = evidence
            .iter()
            .find(|e| registry.asset_relation_kind(e) == Some(AssetRelationKind::StakedDerivative))
            .expect("wstETH staked-derivative relation");
        assert!(
            registry.asset_relation_controller(relation).is_some(),
            "wstETH relation must expose a controller for stEthPerToken()"
        );
    }

    #[test]
    fn aave_receipt_underlying_is_the_base_token() {
        let registry = load_registry();
        // aEthUSDC → underlying USDC.
        let ausdc = AssetId::Erc20(
            Address::from_str("0x98C23E9d8f34FEFb1B7BD6a91B7FF122F4e16F5c").unwrap(),
        );
        let evidence = registry.resolve_asset(1, ausdc, 21_000_000);
        let relation = evidence
            .iter()
            .find(|e| registry.asset_relation_kind(e) == Some(AssetRelationKind::CollateralReceipt))
            .expect("aEthUSDC collateral-receipt relation");
        let underlying = registry.asset_relation_underlying(relation);
        assert_eq!(
            underlying.first().map(String::as_str),
            Some("0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48")
        );
    }
}
