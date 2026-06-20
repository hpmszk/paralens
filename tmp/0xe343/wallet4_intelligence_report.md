# On-Chain Intelligence Report

**Subject:** `0x1a642f386a5179c81070f12bcf236a44b75c1919`
**Chain:** Ethereum Mainnet
**Window:** 2026-02-27 to 2026-05-29 (1,000 transactions, ~91.5 days)
**Actor contract:** `0x4b08528d3c0bc46fab2701acef64cd53d6b3f9cd`
**Classification:** MEV Searcher — Automated DEX Arbitrage Bot (Very High Confidence)

---

## 1. Executive summary

**CRITICAL LINKAGE: This wallet shares the same actor contract (`0x4b08…9cd`) as Wallet 1 (`0xffa0…027e`).** They are operated by the same entity — a multi-EOA MEV operation where different signer wallets control the same arbitrage smart contract. This is the single most important finding in this report.

This wallet is the second known EOA controller of the same cyclic arbitrage bot analyzed in Wallet 1. Over 91.5 days it executed exactly 1,000 arbitrage transactions — 100% classified as Arbitrage, 95.6% with cyclic arbitrage motifs. The bot settles exclusively in WETH, carries zero inventory between transactions, and uses the same Uniswap V2/V3 cross-venue strategy.

However, this wallet's economics are notably worse than Wallet 1: $247.28 gross structural profit against $218.75 in gas, yielding approximately $28.53 net ($0.31/day). Wallet 1 netted $94.76 over 33 days ($2.87/day) — a 9x higher daily return. This suggests either (a) market conditions in the Feb–May 2026 window were less favorable, (b) this signer handles lower-priority or marginal opportunities, or (c) the operator is spreading gas risk across multiple signers.

The wallet operates 24/7 with no human-cadence bias, fires at most one transaction per block, and touches only 2 unique tokens (WETH and ETH). This is a pure, minimal, automated arbitrage machine.

---

## 2. Behavioral analysis

### 2.1 Multi-EOA infrastructure (linked to Wallet 1)

The most significant behavioral observation is the shared actor contract. Both `0x1a642f…1919` (this wallet) and `0xffa0…027e` (Wallet 1) send 100% of their transactions to `0x4b08…9cd`. This confirms an operator with at least two EOA "gas wallets" controlling a single arbitrage contract. The likely reasons for multiple signers:

- **Gas isolation**: Each signer has its own ETH balance for gas, preventing a single low-balance event from halting all operations
- **Nonce management**: Parallel signers can submit transactions without nonce conflicts
- **Risk segregation**: If one signer is flagged or blacklisted, the other continues operating
- **Operational continuity**: Wallet 1's observation window (Apr–May 2026) overlaps with this wallet's (Feb–May 2026), confirming both were active simultaneously

### 2.2 Transaction cadence

The bot exhibits a more dispersed cadence than Wallet 1. Median inter-block gap is 150 blocks (~30 minutes), compared to Wallet 1's 57 blocks (~11.4 minutes). The distribution shows:
- 17.0% within 1–5 blocks (burst firing)
- 11.1% within 6–20 blocks
- 28.2% gaps of 500+ blocks (extended waits)

This wider gap distribution suggests this signer is used for less frequent or lower-priority opportunities. March 2026 dominates with 638 transactions (63.8% of all activity), while February had only 56 and April 129. This extreme concentration in March may correlate with a specific market event or strategy adjustment.

### 2.3 Hourly distribution

Activity is spread across all 24 hours (UTC) with no significant human-timezone bias: range is 28–63 txs per hour. The slight peak at hour 22 (63 txs) and trough at hour 00 (28 txs) are within normal variance. The bot operates continuously — confirming automated execution with no manual oversight.

### 2.4 Protocol interactions

Identical profile to Wallet 1:
- **WETH** (100%): Every transaction
- **Uniswap V3** (86.2%): Primary liquidity venue
- **Uniswap V2** (69.1%): Secondary venue
- **Lido** (1.4%, 14 txs): Occasional stETH/WETH arbitrage
- **Rocket Pool** (0.1%, 1 tx): Single rETH arbitrage

The V2/V3 split is slightly different from Wallet 1 (which had V3=92%, V2=87.9%), suggesting the two signers may target slightly different pool sets or the routing algorithm evolved between the two observation windows.

---

## 3. Strategy inference

### 3.1 Primary strategy: Cross-AMM cyclic arbitrage (Very High confidence)

Identical to Wallet 1. The bot exploits price discrepancies between Uniswap V2 and V3 pools:
1. Start with WETH in actor contract
2. Swap WETH → Token X on the cheaper venue
3. Swap Token X → WETH on the more expensive venue
4. Capture the spread minus gas

95.6% of transactions match the `arbitrage_from_cycle_and_route` rule (cyclic path detected), while 4.4% use the `operating_contract_profit_arbitrage` rule (profit at the contract level via multi-hop routing).

### 3.2 Profit distribution

The profit profile is thin-margined:
- 955/1,000 transactions are structurally profitable (before gas)
- 573 transactions (57.3%) earn $0.01–$0.10
- 325 (32.5%) earn $0.10–$0.50
- Only 19 (1.9%) earn >$1.00
- Max single-trade profit: $71.54 (outlier)
- 45 transactions show $0 or negative structural profit

After gas, the picture worsens. Total structural profit ($247.28) barely exceeds total gas ($218.75), leaving ~$28.53 net. The median gas cost ($0.07) is low, but the max ($63.50) is extreme — likely a gas spike event. Most transactions are profitable individually, but the aggregate margin is razor-thin (11.5% net margin on gross).

### 3.3 Comparison to Wallet 1

| Metric | Wallet 1 | Wallet 4 |
|--------|----------|----------|
| Window | 33 days | 91.5 days |
| Gross profit | $517.58 | $247.28 |
| Gas cost | $422.83 | $218.75 |
| Net profit | $94.76 | $28.53 |
| Daily net | $2.87 | $0.31 |
| Cyclic arb % | 82.5% | 95.6% |
| Median gap | 57 blocks | 150 blocks |
| Win rate (structural) | 94.4% | 95.5% |

Wallet 4 is less profitable despite a higher win rate, suggesting it targets lower-value opportunities with wider timing. The two wallets together form a complementary operation: Wallet 1 for higher-value, time-sensitive opportunities; Wallet 4 for marginal, lower-priority ones.

---

## 4. Technical observations

### 4.1 Smart contract architecture

Identical to Wallet 1: actor contract `0x4b08…9cd` uses Uniswap V3 swap callbacks for atomic multi-hop execution. The contract design is confirmed unchanged across both signers.

### 4.2 Gas and priority fee behavior

Priority fees span a massive range: 200,130 wei (~0.2 Gwei) to 124.7 Gwei, with a median of 34.5M wei (~34.5 Gwei). This is significantly higher than Wallet 1's median of 11 Gwei, suggesting this signer is either:
- Operating during higher-competition periods
- Targeting opportunities that require faster inclusion
- Or the market gas environment shifted between the two observation windows

The max gas cost of $63.50 is an extreme outlier (Wallet 1's max was lower). This single transaction likely consumed the profit of dozens of smaller trades.

### 4.3 Call depth and routing

Call depth peaks at 7 (297 txs, 29.7%) and 5 (213 txs, 21.3%), with the range spanning 2–11. This is consistent with Wallet 1's profile. Median 9 contracts per transaction (mean 8.7, max 21) confirms multi-pool routing with moderate complexity.

### 4.4 Structural motifs

- **LinearTransfer** (1,000): Every transaction has a linear token movement
- **CyclicArbitrage** (956): Closed-loop arbitrage cycle
- **StructuralMultiHopExchange** (44): Complex multi-pool routing

The 44 multi-hop transactions that don't match cyclic arbitrage use the `operating_contract_profit_arbitrage` rule — these represent more complex routing paths where profit is captured at the contract level rather than through a clean token cycle.

---

## 5. Intelligence and actionable insights

### 5.1 Operator infrastructure mapping

This is the most actionable finding: **the same operator controls at least two EOAs (`0xffa0…027e` and `0x1a642f…1919`) through a shared arbitrage contract (`0x4b08…9cd`).** To map the full operation:

1. **Trace the actor contract's deployment**: The deployer address reveals the operator's primary wallet and potentially other contracts.
2. **Search for other signers**: Query for all EOAs that have sent transactions to `0x4b08…9cd`. There may be additional signers beyond these two.
3. **Follow the gas funding**: Both signers receive ETH for gas from somewhere — tracing those funding flows links them to the operator's centralized capital management.
4. **Check the overlapping activity window**: Both wallets were active in April–May 2026. Their per-block timing can reveal coordination patterns (do they ever fire at the same block? Do they alternate?).

### 5.2 Competitive positioning

This operator runs a two-signer MEV setup targeting cross-AMM V2/V3 arbitrage. Combined performance across both wallets (~$123 net profit over ~4 months) places them in the lower tier of MEV searchers. They are likely one of many competitors in this specific niche, operating with thin margins and high volume.

The declining profitability from Wallet 1 ($2.87/day) to Wallet 4 ($0.31/day) may indicate increasing competition in the V2/V3 arbitrage space, compressing margins over time.

### 5.3 For on-chain analysts

- **Clustering heuristic confirmed**: The Wallet 1 report predicted that tracing the actor contract would reveal additional EOA controllers. This wallet confirms that prediction. Any analysis of MEV searcher market share must aggregate activity across all signers controlling the same actor contract.
- **Activity gap correlation**: Wallet 1 had a 7-day dormancy (May 13–21). Check whether Wallet 4 was also inactive during this window to confirm shared infrastructure downtime.

### 5.4 Reproducible heuristics

To find all wallets in this operation:
```
SELECT DISTINCT signer FROM transactions
WHERE tx_to = '0x4b08528d3c0bc46fab2701acef64cd53d6b3f9cd'
```
This single query maps the entire operator's signer set.

---

## 6. Report evaluation and missing analysis

### 6.1 What the source report gets right

The engine's MEV hypothesis at 75% confidence is correct but underconfident (should be 95%+). All signals point unambiguously to an arbitrage bot: 100% actor≠signer, 100% arbitrage intent, 95.6% cyclic arb, 0% token carry, exclusive WETH settlement.

### 6.2 What's missing

- **Cross-signer analysis**: The most critical gap — the report doesn't identify that this wallet shares an actor contract with `0xffa0…027e`. Cross-wallet linking should be a first-class feature.
- **Overlapping window analysis**: Both wallets were active in Apr–May 2026. Did they compete for the same opportunities? Did they coordinate to avoid gas wars with each other?
- **Gas cost attribution**: The $63.50 max gas cost is an outlier that significantly impacts net profitability. Was this a gas spike, a failed priority fee bid, or a large opportunity that justified high gas?
- **Contract source code**: Same gap as Wallet 1 — decompiling `0x4b08…9cd` would reveal the shared routing algorithm.
- **Builder/relay data**: Whether this operator uses Flashbots or private orderflow channels remains unknown.
- **Signer rotation pattern**: Is there a temporal pattern to which signer is used? Does the operator switch signers based on gas conditions, time of day, or opportunity size?
