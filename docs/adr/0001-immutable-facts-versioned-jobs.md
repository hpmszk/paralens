# 0001. Facts are immutable; every label is a versioned, replayable job

Status: Accepted
Date: 2026-12-12

## Context

Classifiers will be wrong and will change. The archived transaction engine
showed this (cyclic arbitrage labelled as aggregated swaps). If labels are
written into the same tables as the data, fixing a classifier means editing
history by hand, and nobody can say which version produced which label.

## Decision

- Raw facts (blocks, transactions, logs, traces, state diffs, bytecode) and
  decoded facts (transfers, swaps, deployments, proxies) are written once and never edited.
- Every label is produced by a job with a name and a version. A job reads
  facts and writes findings tagged with its version; no job writes to fact tables.
- Any job can be replayed from block 0. Reprocessing history is the normal way
  a classifier change reaches the data.

## Consequences

- `paralens_findings::Producer` is required on every finding.
- Fact tables are partitioned by block range so a replay can run in parallel.
- Reprocess time is a first-class metric (Gate 2: under 24 hours).
