-- ClickHouse table for normalized actions (Purpose §14).
-- Partition by chain and date for efficient scans.

CREATE TABLE IF NOT EXISTS normalized_actions (
    action_id String,
    chain String,
    type String,
    from String,
    to String,
    asset String,
    asset_address String,
    value String,
    tx_hash String,
    block_number Int64,
    timestamp Int64,
    gas_used Nullable(Int64),
    contract Nullable(String),
    _ingested_at DateTime DEFAULT now()
)
ENGINE = MergeTree()
PARTITION BY (chain, toYYYYMM(toDateTime(timestamp)))
ORDER BY (chain, timestamp, action_id)
SETTINGS index_granularity = 8192;
