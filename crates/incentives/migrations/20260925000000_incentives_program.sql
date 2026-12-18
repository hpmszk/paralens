-- Programs: which opportunities a sponsor's share link reads.
--
-- Configuration rather than an artifact — nothing here is sealed or content
-- addressed — so a write replaces in place. The program is stored whole as
-- JSONB, like runs, so adding a field needs no migration. The share key is
-- never stored; `program.key_hash` holds its blake3 hash.

CREATE TABLE IF NOT EXISTS incentive_programs (
    slug TEXT PRIMARY KEY,
    program JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
