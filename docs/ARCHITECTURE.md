# Architecture

Design source: [Ethereum intelligence infrastructure: research and design](https://claude.ai/artifact/LijRQru557vsP6P7BVtXr6) (2026-12-12).

One rule shapes everything: **raw and decoded facts are written once and
never edited, and every label is a versioned job that can be rerun over all
history.** Reprocessing history when a classifier changes is the system's core
operation, not an exceptional one.

```
 sources        Reth archive node · pre-merge era files · BigQuery (Phase 0 only)
    │
 extraction     backfill + a tip follower that treats blocks as provisional until finalized
    │
 fact store     raw facts → decoded facts → feature tables        (immutable; Parquet by block range,
    │                                                               ClickHouse tables built from it)
 jobs           contract classifier · flow tracer · address profiler   (versioned, replayable from block 0)
    │
 eval gate      hand-labelled set; a version ships only if it matches or beats the last
    │
 findings       observed fact or inference · confidence · evidence · producer version
    │
 delivery       REST + MCP · x402 pay-per-call · daily new-deployment family feed
```

## What exists, and where

| Layer | Crate | State |
| --- | --- | --- |
| Verification kernel | `crates/kernel/verify` | Done. Content ids, canonical JSON, chain-identity check (I10), seals, bounds. |
| Sources and extraction | `crates/kernel/chaindata` | Providers (HyperSync, JSON-RPC, fixtures), trace normalization, Parquet storage. No archive node, no tip follower yet. |
| Fact store | — | Not started. Phase 1. |
| Contract analysis | `crates/contract/bytecode` | Disassembly, metadata split, dispatcher selectors, ERC-20/721 interfaces, EIP-1167/1967 proxies, exact and skeleton fingerprints. |
| Jobs | `crates/contract/classify` | `classify.rules` 0.5.0: exact structural rules (23 families, 10 capabilities, clones followed to their implementation), observed findings only. `classify.behaviour` 0.1.1: drainer check, inferred and uncalibrated. Flow tracer and address profiler not started. |
| Evaluation gate | `crates/contract/eval`, `eval/` | Label format, scoring, no-regression gate, run in CI on every PR. Label set is empty. |
| Findings | `crates/contract/findings` | Schema done and pinned by a wire-format test. No store yet. |
| Delivery | `apps/cli` | `paralens` CLI only. API, MCP and x402 are Phase 2. |

## Rules the code enforces

- **A finding states its basis.** `Basis::Observed` (anyone can check it from
  the evidence) or `Basis::Inferred { confidence }`. There is no third option.
- **No finding without evidence**, and every piece of evidence says what it shows.
  Checked on construction and on deserialization.
- **Contracts and behaviour, never people.** Claims come from the closed
  `Family` vocabulary; there is no free-text label anywhere in the schema.
  What the code can do is a closed `Capability` list, never a judgement (ADR 0006).
- **Every finding names its producer and version**, and its `as_of_block`.
- **A declared chain is not a measured one (I10).** Anything that reads a chain
  first checks `eth_chainId`.
- **The gate runs offline.** Labelled contracts' bytecode is stored, pinned to
  a block and hash-checked, so the same commit always gets the same score.

## Crate graph

Dependencies point downward only.

```
paralens (apps/cli)
 ├─ paralens-eval ──────┐
 ├─ paralens-classify   │
 │   ├─ paralens-bytecode ─┐
 │   └─ paralens-findings ─┴─ paralens-verify
 └─ paralens-verify
paralens-chaindata ─ (standalone; joins when the fact store lands)
```

Decisions behind these choices are recorded in [`docs/adr/`](adr/).
