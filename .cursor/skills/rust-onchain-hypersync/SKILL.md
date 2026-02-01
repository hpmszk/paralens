---
name: rust-onchain-hypersync
description: Build Rust onchain analytics with Envio HyperSync—indexing logs, token transfers, and wallet behavior. Use when working with hypersync-client, Envio, blockchain indexing, ERC-20 events, token transfers, or wallet behavior analytics in Rust.
---

# Rust Onchain Analytics with HyperSync (Envio)

## When to Use

Apply this skill when:
- Building or modifying blockchain indexers in Rust
- Using Envio HyperSync (hypersync-client) for log/event streaming
- Implementing token transfer indexing (ERC-20 Transfer events)
- Designing wallet behavior analytics (from/to addresses, mints, burns, transfers)
- Persisting sync state (last processed block, reorg handling)

## Stack

- **Runtime**: `tokio` for async
- **HyperSync**: `hypersync-client` (Envio); API token from `ENVIO_API_TOKEN`
- **Data**: Arrow batches via `stream_arrow`; optional CapnProto for efficiency
- **Storage**: PostgreSQL (e.g. sqlx) for blocks, tokens, events, last processed block

## HyperSync Client Setup

```rust
use hypersync_client::{
    Client, ColumnMapping, DataType, SerializationFormat, StreamConfig,
    net_types::{BlockField, LogField, LogFilter, Query, TransactionField},
};

let client = Client::builder()
    .chain_id(10)  // e.g. Optimism
    .api_token(std::env::var("ENVIO_API_TOKEN")?)
    .serialization_format(SerializationFormat::CapnProto {
        should_cache_queries: true,
    })
    .build()
    .unwrap();
```

- Use `chain_id` for the target network. Require `ENVIO_API_TOKEN` (get from Envio dashboard).
- Prefer `CapnProto` for throughput; use JSON only for debugging.

## Building Queries

- **Range**: `Query::new().from_block(start)` (no `to_block` for live sync to tip).
- **Log filter**: `LogFilter::all().and_address([contract_addr])?.and_topic0([topic0])?`.
- **ERC-20 Transfer topic0**: `0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef`.
- **Field selection**: Request only needed fields for blocks, transactions, and logs.

```rust
let query = Query::new()
    .from_block(current_block)
    .where_logs(
        LogFilter::all()
            .and_address(["0x94b008aa00579c1307b0ef2c499ad98a8ce58e58"])?
            .and_topic0(["0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef"])?,
    )
    .select_block_fields([BlockField::Number, BlockField::Hash, BlockField::Timestamp])
    .select_transaction_fields([TransactionField::Hash, TransactionField::BlockNumber])
    .select_log_fields([
        LogField::Data, LogField::Topic0, LogField::Topic1, LogField::Topic2, LogField::Topic3,
        LogField::LogIndex, LogField::TransactionHash, LogField::BlockNumber,
    ]);
```

## Streaming and Decoding

- Use `client.stream_arrow(query, config).await` and consume the receiver in a loop.
- **StreamConfig**: set `event_signature` to the human-readable event (e.g. Transfer) and `column_mapping` for decoded log column names and types.

```rust
let mut receiver = client
    .stream_arrow(
        query,
        StreamConfig {
            event_signature: Some(
                "Transfer(address indexed from, address indexed to, uint256 amount)".to_owned(),
            ),
            column_mapping: Some(ColumnMapping {
                decoded_log: [("amount".to_owned(), DataType::UInt64)]
                    .into_iter()
                    .collect(),
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await?;

while let Some(res) = receiver.recv().await {
    let res = res?;
    // res.data.blocks, res.data.transactions, res.data.logs, res.data.decoded_logs
    // res.next_block = next start for pagination / persistence
}
```

- **Batches**: `res.data.blocks`, `res.data.transactions`, `res.data.logs`, `res.data.decoded_logs` are Arrow batch lists; align by index when joining (e.g. logs to decoded_logs, logs to blocks via `block_number`).

## Processing Arrow Batches

- Use `column_by_name("...")` and downcast to `PrimitiveArray<UInt64Type>`, `StringArray`, or `BinaryArray` as appropriate.
- **Hashes**: may be string or binary; normalize to `0x`-prefixed hex (e.g. `format!("0x{}", hex::encode(bytes))` for binary).
- **Addresses in decoded_logs**: indexed params (from/to) often come as 32-byte values; use last 20 bytes for address.
- **Timestamps**: block timestamp may be binary (big-endian quantity); decode to seconds then `chrono::DateTime`.

## Wallet Behavior and Event Types

- **Transfer**: both `from` and `to` non-zero.
- **Mint**: `from == 0x0..0`.
- **Burn**: `to == 0x0..0`.
- Store `from_address`, `to_address`, `amount`, `event_type` (e.g. "transfer" | "mint" | "burn"), and block/tx metadata for analytics.

## Sync State and Reorgs

- Persist **last processed block** per (chain, token) or per (chain, contract) in DB; resume from it on restart.
- For reorg safety: keep a small cache of `block_number -> block_hash`; before committing events for a block, verify current chain block hash matches (or re-fetch). Mark blocks as canonical in DB if you support reorg rollback.
- After each batch, update last processed block to `res.next_block` and the latest block timestamp you actually wrote.

## Conventions

- Use `rust_decimal::Decimal` for token amounts; apply contract decimals when displaying.
- Use `chrono::{DateTime, Utc}` for timestamps; store in DB as `timestamptz`.
- Prefer bounded channels and backpressure when piping HyperSync output to DB or other services.
- Use `tokio::time::sleep` between live-sync loops (e.g. 3s) when at chain tip to avoid tight polling.

## Additional Resources

- Envio HyperSync usage: https://docs.envio.dev/docs/HyperSync/hypersync-usage
- Rust client (crates.io, docs.rs, GitHub): https://github.com/enviodev/hypersync-client-rust
- API tokens: https://docs.envio.dev/docs/HyperSync/api-tokens
- For detailed Rust API (Query, StreamConfig, Arrow schema), see [reference.md](reference.md).
