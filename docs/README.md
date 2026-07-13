# ParaLens Documentation

> **On-chain intelligence for DeFi protocol teams.**
> Transaction → Wallet → Protocol. Launching with **Morpho**.

This is the authoritative documentation set for ParaLens. It is written to be
read by engineers, founders, and partners. It supersedes the earlier scratch
strategy notes (`0-Final.md`, `PMF*.md`, `sentry.md`, `PERFECT_PNL.md`), which
are retained only as historical source material.

## The stack in one sentence

ParaLens reconstructs every Ethereum transaction from its execution trace into a
provably-correct economic ledger (**transaction engine**), rolls those ledgers up
per address into scored, PnL-accurate behavioral profiles (**wallet
intelligence**), and aggregates wallet behavior across a protocol's contract set
into the answers a protocol team actually needs (**protocol intelligence**) —
starting with Morpho.

## Read in this order

| # | Document | What it covers | Audience |
|---|----------|----------------|----------|
| 00 | [`00_OVERVIEW.md`](00_OVERVIEW.md) | Vision, product thesis, the three layers, monorepo architecture, business model, positioning, roadmap | Everyone |
| 01 | [`01_TRANSACTION_ENGINE.md`](01_TRANSACTION_ENGINE.md) | The L0→L6 per-transaction engine: full layer spec, registry, DTOs, invariants, corpus discipline | Engineers |
| 02 | [`02_WALLET_INTELLIGENCE.md`](02_WALLET_INTELLIGENCE.md) | Wallet layer: ingestion, archetypes, position accounting, PnL, the reconciliation truth-core | Engineers |
| 03 | [`03_PROTOCOL_INTELLIGENCE_MORPHO.md`](03_PROTOCOL_INTELLIGENCE_MORPHO.md) | Engine/registry reference for the Morpho layer: event mapping, `ProtocolDefinition`, aggregation internals | Engineers |
| 04 | [`04_ARCHITECTURE_AND_ROADMAP.md`](04_ARCHITECTURE_AND_ROADMAP.md) | Monorepo target layout, gap analysis (plan vs code), cleanup plan, sequenced build plan, verification | Eng leads |
| 05 | [`05_MORPHO_PRODUCT_SPEC.md`](05_MORPHO_PRODUCT_SPEC.md) | **The sellable product**: buyer map, wedge, six product surfaces, `ProtocolIntelReport` v2 schema, build/pricing/GTM plan, moat | Founder + Eng + Product |

Supporting reference (kept, still current):

- [`TRANSACTION_API.md`](TRANSACTION_API.md) — HTTP `/analyze` API reference.
- [`WALLET_API.md`](WALLET_API.md) — wallet bundle / report API reference.
- [`WALLET_DASHBOARD_DESIGN.md`](WALLET_DASHBOARD_DESIGN.md) — the shared dashboard design system.
- [`../CLAUDE.md`](../CLAUDE.md) — the engineering guide + THE RULE (corpus discipline).

## The one rule that governs everything

> **The corpus only grows.** Every new transaction type classified and every
> misclassification fixed must land a `tests/corpus/` fixture in the same change,
> and the full corpus must stay green. This is how the engine's intelligence
> compounds and how trust — the entire product — is kept honest. See
> [`../CLAUDE.md`](../CLAUDE.md).
