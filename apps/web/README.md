# apps/web — paralens.ai

One Next.js 16 app for everything a browser sees:

| Where | What | Root layout |
|---|---|---|
| `paralens.ai/` | landing, products, `/products/incentives` | `(site)` — Tailwind 4 |
| `/txn`, `/tx/[hash]` | transaction explorer (beta, waitlist-gated; not linked from the site) | `(site)` |
| `/docs` | Mintlify, proxied (`next.config.ts`; not linked from the site) | — |
| `/incentives/*` | operator explorer over every sealed run | `(incentives)` — plain CSS |
| `<slug>.paralens.ai` → `/p/[program]` | a sponsor's program report, opened by share link | `(incentives)` |

Two root layouts, so the landing site's Tailwind and the explorer's stylesheet
never load on the same page. Deploying: [`docs/deploy.md`](../../docs/deploy.md).

## Run it

```bash
cp apps/web/.env.example apps/web/.env.local                     # all optional locally
cargo run -p paralens-incentives-api --bin incentives_api         # :8090, for /incentives and /p
cargo run --bin server                                            # :8080, for /txn
npm install --prefix apps/web && npm run dev --prefix apps/web    # :3000
```

A program report locally: `cargo run --bin incentives -- program add demo
--name Demo --opportunity <id>`, then open the printed link with the host
swapped for `demo.localhost:3000`.

`npm run lint`, `npm run typecheck` and `npm run build` are what CI runs.

## Layout

```
src/styles/geist.css         the design system: every colour, radius and font variable
src/components/Logo.tsx      the one logo
src/lib/fonts.ts             Geist Sans + Geist Mono, loaded once
src/proxy.ts                 host routing: <slug>.paralens.ai → /p/<slug>; share-key and admin cookies
src/app/(site)/              landing, products, txn — root layout with Tailwind
src/app/(incentives)/        incentives/* (operator) and p/[program]/* (sponsor)
src/app/api/                 waitlist, survey, analyze proxy (route handlers)
src/app/global-not-found.tsx 404 for URLs no root layout owns
src/features/site/           landing components and screens
src/features/txn/            transaction explorer (components, lib, dashboard.css)
src/features/incentives/     explorer + reports: components, views, lib, incentives.css
src/lib/                     shared server code: engine routing, Supabase, access names
db/migrations/               Supabase SQL for the waitlist and survey tables
```

## Access

- **Program reports** are unlisted. `?k=<key>` is moved into an httpOnly cookie
  and redirected away. Every read sends the key server-to-server, and the
  incentives API decides what it opens. Responses are `noindex` and
  `no-referrer`.
- **`/incentives`** is the operator's view of every program. Open it once with
  `?admin=$INCENTIVES_ADMIN_KEY`. In production it is closed while that
  variable is unset.
- **`/txn`** is gated by the Supabase waitlist. To approve a user, set
  `status = approved` in the `waitlist` table, or
  `curl -X POST -H "x-admin-secret: $ADMIN_SECRET" -d '{"email":"…","status":"approved"}' /api/admin/waitlist`.
  Report requests from `/products/incentives` land in the same table, with a
  note.

## Incentive views

Pages are ordered by the question a sponsor asks, not by the data model. The
explorer answers: where did the money go (`/incentives`), which programs exist
(`/campaigns`), what kind of capital (`/capital`), what the rewarded addresses
did (`/recipients`), and whether it stayed (`/cohorts`). A program report
answers the same questions for one sponsor, against an anonymized field.

The UI is a **reader**. Program rollups and the benchmark are computed by the
API (`crates/incentives/src/economics/rollup.rs`), never here.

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

## Design rules

**Hierarchy comes from type and space.** Surfaces are flat, borders are
hairlines, nothing nests more than one level deep.

**Two looks.** The landing site keeps the original paralens.ai brand
(`src/features/site/site.css`: Clash Display, cyan/violet). Everything behind
it — `/txn`, `/incentives`, program reports — is one Geist system:

**Geist, dark.** `src/styles/geist.css` holds every value —
Vercel's gray scale on a `#000` page with `#0a0a0a` surfaces, 1px `#1f1f1f`
borders, 6/8/12px radii, Geist Sans for everything and Geist Mono for hashes,
addresses and small labels. The tx explorer's `pl-*` names (scoped to
`.pl-dashboard`, since it shares the landing's root layout) and the explorer's
short variable names are mappings onto it. Fonts load once in `src/lib/fonts.ts`
as variable files, so no weight list and one request per family.

**One logo.** The landing mark, keyed to transparent (`public/paralens-mark.png`
from `public/paralens-logo.jpg`) and rendered by `src/components/Logo.tsx`.
Headers show mark · slash · place, as on vercel.com; there is no wordmark.

**Colour carries meaning or nothing.** One data hue (`#0070f3`, Geist blue) and
one annotation hue (`#d97706`), which marks what is being pointed at and never
more than one thing at a time. Validated against `#000` and `#0a0a0a`:
lightness inside the dark band, chroma above the gray floor, contrast ≥ 3:1,
CVD separation ΔE 32.0 protan / 28.8 tritan against a target of 8. Status
colours appear only behind words. The debt-financed segment is hatched as well
as coloured, so identity survives colour-vision differences, print and
forced-colours mode.

**Nothing starts invisible.** No entrance animations anywhere; only the loading
skeleton moves, and not under reduced motion. An entrance that starts at
`opacity: 0` or `scaleX(0)` is one frozen timeline away from hiding the
content — a backgrounded tab, a throttled renderer — and there is no way back.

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

## Types

`src/features/incentives/lib/types.ts` is hand-mirrored from
`crates/incentives/src/report/artifact.rs` and, for programs, from
`economics/rollup.rs`, `program.rs` and `apps/incentives-api/src/lib.rs`.
Changing the artifact means changing both. Values arrive as decimal strings and
stay strings until formatted: `0.3867975143314419642687341588` does not survive
an `f64`.
