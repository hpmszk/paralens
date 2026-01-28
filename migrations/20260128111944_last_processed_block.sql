-- Add migration script here
CREATE TABLE IF NOT EXISTS last_processed_blocks (
    id SERIAL PRIMARY KEY,
    block_number BIGINT NOT NULL,
    chain_id INT NOT NULL REFERENCES chains(id),
    timestamp TIMESTAMPTZ NOT NULL
);