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

This reads one partition's facts and decoded tables and writes
`contract_activity`, `address_activity` and `approved_pulls` (columns in
`data-model.md`).

`approved_pulls` is the behavioural footprint of a drainer. It is also the
footprint of relayed and meta-transaction flows, so it is a feature for jobs
to weigh, not a verdict.

## Jobs

```rust
pub trait Job {
    fn name(&self) -> &'static str;                   // e.g. "classify.rules"
    fn version(&self) -> &'static str;                // bump on any output change
    fn code_needed(&self, input: &JobInput) -> Vec<Address>;
    fn needs_features(&self) -> bool;                 // runner refuses a partition without them
    fn run(&self, input: &JobInput) -> Vec<Finding>;
}
```

`classify.rules` asks for the implementation of every clone in the
partition (one read per distinct implementation) and classifies the clone
through it. `classify.behaviour` asks for its candidates' code. With no RPC
configured, a job that needs code fails rather than reading empty code,
which would silently change its output.

`JobInput` holds one partition's contracts, features and approved pulls,
plus the runtime code the job asked for. A job cannot write; the runner owns
all writes.

**Code is read at the partition's last block, from a chain-checked endpoint.**
Code at a finalized block never changes, so a job that reads it stays a pure
function of its inputs.

The obvious alternative, looking code up among the contracts already in the
store, would make a job's output depend on how much history happens to be
backfilled. That would break the rerun check below.

### Runner

```
paralens jobs run --job classify.rules --chain-id 1 --from … --to …
```

For each partition:

1. Run the job, sort its findings by subject, and serialize them as JSONL.
2. If the output file does not exist, write it and its manifest (content id,
   row count, job, version, input partition content ids).
3. If it exists, compare content ids. Equal means nothing to do. A difference with
   the **same inputs** is an **error**: the job is non-deterministic, or its
   logic changed without a version bump. This makes ADR 0001 a checked
   property rather than a convention.
4. A difference with **different inputs** means the stored run is stale (an
   upstream coverage upgrade added contracts). It is replaced, and the
   manifest records `inputs.supersedes`. The first live run hit exactly this:
   RPC-only facts gave 0 findings in 30 blocks; after HyperSync traces were
   added, the same blocks gave 17.

A replay from block 0 is the same command with `--from 0`.

### Jobs in this release

| Job | Version | Basis | What it does |
| --- | --- | --- | --- |
| `classify.rules` | 0.2.0 | observed | Exact structural rules over runtime bytecode: EIP-1167/1967 proxies, Safe proxies, ERC-20/721/1155, Uniswap V2/V3-style pools, Tornado-style ZK pools, Compound-style and Aave-style lending markets. Abstains otherwise. |
| `classify.behaviour` | 0.1.1 | inferred | Flags `drainer` when all of these hold: at least 3 distinct approvers had tokens pulled; the pulls went to at most 2 recipients; and the contract's code at the partition's last block implements no recognised interface and is not a proxy (0.1.1: the same rule over the larger interface set of rules 0.5.0). Evidence: the code plus up to 5 pull transactions. Confidence is fixed at 0.5 and is **uncalibrated** until the eval set holds drainer labels. |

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

The gate in `crates/contract/eval` is unchanged (ADR 0003). The job runner and the
gate use the same classifier code path, so the score CI reports is the score
of what ships.
