-- Known address registry: CEX, DEX, bridges, protocol treasuries, system contracts (Purpose §10).
-- chain_id is EVM chain id (e.g. 1 = Ethereum, 10 = Optimism).
CREATE TABLE IF NOT EXISTS known_addresses (
    id SERIAL PRIMARY KEY,
    chain_id INT NOT NULL,
    address VARCHAR(255) NOT NULL,
    label VARCHAR(255),
    category VARCHAR(64) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE(chain_id, address)
);

CREATE INDEX IF NOT EXISTS idx_known_addresses_chain_address ON known_addresses(chain_id, address);
