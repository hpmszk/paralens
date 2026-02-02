-- Rule metadata for behavior engine (Purpose §12).
CREATE TABLE IF NOT EXISTS rule_metadata (
    id SERIAL PRIMARY KEY,
    rule_id VARCHAR(64) NOT NULL,
    version VARCHAR(32) NOT NULL,
    description TEXT,
    "window" VARCHAR(16) NOT NULL,
    severity_min NUMERIC(5,4) NOT NULL,
    severity_max NUMERIC(5,4) NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE(rule_id, version)
);

CREATE INDEX IF NOT EXISTS idx_rule_metadata_enabled ON rule_metadata(enabled) WHERE enabled = true;
