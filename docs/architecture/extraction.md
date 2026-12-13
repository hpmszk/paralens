# Extraction

Moving chain data into the fact store, correctly and resumably.

## Sources

Every source implements `paralens_extract::Source`:

```rust
async fn chain_id(&self) -> Result<u64>;                       // checked against the declared chain (I10)
async fn heads(&self) -> Result<Heads>;                         // latest and finalized block numbers
async fn blocks(&self, range: BlockRange) -> Result<FactBatch>; // all five tables for the range
fn coverage(&self) -> Coverage;                                 // which tables it can fill completely
```

| Source | Phase | Tables | Notes |
| --- | --- | --- | --- |
| `rpc` | 0+ | blocks, transactions (with receipts), logs; traces and contracts only if the endpoint traces | Uses `eth_getBlockByNumber` (full), `eth_getBlockReceipts`, then `trace_block` if available. Without traces, `contracts` holds receipt-level deployments and `coverage.traces = false`. Runtime code comes from `eth_getCode` at the deployment block. |
| `hypersync` | 0+ | all five | Parity-style traces include create results with runtime `code`. Needs `ENVIO_API_TOKEN`. The Phase 0 bulk source. **Traces come only from the `eth-traces` / `base-traces` endpoints** (a paid add-on); the plain endpoints answer trace queries with zero rows. Verified live on both chains (`research-notes.md`). |
| `bigquery` | 0 | `contracts` only (Ethereum, ethereum-etl `crypto_ethereum`) | Reads `INFORMATION_SCHEMA.COLUMNS` first and refuses if a column it maps is missing. Every query is **dry-run first**, and refused if `totalBytesProcessed` exceeds the byte cap. Auth: `BIGQUERY_PROJECT` and a bearer token in `BIGQUERY_ACCESS_TOKEN` (`gcloud auth print-access-token`). Not run live: no credentials yet. |
| `cryo` | 1 | all five | Imports a directory of cryo Parquet output (from our own Reth node). Maps cryo's columns (decimal-string values, `_`-joined trace addresses) and recomputes code hashes, which cryo appears to swap. |

The design doc's Phase 1 node is Reth in archive mode with a consensus client
(Lighthouse). cryo reads it with `trace_block`. Nothing in Phase 0 assumes it.

## Backfill

```
paralens extract backfill --chain-id 1 --source hypersync --from 21000000 --to 21100000
```

1. Check the source's chain id against `--chain-id`.
2. Clamp `--to` to the source's **finalized** head. Backfill never writes provisional data.
3. Split the range on partition boundaries from `layout.json`. Skip partitions
   that already exist, so a backfill is resumable.
4. For each partition, fetch the batch and validate it:
   - block numbers are contiguous;
   - each block's `parent_hash` equals the previous block's `block_hash`;
   - transaction and log counts match their blocks;
   - every row's block hash belongs to the partition;
   - with trace coverage, **every transaction has its root trace**. Parity
     traces always carry one root frame per transaction, failed ones
     included, so a source that returns fewer has returned an incomplete set.
     Without this check an empty trace set would commit "no contracts were
     created here" as an immutable fact (this happened in the first live run).
   
   Then write all five tables, each with a manifest.
5. Partitions run concurrently, up to `--concurrency`. The rate limit is the
   source's: hosted RPCs throttle, and cryo's own README warns about this.
   HTTP 429 is its own error: retried with `Retry-After` when sent, else a
   1 s floor doubled per attempt (capped at 60 s). A burst at concurrency 8
   tripped the project's Ethereum endpoint; 4 with backoff completed.

## Tip follower

```
paralens extract follow --chain-id 1 --source rpc --metrics-addr 127.0.0.1:9101
```

A loop, every `--interval` (default: half the chain's block time):

1. Read `latest` and `finalized`.
2. **Extend:** fetch `last + 1 …= latest` one block at a time. If a new block's
   `parent_hash` differs from the stored hash of `last`, it is a **reorg**:
   - Walk back, comparing stored hashes with the chain's, until they agree.
     That block is the fork point.
   - Delete provisional blocks above it and refetch.
   - A reorg deeper than the provisional window, or below finalized, is fatal:
     it means finality was violated or a source is wrong.
3. **Finalize:** when `finalized` passes the end of a partition and every
   block in it is held provisionally, compact them into the immutable partition
   and verify the hash chain across it. If any block is missing, backfill that
   partition from the source instead.
4. Export metrics: `paralens_tip_lag_blocks` (latest minus last held),
   `paralens_finalized_lag_blocks`, `paralens_reorgs_total`, `paralens_reorg_depth`,
   `paralens_partitions_written_total`.

Gate 2 in the roadmap ("tip lag under 1 minute") is read off `paralens_tip_lag_blocks`.

## Failure behaviour

- **Source errors:** retried with exponential backoff (5 attempts), then the
  partition fails and the command exits non-zero, leaving no partial files.
  Writes go to a temporary file and are renamed into place.
- **Validation failures:** never written. The error names the partition and
  the check that failed.
- **Mixed sources:** allowed per partition. The manifest records which source
  wrote each one.
