-- Derive-mode run persistence.
--
-- One row per sealed run, keyed by the content id of its pinned inputs, with
-- the whole artifact stored as JSONB so the schema can evolve without a
-- migration for every new metric. Position series and chunk state belong to
-- later phases and land with their own migration.

CREATE TABLE IF NOT EXISTS incentive_runs (
    run_id TEXT PRIMARY KEY,
    campaign_id TEXT NOT NULL,
    compute_chain_id BIGINT NOT NULL,
    output_hash TEXT NOT NULL,
    report JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS incentive_runs_campaign_idx
    ON incentive_runs (campaign_id, created_at DESC);

CREATE INDEX IF NOT EXISTS incentive_runs_hash_idx
    ON incentive_runs (output_hash);
