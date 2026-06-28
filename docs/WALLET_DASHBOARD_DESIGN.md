# ParaLens Wallet Intelligence Dashboard — Design Guide

Every wallet-intelligence dashboard ParaLens emits is an instance of one shared
design system. New dashboards **must** be built on this shell, not from scratch.

Shared source of truth lives in `tmp/_shared/paralens-dashboard/`:

```
tmp/_shared/paralens-dashboard/
  theme.css            # all tokens + every pl-* component (required)
  dashboard.js         # tab routing, keyboard nav, Chart.js defaults, window.plDashboard
  shell.html           # the DOM skeleton to copy
  chart.umd.min.js     # vendored Chart.js 4.4.1 (for inlining)
  inline.py            # makes a dashboard self-contained (final build step)
```

**Ship a single self-contained file.** Develop against the shared files via
relative `<link>`/`<script>`, but the **delivered** dashboard must inline
everything — CSS, `dashboard.js`, and Chart.js — so it renders standalone with
no sibling files and no network. A dashboard you can't email or drop in Slack on
its own is not done. Run the inliner as the last build step:

```
python3 tmp/_shared/paralens-dashboard/inline.py <dashboard.html>
```

It replaces the three external references with inlined content (idempotent) and
warns if any `../`-relative ref survives. Expect a ~270KB single file.

Reference instances (study these before building a new one):

| File | Archetype | Tier |
|------|-----------|------|
| `tmp/0x1a64/mev_bot_signer2_intel_dashboard.html` | MEV arbitrage bot (linked-operator) | Standard |
| `tmp/hacks/btc_turk_0xa041/btcturk_hacker_wallet_presentation.html` | Exploit / flagged | Standard |
| `tmp/0x0bdb3/wallet_intelligence_dashboard.html` | Positional trading desk / algo rebalancer | Standard |
| `0x5b43` (presentation deck) | Algo rebalancer, deep-dive | Presentation |

---

## 1. Design philosophy

**Dark analytical terminal** — dense intelligence, not a marketing site.

- Background `#0D0D0D`, layered surfaces (`#1A1A1A` → `#242424` → `#2E2E2E`)
- **Purple** `#8A5CF5` — brand, structure, primary data
- **Lime** `#D1F366` — positive / profit / success
- **Coral** `#F0746A` — danger / exploit / outflow
- **Amber** `#F5A623` — warning / opportunistic / secondary emphasis
- **Teal-green** `#1D9E75` — protocol / venue (charts & SVG only)
- Muted copy `#8A8A8A`; body text white

Two tiers share the same shell:

| Tier | Examples | Extra |
|------|----------|--------|
| **Standard** | `0x1a64`, `0x5af3`, `0xbdb3` | `theme.css` + Chart.js |
| **Presentation** | `0x5b43` | Same shell + ~90 lines local section CSS + inline SVG charts |

---

## 2. Page structure (fixed shell)

Copy the `shell.html` skeleton verbatim:

```
body.pl-app
├── h1.sr-only                 a11y title (full plain-language summary)
├── header.pl-topbar           brand bar — `paralens` wordmark + mono context
├── section.pl-header          eyebrow + full address + window line + badges
├── nav.pl-tabs                6 pill tabs
└── main.pl-main
    └── section.pl-tab-panel × 6   one visible at a time
        └── div.pl-tab-body        the only scrollable region
```

Layout rules: `html, body { height:100%; overflow:hidden }` — the app fills the
viewport and only the tab body scrolls. `main` is `flex:1; min-height:0` so charts
get bounded height. Active tab = inverted white pill on dark.

Keyboard (handled by `dashboard.js`): `1`–`6` jump to a tab; `←`/`→` cycle.
Hash routing: `#overview`, `#activity`, … Don't re-implement any of this.

---

## 3. The six tabs (content contract)

Tab IDs are hardcoded in `dashboard.js` — keep all six, keep the IDs.

| Tab | Role | Typical content |
|-----|------|-----------------|
| **overview** | Verdict + headline KPIs | optional `pl-alert` → `pl-grid-6` KPIs → `pl-verdict` → hero chart/SVG |
| **activity** | When it fires | daily/monthly/hourly bars, block-gap distribution, burst stats |
| **protocols** | Where it routes | intent doughnut/bar, protocol affinity, call depth, execution profile |
| **flows** | Who / what moves | counterparty stat rows, token in/out, inventory carry, profit buckets |
| **episodes** | Cross-tx structure | 3-gram sequences, episode table, architecture SVG |
| **analysis** | Interpretation | hypothesis bars, MEV signals, prose + caveats |

**Overview is always:** (1) optional alert (danger for flagged/linked), (2) six
KPI tiles, (3) one-paragraph `pl-verdict`, (4) a hero visualization.

If a tab genuinely has no data for this wallet, fold its content into a sibling
tab rather than shipping an empty panel — but never drop a tab from the nav.

---

## 4. Design tokens

Use the CSS variables from `theme.css`, not raw hex, in any local `<style>`:

```css
--pl-bg:#0D0D0D; --pl-surface:#1A1A1A; --pl-surface-2:#242424; --pl-surface-3:#2E2E2E;
--pl-purple:#8A5CF5; --pl-lime:#D1F366; --pl-danger:#F0746A; --pl-warning:#F5A623; --pl-neutral:#6B7280;
--pl-sans:'Inter',…; --pl-mono:ui-monospace,'SF Mono',…;
--pl-radius:20px;  --pl-radius-sm:12px;  --pl-radius-xs:8px;
--pl-border:rgba(255,255,255,0.06);
```

Chart palette via `window.plDashboard.colors`: purple (primary), lime (positive),
danger (peaks/loss), warning (amber highlights), neutral (baseline). Extra series
colors used in references: blue `#5AA2F0` (call depth), coral `#D85A30` (sibling
wallet comparison), teal `#1D9E75` (venues).

---

## 5. Component catalog

- **Badges** `pl-badge-{purple|danger|warning|lime|neutral}` — archetype label + confidence.
- **KPI tile** `pl-kpi` → `pl-kpi-label` / `pl-kpi-value[.purple|.lime|.danger|.warning]` / `pl-kpi-sub`. Tinted variants: `highlight-{lime|purple|danger|warning}`.
- **Grids** `pl-grid-6` (overview KPIs), `pl-grid-4`, `pl-grid-3`, `pl-grid-2`.
- **Card** `pl-card` (+ `flex-1` to let charts expand); section title via `pl-section-label`.
- **Alert** `pl-alert` / `pl-alert-danger` — `pl-alert-title` + `pl-alert-body` (inline `code` for addresses).
- **Verdict** `pl-verdict` — the one-paragraph analyst synthesis under the KPIs.
- **Stat row** `pl-stat-row` → `pl-stat-lbl` / `pl-stat-val` — execution profiles, attribution.
- **Bar row** `pl-bar-row` → `pl-bar-label` / `pl-bar-track` > `pl-bar-fill` (set `width` inline) / `pl-bar-val` — hypothesis & MEV-signal meters.
- **Sequence row** `pl-seq-row` → `pl-seq-tag` × n + `pl-seq-count` — n-gram intent chains.
- **Flow row** `pl-flow-row` → `pl-flow-amt` / `pl-flow-arrow` / `pl-flow-addr` — value transfers.
- **Findings/caveats** `pl-finding`; tiered caveats `pl-tag`, `pl-note`, `pl-divider`.
- **Table** `pl-table` (sticky header, `.num` right-aligned). **Prose** `pl-prose`.
- **Legend** `pl-legend` + `pl-legend-dot` for HTML legends beside charts.

Presentation-only extras (`0x5b43`, local CSS): `pl-section`, `pl-section-hero` with
ECG canvas, `.nbox`, `.cav-list`/`.cav.c-{crit|warn|info}`, `.sig-grid`/`.sig-tile`, `.mtile`.

---

## 6. Charts

Chart.js 4.4.1 (CDN). Defaults are set in `dashboard.js`; pull options from
`window.plDashboard.chartScales()`.

- `responsive:true`, `maintainAspectRatio:false`, legend off (use `pl-legend` HTML).
- Bars `borderRadius:3–4`; horizontal lists use `indexAxis:'y'`.
- Wrap every canvas in `pl-chart-wrap`; add `fixed-h` for bounded height.
- Give each `<canvas>` `role="img"` + an `aria-label` describing the data.
- Presentation tier prefers inline-SVG generators (`svgHBar`/`svgDonut`/`svgVBar`) for zero-dependency charts.

---

## 7. SVG topology diagrams

Nodes `rx=6–8`, fill at 12–20% opacity over a full-color stroke; arrows `#8A8A8A`
with triangular markers. Color mapping: purple = signers/venues/endpoints,
coral/danger = flagged or highlighted wallet, amber = operating contract / economic
actor, lime = settlement paths (WETH anchor), teal = external protocols. Always
include `role="img"` + a `<title>`.

---

## 8. Content patterns by wallet type

| Profile | Header badge | Alert | Hero viz | Accent |
|---------|--------------|-------|----------|--------|
| MEV arb bot | `pl-badge-purple` | linked operator (optional) | signer comparison chart + infra SVG | purple (+coral sibling) |
| Exploit / relay | `pl-badge-danger` | publicly flagged | cluster-position SVG | danger throughout |
| Algo rebalancer / positional desk | `pl-badge-warning` (+`pl-badge-purple`) | optional explainer | burst timeline + architecture SVG | warning + lime verdict |

---

## 9. Responsive

≤1200px: 6-col KPI → 3-col, 4-col → 2-col. ≤900px: presentation grids → single
column. ≤768px: KPI grids → 2-col. Tab nav scrolls horizontally (scrollbar hidden).

---

## 10. Checklist for a new dashboard

1. Copy the `shell.html` skeleton; link `theme.css` + `dashboard.js` (relative path).
2. Set `<title>`, the `sr-only` h1 (full plain-language summary), topbar meta, header address + window line.
3. Pick the badge variant matching the archetype (section 8).
4. Fill **overview**: alert (if flagged/linked) → 6 KPIs → verdict → hero.
5. Map the other five tabs per section 3; keep all six IDs.
6. Drive every Chart.js block from `plDashboard.colors` / `chartScales()`.
7. Source numbers from the wallet bundle (`wallet_intel.json`, `wallet_report.csv`), not prose — label any claim that comes from investigation notes rather than the data.
8. Wrap long analysis in `pl-prose` + a caveat card; state FIFO/in-window and heuristic limits explicitly.
9. For deep-dive wallets, add `pl-section` blocks **inside** tab bodies — don't replace the shell.
10. **Validate the chart script before shipping** — every `<canvas>` lives in one
    `<script>`, so a single syntax error blanks *all* charts. Extract the block and
    run `node --check` until it passes. (Common trap: a doughnut whose `options`
    object isn't closed on its own line drops a `}`, and the trailing `)` throws
    `Unexpected token ')'`, killing the whole script.)
11. **Inline for delivery** — run `python3 tmp/_shared/paralens-dashboard/inline.py
    <dashboard.html>` so the shipped file is a single self-contained ~270KB HTML
    with zero external/sibling references. Confirm with
    `grep -oE '(href|src)="(\.\./|https?:)[^"]*"' <file>` returning nothing.
