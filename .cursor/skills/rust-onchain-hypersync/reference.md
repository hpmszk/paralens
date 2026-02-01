# Rust HyperSync API Reference

## Query and LogFilter

- **Query**: `Query::new()`, `.from_block(u64)`, `.to_block(u64)` (optional), `.where_logs(LogFilter)`, `.select_block_fields([...])`, `.select_transaction_fields([...])`, `.select_log_fields([...])`.
- **LogFilter**: `LogFilter::all()`, `.and_address([&str])?`, `.and_topic0([&str])?` (and topic1–3 as needed). Addresses and topics are hex strings (with or without `0x`).
- **Field enums**: `BlockField::Number`, `Hash`, `Timestamp`; `TransactionField::Hash`, `BlockNumber`; `LogField::Data`, `Topic0`–`Topic3`, `LogIndex`, `TransactionHash`, `BlockNumber`.

## StreamConfig

- **event_signature**: Human-readable event, e.g. `"Transfer(address indexed from, address indexed to, uint256 amount)"`.
- **column_mapping**: `ColumnMapping { decoded_log: HashMap<String, DataType>, .. }` maps decoded param names to Arrow types (e.g. `DataType::UInt64` for amount).
- **Stream**: `client.stream_arrow(query, config).await` returns a receiver; each message is `Result<StreamResponse, _>`. `StreamResponse` has `data` (blocks, transactions, logs, decoded_logs as Arrow batch lists) and `next_block` (u64 for next query start).

## Arrow Batch Layout

- **blocks**: One or more RecordBatches; common columns include `number`, `hash`, `timestamp`, `block_number` (when joined). Hash may be string or binary.
- **transactions**: Columns such as `hash`, `block_number`; align by index with logs when joining.
- **logs**: Raw log columns; include `log_index`, `transaction_hash`, `block_number` if selected.
- **decoded_logs**: Columns from `event_signature` + `column_mapping` (e.g. `from`, `to`, `amount`). Indexed params (addresses) often appear as 32-byte binary; use last 20 bytes for EVM address.

## Wallet Behavior Analytics

- **Entities**: Wallets = distinct `from_address` / `to_address`; tokens = contract + symbol + decimals.
- **Event taxonomy**: Transfer (both non-zero), Mint (from zero), Burn (to zero). Classify per event for volume and flow analytics.
- **Persistence**: Store blocks (chain_id, block_number, block_hash, timestamp, canonical), tokens (chain_id, address, symbol, decimals), events (block_id, token_id, tx_hash, log_index, from_address, to_address, amount, timestamp, event_type). Last_processed_block (chain_id, token_id, block_number, timestamp) for resumable sync.
- **Reorgs**: Before treating a block as final, verify block hash; keep a short block_hash cache and optionally mark blocks non-canonical on reorg and reprocess.
