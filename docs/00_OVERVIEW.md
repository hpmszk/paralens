# 00 — ParaLens Overview: Vision, Product & Architecture

> **⚠ Status (2026-07): partially superseded.** ParaLens is now a two-layer
> product — **transaction engine → wallet analytics**. The protocol/Morpho layer,
> portfolio-level FIFO PnL, and the smart-money leaderboard described below were
> **removed**; see [`06_CLEANUP_AND_PNL_PLAN.md`](06_CLEANUP_AND_PNL_PLAN.md).
> Treat sections on those topics as historical.

## 1. The thesis

Every DeFi protocol team is flying with instruments from 2021. They watch **TVL**
and **price** — two lagging, gameable vanity metrics — while the thing that
actually determines whether they live or die happens one layer below, in the raw
transaction flow they cannot read:

- *Who* is actually using the protocol (a handful of sophisticated whales, or
  ten thousand mercenary farmers who leave the day emissions stop)?
- *What* are those users actually doing (real borrow demand, or looped
  wash-farming that inflates TVL and evaporates on a rate change)?
- *When* does something break the pattern (a curator quietly rotating a vault
  into a risky market; smart money exiting 36 hours before everyone notices)?

The data to answer these questions is fully public and sitting on-chain. But raw
chain data is not intelligence. Turning a `debug_traceTransaction` dump into
"Gauntlet's USDC vault just took on $40M of exposure to a thin-liquidity
collateral, and three of your top-10 suppliers started withdrawing" requires a
correct, deterministic, economically-honest reconstruction pipeline. That
pipeline is the moat, and it is what ParaLens has already built.

**ParaLens is the on-chain intelligence layer for DeFi protocol teams.** It is
not another dashboard. It is a specialized engine that answers the three
questions above with numbers a team can trust enough to act on.

## 2. Why now, why us

- **The pain is real and current.** Morpho's own governance forum is full of
  threads on curator risk, market deprecations, reward programs, and a proposed
  governance dashboard — sophisticated people already doing this analysis by
  hand. (See the market read in [`0-Final.md`](0-Final.md).)
- **The category is mispriced.** Dune/Nansen/Etherscan give raw data or generic
  labels. Nobody sells *protocol-team-grade* intelligence that is
  reconciliation-verified against chain state. That correctness bar is where
  most tools quietly break (Transfer-event-only PnL, phantom flash-loan
  positions, unsellable-token phantom gains).
- **The hard 80% is done.** The transaction engine (L0→L6, ~42k lines, no
  cycles) and the wallet layer (six archetypes, FIFO PnL, sellability haircut,
  reconciliation truth-core) already exist and are strong. The missing piece is
  the **protocol aggregation layer** on top — the actual product surface.

Without that top layer, we have *infrastructure with no product*. The entire
purpose of this documentation set is to make that top layer concrete and to keep
the two layers beneath it honest.

## 3. The product: transaction → wallet → protocol

ParaLens is one intelligence stack expressed at three grains. Each layer is a
pure function of the layer below it, which is what makes the whole thing
testable, cacheable, and trustworthy.

```
                         ┌─────────────────────────────────────────────┐
   PROTOCOL (product)    │  "What is happening in Morpho?"               │
   aggregate all wallets │  • Real usage & flow intelligence             │
   touching a contract   │  • Smart money & top-wallet activity          │
   set → team-grade      │  • (later) deviation / early-warning signals  │
   answers               └───────────────▲─────────────────────────────┘
                                          │ groups & ranks
                         ┌────────────────┴─────────────────────────────┐
   WALLET (intelligence) │  "Who is this address and are they good?"     │
   roll per-tx ledgers   │  • 6 scored archetypes  • MEV signals         │
   up per address →      │  • FIFO PnL + sellability haircut (real, not  │
   behavior + PnL        │    phantom)  • reconciliation vs chain truth  │
                         └────────────────▲─────────────────────────────┘
                                          │ classifies each tx
                         ┌────────────────┴─────────────────────────────┐
   TRANSACTION (engine)  │  "What actually happened in this tx?"         │
   trace → economic      │  L0 reconstruct → L1 evidence → L2 ledger →   │
   ledger + classified   │  L3 structure → L4 motifs → L5 intent →       │
   intent                │  L6 economics (USD, PnL, costs)               │
                         └───────────────────────────────────────────────┘
                                          ▲
                                    Ethereum trace / logs / tx
```

- **Layer 1 — Transaction engine** (`crates/core`, today `src/`). One async entry
  point, `analyze_transaction()`, turns a tx hash into a `TransactionAnalysis`:
  normalized movements, a token-value-flow graph, structural primitives, motifs,
  a single `IntentKind`, and transaction-local economics. Deterministic and
  offline-testable — the only RPC seam is L0. **Detail: [`01_TRANSACTION_ENGINE.md`](01_TRANSACTION_ENGINE.md).**
- **Layer 2 — Wallet intelligence** (target `crates/wallet`, today
  `src/presentation/report`, `src/position_accounting`, `src/reconciliation`).
  Fetches every tx an address touched, classifies each with the engine, and
  aggregates into six scored archetypes, MEV signals, and — critically —
  **provably-correct PnL** (FIFO lots + a sellability haircut so phantom gains
  don't poison the smart-money ranking), continuously reconciled against
  on-chain `balanceOf`. **Detail: [`02_WALLET_INTELLIGENCE.md`](02_WALLET_INTELLIGENCE.md).**
- **Layer 3 — Protocol intelligence** (`crates/protocol`, the product). Treats a
  protocol as its **set of contracts**, captures every transaction touching them,
  reuses the wallet layer per actor, and rolls it up into the two v1 features:
  **Real Usage & Flow Intelligence** and **Smart Money & Top Wallets**.
  **Detail: [`03_PROTOCOL_INTELLIGENCE_MORPHO.md`](03_PROTOCOL_INTELLIGENCE_MORPHO.md).**

## 4. Why the layering is the moat (not a nice-to-have)

Three engineering decisions make ParaLens defensible and are worth stating as
first principles:

1. **Trace-level reconstruction, not Transfer-event scraping.** Native ETH,
   internal transfers, WETH deposit/withdraw, and Uniswap V4 internal accounting
   never appear as ERC-20 `Transfer` logs. Competitors that scrape logs are
   silently wrong on exactly the sophisticated flows that matter. ParaLens reads
   the trace (L0), so the ledger is complete.
2. **Atomic, per-transaction classification.** A flash loan processed
   transfer-by-transfer looks like a 10M acquisition and a 10M disposal (a
   phantom position). ParaLens nets the whole transaction into one `IntentKind`
   before any PnL is computed. This is why the numbers survive contact with MEV,
   arbitrage, and leveraged loops.
3. **Reconciliation is the test oracle.** The chain is a free, perfect source of
   truth: computed balance must equal on-chain `balanceOf` at every block. Any
   drift is a defect *and* a prioritized backlog item. This converts "we think
   our PnL is right" into "it provably matches chain state" — and trust is the
   entire product. A smart-money list that is visibly wrong twice gets churned.

(The full reasoning is in [`PMF_DEFI_PROTOCOLS.md`](PMF_DEFI_PROTOCOLS.md) §"PnL
Layer"; it is now load-bearing product doctrine, captured in
[`02_WALLET_INTELLIGENCE.md`](02_WALLET_INTELLIGENCE.md).)

## 5. Launch target: Morpho, and only Morpho

We launch narrow. Morpho is the ideal wedge:

- **A clean contract model.** Morpho Blue is a single **singleton** contract
  (`0xBBBBBbbBBb9cC5e90e3b3Af64bdAF62C37EEFFCb`) with market-id-indexed events;
  MetaMorpho vaults are standard ERC-4626. "Protocol = contract set" is trivially
  well-defined, which makes protocol-scoped aggregation clean.
- **Structural information asymmetry.** Morpho's value lives in **curators**
  (Gauntlet, Steakhouse, Re7…) allocating depositor capital across isolated Blue
  markets. Who is supplying/borrowing, which markets are hot, whether smart money
  is entering or fleeing a curator's vault — this is exactly protocol-team-grade
  intelligence that TVL cannot express.
- **Active, paying-capable audience.** Morpho has an active governance cadence
  and sophisticated stakeholders (the DAO, curators, the Morpho Association) who
  already do this analysis manually.

Everything protocol-specific is isolated behind a `ProtocolDefinition` so adding
Aave/Compound/Uniswap later is additive, not a rewrite. But the near-term
mandate is: **make Morpho excellent first.**

## 6. Architecture: a modular monorepo

ParaLens is a single Cargo workspace with crate boundaries that enforce the
transaction → wallet → protocol dependency direction (already an acyclic DAG in
the code, so extraction is mechanical rather than a redesign).

```
paralens/                       # workspace root
  crates/
    core/      paralens-core     # transaction engine: L0..L6, registry,
                                 #   pricing, economic_valuation, datastore,
                                 #   presentation::{tx_report, economic}
    wallet/    paralens-wallet   # (dep: core) wallet_query, position_accounting,
                                 #   reconciliation, presentation::report, profile
    protocol/  paralens-protocol # (dep: wallet, core) ProtocolDefinition,
                                 #   protocol-scoped aggregation + report  ← THE PRODUCT
  apps/
    cli/       paralens-cli      # bins: paralens (tx), fetch_wallet, reconcile, morpho
    server/    paralens-server   # HTTP API + protocol endpoints
```

**Current reality (2026-07):** the workspace root exists and declares one member,
`crates/protocol`, which today holds only a `ProtocolDefinition` type stub. The
core + wallet code still lives in the root `paralens` crate under `src/`. The
sequenced extraction and the exact gap list are in
[`04_ARCHITECTURE_AND_ROADMAP.md`](04_ARCHITECTURE_AND_ROADMAP.md).

Design rules for the monorepo:

- **Dependencies point down only:** protocol → wallet → core. No back-edges.
- **The only RPC seam is L0** (`ChainProvider`). Everything above L0 is pure and
  offline-testable via `FixtureProvider`.
- **The registry is enrichment, never a gate.** Structural classification works
  with an empty registry; the registry *upgrades* structural motifs to named
  protocol claims (e.g. `StructuralExchange` → `ProtocolSwap`, a Morpho
  `Supply` log → `LendingDeposit`).
- **Correctness first, boundaries second.** Extraction into separate crates is
  incremental and always-green; we never break the build or weaken a fixture to
  land a boundary.

## 7. Business model & positioning

**Positioning (one line):**
> Most dashboards show you TVL and basic numbers. ParaLens shows you **who** is
> actually using your protocol, **what** they're doing, and **when** something
> unusual starts happening — with clear, reconciliation-verified intelligence
> instead of raw data.

**What Morpho gets in v1:**

| Feature | Deliverable | Why it matters |
|---------|-------------|----------------|
| Smart Money & Top Wallets | Ranked table of top actors by real (sellable) PnL & volume, with archetype (whale / farmer / MEV / liquidator) and position quality; flagged & infra addresses excluded | Know who your real power users are vs. mercenary farmers and bots |
| Real Usage & Flow Intelligence | Daily supply/borrow/repay/withdraw/liquidate volume, unique actors, token inflow/outflow, top markets by `marketId`, new-vs-returning wallets | Move from "$X TVL" to "*this* is how the protocol is actually used" |
| *(deferred)* Deviation signals | Alerts when activity leaves the learned baseline | Early-warning system — needs historical baselines, so it lands after v1 |

**Delivery shape (v1):** a `morpho` CLI + a protocol endpoint on the server that
emits a `protocol_intel.json` + CSV bundle (mirroring the existing wallet report
bundle), rendered through the shared dashboard design system
([`WALLET_DASHBOARD_DESIGN.md`](WALLET_DASHBOARD_DESIGN.md)). Sold as a
paid pilot to the Morpho DAO / curators / Association, then converted to a
recurring protocol-intelligence subscription. The pricing and go-to-market
scaffolding from the earlier UNI/DAO exploration ([`PMF.md`](PMF.md)) transfers
directly.

## 8. Roadmap (engineering-anchored)

| Phase | Outcome | Detail |
|-------|---------|--------|
| **P0 — Cleanup** | Remove off-direction code (`tripwire`, agent-debug), archive scratch, keep tree green | [`04`](04_ARCHITECTURE_AND_ROADMAP.md) §Cleanup |
| **P1 — Workspace** | Extract `core` and `wallet` crates in dependency order, always-green | [`04`](04_ARCHITECTURE_AND_ROADMAP.md) §Extraction |
| **P2 — Morpho foundation** | MetaMorpho vault entries + ERC-4626 relations + `contracts_by_protocol` resolver + corpus fixtures (supply/borrow/liquidate) | [`03`](03_PROTOCOL_INTELLIGENCE_MORPHO.md) §Foundation |
| **P3 — Protocol layer** | `ProtocolDefinition` from registry, protocol-scoped query, features 1 & 2, `morpho` bin + endpoint | [`03`](03_PROTOCOL_INTELLIGENCE_MORPHO.md) §Aggregation |
| **P4 — Deviation (deferred)** | Historical baselines + anomaly signals, time-series storage | out of v1 scope |

## 9. Glossary

| Term | Meaning |
|------|---------|
| **Motif** (`MotifKind`, L4) | A scope-local structural/semantic pattern (e.g. `ProtocolSwap`, `LendingDeposit`, `CyclicArbitrage`). |
| **Intent** (`IntentKind`, L5) | The single transaction-level classification (e.g. `Swap`, `Borrow`, `MevBundle`). |
| **TVFG** | Token-Value-Flow Graph (L2): per-address, per-asset signed lane deltas over the tx. |
| **Actor / subject** | The elected economic beneficiary of a tx (often ≠ the signer, e.g. MEV bots, smart accounts). |
| **Archetype** | A scored wallet behavior hypothesis (MEV searcher, liquidator, retail, treasury, aggregator router, exploiter). |
| **Sellability haircut** (G3) | Discount applied to open-holding marks (never cost basis) so illiquid/phantom tokens don't inflate PnL. |
| **Reconciliation** (G0) | Proving computed balances equal on-chain `balanceOf`; drift = defect + backlog. |
| **`marketId`** | Morpho Blue's `bytes32` identifier for an isolated (loan, collateral, LLTV, oracle, IRM) market. |
| **Curator** | The manager of a MetaMorpho vault who allocates depositor funds across Blue markets. |
| **THE RULE** | Every classification fix lands a corpus fixture in the same change; the corpus only grows. |
