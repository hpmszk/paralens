# Incentives — system design

**Engineering architecture.** Companion to [`README.md`](README.md) (the
decision) and [`architecture.md`](architecture.md) (product layering + Merkl API
map). This document specifies the crate, the data model, the indexing and
reindexing machinery, and the correctness model.

Design constraint driving every decision below: **this is an assurance product.
A number we cannot reproduce is worse than no number.** The system must be able
to re-derive any output it has ever emitted, from archived inputs, bit-for-bit.

---

## 1. Scope and the three modes

One codebase, three modes, selected per run. The first two differ *only* in
whether Merkl's outputs are treated as input or as claim under test; the third
asks a different kind of question entirely.

| | **Derive mode** | **Verify mode** | **Cohort mode** |
|---|---|---|---|
| Question | What did the spend buy? | Did the engine compute what the rules say? | What did the rewarded addresses *do*? |
| Merkl reward shares | **trusted input** | **claim under test — never an input** | trusted for the recipient set and the weights only |
| Position source | `reward_share × TWA_TVL` | reconstructed from chain events | reconstructed from chain events, across three windows |
| Window | campaign, clamped to TVL | campaign, clamped to Merkl's accrual cutoff | baseline + campaign + post horizon |
| Cost | cheap (API + state reads) | expensive (log scan + anchor) | expensive (a wider log scan than verify) |
| Output | efficiency ratio, leverage, concentration, risk | per-recipient derived vs claimed, with divergence | per-recipient before/during/after, reward-weighted retention |

Cohort mode is derive-family: it mints a `ModeToken<Derive>` because it weights
its aggregate by Merkl's reward amounts, so that figure carries `trusted_merkl`
lineage and **I8 forbids presenting it as verification**. Every per-recipient
comparison trusts nothing from Merkl but the address.

The modes share ingestion, storage, adapters and the metric layer. **The trust
boundary is enforced in the type system** (§4), not by discipline.

---

## 2. Position in the workspace

```
crates/core      paralens-core     (lib paralens)   L0–L6 engine
crates/wallet    paralens-wallet   → core           position accounting, replay
crates/incentives paralens-incentives → core          ← NEW
apps/cli         paralens-cli      → core, wallet, incentives   bin: incentives
apps/server      paralens-server   → core
apps/incentives-api paralens-incentives-api → core, incentives   bin: incentives_api
apps/web         (Next.js)         → incentives-api over HTTP
```

The serving layer added on top is read-only and store-backed. `incentives_api`
projects sealed runs out of the `RunStore`; `apps/web` renders them. Neither
touches Merkl or a chain RPC, so producing a run stays exclusively with the CLI
and the pins behind every displayed number remain the ones a run recorded.
`paralens-server` is left alone: it is the stateless transaction engine over
core, and folding a store-backed product surface into it would erode that.

Dependencies still point downward only. The crate depends on **core alone** —
nothing in derive mode needs `paralens-wallet`, and the edge would force a
recompile on every wallet change for no benefit. The wallet edge becomes real
only when verify mode needs the position ledger. Two upstream changes are required (§10) and both are
generic engine work, not product-specific.

```
crates/incentives/
  src/
    merkl/        API client, snapshot archive, typed campaign model
    campaign/     rule model, eligibility predicates, mode routing
    adapters/     protocol state readers (Aave V3, Morpho Blue, ERC-4626 vaults
                  incl. Euler EVK, Dolomite margin, ERC20 balance)
                  + per-chain endpoint resolution
    positions/    event-sourced position series + time-weighted integrals
    economics/    equity, leverage, independent capital, retention
    cohort/       concentration, health-factor risk, before/during/after windows
    verify/       Derived vs Claimed comparison, divergence classification
    index/        chunk planner, cursors, reindex invalidation
    store/        Postgres + blob persistence
    refusal.rs    typed refusals (never emit an unfounded number)
  migrations/     incentives-owned SQL
  tests/
    campaigns/    hermetic per-campaign fixtures (offline, zero network)
    invariants.rs I1–I9, run on every fixture
```

---

## 3. Data model: five layers, explicit lineage

Every layer is a **pure function of the layer below plus a version**. This is
what makes reindexing tractable: a version bump invalidates that layer and
everything downstream, and nothing else.

| Layer | Content | Keyed by | Version | Invalidated by |
|---|---|---|---|---|
| **L0** chain | blocks, txs, logs, traces (Parquet blobs) | `(chain, block range)` | — (immutable) | reorg only |
| **M0** merkl | raw API responses, archived verbatim | `(endpoint, params, fetched_at, root)` | — (append-only) | never |
| **C1** classification | `TransactionAnalysis` → `TxFact`, L6 outcome | `(chain, tx_hash)` | `classifier_version` + `registry_snapshot_id` | engine change |
| **P2** positions | per `(beneficiary, venue, side)` balance series | `(chain, campaign, beneficiary, venue, side)` | `adapter_version` | adapter change |
| **X3** metrics | efficiency, leverage, retention, divergence | `(campaign, run_id)` | `metric_version` | formula change |

**Existing infrastructure this reuses** — none of it needs rebuilding:

- L0 Parquet blob cache with content-addressed keys —
  [`datastore/`](../../../crates/core/src/datastore/), blake3 `hash_id`,
  local / S3 / R2 / Supabase via `BlobStore`.
- Chunk work queue and dual cursors — `chain_chunks`, `chain_cursors`
  (`l0_through_block` **and** `classified_through_block` are already separate,
  which is exactly the L0-vs-C1 split above).
- Deterministic replay and reorg rollback — `ReplayCursor`, `ReplayRecord`,
  `ReorgHandler`, `ReorgPlan`, `position_checkpoints`.
- `classifier_version` already rides on `tx_facts`.

---

## 4. The trust boundary, enforced by types

The single most important correctness property: **in verify mode, a Merkl number
must be structurally incapable of reaching the derivation path.**

```rust
/// A value asserted by Merkl. Evidence, never an input to derivation.
pub struct Claimed<T> { value: T, source: MerklSnapshotId }

/// A value this system computed from chain data it fetched itself.
pub struct Derived<T> { value: T, lineage: Lineage }

impl<T> Claimed<T> {
    /// The ONLY way to read a claim. Returns a comparison, not the value,
    /// so a claim cannot be silently substituted for a derivation.
    pub fn compare(&self, derived: &Derived<T>) -> Divergence where T: Metric;
}
```

- `Claimed<T>` exposes no `into_inner()`, no `Deref`, no arithmetic.
- Derive mode uses a separate, explicit `trusted::from_claim(...)` constructor
  that produces `Derived<T>` with a `Lineage::TrustedMerkl` tag — so *every*
  output carries, in its lineage, whether Merkl was trusted.
- `Lineage` is serialized into every emitted row. A metric whose lineage says
  `TrustedMerkl` can never be presented as verification.

This is the part that makes the two modes safe to share a codebase.

---

## 5. Indexing and reindexing

### 5.1 The unit of work

A **campaign run** is the unit. Given a campaign id, the planner resolves:

```
campaign → computeChainId, distributionChainId,
           contract set (identifier + protocol contracts),
           [startTimestamp, endTimestamp]
         → block range via /v4/block-timestamp (cross-checked against local headers)
         → chunk list
```

Chunks are fixed-width block ranges aligned to a global grid (e.g. 10k blocks),
**not** to campaign boundaries — so two campaigns overlapping in time share
chunks and share cached work. Campaign-edge blocks are handled by clamping at
the integral step (§6.2), not by cutting chunks.

### 5.2 Chunk state machine

Extends the existing `chain_chunks` shape with a stage and a version:

```
(chain_id, from_block, to_block_excl, stage, version) → status
stage ∈ { L0, C1, P2 }
status ∈ { queued, running, done, failed, stale }
```

Rules:

- A chunk advances `L0 → C1 → P2`; a stage may only run when the stage below is
  `done` **at a compatible version**.
- Work is claimed with `UPDATE … SET status='running' WHERE status='queued'
  RETURNING …` so concurrent workers cannot double-claim.
- `failed` carries the error and is retried with backoff; it never blocks other
  chunks.
- Every stage is **idempotent**: re-running writes the same rows (upsert on the
  natural key). Crash mid-chunk is safe.

### 5.3 Reindex = version bump + downward invalidation

```
bump classifier_version  → mark all C1 chunks stale → P2 stale → X3 stale
                           L0 untouched (no refetch, no RPC spend)
bump adapter_version     → P2 stale → X3 stale
bump metric_version      → X3 recompute only (seconds)
```

A reindex is therefore a single `UPDATE … SET status='stale'` plus letting the
workers drain. **L0 is never refetched on a reindex** — it is immutable and
content-addressed, which is the whole reason the L0/C1 cursor split exists.

`incentives reindex --from-stage c1 --campaign <id>` and
`--from-stage c1 --all` are the operator surface.

### 5.4 Reorgs

L0 is the only layer a reorg can invalidate. On detecting a head whose parent is
not our tip, `CheckpointReorgHandler::plan_reorg` returns the common ancestor;
we mark every chunk intersecting `[common_ancestor, old_tip]` stale at **all**
stages and rewind `position_checkpoints`. Campaigns whose window ends before the
common ancestor are unaffected and are not recomputed.

Finality policy: metrics for a campaign are marked `provisional` until
`endTimestamp`'s block is `finality_depth` behind the tip (chain-configured;
default 64 on Ethereum). `final` metrics are never silently recomputed — a
recompute that changes a `final` value raises an alert rather than overwriting.

### 5.5 Merkl snapshots are append-only

Merkl roots update every ~8h and reward files are republished. We therefore
**never overwrite** a Merkl record. Each fetch is archived as a blob keyed by
`hash_id(endpoint, canonical_params, root)` with `fetched_at` and the live root
from `/v4/roots/live`. A campaign run pins the exact snapshot ids it used. This
is what makes a past run reproducible after Merkl's own numbers have moved on.

---

## 6. Core computations, specified exactly

### 6.1 Position series (P2)

For each `(beneficiary, venue, side)` a series of `(block_number, timestamp,
balance: U256)` step points, built from classified events in strict
`(block_number, tx_index, log_index)` order.

Sources, by campaign type (`type` field routes the adapter):

| Campaign type | Venue | Balance source |
|---|---|---|
| `ERC20LOGPROCESSOR` (490 of 835 opportunities) | token = `identifier` | ERC-20 `Transfer` in/out |
| `MORPHOSUPPLY` / `MORPHOCOLLATERAL` / `MORPHOBORROW` | Morpho market id | `MorphoActionRef` (already typed in core) |
| `MORPHOVAULT` | vault | ERC-4626 share balance |
| `AAVE_*` | reserve | aToken / variableDebtToken `Transfer` + `Mint`/`Burn` |
| anything else | — | **refuse** (§8) |

### 6.2 Time-weighted average, in integer arithmetic

Over `[t0, t1]` clamped to the campaign window, with step points `p_i`:

```
TWA_numerator = Σ balance_i · (min(t_{i+1}, t1) − max(t_i, t0))     [U256·u64]
TWA           = TWA_numerator / (t1 − t0)
```

No floating point anywhere in the integral. Balances stay in token base units;
USD conversion happens once, at the end, against a pinned `PriceSnapshot`
(core's existing `price_snapshot_id` mechanism), never inside the accumulation.

### 6.3 Equity, leverage, independent capital

At each evaluation timestamp `t`, across **all** venues for a beneficiary:

```
gross(t)  = Σ_v collateral_v(t) · price_v(t)
debt(t)   = Σ_v debt_v(t)       · price_v(t)
equity(t) = gross(t) − debt(t)
leverage(t) = gross(t) / equity(t)            [refuse if equity ≤ 0]

independent_capital_i = campaign_gross_i · (equity / account_gross)
                                              ← attribute the observed equity
                                                RATIO to the campaign position;
                                                ≤ gross by construction
```

`independent_capital` is emitted with `bound: Upper` unless a provenance run has
established that the equity is not itself borrowed elsewhere. That qualifier is
part of the value, not a footnote — the type carries it, and the renderer must
print it.

### 6.4 The efficiency ratio (X3)

```
effective_cost_of_capital = annualized_reward_spend / independent_capital
```

reported beside the advertised APR. The independent-capital figure is already
time-weighted, so it is **not** averaged a second time here. Its bound
propagates through the ratio algebra rather than being asserted. Direction of every bound is tracked
and propagated; we never report a bounded quantity as a point estimate.

### 6.5 Verification (verify mode only)

```
derived_share_i = TWA_i / Σ_j TWA_j
claimed_share_i = reward_i / Σ_j reward_j        ← Claimed<_>
divergence_i    = derived_share_i − claimed_share_i
```

Divergences are classified, not merely reported:

| Class | Cause | Action |
|---|---|---|
| `WithinTolerance` | rounding, sampling cadence | none |
| `ScoringRule` | campaign uses `max balance scoring` / caps / boosts | re-derive under that rule, then re-compare |
| `Forwarding` | recipient is a known forwarder; claim is post-forwarding | expand to end users, re-compare |
| `Eligibility` | hook (e.g. `healthFactorThreshold`) excluded a period | re-derive with the hook applied |
| `Unexplained` | none of the above | **the finding** — escalate with evidence |

Only `Unexplained` is a verification finding. Everything else is our model being
incomplete, and the architecture treats it that way by default.

**Built** as `verify::divergence`, with two classes the original table missed:

* `Rebasing` — the asset accrues without emitting transfers, so no event
  reconstruction can track it. Outranks everything, including agreement: a
  number that happens to line up on an unreconstructable asset is not evidence.
* `ReconstructionFailed` — the I5 anchor did not hold, so nothing has been
  established either way.

Shares are renormalized over the **measured** subset on both sides. Comparing a
derived share of the top-N against a claimed share of the whole campaign would
show a divergence for every recipient — an artefact of sampling, not a finding.

---

## 7. Storage schema

Postgres for state and metrics; blobs for raw payloads. Mirrors the existing
`Persistence` pattern (`DATABASE_URL` optional → falls back to local files, so
the whole system runs with no infrastructure).

```sql
-- Merkl claims, append-only, one row per observed snapshot
merkl_campaigns(campaign_id, compute_chain_id, distribution_chain_id, type,
                identifier, creator, start_ts, end_ts, params JSONB,
                snapshot_id, fetched_at, PRIMARY KEY(campaign_id, snapshot_id));

merkl_rewards(campaign_id, snapshot_id, recipient, amount NUMERIC,
              claimed NUMERIC, pending NUMERIC, reason,
              PRIMARY KEY(campaign_id, snapshot_id, recipient));

merkl_roots(chain_id, root, end_of_dispute_period, observed_at,
            PRIMARY KEY(chain_id, root));

-- Derived position series (P2)
position_points(chain_id, beneficiary, protocol, venue_id, side,
                block_number, block_timestamp, balance NUMERIC,
                adapter_version, PRIMARY KEY(chain_id, beneficiary, protocol,
                venue_id, side, block_number));

-- Indexing state
incentive_chunks(chain_id, from_block, to_block_excl, stage, version,
                 status, error, claimed_by, claimed_at, completed_at,
                 PRIMARY KEY(chain_id, from_block, to_block_excl, stage, version));

-- Outputs, immutable per run
campaign_runs(run_id UUID PRIMARY KEY, campaign_id, mode, started_at,
              classifier_version, registry_snapshot_id, adapter_version,
              metric_version, price_snapshot_id, merkl_snapshot_ids TEXT[],
              l0_range int8range, output_hash TEXT, finality TEXT);

campaign_metrics(run_id, metric, value NUMERIC, bound TEXT, lineage JSONB,
                 PRIMARY KEY(run_id, metric));

recipient_metrics(run_id, recipient, derived_share NUMERIC,
                  claimed_share NUMERIC, divergence NUMERIC,
                  divergence_class TEXT, twa_gross NUMERIC, twa_equity NUMERIC,
                  evidence JSONB, PRIMARY KEY(run_id, recipient));

refusals(run_id, scope, code, detail, PRIMARY KEY(run_id, scope, code));
```

`campaign_runs` is the reproducibility record: it pins every version and every
input id. `output_hash` is the determinism anchor (§8.1).

---

## 8. Correctness model

### 8.1 Determinism

`output_hash = blake3(canonical_json(all X3 rows for the run))`. Re-running a run
with the same `campaign_runs` pins **must** produce the same hash; CI asserts it
on every fixture.

**Why I10 exists.** A live Base campaign ($17.5M/yr, `MORPHOCOLLATERAL` on
chain 8453) was run against an Ethereum endpoint. The run read Ethereum's Morpho
singleton for a Base market id, which did not exist there, so the contract
returned all-zero params and the unset-market guard refused — reported,
unhelpfully, as `returned 160 bytes for idToMarketParams, expected at least 160`.
That refusal was luck, not design: a market id colliding with a real mainnet
market would have reported an unrelated market's positions as the campaign's
capital, carrying correct `chain_state` lineage and an `output_hash` that
re-derives. **A wrong number that reproduces is the worst output this system can
emit**, and nothing in the pipeline was checking the one fact that prevents it.
Pinned by `base/wrong_chain_state_read`, whose state is deliberately readable so
that a regression produces numbers rather than an absence.

Enumerated determinism hazards and their required mitigations:

| Hazard | Mitigation |
|---|---|
| `HashMap` iteration order | `BTreeMap`/`BTreeSet` in any path feeding output; sort before serializing |
| Float accumulation order | integer/fixed-point only in accumulation (core's `FixedPointAmount`/`I256`) |
| Wall clock | forbidden; all time from block timestamps or pinned snapshots |
| Concurrency | `FuturesUnordered` permitted for fetching; results **re-sorted** by `(block_number, tx_index, log_index)` before application |
| Live prices | pinned `PriceSnapshot` per run, never a live call |
| Merkl drift | pinned `snapshot_id`, never "latest" |

### 8.2 Invariants — run on every fixture, non-negotiable

Modelled on the corpus's G1–G10 and enforced the same way: tighten, never loosen.

| | Invariant |
|---|---|
| **I1** | Derived shares sum to 1 (within `1e-12`) |
| **I2** | Every claimed recipient appears in the derived set, or carries a typed refusal explaining why |
| **I3** | Position balances are non-negative; a series never goes negative at any step. *Deferred with I5* |
| **I4** | `equity ≤ gross`; `independent_capital ≤ TWA(gross)` |
| **I5** | **Reconstruction anchor** — for a sample of `(beneficiary, venue, block)`, the event-derived balance equals an `eth_call` at that exact block. Exact equality, not a tolerance. **Built** for ERC-20 (`positions::anchor`), verified against mainnet |
| **I6** | Determinism — the same run twice yields the identical `output_hash` |
| **I7** | Conservation — `Σ recipient rewards == campaign total distributed` (from `Claimed`, checked, not assumed) |
| **I8** | Every emitted metric carries a `Lineage`; no metric with `Lineage::TrustedMerkl` is presented as verification |
| **I9** | Cohort sections are shares in `[0,1]` with coherent counts, and a section that exists was measured — absence stays `None`, never a zero |
| **I11** | **Read beats estimate** — where a `CampaignVenue`-scoped reading exists, it *is* the campaign position and supersedes `share × TVL`. The estimate is only used when no venue reading is available, and a `WholeAccount` reading never substitutes for it (it describes the address, not the position). Conversion to USD requires a published price for the reading's own denomination |
| **I10** | **Chain identity** — a position is read only from the campaign's own `computeChainId`, and only from an endpoint that *reports* that chain id. Enforced at three points: reader construction (`leverage_reader_for`), the run itself (a `ChainAccess` on another chain is dropped with an `UnknownChain` refusal before any read), and the endpoint (`RpcClient::verify_chain` calls `eth_chainId`, because a declared chain is not a measured one) |

**I5 is the load-bearing one.** It is what earns the right to say our
reconstruction is correct, and it is cheap: one `eth_call` per sample. Merkl runs
the same check at 1% tolerance; we require exact equality and refuse on
mismatch.

**Built and validated against mainnet.** `incentives anchor` seeds from one
on-chain read, rebuilds the balance forward from `Transfer` logs, and compares
against independent reads at sampled blocks:

* **Pass**: an actively-traded USDC holder over 30 blocks — 105 transfers, six
  sample points, exact match to the base unit on a ~$627M balance.
* **Fail, correctly**: `aEthUSDe` — the token the flagship campaign is
  denominated in — is a **rebasing** aToken. Its balance accrues interest with
  no `Transfer` event, so an event reconstruction is flat while the chain grows.
  The anchor refuses and classifies it as `AnchorFailure::Rebasing`.

That second case is why exact equality is not pedantry. The observed drift was
~0.0000000069% — four orders of magnitude inside the 1% tolerance Merkl's own
reconciliation uses, and it means an entire asset class cannot be verified from
logs at all. A tolerance-based check would have reported a confident, wrong
time-weighted average. The measurement is pinned as a regression test.

**Consequence for verify mode:** rebasing collateral needs a share/index-based
reconstruction, not a transfer-based one. That is now a known, typed gap rather
than a silent error.

### Verified against a live campaign

`incentives verify` was run end to end against a real Merkl campaign
(sky.money USDT Savings V2 on Morpho, Ethereum), reconstructing the top 20
recipients from HyperSync `Transfer` logs:

* **20 of 20 reconstructed**, every I5 anchor verified against independent
  on-chain reads, in **18 seconds**.
* Derived shares reproduce Merkl's claim to ~7 decimal places — e.g. `0.73044348`
  claimed against `0.72992620` derived.
* **Reproducible**: two independent runs produced the identical `output_hash`.

Two modelling errors surfaced that no hermetic test would have caught, and both
are now fixed:

1. **The time integral overflowed.** A real holding (~4.2e25 base units) times a
   seven-day window is a ~2.3e31 numerator against a 96-bit decimal ceiling of
   ~7.9e28. `checked_mul` returned `None` and the caller turned it into a zero,
   so every derived share silently became blank. The integral now runs in
   `U256`, and a failed average is a refusal rather than a zero.
2. **The tolerance was absolute, which is the wrong model.** A flat `1e-4` band
   is 0.014% of a 0.73 share and 3% of a 0.003 share, so it over-flagged the
   dominant holders and under-flagged the marginal ones. Tolerance is now the
   larger of an absolute floor and a relative band.

#### The window was measured against the wrong clock — now fixed

The run's first finding turned out to be a genuine gap in this design rather
than a Merkl error. Nineteen recipients diverged by
*exactly* 0.071% and one by **−11.8%** — the signature of renormalization around
a single discrepant member. That address had held 985,650 shares and exited ~40%
of the way through the window. Because Merkl's `amount` accrues to its latest
root while our window is clamped to the last TVL observation, an address whose
contribution is *fixed* has its share inflated by the shorter denominator. The
window ratio alone predicted 0.889 against an observed 0.894. That is now the
typed class `WindowAlignment`, and it applies **only** to recipients whose
balance changed — a constant holder's share is unaffected by where the window
ends, so the explanation cannot become a catch-all.

**The underlying cause is now fixed rather than merely classified.** Verify mode
no longer clamps to the last TVL observation at all; it clamps to Merkl's own
accrual cutoff, taken from `/v4/roots/live` as `endOfDisputePeriod`, and pins the
root hash into the run so a replay compares against the same numbers.

That cutoff was **identified empirically, not assumed**. Treating the exited
holder as a clock — its absolute contribution is fixed, so its share ratio
reveals the denominator — implied a window of 612,040 seconds against the
reported `endOfDisputePeriod` of 612,000. A **40-second** agreement over a
seven-day span.

The effect on the live run:

| | TVL-clamped window | Root-pinned window |
|---|---|---|
| Cohort divergence | 0.071% | **0.0075%** |
| Exited holder | −11.85% | **−1.26%** |
| Findings (top 20) | 1 | **0** |

Derive mode still clamps to TVL observations, because it needs TVL history for
its denominator. The two modes answer different questions and now measure
against the clocks their own answers depend on.

#### The residual is Merkl's discretization, and it is bounded

The −1.26% that survived is not noise. Merkl recomputes roughly every two hours,
so its integral is a step approximation: a balance change landing mid-interval
is attributed to a boundary, shifting that holder's contribution by up to one
cadence. The relative error that can produce is at most
`cadence / holding_duration` on that holder's own share.

Measured: the exited holder held for 212,459 seconds, giving a bound of
**3.39%** against an observed **1.26%**. That is now the class
`ComputationCadence`, with the bound computed per recipient from the
reconstruction itself. A constant holder's bound is **zero** — a flat balance
integrates identically however coarsely it is sampled — so the latitude cannot
spread to addresses that never moved.

**Scaled result:** 60 of 60 recipients reconstructed, every divergence
explained, 0 findings, in 3.5 minutes. Reproducible across runs.

### 8.1a Protocol readers — and why the selector is an allowlist

Leverage and risk need a per-protocol reader, chosen by campaign **type**:

| Campaign types | Reader | Denomination | Scope |
|---|---|---|---|
| `AAVE_SUPPLY`, `AAVE_BORROW`, `AAVE_NET_LENDING` | `aave_v3` | **USD** (`getUserAccountData` is 1e8-scaled USD) | `WholeAccount` |
| `MORPHOSUPPLY`, `MORPHOCOLLATERAL`, `MORPHOBORROW` | `morpho_blue` | **the market's loan token** | `CampaignVenue` |
| everything else | none | — | — |

Morpho has no USD anywhere in the path: a position is per-market, held as
*shares*, and the only price available is the market oracle quoting collateral
**in the loan token**. So the reader reports loan-token units and says so —
`AccountState::denomination`. That costs nothing downstream, because the
efficiency metric consumes only the dimensionless `equity_ratio`; the USD in
`independent_capital` comes from Merkl's TVL. Units could leak only through a
rendered `gross`/`debt`, which is what the field exists to prevent.

Share→asset conversion mirrors Morpho's `SharesMathLib` exactly — virtual
shares included — and rounds as Morpho rounds: **up** for debt, **down** for
supply. Every intermediate stays in `U256`; `collateral × price` reaches ~5.8e49
on a real position, four orders past `Decimal`'s ceiling.

**The selector is an explicit allowlist, not a prefix match**, and two
exclusions are the reason:

- `MORPHOVAULT` — a MetaMorpho vault campaign rewards holders of *vault shares*.
  The vault holds the Blue position, not the recipient, so reading the
  recipient's Blue position returns a confident zero.
- `AAVE_V4_*` — V4 is a different pool contract. Read through the V3 Pool it
  returns that address's unrelated V3 position.

Both are coverage gaps the run reports, and both are strictly better than a
number about the wrong position. A prefix match shipped briefly and a unit test
caught `MORPHOVAULT` before it ran.

### 8.2a Cohort behavior — facts, not causes

Derive and verify answer questions about a campaign's *numbers*. A third
module, `cohort/`, answers one about its *participants*, because a campaign with
215 recipients and 10 that matter is not a campaign with 215 participants and no
figure a sponsor sees says so.

| Section | Source | Lineage |
|---|---|---|
| `concentration` — top-N share, HHI, `recipients_to_half` | Merkl's published rewards, all recipients | `trusted_merkl` (I8: never presented as verifying Merkl) |
| `risk` — health-factor distribution, reward-weighted | chain reads, sampled recipients only | `chain_state` |
| `windows` — baseline / campaign / post | derived from the campaign window | — |

Three rules run through all of it:

1. **Absence is not zero.** Every summary returns `None` when nothing was
   measured. "No recipient reported a health factor" and "no recipient is near
   liquidation" are opposite findings that a zeroed section renders identically;
   invariant **I9** enforces the distinction and the renderer prints
   `not measured` rather than omitting the line.
2. **Facts, not causes.** `windows` exists so *changed versus baseline* is a
   measurement. The baseline is the **same length** as the campaign, because a
   shorter one would make "larger during" partly an artifact of measuring for
   longer. It never becomes *caused by*: nothing controls for what else happened
   in those intervals, and the type names (`during_vs_baseline`, not
   `incentive_effect`) are chosen so a caller cannot write that by accident.
   Retention carries a `retention_is_final` flag, because a campaign that ended
   an hour ago has a figure that moves hourly.
3. **Weighting is the measurement.** Risk is weighted by reward, not counted by
   address: nine safe dust positions beside one dominant thin one is a cohort
   that is 10% thin by count and 90% thin by what the program actually paid for.

Measured on the flagship fixture: two addresses are half the program, the top
ten hold 96.4%, and seven of ten sampled recipients sit below a 1.05 health
factor carrying 95.7% of the measured reward weight.

### 8.3 Hermetic fixtures — THE RULE, extended

Per [`CLAUDE.md`](../../../CLAUDE.md), engine work lands corpus fixtures. This
project carries the analogous rule:

> **Every campaign type we support, and every divergence class we learn to
> explain, lands a fixture in `crates/incentives/tests/campaigns/` in the same
> change.**

```
tests/campaigns/<chain>/<campaign_id>/
  merkl.json      frozen API responses (campaign, rewards, tvl-records, roots)
  chain/          frozen L0 (tx.json/trace.json per tx) — FixtureProvider
  state.json      frozen eth_call responses for the I5 anchor
  expected.json   derived shares, metrics, refusals, output_hash
```

Served by a `FixtureMerklClient` + core's existing `FixtureProvider`, so the
suite runs with **zero network and zero env vars** — the same property that makes
the core corpus trustworthy. A frozen `state.json` is what lets I5 run offline.

### 8.4 Refuse, never guess

Core already refuses rather than fabricating (`EconomicRefusal`,
`unsupported_accounting_claims`). This crate inherits the discipline. Typed
refusals, each surfacing in `refusals` and suppressing the dependent metric:

`UnsupportedCampaignType` · `NonMonotonicScoring` (scoring not known to be
time-weighted-proportional) · `TvlScopeMismatch` (concurrent campaigns share one
pool's TVL) · `EligibilityListPresent` (a blacklist or whitelist narrows the
scored set below the TVL it would multiply) · `ForwardedPosition` (rewarded but
holds nothing directly) · `SpendUnreconciled` · `RewardSetIncomplete` ·
`UnpricedAsset` · `EquityNonPositive` · `UnknownChain` · `InsufficientFinality` ·
`StateReadFailed`.

A campaign with any refusal still emits every metric that does not depend on the
refused input, and the report states plainly which numbers are absent and why. A
partial answer with an honest gap is correct; a complete answer with a guess is
not.

---

## 9. Failure modes

| Failure | Handling |
|---|---|
| Merkl changes API shape | raw JSON archived first, then parsed by a versioned decoder; parse failure is a hard error, never a silent default |
| Merkl retroactively revises rewards | snapshots are append-only and pinned per run; a revision creates a new snapshot and a new run, and the delta is itself a reportable finding |
| Capped / boosted campaigns break `reward ≈ contribution` | detected from `params` (`max balance scoring`, boosts, `blacklist`/`whitelist`); routed to the rule-aware derivation or refused via `NonMonotonicScoring` |
| Recipient is a forwarder | checked against Merkl's forwarder set; expanded to end users, or refused via `ForwarderUnresolved` |
| Cross-chain campaign (`computeChainId ≠ distributionChainId`) | both ids are first-class in the schema; activity indexed on compute chain, claims on distribution chain |
| Reorg | §5.4 |
| Rate limits (10 req/s anonymous) | token-bucket limiter, persistent retry queue, developer API key for production and for the `x-api-key`-gated tree-diff endpoints |
| Unpriceable asset | `UnpricedAsset` refusal; USD metrics suppressed, native-unit metrics still emitted |
| Partial L0 | chunk stays `failed`; dependent stages never run on incomplete input |

---

## 10. Upstream changes — **both landed 2026-09-22**

Both were generic engine work in core/wallet, and both are now done:

1. ~~**Populate `PositionDelta` quantities** (core, L6).~~ **DONE.**
   `attach_quantities` ([`position_delta.rs:414`](../../../crates/core/src/l6_economic/position_delta.rs#L414))
   and `attach_morpho_quantities` (`:561`) fill `asset_deltas` / `debt_deltas`
   from TVFG edges; wired at
   [`builder.rs:87`](../../../crates/core/src/l6_economic/builder.rs#L87).
   **8 corpus fixtures pin non-zero quantities.**
2. ~~**Position ledger write path** (wallet).~~ **DONE.**
   `upsert_position_account` ([`storage.rs:65`](../../../crates/wallet/src/position_accounting/storage.rs#L65)),
   the [`position_accounts`](../../../crates/wallet/migrations/20260922100000_position_accounts.sql)
   migration, and the `apply_report` branch
   ([`engine.rs:425`](../../../crates/wallet/src/position_accounting/engine.rs#L425))
   all exist, with real impls in both stores.

**What actually remains** (see
[`incentive-integrity.md`](incentive-integrity.md) §6.2a): no production path
reads or persists position accounts — every driver builds an
`InMemoryPositionStore`, replays and drops it; `PgPositionStore`'s
`checkpoint`/`rewind_to_block` does not cover `position_accounts`, so a
PG-backed reorg strands them; quantity coverage is Morpho-only in practice, with
zero Aave fixtures; and no loop/recursion detection exists anywhere.

Still outstanding: wire `protocol_activity_query`
([`wallet_query.rs:173`](../../../crates/core/src/wallet_query.rs#L173)), which
exists with no callers, into the chunk L0 stage.

---

## 11. Build order

| Phase | Deliverable | Upstream needed |
|---|---|---|
| **0** | Crate skeleton, migrations, `Claimed`/`Derived`/`Lineage`, refusal types, fixture harness | none |
| **1** | `merkl/` client + snapshot archive; campaign model from `params` | none |
| **2** | `adapters/` state readers (ERC20 `balanceOf`, Aave `getUserAccountData`, Morpho `position()`) | none |
| **3** | **Derive mode end to end** — efficiency, leverage, retention for the top 40 ETH/Base opportunities | none |
| **4** | `index/` chunk planner + reindex + reorg wiring | none |
| **5** | `positions/` event-sourced series + I5 anchor, one protocol (Morpho) | ~~(1) and (2)~~ — both landed; the series was in fact built independently of them, on raw `Transfer` logs |
| **6** | **Verify mode** — derived vs claimed, divergence classification | **Built** |

Phases 0–4 require **no engine change at all** and answer the product question in
[`README.md`](README.md). Phase 5 is where the experiment that decides both
products runs. Do not start phase 5 before phase 3 has produced numbers.

---

## 12. Open questions

1. **Sampling density for I5.** Exact equality at every block is unaffordable;
   the fixture suite should establish how sparse a sample can be before a
   seeded, known-divergent campaign stops being caught.
2. **Interior price points.** `equity(t)` needs prices at each step. Pinning one
   snapshot per run is deterministic but wrong across volatile windows; pinning
   per-day snapshots is more accurate and more expensive. Decide empirically on
   a stablecoin campaign first, where it does not matter.
3. **Developer API key.** The tree-diff endpoints (`/v4/historical/*`) return 401
   unauthenticated. Obtain a key before phase 6 — verify mode's per-epoch
   comparison depends on them.
4. **Adapter promotion.** If state readers prove generally useful, they belong in
   core beside the registry rather than in this crate. Revisit after phase 3.
