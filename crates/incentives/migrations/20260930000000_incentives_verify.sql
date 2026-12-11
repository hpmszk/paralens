-- Verify-mode run persistence.
--
-- A verify run reconstructs a campaign's shares from the event log and
-- compares them against what Merkl claimed under one merkle root. It is a
-- third artifact beside derive runs and cohort runs, with its own identity, so
-- it gets its own table rather than a discriminator column on either.

CREATE TABLE IF NOT EXISTS incentive_verify_runs (
    run_id TEXT PRIMARY KEY,
    campaign_id TEXT NOT NULL,
    chain_id BIGINT NOT NULL,
    merkl_root TEXT NOT NULL,
    output_hash TEXT NOT NULL,
    findings BIGINT NOT NULL,
    report JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS incentive_verify_runs_campaign_idx
    ON incentive_verify_runs (campaign_id, created_at DESC);
