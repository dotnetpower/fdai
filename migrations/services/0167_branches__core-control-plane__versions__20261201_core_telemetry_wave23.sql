-- Governed Telemetry Observability (Wave 2 + Wave 3):
-- 1. telemetry_diagnostic_binding: per-resource 1:N diagnosticSettings bindings & warming-up tracking
-- 2. telemetry_enrolled_oss_backend: explicitly enrolled & pinned OSS backends (Prometheus/Grafana Loki/Grafana/Tempo)
-- 3. telemetry_custom_table_profile: zero-row shadow classification profiles for *_CL & custom streams (default L3)
-- 4. telemetry_recipe_candidate: shadow -> promoted governed recipe evolution ledger (requires Approver/Owner HIL)
-- 5. telemetry_l4_breakglass_audit: append-only immutable audit log for isolated L4 break-glass sessions

CREATE TABLE IF NOT EXISTS telemetry_diagnostic_binding (
    resource_arm_id TEXT NOT NULL,
    setting_name TEXT NOT NULL,
    category TEXT NOT NULL,
    destination_type TEXT NOT NULL,
    destination_id TEXT NOT NULL,
    dedicated_table_mode BOOLEAN NOT NULL DEFAULT FALSE,
    scope_status TEXT NOT NULL DEFAULT 'inside_envelope',
    configured_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    observed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (resource_arm_id, setting_name, category, destination_type, destination_id)
);

CREATE INDEX IF NOT EXISTS telemetry_diagnostic_binding_dest_idx
    ON telemetry_diagnostic_binding (destination_type, destination_id);

CREATE TABLE IF NOT EXISTS telemetry_enrolled_oss_backend (
    backend_id TEXT PRIMARY KEY,
    tenant_id TEXT NOT NULL DEFAULT '',
    backend_kind TEXT NOT NULL CHECK (
        backend_kind IN ('prometheus', 'grafana_loki', 'managed_grafana_proxy', 'tempo')
    ),
    pinned_origin TEXT NOT NULL,
    display_name TEXT NOT NULL DEFAULT '',
    default_privacy_level TEXT NOT NULL DEFAULT 'L3',
    enrolled_by TEXT NOT NULL,
    active BOOLEAN NOT NULL DEFAULT TRUE,
    enrolled_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS telemetry_enrolled_oss_tenant_kind_idx
    ON telemetry_enrolled_oss_backend (tenant_id, backend_kind, active);

CREATE TABLE IF NOT EXISTS telemetry_custom_table_profile (
    workspace_id TEXT NOT NULL,
    table_name TEXT NOT NULL,
    tenant_id TEXT NOT NULL DEFAULT '',
    classification_state TEXT NOT NULL DEFAULT 'shadow_unclassified' CHECK (
        classification_state IN ('shadow_unclassified', 'classified_approved', 'denied_pii')
    ),
    privacy_level TEXT NOT NULL DEFAULT 'L3',
    dcr_transform_kql_present BOOLEAN NOT NULL DEFAULT FALSE,
    column_schema_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    approved_columns_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    reviewed_by TEXT,
    observed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (workspace_id, table_name)
);

CREATE TABLE IF NOT EXISTS telemetry_recipe_candidate (
    candidate_id TEXT PRIMARY KEY,
    tenant_id TEXT NOT NULL DEFAULT '',
    workspace_id TEXT NOT NULL,
    table_name TEXT NOT NULL,
    backend_kind TEXT NOT NULL DEFAULT 'azure_log_analytics',
    autonomy_mode TEXT NOT NULL DEFAULT 'shadow' CHECK (
        autonomy_mode IN ('shadow', 'promoted', 'rejected', 'demoted')
    ),
    requires_hil_approval BOOLEAN NOT NULL DEFAULT TRUE,
    privacy_level TEXT NOT NULL DEFAULT 'L1',
    parameterized_template TEXT NOT NULL,
    approved_columns_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    backtest_samples INTEGER NOT NULL DEFAULT 0,
    proposed_by TEXT NOT NULL DEFAULT 'Norns',
    approved_by TEXT,
    promotion_event_id TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS telemetry_recipe_candidate_state_idx
    ON telemetry_recipe_candidate (tenant_id, autonomy_mode, updated_at DESC);

CREATE TABLE IF NOT EXISTS telemetry_l4_breakglass_audit (
    session_id TEXT PRIMARY KEY,
    tenant_id TEXT NOT NULL DEFAULT '',
    principal_id TEXT NOT NULL,
    approved_by TEXT NOT NULL,
    approved_by_role TEXT NOT NULL,
    scope_arm_id TEXT NOT NULL,
    table_name TEXT NOT NULL,
    reason TEXT NOT NULL,
    ttl_seconds INTEGER NOT NULL CHECK (ttl_seconds > 0 AND ttl_seconds <= 900),
    expires_at TIMESTAMPTZ NOT NULL,
    queries_executed INTEGER NOT NULL DEFAULT 0,
    opened_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS telemetry_l4_breakglass_tenant_idx
    ON telemetry_l4_breakglass_audit (tenant_id, opened_at DESC);

CREATE OR REPLACE FUNCTION prevent_telemetry_l4_breakglass_mutation()
RETURNS TRIGGER AS $$
BEGIN
    RAISE EXCEPTION 'telemetry_l4_breakglass_audit is append-only; UPDATE and DELETE are forbidden';
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS telemetry_l4_breakglass_immutable_trg ON telemetry_l4_breakglass_audit;
CREATE TRIGGER telemetry_l4_breakglass_immutable_trg
    BEFORE UPDATE OR DELETE ON telemetry_l4_breakglass_audit
    FOR EACH ROW EXECUTE FUNCTION prevent_telemetry_l4_breakglass_mutation();

DO $$
BEGIN
    REVOKE ALL PRIVILEGES ON TABLE
        telemetry_diagnostic_binding,
        telemetry_enrolled_oss_backend,
        telemetry_custom_table_profile,
        telemetry_recipe_candidate,
        telemetry_l4_breakglass_audit
    FROM PUBLIC;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'fdai_core') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE telemetry_diagnostic_binding TO fdai_core;
        GRANT SELECT, INSERT, UPDATE ON TABLE telemetry_enrolled_oss_backend TO fdai_core;
        GRANT SELECT, INSERT, UPDATE ON TABLE telemetry_custom_table_profile TO fdai_core;
        GRANT SELECT, INSERT, UPDATE ON TABLE telemetry_recipe_candidate TO fdai_core;
        GRANT SELECT, INSERT ON TABLE telemetry_l4_breakglass_audit TO fdai_core;
    END IF;
END $$;
