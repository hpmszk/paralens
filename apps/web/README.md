# Incentive intelligence

The application layer over sealed incentive runs. It renders `CampaignReport`
artifacts the `incentives` CLI wrote; it computes nothing, and reaches neither
Merkl nor a chain RPC.

## Run it

```bash
cargo run -p paralens-incentives-api --bin incentives_api
```

```bash
npm install --prefix apps/web && npm run dev --prefix apps/web
```

`INCENTIVES_API_URL` (default `http://127.0.0.1:8090`) is read **server-side
only** — the browser never calls the API, so it needs no CORS and no public
exposure.

## Information architecture

Pages are ordered by the question a sponsor asks, not by the data model.

| Route | Answers |
|---|---|
| `/` | Where did the money go, and what is worth investigating? |
| `/campaigns` | Which programs exist, and which can be priced at all? |
| `/campaigns/[id]` | What did **this** campaign buy? |
| `/capital` | What kind of capital did the spend attract? |
| `/recipients` | What did the rewarded addresses actually do? |
| `/cohorts` | Did the capital stay? |

## Design rules

**Hierarchy comes from type and space.** Surfaces are flat, borders are
hairlines, nothing nests more than one level deep.

**Colour carries meaning or nothing.** One data hue (`#4c8de0`) and one emphasis
hue (`#b8821c`), both validated against the near-black surface: lightness inside
the dark band, contrast ≥ 3:1, colour-vision separation ΔE 25.9 protan / 21.8
tritan against a target of 8. Status colours appear only behind words. The
borrowed-capital segment is hatched as well as coloured, so identity survives
colour-vision differences, print and forced-colours mode.

**A number never renders without its bound.** `MetricRow` arrives as
`{value, bound, lineage}`; the `≥ ≤ ~` prefix and the styling both derive from
`bound`, so there is no code path that emits a bare figure.

**A withheld figure keeps its space** and states its reason where the digits
would be. A campaign with no cost figure is a finding about the campaign, not a
gap in the layout.

**Unread is never zero.** In every table a dash means no position could be read,
and sorting keeps those rows last in *both* directions — a leverage column must
not present the unmeasured as unlevered.

**Every chart names the question it answers.** `ChartCard` requires a `question`
prop: a visualization that cannot state what decision it supports does not
belong here.

## What the product will not draw

Baseline → campaign → post is a major concept and is deliberately blank today.
Retention is read 48 hours after a campaign ends; every campaign in the store has
an analysis window clamped to the chain tip, so the post window is zero-length.
The page says so instead of drawing a flat line, because a campaign that has not
ended has not retained anything yet.

The same discipline governs the behavioral bands: `Recursive`, `Levered`,
`Unlevered` and `Position unread` are single-window readings of capital
structure. **New capital**, **persistent capital** and **exited after rewards**
are three-window statements and appear only once a cohort run exists.

## Layout

```
src/lib/types.ts       hand-mirrored from crates/incentives/src/report/artifact.rs
src/lib/api.ts         server-side fetch layer
src/lib/format.ts      decimal-string formatting; nothing becomes a float until render
src/lib/behavior.ts    behavioral bands derived from measured leverage
src/components/shell/  AppShell, Sidebar, TopBar
src/components/ui/     Metric, Insight, ChartCard, EmptyState, Chip
src/components/charts/ hand-rolled SVG: concentration, scatter, distribution, composition
src/components/tables/ DataTable (sticky, sortable, expandable) + the two ledgers
```

Values arrive as decimal strings and stay strings until formatted:
`0.3867975143314419642687341588` does not survive an `f64`, and this reader has
no business rounding a figure the engine kept exact.

Changing `CampaignReport` in the Rust crate means changing `types.ts` too.
