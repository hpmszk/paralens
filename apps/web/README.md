# Incentive intelligence

The application layer over sealed incentive runs. It renders `CampaignReport`
artifacts the `incentives` CLI wrote; it computes nothing, and reaches neither
Merkl nor a chain RPC.

## Speed

Production TTFB is 6–11ms per route. Two things keep it there:

- **The API carries its own projections.** `RunSummary` includes the capital
  composition, so `/capital` is a single request rather than one listing plus a
  full run fetch per campaign. The file backend already deserializes each report
  to project it, so this costs nothing to compute.
- **Bulk endpoints for bulk questions.** `/api/cohorts` answers for every
  campaign in one store scan; asking per campaign meant re-scanning the whole
  store once per campaign.

Every route has a `loading.tsx` whose skeleton mirrors the real geometry, so
navigation is immediate and arriving content settles into space already held for
it rather than shifting the page.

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

**The ground is drafting paper.** A cool ink field (`#0c0f16`) carrying a 32px
grid and one soft lift where the eye lands, painted entirely with
`background-image` on a fixed attachment — no elements, no scroll repaints,
nothing to hydrate. Everything printed on it is warm (`#ece5d8`): cool paper,
warm graphite.

**Two faces, both variable.** Newsreader carries the claims — an editorial serif
gives a measured finding the register of a research note rather than a dashboard
tile. Archivo carries everything countable; its tabular figures are what make
columns comparable down a page. Hashes use the platform's own monospace, because
a third family for hex digits is a request that buys nothing. Neither declares a
`weight` array: naming weights makes `next/font` fetch one static instance per
weight, and omitting it fetches the variable file once (~90KB preloaded for both
families, against 303KB when weights were named).

**Colour carries meaning or nothing.** One data hue (`#2f93c9`) and one
annotation hue (`#d2592d`) — the draughtsman's red pencil, which marks what is
being pointed at and never more than one thing at a time. Validated against the
ink surface: lightness inside the dark band, chroma above the gray floor,
contrast ≥ 3:1, CVD separation ΔE 22.2 deutan / 31.5 tritan against a target
of 8. Status colours appear only behind words. The debt-financed segment is
hatched as well as coloured, so identity survives colour-vision differences,
print and forced-colours mode.

**Motion degrades to being there.** One orchestrated entrance per page: sections
rise on a 45ms tread, CSS-only, disabled under reduced-motion. It animates
`transform` and nothing else. An entrance that starts at `opacity: 0` or
`scaleX(0)` is one frozen timeline away from hiding the content — a backgrounded
tab, a throttled renderer — and there is no way back. This is why the capital
composition bar, the most important shape in the product, does not fill from
zero.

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
