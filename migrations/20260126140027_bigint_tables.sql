-- Add migration script here
-- Migration: create core tables for blockchain indexer

-- Chains table
-- IDs are SERIAL (i32), chain_id INT for now; can optimize to BIGINT later
CREATE TABLE IF NOT EXISTS chains (
    id SERIAL PRIMARY KEY,          -- Rust i32
    chain_id INT NOT NULL UNIQUE,   -- Rust i32 (can optimize to BIGINT/i64 later)
    name VARCHAR(100) NOT NULL
);

-- Blocks table
-- chain_id references chains.id (INT4) → Rust i32
-- block_number is BIGINT → Rust i64
CREATE TABLE IF NOT EXISTS blocks (
    id SERIAL PRIMARY KEY,          -- Rust i32
    chain_id INT NOT NULL REFERENCES chains(id),
    block_number BIGINT NOT NULL,   -- Rust i64
    block_hash VARCHAR(255) NOT NULL,
    timestamp TIMESTAMPTZ NOT NULL,
    canonical BOOLEAN DEFAULT TRUE,
    UNIQUE(chain_id, block_number)
);

-- Tokens table
-- chain_id references chains.id (INT4) → Rust i32
CREATE TABLE IF NOT EXISTS tokens (
    id SERIAL PRIMARY KEY,          -- Rust i32
    chain_id INT NOT NULL REFERENCES chains(id),
    token_address VARCHAR(255) NOT NULL,
    symbol VARCHAR(20),
    decimals INT,
    name VARCHAR(100),
    UNIQUE(chain_id, token_address)
);

-- Token events table
-- block_id references blocks.id (INT4) → Rust i32
-- token_id references tokens.id (INT4) → Rust i32
-- amount is NUMERIC(38,0) → Rust Decimal
CREATE TABLE IF NOT EXISTS token_events (
    id SERIAL PRIMARY KEY,              -- Rust i32
    block_id INT NOT NULL REFERENCES blocks(id) ON DELETE CASCADE,
    token_id INT NOT NULL REFERENCES tokens(id),
    transaction_hash VARCHAR(255) NOT NULL,
    log_index INT NOT NULL,             -- Rust i32
    from_address VARCHAR(255),
    to_address VARCHAR(255),
    amount NUMERIC(38,0) NOT NULL,      -- Rust Decimal
    timestamp TIMESTAMPTZ NOT NULL,
    event_type VARCHAR(20) NOT NULL,    -- 'transfer', 'mint', 'burn'
    UNIQUE(block_id, transaction_hash, log_index)
);
