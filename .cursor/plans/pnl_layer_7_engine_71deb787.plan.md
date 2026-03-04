---
name: PnL Layer 7 Engine
overview: Build Layer 7 (Valuation and PnL) as an optional, async module that takes L0-L6 outputs plus on-chain DEX/oracle price data to compute USD-denominated realized/unrealized PnL per transaction, using strategy-aware rules, fixed-point internal math, deterministic pool selection, and explicit ETH/USD anchoring to avoid false profit from debt, minting, or leverage.
todos:
  - id: pnl-types
    content: Create src/pnl/types.rs -- TransactionPnL, AssetPnL, ValuationMethod, PriceSource (separate enum), ValuationConfidence (quantitative f64, computed), StrategyPnLResult, TokenMeta
    status: completed
  - id: price-trait
    content: Create src/pnl/price/mod.rs -- PriceProvider async trait, PriceQuote (with block_timestamp + quantitative confidence + snapshot_hash), PriceError
    status: completed
  - id: rpc-client
    content: Create src/pnl/price/rpc.rs -- thin eth_call JSON-RPC wrapper over reqwest, block_timestamp fetching via eth_getBlockByNumber
    status: completed
  - id: pool-address
    content: Create src/pnl/price/pool_address.rs -- CREATE2 deterministic address computation for Uniswap V2/V3 pools across all fee tiers
    status: completed
  - id: constants
    content: Create src/pnl/price/constants.rs -- factory addresses, init code hashes, stablecoin set, wrapped parity map, Chainlink feed addresses, fee tier list
    status: completed
  - id: token-safety
    content: Create src/pnl/price/token_safety.rs -- known-token whitelist, decimals() guard (Unpriced on failure), fee-on-transfer/rebasing flagging
    status: completed
  - id: decimals
    content: Create src/pnl/price/decimals.rs -- on-chain decimals() fetcher with cache, fallback to known-token map, Unpriced if unknown
    status: completed
  - id: eth-anchor
    content: "Create src/pnl/price/eth_anchor.rs -- ETH/USD anchor: Chainlink latestRoundData() at block primary, USDC/WETH V3 TWAP fallback"
    status: completed
  - id: stablecoin
    content: Create src/pnl/price/stablecoin.rs -- hardcoded peg resolver with canonical address verification
    status: completed
  - id: wrapped
    content: Create src/pnl/price/wrapped.rs -- WETH/stETH parity resolver (delegates to ETH anchor)
    status: completed
  - id: dex-v3
    content: Create src/pnl/price/dex_v3.rs -- Uniswap V3 TWAP via observe()/slot0(), decimal-normalized fixed-point math, deterministic pool selection across fee tiers
    status: completed
  - id: dex-v2
    content: Create src/pnl/price/dex_v2.rs -- Uniswap V2 getReserves() pricing, decimal-normalized fixed-point math
    status: completed
  - id: resolver
    content: Create src/pnl/price/resolver.rs -- LayeredPriceResolver cascading through all providers with quantitative confidence computation
    status: completed
  - id: cache
    content: Create src/pnl/price/cache.rs -- block-level PriceQuote snapshot cache with snapshot_hash and serialization for audit replay
    status: completed
  - id: lp-valuation
    content: Create src/pnl/lp_valuation.rs -- detect LP token mint/burn via L4 Mint primitive, value LP = sum of deposited assets USD, IlliquidEstimate method
    status: completed
  - id: flash-fees
    content: Create src/pnl/flash_fees.rs -- deterministic flash loan fee extraction from L6 FundingStrategy (principal vs repayment delta)
    status: completed
  - id: gas-usd
    content: Create src/pnl/gas.rs -- gas_cost_usd from GasAccounting + ETH anchor price, fixed-point intermediate
    status: completed
  - id: strategy-rules
    content: Create src/pnl/strategy_rules.rs -- per-SemanticStrategy PnL classification (13 strategies) with LP-aware and flash-aware logic
    status: completed
  - id: invariants
    content: Create src/pnl/invariants.rs -- runtime invariant checks from spec Section 10 plus LP/flash sanity checks
    status: completed
  - id: pnl-mod
    content: Create src/pnl/mod.rs -- compute_pnl() orchestrator wiring everything together
    status: completed
  - id: integrate-lib
    content: Update src/lib.rs -- add pnl module, run_with_pnl() async function, re-exports
    status: completed
  - id: update-binary
    content: Update src/wallet_query.rs -- optional L7 output when RPC URL provided
    status: completed
  - id: cargo-deps
    content: Add async-trait to Cargo.toml
    status: completed
isProject: false
---

# Layer 7 -- Valuation and PnL Engine (Production Spec)

## Architecture

L7 is a new top-level module `src/pnl/` alongside `engine/` and `semantic/`. It is **async** (RPC calls for pricing) and **optional** (core L0-L6 remain pure/sync). It never mutates lower-layer outputs.

```mermaid
flowchart TD
    Raw[RawTransaction L0] --> Engine["L0-L4 Engine (sync)"]
    Engine --> Semantic["L5-L6 Semantic (sync)"]
    Semantic --> PnL["L7 PnL Engine (async)"]
    RPC["Ethereum RPC (archive)"] --> EthAnchor["ETH/USD Anchor"]
    RPC --> DexV3["V3 TWAP"]
    RPC --> DexV2["V2 Reserves"]
    RPC --> Chainlink["Chainlink Feed"]
    EthAnchor --> Resolver["LayeredPriceResolver"]
    DexV3 --> Resolver
    DexV2 --> Resolver
    Chainlink --> Resolver
    Resolver --> PnL
    PnL --> TxPnL[TransactionPnL]
```



Pipeline entry point: new async `run_with_pnl()` in [src/lib.rs](src/lib.rs) that calls `run_with_semantic()` then `compute_pnl()`.

## Module Structure

```
src/pnl/
  mod.rs                -- compute_pnl() orchestrator, module exports
  types.rs              -- TransactionPnL, AssetPnL, ValuationMethod, PriceSource, ValuationConfidence, TokenMeta
  gas.rs                -- gas_cost_usd from GasAccounting + ETH anchor
  strategy_rules.rs     -- per-SemanticStrategy PnL classification rules
  lp_valuation.rs       -- LP token detection and sum-of-deposits valuation
  flash_fees.rs         -- flash loan principal/fee extraction from L6 FundingStrategy
  invariants.rs         -- runtime invariant assertions
  price/
    mod.rs              -- PriceProvider trait, PriceQuote, PriceError
    rpc.rs              -- thin eth_call + eth_getBlockByNumber JSON-RPC wrapper
    pool_address.rs     -- CREATE2 deterministic pool address (V2 + V3 all fee tiers)
    constants.rs        -- factory addresses, init code hashes, Chainlink feeds, stablecoin set
    token_safety.rs     -- known-token whitelist, blacklist, decimals guard
    decimals.rs         -- on-chain decimals() fetcher with cache
    eth_anchor.rs       -- ETH/USD: Chainlink primary, USDC/WETH V3 TWAP fallback
    stablecoin.rs       -- hardcoded peg resolver with canonical address check
    wrapped.rs          -- WETH/stETH parity (delegates to ETH anchor)
    dex_v3.rs           -- Uniswap V3 TWAP, decimal-safe fixed-point math
    dex_v2.rs           -- Uniswap V2 reserves, decimal-safe fixed-point math
    resolver.rs         -- LayeredPriceResolver: cascading resolution with computed confidence
    cache.rs            -- block-level snapshot cache, serializable for replay
```

## Key Types (`types.rs`)

### TransactionPnL

```rust
pub struct TransactionPnL {
    pub block_number: u64,
    pub block_timestamp: u64,
    pub net_balance_change_usd: f64,
    pub realized_pnl_usd: f64,
    pub unrealized_pnl_usd: f64,
    pub gas_cost_usd: f64,
    pub flash_loan_fees_usd: f64,
    pub per_asset_net: Vec<AssetPnL>,
    pub contains_open_exposure: bool,
    pub contains_new_debt: bool,
    pub valuation_confidence: ValuationConfidence,
}
```

### AssetPnL

```rust
pub struct AssetPnL {
    pub asset: AssetId,
    pub net_amount: I256,
    pub decimals: u8,
    pub price_used: f64,
    pub usd_value: f64,
    pub valuation_method: ValuationMethod,
    pub price_source: PriceSource,
    pub confidence: f64,
}
```

### ValuationMethod vs PriceSource (separated)

```rust
pub enum ValuationMethod {
    StableCoinPeg,
    DirectOracle,
    DexTwap,
    WrappedParity,
    DerivedFromPair,
    LpSumOfDeposits,
    IlliquidEstimate,
    Unpriced,
}

pub enum PriceSource {
    ChainlinkFeed,
    UniswapV3Twap,
    UniswapV2Reserves,
    StablePeg,
    WrappedParity,
    Derived,
    LpDecomposition,
    None,
}
```

### ValuationConfidence (quantitative, computed)

```rust
pub struct ValuationConfidence {
    pub score: f64,
    pub tier: ConfidenceTier,
}

pub enum ConfidenceTier { High, Medium, Low, None }
```

Confidence is **computed**, not hardcoded:

- StableCoin peg: `1.0`
- Chainlink feed: `0.95`
- V3 TWAP (deep pool): `liquidity_ratio.min(1.0) * 0.90`
- V2 reserves: `liquidity_ratio.min(1.0) * 0.70`
- Derived (two-hop): `base_confidence * 0.85`
- LP sum-of-deposits: `min(child_confidences) * 0.80`
- IlliquidEstimate: `0.30`
- Unpriced: `0.0`

Where `liquidity_ratio = pool_usd_liquidity / min_usd_liquidity_threshold`.

Tier derived from score: High (>=0.8), Medium (>=0.5), Low (>0.0), None (==0.0).

---

## Critical Fix 1: ETH/USD Anchor (`eth_anchor.rs`)

Without this, every derived price collapses. Two sources, deterministic at block N:

**Primary -- Chainlink ETH/USD on-chain feed:**

- Contract: `0x5f4eC3Df9cbd43714FE2740f5E3616155c5b8419` (Ethereum mainnet)
- Function: `latestRoundData()` selector `0xfeaf968c`
- Returns `(roundId, answer, startedAt, updatedAt, answeredInRound)`
- `answer` is in 8 decimals (divide by 1e8)
- Query via `eth_call` at target `block_number`
- Confidence: `0.95`

**Fallback -- USDC/WETH Uniswap V3 pool TWAP:**

- Pool: USDC/WETH 500 fee tier (highest liquidity)
- 30-block TWAP via `observe()`
- Confidence: `0.90`

The anchor is resolved **once per block** and cached. All TOKEN/WETH derived prices multiply through this.

---

## Critical Fix 2: Deterministic Pool Selection (`dex_v3.rs`)

For any token, pool selection must be fully reproducible:

**Step 1 -- Enumerate candidate pools:**
For each quote token in `[WETH, USDC, USDT]`, for each fee tier in `[500, 3000, 10000]`:

- Compute pool address via CREATE2 (no factory call)
- That gives up to 9 candidate pools

**Step 2 -- Query liquidity:**

- Call `liquidity()` on each candidate at target block
- Discard pools where liquidity == 0 (pool does not exist or is empty)

**Step 3 -- Select deterministically:**

- Sort remaining pools by: `(quote_token_priority, fee_tier_asc, liquidity_desc)`
- Quote priority: USDC > USDT > WETH (direct USD preferred)
- Pick first pool that exceeds `min_usd_liquidity`
- If none qualifies, fall through to V2 / Derived / Unpriced

**Step 4 -- TWAP computation:**

- `observe([block_interval, 0])` where `block_interval = 30 * 12` seconds (30 blocks)
- `tick_avg = (tickCumulative[1] - tickCumulative[0]) / secondsElapsed`
- `price = 1.0001^tick_avg`
- Normalize for token0/token1 ordering and decimal difference

This is fully deterministic: same block, same result, forever.

---

## Critical Fix 3: Fixed-Point Decimal Safety (`decimals.rs` + all price math)

### Decimal Resolution

For every priced asset:

1. Check `constants::KNOWN_DECIMALS` map (ETH=18, USDC=6, USDT=6, WBTC=8, DAI=18, etc.)
2. If not in map, call `decimals()` (selector `0x313ce567`) via RPC at target block
3. Cache result (decimals never change)
4. If call reverts or returns invalid value -> asset is `Unpriced`

### Internal Math Rule

All price math (reserve ratios, sqrtPriceX96 conversion, value computation) uses **U256 intermediate** arithmetic:

```
normalized_amount = raw_amount (U256)
price_scaled = price * 10^18 (U256, 18-decimal fixed point)
usd_value_scaled = normalized_amount * price_scaled / 10^decimals (U256)
usd_value_f64 = usd_value_scaled.to_f64() / 1e18  // only at output boundary
```

f64 is used **only** in `TransactionPnL` and `AssetPnL` output structs and in the final confidence formula. Never in intermediate reserve/price computations.

For sqrtPriceX96 (V3):

```
price_q192 = sqrtPriceX96 * sqrtPriceX96  // U256, Q192 fixed point
price_scaled = price_q192 * 10^token0_decimals / (2^192 * 10^token1_decimals)  // careful order to avoid overflow
```

---

## Critical Fix 4: LP Token Valuation (`lp_valuation.rs`)

Without this, LiquidityProvision produces corrupt net balance change (large negative from deposited assets, unpriced LP token gain).

**Detection:**

- If `SemanticStrategy == LiquidityProvision`, check for `PrimitiveKind::Mint` in the transaction primitives
- The minted asset (LP token) appears in `initiator_net_delta` as a positive I256

**Valuation:**

- Identify the assets the initiator sent out (negative deltas in `initiator_net_delta`, excluding gas)
- `lp_token_usd = sum(abs(sent_asset_usd))` for all deposited assets
- This is the sum-of-deposits method
- `ValuationMethod::LpSumOfDeposits`, `PriceSource::LpDecomposition`
- `confidence = min(deposited_asset_confidences) * 0.80`

**For LiquidityRemoval:**

- LP token is burned (negative delta) -- do NOT price the burned LP
- Instead, price the received assets directly (they have real DEX prices)
- LP burn value is implied, not explicitly priced

This ensures `net_balance_change_usd` is close to zero for symmetric LP deposit/withdraw, minus gas.

---

## Critical Fix 5: Flash Loan Fee Extraction (`flash_fees.rs`)

The existing L6 `EconomicNarrative.strategy.funding_strategy` already captures flash loan data:

```rust
// From src/semantic/narrative_types.rs
FundingStrategy::FlashLoan { asset, borrowed, repaid, fee }
```

The `fee` field is `repaid - borrowed` in the flash loan asset. This is deterministic from L6.

**Implementation:**

1. Read `semantic.economic_narrative.strategy.funding_strategy`
2. If `FlashLoan { asset, fee, .. }`, price `fee` using the resolver
3. `flash_loan_fees_usd = fee_amount * asset_price`
4. This is subtracted from realized PnL (along with gas)

If `funding_strategy` is not `FlashLoan`, `flash_loan_fees_usd = 0.0`.

No double counting: the net delta logic already excludes flash principal (borrowed == repaid cancels out in FlowState). The fee is the only residual.

---

## Critical Fix 6: Token Safety Guards (`token_safety.rs`)

**Known Token Whitelist:**

- Hardcoded set of ~50 canonical mainnet tokens with verified addresses and decimals
- Includes: WETH, USDC, USDT, DAI, WBTC, LINK, UNI, AAVE, etc. 
- For whitelisted tokens: skip `decimals()` call, use known decimals, higher confidence

**Safety Guards:**

- If `decimals()` call reverts -> `Unpriced` (not a standard ERC20)
- If `decimals()` returns > 77 (U256 max reasonable) -> `Unpriced`
- If token address matches known blacklist (honeypots, rebasing edge cases) -> `Unpriced`
- Fee-on-transfer tokens: detected if flow conservation warning exists for that asset in `FlowState.conservation_warnings`. If detected, add note to `AssetPnL` but still price (actual transferred amounts are what FlowState records)

**Not a full registry** -- just safety rails. Unknown tokens are still priced via DEX pools if liquidity exists; they just get lower confidence.

---

## Price Engine: PriceProvider Trait and PriceQuote

### PriceProvider

```rust
#[async_trait]
pub trait PriceProvider: Send + Sync {
    async fn price_at_block(
        &self,
        asset: &AssetId,
        block_number: u64,
    ) -> Result<PriceQuote, PriceError>;
}
```

### PriceQuote (with block_timestamp)

```rust
pub struct PriceQuote {
    pub price_usd: f64,
    pub confidence: f64,
    pub source: PriceSource,
    pub method: ValuationMethod,
    pub block_number: u64,
    pub block_timestamp: u64,
    pub snapshot_hash: [u8; 32],
    pub decimals: u8,
}
```

`block_timestamp` is fetched via `eth_getBlockByNumber` (cached per block, one call per block regardless of how many assets). Required for TWAP window calculation (`observe()` uses seconds, not blocks).

### Layered Resolution Order (in `resolver.rs`)

1. **StableCoin peg** -- canonical address check + `price=1.0, confidence=1.0`
2. **Wrapped parity** -- WETH -> ETH anchor price, stETH -> ETH anchor * 1.0
3. **Chainlink direct** -- if asset has a known Chainlink feed (ETH, BTC, LINK, etc.)
4. **Uniswap V3 TWAP** -- deterministic pool selection (all fee tiers), 30-block TWAP, liquidity filter
5. **Uniswap V2 reserves** -- fallback, same liquidity filter
6. **Derived** -- TOKEN/WETH * WETH/USD two-hop, confidence = base * 0.85
7. **Unpriced** -- confidence=0.0, no fake price

### RPC Layer (`rpc.rs`)

Thin wrapper around `reqwest` for:

- `eth_call` at `block_number` (historical state queries)
- `eth_getBlockByNumber` for `block_timestamp` (cached per block)

Manual ABI encoding for these selectors:

- `getReserves()` -- `0x0902f1ac`
- `token0()` -- `0x0dfe1681`
- `token1()` -- `0xd21220a7`
- `slot0()` -- `0x3850c7bd`
- `observe(uint32[])` -- `0x883bdef5`
- `decimals()` -- `0x313ce567`
- `liquidity()` -- `0x1a686502`
- `latestRoundData()` -- `0xfeaf968c` (Chainlink)

### Liquidity Safety Filter

Before accepting a DEX price:

- `min_usd_liquidity` default = $50,000 (configurable)
- For V3: `liquidity()` at block, convert to USD estimate
- For V2: `reserve0 + reserve1` converted to USD
- If below threshold -> fall through to next resolver or `Unpriced`

### Snapshot Cache (`cache.rs`)

- `HashMap<(AssetId, u64), PriceQuote>` keyed by (asset, block_number)
- Separate `HashMap<u64, u64>` for block_number -> block_timestamp
- Separate `HashMap<Address, u8>` for token decimals (immutable, no block key)
- `snapshot_hash` = keccak256(asset_bytes, block_number_bytes, price_usd_bytes, source_discriminant)
- Cache is `Serialize`/`Deserialize` for audit persistence

---

## Gas USD Calculation (`gas.rs`)

```
gas_eth: U256 = gas_accounting.total_cost()
eth_price: f64 = eth_anchor.price_at_block(NativeEth, block_number).price_usd
gas_usd: f64 = u256_to_f64_18dec(gas_eth) * eth_price
```

Even reverted txs (status=0) incur gas. `GasAccounting` from [src/engine/gas_accounting.rs](src/engine/gas_accounting.rs) is always populated.

---

## Strategy-Specific PnL Rules (`strategy_rules.rs`)

Matches on `SemanticStrategy` from [src/semantic/types.rs](src/semantic/types.rs). Uses `EconomicMeta` for debt/exposure flags, `EconomicSummary.initiator_net_delta` for per-asset amounts, `EconomicNarrative.strategy.funding_strategy` for flash fees.

Rules per strategy:

- **SpotTrade**: `realized = -gas` (no position close tracking at single-tx level)
- **Arbitrage**: `realized = net_positive_usd - gas`
- **FlashLoanArbitrage**: `realized = net_delta_usd - flash_fees - gas`
- **FlashLoanLiquidation**: `realized = collateral_received_usd - debt_repaid_usd - flash_fees - gas`
- **FlashLoanLeverage**: `realized = -gas`, `open_exposure = true`, `new_debt = true`
- **Borrow**: `realized = -gas`, `new_debt = true` (receiving borrowed funds is NOT profit)
- **Repay**: `realized = -gas` (repayment is NOT loss)
- **LeverageLoop**: `realized = -gas`, `open_exposure = true`
- **Liquidation**: `realized = collateral_usd - debt_repaid_usd - gas`
- **LiquidityProvision**: `realized = -gas`, `open_exposure = true` (LP token valued via `lp_valuation.rs`)
- **LiquidityRemoval**: `realized = received_assets_usd - gas` (LP burn not priced, received assets are)
- **Wrap/Unwrap**: `realized = -gas` (net USD delta = 0 by definition)
- **OneSidedOutflow**: `realized = -value_sent_usd - gas`

LP-aware: when `LiquidityProvision`, the LP token gets `LpSumOfDeposits` valuation so `net_balance_change_usd` stays sane.

Flash-aware: flash principal cancels in net delta; only fee residual matters.

---

## Invariant Checks (`invariants.rs`)

Runtime assertions (log warnings, never panic in production):

1. `realized_pnl_usd <= net_balance_change_usd` (always)
2. `realized_pnl_usd == net_balance_change_usd - gas_cost_usd` when `!contains_new_debt && !contains_open_exposure` and all assets priced
3. Borrow tx: `realized_pnl_usd <= 0.0`
4. Wrap/Unwrap tx: `realized_pnl_usd <= 0.0`
5. Flash principal exclusion: verified by net delta (borrowed == repaid cancels)
6. Gas always reduces: `realized_pnl_usd <= net_balance_change_usd - gas_cost_usd` when no unpriced assets
7. Unpriced assets: never silently zero -- they carry `confidence = 0.0` and `ValuationMethod::Unpriced`
8. LP sanity: if `LiquidityProvision`, `net_balance_change_usd` should be near zero (within LP valuation tolerance)

---

## Pipeline Integration

### New async function in `lib.rs`

```rust
pub async fn run_with_pnl(
    raw: RawTransaction,
    config: Option<&EngineConfig>,
    price_provider: &dyn PriceProvider,
) -> (
    ExecutionOutcome,
    GasAccounting,
    Vec<Movement>,
    Vec<Transfer>,
    FlowState,
    Vec<Primitive>,
    SemanticClassification,
    TransactionPnL,
)
```

Calls `run_with_semantic()` synchronously, then `compute_pnl()` asynchronously.

### Module declaration in `lib.rs`

```rust
pub mod pnl;
pub use pnl::{TransactionPnL, AssetPnL, ValuationMethod, ValuationConfidence, PriceSource};
pub use pnl::price::{PriceProvider, PriceQuote, PriceError, LayeredPriceResolver};
```

### Binary update

Update [src/wallet_query.rs](src/wallet_query.rs) to optionally use `run_with_pnl()` when `ETH_RPC_URL` env var is set, printing full L7 PnL breakdown.

---

## Dependencies

Add to `Cargo.toml`:

- `async-trait` -- for async `PriceProvider` trait

No other new dependencies. `reqwest` (already present) handles all RPC. `alloy-primitives` (already present) handles U256/I256 fixed-point math.

---

## What Is NOT in Scope (future L8)

- Portfolio-level cost basis tracking across transactions
- Cross-transaction position tracking (unrealized PnL over time)
- NFT floor price snapshots (would need external marketplace data)
- Curve/Balancer pool pricing (V2/V3 covers 95%+ of liquid tokens)
- Full rebasing token accounting (use FlowState actual deltas, which are already correct)

