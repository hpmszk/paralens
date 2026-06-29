CREATE TABLE IF NOT EXISTS wallet_runs (
    id BIGSERIAL PRIMARY KEY,
    wallet_address TEXT NOT NULL,
    chain_id BIGINT NOT NULL,
    from_block BIGINT NOT NULL,
    to_block_excl BIGINT,
    query_id TEXT,
    status TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at TIMESTAMPTZ
);

CREATE TABLE IF NOT EXISTS tx_outcomes (
    chain_id BIGINT NOT NULL,
    tx_hash TEXT NOT NULL,
    block_number BIGINT NOT NULL,
    block_hash TEXT NOT NULL,
    tx_index INTEGER NOT NULL,
    wallet_address TEXT,
    outcome JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (chain_id, tx_hash)
);

CREATE INDEX IF NOT EXISTS tx_outcomes_wallet_block_idx
    ON tx_outcomes (wallet_address, block_number, tx_index);

CREATE TABLE IF NOT EXISTS inventory_accounts (
    chain_id BIGINT NOT NULL,
    subject_address TEXT NOT NULL,
    asset TEXT NOT NULL,
    account JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (chain_id, subject_address, asset)
);

CREATE TABLE IF NOT EXISTS realization_events (
    id BIGSERIAL PRIMARY KEY,
    chain_id BIGINT NOT NULL,
    subject_address TEXT NOT NULL,
    disposal_report_hash TEXT NOT NULL,
    asset TEXT NOT NULL,
    event JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS realization_events_subject_idx
    ON realization_events (chain_id, subject_address, disposal_report_hash);

CREATE TABLE IF NOT EXISTS replay_cursor (
    policy_id TEXT NOT NULL,
    chain_id BIGINT NOT NULL,
    subject_address TEXT NOT NULL,
    cursor JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (policy_id, chain_id, subject_address)
);
