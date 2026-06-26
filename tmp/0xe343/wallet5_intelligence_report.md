# On-Chain Intelligence Report

**Subject:** `0x7aea80c81d574301ceb5b828a45453d027f06546`
**Chain:** Ethereum Mainnet
**Window:** 2025-10-14 to 2026-06-12 (77 transactions, ~241 days)
**Classification:** Sporadic DeFi Trader — Uniswap V4 Early Adopter & Aggregator-Routed Swapper (Moderate Confidence)

---

## 1. Executive summary

This wallet presents one of the more unusual behavioral profiles in this analysis series: only 77 transactions over 241 days, yet with a distinctive multi-signer architecture (7 unique signers), heavy Uniswap V4 concentration, and a sharp activity burst in June 2026 that accounts for 97.4% of all transactions. This is not a bot, not a trader in the traditional sense, and not a passive holder — it is a sporadic, deliberate DeFi user who recently activated for a specific campaign of swaps, approvals, and asset movements centered on a mystery ERC20 token (`0xc8Fb80...888888`).

The wallet's 9 protocols are dominated by the Uniswap ecosystem: V4 (31.2%), V3 (20.8%), Universal Router (11.7%), and Permit2 (14.3%), complemented by 1inch aggregator (10.4%) and Curve (6.5%). Only 4 unique tokens appear: ETH, USDC, `0xc8Fb80...888888`, and `0xaaeE1A...C21C7a` — an extremely narrow token universe suggesting a focused strategy rather than exploratory DeFi usage.

Total gas spent is a modest $63.75 ($0.83/tx mean). Net USD flow is deeply negative (-$13,550), reflecting outflows to other addresses — likely the wallet's own infrastructure or counterparties. The $2,196.55 realized PnL from the brief is bounded-window FIFO and should be interpreted cautiously. Zero reverts across 77 transactions indicates clean, deliberate execution.

The most intriguing signal is the 7 unique signers. Unlike the MEV bots (Wallets 1 & 4) which have 1 signer and 1 actor, or the institutional wallet (Wallet 3) with 15 signers across 1,000 txs, this wallet has a disproportionate signer count relative to its transaction volume. This suggests a Safe/multisig wallet where multiple co-signers authorize transactions, or a key rotation scheme used by a small team.

---

## 2. Behavioral analysis

### 2.1 Activity cadence

The wallet's timeline is dominated by extreme sparsity punctuated by a single activation burst:

**Phase 1 — Genesis (Oct 2025):** A single SimpleTransfer on October 14, 2025 (the wallet's first observed transaction). Then complete silence for 7 months.

**Phase 2 — Awakening (May 19–20, 2026):** 5 transactions across two days. The wallet begins interacting with Uniswap V3 and executes its first aggregated swaps. This appears to be a setup/testing phase — approvals are granted and small swaps executed.

**Phase 3 — Active campaign (June 1–12, 2026):** 71 transactions in 12 days (92.2% of all activity). This is the core operational period. Activity peaks on June 3 (22 txs) and June 7 (18 txs), with June 2 contributing 14. The campaign involves a structured sequence: batch approvals, aggregated swaps via 1inch and Uniswap Universal Router, cyclic exchanges, and targeted arbitrage — all centered on moving between USDC, ETH, and the mystery token `0xc8Fb80...888888`.

The weekday distribution shows a strong Tuesday/Wednesday bias (23 + 24 txs = 61% of total), with Monday and Saturday nearly absent (2 each). This is consistent with a human or small team operating during mid-week business hours, not an automated system.

### 2.2 Multi-signer architecture

Seven unique signers is unusual for a 77-transaction wallet:

- **Primary signer** (`0x7aea80...6546` — the wallet itself): Handles the majority of transactions
- **Secondary signers**: `0xb42f812a...ebead6` (6 registry hits), `0xb01caea8...359c2e` (2 hits), `0x21a31ee1...285549` (1 hit — the genesis tx), `0x46850ea6...e7591e` and `0x4685cf9a...dc591e` (1 hit each — near-identical addresses suggesting CREATE2-derived keys), `0xc066ac5d...7a8b8c` (4 registry hits)

The near-identical signer pair (`0x46850ea6...e7591e` / `0x4685cf9a...dc591e`) is notable — these addresses differ by only a few characters and could be sequential key derivations or deterministic wallet addresses from the same seed. This pattern is consistent with a Safe multisig or an MPC wallet with key shards.

49.4% of transactions have actor ≠ signer, indicating that roughly half the wallet's activity is executed through intermediary contracts rather than direct EOA calls.

### 2.3 Protocol interactions

The wallet is Uniswap-centric with aggregator overlay:

- **Uniswap V4** (24 txs, 31.2%): The dominant protocol. This wallet is an early V4 adopter — V4's market share is still growing, and heavy usage signals technical sophistication or early access.
- **WETH** (19 txs, 24.7%): Standard wrapping/unwrapping for DeFi operations
- **Uniswap V3** (16 txs, 20.8%): Secondary DEX venue, often co-occurring with V4 (13 co-occurrences)
- **Permit2** (11 txs, 14.3%): Gasless approval infrastructure — the wallet uses modern approval patterns
- **Uniswap Universal Router** (9 txs, 11.7%): Unified routing through V2/V3/V4
- **1inch** (8 txs, 10.4%): Aggregated execution for best-price routing
- **Curve** (5 txs, 6.5%): Stablecoin/paired swaps via Curve pools
- **Across** (1 tx, 1.3%): Single cross-chain bridge transaction
- **Uniswap V2** (1 tx, 1.3%): Minimal legacy DEX usage

The protocol co-occurrence data reveals that V3 + WETH (16 co-occurrences) and V4 + WETH (15) are the dominant pairs, indicating ETH-centric swaps through both Uniswap generations. The V3 + V4 co-occurrence (13) suggests many transactions route across both versions for optimal pricing — a sophisticated execution pattern.

### 2.4 The mystery token `0xc8Fb80...888888`

This ERC20 token appears in 16 outflow transactions (16.9%) and 3 inflow transactions (3.9%), making it the second-most-active token after ETH. The address ending in `888888` is a vanity address pattern common in meme tokens or deliberately deployed contracts. The wallet's primary activity cycle appears to be: acquire USDC → swap for `0xc8Fb80...888888` → sell `0xc8Fb80...888888` for ETH/USDC. This is a focused trading strategy on a specific low-liquidity or newly launched token.

The registry shows `0xc8Fb80...888888` with 43 hits — the 4th-highest contract interaction count — confirming it's a central asset in this wallet's operations.

---

## 3. Strategy inference

### 3.1 Primary strategy: Targeted token trading via aggregated routing (Moderate confidence)

The wallet executes a recurring operational pattern:
1. **Approve** token allowances (39% of all txs are ApprovalOnly)
2. **Swap** USDC → `0xc8Fb80...888888` via 1inch or Uniswap Universal Router
3. **Transfer** assets to other addresses (22% SimpleTransfer)
4. Occasionally execute **cyclic swaps** through V3+V4 for price optimization

The recurring 3-tx sequence `SimpleTransfer → AggregatedSwap → ApprovalOnly` (×10 occurrences) is the wallet's canonical workflow: move capital in, execute a swap, then set up approvals for the next operation. This is methodical, deliberate execution — not speculative trading.

### 3.2 Secondary strategy: Cross-venue arbitrage (Low confidence)

5 transactions (6.5%) are classified as Arbitrage, with 4 showing cyclic arbitrage motifs. These occur during the June burst and involve V3/V4 cross-venue routes. Given the wallet's primary focus on `0xc8Fb80...888888` trading, these arbitrage transactions likely represent the wallet capturing price discrepancies between V3 and V4 pools for this specific token during its swap campaign. This is opportunistic rather than systematic arbitrage.

### 3.3 Strategy characteristics

- **Approval-heavy**: 39% of transactions are pure approvals — the wallet pre-authorizes contracts before executing operations, then revokes (ApprovalGrant: 38, some revocation activity implied by the pattern)
- **Human-cadence**: Median 390 blocks between txs (~78 minutes), with strong weekday bias — not automated
- **Narrow token universe**: Only 4 tokens vs. 176 for the institutional wallet (Wallet 3) — hyper-focused strategy
- **Clean execution**: 0% reverts — every transaction succeeds, suggesting careful pre-simulation or conservative gas/slippage settings
- **Multi-signer control**: 7 signers for 77 txs implies shared oversight — possibly a small team or fund managing a specific trading position

---

## 4. Technical observations

### 4.1 Transaction complexity

The wallet operates in a bimodal complexity mode. 38 transactions (49.4%) have call depth 0 — simple transfers and approvals with no contract interaction. The remaining 39 transactions span depths 1–13, with a cluster at depths 8–9 (11 + 6 = 17 txs) and depths 10–13 (9 txs combined). The high-depth transactions correspond to aggregated swaps routed through multiple Uniswap pools.

Median contracts per transaction is 3 (mean 6.8, max 23). The max-23 is a deeply routed aggregated swap through 1inch or Universal Router touching multiple V3/V4 pools.

### 4.2 Gas behavior

Total gas is $63.75 — the lowest of all 5 wallets analyzed. Mean $0.83/tx, median $0.28, max $3.31. The low gas cost reflects both the small transaction count and the wallet's preference for off-peak execution (no gas spikes). The max of $3.31 is remarkably low even for complex swaps, suggesting the wallet operates during low-congestion periods.

### 4.3 Structural motifs

- **ApprovalGrant** (38): Permission management before DeFi interactions
- **LinearTransfer** (34): Point-to-point asset movements
- **ProtocolSwap** (16): DEX swaps
- **IdentityWrap** (11): WETH wrapping
- **ProtocolMultiHopExchange** (10): Complex multi-pool routing
- **StructuralExchange** (9): Direct token exchanges
- **ClosedValueFlow** (8): Atomic operations with closed-loop value
- **CyclicExchange** (6): Round-trip token movements (partial arb motif)
- **CyclicArbitrage** (4): Full cyclic arb loops

### 4.4 Routing infrastructure

3 unique routers identified:
- `0x66a9893c...dba8af` (9 txs, 11.7%): Uniswap Universal Router — the primary routing contract
- `0xe60b5e32...e24a65` (2 txs, 2.6%): Secondary router
- `0xbebc4478...ff1c7` (1 tx, 1.3%): Curve 3pool contract — used for stablecoin leg of swaps

The primary tx_to address `0x881d4023...08d300c` (26 hits in the registry) is the most frequently called contract but isn't tagged as a known protocol — this is likely a custom contract, proxy, or recently deployed aggregation endpoint used by this wallet's operators.

### 4.5 Semantic scopes

- **ProtocolEventGroup** (153 scopes across 77 txs): Each transaction triggers multiple protocol events — consistent with multi-hop routing
- **RouterCall** (18): Explicit router contract invocations
- **CallbackSettlement** (11): Uniswap V3/V4 swap callback settlements — confirms the wallet uses flash-swap-style execution where liquidity pools call back to settle

---

## 5. Intelligence and actionable insights

### 5.1 For on-chain analysts

- **Token identification priority**: The mystery token `0xc8Fb80...888888` is the key to understanding this wallet's purpose. Identifying this token — whether it's a meme coin, a newly launched DeFi token, or an OTC/institutional token — would immediately clarify the wallet's strategy. The vanity address ending (`888888`) suggests deliberate deployment.
- **Multi-signer mapping**: The 7 signers, especially the near-identical pair (`0x46850ea6...e7591e` / `0x4685cf9a...dc591e`), should be traced to other wallets they control. This could reveal a broader wallet infrastructure operated by a small team.
- **Contract `0x881d40...` analysis**: This contract receives 26 of 77 transactions but isn't classified. Identifying its ABI and deployer would reveal whether this is a custom aggregation contract, a multisig, or a protocol.

### 5.2 For protocol researchers

- **V4 early adoption signal**: This wallet uses Uniswap V4 as its primary venue (31.2%), making it a genuine early adopter. The V3+V4 co-routing pattern (13 co-occurrences) suggests the wallet's routing infrastructure already supports both versions and selects the best pool dynamically.
- **Permit2 adoption**: 14.3% Permit2 usage indicates the wallet uses modern gasless approval infrastructure — consistent with a technically sophisticated operator.

### 5.3 For compliance and AML

- **Low risk indicators**: Only 77 transactions, mainstream protocol interactions (Uniswap, 1inch, Curve), no mixing or obfuscation patterns, zero reverts.
- **Single bridge tx**: One Across bridge transaction represents minimal cross-chain exposure.
- **Focus token risk**: The heavy trading of an unidentified ERC20 (`0xc8Fb80...888888`) warrants review — if this is a pump-and-dump token, the wallet could be involved in market manipulation. However, the multi-signer setup and low transaction volume argue against wash trading.

### 5.4 Fingerprinting heuristics

To identify similar sporadic-but-sophisticated wallets:
1. Filter for wallets with <100 total txs but >5 unique signers
2. Check for Uniswap V4 usage >20% (early adopter signal)
3. Verify aggregated swap usage >15% (routing sophistication)
4. Confirm narrow token universe (<10 unique tokens) with concentrated activity bursts
5. Look for 0% revert rate (careful execution) with human-cadence timing (median gap >100 blocks)

---

## 6. Report evaluation and missing analysis

### 6.1 What the source report gets right

The engine's "Aggregator-routed swapper" hypothesis at 35% is the closest to correct but underconfident — the wallet's behavior is clearly aggregator-routed with 20.8% aggregated swap intents and heavy Universal Router / 1inch usage. The "MEV Searcher" hypothesis at 30% is too high: only 5.2% cyclic arb, no flash loans, human-cadence timing, and no bot-like patterns. The "Retail / discretionary trader" hypothesis at 25% captures some truth (sporadic, human timing) but misses the multi-signer architecture and focused token strategy.

The missing hypothesis is "Multi-signer DeFi team operating a focused token position" — this should be the primary classification at 55–60% confidence.

### 6.2 What's missing

- **Token `0xc8Fb80...888888` identification**: This is the single most important gap. The wallet's entire strategy revolves around this token, and without knowing what it is, the strategy narrative is incomplete. Is it a meme coin, a new DeFi protocol token, or an institutional OTC instrument?
- **Signer relationship analysis**: Who are the 7 signers? Are they multisig co-signers, MPC key shards, or independent operators? Cross-referencing these addresses with known entities would reveal the operating entity.
- **Destination analysis**: The 17 SimpleTransfer transactions go somewhere — mapping destinations would reveal whether the wallet is consolidating assets to an exchange, distributing to team members, or funding other wallets.
- **Contract `0x881d40...` identification**: The most-called contract by this wallet is unclassified. ABI decoding would reveal its purpose.
- **PnL accuracy**: The $2,196.55 realized PnL is FIFO-bounded and likely unreliable for a 77-tx wallet with significant outflows. True PnL requires tracking the `0xc8Fb80...888888` token's market price at trade times.
- **Cross-wallet links**: Are any of the 7 signers connected to the other wallets in this analysis series? Cross-referencing signer addresses with Wallets 1–4 could reveal unexpected operator overlap.
- **Second token `0xaaeE1A...C21C7a` identification**: This token appears in 4 outflow transactions and 8 registry hits — secondary but potentially relevant to the trading strategy.
