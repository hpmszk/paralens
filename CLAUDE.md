# ParaLens — Engineering Guide (read this first)

ParaLens is a **transaction classification engine** for EVM chains, plus a thin
wallet layer on top. The core reconstructs a transaction from its trace and
classifies *what actually happened* (swap, MEV bundle, lending, liquidation,
bridge, …) with attribution and transaction-local economics. The **wallet**
layer rolls those per-tx results up into FIFO PnL and behavioral profiles.

This is an open-source project, dual-licensed AGPL-3.0-only + commercial
([`COMMERCIAL-LICENSE.md`](COMMERCIAL-LICENSE.md)); contributions need the
[`CLA.md`](CLA.md). See [`CONTRIBUTING.md`](CONTRIBUTING.md)
for the contributor-facing version of the corpus workflow below.

## Workspace layout (modular monorepo)

A Cargo workspace with a **virtual root** (no root package). Dependencies point
downward only: **wallet → core**, **incentives → core + verify**; the app crates
sit on top, and `paralens-verify` sits at the bottom with no ParaLens deps. The boundary is
enforced by the crate graph.

| Crate | Path | Package / lib | Role |
|-------|------|---------------|------|
| verify | `crates/verify/` | `paralens-verify` / `paralens_verify` | the verification kernel: content ids + canonical JSON (`determinism`), `Claimed<T, C>` vs `Derived<T>` with `Bound` + `Lineage` (`trust`), `Refusal<R, S>`, the `Sealed` contract, `Finality`, I10 `chain` check. Product-agnostic: no chain, RPC or storage code |
| core | `crates/core/` | `paralens-core` / `paralens` | transaction engine L0–L6 + registry + enrichment + pricing + datastore + tx-level presentation (`tx_report`, `economic`, `labels`). Keeps `wallet_query` (HyperSync query builders the L0 provider needs) and `profile`. |
| wallet | `crates/wallet/` | `paralens-wallet` | wallet layer: `position_accounting` (FIFO PnL + haircuts), `reconciliation`, `persistence`, wallet `presentation` (`report`, `intel_row`, `registry_candidates`) |
| cli | `apps/cli/` | `paralens-cli` | bins: `paralens`, `fetch_wallet`, `reconcile`, `chain_worker`, `incentives` |
| server | `apps/server/` | `paralens-server` | stateless HTTP API over the engine (`server` bin); depends on core only |
| incentives-api | `apps/incentives-api/` | `paralens-incentives-api` | read-only HTTP API over stored incentive runs (`incentives_api` bin); store-backed, so deliberately **not** part of `paralens-server` |
| web | `apps/web/` | — (Next.js 16) | **everything paralens.ai serves**: landing + products, `/txn` tx explorer, `/incentives` operator explorer, and program reports on `<slug>.paralens.ai`. Reads both APIs server-side; no chain or Merkl access of its own. Deployed on Vercel |
| docs | `apps/docs/` | — (Mintlify) | public API docs, served at `paralens.ai/docs` through a rewrite |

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
PARALENS_STORED_RUNS_DIR="$PWD/.paralens_data" cargo test -p paralens-incentives --test stored_runs_replay -- --nocapture  # every stored run/cohort/verify artifact must still verify
cargo run --bin paralens -- <tx_hash>               # analyze one tx (diagnostic dump)
cargo run --bin paralens -- --dump-fixture <dir> <tx_hash>  # mint a fixture
cargo run --bin fetch_wallet -- --report <dir> <address>    # wallet bundle
cargo run --bin server                              # HTTP API on $PORT (default 8080)

cargo run -p paralens-incentives-api --bin incentives_api   # runs API on $PORT / $INCENTIVES_API_PORT (8090)
npm run dev --prefix apps/web                       # paralens.ai on :3000 (needs the APIs above for /incentives, /p, /txn)
cargo run --bin incentives -- program add <slug> --name <name> --opportunity <id>  # publish a program report link
```

The corpus is the only target that runs with **no credentials and no network**;
everything touching live chain data needs `.env` (copy `.env.example`).

## Storage

Wallet bulk L0 cache is schema v2: HyperSync chunks are stored as Parquet blobs
through `DataStore` (`PARALENS_STORAGE_BACKEND=local|s3|r2|supabase`). Local dev
defaults to `.paralens_data/`; production should use object storage for raw L0
and Postgres (`DATABASE_URL`) for `TransactionEconomicOutcome`, replay cursors,
open inventory lots, and realization events. This is a clean break from the old
JSON chunk cache: do not try to preserve v1 `.paralens_data` files; re-fetch them
or delete the directory when debugging storage behavior.

## Wallet reports

`fetch_wallet --report` emits a bundle (`wallet_intel.json`, `wallet_report.csv`,
`wallet_analytics.html`, …) into a directory of your choosing. Every number in a
rendered report must be sourced from that bundle; label any claim taken from
investigation notes rather than the data, and state the FIFO / in-window /
heuristic caveats explicitly. Bundles are generated output — write them to
`tmp/` (gitignored), never into the tracked tree.

## Deploying

`docs/deploy.md` is the runbook. Vercel builds `apps/web`; Railway builds the two
Rust services from `deploy/docker/*.Dockerfile` with `deploy/railway/*.json`; one
GitHub Actions workflow (`ci.yml`) gates both, with `ci-ok` as the single
required check. No deploy is scripted in Actions — the hosts' Git integrations
deploy, and Railway waits for CI.

## The verification kernel (`crates/verify`)

ParaLens sells **measurements**: a value with its `Bound`, its `Lineage`, its
pins and its refusals, sealed so anyone can re-hash it. The kernel holds the
types that make that structural; products add their own vocabulary on top.

- **Claimants own their unlock key.** `Claimed<T, C>` turns into `Derived<T>`
  only via `trust(&C::Authority)`, and `C`'s single `Claimant` impl lives with
  `C`. Merkl's authority is `ModeToken<Derive>`, mintable only inside
  `paralens-incentives`, so verify mode cannot trust Merkl and no other crate
  can add a way in. Compile-fail tests pin this in both crates.
- **Wire formats are frozen.** `Source::TrustedClaim` serializes as
  `{"kind":"trusted_<claimant>"}`, byte-identical to the old `trusted_merkl`
  variant; `Source` variant order is the lineage sort order. Changing either
  orphans every sealed run. `trust::tests::source_wire_format_is_unchanged`
  pins the bytes.
- **One hash view per artifact.** Implement `Sealed` (`hash_view`,
  `output_hash`); `seal` and `verify_hash` both go through it. An earlier
  layout is admitted only via `matches_legacy_seal` and only when provably
  content-preserving (`CampaignReport` admits pre-cohort-section runs).
- **Exact float parsing is on** (`serde_json/float_roundtrip`, via the
  kernel): without it, stored artifacts holding `f64` failed to re-verify.
- **Before changing anything that serializes into a hash**, run the
  stored-runs replay check above against a real store. Fixtures re-seal from
  scratch and cannot catch it.
- **Transaction reports are sealed too.** `TxReport.seal` pins the L0 input
  id (content id of `(tx, trace)` as served), engine version, registry
  snapshot and price snapshot, and hashes the whole report minus
  `output_hash`. The corpus runner checks every fixture's report verifies
  **and** that a second, independent analysis reproduces the hash, so any
  nondeterminism in L1–L6 fails the corpus.
- **The tx API enforces I10 at startup.** `server` asks each RPC for
  `eth_chainId` and refuses to start if it differs from `PARALENS_CHAIN`.

## The run explorer (`apps/web` + `apps/incentives-api`)

The UI is a **reader for sealed runs**, never a second place where a number is
computed. `incentives_api` serves projections of the `CampaignReport` artifacts
the `incentives` CLI wrote; `apps/web` renders them. Neither reaches Merkl or a
chain RPC, which is why the frontend runs with no keys and no network beyond the
API.

Two rules the UI exists to uphold, and which a change here must not erode:

- **A number never appears without its bound.** `MetricRow` arrives as
  `{value, bound, lineage}`, and the `≥` / `≤` / `~` prefix is derived from
  `bound` by the `Metric` / `MetricFromRow` components — there is no prop that
  renders the value alone.
- **Two looks, on purpose.** The landing site (`/`, `/products/*`) keeps the
  original paralens.ai brand (Clash Display, cyan/violet, `site.css`). The
  product surfaces — `/txn`, the `/incentives` explorer and the program
  reports — run on Geist, dark (`apps/web/src/styles/geist.css`): Vercel's type
  (Geist Sans/Mono via `next/font`), grays, borders and radii. `/txn` shares the
  landing's root layout, so its Geist styling is scoped to `.pl-dashboard`. The logo is the landing mark
  (`/paralens-logo.jpg`, keyed to transparent as `/paralens-mark.png`, rendered
  by `src/components/Logo.tsx`) and appears as mark · slash · place — never
  redraw it or add a wordmark.
- **Program reports are sent to sponsors as-is.** Nothing operator-facing
  renders under `/p/[program]`: no run ids, hashes, "sealed/pinned" wording,
  CLI hints, seal chips or engine detail strings. `CampaignView` takes an
  `audience` and hides those for `"sponsor"`; keep new operator-only content
  behind the same switch.
- **Colour carries meaning or nothing.** One data hue (`#0070f3`) and one
  annotation hue (`#d97706`), validated against `#000` and `#0a0a0a`: lightness
  inside the dark band, chroma above the gray floor, contrast ≥ 3:1, CVD
  separation ΔE 32.0 protan / 28.8 tritan against a target of 8. Status colours
  appear only behind words, and the debt-financed segment is hatched as well as
  coloured so identity survives colour-vision differences and print. Re-run the
  `dataviz` skill's `validate_palette.js` before changing either hue.
- **Nothing starts invisible.** Content renders in place with no entrance
  animation; only the loading skeleton moves. An entrance from `opacity: 0` or
  `scale(0)` is one frozen timeline away from hiding the page — a backgrounded
  tab or a throttled compositor leaves it blank with no way back. This is why
  the capital-composition bar has no fill-from-zero animation, and why the tx
  explorer's gsap fade-ins were removed.
- **A refused metric keeps its space.** It renders with the reason in the
  number's place, because a campaign with no cost figure is a finding about the
  campaign rather than a gap in the layout.
- **A measurement that does not exist is not drawn.** Retention needs a post
  window, which needs the campaign to have ended plus the 48-hour horizon. Until
  a final cohort run exists the views say whether that window is still open or
  closed-but-unmeasured (from the calendar, `lib/retention.ts`) instead of
  drawing a flat line.

Two projections are computed **on read** rather than sealed:
`CampaignReport::summarize` (the list form) and
`economics::composition::capital_composition` (equity versus the debt-financed
portion of a position). Both are pure functions of a run's own rows and pin no
new input, so storing them would put a derived restatement inside the hash of
the thing it restates — and would leave already-sealed runs unable to show it.
Add a projection here, not a field on the artifact, whenever that test holds.

**Invariant I10 — chain identity.** A position is read only from the campaign's
own `computeChainId`, and only from an endpoint that *reports* that id. Three
checks, because each closes a gap the others cannot:

1. `leverage_reader_for(kind, market, rpc, campaign_chain)` — no reader is
   constructed for a mismatched chain, so there is no object to misuse.
2. The derive run drops a `ChainAccess` whose `chain_id()` differs from the
   campaign's, with an `UnknownChain` refusal, before issuing a read.
   `ChainAccess` is a trait and a caller can supply any implementation, so the
   run is the only place that reliably knows both facts.
3. `RpcClient::verify_chain()` asks the node via `eth_chainId`. The first two
   compare against a chain the *caller declared*; a declaration is not a
   measurement, and `--chain 8453` against a mainnet URL satisfies both.

The endpoint itself is resolved from the campaign's chain by
`adapters::endpoints::rpc_url_for_chain` — `PARALENS_RPC_URL_<id>` first, then
per-chain aliases (`ETH_RPC_URL`, `BASE_RPC_URL`). `--chain` is now an optional
assertion rather than a selector: a campaign states its own chain, and passing a
flag that disagrees is an error. Adding a chain is configuration, not a
recompile.

This is not defensive coding. A live Base campaign was measured against
Ethereum and only failed safe because its market id happened not to exist on
mainnet; a colliding id would have produced a confident wrong number with valid
lineage and a reproducible hash. Pinned by `base/wrong_chain_state_read`, whose
fixture state is deliberately readable so a regression yields numbers, not an
absence.

Cohort runs persist through `CohortStore`, implemented on the same two backends
as `RunStore`. Their run id is the content id of `(campaign, chain, windows)`,
so a later post window is a new run rather than a replacement.

**Cohort mode has two methods, chosen by campaign type** (`run/cohort.rs`).
Token-holding campaigns (`ERC20LOGPROCESSOR`) are rebuilt exactly from
`Transfer` logs and anchored. Lending positions cannot be — an aToken accrues
interest with no `Transfer`, Morpho collateral has no token — so `AAVE_SUPPLY`
and `MORPHO{COLLATERAL,SUPPLY,BORROW}` are **read** (`positions::venue`) at the
midpoints of 8 slices per window, and the aggregate carries bound `Unknown`
(rendered `~`). Every other type is refused with a reason, never approximated.
A cohort run also records `concurrent_incentives`: Merkl re-ups weekly, so a
post window is usually paid for by the next campaign, and any report of it must
say capital "stayed while incentives continued", not "remained after they
stopped". New fields are `serde(default)` + skip-when-default in the hash view,
so cohort runs sealed before them still verify. The API cites one run per
campaign (`citable_cohort`: newest final run with a measurement) in
`ProgramView.retention`. Mint a real fixture with
`incentives cohort --campaign <id> --record <dir>`.

Run ordering is by `RunSummary::stored_at`, which the **store** fills, not
`seal`. A run id is a content id of the pinned inputs, and reruns of one campaign
over one window share window, versions and sampled blocks exactly — so write time
is the only signal that distinguishes them, and `seal` stays a pure function of
its inputs. `crates/incentives/tests/file_run_store.rs` pins this.

TypeScript types in `apps/web/src/features/incentives/lib/types.ts` are
**hand-mirrored** from `crates/incentives/src/report/artifact.rs` (and, for
programs, `economics/rollup.rs`, `program.rs`, `apps/incentives-api/src/lib.rs`).
Changing the artifact means changing both.

**Programs — what a sponsor's link reads.** A program is a curated set of Merkl
*opportunity* ids under a slug (`crates/incentives/src/program.rs`), stored
beside runs via `ProgramStore` on both backends — never a field on the artifact,
because the sponsor (Ethena) is not the venue (Aave, Morpho) and is not an input
to any metric. Naming opportunities rather than campaigns means each new weekly
campaign joins without an edit. It is served at `<slug>.paralens.ai`
(`apps/web/src/proxy.ts` rewrites to `/p/[program]`) and opened with a share key
of which only the blake3 hash is stored.

Access is decided in **one place**: the API's `RequestScope` extractor resolves
every request to `Scope::All` (service bearer only — the web server) or
`Scope::Program` (`x-program` + `x-share-key`), and every handler filters through
it. A wrong key, a missing key and an unknown program are the same 404.
`apps/incentives-api/tests/scope.rs` asserts on raw bodies that program A's key
surfaces nothing of B through any route — add a route, and it is covered.

**Platform programs — what the distributor's link reads.** A program with
`audience: platform` (`incentives program add merkl --audience platform …`)
is served at `merkl.paralens.ai` by the same share-key mechanism, but it opens
**only** `/api/programs/:slug/platform`: `RequestScope` answers every other
route with the same 404 as a wrong key, and `PlatformScope` admits only the
operator or a platform key. The view is `economics::platform::platform_view`,
an on-read projection whose type carries no campaign id, opportunity id or
name — rows are venue · chain — so sponsors stay unnamed by construction
(`apps/incentives-api/tests/scope.rs` asserts it on raw bodies). It reads verify
runs from `VerifyStore` (file + `incentive_verify_runs`), which `incentives
verify` now writes along with `wall_seconds` (outside the hash view). A cohort
run sealed before the concurrency check carries an empty
`concurrent_incentives` that means "not checked", so the projection also looks
for sibling campaigns in the listing and only ever says "none found".

`economics::rollup` is the third on-read projection. It reads **one reading per
opportunity — its latest final window** — because weekly campaigns' annualized
spends are rates over consecutive windows and summing them doubles the rate.
Bounds combine across the sum (`Bound::combine`/`ratio`), capital is withheld
when readings mix `AccountScope`s, and a one-reading program must reproduce its
campaign's sealed cost exactly (cohort spend is recovered as `cost × capital`,
since coverage is stored rounded). Other programs appear in a sponsor's
benchmark anonymized to their venue.

`incentives push --to pg` moves a file store into Postgres with
`PgRunStore::import_run`, which keeps each run's recorded write time — stamping
copies with the copy time would tie reruns and resurface superseded runs.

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
