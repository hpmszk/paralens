-- Realization events gain the disposal block so reorg rewinds can drop them
-- with a plain SQL filter, and position checkpoints become durable so
-- PgPositionStore can rewind instead of resetting.

ALTER TABLE realization_events
    ADD COLUMN IF NOT EXISTS block_number BIGINT NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS realization_events_block_idx
    ON realization_events (chain_id, subject_address, block_number);

CREATE TABLE IF NOT EXISTS position_checkpoints (
    policy_id TEXT NOT NULL,
    chain_id BIGINT NOT NULL,
    subject_address TEXT NOT NULL,
    block_number BIGINT NOT NULL,
    cursor JSONB,
    accounts JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (policy_id, chain_id, subject_address, block_number)
);
