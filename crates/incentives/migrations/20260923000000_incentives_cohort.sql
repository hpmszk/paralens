-- Cohort-mode run persistence.
--
-- Separate from `incentive_runs` because a cohort run is a different artifact
-- with a different identity: its run id is the content id of
-- `(campaign, chain, windows)`, and re-running one campaign over a later post
-- window is a new run rather than a replacement of the old one. Folding both
-- into one table would make that distinction invisible.

CREATE TABLE IF NOT EXISTS incentive_cohort_runs (
    run_id TEXT PRIMARY KEY,
    campaign_id TEXT NOT NULL,
    chain_id BIGINT NOT NULL,
    output_hash TEXT NOT NULL,
    retention_is_final BOOLEAN NOT NULL,
    report JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS incentive_cohort_runs_campaign_idx
    ON incentive_cohort_runs (campaign_id, created_at DESC);

CREATE INDEX IF NOT EXISTS incentive_cohort_runs_hash_idx
    ON incentive_cohort_runs (output_hash);
