# On-Chain Intelligence Report

**Subject:** `0xa708daaffa8e54103754736b5514f93847cc9cae`
**Chain:** Ethereum Mainnet
**Window:** 2026-06-08 to 2026-06-17 (83 transactions, ~9.2 days)
**Primary signer:** `0x5af38735b215b00aa7c9f93fed7ee415cecb36e1`
**Classification:** ETH Distribution Contract — Multi-Signer Payout Mechanism (High Confidence)

---

## 1. Executive summary

This wallet is the most structurally minimal of all wallets analyzed in this series. It is a smart contract that does exactly one thing: receive function calls from 3 authorized EOA signers and distribute ETH to external addresses. Zero protocols. Zero ERC-20 tokens. Zero swaps. Zero arbitrage. Just ETH moving out.

Over 9.2 days, 83 transactions were executed by 3 signers calling the contract address (`0xa708da...9cae`). Every single transaction targets the contract itself — the signers invoke functions that trigger ETH outflows to recipients. 64 transactions (77.1%) result in ETH transfers with the `closed_outflow_transfer` rule, while 18 transactions (21.7%) are `non_economic` — function calls that don't move value (likely administrative operations, configuration updates, or recipient list management). One transaction reverted.

The contract distributed approximately $659.73 worth of ETH across 64 transfer transactions, with $81.39 spent on gas. The median gas cost is only $0.03 (most transfers are extremely cheap), but the mean is $0.98, pulled up by the initial deployment/setup transactions costing up to $6.67.

This is almost certainly a payment splitter, reward distributor, or payroll contract recently deployed in early June 2026 and actively distributing ETH to recipients in scheduled batches.

---

## 2. Behavioral analysis

### 2.1 Contract architecture

The most critical structural observation: **every transaction's `tx_to` is the wallet itself** (`0xa708da...9cae`). This means the wallet IS a smart contract, and the 3 "signers" are external EOAs calling its functions. The actor always equals the signer (0% actor≠signer) because the signers are directly invoking the contract — there's no intermediary routing.

The contract touches exactly 3 addresses per transaction (median and near-max): the signer, the contract itself, and the recipient. This is the simplest possible distribution pattern: signer calls contract → contract sends ETH → recipient receives.

### 2.2 Signer hierarchy

Three EOAs control this contract:

| Signer | Transactions | Share |
|--------|-------------|-------|
| `0x5af387...cb36e1` | 56 | 67.5% |
| `0xe3da36...eb5f17` | 15 | 18.1% |
| `0x3e37f4...ea65d0` | 12 | 14.5% |

The primary signer handles two-thirds of all transactions. The secondary signers may represent backup operators, team members with signing authority, or automated systems that alternate with the primary. All three signers have identical behavioral patterns — they call the same contract, trigger the same ETH outflows, and use the same gas profiles.

### 2.3 Activity cadence

Activity is concentrated in two bursts with a 6-day gap:

**Burst 1 (June 8–9):** 38 transactions across 2 days. June 8 leads with 20 txs, dominated by NonEconomic intents (contract setup/configuration). June 9 follows with 18 txs, mostly SimpleTransfer (ETH distributions). This pattern suggests the contract was configured on June 8 and began distributing on the same day.

**Gap (June 10–14):** Complete silence for 5 days.

**Burst 2 (June 15–17):** 45 transactions across 3 days. June 15 peaks at 29 txs (the most active day), then 8 txs each on June 16 and 17. This second burst is entirely Transfer-dominated — the contract is now fully operational and distributing ETH.

Weekday distribution: Monday 49 txs, Tuesday 26 txs, Wednesday 8 txs. All activity occurs Mon-Wed, consistent with business-day operations.

### 2.4 Burst cluster analysis

14 burst clusters (≥3 txs within 50 blocks) confirm that distributions happen in rapid batches rather than individual transfers. The largest clusters contain 10 transactions within 50 blocks (~10 minutes), suggesting the signer submits a batch of distribution calls in quick succession.

The dominant intent in early clusters is NonEconomic (setup), while later clusters are SimpleTransfer (active distribution). This temporal progression from configuration to operation is a strong signal that this is a newly deployed contract.

---

## 3. Strategy inference

### 3.1 Primary function: Scheduled ETH distribution (Very High confidence)

The wallet has one purpose: distribute ETH to multiple recipients. The evidence is unambiguous:

- 100% of transactions target the contract itself (function calls, not direct transfers)
- 64/83 transactions trigger ETH outflows with `closed_outflow_transfer` rule
- Zero token inflows (ETH enters the contract via direct deposits or during deployment, not via function calls)
- Zero protocol interactions — no DeFi, no DEX, no bridges
- 3 authorized signers with a clear hierarchy

### 3.2 NonEconomic transactions: Contract administration (High confidence)

The 18 NonEconomic transactions (21.7%) move no value. These likely represent:
- Initial contract configuration (setting recipient lists, amounts, schedules)
- Administrative functions (pausing, updating parameters, adding/removing recipients)
- Access control management (authorizing the 3 signers)

The concentration of NonEconomic transactions on June 8 (the first active day) and June 15 (the start of the second burst) supports this interpretation — the contract is configured before each distribution campaign.

### 3.3 Possible use cases

Given the behavioral fingerprint, this contract is most likely one of:

1. **Payroll/team payment contract**: A small organization using a multisig-like contract to distribute ETH salaries or payments to team members. The 3-signer setup and business-day-only activity support this.

2. **Reward/airdrop distributor**: A protocol or project distributing ETH rewards (staking yields, referral bonuses, validator rewards) to a recipient list. The batch distribution pattern fits.

3. **Mining/staking pool payout**: A staking pool distributing ETH rewards to delegators. The regular batch cadence and ETH-only profile match.

4. **Escrow/settlement contract**: A contract releasing held ETH to counterparties upon signer authorization.

The 3-signer architecture most strongly suggests **use case 1 or 2** — a small team or project with shared signing authority distributing funds.

---

## 4. Technical observations

### 4.1 Extreme simplicity

This is the simplest wallet in the analysis series across every metric:

| Metric | Wallet 6 | Series average |
|--------|----------|----------------|
| Protocols | 0 | ~10 |
| Unique tokens | 1 (ETH) | ~50 |
| Max call depth | 1 | ~10 |
| Contracts/tx | 3 | ~7 |
| Intent types | 3 | ~7 |

The max call depth of 1 means the contract makes a single external call (the ETH transfer) with no further nesting. This is the minimal possible smart contract interaction — a signer calls a function, the function sends ETH, done.

### 4.2 Gas profile

Total gas: $81.39 across 83 transactions. The bimodal distribution is notable:
- **Median $0.03**: Most transfers are extremely gas-efficient — likely a simple `transfer()` or `send()` call
- **Mean $0.98**: Pulled up by setup transactions
- **Max $6.67**: The most expensive transactions are likely contract initialization or complex administrative functions

The low median gas cost ($0.03) is unusually cheap even for simple ETH transfers, suggesting the contract's transfer function is highly optimized — possibly using assembly-level `CALL` rather than Solidity's higher-level transfer methods.

### 4.3 Structural motifs

Only 3 motifs appear:
- **ClosedValueFlow** (64): Every ETH transfer is a closed-loop value flow — ETH enters the contract (from its balance) and exits to a recipient with no intermediate steps or value leakage.
- **— (none)** (18): The NonEconomic transactions have no structural motif — they don't move value at all.
- **TransactionReverted** (1): A single failed transaction on the first day, likely a deployment or configuration error.

### 4.4 Value flow

Net USD outflow: -$659.73 across 82 non-reverted transactions. All value moves in one direction — outward. The contract has no inflows visible in this dataset, meaning its ETH balance was loaded before the observation window (via direct ETH deposit to the contract address, or funded during deployment).

Individual transaction values are small: 74 transactions have net value between $0 and -$10, while 8 transactions fall in the -$10 to -$50 range. No single distribution exceeds $50. This is a small-scale operation — likely distributing modest amounts to many recipients.

---

## 5. Intelligence and actionable insights

### 5.1 For on-chain analysts

- **Contract ABI recovery**: Decompile `0xa708da...9cae` to understand its function signatures. The NonEconomic transactions will reveal administrative functions (setRecipients, setAmounts, pause, unpause). The Transfer transactions will show the distribution function.
- **Deployer tracing**: Who deployed this contract? The deployer's address links to the operating entity and potentially reveals their broader wallet infrastructure.
- **Recipient mapping**: The 64 ETH transfer destinations reveal who this contract pays. Mapping these addresses (are they EOAs? Other contracts? Exchange deposit addresses?) immediately classifies the use case.
- **Funding source**: How was the contract's ETH balance loaded? Tracing inbound ETH to `0xa708da...9cae` reveals the funding entity — which may be a treasury, exchange, or another contract.

### 5.2 For compliance and AML

- **Low risk profile**: This is a transparent, deterministic distribution contract. All operations are simple ETH transfers with no mixing, no token swaps, no cross-chain activity, and no protocol interactions. The 3-signer governance adds an accountability layer.
- **Known entities**: Cross-referencing the 3 signer addresses with known entities (exchanges, projects, DAOs) would immediately identify the operator.
- **Small scale**: $659 total distributed over 9 days is not material for AML concerns. However, this could be a test phase before scaling up.
- **Address `0x95222290...bafe5`** appears in the registry with 3 hits — this is a known **Flashbots builder address** (the fee recipient for Flashbots-built blocks). Its appearance suggests some of these transactions were included in Flashbots bundles, or the contract interacts with MEV infrastructure. This is a minor but notable signal.

### 5.3 Fingerprinting heuristics

To identify similar distribution contracts:
1. Filter for contracts where 100% of transactions have `tx_to == contract_address`
2. Check for 0 protocol interactions and ETH-only token flows
3. Verify multiple unique signers (≥2) calling the same contract
4. Confirm `closed_outflow_transfer` as the dominant matched rule
5. Look for business-day-only activity patterns (Mon-Fri concentration)
6. Check for NonEconomic transactions ≥10% (administrative overhead)

### 5.4 Cross-wallet links

None of the 3 signer addresses (`0x5af387...`, `0xe3da36...`, `0x3e37f4...`) match any signer or actor from Wallets 1–5. This wallet operates independently from the other entities in this analysis series.

The contract address `0xa708da...9cae` does not appear in any other wallet's transaction history, registry candidates, or actor/signer data. This is an isolated operation.

---

## 6. Report evaluation and missing analysis

### 6.1 What the source report gets right

The engine's "Retail / discretionary trader" hypothesis at 55% is incorrect. This is not a retail wallet — it's a smart contract called by 3 signers. The "no MEV structural motifs" and "simpler contract touch sets" evidence used to support the retail hypothesis are technically accurate but misinterpreted — they reflect a purpose-built distribution contract, not a simple user wallet.

The "MEV Searcher" hypothesis at 40% is also wrong despite the "100% one tx per block" and "14 burst clusters" supporting evidence. These signals arise from batch distribution operations, not MEV searching.

The correct hypothesis — "ETH distribution contract / payment splitter" — is not in the engine's hypothesis set. The "Treasury / operational wallet" hypothesis at 15% is the closest but underconfident. This wallet's defining characteristic is that it IS a contract being called by external signers, which fundamentally changes the interpretation of every behavioral signal.

### 6.2 What's missing

- **Recipient analysis**: This is the single most critical gap. Where do the 64 ETH transfers go? Are they going to unique addresses or repeated recipients? This immediately reveals whether it's a payroll (few recipients, regular payments), airdrop (many recipients, one-time), or pool payout (many recipients, proportional).
- **Contract source code**: The contract's Solidity source (or decompiled bytecode) would reveal its complete functionality — access control, distribution logic, recipient management.
- **Inbound ETH tracing**: How was the contract funded? The total ETH distributed ($659.73 + gas) must have come from somewhere.
- **Temporal continuation**: The wallet is only 9.2 days old. Is it still active after the observation window? Has distribution volume increased?
- **Signer coordination**: Do the 3 signers operate at different times? Is there a temporal pattern (signer A for morning distributions, signer B for evening)? Or do they require multi-sig consensus?
- **Contract verification**: Is the contract verified on Etherscan? Is it a known contract template (Gnosis Safe, PaymentSplitter from OpenZeppelin, custom)?
- **`0x95222290...bafe5` (Flashbots builder)**: Why does a Flashbots fee recipient appear in this wallet's registry? Were some distributions bundled via Flashbots? This is an unusual signal for a simple payout contract and warrants investigation.
