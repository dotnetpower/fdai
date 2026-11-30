-- Governed Telemetry Observability (Wave 1):
-- 1. telemetry_permission_decision_ledger: persistent operator denials/downgrades & suppression state
-- 2. telemetry_workspace_schema_cache: zero-row /metadata & ARM /tables schema/plan cache
-- 3. telemetry_query_receipt: tamper-evident read-only telemetry execution receipts (no raw PII)

CREATE TABLE IF NOT EXISTS telemetry_permission_decision_ledger (
    permission_fingerprint TEXT PRIMARY KEY,
    principal_id TEXT NOT NULL,
    tenant_id TEXT NOT NULL DEFAULT '',
    scope_arm_id TEXT NOT NULL,
    target_backend TEXT NOT NULL,
    data_classification TEXT NOT NULL DEFAULT 'L3',
    actions_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    policy_revision TEXT NOT NULL,
    role_assignment_etag TEXT NOT NULL DEFAULT '',
    disposition TEXT NOT NULL CHECK (
        disposition IN (
            'deny_permanent',
            'deny_until_ttl',
            'deny_with_downgrade',
            'deny_once',
            'revoked',
            'granted_externally'
        )
    ),
    downgraded_mode TEXT,
    block_narrower_requests BOOLEAN NOT NULL DEFAULT FALSE,
    decided_by TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    incident_id TEXT,
    expires_at TIMESTAMPTZ,
    decided_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS telemetry_permission_decision_scope_idx
    ON telemetry_permission_decision_ledger (scope_arm_id, target_backend, disposition);

CREATE TABLE IF NOT EXISTS telemetry_workspace_schema_cache (
    workspace_id TEXT NOT NULL,
    table_name TEXT NOT NULL,
    plan_tier TEXT NOT NULL DEFAULT 'Analytics',
    retention_days INTEGER,
    total_retention_days INTEGER,
    columns_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    privacy_level TEXT NOT NULL DEFAULT 'L3',
    pii_heuristic_flagged BOOLEAN NOT NULL DEFAULT FALSE,
    policy_revision TEXT NOT NULL DEFAULT '',
    observed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NOT NULL DEFAULT (NOW() + INTERVAL '6 hours'),
    PRIMARY KEY (workspace_id, table_name)
);

CREATE INDEX IF NOT EXISTS telemetry_workspace_schema_expiry_idx
    ON telemetry_workspace_schema_cache (expires_at);

CREATE TABLE IF NOT EXISTS telemetry_query_receipt (
    receipt_id TEXT PRIMARY KEY,
    principal_id TEXT NOT NULL DEFAULT '',
    tenant_id TEXT NOT NULL DEFAULT '',
    query_mode TEXT NOT NULL CHECK (
        query_mode IN ('reviewed_recipe', 'schema_ast', 'guarded_adhoc')
    ),
    backend TEXT NOT NULL,
    target_scope TEXT NOT NULL,
    privacy_level TEXT NOT NULL,
    outcome_code TEXT NOT NULL,
    query_digest TEXT NOT NULL,
    timespan TEXT NOT NULL DEFAULT 'PT30M',
    row_count INTEGER NOT NULL DEFAULT 0,
    partial_error BOOLEAN NOT NULL DEFAULT FALSE,
    truncated BOOLEAN NOT NULL DEFAULT FALSE,
    redactions_applied INTEGER NOT NULL DEFAULT 0,
    duration_ms BIGINT NOT NULL DEFAULT 0,
    detail_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS telemetry_query_receipt_recorded_idx
    ON telemetry_query_receipt (recorded_at DESC);

CREATE INDEX IF NOT EXISTS telemetry_query_receipt_tenant_principal_idx
    ON telemetry_query_receipt (tenant_id, principal_id, recorded_at DESC);

CREATE OR REPLACE FUNCTION prevent_telemetry_query_receipt_mutation()
RETURNS TRIGGER AS $$
BEGIN
    RAISE EXCEPTION 'telemetry_query_receipt is append-only; UPDATE and DELETE are forbidden';
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS telemetry_query_receipt_immutable_trg ON telemetry_query_receipt;
CREATE TRIGGER telemetry_query_receipt_immutable_trg
    BEFORE UPDATE OR DELETE ON telemetry_query_receipt
    FOR EACH ROW EXECUTE FUNCTION prevent_telemetry_query_receipt_mutation();

DO $$
BEGIN
    REVOKE ALL PRIVILEGES ON TABLE
        telemetry_permission_decision_ledger,
        telemetry_workspace_schema_cache,
        telemetry_query_receipt
    FROM PUBLIC;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'fdai_core') THEN
        GRANT SELECT, INSERT, UPDATE ON TABLE telemetry_permission_decision_ledger TO fdai_core;
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE telemetry_workspace_schema_cache TO fdai_core;
        GRANT SELECT, INSERT ON TABLE telemetry_query_receipt TO fdai_core;
    END IF;
END $$;
