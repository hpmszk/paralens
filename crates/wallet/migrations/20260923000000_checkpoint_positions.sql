-- Position accounts must survive a reorg rewind the same way inventory does.
--
-- `position_checkpoints.accounts` held only the inventory side, and
-- `rewind_to_block` deleted and restored only `inventory_accounts`. Position
-- balances therefore survived a rewind untouched: after a reorg the inventory
-- side reflected the rewound state while the position side still reflected the
-- orphaned future, and nothing reported the disagreement. The in-memory store
-- never had this problem — it snapshots the whole `StoreState`.
--
-- Defaulting to an empty array keeps pre-existing checkpoint rows readable; a
-- rewind onto one of them restores no positions, which is the same outcome as
-- before this column existed and strictly better than restoring wrong ones.

ALTER TABLE position_checkpoints
    ADD COLUMN IF NOT EXISTS positions JSONB NOT NULL DEFAULT '[]'::jsonb;
