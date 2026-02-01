-- ClickHouse table for behavior signals (Purpose §14).

CREATE TABLE IF NOT EXISTS behavior_signals (
    entity String,
    rule_id String,
    score Float64,
    window String,
    evidence_refs Array(String),
    timestamp Int64,
    _ingested_at DateTime DEFAULT now()
)
ENGINE = MergeTree()
PARTITION BY toYYYYMM(toDateTime(timestamp))
ORDER BY (entity, timestamp, rule_id)
SETTINGS index_granularity = 8192;
