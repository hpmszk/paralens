## 1. First, classify the wallet archetype

Your engine already classifies transactions. The next layer is classifying the **wallet itself** based on the aggregate behavior.

```text
Wallet Archetype
├── MEV Searcher
│   ├── Cross-DEX arbitrage
│   ├── Aggregator routing
│   ├── Sandwich (future)
│   ├── Liquidation searcher
│   └── JIT liquidity
├── Trader
│   ├── Swing trader
│   ├── High-frequency swapper
│   ├── Long-tail token sniper
│   └── Airdrop farmer
├── Infrastructure
│   ├── Protocol treasury
│   ├── Multisig
│   ├── Bridge relayer
│   └── Market maker
├── DeFi Power User
│   ├── Leveraged looping
│   ├── Yield optimizer
│   ├── LP manager
│   └── Liquid staking rotation
└── Unknown / Mixed
```

The AI should first answer:

> **"What kind of actor is this?"**

Everything after that depends on the answer.

---

## 2. Have modular report sections

Think of reports as Lego blocks.

```text
[Universal Header]
    ↓
[Wallet Identity]
    ↓
[Core KPIs]
    ↓
[Behavior Modules]
    ├── MEV module
    ├── Liquidation module
    ├── Arbitrage module
    ├── Treasury module
    ├── LP module
    ├── Airdrop farming module
    └── ...
    ↓
[Anomaly Detection]
    ↓
[Infrastructure Fingerprints]
    ↓
[Counterparty & Protocol Analysis]
    ↓
[Key Events Timeline]
    ↓
[Open Questions / Further Analysis]
```

The AI simply decides which modules to include and which to suppress.

---

## 3. Each archetype should answer different questions

This is where most AI-generated reports fail—they all look structurally identical.

### A. MEV Arbitrage Bot Report

**Headline**

* Identity.
* Confidence score.
* Primary strategy.
* Time period.

**Sections**

1. Executive Summary.
2. Arbitrage model.
3. Routing infrastructure.
4. Execution characteristics.
5. Profitability & gas efficiency.
6. Major arbitrage events.
7. Counterparty / protocol usage.
8. Behavioral fingerprint.
9. Similar wallets / clustering.
10. Intelligence assessment.

**Questions the report should answer**

* How does it make money?
* What opportunities does it exploit?
* Is it using Flashbots/private orderflow?
* Does it operate continuously or in bursts?
* What is its competitive edge?

---

### B. Liquidation Bot Report

The focus completely changes.

**Sections**

1. Lending protocols monitored.
2. Liquidation trigger conditions.
3. Borrower profiles.
4. Capital deployment patterns.
5. Flash loan dependencies.
6. Success rate and competition.
7. Largest liquidation events.
8. Risk appetite.
9. Infrastructure characteristics.
10. Wallet fingerprint.

**Key questions**

* Which protocols does it target?
* Does it specialize in Aave? Morpho? Compound?
* Is it first-to-liquidate or opportunistic?
* Does it use flash loans or permanent capital?
* How often does it lose liquidation races?

---

### C. Swap Aggregator / Routing Bot

**Sections**

1. Asset universe.
2. Aggregator preference analysis.
3. Route complexity.
4. Token flow network.
5. Long-tail token handling.
6. Settlement asset analysis.
7. Gas optimization patterns.
8. Execution cadence.
9. Potential hidden arbitrage.
10. Infrastructure assessment.

The current report you showed is actually very close to this archetype.

---

### D. Smart Money / Alpha Wallet

This is likely a high-value customer segment.

**Sections**

1. Investment style.
2. Sector allocation.
3. Entry/exit timing.
4. Conviction analysis.
5. Win/loss patterns.
6. Historical performance.
7. Wallet evolution.
8. Copy-trading candidates.
9. Network relationships.
10. Intelligence summary.

The key question becomes:

> "Should I pay attention to this wallet?"

---

## 4. Make the AI generate a hypothesis, then defend it

This is important. Instead of:

> "Here are 20 metrics."

The report should start with:

```text
Primary hypothesis:
This wallet is an automated cross-DEX arbitrage searcher using a
controller/executor architecture and aggregator-based routing.

Confidence: 91%

Evidence:
✓ 82.8% aggregator-routed swaps.
✓ Exactly one transaction per block.
✓ Signer/actor separation.
✓ 999 transactions over 50 days.
✓ WETH settlement in 93.9% of transactions.
✓ Multiple burst execution clusters.
```

Then every later section exists to either support or weaken that hypothesis.

---

## 5. Create a library of "behavior modules"

This is probably the most scalable architecture for Paralens.

```rust
trait ReportModule {
    fn applicable(wallet: &WalletSummary) -> bool;
    fn priority(wallet: &WalletSummary) -> u8;
    fn render(context: &ReportContext) -> Section;
}
```

Example modules:

* ExecutiveSummaryModule
* MEVInfrastructureModule
* ArbitragePatternModule
* LiquidationAnalysisModule
* SwapRoutingModule
* TreasuryFlowModule
* FlashLoanAnalysisModule
* LPBehaviorModule
* AirdropFarmerModule
* CounterpartyClusteringModule
* AnomalyDetectionModule
* RiskAssessmentModule
* SimilarWalletsModule
* FutureMonitoringModule

The AI simply receives:

* The raw transaction CSV.
* Your engine's classified transaction objects.
* Wallet-level aggregate metrics.
* Candidate wallet archetypes.
* Available report modules.

And its task is:

> "Select the most relevant modules, order them by importance, generate a coherent intelligence report, and avoid sections that are not applicable."

---

## 6. The output should resemble an intelligence dossier, not an analytics dashboard

Personally, I would model it after how intelligence analysts write profiles:

```text
WALLET INTELLIGENCE DOSSIER
──────────────────────────────────

Identity
- Probable actor type: Cross-DEX MEV searcher
- Confidence: 91%
- Observation period: Apr 23 – Jun 11, 2026
- Transactions analyzed: 1,000

Executive Assessment
This wallet exhibits all major characteristics of an automated
aggregator-routed arbitrage system...

Primary Behavioral Characteristics
...
Infrastructure Fingerprint
...
Key Events
...
Operational Strengths & Weaknesses
...
Open Intelligence Gaps
...
Recommended Follow-up Collection
...
```