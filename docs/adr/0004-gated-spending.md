# 0004. No hardware before Gate 1

Status: Accepted
Date: 2026-12-12

## Context

A full Reth archive is 2.31 TB and fits on one rented server for about €600 a
month. Google already hosts full Ethereum history with traces in BigQuery.
Owning the data is a cost line, not a moat.

## Decision

- Phase 0 uses BigQuery and RPC only.
- The archive server is rented only after Gate 1: one buyer commits to pay and
  the classifier reaches 90% precision on the evaluation set.
- Each later phase has its own gate (see `docs/ROADMAP.md`).

## Consequences

- Phase 0 code must not assume a local archive node.
- The pre-merge era is copied into own storage once Phase 1 starts; peers are
  not assumed to keep serving it.
