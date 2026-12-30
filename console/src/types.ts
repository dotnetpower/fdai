// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * Payload shapes returned by the Operator API. Mirrored from
 * `services/core-control-plane/src/fdai/delivery/operator_api/read_model.py`. Keep in sync by hand
 * - the surface is intentionally small (three routes).
 */

export type AuditRecordKind = "source_observation" | "action_lifecycle" | "audit_record";
export type AuditRecordedPhase = "intent" | "dispatch" | "observe" | "close";

export interface AuditRecordContext {
  readonly record_kind: AuditRecordKind;
  readonly action_lifecycle_applicable: boolean;
  readonly target: string | null;
  readonly correlation_id: string | null;
  readonly phase: AuditRecordedPhase | null;
  readonly stage: string | null;
  readonly outcome: string | null;
  readonly tier: string | null;
  readonly decision: string | null;
  readonly idempotency_key: string | null;
  readonly rollback_reference: string | null;
  readonly owner_agent: string | null;
  readonly domain: string | null;
}

export interface AuditSummary {
  readonly observed_at: string;
  readonly matching_record_count: number;
  readonly terminal_record_count: number;
  readonly human_review_record_count: number;
  readonly rollback_record_count: number;
  readonly integrity: {
    readonly status: "verified" | "failed" | "unavailable";
    readonly reason: string | null;
    readonly verified_at: string | null;
    readonly current_record_count: number;
    readonly current_link_gap_count: number;
  };
  readonly redaction_applied: boolean;
}

export interface AuditItem {
  readonly seq: number;
  readonly event_id: string;
  readonly correlation_id: string | null;
  readonly actor: string;
  /** Read-time directory label for a human subject id; never stored in the ledger. */
  readonly actor_display?: string | null;
  readonly action_kind: string;
  readonly mode: "shadow" | "enforce";
  readonly entry: Record<string, unknown>;
  readonly context?: AuditRecordContext | null;
  readonly entry_hash: string;
  readonly previous_hash: string;
  readonly recorded_at: string;
}

export interface AuditPage {
  readonly items: readonly AuditItem[];
  readonly next_cursor: string | null;
  readonly summary?: AuditSummary | null;
}

export type IncidentStatus = "open" | "in_progress" | "resolved";
export type IncidentStatusFilter = "active" | "resolved" | "all";
export type IncidentTitleSource =
  | "recorded_title"
  | "recorded_summary"
  | "rule_id"
  | "correlation_subject"
  | "recorded_subject"
  | "identifier_fallback";

export type IncidentTitlePresentationKind =
  | "rule_attention"
  | "signal_on_subject"
  | "signal"
  | "resource_attention"
  | "subject_reason"
  | "reason";

export type IncidentTitleSubjectKind =
  | "cloud_resource"
  | "integration_resource"
  | "kubernetes_pod"
  | "kubernetes_resource"
  | "kubernetes_workload"
  | "trace_target"
  | "resource";

export interface IncidentTitlePresentation {
  readonly kind: IncidentTitlePresentationKind;
  readonly subject: string | null;
  readonly subject_kind: IncidentTitleSubjectKind | null;
  readonly signal: string | null;
  readonly signal_label: string | null;
  readonly reason: string | null;
  readonly reason_label: string | null;
  readonly technical_ref: string | null;
}

export interface IncidentSourceContext {
  readonly platform: string | null;
  readonly incident_id: string | null;
  readonly status: string | null;
  readonly fired_at: string | null;
  readonly description: string | null;
  readonly url: string | null;
}

export interface IncidentResponsePlan {
  readonly id: string | null;
  readonly revision: string | null;
  readonly enabled: boolean | null;
  readonly historical_match_count: number | null;
  readonly reinvestigation_cooldown_seconds: number | null;
  readonly deduplication_key: string | null;
}

export type IncidentOutcomeCohort =
  | "agent_mitigated"
  | "agent_assisted"
  | "human_mitigated"
  | "pending"
  | "integrity_excluded";

export interface IncidentOutcomeMetrics {
  readonly source: string;
  readonly snapshot_seq: number;
  readonly denominator: number;
  readonly matched_total: number | null;
  readonly truncated: boolean;
  readonly window_from: string | null;
  readonly window_to: string | null;
  readonly cohorts: Readonly<Record<IncidentOutcomeCohort, number>>;
  readonly drilldown: Readonly<Record<IncidentOutcomeCohort, readonly string[]>>;
  readonly drilldown_truncated: Readonly<Record<IncidentOutcomeCohort, boolean>>;
  readonly median_time_to_mitigate_seconds: number | null;
  readonly time_to_mitigate_sample_size: number;
  readonly terminal_rule: "resolved_and_independently_verified";
}

export interface IncidentSummary {
  readonly correlation_id: string;
  readonly incident_id: string | null;
  readonly incident_number: string | null;
  readonly ticket_id: string | null;
  readonly title: string;
  readonly title_source: IncidentTitleSource;
  readonly title_presentation?: IncidentTitlePresentation | null;
  readonly source: IncidentSourceContext | null;
  readonly response_plan: IncidentResponsePlan | null;
  readonly severity: string;
  readonly status: IncidentStatus;
  readonly status_source: "incident_lifecycle" | "audit_projection";
  readonly lifecycle_state: "open" | "triaging" | "mitigated" | "resolved" | "closed" | null;
  readonly target_ref: string | null;
  readonly disposition: string;
  readonly verdict: string;
  readonly vertical: string;
  readonly opened_at: string;
  readonly last_updated_at: string;
  readonly latest_mode: "shadow" | "enforce";
  readonly history_count: number;
  readonly involved_agents: readonly string[];
}

export interface IncidentPage {
  readonly items: readonly IncidentSummary[];
  readonly next_cursor: string | null;
  readonly metrics: IncidentOutcomeMetrics;
}

export type RcaTier = "t0" | "t1" | "t2" | "unknown";
export type RcaOutcome = "grounded" | "abstained" | "unknown";
export type RcaCauseDomain =
  | "infrastructure"
  | "application"
  | "shared_dependency"
  | "external_provider"
  | "mixed"
  | "unknown";

export interface RcaCitation {
  readonly kind: string;
  readonly ref: string;
}

export interface RcaCausalHop {
  readonly cause_event_id: string;
  readonly effect_event_id: string;
  readonly cause_resource_ref: string;
  readonly effect_resource_ref: string;
  readonly lead_seconds: number;
  readonly relationship: string;
  readonly confidence: number;
}

export interface RcaCausalChain {
  readonly root_event_id: string;
  readonly failure_event_id: string;
  readonly confidence: number;
  readonly ambiguity: number;
  readonly hops: readonly RcaCausalHop[];
}

export interface RcaHypothesis {
  readonly seq: number;
  readonly tier: RcaTier;
  readonly outcome: RcaOutcome;
  readonly grounded: boolean;
  readonly cause_domain: RcaCauseDomain;
  readonly cause: string | null;
  readonly confidence: number | null;
  readonly reason: string | null;
  readonly citations: readonly RcaCitation[];
  readonly remediation_ref: string | null;
  readonly causal_chain: RcaCausalChain | null;
  readonly mode: "shadow" | "enforce";
  readonly recorded_at: string;
}

export interface RcaResponsePlan {
  readonly hypothesis_seq: number;
  readonly source_seq: number;
  readonly verdict: string;
  readonly decision: string | null;
  readonly action_kind: string | null;
  readonly action_type_id: string | null;
  readonly mode: "shadow" | "enforce" | null;
  readonly rollback_reference: string | null;
  readonly recorded_at: string | null;
}

export interface RcaView {
  readonly correlation_id: string;
  readonly incident_id: string | null;
  readonly hypotheses: readonly RcaHypothesis[];
  readonly response: RcaResponsePlan | null;
}

export type ScopeAxisName = "monitoring" | "action";
export type ScopeEntryState = "included" | "excluded";
export type ScopeEntryLevel = "subscription" | "resource_group";

export interface ScopeEntry {
  readonly address: string;
  readonly level: ScopeEntryLevel;
  readonly subscription: string;
  readonly resource_group: string | null;
  readonly state: ScopeEntryState;
}

export interface ScopeAxis {
  readonly axis: ScopeAxisName;
  readonly entries: readonly ScopeEntry[];
}

export interface ExecutorBoundary {
  readonly resource_groups: readonly string[];
  readonly note: string | null;
}

export interface EffectiveScope {
  readonly monitoring: ScopeAxis;
  readonly action: ScopeAxis;
  readonly executor_boundary: ExecutorBoundary;
}

export interface AuditSample {
  readonly from_seq: number | null;
  readonly through_seq: number | null;
  readonly row_count: number;
  readonly limit: number;
}

export interface DashboardKpi {
  readonly event_count: number;
  readonly shadow_share: number;
  readonly enforce_share: number;
  readonly hil_pending: number;
  readonly by_action_kind: Record<string, number>;
  readonly by_outcome: Record<string, number>;
  readonly by_tier: Record<string, number>;
  readonly last_recorded_at: string | null;
  readonly audit_sample: AuditSample | null;
  readonly routing_sample?: AuditSample & {
    readonly action_kind: "measurement.control_loop.v1";
    readonly window_days: number;
  };
}

/**
 * Cost-vertical summary served by the FinOps read panel
 * (`GET /finops`, `ExampleFinOpsPanel` in `operator_api/panels.py`). It is a
 * fork/opt-in panel: production or a fork that has not registered it
 * returns 404, so the Overview treats a missing payload as "cost axis
 * unavailable" rather than an error.
 */
export interface FinOpsPayload {
  readonly vertical: string;
  readonly total_actions: number;
  readonly by_kind: Record<string, number>;
  readonly estimated_monthly_savings: number;
  readonly sampled_events: number;
}

/** One success metric measured against the reference-agent baseline.
 * Null values mean the source has not observed the measurement.
 * `direction` says which way is better, so the console can render the
 * improvement factor correctly (higher-is-better vs lower-is-better). */
export interface MetricVsBaseline {
  readonly value: number | null;
  readonly baseline: number | null;
  readonly direction: "higher" | "lower";
}

/** One guard metric with its veto threshold (goals-and-metrics guards). */
export interface GuardMetric {
  readonly key: string;
  readonly value: number;
  readonly baseline: number;
  readonly threshold: number;
  readonly ok: boolean;
}

/** Per-vertical activity split (Resilience / Change Safety / Cost). */
export interface VerticalSummary {
  readonly key: string;
  readonly events: number;
  readonly auto_resolved: number;
  readonly open_risks: number;
  readonly monthly_savings: number;
}

export interface AttributionSummary {
  readonly attributed_events: number;
  readonly unattributed_events: number;
  readonly coverage: number | null;
}

export interface OutcomeFinalizationSummary {
  readonly finalized_events: number;
  readonly pending_events: number;
  readonly adverse_events: number;
}

/**
 * Autonomy measurement summary (`GET /kpi/autonomy`,
 * `AutonomyMeasurementPanel`). The goals-and-metrics surface: success
 * metrics vs baseline, guard metrics, per-vertical split, tier mix vs
 * band, and an auto-resolution trend. `synthetic` is true in the dev
 * harness (no real measurement pipeline); opt-in like finops (404 => the
 * Overview falls back to the audit-only summary).
 */
export interface AutonomyPayload {
  readonly rules_evidence?: "measured" | "unavailable";
  readonly comparison?: import("./dashboard-comparison").DashboardComparison | null;
  readonly synthetic: boolean;
  readonly window_days: number;
  readonly sample_size: number;
  readonly confidence: number | null;
  readonly source: {
    readonly name: string;
    readonly kind: "audit" | "measurement" | "synthetic";
    readonly as_of: string | null;
  };
  readonly rules: {
    readonly active: number;
    readonly candidates_30d: number;
    readonly promoted_30d: number;
  };
  readonly success: {
    readonly auto_resolution_rate: MetricVsBaseline;
    readonly human_touchpoints_per_100: MetricVsBaseline;
    readonly mttr_seconds: MetricVsBaseline;
    readonly change_lead_time_seconds: MetricVsBaseline;
    readonly cost_per_resolved_event_usd: MetricVsBaseline;
  };
  readonly metric_samples: {
    readonly auto_resolution_rate: number;
    readonly human_touchpoints_per_100: number;
    readonly mttr_seconds: number;
    readonly change_lead_time_seconds: number;
    readonly cost_per_resolved_event_usd: number;
  };
  readonly measurement_gaps: readonly string[];
  /** Observation provenance; unknown synthetic markers are never verified evidence. */
  readonly provenance?: {
    readonly qualification: "observation";
    readonly synthetic_marker: {
      readonly declared_non_synthetic: number;
      readonly unknown: number;
    };
  };
  readonly leading: {
    readonly mixed_model_disagreement_rate: MetricVsBaseline;
    readonly verifier_failure_rate: MetricVsBaseline;
    readonly shadow_divergence_rate: MetricVsBaseline;
  };
  readonly guards: readonly GuardMetric[];
  readonly finalization: OutcomeFinalizationSummary;
  readonly attribution: AttributionSummary;
  readonly verticals: readonly VerticalSummary[];
  readonly tier: {
    readonly mix: Record<string, number>;
    readonly counts?: Record<string, number>;
    readonly bands: Record<string, readonly [number, number]>;
  };
  readonly trend: Record<string, readonly number[]>;
}

export interface HilQueueItem {
  readonly idempotency_key: string;
  readonly event_id: string;
  readonly action_kind: string;
  readonly reason: string;
  readonly requested_at: string;
  readonly correlation_id: string | null;
  readonly incident_available: boolean;
  readonly approval_id: string;
  readonly action_id: string;
  readonly target_resource_ref: string;
  readonly mode: string;
  readonly stop_condition: string;
  readonly rollback_kind: string;
  readonly rollback_reference: string | null;
  readonly blast_radius_scope: string;
  readonly blast_radius_count: number | null;
  readonly blast_radius_rate_per_minute: number | null;
  readonly blast_radius_summary: string;
  readonly reasons: readonly string[];
  readonly citing_rule_ids: readonly string[];
  readonly ttl_expires_at: string | null;
  readonly decision_requestable: boolean;
  readonly decision_unavailable_reason: string | null;
  /** Whether only the Core-selected development Owner may approve; anyone authorized may reject. */
  readonly development_owner_only: boolean;
  /** Whether the caller is the Core-selected Owner who may self-approve after a fresh sign-in. */
  readonly development_self_approval_available: boolean;
  /** Exact bound facts the development Owner confirms; absent for every other caller. */
  readonly development_binding: DevelopmentBindingView | null;
}

export interface DevelopmentBindingView {
  readonly binding_digest: string;
  readonly target_revision: string;
  readonly dry_run_digest: string;
  readonly scope_digest: string;
}

export interface HilQueuePage {
  readonly items: readonly HilQueueItem[];
  readonly total: number;
  readonly detail_level: "full" | "count_only";
}

export interface ApiError {
  readonly error: {
    readonly status: number;
    readonly message: string;
    readonly reason?: unknown;
  };
}
