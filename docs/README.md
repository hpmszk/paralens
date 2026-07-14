# ParaLens Documentation

> **On-chain transaction intelligence, rolled up per wallet.**
> Transaction → Wallet.

This is the authoritative documentation set for ParaLens. It is written to be
read by engineers, founders, and partners.

## The stack in one sentence

ParaLens reconstructs every Ethereum transaction from its execution trace and
classifies *what actually happened* with attribution and per-transaction
economics (**transaction engine**), then aggregates a single address's activity
into scored behavioral intelligence — archetypes, MEV signals, episodes, intent
sequences (**wallet analytics**).

> **Scope note (2026-07):** ParaLens was previously framed as a three-layer
> transaction → wallet → protocol product with portfolio-level FIFO PnL and a
> smart-money leaderboard. Those layers were removed — see
> [`06_CLEANUP_AND_PNL_PLAN.md`](06_CLEANUP_AND_PNL_PLAN.md) for the rationale.
> The engine retains only its **per-transaction, atomic closed-cycle** realized
> PnL (scoped-correct engine truth); it does not compute portfolio PnL. Docs that
> still describe the removed layers carry a status banner and are being trimmed.

## Read in this order

| # | Document | What it covers | Audience |
|---|----------|----------------|----------|
| 00 | [`00_OVERVIEW.md`](00_OVERVIEW.md) | Vision, the two layers, monorepo architecture | Everyone |
| 01 | [`01_TRANSACTION_ENGINE.md`](01_TRANSACTION_ENGINE.md) | The L0→L6 per-transaction engine: full layer spec, registry, DTOs, invariants, corpus discipline | Engineers |
| 02 | [`02_WALLET_INTELLIGENCE.md`](02_WALLET_INTELLIGENCE.md) | Wallet analytics: ingestion, archetypes, aggregation intel *(partially stale — see banner)* | Engineers |
| 04 | [`04_ARCHITECTURE_AND_ROADMAP.md`](04_ARCHITECTURE_AND_ROADMAP.md) | Monorepo layout, build/verification *(partially stale — see banner)* | Eng leads |
| 06 | [`06_CLEANUP_AND_PNL_PLAN.md`](06_CLEANUP_AND_PNL_PLAN.md) | The two-layer cleanup: what was removed and why | Everyone |

Supporting reference:

- [`TRANSACTION_API.md`](TRANSACTION_API.md) — HTTP `/analyze` API reference.
- [`WALLET_API.md`](WALLET_API.md) — wallet bundle / report reference.
- [`WALLET_DASHBOARD_DESIGN.md`](WALLET_DASHBOARD_DESIGN.md) — the shared dashboard design system.
- [`../CLAUDE.md`](../CLAUDE.md) — the engineering guide + THE RULE (corpus discipline).

## The one rule that governs everything

> **The corpus only grows.** Every new transaction type classified and every
> misclassification fixed must land a `tests/corpus/` fixture in the same change,
> and the full corpus must stay green. This is how the engine's intelligence
> compounds and how trust — the entire product — is kept honest. See
> [`../CLAUDE.md`](../CLAUDE.md).
