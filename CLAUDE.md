# ParaLens — Engineering Guide (read this first)

ParaLens is on-chain intelligence delivered as a **transaction → wallet →
protocol** stack. At the base is an Ethereum **transaction intelligence engine**
that reconstructs a transaction from its trace and classifies *what actually
happened* (swap, MEV bundle, lending, liquidation, bridge, …) with attribution
and economics. On top of it, the **wallet** layer computes cross-transaction PnL
and behavioral profiles, and the **protocol** layer aggregates all activity
touching a protocol's contracts into usage/flow intelligence and a smart-money
leaderboard. **Morpho is the first modeled protocol.**

## Workspace layout (modular monorepo)

A Cargo workspace with a **virtual root** (no root package). Dependencies point
downward only: **protocol → wallet → core**; the app crates sit on top. The
boundary is enforced by the crate graph.

| Crate | Path | Package / lib | Role |
|-------|------|---------------|------|
| core | `crates/core/` | `paralens-core` / `paralens` | transaction engine L0–L6 + registry + enrichment + pricing + datastore + tx-level presentation (`tx_report`, `economic`, `labels`). Keeps `wallet_query` (HyperSync query builders the L0 provider needs) and `profile`. |
| wallet | `crates/wallet/` | `paralens-wallet` | wallet layer: `position_accounting` (FIFO PnL + haircuts), `reconciliation`, `persistence`, wallet `presentation` (`report`, `intel_row`, `registry_candidates`) |
| protocol | `crates/protocol/` | `paralens-protocol` | protocol layer: `ProtocolDefinition`, usage/flow aggregation, smart-money ranking. Consumes a classified-activity CSV feed (no wallet dep). |
| cli | `apps/cli/` | `paralens-cli` | bins: `paralens`, `fetch_wallet`, `reconcile`, `morpho` |
| server | `apps/server/` | `paralens-server` | HTTP API (`server` bin) |

The core lib is named `paralens` (not `paralens_core`) so every downstream crate
and the whole test suite `use paralens::…` unchanged. The wallet crate imports
core as `paralens::…` and its own modules as `crate::…`.

## Engine map (L0 → L6)

A single async entry point drives everything:
`analyze_transaction(provider, tx_hash, AnalyzeOptions) -> TransactionAnalysis`
([`crates/core/src/analysis.rs`](crates/core/src/analysis.rs)).

| Layer | Module | Produces |
|-------|--------|----------|
| L0 Reconstruction | `crates/core/src/reconstruction/` | raw tx + normalized trace → economic movements |
| L1 Evidence | `crates/core/src/l1_evidence/` | canonical `Evidence` (tx, movements, frames, logs) |
| L2 Ledger | `crates/core/src/l2_ledger/` | `TVFG` token-value-flow graph (nodes, edges, deltas) |
| L3 Structure | `crates/core/src/l3_structure/` | scopes + structural primitives + attribution |
| L4 Meaning | `crates/core/src/l4_meaning/` | `Motif`s (`MotifKind` in `motif.rs`) |
| L5 Composition | `crates/core/src/l5_composition/` | `IntentKind` (in `intent.rs`) |
| L6 Economic | `crates/core/src/l6_economic/` | USD valuation, PnL, costs |

**The only RPC seam is L0**: the `ChainProvider` trait
([`ingestion/mod.rs`](crates/core/src/reconstruction/ingestion/mod.rs)) with just
`fetch_transaction` + `fetch_trace`. L1–L6 are pure given L0. This is what makes
offline testing possible.

- Classification vocab: `MotifKind` (L4), `IntentKind` (L5).
- Reputational attribution: `crates/core/src/registry/flagged.rs` (`is_flagged`,
  `FlaggedCategory::ExploitDrainer`). Protocol semantics:
  `crates/core/src/registry/ethereum_v1.yaml`.

## THE RULE — the corpus only grows

> **Every new transaction type you classify, and every misclassification you fix,
> MUST land a `crates/core/tests/corpus/` fixture in the same change.** A fix is not done
> until the full corpus is green. Never delete or weaken a fixture or an enforced
> invariant to make new work pass — fix the engine, or mark the fixture
> `"pending": true` (see below).

This is how the engine's intelligence compounds: knowledge from each
investigation becomes permanent, and a later fix can never silently regress an
earlier win. `tmp/**` is scratch — **not** the source of truth.
`crates/core/tests/corpus/` is.

## The corpus (hermetic regression suite)

```
crates/core/tests/corpus/
  manifest.md                      # human index of every fixture
  invariants.rs                    # global invariants G1–G10, run on EVERY fixture
  main.rs                          # data-driven runner (FixtureProvider, no RPC)
  <category>/<id>/                 # one transaction:
    tx.json        RawTransaction      (L0 input, committed)
    trace.json     NormalizedCallFrame (L0 input, committed)
    expected.json  assertion spec
```

`expected.json` (only `tx_hash`/`chain`/`intent_kind` are required):
```json
{
  "tx_hash": "0x…", "chain": "ethereum", "category": "mev",
  "intent_kind": "AggregatedSwap",
  "primary_motifs": ["ProtocolSwap", "ProtocolMultiHopExchange"],
  "actor_ne_signer": true, "flagged_actor": false,
  "pending": false,
  "notes": "why this fixture exists / the bug it pins"
}
```
Keep expectations **targeted** (a subset), so benign refactors don't churn them.
The global invariants are checked structurally and are non-negotiable — they hold
even for `pending` fixtures.

Offline by design: fixtures are served by `FixtureProvider`
([`ingestion/fixture.rs`](crates/core/src/reconstruction/ingestion/fixture.rs)),
so the suite runs in CI with **zero RPC and zero env vars**.

## Workflow: add a transaction (6 steps)

1. **Run** it: `cargo run --bin paralens -- <tx_hash>` (uses live RPC or the
   `.paralens_data/` cache).
2. **Diagnose** the misclassification (wrong intent/motif/attribution, dropped
   movement, broken invariant).
3. **Fix the engine** in the right layer (L0–L6 above).
4. **Mint the fixture** from the now-correct run:
   `cargo run --bin paralens -- --dump-fixture crates/core/tests/corpus/<category>/<id> <tx_hash>`
   (writes `tx.json`/`trace.json` + a pre-filled `expected.json`).
5. **Review `expected.json`**: set the right `category`, trim `primary_motifs` to
   the meaningful kinds, write `notes`. Add a row to
   `crates/core/tests/corpus/manifest.md`.
6. **Verify**: `cargo test -p paralens-core --test corpus` must be green for the
   new fixture **and every prior one**. Then `cargo test --workspace` for the full
   suite. Commit fixture + fix together.

For a transaction we understand but **can't yet classify right**, commit it with
`"pending": true`: invariants still guard it and the gap is tracked in the
manifest. Flip `pending` off in the commit that closes the gap.

## Commands

```bash
cargo test --workspace                              # full suite across all crates
cargo test -p paralens-core --test corpus -- --nocapture   # the corpus (offline)
cargo run --bin paralens -- <tx_hash>               # analyze one tx (diagnostic dump)
cargo run --bin paralens -- --dump-fixture <dir> <tx_hash>  # mint a fixture
cargo run --bin fetch_wallet -- --report <dir> <address>    # wallet bundle

# Protocol intelligence (Morpho). Step 1 is a protocol-scoped fetch: point
# fetch_wallet at the protocol's contract so every tx touching it is classified.
cargo run --bin fetch_wallet -- --report tmp/morpho-blue 0xBBBBBBBBBB9cC5e90e3b3Af64bdAF62C37EEFFCb
cargo run --bin morpho -- --from-report tmp/morpho-blue --out protocol_intel.json
```

## Storage

Wallet bulk L0 cache is schema v2: HyperSync chunks are stored as Parquet blobs
through `DataStore` (`PARALENS_STORAGE_BACKEND=local|s3|r2|supabase`). Local dev
defaults to `.paralens_data/`; production should use object storage for raw L0
and Postgres (`DATABASE_URL`) for `TransactionEconomicOutcome`, replay cursors,
open inventory lots, and realization events. This is a clean break from the old
JSON chunk cache: do not try to preserve v1 `.paralens_data` files; re-fetch them
or delete the directory when debugging storage behavior.

## Wallet dashboards

Wallet-intelligence dashboards (the HTML emitted alongside a `fetch_wallet`
bundle) are **all instances of one shared design system** — a dark analytical
terminal with a fixed 6-tab shell. Never hand-roll a new layout. Build on the
shell in `tmp/_shared/paralens-dashboard/` (`theme.css` + `dashboard.js` +
`shell.html`) and follow [`docs/WALLET_DASHBOARD_DESIGN.md`](docs/WALLET_DASHBOARD_DESIGN.md)
(tokens, components, per-archetype patterns, the new-dashboard checklist).
Source every number from the wallet bundle (`wallet_intel.json`,
`wallet_report.csv`); label any claim taken from investigation notes rather than
the data, and state FIFO/in-window + heuristic caveats explicitly. Before
shipping, `node --check` the chart `<script>` (one syntax error blanks every
chart) and inline all assets with `tmp/_shared/paralens-dashboard/inline.py` so
the delivered dashboard is a single self-contained file (no sibling/CDN refs).

## Conventions

- Core engine tests are organized **by layer** under `crates/core/tests/`
  (`l2_tvfg`, `l3_scope`, `l4_motif`, `l5_composition`, …), each a `[[test]]`
  target with a `common.rs` of builders. Wallet-layer tests live under
  `crates/wallet/tests/` (`reconciliation`, `pg_position_store`). Add
  layer-isolated unit tests to the owning crate; add whole-transaction tests to
  the corpus. Do **not** reorganize the tree by protocol.
- Global invariants and the per-layer test spec live in
  [`crates/core/tests/docs/L3_TESTING.md`](crates/core/tests/docs/L3_TESTING.md).
  `invariants.rs` currently enforces G1, G6, G10, G4, G5, G8; extend it as the
  engine tightens G2/G3/G7/G9 — tighten, never loosen.
