-- Chain-wide Smart Money pipeline: versioned outcomes, projected tx facts,
-- chain ingestion cursors/chunks, and materialized wallet profiles.
--
-- Runs on the existing Postgres + Parquet/S3 stack (Milestone 1). `tx_facts` is
-- the OLAP-shaped projection that a ClickHouse sink can later mirror behind the
-- same `TxFactSink` trait without schema change here.

-- 1. Versioned outcomes: a stale row (older engine) is detected by comparing
-- `classifier_version` against the current `CLASSIFIER_VERSION`, then re-queued
-- without touching the immutable L0 cache. One row per tx; a newer version
-- overwrites (we keep the freshest verdict, not an accumulating version log).
ALTER TABLE tx_outcomes
    ADD COLUMN IF NOT EXISTS classifier_version INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS tx_outcomes_version_idx
    ON tx_outcomes (chain_id, classifier_version);

-- 2. tx_facts — the hot, projected columns of WalletClassifyRowV4 for discovery
-- and leaderboard aggregation. The full analysis blob stays in tx_outcomes.
CREATE TABLE IF NOT EXISTS tx_facts (
    chain_id BIGINT NOT NULL,
    tx_hash TEXT NOT NULL,
    block_number BIGINT NOT NULL,
    block_timestamp BIGINT NOT NULL,
    signer TEXT NOT NULL,
    actor TEXT NOT NULL,
    tx_to TEXT,
    intent TEXT NOT NULL,
    intent_status TEXT,
    primary_motifs TEXT[] NOT NULL DEFAULT '{}',
    behavioral_tags TEXT[] NOT NULL DEFAULT '{}',
    protocols TEXT[] NOT NULL DEFAULT '{}',
    net_usd DOUBLE PRECISION,
    realized_pnl_usd DOUBLE PRECISION,
    structural_profit_usd DOUBLE PRECISION,
    fee_usd DOUBLE PRECISION NOT NULL DEFAULT 0,
    actor_ne_signer BOOLEAN NOT NULL DEFAULT FALSE,
    has_flash_loan BOOLEAN NOT NULL DEFAULT FALSE,
    has_cyclic_arbitrage BOOLEAN NOT NULL DEFAULT FALSE,
    classifier_version INTEGER NOT NULL DEFAULT 0,
    ingested_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (chain_id, tx_hash)
);

CREATE INDEX IF NOT EXISTS tx_facts_signer_idx ON tx_facts (chain_id, signer, block_number);
CREATE INDEX IF NOT EXISTS tx_facts_actor_idx ON tx_facts (chain_id, actor, block_number);
CREATE INDEX IF NOT EXISTS tx_facts_intent_idx ON tx_facts (chain_id, intent);
CREATE INDEX IF NOT EXISTS tx_facts_block_idx ON tx_facts (chain_id, block_number);

-- 3. Chain ingestion state. `chain_cursors` tracks the rolling window per chain;
-- `chain_chunks` is the unit-of-work queue a worker fleet claims.
CREATE TABLE IF NOT EXISTS chain_cursors (
    chain_id BIGINT PRIMARY KEY,
    tip_block BIGINT NOT NULL DEFAULT 0,
    l0_through_block BIGINT NOT NULL DEFAULT 0,
    classified_through_block BIGINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS chain_chunks (
    chain_id BIGINT NOT NULL,
    from_block BIGINT NOT NULL,
    to_block_excl BIGINT NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    tx_count INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at TIMESTAMPTZ,
    PRIMARY KEY (chain_id, from_block, to_block_excl)
);

CREATE INDEX IF NOT EXISTS chain_chunks_status_idx ON chain_chunks (chain_id, status);

-- 4. Materialized wallet profiles — the durable output of the wallet engine.
-- `profile_json` holds the full serialized WalletAnalysis; the flat columns are
-- for ranking/search. `feature_vector` is a plain float array (pgvector later).
CREATE TABLE IF NOT EXISTS wallets (
    chain_id BIGINT NOT NULL,
    address TEXT NOT NULL,
    primary_kind TEXT NOT NULL,
    confidence INTEGER NOT NULL DEFAULT 0,
    tags TEXT[] NOT NULL DEFAULT '{}',
    tx_count INTEGER NOT NULL DEFAULT 0,
    realized_pnl_usd DOUBLE PRECISION,
    unrealized_sellable_usd DOUBLE PRECISION,
    total_pnl_usd DOUBLE PRECISION,
    first_block BIGINT NOT NULL DEFAULT 0,
    last_block BIGINT NOT NULL DEFAULT 0,
    feature_vector DOUBLE PRECISION[] NOT NULL DEFAULT '{}',
    engine_version INTEGER NOT NULL DEFAULT 0,
    profile_json JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (chain_id, address)
);

CREATE INDEX IF NOT EXISTS wallets_kind_idx ON wallets (chain_id, primary_kind);
CREATE INDEX IF NOT EXISTS wallets_total_pnl_idx ON wallets (chain_id, total_pnl_usd DESC NULLS LAST);
