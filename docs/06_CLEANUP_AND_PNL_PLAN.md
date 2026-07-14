# 06 — Cleanup & PnL Honesty Plan

> **Decision:** ParaLens keeps two layers — a **transaction engine** and a
> **wallet analytics** layer. Protocol intelligence is removed. Portfolio PnL is
> not “engine truth” and must not be sold as 100% correct.

This document is the full plan: what stays, what goes, why PnL is wrong today,
what it would take to make it trustworthy, and the sequenced cleanup.

---

## 0. Verdict (read this first)

| Question | Answer |
|----------|--------|
| What is the product? | Transaction classification engine + wallet-level analytics over many txs |
| Is wallet “another engine”? | **No.** It is an aggregation / analytics layer that *uses* the transaction engine |
| Is protocol layer useful right now? | **No** for the stated goal — delete it |
| Is portfolio PnL 100% correct? | **No** |
| Can it be made 100% correct for all wallets? | **No** as a universal absolute — only as method + coverage under stated assumptions |
| What do we do with PnL? | Keep **tx-local** economics + **atomic closed-cycle** realized PnL in L6. Demote (or remove from KPIs/ranking) **window FIFO portfolio PnL** until honesty gates exist |

---

## 1. Target architecture

```
┌─────────────────────────────────────────────────────────────┐
│  WALLET ANALYTICS (crates/wallet)                           │
│  Aggregation problem — not a parallel L0–L6 engine          │
│  • ingest wallet txs → classify each with core              │
│  • archetypes, MEV signals, episodes, sequences             │
│  • optional FIFO inventory replay + reconcile (truth gate)  │
│  • reports: CSV / intel JSON / brief / HTML                 │
└────────────────────────────▲────────────────────────────────┘
                             │ many TransactionAnalysis rows
┌────────────────────────────┴────────────────────────────────┐
│  TRANSACTION ENGINE (crates/core / lib paralens)            │
│  L0 reconstruct → L1 evidence → L2 TVFG → L3 structure →    │
│  L4 motifs → L5 intent → L6 economics                       │
│  Corpus fixtures = permanent regression knowledge           │
└─────────────────────────────────────────────────────────────┘
```

### Keep

| Piece | Role |
|-------|------|
| `crates/core` | Transaction engine L0–L6, registry, pricing, datastore, `wallet_query` (HyperSync for L0/wallet fetch) |
| `crates/wallet` | Analytics: classify projection, intel aggregation, position accounting helpers, reconciliation |
| `apps/cli`: `paralens`, `fetch_wallet`, `reconcile` | Operator surfaces |
| `apps/server`: `POST /analyze` | Transaction API |
| Corpus + invariants | Non-negotiable |

### Remove

| Piece | Why |
|-------|-----|
| `crates/protocol` | Protocol-level Morpho analytics — out of scope |
| `morpho`, `morpho_registry` bins | Protocol product CLIs |
| Server `GET /protocol/morpho*` | Protocol API surface |
| Docs `03_*`, `05_*`, `docs/morpho/`, `docs/smart-money/` | Wrong product narrative |
| Smart-money leaderboards ranked on sellable portfolio PnL as a product claim | Depends on non-absolute PnL |

### Reframe (keep code, fix story)

| Piece | Today’s framing | Correct framing |
|-------|-----------------|-----------------|
| `wallet_engine` (L7–L10) | “Another engine layered like core” | Convenience API composing analytics + optional economics |
| `position_accounting` | “Provably-correct PnL” | Best-effort lot replay; reconcile proves **balances**, not economic PnL |
| `chain_worker` | Smart-money pipeline | Optional chain-scoped analytics job; drop PnL ranking as the headline |

---

## 2. Why portfolio PnL is not 100% correct

The wallet docs claim “provably-correct PnL.” The code contradicts that claim.

### 2.1 What actually runs today

1. Each tx → `analyze_transaction` → L6 `TransactionEconomicOutcome` (priced inventory deltas when possible).
2. Wallet replay (`LotReplayEngine`) walks `priced_deltas` in block order:
   - inflow → open FIFO lot with `acquisition_cost = quote_value`
   - outflow → dispose lots FIFO → `realized_pnl = proceeds − cost_basis`
3. Open lots marked to latest prices → unrealized PnL.
4. Sellability haircut discounts marks for ranking (heuristic bps).

Core L6 **already refuses** general multi-tx PnL:

> “General realized and unrealized PnL are deliberately not computed here.”
> (`crates/core/src/l6_economic/mod.rs`)

L6 only emits realized PnL for **atomic closed cycles** (flash/arb surplus in one transaction). That scoped claim *can* be correct. Portfolio FIFO cannot inherit that guarantee.

### 2.2 Failure modes (with code evidence)

| # | Failure mode | Effect on PnL | Evidence |
|---|--------------|---------------|----------|
| 1 | **Bounded observation window** | Lots acquired before the window have `cost_basis: None`; selling them records proceeds with no basis → inflated “realized” | `crates/wallet/src/presentation/report/pnl.rs` note; intel `analysis_caveats` |
| 2 | **Fungible inventory only** | LP / lending / debt / bridge / NFT are not accounted as positions | `engine.rs`: *“Position-level accounting (LP/lending) is not modeled… fungible inventory lots only”*; `PositionAccountKind` is enum scaffolding |
| 3 | **Unpriced / refused assets** | Missing `quote_value` → no basis / no mark → holes or skew | L6 `PriceFailure`, `unsupported_accounting_claims`, unpriced tx caveats |
| 4 | **Balance drift** | If computed inventory ≠ on-chain `balanceOf`, lot state is wrong | `DriftCause`: `UntracedNativeEth`, `RebaseSuspected`, `FeeOnTransferSuspected`, `UnmodeledReceiptOrLp`, `Unknown` |
| 5 | **Misclassification** | Wrong inventory deltas → wrong lots forever after | Corpus pending fixtures; any L4/L5 miss |
| 6 | **Accounting policy is a choice** | FIFO ≠ LIFO ≠ WAC ≠ tax lots — there is no single “true” PnL | `LotSelectionMethod` |
| 7 | **Haircut is heuristic** | Sellable unrealized is deliberately approximate | `haircut.rs`: “monotonic heuristic in basis points” |
| 8 | **Per-tx `net_usd` ≠ wallet profit** | Easy to misread transaction-local quotes as PnL | Explicit caveat in `wallet_intel` data quality |

Reconciliation is the **truth-core for balances**, not for PnL. Green reconcile means “we counted tokens correctly.” It does **not** mean “economic profit is absolute.”

### 2.3 What “100% correct portfolio PnL” would require

| Requirement | Status | Notes |
|-------------|--------|-------|
| Full history from first acquisition **or** imported opening cost basis | Missing | Without this, window PnL is definitionally partial |
| Reconcile-green for every held fungible asset | Partial | Drift backlog is the real roadmap |
| Adapters for rebase, fee-on-transfer, LP/vault receipt, lending/debt, bridges, NFTs | Mostly absent | Enum exists; replay ignores position deltas |
| Price at every relevant block for every asset | Never universal | Long tail will always refuse or haircut |
| Complete intent/delta classification | Ongoing | Corpus discipline — correct investment |
| Agreement on accounting method | Policy | Must publish method; cannot claim one absolute number |

**Conclusion:** Absolute, universal, 100% portfolio PnL is not a realistic engine invariant. What *is* realistic:

1. **Exact tx-local economics** (deltas, gas, structural profit) — strengthen via corpus.
2. **Exact atomic closed-cycle realized PnL** — already scoped in L6.
3. **Inventory replay that reconciles to chain** for supported assets — build via `DriftCause`.
4. **Window FIFO PnL with explicit coverage** — analytics, never absolute truth.

### 2.4 Recommended PnL policy

**Do not remove L6 atomic realized PnL** — it is correctly scoped.

**Do demote portfolio FIFO PnL out of the engine identity:**

- Remove “provably-correct PnL” from docs, CLAUDE.md, marketing language.
- Stop using sellable portfolio PnL as the primary smart-money ranking metric.
- Either:
  - **Preferred (A):** Keep FIFO as optional analytics with fields like `priced_coverage_pct`, `basis_coverage_pct`, `reconcile_status`, `window_complete`. Emit `unavailable` when gates fail.
  - **Harder (B):** Strip portfolio PnL from report KPIs / `WalletEconomics` / leaderboards until genesis + reconcile gates ship.

If the number cannot be defended, it must not sit inside the “engine” claim. Analytics may still show a best-effort figure with a loud caveat.

---

## 3. Cleanup plan (sequenced, always-green)

### P0 — Freeze scope & fix the story (docs only / comments)

1. Rewrite product sentence everywhere to: **transaction engine + wallet analytics**.
2. Strike protocol as the product; strike “provably-correct portfolio PnL.”
3. Update `CLAUDE.md`, `docs/00`, `docs/02`, `docs/04`, `docs/README.md`.
4. No new Morpho/protocol features.

**Gate:** narrative consistency; no code required yet.

### P1 — Delete protocol surface (code)

1. Remove `apps/cli` bins `morpho`, `morpho_registry`; drop `paralens-protocol` dependency from `paralens-cli`.
2. Remove server routes `/protocol/morpho`, `/protocol/morpho/:section`, `/protocol/morpho/wallet/:address` and related env (`PROTOCOL_INTEL_PATH`, profiles dir).
3. Remove `crates/protocol` from workspace `members`; delete the crate.
4. Archive or delete `docs/03_*`, `docs/05_*`, `docs/morpho/`, `docs/smart-money/`.
5. Grep for `paralens_protocol` / Morpho product paths; clean leftovers.
6. Slim `Cargo.toml` workspace comment to two crates + apps.

**Gate:** `cargo test --workspace` green; `cargo run --bin paralens` and `fetch_wallet` still work.

### P2 — Wallet = analytics (code + API honesty)

1. Reframe `wallet_engine` module docs: aggregation composition, not L7–L10.
2. Add honesty fields to portfolio PnL / `WalletEconomics` (coverage + reconcile status); default customer-facing KPI path should not imply absolute profit.
3. Demote or remove `smart_money` sellable-PnL leaderboard as a product output (keep as experimental/internal if useful for debugging).
4. Keep primary wallet outputs: archetypes, MEV signals, episodes, intent sequences, per-tx classify CSV, data-quality section.
5. Decide fate of `chain_worker`: keep as chain-scoped analytics job **without** pretending PnL ranking is truth, or park it.

**Gate:** wallet corpus / reconciliation tests green; report bundle still generates; no protocol imports.

### P3 — Make the two layers “100% working”

“100% working” means **the shipped claims are true**, not that every DeFi edge case is solved.

1. **Transaction engine:** corpus green; close or explicitly `pending` known gaps; never weaken invariants.
2. **Wallet analytics:** `fetch_wallet --report` deterministic and documented; intel sections sourced only from classified rows.
3. **Reconcile:** treat `DriftCause` as the inventory roadmap; balances before PnL ambitions.
4. **API:** server is `/analyze` (+ health); wallet remains CLI/bundle until a thin wallet endpoint is actually needed.
5. Optional later: genesis-history / basis-seed mode for FIFO — still labeled method-bounded.

**Gate:** `cargo test --workspace`; smoke `paralens <known corpus tx>`; smoke `fetch_wallet --report` on a small fixture wallet; `reconcile` on a green fixture.

---

## 4. Definition of done

### Working

- [ ] Workspace has `core` + `wallet` + `cli` + `server` only (no `protocol`)
- [ ] Bins: `paralens`, `fetch_wallet`, `reconcile` (optional: `chain_worker`)
- [ ] Server: `/analyze` only for product API
- [ ] `cargo test --workspace` green
- [ ] Corpus remains the source of truth for classification

### Honest

- [ ] Docs describe wallet as analytics aggregation, not a second engine
- [ ] No “provably-correct portfolio PnL” language
- [ ] L6 atomic PnL documented as scoped and kept
- [ ] Portfolio FIFO either gated/unavailable or clearly caveat-bound
- [ ] Zero Morpho protocol product surface in tree

---

## 5. What this is *not*

- Not a rewrite of L0–L6.
- Not deleting position accounting or reconcile (balance truth stays useful).
- Not claiming DeFi PnL will ever be a single absolute number for all wallets.
- Not building x402 / Base product in this plan — separate decision; this plan only cleans the engine stack so the next product sits on something honest.

---

## 6. Suggested first PR (smallest)

1. Docs + CLAUDE.md narrative fix (P0).
2. Delete protocol crate + morpho bins + protocol routes (P1).
3. Follow-up PR: PnL honesty fields / demote smart-money ranking (P2).

Do not mix large corpus classification work into the deletion PR — keep the cleanup reviewable and always-green.
