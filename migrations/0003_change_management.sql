-- Change Management Core Schema (Phase 0..4)
-- Supports Multimodal Change Requests, Change Windows (maintenance/freeze/blackout),
-- Conflict Receipts, Continuous Verification Runs, Post-Implementation Reviews (PIR),
-- Unauthorized Change Findings, Standard Change Templates, and External ITSM Links.

CREATE TABLE IF NOT EXISTS change_request (
    change_id TEXT PRIMARY KEY CHECK (char_length(change_id) BETWEEN 1 AND 128),
    change_model TEXT NOT NULL CHECK (change_model IN ('standard', 'normal', 'emergency', 'unauthorized')),
    state TEXT NOT NULL CHECK (state IN (
        'draft', 'assessed', 'scheduled', 'pending_approval', 'approved',
        'implementing', 'verifying', 'closed', 'rolled_back', 'rejected'
    )),
    risk_tier TEXT NOT NULL CHECK (risk_tier IN ('A0', 'A1', 'A2', 'A3', 'A4')),
    promotion_mode TEXT NOT NULL DEFAULT 'shadow' CHECK (promotion_mode IN ('shadow', 'enforce')),
    target_scope TEXT NOT NULL CHECK (char_length(target_scope) BETWEEN 1 AND 512),
    affected_resources JSONB NOT NULL DEFAULT '[]'::jsonb,
    summary TEXT NOT NULL CHECK (char_length(summary) BETWEEN 1 AND 1000),
    requested_by TEXT NOT NULL CHECK (char_length(requested_by) BETWEEN 1 AND 256),
    planned_start_utc TIMESTAMPTZ NULL,
    planned_end_utc TIMESTAMPTZ NULL,
    rollback_ref TEXT NOT NULL CHECK (char_length(rollback_ref) BETWEEN 1 AND 512),
    idempotency_key TEXT NOT NULL UNIQUE CHECK (char_length(idempotency_key) BETWEEN 1 AND 256),
    evidence_digest TEXT NOT NULL CHECK (char_length(evidence_digest) BETWEEN 1 AND 128),
    quorum_required SMALLINT NOT NULL DEFAULT 1 CHECK (quorum_required >= 0 AND quorum_required <= 16),
    quorum_approved SMALLINT NOT NULL DEFAULT 0 CHECK (quorum_approved >= 0 AND quorum_approved <= 16),
    gate_checks JSONB NOT NULL DEFAULT '[]'::jsonb,
    external_ticket_ref TEXT NULL CHECK (external_ticket_ref IS NULL OR char_length(external_ticket_ref) <= 128),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CHECK (planned_start_utc IS NULL OR planned_end_utc IS NULL OR planned_start_utc < planned_end_utc),
    CHECK (NOT (risk_tier = 'A4' AND state IN ('approved', 'implementing', 'verifying')))
);

CREATE INDEX IF NOT EXISTS idx_change_request_state_schedule
    ON change_request (state, planned_start_utc, planned_end_utc);

CREATE TABLE IF NOT EXISTS change_window (
    window_id TEXT PRIMARY KEY CHECK (char_length(window_id) BETWEEN 1 AND 128),
    window_kind TEXT NOT NULL CHECK (window_kind IN ('maintenance', 'freeze', 'blackout')),
    title TEXT NOT NULL CHECK (char_length(title) BETWEEN 1 AND 256),
    scope_pattern TEXT NOT NULL CHECK (char_length(scope_pattern) BETWEEN 1 AND 512),
    start_utc TIMESTAMPTZ NOT NULL,
    end_utc TIMESTAMPTZ NOT NULL,
    timezone TEXT NOT NULL DEFAULT 'UTC' CHECK (char_length(timezone) BETWEEN 1 AND 64),
    emergency_override_allowed BOOLEAN NOT NULL DEFAULT TRUE,
    active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CHECK (start_utc < end_utc)
);

CREATE INDEX IF NOT EXISTS idx_change_window_active_range
    ON change_window (active, window_kind, start_utc, end_utc);

CREATE TABLE IF NOT EXISTS standard_change_template (
    template_id TEXT PRIMARY KEY CHECK (char_length(template_id) BETWEEN 1 AND 128),
    title TEXT NOT NULL CHECK (char_length(title) BETWEEN 1 AND 256),
    action_type_id TEXT NOT NULL CHECK (char_length(action_type_id) BETWEEN 1 AND 160),
    max_risk_tier TEXT NOT NULL CHECK (max_risk_tier IN ('A0', 'A1', 'A2')),
    promotion_mode TEXT NOT NULL DEFAULT 'shadow' CHECK (promotion_mode IN ('shadow', 'enforce')),
    min_success_score_pct SMALLINT NOT NULL DEFAULT 90 CHECK (min_success_score_pct BETWEEN 0 AND 100),
    max_blast_radius_resources INTEGER NOT NULL DEFAULT 5 CHECK (max_blast_radius_resources >= 1),
    rollback_contract_id TEXT NOT NULL CHECK (char_length(rollback_contract_id) BETWEEN 1 AND 256),
    requires_dry_run BOOLEAN NOT NULL DEFAULT TRUE,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS change_conflict_receipt (
    conflict_id TEXT PRIMARY KEY CHECK (char_length(conflict_id) BETWEEN 1 AND 128),
    primary_change_id TEXT NOT NULL REFERENCES change_request (change_id) ON DELETE CASCADE,
    conflicting_change_id TEXT NOT NULL REFERENCES change_request (change_id) ON DELETE CASCADE,
    conflict_kind TEXT NOT NULL CHECK (conflict_kind IN ('direct_resource_collision', 'ontology_dependency_collision')),
    shared_resources JSONB NOT NULL DEFAULT '[]'::jsonb,
    hop_distance SMALLINT NOT NULL DEFAULT 0 CHECK (hop_distance BETWEEN 0 AND 3),
    blocking BOOLEAN NOT NULL DEFAULT TRUE,
    detected_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS change_verification_run (
    verification_id TEXT PRIMARY KEY CHECK (char_length(verification_id) BETWEEN 1 AND 128),
    change_id TEXT NOT NULL REFERENCES change_request (change_id) ON DELETE CASCADE,
    stage_label TEXT NOT NULL CHECK (char_length(stage_label) BETWEEN 1 AND 64),
    traffic_pct SMALLINT NOT NULL CHECK (traffic_pct BETWEEN 0 AND 100),
    slo_delta_bps INTEGER NOT NULL DEFAULT 0,
    error_rate_delta_bps INTEGER NOT NULL DEFAULT 0,
    drift_detected BOOLEAN NOT NULL DEFAULT FALSE,
    verdict TEXT NOT NULL CHECK (verdict IN ('verified_healthy', 'hold_stale_telemetry', 'rollback_required')),
    rollback_triggered BOOLEAN NOT NULL DEFAULT FALSE,
    verified_at_utc TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS change_pir_record (
    pir_id TEXT PRIMARY KEY CHECK (char_length(pir_id) BETWEEN 1 AND 128),
    change_id TEXT NOT NULL UNIQUE REFERENCES change_request (change_id) ON DELETE CASCADE,
    outcome TEXT NOT NULL CHECK (outcome IN ('verified_success', 'rolled_back', 'completed_unverified', 'degraded_review_required')),
    planned_vs_actual_summary TEXT NOT NULL,
    slo_impact_summary TEXT NOT NULL,
    rollback_executed BOOLEAN NOT NULL DEFAULT FALSE,
    evidence_digest TEXT NOT NULL CHECK (char_length(evidence_digest) BETWEEN 1 AND 128),
    lessons_learned JSONB NOT NULL DEFAULT '[]'::jsonb,
    generated_at_utc TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS unauthorized_change_finding (
    finding_id TEXT PRIMARY KEY CHECK (char_length(finding_id) BETWEEN 1 AND 128),
    resource_id TEXT NOT NULL CHECK (char_length(resource_id) BETWEEN 1 AND 512),
    actor_principal TEXT NOT NULL CHECK (char_length(actor_principal) BETWEEN 1 AND 256),
    source_feed TEXT NOT NULL CHECK (char_length(source_feed) BETWEEN 1 AND 128),
    detected_at_utc TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    matched_change_id TEXT NULL REFERENCES change_request (change_id) ON DELETE SET NULL,
    severity TEXT NOT NULL DEFAULT 'high' CHECK (severity IN ('low', 'medium', 'high', 'critical')),
    remediation_pr_ref TEXT NULL CHECK (remediation_pr_ref IS NULL OR char_length(remediation_pr_ref) <= 512)
);

CREATE TABLE IF NOT EXISTS external_itsm_change_link (
    itsm_vendor TEXT NOT NULL CHECK (itsm_vendor IN ('servicenow', 'jira_service_management')),
    external_ticket_id TEXT NOT NULL CHECK (char_length(external_ticket_id) BETWEEN 1 AND 128),
    change_id TEXT NOT NULL REFERENCES change_request (change_id) ON DELETE CASCADE,
    sync_direction TEXT NOT NULL CHECK (sync_direction IN ('fdai_to_itsm', 'itsm_to_fdai', 'bidirectional')),
    external_state TEXT NOT NULL CHECK (char_length(external_state) BETWEEN 1 AND 64),
    cab_approved BOOLEAN NOT NULL DEFAULT FALSE,
    evidence_digest TEXT NOT NULL CHECK (char_length(evidence_digest) BETWEEN 1 AND 128),
    pir_attached BOOLEAN NOT NULL DEFAULT FALSE,
    synced_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (itsm_vendor, external_ticket_id)
);
