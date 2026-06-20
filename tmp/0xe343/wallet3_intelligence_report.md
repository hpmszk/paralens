# On-Chain Intelligence Report

**Subject:** `0x7bfee91193d9df2ac0bfe90191d40f23c773c060`
**Chain:** Ethereum Mainnet
**Window:** 2025-07-23 to 2026-06-16 (1,000 transactions, ~328.6 days)
**Classification:** Institutional DeFi Operations Wallet — Active Treasury & Yield Manager (High Confidence)

---

## 1. Executive summary

This wallet is an institutional-grade DeFi operations wallet managing multi-million dollar positions across lending, staking, and DEX protocols on Ethereum mainnet. Over 328 days it executed 1,000 transactions interacting with 22 distinct protocols, 176 unique tokens, and 98 unique actors via 15 unique signers — the multi-signer profile is the strongest indicator this is an organization, not an individual.

The wallet's primary activity is yield management: deploying capital into Aave V3 lending (111 txs), Lido liquid staking (116 txs), and Maker vaults (25 txs), then periodically rebalancing via aggregated swaps through 1inch (60 txs), Curve (47 txs), and Uniswap V3/V4 (130 txs combined). Total gas spent is $1,303.17 — modest relative to the capital moving through this wallet, which shows $6.4M in realized FIFO PnL (though this figure is inflated by the bounded window's lack of pre-window cost basis).

Activity is bursty and correlated with DeFi strategy cycles: 285 transactions in August 2025, 250 in November 2025, then declining to 4 in February 2026 before modest resumption. This pattern suggests periodic portfolio rebalancing events rather than continuous operation. The 6% revert rate (60 transactions) is elevated compared to the other wallets analyzed, indicating either aggressive gas pricing, complex multi-step operations that occasionally fail, or time-sensitive DeFi interactions competing with other participants.

The wallet also bridges assets cross-chain (Across, CCTP V2) and executes occasional arbitrage (19 txs, 1.9%), suggesting opportunistic value capture during rebalancing operations rather than dedicated MEV searching.

---

## 2. Behavioral analysis

### 2.1 Multi-signer architecture

The most distinctive feature of this wallet is its 15 unique signers. The primary signer (`0x7bfee9...c060`) handles 974 of 1,000 transactions (97.4%), with a secondary signer (`0x084ceae7...bc11eb`) responsible for 12, and 13 others appearing 1–2 times each. This multi-signer profile is consistent with a smart contract wallet (Safe/multisig) or a key rotation scheme used by institutional custody solutions. The 13.3% actor≠signer rate (133 txs) further indicates contract-mediated execution.

The 98 unique actors — far more than the 15 signers — represent the variety of contract intermediaries the wallet interacts through: DEX routers, lending pools, bridge contracts, and aggregator execution contracts.

### 2.2 Activity cadence

The wallet shows a distinctly non-uniform activity pattern with concentrated bursts:

- **August 2025**: 285 txs — the most active month, likely a major portfolio deployment or restructuring
- **November 2025**: 250 txs — second peak, another rebalancing event
- **September 2025**: 132 txs — sustained activity
- **December 2025**: 89 txs — winding down
- **January–February 2026**: 17 txs combined — near-dormancy
- **March–June 2026**: Gradual resumption, 111 txs across 4 months

The median inter-block gap of 6 blocks (~72 seconds) during active periods is extremely tight — this is not a human manually submitting transactions. When the wallet is active, it operates like a programmatic system executing batched operations in rapid succession. The 144 burst clusters (≥3 txs within 50 blocks) confirm this automated batch execution pattern.

### 2.3 Protocol ecosystem

This wallet's protocol interactions reveal a sophisticated DeFi treasury operation:

**Core yield infrastructure:**
- **Lido** (116 txs, 11.6%): Heavy stETH/wstETH usage for ETH liquid staking yield
- **Aave V3** (111 txs, 11.1%): Lending deposits, borrows, repayments, withdrawals — full lending lifecycle
- **Maker** (25 txs, 2.5%): CDP/vault management for DAI generation

**Trading and rebalancing:**
- **WETH** (157 txs, 15.7%): Wrapping/unwrapping for DeFi operations
- **Uniswap V3** (81 txs, 8.1%): Primary DEX
- **1inch** (60 txs, 6.0%): Aggregated swaps for best execution
- **Uniswap V4** (49 txs, 4.9%): Early adopter of V4
- **Curve** (47 txs, 4.7%): Stablecoin and LST swaps
- **Balancer V2** (13 txs, 1.3%): Additional liquidity source

**Cross-chain:**
- **CCTP V2** (13 txs, 1.3%): Circle's cross-chain transfer protocol for USDC bridging
- **Across** (10 txs, 1.0%): General-purpose bridge

**Legacy/minor:**
- **Rocket Pool** (5 txs): Additional LST exposure
- **Compound V2/V3** (4 txs combined): Legacy lending positions

The protocol diversity (22 protocols) combined with the institutional volume suggests this wallet uses professional-grade routing to optimize execution across all major Ethereum DeFi venues.

### 2.4 Token universe

The wallet touches 176 unique tokens — far more than the other wallets analyzed. The top token flows reveal a stablecoin-and-ETH-centric portfolio:

**Inflows**: USDC (66 txs), ETH (44), USDT (43), wstETH (`0x7f39C5...5E2Ca0`, 19), WBTC (`0x2260FA...c2C599`, 16)

**Outflows**: ETH (93 txs), USDC (79), USDT (29), wstETH (19), Aave debt tokens (`0x6df1C1...2f45A8`, 16)

The Aave debt token appearances in outflows indicate active borrow-and-repay cycles. The WBTC interactions suggest the portfolio includes wrapped Bitcoin positions. The 176 unique tokens include many long-tail ERC-20s — likely tokens received as yield, airdrops, governance distributions, or intermediary routing tokens.

### 2.5 Router usage

The wallet uses 39 unique routers — an exceptionally high number that reflects systematic use of the best execution path for each trade. Top routers include Uniswap V3 SwapRouter (23 txs), Uniswap Universal Router (22 txs), and various 1inch/Curve routing contracts.

---

## 3. Strategy inference

### 3.1 Primary strategy: Institutional yield farming and treasury management (High confidence)

The dominant behavioral pattern is a cycle of:
1. **Deploy** capital into Lido (stETH), Aave V3 (lending/borrowing), and Maker (DAI generation)
2. **Harvest** yield periodically through withdrawals and repayments
3. **Rebalance** via aggregated swaps (1inch, Curve) to maintain target allocations
4. **Bridge** assets cross-chain as needed (CCTP, Across)

The lending lifecycle is complete: 11 deposits, 22 borrows, 28 repays, 41 withdrawals across Aave V3 alone. This is not passive lending — it is active collateral management with leverage, suggesting a sophisticated risk-managed yield strategy.

### 3.2 Secondary strategy: Opportunistic arbitrage (Low confidence)

19 transactions (1.9%) are classified as arbitrage, with 15 showing cyclic arbitrage motifs. Given the wallet's primary focus on treasury management, these likely arise from routing optimization during rebalancing — the wallet or its execution system identifies and captures price discrepancies while moving assets between venues. This is incidental MEV capture, not a dedicated arbitrage strategy.

### 3.3 Tertiary: Cross-chain capital allocation

The 11 bridge transactions (CCTP V2 + Across) indicate the wallet deploys capital on other chains. The CCTP V2 usage specifically suggests USDC bridging — likely deploying stablecoin yield strategies on L2s or other EVM chains.

### 3.4 Strategy characteristics

- **Multi-signer control**: 15 signers implies institutional governance (multisig, MPC, or HSM-based key management)
- **Automated execution**: Median 6-block gaps during active periods, 144 burst clusters — transactions are batched and submitted programmatically
- **High revert rate**: 6% (60 txs) — significantly elevated, likely from aggressive gas settings on time-sensitive operations or complex multi-step DeFi interactions
- **28.5% unpriced**: 285 transactions involve tokens without reliable price feeds — many are Aave receipt/debt tokens, Lido derivatives, or long-tail ERC-20s
- **Low token carry**: Only 1.9% of adjacent transaction pairs share a token leg, indicating the wallet generally completes each operation atomically

---

## 4. Technical observations

### 4.1 Transaction complexity

This wallet operates at significantly higher complexity than typical retail wallets. Median contracts per transaction is 6 (mean 10.2, max 64). The max-64 outlier is a deeply routed aggregated swap or multi-step batch operation. Call depths range from 0 to 17, with a bimodal distribution: 191 transactions at depth 0 (simple transfers/approvals) and a cluster at depths 5–7 (110 txs at depth 6 alone) representing standard DeFi interactions.

### 4.2 Gas optimization

Total gas: $1,303.17 across 1,000 transactions ($1.30/tx average, $0.52 median). The median is low because many transactions are simple approvals or transfers. Maximum single-tx gas of $18.74 is surprisingly modest for an institutional wallet — suggesting most operations occur during low-gas periods or use priority fee optimization.

### 4.3 Structural motifs

The motif distribution reveals the operational character:
- **LinearTransfer** (544): High volume of point-to-point asset movements
- **ApprovalGrant** (370) + **ApprovalRevoke** (89): Active permission management — the wallet grants approvals before DeFi interactions and revokes them afterward (security-conscious behavior)
- **StructuralExchange** (101) + **StructuralMultiHopExchange** (85): Complex swap routing
- **ClosedValueFlow** (86): Atomic operations with no value leakage
- **TransactionReverted** (60): The elevated revert count
- **LendingWithdraw** (45) + **Repay** (28) + **Borrow** (22): Full lending lifecycle
- **ProtocolSwap** (27): Direct protocol-level swaps

### 4.4 Callback settlements and routing

183 callback settlement scopes indicate extensive use of Uniswap V3/V4 swap callbacks. 173 router call scopes show the wallet routes through multiple aggregation layers. This is consistent with professional execution infrastructure that optimizes trade routing across multiple venues.

### 4.5 Approval hygiene

The high ApprovalRevoke count (89) alongside ApprovalGrant (370) indicates the wallet actively manages token approvals — granting them before operations and revoking unnecessary ones afterward. This is a security best practice rarely seen in retail wallets and common in institutional setups where operational security protocols mandate approval cleanup.

---

## 5. Intelligence and actionable insights

### 5.1 For on-chain analysts

- **Entity identification**: The 15-signer profile strongly suggests this is a managed fund, DAO treasury, or institutional custody solution. Cross-referencing signer addresses with known entities (Fireblocks, Anchorage, Coinbase Prime, etc.) would reveal the custodian. The primary signer (`0x7bfee9...c060`) appearing in 97.4% of transactions may be the "hot" key in an HSM or MPC setup.
- **Capital flow tracking**: This wallet is a significant capital allocator across DeFi. Tracking its Aave V3 positions (deposits, borrows, health factor) and Lido staking volume provides signal on institutional DeFi sentiment.
- **Activity cycles as market signals**: The August 2025 and November 2025 activity spikes correlate with major portfolio events. If these align with market volatility or protocol updates, they may indicate the entity's risk management triggers.
- **Cross-chain mapping**: CCTP V2 and Across bridge transactions provide on-chain links to L2/sidechain addresses controlled by the same entity.

### 5.2 For protocol researchers

- The wallet's use of Uniswap V4 (49 txs) alongside V3 (81 txs) makes it an early V4 adopter. Protocol teams can analyze its V3→V4 migration pattern to understand institutional adoption dynamics.
- Lido's dominance (116 txs) over Rocket Pool (5 txs) in liquid staking reflects institutional preference for the larger, more liquid stETH market.
- Curve usage (47 txs) concentrated on stablecoin and LST pairs confirms its role as the primary venue for these specific swap types, even as Uniswap dominates general trading.

### 5.3 For security auditors

- The 6% revert rate warrants investigation. Are reverts concentrated on specific operations (e.g., slippage failures on large swaps)? Are they losing gas on failed MEV opportunities? A breakdown by category would reveal operational inefficiencies.
- Approval revocation hygiene (89 revokes) is a positive security signal, but 370 grants vs 89 revokes means ~281 approvals remain outstanding — these represent a residual attack surface.
- The 13 signers appearing only once could be key rotation artifacts or compromised-and-replaced keys. Their transaction patterns deserve individual scrutiny.

### 5.4 For compliance and AML

- This wallet is a high-value entity moving millions through DeFi. Its protocol interactions are entirely mainstream (Aave, Lido, Uniswap, Maker, Curve) with no mixing or obfuscation patterns.
- CCTP V2 bridge usage for USDC is compliance-friendly — Circle's CCTP is designed for regulated cross-chain USDC transfers.
- The 15-signer setup suggests institutional KYC is likely already in place at the custodian level.

### 5.5 Fingerprinting heuristics

To identify similar institutional operations wallets:
1. Filter for wallets with >5 unique signers
2. Check for concurrent Aave V3 + Lido + Maker protocol interactions
3. Verify burst-cluster pattern (>100 burst clusters in a year) with inter-burst dormancy
4. Confirm >15 unique protocols and >100 unique tokens
5. Look for approval revocation patterns (ApprovalRevoke count >10% of ApprovalGrant count)
6. Cross-chain bridge activity (CCTP, Across, or similar)

---

## 6. Report evaluation and missing analysis

### 6.1 What the source report gets right

The engine's MEV hypothesis at 50% is too high — this wallet shows only 1.9% arbitrage intent and 1.5% cyclic arbitrage. The MEV signals (bot cadence, burst clusters) are being misread; they reflect institutional batch execution, not MEV searching. The "Aggregator-routed swapper" hypothesis at 35% is closer but still mischaracterizes the wallet — it uses aggregators as part of a broader treasury management strategy, not as its primary purpose.

The missing hypothesis is "Institutional treasury / fund operations" — this should be the primary classification at 80%+ confidence based on: multi-signer profile, full lending lifecycle, protocol diversity, yield-seeking behavior, cross-chain bridging, and approval hygiene.

### 6.2 What's missing

- **Position sizing**: The report doesn't capture the USD value of Aave V3 deposits, Lido stakes, or Maker vault collateral. Position sizes would reveal the scale of the operation ($10M? $100M?).
- **Health factor tracking**: Aave V3 borrow positions have liquidation risk. Tracking the wallet's health factor over time would reveal risk management practices.
- **Signer analysis**: Who are the 15 signers? Are they MPC shards, multisig co-signers, or key rotation artifacts? This is the most important unanswered question for entity identification.
- **Revert analysis**: The 60 reverted transactions need categorization — are they failed swaps (slippage), failed borrows (insufficient collateral), or failed bridges (timeout)?
- **Yield performance**: What is the wallet's actual yield on deployed capital? Comparing Aave deposit rates, Lido staking rewards, and Maker stability fees against gas costs would reveal net yield performance.
- **L2 activity**: Bridge transactions to other chains mean there's parallel activity not captured here. The full operational picture requires cross-chain analysis.
- **Counterparty analysis**: Where do the 245 SimpleTransfer transactions go? Mapping destinations would reveal the entity's broader wallet infrastructure, exchange relationships, and capital flow patterns.
