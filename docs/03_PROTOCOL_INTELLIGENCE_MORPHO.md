# 03 — Protocol Intelligence: Morpho (engine/registry reference)

> **Product framing, buyer map, sellable surfaces, pricing, and the v2 report
> schema now live in [`05_MORPHO_PRODUCT_SPEC.md`](05_MORPHO_PRODUCT_SPEC.md).**
> This document remains the engine-side reference: event→intent mapping,
> `ProtocolDefinition`, and the registry/aggregation internals that surface 05
> is built on.

> **What is actually happening inside Morpho — who, what, and (later) when
> something breaks the pattern.**
> This is the top of the stack and the actual product. It treats a protocol as
> its **set of contracts**, captures every transaction touching them, reuses the
> wallet layer per actor, and rolls it up into team-grade answers.

- **Crate:** `paralens-protocol` ([`crates/protocol/`](../crates/protocol/)) —
  depends on `paralens-wallet` + `paralens-core`.
- **Status:** foundation stub today (`ProtocolDefinition` type only). This doc
  specifies the full v1 and the exact build path.
- **v1 features:** (1) Smart Money & Top Wallets, (2) Real Usage & Flow
  Intelligence. Deviation signals are **deferred** (need historical baselines).

## 1. Product framing

A protocol team's real questions, and where the answer comes from:

| Question | v1 feature | Powered by |
|----------|-----------|------------|
| Who are my most important users, really? | Smart Money & Top Wallets | wallet archetypes + sellable PnL ranking |
| Are they whales, farmers, MEV bots, or liquidators? | Smart Money & Top Wallets | `build_wallet_intel` archetypes |
| What are users actually *doing* day to day? | Real Usage & Flow Intelligence | per-tx `IntentKind` + `DailyActivity` at protocol grain |
| Which markets/vaults are hot or cooling? | Real Usage & Flow Intelligence | aggregation keyed by `marketId` / vault |
| Is capital flowing in or out, and in what? | Real Usage & Flow Intelligence | token inflow/outflow rollups |
| Did something just deviate from normal? | *(deferred)* Deviation signals | historical baselines (post-v1) |

Positioning: **not** a generic analytics dashboard. It is
reconciliation-verified, actor-aware, phantom-free intelligence for one protocol
at a time — starting with Morpho.

## 2. Understanding Morpho (so the intelligence is correct)

Morpho is a two-layer lending protocol. Getting the model right is what makes the
aggregation meaningful.

### 2.1 Morpho Blue — the immutable primitive

- **A single singleton contract:** `0xBBBBBbbBBb9cC5e90e3b3Af64bdAF62C37EEFFCb`
  (Ethereum mainnet). **Every** market lives inside it; there are no per-market
  contracts.
- **A market** is `(loanToken, collateralToken, LLTV, oracle, IRM)`, immutable
  after creation, identified by a `bytes32` **`marketId`**. Market creation is
  permissionless. The only governance-approved IRM is the AdaptiveCurveIRM
  (`0x870aC11D48B15DB9a138Cf899d20F13F79Ba00BC`).
- **User actions** emit market-id-indexed events on the singleton: `Supply`,
  `Withdraw`, `Borrow`, `Repay`, `SupplyCollateral`, `WithdrawCollateral`,
  `Liquidate` — every event's `topic1` is the `marketId`.

### 2.2 MetaMorpho — the managed vault layer

- **ERC-4626 vaults** built on top of Blue. Depositors get yield-bearing vault
  shares; a **curator** (Gauntlet, Steakhouse, Re7, …) decides which Blue markets
  the vault allocates to, with per-market supply caps, timelocks, and roles
  (owner / curator / allocator / guardian-sentinel).
- **Factory:** `MetaMorphoV1_1Factory` at
  `0x1897A8997241C1cD4bD0698647e4EB7213535c24` — deploys and indexes vault
  instances. One vault ↔ one loan asset.
- **Why this matters for the product:** most depositor value and *most of the
  risk asymmetry* lives at the curator/vault layer. "Which curator is quietly
  rotating into a thin-liquidity market" and "is smart money entering or fleeing
  a specific vault" are the sharpest protocol-team questions, and they are
  invisible in TVL.

### 2.3 The mapping to the engine

| Morpho event | `EventSemantic` | Motif (L4) | Intent (L5) |
|--------------|-----------------|------------|-------------|
| `Supply`, `SupplyCollateral` | `Deposit` | `LendingDeposit` | `LendingDeposit` |
| `Withdraw`, `WithdrawCollateral` | `Withdraw` | `LendingWithdraw` | `LendingWithdraw` |
| `Borrow` | `Borrow` | `Borrow` | `Borrow` |
| `Repay` | `Repay` | `Repay` | `Repay` |
| `Liquidate` | `Liquidation` | `Liquidate` | `Liquidation` |
| MetaMorpho `deposit`/`withdraw` (ERC-4626) | via `Erc4626Share` relation | share mint/burn + `LendingDeposit`/`Withdraw` | `LendingDeposit`/`LendingWithdraw` |

The engine **already** produces the Blue side today (registry entries exist — see
[`01_TRANSACTION_ENGINE.md`](01_TRANSACTION_ENGINE.md) §10). The MetaMorpho/4626
side needs the foundation work in §4.

## 3. Architecture of the protocol layer

```
ProtocolDefinition (morpho_blue + MetaMorpho vaults)   ← from registry
        │  contract set  { Address, … }
        ▼
protocol_activity_query(contracts, from..to)           ← wallet_query, and_to + TraceFilter + LogFilter
        │  every tx touching the contract set
        ▼
analyze_transaction() per tx  ──►  WalletClassifyRowV4   (engine, reused verbatim)
        │
        ├── group by marketId / vault / token / day  ──►  Feature 2: Usage & Flow
        └── group by actor  ──► build_wallet_intel + sellable PnL  ──►  Feature 1: Smart Money
        │
        ▼
protocol_intel.json + CSV bundle   →  dashboard (shared design system)
```

Everything protocol-specific is contained in `ProtocolDefinition` and the
grouping keys. Adding another protocol later is: define its contract set + any
missing registry entries. No engine or wallet changes.

## 4. Foundation (P2): what must land first

These are the registry + resolver gaps that block a correct Morpho product.
(Verified against the current tree; the Blue singleton/events/selectors already
exist — do **not** re-add them.)

1. **MetaMorpho vault contracts.** Seed the top vaults (by TVL) as
   `ContractEntry { protocol: "metamorpho", role: Vault }`, plus the
   `MetaMorphoV1_1Factory` as a `FactoryEntry` so newly-created vaults resolve
   via `resolve_factory_child`. Start with the highest-TVL curators (e.g.
   Steakhouse USDC, Gauntlet USDC Core / ETH Core, Re7 USDC).
2. **ERC-4626 asset relations.** Add `AssetRelation { kind: Erc4626Share }`
   entries for seeded vault share tokens so vault shares resolve to underlying
   value in pricing + reconciliation (`convertToAssets`). The `Erc4626Share` kind
   already exists in `AssetRelationKind` but has zero entries today.
3. **`morpho_blue` / `metamorpho` capabilities.** Add `capabilities:` entries
   (the section currently only covers `uniswap_v3`, `aave_v3`).
4. **`contracts_by_protocol` resolver.** Add
   `RegistryResolverImpl::contracts_by_protocol(protocol) -> Vec<&ContractEntry>`
   plus a `protocol_contracts` index. This is the missing "protocol = contract
   set" lookup that `ProtocolDefinition` is built from. It does **not** exist yet.
5. **Corpus fixtures (THE RULE).** Mint at minimum: a Morpho **supply**, a
   **borrow**, and a **liquidate** under `tests/corpus/lending/morpho_*`, plus a
   MetaMorpho **vault deposit**. Assert `intent_kind` ∈ {`LendingDeposit`,
   `Borrow`, `Liquidation`, `LendingDeposit`}. `cargo test --test corpus` must be
   green including these.
6. **v1 simplification (documented):** markets are keyed by opaque `marketId`.
   Resolving `marketId → (loanToken, collateralToken, LLTV, oracle, IRM)` via the
   `CreateMarket` event or an on-chain read is a **follow-up enrichment**; v1
   groups by raw `marketId` and notes this in output.

## 5. `ProtocolDefinition` (the aggregation target)

[`crates/protocol/src/definition.rs`](../crates/protocol/src/definition.rs). Today
a stub holding just the type; the loader is the first real work.

```rust
pub struct ProtocolId(pub String);          // matches ContractEntry.protocol, e.g. "morpho_blue"

pub struct ProtocolDefinition {
    pub id: ProtocolId,
    pub name: String,
    pub chain_id: u64,
    pub contracts: Vec<Address>,
}
impl ProtocolDefinition {
    pub fn contract_hex(&self) -> Vec<String>;   // lowercase 0x for HyperSync filters
}
```

**To build (P3):** `ProtocolDefinition::from_registry(resolver, ids: &[&str],
chain_id)` that unions `contracts_by_protocol("morpho_blue")` +
`contracts_by_protocol("metamorpho")` into the contract set. (Note a naming
nit to resolve during extraction: `crates/protocol::ProtocolId` is a newtype,
while `registry::types::ProtocolId` is a `String` alias.)

## 6. Protocol-scoped query (P3)

Add `protocol_activity_query(contracts, from..to)` to `wallet_query`, mirroring
`wallet_enrichment_query` but filtered by the **contract set**:

- `TransactionFilter::all().and_to(contracts)` — direct calls to the singleton /
  vaults / bundlers.
- `TraceFilter::and_to(contracts)` — internal calls (routed via aggregators,
  bundlers, or MetaMorpho → Blue).
- `LogFilter` address filter on the contract set — captures event emitters even
  when the tx entered through an unknown router.

The union of these three captures **every tx touching Morpho**, which is exactly
what `and_to` already does for wallets — the builders are the same, pointed at a
contract set instead of an address list. Each captured tx is classified with
`analyze_transaction` verbatim, producing `WalletClassifyRowV4` rows plus the
`marketId`/vault context from the Morpho event schemas.

## 7. Feature 2 — Real Usage & Flow Intelligence

Aggregate the classified rows at **protocol grain** (extend the wallet
`DailyActivity` / `ProtocolAnalysis` / token-flow machinery — do not rebuild):

- **Daily action volume:** supply / borrow / repay / withdraw / liquidate counts
  and USD volume per day (from `IntentKind` + priced deltas).
- **Unique actors per day**, and **new-vs-returning** wallets (first-seen
  tracking across the window).
- **Token inflow/outflow** by asset (net supplied vs withdrawn / borrowed vs
  repaid), USD-priced with the sellability caveat surfaced.
- **Top markets** by `marketId` (supply/borrow volume, active borrowers,
  utilization proxy) and **top vaults** (deposit/withdraw flow, depositor count).
- **Liquidations:** count, seized collateral, penalty, and the liquidator
  identity (which feeds Feature 1).

Output section: `usage` in `protocol_intel.json` + a per-day CSV.

## 8. Feature 1 — Smart Money & Top Wallets

Group activity by **actor** (not signer — the engine's actor election matters
here: MEV/liquidation bots and smart accounts must be attributed correctly), and
for each actor:

1. Run `build_wallet_intel` over their txs (within-window) → archetype + MEV
   signals.
2. Rank by **sellable** PnL (`unrealized_pnl_for_account_sellable`) + realized
   PnL + volume — phantom-free, so honeypot holdings don't win.
3. **Exclude** flagged actors (`registry::flagged` / `flagged_label`) and
   infrastructure (`registry::infra::is_block_builder`, L3
   `is_infrastructure_address`) so the leaderboard is real users, not builders or
   routers.
4. Emit a ranked table: actor, archetype (+ confidence), position quality
   (sellable value vs cost), realized/unrealized PnL, dominant markets/vaults,
   first-seen/last-seen, MEV flags.

Output section: `smart_money` in `protocol_intel.json` + a ranked CSV.
**Trust step:** run `reconcile` on the top N actors — the leaderboard is only
shippable if its top entries reconcile (drift green or classified). This is the
difference between our product and a Dune query.

## 9. Deliverables & interface

- **`morpho` bin** in `apps/cli` (P3): `morpho --report <dir> [--from-block N]
  [--to-block M]` → writes `protocol_intel.json`, `protocol_usage.csv`,
  `protocol_smart_money.csv`, and a dashboard HTML.
- **Server endpoint** (after the bin): a protocol route on `apps/server`
  returning the protocol intel JSON (auth via `API_KEY`, mirroring `/analyze`).
- **Dashboard:** built on the shared design system
  ([`WALLET_DASHBOARD_DESIGN.md`](WALLET_DASHBOARD_DESIGN.md)) — dark analytical
  terminal, every number sourced from the bundle, FIFO/in-window + sellability
  caveats stated, single self-contained inlined file.
- **Bundle shape** mirrors the wallet report bundle so the delivery pipeline and
  dashboard tooling are reused.

## 10. Verification (definition of done for v1)

1. **Foundation:** `cargo test --test corpus` green including the new
   `morpho_*` and MetaMorpho fixtures (engine classifies supply/borrow/liquidate/
   vault-deposit correctly).
2. **End-to-end:** run the `morpho` bin over a committed offline bundle → produces
   usage/flow rollups + a smart-money top-wallets ranking.
3. **Numbers proven:** for the top spot-checked wallets, `reconcile` is green
   (drift == 0 or classified) — the PnL behind the smart-money list matches chain
   state.
4. **Honesty surfaced:** unpriced assets, `marketId`-not-yet-resolved, and
   window-bounded PnL caveats are visible in the output, not hidden.

## 11. Out of scope for v1 (named)

- Feature 3 (deviation / anomaly baselines) — needs historical time-series.
- Protocols beyond Morpho (Aave/Compound/Uniswap) — additive later.
- Full `marketId → (loan, collateral, LLTV, oracle, IRM)` labeling beyond a basic
  resolve.
- Cross-chain (Base/Arbitrum Morpho) — engine is mainnet-priced today.
- Real-time streaming/alerting — v1 is batch report + endpoint.

## 12. Concrete reference addresses (Ethereum mainnet)

| Contract | Address |
|----------|---------|
| Morpho Blue (singleton) | `0xBBBBBbbBBb9cC5e90e3b3Af64bdAF62C37EEFFCb` |
| AdaptiveCurveIRM | `0x870aC11D48B15DB9a138Cf899d20F13F79Ba00BC` |
| MetaMorpho V1.1 Factory | `0x1897A8997241C1cD4bD0698647e4EB7213535c24` |
| ChainlinkOracleV2 Factory | `0x3A7bB36Ee3f3eE32A60e9f2b33c1e5f2E83ad766` |

MetaMorpho vault instances are discovered via the factory (`CreateMetaMorpho`
event) or seeded top-TVL; keep the seed list in the registry, not hardcoded.
