-- Cross-transaction position balances.
--
-- The accounting engine previously tracked fungible inventory only: protocol
-- positions (lending supply, debt, LP) had a declared type and no write path,
-- so `position_accounts()` could only ever return empty. This gives them
-- somewhere to live.
--
-- Keyed by venue as well as asset: without it two Morpho Blue markets held by
-- one address would collapse into a single balance, which defeats the purpose
-- of the ledger.

CREATE TABLE IF NOT EXISTS position_accounts (
    chain_id BIGINT NOT NULL,
    subject_address TEXT NOT NULL,
    venue TEXT NOT NULL,
    kind TEXT NOT NULL,
    asset TEXT NOT NULL,
    account JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (chain_id, subject_address, venue, kind, asset)
);

CREATE INDEX IF NOT EXISTS position_accounts_subject_idx
    ON position_accounts (chain_id, subject_address);

CREATE INDEX IF NOT EXISTS position_accounts_venue_idx
    ON position_accounts (chain_id, venue, kind);
