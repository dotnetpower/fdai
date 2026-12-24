-- Mandatory 35-control observer durability (core-control-plane):
-- 1. mandatory_monitoring_arg_snapshots: latest per-subscription ARG snapshot (pq-02 diff, al-05 stopped apps)
-- 2. mandatory_monitoring_baselines: 14-day KST same-hour metric baselines (pq-01)
-- 3. mandatory_monitoring_state_blobs: ARM correlation ring, learned identities, Kudu sets, coverage
-- The runtime role fdai_core holds no CREATE privilege on schema public, so the observer cannot
-- create these tables itself. Installations whose observer did create them are kept as they are.

CREATE TABLE IF NOT EXISTS mandatory_monitoring_arg_snapshots (
    subscription_id TEXT PRIMARY KEY,
    updated_at_ms BIGINT NOT NULL,
    snapshot_json JSONB NOT NULL
);

CREATE TABLE IF NOT EXISTS mandatory_monitoring_baselines (
    resource_id TEXT NOT NULL,
    metric_name TEXT NOT NULL,
    kst_hour SMALLINT NOT NULL,
    sample_days INTEGER NOT NULL,
    avg_15m DOUBLE PRECISION NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    day_buckets_json JSONB,
    PRIMARY KEY (resource_id, metric_name, kst_hour)
);

ALTER TABLE mandatory_monitoring_baselines ADD COLUMN IF NOT EXISTS day_buckets_json JSONB;

CREATE TABLE IF NOT EXISTS mandatory_monitoring_state_blobs (
    blob_key TEXT PRIMARY KEY,
    updated_at_ms BIGINT NOT NULL,
    expires_at_ms BIGINT,
    blob_json JSONB NOT NULL
);

DO $$
BEGIN
    REVOKE ALL PRIVILEGES ON TABLE
        mandatory_monitoring_arg_snapshots,
        mandatory_monitoring_baselines,
        mandatory_monitoring_state_blobs
    FROM PUBLIC;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'fdai_core') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
            mandatory_monitoring_arg_snapshots,
            mandatory_monitoring_baselines,
            mandatory_monitoring_state_blobs
        TO fdai_core;
    END IF;
END $$;
