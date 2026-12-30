// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type {
  AuditPage,
  AuditRecordContext,
  AuditSummary,
  DevelopmentBindingView,
  HilQueuePage,
  IncidentPage,
  RcaView,
} from "./types";
import {
  apiBoolean,
  apiMode,
  apiNonNegativeInteger,
  apiNullableRatio,
  apiNullableString,
  apiNumber,
  apiOptionalNullableNonNegativeInteger,
  apiOptionalNullableString,
  apiOptionalString,
  apiOptionalStringArray,
  apiPositiveInteger,
  apiRatio,
  apiRecord,
  apiString,
  contractError,
} from "./api-contract";
import { isRfc3339Timestamp } from "./time-format";

export function decodeAuditPage(value: unknown): AuditPage {
  const root = apiRecord(value, "audit page");
  if (!Array.isArray(root["items"])) throw contractError("audit page.items MUST be an array");
  const cursor = root["next_cursor"];
  if (cursor !== null && typeof cursor !== "string") {
    throw contractError("audit page.next_cursor MUST be a string or null");
  }
  return {
    items: root["items"].map((raw, index) => {
      const item = apiRecord(raw, `audit page.items[${index}]`);
      return {
        seq: apiPositiveInteger(item, "seq", "audit item"),
        event_id: apiString(item, "event_id", "audit item"),
        correlation_id: apiNullableString(item, "correlation_id", "audit item"),
        actor: apiString(item, "actor", "audit item"),
        ...(item["actor_display"] === undefined
          ? {}
          : { actor_display: apiNullableString(item, "actor_display", "audit item") }),
        action_kind: apiString(item, "action_kind", "audit item"),
        mode: apiMode(item["mode"]),
        entry: apiRecord(item["entry"], "audit item.entry") as Record<string, unknown>,
        context: item["context"] === undefined || item["context"] === null
          ? null
          : decodeAuditRecordContext(item["context"], `audit page.items[${index}].context`),
        entry_hash: apiString(item, "entry_hash", "audit item"),
        previous_hash: apiString(item, "previous_hash", "audit item"),
        recorded_at: apiString(item, "recorded_at", "audit item"),
      };
    }),
    next_cursor: cursor,
    summary: root["summary"] === undefined || root["summary"] === null
      ? null
      : decodeAuditSummary(root["summary"]),
  };
}

function decodeAuditRecordContext(value: unknown, label: string): AuditRecordContext {
  const context = apiRecord(value, label);
  const recordKind = apiString(context, "record_kind", label);
  if (!["source_observation", "action_lifecycle", "audit_record"].includes(recordKind)) {
    throw contractError(`${label}.record_kind MUST be a supported audit record kind`);
  }
  const phase = apiNullableString(context, "phase", label);
  if (phase !== null && !["intent", "dispatch", "observe", "close"].includes(phase)) {
    throw contractError(`${label}.phase MUST be a supported audit phase or null`);
  }
  return {
    record_kind: recordKind as AuditRecordContext["record_kind"],
    action_lifecycle_applicable: apiBoolean(
      context,
      "action_lifecycle_applicable",
      label,
    ),
    target: apiNullableString(context, "target", label),
    correlation_id: apiNullableString(context, "correlation_id", label),
    phase: phase as AuditRecordContext["phase"],
    stage: apiNullableString(context, "stage", label),
    outcome: apiNullableString(context, "outcome", label),
    tier: apiNullableString(context, "tier", label),
    decision: apiNullableString(context, "decision", label),
    idempotency_key: apiNullableString(context, "idempotency_key", label),
    rollback_reference: apiNullableString(context, "rollback_reference", label),
    owner_agent: apiNullableString(context, "owner_agent", label),
    domain: apiNullableString(context, "domain", label),
  };
}

function decodeAuditSummary(value: unknown): AuditSummary {
  const summary = apiRecord(value, "audit page.summary");
  const observedAt = apiString(summary, "observed_at", "audit page.summary");
  if (!isRfc3339Timestamp(observedAt)) {
    throw contractError("audit page.summary.observed_at MUST be RFC 3339");
  }
  const integrity = apiRecord(summary["integrity"], "audit page.summary.integrity");
  const status = apiString(integrity, "status", "audit page.summary.integrity");
  if (!["verified", "failed", "unavailable"].includes(status)) {
    throw contractError("audit page.summary.integrity.status MUST be supported");
  }
  const verifiedAt = apiNullableString(
    integrity,
    "verified_at",
    "audit page.summary.integrity",
  );
  if (verifiedAt !== null && !isRfc3339Timestamp(verifiedAt)) {
    throw contractError("audit page.summary.integrity.verified_at MUST be RFC 3339 or null");
  }
  return {
    observed_at: observedAt,
    matching_record_count: apiNonNegativeInteger(
      summary,
      "matching_record_count",
      "audit page.summary",
    ),
    terminal_record_count: apiNonNegativeInteger(
      summary,
      "terminal_record_count",
      "audit page.summary",
    ),
    human_review_record_count: apiNonNegativeInteger(
      summary,
      "human_review_record_count",
      "audit page.summary",
    ),
    rollback_record_count: apiNonNegativeInteger(
      summary,
      "rollback_record_count",
      "audit page.summary",
    ),
    integrity: {
      status: status as AuditSummary["integrity"]["status"],
      reason: apiNullableString(integrity, "reason", "audit page.summary.integrity"),
      verified_at: verifiedAt,
      current_record_count: apiNonNegativeInteger(
        integrity,
        "current_record_count",
        "audit page.summary.integrity",
      ),
      current_link_gap_count: apiNonNegativeInteger(
        integrity,
        "current_link_gap_count",
        "audit page.summary.integrity",
      ),
    },
    redaction_applied: apiBoolean(summary, "redaction_applied", "audit page.summary"),
  };
}

export function decodeIncidentPage(value: unknown): IncidentPage {
  const root = apiRecord(value, "incident page");
  if (!Array.isArray(root["items"])) throw contractError("incident page.items MUST be an array");
  const cursor = root["next_cursor"];
  if (cursor !== null && typeof cursor !== "string") {
    throw contractError("incident page.next_cursor MUST be a string or null");
  }
  return {
    items: root["items"].map((raw, index) => {
      const item = apiRecord(raw, `incident page.items[${index}]`);
      const involvedAgents = item["involved_agents"];
      if (
        involvedAgents !== undefined &&
        (!Array.isArray(involvedAgents) ||
          !involvedAgents.every((agent) => typeof agent === "string"))
      ) {
        throw contractError("incident item.involved_agents MUST be an array of strings");
      }
      return {
        correlation_id: apiString(item, "correlation_id", "incident item"),
        incident_id: apiNullableString(item, "incident_id", "incident item"),
        incident_number:
          apiOptionalNullableString(item, "incident_number", "incident item") ?? null,
        ticket_id: apiNullableString(item, "ticket_id", "incident item"),
        title: apiString(item, "title", "incident item"),
        title_source: apiIncidentTitleSource(item["title_source"]),
        title_presentation: decodeIncidentTitlePresentation(item["title_presentation"]),
        source: decodeIncidentSource(item["source"]),
        response_plan: decodeIncidentResponsePlan(item["response_plan"]),
        severity: apiString(item, "severity", "incident item"),
        status: apiIncidentStatus(item["status"]),
        status_source: apiStatusSource(item["status_source"]),
        lifecycle_state: apiIncidentLifecycleState(item["lifecycle_state"]),
        target_ref: apiOptionalNullableString(item, "target_ref", "incident item") ?? null,
        disposition: apiString(item, "disposition", "incident item"),
        verdict: apiString(item, "verdict", "incident item"),
        vertical: apiString(item, "vertical", "incident item"),
        opened_at: apiString(item, "opened_at", "incident item"),
        last_updated_at: apiString(item, "last_updated_at", "incident item"),
        latest_mode: apiMode(item["latest_mode"]),
        history_count: apiPositiveInteger(item, "history_count", "incident item"),
        involved_agents: involvedAgents ?? [],
      };
    }),
    next_cursor: cursor,
    metrics: decodeIncidentMetrics(root["metrics"]),
  };
}

const INCIDENT_COHORTS = [
  "agent_mitigated",
  "agent_assisted",
  "human_mitigated",
  "pending",
  "integrity_excluded",
] as const;

function decodeIncidentMetrics(value: unknown): import("./types").IncidentOutcomeMetrics {
  const metrics = apiRecord(value, "incident page.metadata.incident_metrics");
  const cohorts = apiRecord(metrics["cohorts"], "incident metrics.cohorts");
  const drilldown = apiRecord(metrics["drilldown"], "incident metrics.drilldown");
  const drilldownTruncated = apiRecord(
    metrics["drilldown_truncated"], "incident metrics.drilldown_truncated"
  );
  const decodedCohorts = Object.fromEntries(INCIDENT_COHORTS.map((cohort) => [
    cohort,
    apiNonNegativeInteger(cohorts, cohort, "incident metrics.cohorts"),
  ])) as Record<(typeof INCIDENT_COHORTS)[number], number>;
  const seen = new Set<string>();
  const decodedDrilldown: Record<(typeof INCIDENT_COHORTS)[number], readonly string[]> = {
    agent_mitigated: [],
    agent_assisted: [],
    human_mitigated: [],
    pending: [],
    integrity_excluded: [],
  };
  const decodedDrilldownTruncated = Object.fromEntries(INCIDENT_COHORTS.map((cohort) => [
    cohort,
    apiBoolean(drilldownTruncated, cohort, "incident metrics.drilldown_truncated"),
  ])) as unknown as Record<(typeof INCIDENT_COHORTS)[number], boolean>;
  for (const cohort of INCIDENT_COHORTS) {
    const refs = drilldown[cohort];
    if (!Array.isArray(refs) || refs.length > 200 || refs.some((ref) => typeof ref !== "string" || !ref.trim())) {
      throw contractError(`incident metrics.drilldown.${cohort} MUST be up to 200 non-empty strings`);
    }
    for (const ref of refs) {
      if (seen.has(ref)) throw contractError("incident metrics drill-down refs MUST be unique across cohorts");
      seen.add(ref);
    }
    decodedDrilldown[cohort] = refs;
  }
  const denominator = apiNonNegativeInteger(metrics, "denominator", "incident metrics");
  if (Object.values(decodedCohorts).reduce((sum, count) => sum + count, 0) !== denominator) {
    throw contractError("incident metrics cohort counts MUST equal denominator");
  }
  for (const cohort of INCIDENT_COHORTS) {
    if (decodedDrilldown[cohort].length > decodedCohorts[cohort]) {
      throw contractError(`incident metrics.drilldown.${cohort} MUST NOT exceed its cohort count`);
    }
    if (!decodedDrilldownTruncated[cohort] && decodedDrilldown[cohort].length !== decodedCohorts[cohort]) {
      throw contractError(`incident metrics.drilldown.${cohort} MUST be complete unless truncated`);
    }
  }
  const windowFrom = apiNullableString(metrics, "window_from", "incident metrics");
  const windowTo = apiNullableString(metrics, "window_to", "incident metrics");
  if ((windowFrom !== null && !isRfc3339Timestamp(windowFrom)) ||
      (windowTo !== null && !isRfc3339Timestamp(windowTo))) {
    throw contractError("incident metrics window bounds MUST be RFC 3339 timestamps or null");
  }
  const terminalRule = apiString(metrics, "terminal_rule", "incident metrics");
  if (terminalRule !== "resolved_and_independently_verified") {
    throw contractError("incident metrics.terminal_rule MUST require independent verification");
  }
  const medianTtm = metrics["median_time_to_mitigate_seconds"] === null
    ? null
    : apiNumber(metrics, "median_time_to_mitigate_seconds", "incident metrics");
  if (medianTtm !== null && medianTtm < 0) {
    throw contractError("incident metrics.median_time_to_mitigate_seconds MUST be non-negative");
  }
  const matchedTotal = metrics["matched_total"] === null
    ? null
    : apiNonNegativeInteger(metrics, "matched_total", "incident metrics");
  if (matchedTotal !== null && matchedTotal < denominator) {
    throw contractError("incident metrics.matched_total MUST NOT be below the measured denominator");
  }
  return {
    source: apiString(metrics, "source", "incident metrics"),
    snapshot_seq: apiNonNegativeInteger(metrics, "snapshot_seq", "incident metrics"),
    denominator,
    matched_total: matchedTotal,
    truncated: apiBoolean(metrics, "truncated", "incident metrics"),
    window_from: windowFrom,
    window_to: windowTo,
    cohorts: decodedCohorts,
    drilldown: decodedDrilldown,
    drilldown_truncated: decodedDrilldownTruncated,
    median_time_to_mitigate_seconds: medianTtm,
    time_to_mitigate_sample_size: apiNonNegativeInteger(
      metrics, "time_to_mitigate_sample_size", "incident metrics"
    ),
    terminal_rule: terminalRule,
  };
}

export function decodeRcaView(value: unknown): RcaView {
  const root = apiRecord(value, "RCA view");
  if (!Array.isArray(root["hypotheses"])) {
    throw contractError("RCA view.hypotheses MUST be an array");
  }
  const response = root["response"];
  const correlationId = apiString(root, "correlation_id", "RCA view");
  if (correlationId.trim().length === 0) throw contractError("RCA view.correlation_id MUST NOT be empty");
  const hypotheses = root["hypotheses"].map((raw, index) => {
      const item = apiRecord(raw, `RCA view.hypotheses[${index}]`);
      const citations = item["citations"];
      if (!Array.isArray(citations)) {
        throw contractError(`RCA view.hypotheses[${index}].citations MUST be an array`);
      }
      const recordedAt = apiString(item, "recorded_at", "RCA hypothesis");
      if (!isRfc3339Timestamp(recordedAt)) {
        throw contractError("RCA hypothesis.recorded_at MUST be an RFC 3339 timestamp");
      }
      return {
        seq: apiPositiveInteger(item, "seq", "RCA hypothesis"),
        tier: apiRcaTier(item["tier"]),
        outcome: apiRcaOutcome(item["outcome"]),
        grounded: apiBoolean(item, "grounded", "RCA hypothesis"),
        cause_domain: apiRcaCauseDomain(item["cause_domain"]),
        cause: apiNullableString(item, "cause", "RCA hypothesis"),
        confidence: apiNullableRatio(item, "confidence", "RCA hypothesis"),
        reason: apiNullableString(item, "reason", "RCA hypothesis"),
        citations: citations.map((rawCitation, citationIndex) => {
          const citation = apiRecord(rawCitation, `RCA hypothesis.citations[${citationIndex}]`);
          return {
            kind: apiString(citation, "kind", "RCA citation"),
            ref: apiString(citation, "ref", "RCA citation"),
          };
        }),
        remediation_ref: apiNullableString(item, "remediation_ref", "RCA hypothesis"),
        causal_chain: decodeRcaCausalChain(item["causal_chain"]),
        mode: apiMode(item["mode"]),
        recorded_at: recordedAt,
      };
    });
  const sequence = hypotheses.map((hypothesis) => hypothesis.seq);
  if (new Set(sequence).size !== sequence.length || sequence.some((seq, index) => index > 0 && seq >= sequence[index - 1]!)) {
    throw contractError("RCA hypotheses MUST have unique descending seq values");
  }
  const decodedResponse = response === null
    ? null
    : (() => {
        const item = apiRecord(response, "RCA view.response");
        const recordedAt = apiNullableString(item, "recorded_at", "RCA response");
        if (recordedAt !== null && !isRfc3339Timestamp(recordedAt)) {
          throw contractError("RCA response.recorded_at MUST be an RFC 3339 timestamp or null");
        }
        return {
          hypothesis_seq: apiPositiveInteger(item, "hypothesis_seq", "RCA response"),
          source_seq: apiPositiveInteger(item, "source_seq", "RCA response"),
          verdict: apiString(item, "verdict", "RCA response"),
          decision: apiNullableString(item, "decision", "RCA response"),
          action_kind: apiNullableString(item, "action_kind", "RCA response"),
          action_type_id: apiNullableString(item, "action_type_id", "RCA response"),
          mode: item["mode"] === null ? null : apiMode(item["mode"]),
          rollback_reference: apiNullableString(item, "rollback_reference", "RCA response"),
          recorded_at: recordedAt,
        };
      })();
  return {
    correlation_id: correlationId,
    incident_id: apiNullableString(root, "incident_id", "RCA view"),
    hypotheses,
    response:
      decodedResponse,
  };
}

function apiRcaCauseDomain(value: unknown): RcaView["hypotheses"][number]["cause_domain"] {
  if (value === undefined) return "unknown";
  if (
    value === "infrastructure"
    || value === "application"
    || value === "shared_dependency"
    || value === "external_provider"
    || value === "mixed"
    || value === "unknown"
  ) return value;
  throw contractError("RCA hypothesis.cause_domain MUST be a supported cause domain");
}

function decodeRcaCausalChain(value: unknown): RcaView["hypotheses"][number]["causal_chain"] {
  if (value === null || value === undefined) return null;
  const chain = apiRecord(value, "RCA causal chain");
  if (!Array.isArray(chain["hops"]) || chain["hops"].length === 0) {
    throw contractError("RCA causal chain.hops MUST be a non-empty array");
  }
  return {
    root_event_id: apiString(chain, "root_event_id", "RCA causal chain"),
    failure_event_id: apiString(chain, "failure_event_id", "RCA causal chain"),
    confidence: apiRatio(chain, "confidence", "RCA causal chain"),
    ambiguity: apiPositiveInteger(chain, "ambiguity", "RCA causal chain"),
    hops: chain["hops"].map((raw, index) => {
      const hop = apiRecord(raw, `RCA causal chain.hops[${index}]`);
      const leadSeconds = apiNumber(hop, "lead_seconds", "RCA causal hop");
      if (leadSeconds < 0) throw contractError("RCA causal hop.lead_seconds MUST be non-negative");
      return {
        cause_event_id: apiString(hop, "cause_event_id", "RCA causal hop"),
        effect_event_id: apiString(hop, "effect_event_id", "RCA causal hop"),
        cause_resource_ref: apiString(hop, "cause_resource_ref", "RCA causal hop"),
        effect_resource_ref: apiString(hop, "effect_resource_ref", "RCA causal hop"),
        lead_seconds: leadSeconds,
        relationship: apiString(hop, "relationship", "RCA causal hop"),
        confidence: apiRatio(hop, "confidence", "RCA causal hop"),
      };
    }),
  };
}

const DEVELOPMENT_DIGEST = /^sha256:[a-f0-9]{64}$/;

function decodeDevelopmentBinding(value: unknown): DevelopmentBindingView | null {
  if (value === undefined || value === null) return null;
  const binding = apiRecord(value, "HIL queue item.development_binding");
  const fields = ["binding_digest", "target_revision", "dry_run_digest", "scope_digest"] as const;
  for (const field of fields) {
    const digest = binding[field];
    if (typeof digest !== "string" || !DEVELOPMENT_DIGEST.test(digest)) {
      throw contractError(`HIL queue item.development_binding.${field} MUST be a sha256 digest`);
    }
  }
  return {
    binding_digest: binding["binding_digest"] as string,
    target_revision: binding["target_revision"] as string,
    dry_run_digest: binding["dry_run_digest"] as string,
    scope_digest: binding["scope_digest"] as string,
  };
}

export function decodeHilQueuePage(value: unknown): HilQueuePage {
  const root = apiRecord(value, "HIL queue page");
  if (!Array.isArray(root["items"])) throw contractError("HIL queue page.items MUST be an array");
  const items = root["items"].map((raw, index) => {
      const item = apiRecord(raw, `HIL queue page.items[${index}]`);
      const requestedAt = apiString(item, "requested_at", "HIL queue item");
      const mode = apiOptionalString(item, "mode", "HIL queue item");
      const ttlExpiresAt = apiOptionalNullableString(item, "ttl_expires_at", "HIL queue item");
      const decisionRequestable = item["decision_requestable"] === undefined
        ? false
        : apiBoolean(
          item,
          "decision_requestable",
          "HIL queue item",
        );
      const decisionUnavailableReason = apiOptionalNullableString(
        item,
        "decision_unavailable_reason",
        "HIL queue item",
      ) ?? (decisionRequestable ? null : "legacy_context_incomplete");
      if (!isRfc3339Timestamp(requestedAt)) {
        throw contractError("HIL queue item.requested_at MUST be an RFC 3339 timestamp");
      }
      if (ttlExpiresAt !== null && !isRfc3339Timestamp(ttlExpiresAt)) {
        throw contractError("HIL queue item.ttl_expires_at MUST be an RFC 3339 timestamp or null");
      }
      if (mode !== "" && mode !== "shadow" && mode !== "enforce") {
        throw contractError("HIL queue item.mode MUST be shadow, enforce, or omitted");
      }
      if (
        (decisionRequestable && (ttlExpiresAt === null || decisionUnavailableReason !== null))
        || (!decisionRequestable && decisionUnavailableReason === null)
      ) {
        throw contractError(
          "HIL queue item decision availability is internally inconsistent",
        );
      }
      return {
        idempotency_key: apiString(item, "idempotency_key", "HIL queue item"),
        event_id: apiString(item, "event_id", "HIL queue item"),
        action_kind: apiString(item, "action_kind", "HIL queue item"),
        reason: apiString(item, "reason", "HIL queue item"),
        requested_at: requestedAt,
        correlation_id: apiNullableString(item, "correlation_id", "HIL queue item"),
        incident_available: item["incident_available"] === undefined
          ? false
          : apiBoolean(item, "incident_available", "HIL queue item"),
        approval_id: apiOptionalString(item, "approval_id", "HIL queue item"),
        action_id: apiOptionalString(item, "action_id", "HIL queue item"),
        target_resource_ref: apiOptionalString(item, "target_resource_ref", "HIL queue item"),
        mode,
        stop_condition: apiOptionalString(item, "stop_condition", "HIL queue item"),
        rollback_kind: apiOptionalString(item, "rollback_kind", "HIL queue item"),
        rollback_reference: apiOptionalNullableString(item, "rollback_reference", "HIL queue item"),
        blast_radius_scope: apiOptionalString(item, "blast_radius_scope", "HIL queue item"),
        blast_radius_count: apiOptionalNullableNonNegativeInteger(item, "blast_radius_count", "HIL queue item"),
        blast_radius_rate_per_minute: apiOptionalNullableNonNegativeInteger(item, "blast_radius_rate_per_minute", "HIL queue item"),
        blast_radius_summary: apiOptionalString(item, "blast_radius_summary", "HIL queue item"),
        reasons: apiOptionalStringArray(item, "reasons", "HIL queue item"),
        citing_rule_ids: apiOptionalStringArray(item, "citing_rule_ids", "HIL queue item"),
        ttl_expires_at: ttlExpiresAt,
        decision_requestable: decisionRequestable,
        decision_unavailable_reason: decisionUnavailableReason,
        development_owner_only: item["development_owner_only"] === undefined
          ? false
          : apiBoolean(item, "development_owner_only", "HIL queue item"),
        development_self_approval_available:
          item["development_self_approval_available"] === undefined
            ? false
            : apiBoolean(item, "development_self_approval_available", "HIL queue item"),
        development_binding: decodeDevelopmentBinding(item["development_binding"]),
      };
    });
  const total = apiNonNegativeInteger(root, "total", "HIL queue page");
  const detailLevel = apiHilDetailLevel(root["detail_level"]);
  if (total < items.length) {
    throw contractError("HIL queue page.total MUST be at least the number of returned items");
  }
  if (detailLevel === "count_only" && items.length > 0) {
    throw contractError("count-only HIL queue pages MUST NOT include item details");
  }
  const keys = items.map((item) => item.idempotency_key);
  if (new Set(keys).size !== keys.length) {
    throw contractError("HIL queue page.items MUST have unique idempotency keys");
  }
  return {
    items,
    total,
    detail_level: detailLevel,
  };
}

function apiIncidentStatus(value: unknown): "open" | "in_progress" | "resolved" {
  if (value === "open" || value === "in_progress" || value === "resolved") return value;
  throw contractError("incident item.status MUST be open, in_progress, or resolved");
}

function apiStatusSource(value: unknown): "incident_lifecycle" | "audit_projection" {
  if (value === "incident_lifecycle" || value === "audit_projection") return value;
  throw contractError("incident item.status_source MUST name a supported projection source");
}

function apiIncidentLifecycleState(
  value: unknown,
): "open" | "triaging" | "mitigated" | "resolved" | "closed" | null {
  if (value === null) return null;
  if (
    value === "open" || value === "triaging" || value === "mitigated" ||
    value === "resolved" || value === "closed"
  ) return value;
  throw contractError("incident item.lifecycle_state MUST name a canonical state or null");
}

function apiIncidentTitleSource(value: unknown): import("./types").IncidentTitleSource {
  if (
    value === "recorded_title" ||
    value === "recorded_summary" ||
    value === "rule_id" ||
    value === "correlation_subject" ||
    value === "recorded_subject" ||
    value === "identifier_fallback"
  ) return value;
  throw contractError("incident item.title_source MUST be a supported title source");
}

function decodeIncidentTitlePresentation(
  value: unknown,
): import("./types").IncidentTitlePresentation | null {
  if (value === undefined || value === null) return null;
  const presentation = apiRecord(value, "incident item.title_presentation");
  const kind = presentation["kind"];
  if (
    kind !== "rule_attention"
    && kind !== "signal_on_subject"
    && kind !== "signal"
    && kind !== "resource_attention"
    && kind !== "subject_reason"
    && kind !== "reason"
  ) {
    throw contractError("incident item.title_presentation.kind MUST be supported");
  }
  const subjectKind = presentation["subject_kind"];
  if (
    subjectKind !== null
    && subjectKind !== "cloud_resource"
    && subjectKind !== "integration_resource"
    && subjectKind !== "kubernetes_pod"
    && subjectKind !== "kubernetes_resource"
    && subjectKind !== "kubernetes_workload"
    && subjectKind !== "trace_target"
    && subjectKind !== "resource"
  ) {
    throw contractError("incident item.title_presentation.subject_kind MUST be supported or null");
  }
  return {
    kind,
    subject: apiIncidentTitlePresentationString(presentation, "subject", 72),
    subject_kind: subjectKind,
    signal: apiIncidentTitlePresentationString(presentation, "signal", 72),
    signal_label: apiIncidentTitlePresentationString(presentation, "signal_label", 72),
    reason: apiIncidentTitlePresentationString(presentation, "reason", 72),
    reason_label: apiIncidentTitlePresentationString(presentation, "reason_label", 72),
    technical_ref: apiIncidentTitlePresentationString(presentation, "technical_ref", 160),
  };
}

function apiIncidentTitlePresentationString(
  presentation: Readonly<Record<string, unknown>>,
  key: string,
  maxLength: number,
): string | null {
  const value = apiNullableString(presentation, key, "incident item.title_presentation");
  if (value !== null && value.length > maxLength) {
    throw contractError(
      `incident item.title_presentation.${key} MUST be ${maxLength} characters or fewer`,
    );
  }
  return value;
}

function decodeIncidentSource(value: unknown): import("./types").IncidentSourceContext | null {
  if (value === null) return null;
  const source = apiRecord(value, "incident item.source");
  const firedAt = apiNullableString(source, "fired_at", "incident item.source");
  if (firedAt !== null && !isRfc3339Timestamp(firedAt)) {
    throw contractError("incident item.source.fired_at MUST be an RFC 3339 timestamp or null");
  }
  const url = apiNullableString(source, "url", "incident item.source");
  if (url !== null) {
    try {
      if (new URL(url).protocol !== "https:") throw new Error("unsupported protocol");
    } catch {
      throw contractError("incident item.source.url MUST be an absolute HTTPS URL or null");
    }
  }
  return {
    platform: apiNullableString(source, "platform", "incident item.source"),
    incident_id: apiNullableString(source, "incident_id", "incident item.source"),
    status: apiNullableString(source, "status", "incident item.source"),
    fired_at: firedAt,
    description: apiNullableString(source, "description", "incident item.source"),
    url,
  };
}

function decodeIncidentResponsePlan(value: unknown): import("./types").IncidentResponsePlan | null {
  if (value === null) return null;
  const plan = apiRecord(value, "incident item.response_plan");
  const enabled = plan["enabled"];
  if (enabled !== null && typeof enabled !== "boolean") {
    throw contractError("incident item.response_plan.enabled MUST be a boolean or null");
  }
  return {
    id: apiNullableString(plan, "id", "incident item.response_plan"),
    revision: apiNullableString(plan, "revision", "incident item.response_plan"),
    enabled,
    historical_match_count: apiOptionalNullableNonNegativeInteger(
      plan, "historical_match_count", "incident item.response_plan"
    ),
    reinvestigation_cooldown_seconds: apiOptionalNullableNonNegativeInteger(
      plan, "reinvestigation_cooldown_seconds", "incident item.response_plan"
    ),
    deduplication_key: apiNullableString(plan, "deduplication_key", "incident item.response_plan"),
  };
}

function apiRcaTier(value: unknown): "t0" | "t1" | "t2" | "unknown" {
  if (value === "t0" || value === "t1" || value === "t2" || value === "unknown") return value;
  throw contractError("RCA hypothesis.tier MUST be t0, t1, t2, or unknown");
}

function apiRcaOutcome(value: unknown): "grounded" | "abstained" | "unknown" {
  if (value === "grounded" || value === "abstained" || value === "unknown") return value;
  throw contractError("RCA hypothesis.outcome MUST be grounded, abstained, or unknown");
}

function apiHilDetailLevel(value: unknown): "full" | "count_only" {
  if (value === undefined || value === "full") return "full";
  if (value === "count_only") return "count_only";
  throw contractError("HIL queue page.detail_level MUST be full or count_only");
}
