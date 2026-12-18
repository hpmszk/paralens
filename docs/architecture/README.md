# Architecture specification

The full system from the design doc, component by component.
`docs/ARCHITECTURE.md` is the one-page overview; these documents are the
contracts the code implements.

| Document | Covers | Code |
| --- | --- | --- |
| [research-notes.md](research-notes.md) | Facts the design depends on, sources, and what is unconfirmed | — |
| [data-model.md](data-model.md) | Storage layout, fact/decoded/feature schemas, finality, manifests | `crates/platform/facts`, `crates/platform/decode`, `crates/platform/features` |
| [extraction.md](extraction.md) | Sources (RPC, HyperSync, BigQuery, cryo), backfill, tip follower and reorgs | `crates/platform/extract` |
| [derivation.md](derivation.md) | Decoders, features, the job runner, the findings store | `crates/platform/decode`, `crates/platform/features`, `crates/platform/jobs`, `crates/contract/classify` |
| [delivery.md](delivery.md) | Explanation object, REST, MCP 2026-07-28, x402 v2, daily feed | `crates/platform/api`, `crates/contract/feed` |
| [operations.md](operations.md) | Phase 0/1 deployment, ClickHouse, metrics, alerts | `crates/platform/warehouse`, `deploy/` |

```
 sources ──▶ extract ──▶ facts (Parquet, immutable) ──▶ decode ──▶ features
                              │                                       │
                              └──────────▶ jobs (versioned) ◀─────────┘
                                             │        ▲
                                             ▼        │ eval gate (CI)
                                      findings store ─┘
                                             │
                    warehouse (ClickHouse) ◀─┼─▶ feed ──▶ api: REST · MCP · x402
```

Dependencies point downward:

```
cli ─▶ api ─▶ feed ─▶ jobs ─▶ classify ─▶ bytecode ─▶ verify
              │        ├────▶ features ─▶ decode ─▶ facts ─▶ verify
              │        └────▶ findings
 cli ─▶ extract ─▶ facts ; cli ─▶ warehouse ─▶ facts
```
