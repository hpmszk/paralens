There is no “perfect PnL” in the sense of one number that is always correct for every wallet. A **perfect PnL system** is one that is **deterministic, auditable, and honest about what it cannot prove**. ParaLens is already architected around that idea — but the full stack is only partly built.

## The core mistake to avoid

Most broken PnL comes from collapsing three different questions into one column:

| Question | Example | Needs |
|----------|---------|-------|
| **What moved in this tx?** | +0.5 ETH, −1200 USDC | L0–L5 only |
| **Was this tx profitable in isolation?** | Flash arb closed in one tx | L6 atomic realized |
| **What is the wallet’s trading PnL over time?** | Bought ETH in March, sold in June | Multi-tx lot accounting |

Your wallet dashboard’s per-tx `net_usd` is **transaction-local quote net minus gas**, not portfolio trading profit. Portfolio numbers come from `position_accounting` replay (`compute_portfolio_pnl` in the report path).

---

## Layer model (the right architecture)

```mermaid
flowchart TB
  L0[L0 Evidence: trace + logs + optional balance diff]
  L6[L6 Per-tx: inventory deltas + priced deltas + refusals]
  PA[Position accounting: lots + FIFO/LIFO/WAC]
  OUT[Outputs: realized / unrealized / tx-net]

  L0 --> L6
  L6 --> PA
  L6 --> OUT
  PA --> OUT
```

**Rule:** L6 never guesses multi-tx state. If realized/unrealized portfolio PnL needs history, L6 emits a typed refusal (`RealizedPnlRequiresMultiTransactionState`) and the downstream engine owns it.

That split already exists in the codebase:

```27:35:src/l6_economic/outcome.rs
/// Why a realized PnL figure is deterministically computable for this
/// single transaction.
pub enum RealizedPnlBasis {
    /// A position opened and closed within this one transaction (atomic or
    /// flash-funded arbitrage), so gross profit is the closed-cycle surplus and
    /// no future on-chain state is required to realize it.
    AtomicClosedCycle,
}
```

Portfolio replay consumes **finalized L6 `priced_deltas`**, opens lots on inflows, matches FIFO on outflows:

```344:366:src/position_accounting/engine.rs
            if delta.signed_quantity > I256::ZERO {
                // ... push InventoryLot with acquisition_cost = quote_value
            } else if delta.signed_quantity < I256::ZERO {
                let event = dispose(
                    &mut account,
                    delta.quantity,
                    priced.quote_value.as_ref(),
                    policy.lot_selection,
                    &record.report_hash,
                );
                self.realized.push(event);
            }
```

---

## What “perfect” actually requires (6 pillars)

### 1. Correct quantities (ground truth)

PnL is garbage if inflows/outflows are wrong.

- **Default:** ERC-20 Transfer + trace reconstruction
- **Fee-on-transfer / rebasing:** transfer amount ≠ received amount → need `prestateTracer` balance diff (native today; ERC-20 storage diffs still deferred)
- **V4 / non-Transfer swaps:** need event decode or balance diff
- **Reverts:** zero economic movements, gas-only outcome

**Perfect behavior:** refuse priced PnL with a typed reason instead of guessing.

### 2. Correct subject (who is “the wallet”?)

PnL is scoped to an **accounting subject** — usually the economic actor, not always `tx.from`.

- Smart accounts, routers, bots, delegated execution all break naive “signer = wallet”
- ParaLens elects an actor in L3/L5; PnL must use **that** subject’s inventory deltas

Wrong actor → correct math on the wrong person.

### 3. Inventory vs position (don’t treat LP/lending like spot)

Spot PnL: buy token, sell token, match lots.

DeFi PnL is different:

- **LP add/remove** → position change, not necessarily “sold at market”
- **Lending supply/borrow/repay** → collateral/debt ledger, not inventory disposal
- **Bridge deposit** → receivable, not realized loss
- **NFT** → non-fungible lot identity

ParaLens already has `PositionDelta` / `PositionKind` in L6, but `LotReplayEngine` today tracks **fungible inventory only** — position accounts return empty. A perfect system needs a second ledger for LP/lending/debt.

### 4. Valuation policy (pinned, content-addressed)

Every USD figure must answer: **priced how, at which block, from which source?**

ParaLens pins per-tx snapshots (`PriceSnapshot` with `snapshot_id`, `price_source_id`, `PriceConfidence`). That is the right pattern.

A perfect system also needs:

- **Historical price at tx block** for acquisition cost (not “latest price” for past buys)
- **Explicit price hierarchy:** Chainlink → stablecoin peg → pool TWAP/reserves → refuse
- **Confidence tiers** surfaced to users (“low confidence pool quote”)
- **No float** — fixed-point throughout (you already do this)

### 5. Cost-basis method (declared, not implicit)

Portfolio realized PnL depends on lot matching:

- FIFO (current wallet report default)
- LIFO, WAC, specific identification (tax lots)

Perfect = **policy is part of the output**, not buried. Your report already states the caveat:

```94:97:src/presentation/report/pnl.rs
        note: "FIFO cost basis over the analyzed transactions only — lots acquired \
               before this window carry no basis, so realized PnL on them reads as \
               full proceeds. Unrealized PnL marks open lots to the latest on-chain price."
```

The biggest honesty gap: **bounded window**. Without full history from genesis (or a trusted opening balance snapshot), first disposal in-window looks like 100% profit.

### 6. Deterministic replay + reorg safety

Perfect multi-tx PnL must:

- Replay in strict order: `(block_number, tx_index, report_hash)`
- Store checkpoints per block (`InMemoryPositionStore` already does this)
- Rewind on reorg (`rewind_to_block`)
- Persist cursor + lots durably (today: in-memory only for reports)

---

## What ParaLens has vs what’s missing

| Capability | Status |
|------------|--------|
| Per-tx inventory deltas (token-native) | ✅ L6 |
| Per-tx USD snapshot (mainnet) | ✅ `economic_valuation` |
| Atomic single-tx realized (flash arb) | ✅ `RealizedPnlBasis::AtomicClosedCycle` |
| Portfolio FIFO replay | ✅ wired in `--report` |
| Unrealized mark-to-market | ✅ latest prices per lane |
| Balance diff for FoT/rebasing | ⚠️ fetched, not yet used to correct quantities |
| Full wallet history / opening basis | ❌ bounded window |
| Durable position store | ❌ in-memory |
| LP/lending/debt PnL | ❌ types exist, engine doesn’t |
| Cross-chain PnL | ❌ deliberately out of scope |
| Tax reporting (wash sales, etc.) | ❌ product layer |

---

## How to build toward “perfect” (practical roadmap)

### Phase A — Make single-tx economics bulletproof
This is prerequisite for everything else.

1. Wire **balance diff validation** into L6 (compare transfer-derived vs state-derived quantities for FoT/rebasing)
2. Fix **actor election** edge cases (bots, routers, AA)
3. Expand **V4 / weird settlement** coverage so TVFG sees all economic legs
4. Every unpriced asset → explicit refusal, never `$0`

### Phase B — Make portfolio accounting real
1. **Persistent store** (Postgres/SQLite): `ReplayCursor`, open lots, realization events
2. **Bootstrap**: ingest wallet from block 0 *or* accept user-provided opening balances / cost basis import
3. **Incremental sync**: classify new txs since last cursor only (HyperSync delta + replay append)
4. Use **historical block prices** for each acquisition lot, not latest price for cost basis

### Phase C — Position-aware PnL
1. Route `PositionDelta` into separate accounts (LP, lending, debt)
2. Realized PnL on LP remove = proceeds − allocated pool basis, not “sold underlying at spot”
3. Lending: interest accrual as separate income stream, not mixed into swap PnL
4. Liquidations: forced disposal with special cost-basis rules

### Phase D — Product honesty layer
Every PnL output should ship with:

```json
{
  "realized_usd": { "value": "...", "scale": 8 },
  "method": "FIFO",
  "window": { "from_block": 0, "to_block": 21234567 },
  "opening_basis": "unknown_pre_window",
  "priced_assets": 42,
  "refused_assets": 3,
  "confidence": "mixed",
  "policy_id": "wallet-report-fifo-v1"
}
```

Never show one green number without the caveats card.

---

## Design principles (the “perfect” contract)

1. **Token-native first, USD second** — quantities are truth; USD is a policy projection
2. **Refuse > guess** — Master Document’s FoT example is the model
3. **One-way data flow** — PnL never feeds back into classification
4. **Replay from artifacts** — store `TransactionEconomicOutcome` + pinned prices, recompute PnL when policy changes
5. **Separate metrics in UI** — tx net, atomic profit, portfolio realized, portfolio unrealized, gas, fees
6. **Corpus-driven** — every PnL bug becomes a fixture (swap + later sell, LP lifecycle, FoT token, etc.)

---

## Bottom line

A perfect PnL system is not “always compute a dollar figure.” It is:

> **Correct deltas → correct subject → declared valuation policy → declared cost-basis policy → full history (or explicit opening state) → typed refusals for everything else.**

ParaLens already has the right **two-engine split** (L6 per-tx + `position_accounting` multi-tx). The gap to production-grade is mostly **quantity ground truth** (balance diff), **full-history replay with durable state**, and **position-aware accounting** — not another pricing formula in `economic_valuation.rs`.

If you want to go deeper on one slice, the highest-leverage next build is probably **Phase B: persistent replay from full wallet history with historical acquisition prices** — that fixes the “bounded window = fake realized PnL” problem your `0x0bdb3` briefs already warn about.