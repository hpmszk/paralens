# On-Chain Intelligence Report

**Subject:** `0xe3431e7a6ac7c814286f69592bf8605bf21d9d82`
**Chain:** Ethereum Mainnet
**Window:** 2019-03-10 to 2026-06-17 (677 transactions, ~7.3 years)
**Classification:** Retail DeFi Power User — Long-Lived Discretionary Wallet (Moderate-High Confidence)

---

## 1. Executive summary

This is a long-lived EOA that has been active on Ethereum mainnet for over seven years. Unlike automated bots, this wallet exhibits clear human-cadence patterns: sporadic bursts of activity separated by weeks or months of dormancy, diverse protocol interactions across NFTs, DeFi lending, DEX swaps, L2 bridging, and multisig operations. The wallet has interacted with 21 distinct protocols and 44 unique tokens across 677 transactions.

The owner is a technically sophisticated retail user — not a trader optimizing for profit, but a DeFi native exploring the ecosystem. Their on-chain footprint includes CryptoKitties purchases (2020), Maker CDP management, Aave V3 lending, Uniswap swaps via aggregators (1inch, 0x), Safe multisig operations (23 txs), Goldfinch credit protocol participation, Rocket Pool staking, and Optimism L2 bridging. Total gas spent is $2,171.82 over the full observation period.

The most striking behavioral signal is a massive activity spike in June 2026: 198 transactions in the final 9 days of the dataset (29% of all-time activity), culminating in 97 transactions on a single day (June 16). This recent burst is dominated by SimpleTransfer intents, suggesting a major portfolio reorganization, consolidation, or migration event.

Net USD flow is deeply negative (-$317,820), but this is misleading — the figure reflects the transaction-local net (value out minus value in per tx), not wallet-level PnL. Most outflows are transfers to the owner's own addresses or contracts, not realized losses. The reported $40.2k realized PnL from the intel brief represents the FIFO-bounded window estimate.

---

## 2. Behavioral analysis

### 2.1 Activity cadence and lifecycle phases

The wallet's 7-year history breaks into distinct phases:

**Phase 1 — Genesis & NFT exploration (2019–early 2020):** A single transaction in March 2019, then silence for nearly a year. The wallet activates properly in September 2020 with a burst of 68 transactions across 5 days. This initial burst includes CryptoKitties purchases, ETH wrapping, and basic transfers — the hallmarks of a user getting their feet wet in DeFi.

**Phase 2 — DeFi discovery (late 2020–2021):** 222 transactions across 2020 (182 in Sept–Dec alone), dropping to 40 in 2021. Activity is clustered around specific exploration sessions: NFT marketplaces (OpenSea, Rarible), Maker CDPs, early DEX usage. The pattern is unmistakably human — bursts of 3–13 transactions on active days, then multi-week gaps.

**Phase 3 — DeFi maturity (2022–2023):** 177 transactions across two years. The wallet deepens its DeFi engagement: Aave V3 lending/borrowing, Goldfinch credit protocol participation, liquidity provision on Uniswap, Safe multisig usage, and 1inch aggregated swaps. This phase shows a user who has graduated from basic transfers to complex DeFi operations.

**Phase 4 — Reduced activity (2024–2025):** Only 79 transactions, mostly SimpleTransfers. A 5-month gap from November 2024 to April 2025, and a 10-month gap from June 2025 to March 2026 suggest the user stepped away from active on-chain management. Sporadic transactions during this period are simple asset movements.

**Phase 5 — Reactivation spike (June 2026):** 198 transactions in 9 days. This is anomalous — the wallet never previously exceeded 46 transactions in a single day, and now hits 97 on June 16. The dominant intent is SimpleTransfer, with lending deposits/borrows (Aave V3) and aggregated swaps appearing in the final days. This strongly suggests a major portfolio event: either consolidating assets across wallets, migrating to a new primary wallet, repositioning into lending positions, or preparing for a large DeFi deployment.

### 2.2 Actor-signer relationship

95.1% of transactions have actor == signer, confirming this is a direct EOA wallet operated by its owner. The 4.9% where actor ≠ signer (33 txs) correspond to Safe multisig executions and contract interactions where a relayer or proxy executed on behalf of the wallet. This is consistent with a retail user who occasionally uses smart contract wallets, not a bot controller.

### 2.3 Protocol diversity

The wallet's protocol engagement is remarkably diverse for a retail user:

- **WETH** (92 txs, 13.6%): Standard wrapping/unwrapping for DeFi interactions
- **Uniswap V2** (30 txs, 4.4%): Older-generation DEX swaps
- **Safe** (23 txs, 3.4%): Multisig wallet operations — the user co-manages shared funds
- **Uniswap V3** (19 txs, 2.8%): Upgraded DEX usage
- **Maker** (17 txs, 2.5%): CDP/vault management for DAI minting
- **Aave V3** (12 txs, 1.8%): Lending deposits, borrows, and withdrawals
- **1inch** (12 txs, 1.8%): DEX aggregator for better swap execution
- **Rocket Pool** (12 txs, 1.8%): ETH liquid staking (rETH)
- **Goldfinch** (11 txs, 1.6%): Real-world credit protocol — a relatively niche DeFi primitive
- **0x** (11 txs, 1.6%): Another DEX aggregator
- **Aave V2** (9 txs, 1.3%): Legacy lending positions
- **ENS** (4 txs, 0.6%): Ethereum Name Service registration/management
- **Across/Relay** (7 txs combined): L2 bridging
- **Seaport** (1 tx): OpenSea marketplace

This is not a user who maximizes one protocol — they are a broad DeFi explorer who tests multiple lending, trading, staking, bridging, and governance protocols.

### 2.4 Token flows

The token profile is dominated by ETH/WETH (as expected for a mainnet-native wallet), with significant USDC and DAI usage for stablecoin-denominated activities. The top inflows are ETH (45 txs), USDC (28), and WETH (13). The top outflows are ETH (290 txs), USDC (58), and DAI (17). The heavy ETH outflow count reflects the wallet's role as a funding source — transferring ETH to other addresses, contracts, and L2 bridges.

Notable token interactions include WBTC (wrapped Bitcoin — 5+ txs), various ERC-20 governance tokens (GRT, MATIC), and Aave/Goldfinch receipt tokens. The wallet holds or has held a diversified portfolio across multiple asset classes: ETH, stablecoins, wrapped BTC, DeFi governance tokens, and protocol-specific tokens.

---

## 3. Strategy inference

### 3.1 Primary behavior: Portfolio management and asset custody (High confidence)

This wallet's primary function is managing a personal cryptocurrency portfolio. The dominant transaction type is SimpleTransfer (47%), followed by non-economic operations (16.2%) and approvals (13.4%). Only 5.3% of transactions are swaps (direct + aggregated). The wallet is not trading — it is organizing, moving, and deploying capital.

The transfer-heavy profile suggests this wallet serves as a "hub" in a multi-wallet architecture: the user likely has multiple addresses (personal wallets, hardware wallets, exchange accounts, L2 wallets) and uses this EOA to shuttle assets between them. The 67 unique actors and 56 unique signers in the dataset reinforce this — the wallet interacts with a broad network of counterparties.

### 3.2 Secondary behavior: Yield-seeking DeFi deployment (Moderate confidence)

The lending activity (Aave V3 deposits/borrows, Aave V2 positions, Maker CDPs) and liquidity provision (8 LP-add transactions on Uniswap) indicate a user who deploys idle capital into yield-generating positions. The Goldfinch participation (11 txs) is particularly notable — Goldfinch provides undercollateralized loans to real-world borrowers, making it a higher-risk/higher-yield protocol that most retail users avoid. This suggests above-average DeFi sophistication and risk tolerance.

The recent June 2026 burst includes Aave V3 lending deposits and borrows in the final transactions, suggesting the user is actively repositioning into leveraged lending positions.

### 3.3 Tertiary behavior: NFT collection (Historical, low current activity)

The wallet has 9 transactions involving NFTs (CryptoKitties, OpenSea/Seaport, Rarible), concentrated in 2020–2021. The CryptoKitties contract appears 60 times in the registry candidates, indicating significant historical interaction. NFT activity appears to have tapered off — there are no recent NFT transactions, suggesting the user has either lost interest or moved NFT activity to a dedicated wallet.

### 3.4 Strategy characteristics

- **No automation**: 0% flash loans, only 4 cyclic arbitrage detections (likely false positives from complex swap routing), no bot-like cadence patterns
- **Human timing**: Median 42 blocks between transactions (~8.4 minutes during active sessions), but with multi-week/multi-month gaps between activity bursts
- **Cost-aware routing**: Use of 1inch and 0x aggregators (23 txs combined) shows the user actively seeks better swap execution rather than going direct to AMMs
- **Multisig participant**: Safe interactions suggest involvement in a DAO, team treasury, or shared investment fund
- **L2 adoption**: Bridge transactions to Optimism via Across and the L1CrossDomainMessenger show the user maintains L2 presence

---

## 4. Technical observations

### 4.1 Transaction complexity distribution

The wallet's transactions span a wide complexity range. 372 transactions (55%) have call depth 0 — simple ETH transfers with no contract interaction. Another 89 (13%) have depth 1 — single contract calls like ERC-20 transfers or approvals. The remaining 32% involve multi-level contract interactions, with depths ranging up to 14 for complex DeFi operations (aggregated swaps through multiple pools).

Median unique contracts per transaction is 2 (mean 4.8, max 52). The max-52 outlier is likely an aggregated swap routed through many pools, or a complex batch operation. This distribution — many simple transfers with occasional complex DeFi operations — is the canonical retail user profile.

### 4.2 Gas expenditure patterns

Total gas spent is $2,171.82 across 677 transactions, averaging $3.22/tx with a median of $1.11. The max single-transaction gas cost is $83.45, likely a complex aggregated swap or lending operation during a period of high gas prices. The relatively low total gas spend over 7 years confirms this is not a high-frequency operator — a bot would spend this amount in days.

### 4.3 Structural motifs

The dominant structural motif is LinearTransfer (398 occurrences), confirming the wallet's transfer-heavy profile. Other notable motifs:
- ApprovalGrant (134): Token approvals before DeFi interactions — standard user behavior
- ClosedValueFlow (67): Transactions where value flows form a closed loop — these correspond to swaps and lending operations where tokens are exchanged atomically
- StructuralExchange (35): Direct token swaps
- IdentityUnwrap/Wrap (55 combined): WETH wrapping/unwrapping
- LendingWithdraw (17): Aave/Maker position management
- BridgeDepositLocal (6): L2 bridge deposits

### 4.4 Reverts and failures

6 transactions (0.9%) reverted. This is a healthy failure rate for a retail user — it indicates the user doesn't pre-simulate every transaction (as a bot would) but also doesn't frequently submit transactions that fail. The reverts are likely due to slippage tolerance exceeded, expired deadlines, or gas estimation failures.

### 4.5 Unpriced assets

29 transactions (4.3%) are flagged as "unpriced" — the pricing engine couldn't determine USD values for all tokens involved. These likely correspond to long-tail ERC-20s, Goldfinch-specific tokens (FIDU, GFI), or Aave receipt tokens (aTokens, debt tokens) that lack reliable price feeds.

---

## 5. Intelligence and actionable insights

### 5.1 For on-chain analysts

- **Wallet clustering**: This wallet's 67 unique actors suggest a network of related addresses. Tracing ETH funding flows from this wallet (especially the 290 ETH outflow transactions) would reveal the user's broader wallet infrastructure. The Safe multisig interactions (23 txs) provide a direct link to co-signers — following those addresses maps out the user's social/professional DeFi graph.
- **June 2026 anomaly**: The 198-transaction burst in 9 days is the single most important behavioral signal. If this represents wallet migration, the destination address(es) would be the new primary wallet. If it represents portfolio consolidation, the user may be preparing for a large deployment (leveraged lending, LP provision, or exit to centralized exchange).
- **Goldfinch participation**: This is a distinctive signal. Goldfinch has a relatively small user base compared to Aave or Compound. Cross-referencing this wallet with other Goldfinch participants could reveal community membership, governance participation, or early-backer status.

### 5.2 For protocol researchers

- The wallet's protocol journey (Uniswap V2 → V3 → V4, Aave V2 → V3, 0x → 1inch → Uniswap Universal Router) is a microcosm of DeFi infrastructure evolution. Longitudinal studies of user migration patterns can use wallets like this as case studies.
- The 10-month dormancy (Jun 2025 – Mar 2026) followed by reactivation in June 2026 is a retention signal. What brought this user back? Correlating with market conditions, protocol launches, or airdrop events could explain the reactivation trigger.

### 5.3 For security auditors

- No adversarial behavior detected. No sandwich attacks, no frontrunning, no exploitation of governance mechanisms. The wallet's interaction pattern is entirely benign — a user managing their own portfolio.
- The Safe multisig usage (23 txs) raises the question of what the shared wallet controls. If the multisig holds significant funds, the security posture of all co-signers matters — this wallet is one attack surface in a multi-sig quorum.
- ENS usage (4 txs) means the user likely has a human-readable .eth name mapped to this address, making them identifiable beyond the raw hex address.

### 5.4 For compliance and AML

- The wallet's 7-year history, diverse but mainstream protocol interactions, and human-cadence activity pattern are all consistent with a legitimate retail user. There are no structural indicators of mixing, layering, or obfuscation.
- Bridge transactions to Optimism (6 txs) represent cross-chain value movement that may be relevant for compliance tracking. The amounts and frequency are consistent with personal L2 usage, not systematic bridging for evasion.
- The June 2026 burst of SimpleTransfers should be examined to confirm destination addresses — a large number of transfers to unfamiliar addresses in a short period can be a consolidation pattern but could also warrant review.

### 5.5 Fingerprinting heuristics

To identify similar wallets at scale:
1. Filter for EOAs with >5 years of mainnet history and <1,000 total transactions
2. Check for protocol diversity >10 unique protocols
3. Verify human cadence: median days between active sessions >7, with burst activity (>10 txs/day) on <10% of active days
4. Confirm interaction with both lending protocols (Aave/Maker/Compound) and DEX aggregators (1inch/0x)
5. Look for NFT marketplace interactions in early history (2020–2021) as a generation marker
6. Check for Safe multisig interactions as an indicator of DeFi sophistication

---

## 6. Report evaluation and missing analysis

### 6.1 What the source report gets right

The engine's primary hypothesis of "Retail / discretionary trader" at 55% confidence is correct but should be higher — 75–80% based on the overwhelming evidence. The alternative MEV hypothesis at 50% is far too high; the wallet exhibits none of the canonical MEV bot signatures (no actor≠signer dominance, no cyclic arb pattern, no flash loans, no single-block-per-tx constraint, no callback settlement). The MEV confidence should be <5%.

The engine appears to be confused by the burst clusters (86 identified) and the high one-tx-per-block percentage (95.6%). These metrics make sense for a bot, but for this wallet they reflect a different reality: the burst clusters are human "session" patterns (user sits down and does multiple transactions in a row), and the one-tx-per-block metric is trivially satisfied by any low-frequency wallet.

### 6.2 What's missing

- **Destination address analysis**: The 318 SimpleTransfer transactions go somewhere — mapping destination addresses would reveal the wallet's counterparty network (personal wallets, exchange deposits, contract interactions). This is the single most valuable missing analysis.
- **ENS reverse resolution**: The wallet likely has an ENS name. Resolving it would provide identity context.
- **Safe multisig details**: Which Safe contracts does this wallet interact with? What is the quorum? Who are the co-signers? This reveals the user's collaborative DeFi activities.
- **Goldfinch position details**: What is the user's exposure to Goldfinch credit pools? Are they a senior or junior tranche participant? This affects their risk profile.
- **L2 activity**: The bridge transactions to Optimism mean there's a parallel transaction history on L2 that this report doesn't capture. The user's full activity picture requires cross-chain analysis.
- **June 2026 breakdown**: The 198-transaction burst needs granular analysis — what are the destination addresses, what assets are being moved, is this consolidation or deployment?
- **Historical ETH price context**: The wallet's activity phases correlate with market cycles (2020 DeFi Summer, 2021 NFT boom, 2022 bear market drawdown). Overlaying ETH price data would contextualize behavioral shifts.
- **Realized PnL accuracy**: The $40.2k realized PnL figure from the intel brief uses FIFO over the bounded window only. Pre-window acquisitions (especially early 2020 ETH) have no cost basis, so the true PnL is likely significantly higher.
