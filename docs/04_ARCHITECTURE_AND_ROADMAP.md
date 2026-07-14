# 04 — Architecture, Gap Analysis & Roadmap

> **⚠ Status (2026-07): partially superseded.** The workspace is now two crates —
> `core` + `wallet` — plus `apps/cli` (`paralens`, `fetch_wallet`) and
> `apps/server` (`/analyze`). The `protocol` crate, `morpho`/`morpho_registry`/
> `reconcile`/`chain_worker` bins, and portfolio-PnL/smart-money surfaces were
> **removed**; see [`06_CLEANUP_AND_PNL_PLAN.md`](06_CLEANUP_AND_PNL_PLAN.md).
> Treat protocol/smart-money sections below as historical.

> The bridge between the vision and the code. This document states the target
> monorepo, the **honest gap** between the plan in [`0-Final.md`](0-Final.md) and
> what actually exists in the tree today, the cleanup, and the sequenced,
> always-green build path to a shippable Morpho product.

## 1. Target architecture (Cargo workspace) — **SHIPPED**

```
paralens/                         # virtual workspace root ([workspace], no root package)
  crates/
    core/       paralens-core      # transaction engine: reconstruction(L0), l1..l6,
                (lib: paralens)    #   analysis, registry, enrichment, pricing,
                                   #   economic_valuation, datastore, profile,
                                   #   wallet_query (HyperSync query builders),
                                   #   presentation::{tx_report, economic, labels}
    wallet/     paralens-wallet    # (dep: core) position_accounting, reconciliation,
                                   #   persistence, presentation::{report, intel_row,
                                   #   registry_candidates}
    protocol/   paralens-protocol  # (dep: core) ProtocolDefinition, usage/flow
                                   #   aggregation, smart-money ranking ← PRODUCT
                                   #   (consumes a classified-activity CSV feed)
  apps/
    cli/        paralens-cli       # bins: paralens (tx), fetch_wallet, reconcile, morpho
    server/     paralens-server    # HTTP API (server bin)
```

**Invariant:** dependencies point down only — `protocol → wallet → core` (and
apps on top). The module DAG was already acyclic, so extraction was mechanical
(move + re-point paths), not a redesign.

**Boundary corrections found during extraction** (plan-vs-code): the label
helpers (`intent_label`/`motif_label`/`protocol_label`), `profile`, and the
`wallet_query` HyperSync query builders are consumed by *core* (by `tx_report`,
`enrichment::hints`, and the L0 HyperSync provider respectively), so they live in
**core**, not wallet. The protocol crate reads a classified-activity CSV feed and
therefore depends only on **core**, not wallet. The core lib is named `paralens`
(package `paralens-core`) so all downstream `use paralens::…` stayed unchanged.

## 2. Where the code actually is today (2026-07)

Ground truth from the current tree — read this before trusting the older plan:

| Component | Plan says | Reality in tree |
|-----------|-----------|-----------------|
| Workspace | multi-crate `core`/`wallet`/`protocol` + `apps/*` | root `paralens` crate (`src/`) **is** core+wallet; `[workspace] members = ["crates/protocol"]` declared; `apps/*` not created |
| `crates/protocol` | full aggregation + report | **stub**: `ProtocolId` + `ProtocolDefinition` + `contract_hex()` only; nothing imports it |
| Morpho registry | "completely absent" | **present**: Blue singleton + 7 events + 8 selectors already in `ethereum_v1.yaml` (a later commit than the plan) |
| MetaMorpho / ERC-4626 relations | add | **absent** (comment-only; `Erc4626Share` kind exists, zero entries) |
| `contracts_by_protocol` resolver | add | **absent** |
| `tripwire` product | remove | still present (`src/tripwire/` deleted in working tree per git status, `src/bin/tripwire.rs` removed; confirm before relying) |
| `reconciliation` | keep (wallet truth-core) | present and built (`truth`, `drift`, `replay`, `reconcile` bin) |
| Sample Morpho bundle | user-lending view | `tmp/morpho-blue/` analyzes the **contract address as a wallet** — misleading; regenerate against user wallets |

**Net:** the plan in `0-Final.md` was written before the Morpho registry work and
the workspace scaffold landed. This doc is the corrected, current-state version.

## 3. Gap list (what to build), by priority

### P0 — Cleanup (low-risk, keep tree green) — **DONE**

- Removed off-direction / debug code: `agent_debug`, the `tripwire` product
  surface, and the dead bins (`query`, `tx_listen`, `ab_validate`) — recoverable
  from git history.
- Removed scratch/superseded docs (`docs/archive/`, `docs/v4/`, the old strategy
  notes) and the build-time-only `config/` label tooling from the working tree.
  Kept the new `docs/00..04` set.
- **Verified:** full `cargo test --workspace` green before restructuring.

### P1 — Workspace extraction (incremental, always-green) — **DONE**

Extracted in dependency order; the build stayed green at each gate:

1. Created the virtual `[workspace]` and moved the crate to `crates/core`
   (package `paralens-core`, lib name kept as `paralens`); moved `tests/` and
   `migrations/` with it. Green.
2. Moved bins to `apps/cli` (`paralens`, `fetch_wallet`, `reconcile`, `morpho`)
   and the server to `apps/server` (`server` bin); switched every bin to the
   **embedded** registry (`load_embedded_ethereum_registry`) so they carry no
   filesystem path dependency. Green.
3. Peeled `wallet` out of core: moved `position_accounting`, `reconciliation`,
   `persistence`, and `presentation::{report, intel_row, registry_candidates}`
   into `crates/wallet` (`paralens-wallet`, dep: core). Relocated the label
   helpers to `core::presentation::labels`; kept `wallet_query` + `profile` in
   core (see §1 boundary corrections). Moved the wallet tests
   (`reconciliation`, `pg_position_store`) into `crates/wallet/tests`. Green +
   full suite (`cargo test --workspace`).

(Optional, not done: gate the TUI stack — `ratatui`/`crossterm`/`arboard`,
`fetch_wallet`-only — behind a Cargo feature on `apps/cli`. Not required for
correctness.)

### P2 — Morpho foundation (registry + resolver + fixtures)

See [`03_PROTOCOL_INTELLIGENCE_MORPHO.md`](03_PROTOCOL_INTELLIGENCE_MORPHO.md) §4.
In short: MetaMorpho vault `ContractEntry`s + factory; `Erc4626Share`
`AssetRelation`s; `morpho_blue`/`metamorpho` capabilities;
`contracts_by_protocol` resolver + index; corpus fixtures
(`crates/core/tests/corpus/lending/morpho_*` + a MetaMorpho vault deposit).

### P3 — Protocol layer (features 1 & 2)

See [`03`](03_PROTOCOL_INTELLIGENCE_MORPHO.md) §5–9:
`ProtocolDefinition::from_registry`, `protocol_activity_query`, usage/flow
rollups, smart-money ranking, `morpho` bin, server endpoint, dashboard.

### P4 — Deviation signals (deferred, out of v1)

Historical baselines + anomaly detection + time-series storage
(Postgres/`realization_events`/`wallet_runs` tables already migrated but unused;
they become the substrate here).

## 4. Sequenced build plan (with green gates)

```
P0 Cleanup ──► cargo test green
     │
P1.1 workspace + core crate ──► green
P1.2 wallet crate ──► green
P1.3 apps/{cli,server} ──► green + full suite
     │
P2  Morpho foundation:
      MetaMorpho entries + Erc4626 relations + capabilities
      + contracts_by_protocol resolver
      + corpus fixtures ──► cargo test --test corpus green (incl. new)
     │
P3  Protocol layer:
      ProtocolDefinition::from_registry
      protocol_activity_query (and_to + TraceFilter + LogFilter)
      Feature 2 usage/flow rollups
      Feature 1 smart-money ranking (sellable PnL, exclude flagged/infra)
      morpho bin + bundle ──► e2e over offline bundle
      reconcile top wallets ──► drift green
      server endpoint + dashboard
     │
P4  (deferred) deviation baselines
```

**Never** delete or weaken a fixture or invariant to make new work pass. Fix the
engine, or mark a fixture `"pending": true` and track the gap in the manifest.

## 5. Services & storage

| Concern | Mechanism | When |
|---------|-----------|------|
| Trace + USD pricing | Archive RPC (QuickNode / Chainnodes) | now |
| Protocol-scoped history | HyperSync (`and_to` contract set) | P3 |
| L0 cache | Parquet `DataStore` (`local`/`s3`/`r2`/`supabase`) | now |
| Durable outcomes / PnL replay | Postgres (`DATABASE_URL`): `tx_outcomes`, `inventory_accounts`, `replay_cursor` | now (optional) |
| Time-series baselines | Postgres `wallet_runs` / `realization_events` (migrated, unused) | P4 |

## 6. Verification matrix

| Step | Gate |
|------|------|
| Cleanup + each extraction | `cargo test --workspace` green (whole suite) before moving on |
| Morpho registry | `cargo test -p paralens-core --test corpus` green incl. new `morpho_*` fixtures |
| Protocol report e2e | `morpho` bin over committed offline bundle → usage/flow + smart-money ranking |
| Numbers proven | `reconcile` green (drift 0 or classified) for top spot-checked Morpho wallets |
| Docs | `docs/00..04` reflect the shipped layout; `CLAUDE.md` updated for the workspace + protocol grain (keep THE RULE) |

## 7. Risks & guardrails

- **Boundary churn during extraction.** Mitigate by extracting in dependency
  order with a green gate at every step; never combine an extraction with a
  behavior change.
- **Registry drift / wrong Morpho vault seeds.** Seed vaults in the registry with
  `source`/`confidence` and prefer factory-child resolution over hardcoding.
- **Phantom smart-money.** The sellability haircut (G3) is non-negotiable in the
  ranking; never rank on raw unrealized PnL.
- **`marketId` opacity.** v1 groups by raw `marketId` and says so; label
  resolution is a tracked follow-up, not a blocker.
- **Sample honesty.** Regenerate `tmp/morpho-blue/` against real user wallets
  before using it in any demo — the current bundle analyzes the contract itself.

## 8. Definition of "elite" for this codebase

1. One acyclic workspace: `protocol → wallet → core`, one RPC seam (L0).
2. The corpus only grows; full suite green on every change.
3. Every shipped number is reconciliation-verifiable against chain state.
4. Morpho is excellent end-to-end before any second protocol is added.
5. Docs (`00..04`) stay in lockstep with the code — this set is the source of
   truth, and the scratch strategy notes are retired to source material.
