# Derivation: decoding, features, jobs, findings store

Everything above raw facts is a pure function of the facts and a version
number. Changing the function means bumping the version. Rerunning the same
version must give byte-identical output.

## Decode

```
paralens decode --chain-id 1 --from 21000000 --to 21100000
```

This reads `logs` partitions and writes `decoded/<chain>/<DECODER_VERSION>/…`
(see `data-model.md` for the tables). It is pure: no network, no clock.

## Features

```
paralens features build --chain-id 1 --from … --to …
```

This reads facts and decoded tables per partition, builds partial aggregates,
and merges them. A contract's code is analysed once, by `paralens-bytecode`,
keyed by code hash. Two activity counters matter for behavioural jobs:

- `approvals_received`: approvals where the contract is the spender.
- `pulls_after_approval`: token transfers that the contract moved out of an
  approver's account in the same or a later block, where the contract was the
  transaction's callee. This is the behavioural footprint of a drainer, and
  also of every legitimate router, so it is a feature, not a verdict.

## Jobs

```rust
pub trait Job {
    fn name(&self) -> &'static str;        // e.g. "classify.rules"
    fn version(&self) -> &'static str;     // bump on any output change
    fn run(&self, input: &PartitionInput) -> Result<Vec<Finding>>;
}
```

`PartitionInput` gives read access to one partition's facts, decoded tables
and features. A job cannot write to them: the runner owns all writes.

### Runner

```
paralens jobs run --job classify.rules --chain-id 1 --from … --to …
```

For each partition:

1. Run the job, sort its findings by subject, and serialize them as JSONL.
2. If the output file does not exist, write it and its manifest (content id,
   row count, job, version, input partition content ids).
3. If it exists, compare content ids. Equal means nothing to do. Different
   means **error**: the job is non-deterministic, or its logic changed without
   a version bump. This makes ADR 0001 a checked property rather than a convention.

A replay from block 0 is the same command with `--from 0`.

### Jobs in this release

| Job | Version | Basis | What it does |
| --- | --- | --- | --- |
| `classify.rules` | 0.2.0 | observed | Exact structural rules over runtime bytecode: EIP-1167/1967 proxies, Safe proxies, ERC-20/721/1155, Uniswap V2/V3-style pools, Tornado-style ZK pools, Compound-style and Aave-style lending markets. Abstains otherwise. |
| `classify.behaviour` | 0.1.0 | inferred | Flags `drainer` candidates from features: many distinct approvers whose tokens the contract later pulled to an account that is neither the approver nor the contract, with no standard interface. Confidence is fixed and documented as **uncalibrated** until the eval set holds enough drainer labels. |

## Findings store

- **Write side:** the runner's JSONL partitions.
- **Read side:** `paralens_store::FindingsIndex`. It loads the job versions
  listed in `serving.json` and indexes findings by subject.
  - `serving.json` changes only in a pull request, after the evaluation gate
    passes for the new version.
  - When two served jobs disagree about a subject, the API returns both
    findings and never merges them. The reader sees each claim with its basis
    and producer.
- **Production:** the same findings are also loaded into ClickHouse
  (`findings` table) for the feed and for analytics.

## Evaluation

The gate in `crates/eval` is unchanged (ADR 0003). The job runner and the
gate use the same classifier code path, so the score CI reports is the score
of what ships.
