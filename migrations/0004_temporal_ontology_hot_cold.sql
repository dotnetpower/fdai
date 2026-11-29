-- Hot / Warm / Cold Tiered Storage for Temporal-Dynamical Ontology
-- Prevents unbounded table growth via hourly Warm rollups, content-addressed Cold archive
-- manifests, scope-bounded Hot caps, and TTL expiration under legal_hold protection.

CREATE TABLE IF NOT EXISTS azure_telemetry_rollup_hourly (
    subscription_id TEXT NOT NULL CHECK (char_length(subscription_id) BETWEEN 1 AND 128),
    resource_id TEXT NOT NULL CHECK (char_length(resource_id) BETWEEN 1 AND 512),
    resource_type TEXT NOT NULL CHECK (char_length(resource_type) BETWEEN 1 AND 256),
    metric_or_change_concept TEXT NOT NULL CHECK (metric_or_change_concept ~ '^[A-Za-z0-9_.:-]{1,128}$'),
    bucket_hour TIMESTAMPTZ NOT NULL,
    sample_count BIGINT NOT NULL CHECK (sample_count >= 1),
    min_val DOUBLE PRECISION NOT NULL CHECK (min_val = min_val),
    max_val DOUBLE PRECISION NOT NULL CHECK (max_val = max_val AND max_val >= min_val),
    avg_val DOUBLE PRECISION NOT NULL CHECK (avg_val = avg_val),
    p95_val DOUBLE PRECISION NOT NULL CHECK (p95_val = p95_val),
    sum_sq DOUBLE PRECISION NOT NULL DEFAULT 0.0 CHECK (sum_sq = sum_sq AND sum_sq >= 0.0),
    latest_ingested_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (subscription_id, resource_id, metric_or_change_concept, bucket_hour)
);

CREATE INDEX IF NOT EXISTS idx_azure_telemetry_rollup_warm_lookup
    ON azure_telemetry_rollup_hourly (resource_id, metric_or_change_concept, bucket_hour DESC);

CREATE INDEX IF NOT EXISTS idx_azure_telemetry_rollup_warm_sweep
    ON azure_telemetry_rollup_hourly (subscription_id, bucket_hour ASC);

CREATE TABLE IF NOT EXISTS ontology_cold_archive_manifest (
    archive_id TEXT PRIMARY KEY CHECK (char_length(archive_id) BETWEEN 1 AND 128),
    tier_source TEXT NOT NULL CHECK (
        tier_source IN (
            'telemetry_hourly',
            'bitemporal_topology',
            'forecast_episode',
            'preventive_guard_gaps'
        )
    ),
    subscription_id TEXT NOT NULL CHECK (char_length(subscription_id) BETWEEN 1 AND 128),
    window_start TIMESTAMPTZ NOT NULL,
    window_end TIMESTAMPTZ NOT NULL,
    row_count BIGINT NOT NULL CHECK (row_count >= 0),
    summary_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    payload_sha256 TEXT NOT NULL CHECK (payload_sha256 ~ '^sha256:[0-9a-f]{64}$'),
    retention_until TIMESTAMPTZ NOT NULL,
    legal_hold BOOLEAN NOT NULL DEFAULT FALSE,
    archived_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CHECK (window_end >= window_start),
    CHECK (retention_until >= archived_at)
);

CREATE INDEX IF NOT EXISTS idx_ontology_cold_archive_expiry
    ON ontology_cold_archive_manifest (legal_hold, retention_until ASC);

CREATE INDEX IF NOT EXISTS idx_ontology_cold_archive_scope_window
    ON ontology_cold_archive_manifest (subscription_id, tier_source, window_start DESC);

CREATE TABLE IF NOT EXISTS ontology_storage_tier_policy (
    policy_key TEXT PRIMARY KEY CHECK (char_length(policy_key) BETWEEN 1 AND 64),
    hot_retention_days INTEGER NOT NULL DEFAULT 7 CHECK (hot_retention_days BETWEEN 1 AND 30),
    warm_retention_days INTEGER NOT NULL DEFAULT 90 CHECK (warm_retention_days BETWEEN 7 AND 365),
    cold_retention_days INTEGER NOT NULL DEFAULT 365 CHECK (cold_retention_days BETWEEN 30 AND 3650),
    closed_topology_hot_days INTEGER NOT NULL DEFAULT 30 CHECK (closed_topology_hot_days BETWEEN 1 AND 180),
    max_hot_rows_per_scope BIGINT NOT NULL DEFAULT 250000 CHECK (max_hot_rows_per_scope BETWEEN 1000 AND 50000000),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CHECK (warm_retention_days >= hot_retention_days),
    CHECK (cold_retention_days >= warm_retention_days)
);

INSERT INTO ontology_storage_tier_policy (
    policy_key,
    hot_retention_days,
    warm_retention_days,
    cold_retention_days,
    closed_topology_hot_days,
    max_hot_rows_per_scope
) VALUES ('default', 7, 90, 365, 30, 250000)
ON CONFLICT (policy_key) DO NOTHING;

CREATE INDEX IF NOT EXISTS idx_azure_telemetry_hot_sweep
    ON azure_telemetry_series (subscription_id, valid_at ASC);

CREATE INDEX IF NOT EXISTS idx_ontology_topology_bitemp_closed_sweep
    ON ontology_topology_bitemporal (subscription_id, valid_to ASC)
    WHERE valid_to IS NOT NULL;
