CREATE TABLE IF NOT EXISTS chains (
    id SERIAL PRIMARY KEY,
    chain_id BIGINT NOT NULL UNIQUE,
    name VARCHAR(100) NOT NULL
);

CREATE TABLE IF NOT EXISTS blocks (
    id SERIAL PRIMARY KEY,
    chain_id BIGINT NOT NULL REFERENCES chains(id),
    block_number BIGINT NOT NULL,
    block_hash VARCHAR(255) NOT NULL,
    timestamp TIMESTAMP NOT NULL,
    canonical BOOLEAN DEFAULT TRUE,
    UNIQUE(chain_id, block_number)
);

CREATE TABLE IF NOT EXISTS tokens (
    id SERIAL PRIMARY KEY,
    chain_id BIGINT NOT NULL REFERENCES chains(id),
    token_address VARCHAR(255) NOT NULL,
    symbol VARCHAR(20),
    decimals INT,
    name VARCHAR(100),
    UNIQUE(chain_id, token_address)
);

CREATE TABLE IF NOT EXISTS token_events (
    id SERIAL PRIMARY KEY,
    block_id BIGINT NOT NULL REFERENCES blocks(id) ON DELETE CASCADE,
    token_id BIGINT NOT NULL REFERENCES tokens(id),
    transaction_hash VARCHAR(255) NOT NULL,
    log_index INT NOT NULL,
    from_address VARCHAR(255),
    to_address VARCHAR(255),
    amount NUMERIC(38,0) NOT NULL,
    timestamp TIMESTAMP NOT NULL,
    event_type VARCHAR(20) NOT NULL, -- 'transfer', 'mint', 'burn' 
    UNIQUE(block_id, transaction_hash, log_index)
);

