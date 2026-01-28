ALTER TABLE last_processed_blocks
ADD COLUMN IF NOT EXISTS token_id INT REFERENCES tokens(id);

-- Backfill token_id for existing rows where possible.
-- For the current indexer we track USDT on Optimism:
--   token address: 0x94b008aa00579c1307b0ef2c499ad98a8ce58e58
UPDATE last_processed_blocks AS l
SET token_id = t.id
FROM chains AS c
JOIN tokens AS t
  ON t.chain_id = c.id
WHERE l.chain_id = c.id
  AND l.token_id IS NULL
  AND t.token_address = '0x94b008aa00579c1307b0ef2c499ad98a8ce58e58';

-- Any remaining rows without a token_id are legacy/invalid for our current
-- per-(chain, token) tracking model. It is safe to drop them because they
-- only store "progress" metadata and will be recreated on next index run.
DELETE FROM last_processed_blocks
WHERE token_id IS NULL;

-- Enforce NOT NULL only after backfill + cleanup.
ALTER TABLE last_processed_blocks
ALTER COLUMN token_id SET NOT NULL;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'last_processed_blocks_chain_id_token_id_key'
    ) THEN
        ALTER TABLE last_processed_blocks
        ADD CONSTRAINT last_processed_blocks_chain_id_token_id_key
        UNIQUE (chain_id, token_id);
    END IF;
END
$$;

