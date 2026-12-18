# Data model

Three layers, each derived only from the one below it:

| Layer | Written by | Mutable? | Crate |
| --- | --- | --- | --- |
| **Raw facts**: blocks, transactions, logs, traces, contracts | extraction | Never, once finalized | `paralens-facts` |
| **Decoded facts**: token transfers, approvals, proxy upgrades | `decode` (versioned) | Rebuilt, never edited | `paralens-decode` |
| **Features**: per contract, per address | `features` (versioned) | Rebuilt, never edited | `paralens-features` |
| **Findings** | jobs (versioned) | Append-only per job version | `paralens-findings`, `paralens-jobs` |

## Storage layout

All files live under one root (`PARALENS_DATA_DIR`, default `.paralens_data`).
In production the root is an object store bucket or a local NVMe path.

```
facts/<chain_id>/layout.json                           partition width, fixed at creation
facts/<chain_id>/<table>/<start>_<end>.parquet          finalized, immutable
facts/<chain_id>/<table>/<start>_<end>.manifest.json
tip/<chain_id>/<block_number>_<block_hash>.json         provisional blocks (all tables, one file per block)
decoded/<chain_id>/<decoder_version>/<table>/<start>_<end>.parquet
features/<chain_id>/<features_version>/<table>/<start>_<end>.parquet
findings/<job>/<version>/<chain_id>/<start>_<end>.jsonl
findings/<job>/<version>/<chain_id>/<start>_<end>.manifest.json
serving.json                                           which job versions the API serves
```

- `<start>` and `<end>` are zero-padded to 12 digits: start inclusive, end exclusive.
- A partition holds every block in `[start, end)`. The default width is
  1,000 blocks (cryo's default chunk): about 3.3 hours on Ethereum and 33
  minutes on Base.
- The width is recorded in `layout.json` the first time a chain is written,
  and every later write must match it, so partitions never overlap or shift.

## Finality and immutability

- **Coverage upgrade.** The one permitted replacement: a `traces` or
  `contracts` partition written without trace coverage may be replaced by one
  written with it. The old content id is recorded in the new manifest's
  `inputs.supersedes`. This adds facts that were missing and changes none.
- **Stale derived partitions.** Decoded tables, features and findings record
  the content ids they were built from in `inputs`. If those inputs change
  (only a coverage upgrade can do that), the derived partition is stale and
  is replaced, recording `inputs.supersedes`. With the same inputs, different
  output is refused: that is non-determinism, and the fix is a version bump.
- A partition is written only when **every block in it is at or below the
  finalized block** reported by a chain-id-checked endpoint. Finalized
  partitions are never rewritten.
  - If a writer finds the file already present, it compares content ids and
    errors on any difference.
  - A difference means a source returned different data for finalized blocks,
    which is a source bug that must be investigated, never silently overwritten.
- Blocks above the finalized head are **provisional**. The tip follower stores
  them one per file under `tip/`, keyed by number and hash.
  - On a reorg it deletes provisional files above the fork point and refetches.
  - Once a whole partition is finalized, it compacts the provisional blocks
    into an immutable partition, checks the hash chain across it, and deletes them.

## Manifests

Every partition file has a manifest:

```json
{
  "table": "traces", "chain_id": 1, "start": 21000000, "end": 21010000,
  "rows": 812345, "content_id": "blake3:…", "schema_version": 1,
  "source": "hypersync", "coverage": {"traces": true},
  "first_block_hash": "0x…", "last_block_hash": "0x…",
  "written_at": "2026-12-13T10:00:00Z"
}
```

`coverage` records what the source could see. The RPC source without trace
support marks `traces: false`. Its `contracts` partition then holds only
top-level deployments (from receipts' `contractAddress`), and every consumer
that needs factory deployments checks this flag.

## Raw fact tables (schema version 1)

- **Encoding:** addresses are `FixedSizeBinary(20)`, hashes `FixedSizeBinary(32)`,
  and byte strings `Binary`.
- **Amounts:** 256-bit amounts are **decimal strings**. That is lossless and
  readable by ClickHouse (`toUInt256`), DuckDB and pandas alike.
- **Integers:** block numbers are `UInt64`; indexes are `UInt32`.
- **Ordering:** rows are sorted by their key.

| Table | Key | Columns |
| --- | --- | --- |
| `blocks` | `block_number` | `block_number`, `block_hash`, `parent_hash`, `timestamp`, `miner`, `gas_used`, `gas_limit`, `base_fee_per_gas?`, `tx_count` |
| `transactions` | `block_number, tx_index` | `block_number`, `block_hash`, `tx_index`, `tx_hash`, `from`, `to?`, `value`, `input`, `nonce`, `gas_limit`, `gas_price?`, `tx_type`, `status?`, `gas_used?`, `contract_address?` |
| `logs` | `block_number, log_index` | `block_number`, `block_hash`, `tx_index`, `tx_hash`, `log_index`, `address`, `topic0?`…`topic3?`, `data` |
| `traces` | `block_number, tx_index, trace_address` | `block_number`, `block_hash`, `tx_index?`, `tx_hash?`, `trace_address` (List<UInt32>), `subtraces`, `kind` (call, create, selfdestruct, reward), `call_type?` (call, delegatecall, staticcall, callcode, create, create2), `from?`, `to?`, `value`, `input?`, `output?`, `gas_used?`, `error?` |
| `contracts` | `block_number, tx_index, trace_address` | `block_number`, `block_hash`, `tx_index`, `tx_hash`, `trace_address`, `address`, `deployer` (tx sender), `factory` (creating account), `code` (runtime), `code_hash` (keccak of `code`), `init_code_hash?` |

In `traces`, `to` is the callee, or the created contract for `kind = create`.

Every raw column is one that every source reports identically, so the same
fact encodes the same way whichever source wrote it, and mixing sources
across partitions is safe. That is why `contracts` has no CREATE/CREATE2
column: RPC traces carry `creationMethod` only sometimes, and HyperSync and
BigQuery never do.

Columns and types are defined once, in `crates/platform/facts/src/schema.rs`. The
ClickHouse DDL is generated from the same definitions
(`crates/platform/warehouse/src/ddl.rs`), so the two cannot drift.

## Decoded tables (decoder version 1)

| Table | Source | Columns |
| --- | --- | --- |
| `token_transfers` | `Transfer` (ERC-20 with 3 topics, ERC-721 with 4), `TransferSingle`, `TransferBatch` | `block_number`, `tx_hash`, `log_index`, `batch_index`, `standard`, `token`, `operator?`, `from`, `to`, `token_id?`, `amount` |
| `approvals` | `Approval` (ERC-20 and ERC-721), `ApprovalForAll` | `block_number`, `tx_hash`, `log_index`, `standard`, `token`, `owner`, `spender`, `amount?`, `token_id?`, `approved?` |
| `proxy_upgrades` | `Upgraded(address)`, `BeaconUpgraded(address)`, `AdminChanged(address,address)` | `block_number`, `tx_hash`, `log_index`, `proxy`, `kind`, `new_target` |

Event topics are computed from canonical signatures in code. Logs that match a
topic but not the expected shape (wrong topic count or data length) are counted
and skipped, never guessed.

## Features (features version 1)

Per partition, rebuilt from facts and decoded tables (`crates/platform/features`):

| Table | Grain | Columns |
| --- | --- | --- |
| `contract_activity` | called or approved address | `address`, `first_block`, `last_block`, `calls_in`, `unique_callers`, `approvals_received`, `approvers`, `approved_pulls`, `pulled_approvers`, `pull_recipients` |
| `address_activity` | sending or funded address | `address`, `first_block`, `txs_sent`, `contracts_deployed`, `first_funder?`, `first_funding_tx?` |
| `approved_pulls` | token transfer | `block_number`, `tx_hash`, `tx_index`, `log_index`, `batch_index`, `spender`, `token`, `standard`, `approver`, `recipient`, `caller`, `amount` |

**Approved pull.** A token transfer counts as an approved pull when all of these hold:

- it moved an approver's tokens;
- the transaction called a spender the approver had approved earlier in the
  same partition;
- the transaction was sent by someone other than the approver;
- the tokens went to an address that is neither the approver nor the spender.

Approvals given before the partition starts are invisible to it, so the
table undercounts; it never invents a pull.

Static code features (selectors, interfaces, proxy, skeleton) are not
stored. They are recomputed from `contracts.code`, which is cheap and keyed
by code hash.

## Findings

The schema is in ADR 0002 (`crates/contract/findings`). Findings are written as
JSONL, one partition per job version.

A rerun of the same job version over the same partition must produce the same
content id. The job runner checks this and refuses to write otherwise (see
`derivation.md`).
