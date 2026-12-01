-- Enterprise Code Security (ASPM) Persistent Ledger & Supply Chain Schema
-- Supports: registered repositories, real deterministic scan runs with coverage receipts,
-- commit-to-commit diff tracking, CycloneDX/SPDX SBOM components + VEX,
-- audited issue adjudications (with mandatory TTL expiration for accepted_risk),
-- signed Fix Group remediation packs, and PR Gate governance policies.

CREATE TABLE IF NOT EXISTS code_security_repository (
    repo_id TEXT PRIMARY KEY CHECK (char_length(repo_id) BETWEEN 2 AND 128),
    display_name TEXT NOT NULL CHECK (char_length(display_name) BETWEEN 1 AND 200),
    scm_provider TEXT NOT NULL DEFAULT 'github' CHECK (
        scm_provider IN ('github', 'gitlab', 'azure_devops', 'local')
    ),
    remote_url TEXT NOT NULL DEFAULT '',
    local_path TEXT NOT NULL DEFAULT '',
    default_branch TEXT NOT NULL DEFAULT 'main',
    exposure_tier TEXT NOT NULL DEFAULT 'internal' CHECK (
        exposure_tier IN ('internet_exposed', 'waf_protected', 'internal', 'not_deployed')
    ),
    codeowners TEXT NOT NULL DEFAULT '',
    schedule_cron TEXT NOT NULL DEFAULT '0 20 * * *',
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    last_scan_run_id TEXT,
    last_commit_sha TEXT NOT NULL DEFAULT '',
    last_scanned_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_cs_repo_updated
    ON code_security_repository (updated_at DESC);

CREATE TABLE IF NOT EXISTS code_security_scan_run (
    run_id TEXT PRIMARY KEY CHECK (char_length(run_id) BETWEEN 4 AND 128),
    repo_id TEXT NOT NULL REFERENCES code_security_repository(repo_id) ON DELETE CASCADE,
    commit_sha TEXT NOT NULL DEFAULT '',
    git_ref TEXT NOT NULL DEFAULT 'HEAD',
    trigger_kind TEXT NOT NULL DEFAULT 'manual' CHECK (
        trigger_kind IN ('manual', 'schedule', 'pr', 'push', 'rescan_verify')
    ),
    status TEXT NOT NULL DEFAULT 'running' CHECK (
        status IN ('queued', 'running', 'completed', 'partial', 'failed')
    ),
    prepared_digest TEXT NOT NULL DEFAULT '',
    coverage_complete BOOLEAN NOT NULL DEFAULT FALSE,
    coverage_receipt JSONB NOT NULL DEFAULT '{}'::jsonb,
    diff_summary JSONB NOT NULL DEFAULT '{}'::jsonb,
    issues_count INT NOT NULL DEFAULT 0 CHECK (issues_count >= 0),
    sbom_count INT NOT NULL DEFAULT 0 CHECK (sbom_count >= 0),
    secrets_count INT NOT NULL DEFAULT 0 CHECK (secrets_count >= 0),
    issues_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    duration_ms BIGINT NOT NULL DEFAULT 0 CHECK (duration_ms >= 0),
    actor_oid TEXT NOT NULL DEFAULT 'operator',
    started_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    completed_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_cs_scan_run_repo_started
    ON code_security_scan_run (repo_id, started_at DESC);

CREATE TABLE IF NOT EXISTS code_security_adjudication (
    adjudication_id TEXT PRIMARY KEY CHECK (char_length(adjudication_id) BETWEEN 4 AND 128),
    issue_id TEXT NOT NULL CHECK (char_length(issue_id) BETWEEN 2 AND 200),
    repo_id TEXT NOT NULL DEFAULT '',
    decision TEXT NOT NULL CHECK (
        decision IN (
            'open',
            'triaged',
            'in_progress',
            'fix_claimed',
            'verified_fixed',
            'false_positive',
            'accepted_risk'
        )
    ),
    rationale TEXT NOT NULL DEFAULT '',
    actor_oid TEXT NOT NULL DEFAULT 'operator',
    approver_oid TEXT NOT NULL DEFAULT '',
    assignee TEXT NOT NULL DEFAULT '',
    expires_at TIMESTAMPTZ,
    requires_rescan_verification BOOLEAN NOT NULL DEFAULT FALSE,
    audit_digest TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_cs_adj_issue_created
    ON code_security_adjudication (issue_id, created_at DESC);

CREATE TABLE IF NOT EXISTS code_security_sbom_component (
    id BIGSERIAL PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES code_security_scan_run(run_id) ON DELETE CASCADE,
    repo_id TEXT NOT NULL,
    purl TEXT NOT NULL,
    name TEXT NOT NULL,
    version TEXT NOT NULL DEFAULT '',
    ecosystem TEXT NOT NULL DEFAULT '',
    license_spdx TEXT NOT NULL DEFAULT 'UNKNOWN',
    license_forbidden BOOLEAN NOT NULL DEFAULT FALSE,
    direct BOOLEAN NOT NULL DEFAULT TRUE,
    vex_status TEXT NOT NULL DEFAULT 'under_investigation' CHECK (
        vex_status IN ('affected', 'not_affected', 'fixed', 'under_investigation')
    ),
    vulnerability_ids JSONB NOT NULL DEFAULT '[]'::jsonb,
    deployed_workloads JSONB NOT NULL DEFAULT '[]'::jsonb,
    observed_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_cs_sbom_repo_name
    ON code_security_sbom_component (repo_id, name);

CREATE INDEX IF NOT EXISTS idx_cs_sbom_purl
    ON code_security_sbom_component (purl);

CREATE INDEX IF NOT EXISTS idx_cs_sbom_repo_observed
    ON code_security_sbom_component (repo_id, observed_at DESC);

CREATE TABLE IF NOT EXISTS code_security_remediation_pack (
    pack_id TEXT PRIMARY KEY CHECK (char_length(pack_id) BETWEEN 4 AND 128),
    group_id TEXT NOT NULL,
    repo_id TEXT NOT NULL DEFAULT '',
    provider_id TEXT NOT NULL DEFAULT '',
    mode TEXT NOT NULL DEFAULT 'shadow_draft' CHECK (
        mode IN ('shadow_draft', 'export_blocked', 'exported', 'patch_pr_proposed', 'verified_fixed')
    ),
    issue_ids JSONB NOT NULL DEFAULT '[]'::jsonb,
    pack_digest TEXT NOT NULL DEFAULT '',
    payload_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    safeguards_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    actor_oid TEXT NOT NULL DEFAULT 'operator',
    approver_oid TEXT NOT NULL DEFAULT '',
    rescan_verified_run_id TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_cs_rem_pack_created
    ON code_security_remediation_pack (created_at DESC);

CREATE TABLE IF NOT EXISTS code_security_policy (
    policy_id TEXT PRIMARY KEY,
    pr_gate_mode TEXT NOT NULL DEFAULT 'shadow' CHECK (pr_gate_mode IN ('shadow', 'enforce')),
    block_on_p0 BOOLEAN NOT NULL DEFAULT TRUE,
    block_on_kev BOOLEAN NOT NULL DEFAULT TRUE,
    block_on_active_secret BOOLEAN NOT NULL DEFAULT TRUE,
    block_on_forbidden_license BOOLEAN NOT NULL DEFAULT TRUE,
    sla_p0_days INT NOT NULL DEFAULT 3 CHECK (sla_p0_days BETWEEN 1 AND 30),
    sla_p1_days INT NOT NULL DEFAULT 14 CHECK (sla_p1_days BETWEEN 1 AND 90),
    sla_p2_days INT NOT NULL DEFAULT 30 CHECK (sla_p2_days BETWEEN 1 AND 180),
    sla_p3_days INT NOT NULL DEFAULT 90 CHECK (sla_p3_days BETWEEN 1 AND 365),
    forbidden_licenses JSONB NOT NULL DEFAULT '["AGPL-3.0", "GPL-3.0", "SSPL-1.0"]'::jsonb,
    updated_by TEXT NOT NULL DEFAULT 'system',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

INSERT INTO code_security_policy (policy_id)
VALUES ('default')
ON CONFLICT (policy_id) DO NOTHING;
