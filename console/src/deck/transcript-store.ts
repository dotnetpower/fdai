// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { parseTestContextDraft } from "./test-context";
/**
 * Transcript persistence for the command deck.
 *
 * The deck keeps a short conversation in memory. To survive an accidental
 * reload or browser restart, completed turns are mirrored into browser-local
 * storage under a principal-scoped conversation key. PostgreSQL remains the
 * memory of record. This module is the pure serialise/parse core so it is
 * unit-tested without a DOM; the component supplies the storage object.
 *
 * Only completed turns are persisted (a mid-stream turn is skipped), the buffer
 * is capped, and parsing is defensive: any malformed payload yields an empty
 * transcript rather than throwing into the render path.
 */

import { parseAdaptiveAnswer, type AdaptiveAnswer } from "./adaptive-answer";
import { semanticUnavailable } from "./backend-unavailable";
import {
  parseAnswerPlan,
  parseAnswerPlanning,
  parseConversationDocumentArtifact,
  parseGroundedCodeArtifacts,
  parseIncidentCandidates,
  parseModelTrace,
  parsePantheonPromptProfiles,
  parseTurnTiming,
  type AnswerPlanMetadata,
  type AnswerPlanningMetadata,
  type AnswerVerification,
  type DelegationMetadata,
  type ConversationDocumentArtifact,
  type EvidenceBranch,
  type GroundedCodeArtifact,
  type InvestigationActivity,
  type IncidentCandidate,
  type ModelTrace,
  type ModelUsage,
  type PresentationArtifact,
  type TurnTiming,
  type TrajectoryDetail,
  type ResourceContext,
  type SemanticProjectionReceipt,
} from "./backend";
import {
  parseAnswerVerification,
  parseConversationAssessmentId,
  parseDelegation,
  parseModelUsage,
  parseResourceContext,
  parseSemanticProjectionReceipt,
} from "./backend-normalizers";
import { parseTrajectoryDetail } from "./trajectory-detail";
import { parseWorkProgressShape } from "./work-progress-contract";
import { parseIntentGraph, parseIntentGraphEvidence } from "./intent-graph";
import {
  parsePersistedPresentationArtifact,
  parsePresentationArtifact,
  presentationArtifactToWire,
} from "./presentation-artifact";
import { parseTurnAttachments, type TurnAttachment } from "./turn-attachments";
import { normalizeIncidentBinding } from "./conversation-sessions";
import type { IncidentConversationBinding } from "./open-deck";

export const TRANSCRIPT_KEY = "fdai.deck.transcript.v1";
export const MAX_TRANSCRIPT_JSON_CHARS = 4 * 1024 * 1024;
export const MAX_TRANSCRIPT_TURNS = 40;

const MAX_TURN_TEXT_CHARS = 256 * 1024;
const MAX_TURN_ID_CHARS = 256;
const MAX_TURN_SOURCE_CHARS = 1024;
const MAX_TURN_TIME_CHARS = 64;
const MAX_TURN_RECORDED_AT_CHARS = 64;
const MAX_AGENT_NAME_CHARS = 64;
const MAX_CITATIONS = 512;
const MAX_CITATION_LABEL_CHARS = 1024;
const MAX_CITATION_VALUE_CHARS = 16 * 1024;
const MAX_FOLLOW_UPS = 8;
const MAX_FOLLOW_UP_CHARS = 512;
const MAX_ACTIVITIES = 64;
const MAX_BRANCHES = 4;
const MAX_ACTIVITY_ID_CHARS = 128;
const MAX_ACTIVITY_KIND_CHARS = 128;
const MAX_ACTIVITY_LABEL_CHARS = 512;
const MAX_ACTIVITY_DETAIL_CHARS = 16 * 1024;
const MAX_ACTIVITY_AUTHORITY_CHARS = 1024;
const MAX_ACTIVITY_TIMESTAMP_CHARS = 64;

/**
 * Per-session storage key. The deck keeps distinct conversations - the general
 * screen deck vs a chat scoped to one agent - in separate transcripts so their
 * turns never bleed into each other. The general session uses {@link
 * TRANSCRIPT_KEY} unchanged (back-compat with the single-session format).
 */
export function transcriptKeyFor(sessionKey: string): string {
  return sessionKey === "screen" ? TRANSCRIPT_KEY : `${TRANSCRIPT_KEY}::${sessionKey}`;
}

/** The persisted shape - a lean subset of the in-memory turn. */
export interface PersistedTurn {
  readonly id: string;
  readonly assessmentId?: string;
  readonly role: "operator" | "deck";
  readonly text: string;
  readonly attachments?: readonly TurnAttachment[];
  readonly recordedAt?: string;
  readonly groundingText?: string;
  readonly kind?: "message" | "activity";
  readonly activities?: readonly InvestigationActivity[];
  readonly branches?: readonly EvidenceBranch[];
  readonly workProgressShape?: import("./backend-types").WorkProgressShape;
  readonly stopped?: boolean;
  readonly at: string;
  readonly source?: string;
  /** Agent name when this turn speaks as a specific agent (icon + name header). */
  readonly agent?: string;
  readonly citations?: readonly { readonly label: string; readonly value?: string }[];
  readonly followUps?: readonly string[];
  readonly terminal?: boolean;
  readonly revision?: number;
  readonly verification?: AnswerVerification;
  readonly answerPlan?: AnswerPlanMetadata;
  readonly answerPlanning?: AnswerPlanningMetadata;
  readonly delegation?: DelegationMetadata;
  readonly codeArtifacts?: readonly GroundedCodeArtifact[];
  readonly incidentCandidates?: readonly IncidentCandidate[];
  readonly presentationArtifact?: PresentationArtifact;
  readonly documentArtifact?: ConversationDocumentArtifact;
  readonly modelTrace?: ModelTrace;
  readonly pantheonPromptProfiles?: import("./backend-types").PantheonPromptProfiles;
  readonly modelLatencyMs?: number;
  readonly modelUsage?: ModelUsage;
  readonly turnTiming?: TurnTiming;
  readonly trajectoryDetail?: TrajectoryDetail;
  readonly resourceContext?: ResourceContext;
  readonly intentGraph?: import("./backend-types").IntentGraphMetadata;
  readonly intentGraphEvidence?: import("./backend-types").IntentGraphEvidence;
  readonly evidenceMode?: import("./backend-types").IntentEvidenceMode;
  readonly semanticReceipt?: SemanticProjectionReceipt;
  readonly adaptiveAnswer?: AdaptiveAnswer;
  readonly testContextDraft?: import("./test-context").TestContextDraft;
  readonly conversationBinding?: IncidentConversationBinding;
}

interface MaybeStreamingTurn extends PersistedTurn {
  readonly streaming?: boolean;
}

/**
 * Serialise turns to a JSON string. Drops any still-streaming turn, keeps only
 * the persisted fields, and caps to the most recent ``maxTurns``.
 */
export function serializeTurns(
  turns: readonly MaybeStreamingTurn[],
  maxTurns: number = MAX_TRANSCRIPT_TURNS,
): string {
  const turnLimit = Number.isSafeInteger(maxTurns) && maxTurns >= 0
    ? Math.min(maxTurns, MAX_TRANSCRIPT_TURNS)
    : MAX_TRANSCRIPT_TURNS;
  if (turnLimit === 0) return "[]";
  const persisted: PersistedTurn[] = turns
    .filter(
      (t) =>
        t.streaming !== true &&
        boundedString(t.id, MAX_TURN_ID_CHARS) &&
        boundedString(t.text, MAX_TURN_TEXT_CHARS) &&
        t.text.trim().length > 0 &&
        boundedString(t.at, MAX_TURN_TIME_CHARS) &&
        (t.role === "operator" || t.terminal !== false),
    )
    .slice(-turnLimit)
    .map((t) => {
      const base: PersistedTurn = { id: t.id, role: t.role, text: t.text, at: t.at };
      const verification = parseAnswerVerification(t.verification);
      const answerPlan = parseAnswerPlan(t.answerPlan);
      const answerPlanning = parseAnswerPlanning(t.answerPlanning);
      const delegation = parseDelegation(t.delegation);
      const codeArtifacts = parseGroundedCodeArtifacts(t.codeArtifacts);
      const incidentCandidates = parseIncidentCandidates({
        schema_version: 1,
        locale: t.incidentCandidates?.[0]?.locale ?? "en",
        candidates: t.incidentCandidates?.map((candidate) => ({
          incident_id: candidate.incidentId,
          correlation_id: candidate.correlationId,
          title: candidate.title,
          severity: candidate.severity,
          status: candidate.status,
          last_updated_at: candidate.lastUpdatedAt,
        })) ?? [],
      });
      const modelTrace = parseModelTrace(t.modelTrace);
      const pantheonPromptProfiles = parsePantheonPromptProfiles(t.pantheonPromptProfiles);
      const modelUsage = parseModelUsage(t.modelUsage);
      const turnTiming = parseTurnTiming(t.turnTiming);
      const trajectoryDetail = parseTrajectoryDetail(t.trajectoryDetail);
      const workProgressShape = t.kind === "activity"
        ? parseWorkProgressShape(t.workProgressShape)
        : undefined;
      const resourceContext = parseResourceContext(t.resourceContext);
      const intentGraph = parseIntentGraph(t.intentGraph);
      const intentGraphEvidence = parseIntentGraphEvidence(t.intentGraphEvidence);
      const semanticReceipt = parseSemanticProjectionReceipt(t.semanticReceipt);
      const testContextDraft = semanticReceipt?.disposition === "action_draft"
        ? parseTestContextDraft(t.testContextDraft) : undefined;
      const assessmentId = parseConversationAssessmentId(t.assessmentId);
      const adaptiveAnswer = parseAdaptiveAnswer(
        t.adaptiveAnswer, semanticReceipt?.disposition === "action_draft" ? undefined : t.text,
      );
      const conversationBinding = normalizeIncidentBinding(t.conversationBinding);
      const presentationArtifact = verification && t.presentationArtifact
        ? parsePresentationArtifact(
            presentationArtifactToWire(t.presentationArtifact),
            verification,
          )
        : undefined;
      const documentArtifact = documentArtifactFromPersisted(t.documentArtifact);
      const attachments = parseTurnAttachments(t.attachments);
      return {
        ...base,
        ...(assessmentId ? { assessmentId } : {}),
        ...(testContextDraft ? { testContextDraft } : {}),
        ...(boundedString(t.groundingText, MAX_TURN_TEXT_CHARS)
          ? { groundingText: t.groundingText }
          : {}),
        ...(attachments.length > 0 ? { attachments } : {}),
        ...(boundedTimestamp(t.recordedAt) ? { recordedAt: t.recordedAt } : {}),
        ...(boundedString(t.source, MAX_TURN_SOURCE_CHARS) ? { source: t.source } : {}),
        ...(t.kind ? { kind: t.kind } : {}),
        ...(validActivities(t.activities) ? { activities: t.activities } : {}),
        ...(validBranches(t.branches) ? { branches: t.branches } : {}),
        ...(workProgressShape ? { workProgressShape } : {}),
        ...(t.kind === "activity" && t.stopped === true ? { stopped: true } : {}),
        ...(boundedString(t.agent, MAX_AGENT_NAME_CHARS) ? { agent: t.agent } : {}),
        ...(validCitations(t.citations) ? { citations: t.citations } : {}),
        ...(validFollowUps(t.followUps) ? { followUps: t.followUps } : {}),
        ...(t.terminal !== undefined ? { terminal: t.terminal } : {}),
        ...(nonnegativeSafeInteger(t.revision) ? { revision: t.revision } : {}),
        ...(verification ? { verification } : {}),
        ...(answerPlan ? { answerPlan } : {}),
        ...(answerPlanning ? { answerPlanning } : {}),
        ...(delegation ? { delegation } : {}),
        ...(codeArtifacts.length > 0 ? { codeArtifacts } : {}),
        ...(incidentCandidates.length > 0 ? { incidentCandidates } : {}),
        ...(presentationArtifact ? { presentationArtifact } : {}),
        ...(documentArtifact ? { documentArtifact } : {}),
        ...(modelTrace ? { modelTrace } : {}),
        ...(pantheonPromptProfiles ? { pantheonPromptProfiles } : {}),
        ...(nonnegativeSafeInteger(t.modelLatencyMs)
          ? { modelLatencyMs: t.modelLatencyMs }
          : {}),
        ...(modelUsage ? { modelUsage } : {}),
        ...(turnTiming ? { turnTiming } : {}),
        ...(trajectoryDetail ? { trajectoryDetail } : {}),
        ...(resourceContext ? { resourceContext } : {}),
        ...(intentGraph ? { intentGraph } : {}),
        ...(intentGraphEvidence ? {
          intentGraphEvidence,
          evidenceMode: intentGraphEvidence.evidence_mode,
        } : {}),
        ...(semanticReceipt ? { semanticReceipt } : {}),
        ...(adaptiveAnswer ? { adaptiveAnswer } : {}),
        ...(conversationBinding ? { conversationBinding } : {}),
      };
    });
  return serializePersistedTurnsWithinLimit(persisted);
}

export function serializePersistedTurnsWithinLimit(
  persisted: readonly PersistedTurn[],
  stringify: (value: readonly PersistedTurn[]) => string = JSON.stringify,
): string {
  const complete = stringify(persisted);
  if (complete.length <= MAX_TRANSCRIPT_JSON_CHARS) return complete;

  let first = 0;
  let pastLast = persisted.length;
  while (first < pastLast) {
    const candidate = first + Math.floor((pastLast - first) / 2);
    if (stringify(persisted.slice(candidate)).length <= MAX_TRANSCRIPT_JSON_CHARS) {
      pastLast = candidate;
    } else {
      first = candidate + 1;
    }
  }
  return stringify(persisted.slice(first));
}

/** Parse a persisted transcript defensively. Any malformed input yields ``[]``. */
export function parseTurns(raw: string | null): PersistedTurn[] {
  if (!raw || raw.length > MAX_TRANSCRIPT_JSON_CHARS) return [];
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const out: PersistedTurn[] = [];
  for (const item of parsed.slice(-MAX_TRANSCRIPT_TURNS)) {
    if (typeof item !== "object" || item === null) continue;
    const rec = item as Record<string, unknown>;
    if (!boundedString(rec.id, MAX_TURN_ID_CHARS)) continue;
    if (rec.role !== "operator" && rec.role !== "deck") continue;
    if (!boundedString(rec.text, MAX_TURN_TEXT_CHARS) || rec.text.trim().length === 0) continue;
    if (!boundedString(rec.at, MAX_TURN_TIME_CHARS)) continue;
    const answerPlan = parseAnswerPlan(rec.answerPlan);
    const answerPlanning = parseAnswerPlanning(rec.answerPlanning);
    const delegation = parseDelegation(rec.delegation);
    const codeArtifacts = parseGroundedCodeArtifacts(rec.codeArtifacts);
    const incidentCandidates = parseIncidentCandidates({
      schema_version: 1,
      locale: Array.isArray(rec.incidentCandidates) &&
          typeof rec.incidentCandidates[0] === "object" && rec.incidentCandidates[0] !== null
        ? (rec.incidentCandidates[0] as Record<string, unknown>).locale
        : "en",
      candidates: Array.isArray(rec.incidentCandidates)
        ? rec.incidentCandidates.map((candidate) => {
            if (typeof candidate !== "object" || candidate === null) return candidate;
            const item = candidate as Record<string, unknown>;
            return {
              incident_id: item.incidentId,
              correlation_id: item.correlationId,
              title: item.title,
              severity: item.severity,
              status: item.status,
              last_updated_at: item.lastUpdatedAt,
            };
          })
        : [],
    });
    const modelTrace = parseModelTrace(rec.modelTrace);
    const pantheonPromptProfiles = parsePantheonPromptProfiles(rec.pantheonPromptProfiles);
    const modelUsage = parseModelUsage(rec.modelUsage);
    const turnTiming = parseTurnTiming(rec.turnTiming);
    const trajectoryDetail = parseTrajectoryDetail(rec.trajectoryDetail);
    const workProgressShape = rec.kind === "activity"
      ? parseWorkProgressShape(rec.workProgressShape)
      : undefined;
    const verification = parseAnswerVerification(rec.verification);
    const presentationArtifact = verification && rec.presentationArtifact
      ? parsePersistedPresentationArtifact(rec.presentationArtifact, verification)
      : undefined;
    const documentArtifact = documentArtifactFromPersisted(rec.documentArtifact);
    const resourceContext = parseResourceContext(rec.resourceContext);
    const intentGraph = parseIntentGraph(rec.intentGraph);
    const intentGraphEvidence = parseIntentGraphEvidence(rec.intentGraphEvidence);
    const semanticReceipt = parseSemanticProjectionReceipt(rec.semanticReceipt);
    const assessmentId = parseConversationAssessmentId(rec.assessmentId);
    const draftExplanation = semanticReceipt?.disposition === "action_draft";
    const testContextDraft = draftExplanation ? parseTestContextDraft(rec.testContextDraft) : undefined;
    const adaptiveAnswer = parseAdaptiveAnswer(rec.adaptiveAnswer, draftExplanation ? undefined : rec.text);
    if (!draftExplanation && (
      rec.adaptiveAnswer !== undefined || rec.source === "semantic-advisory-response"
    ) && (
      !adaptiveAnswer || rec.source !== "semantic-advisory-response" ||
      ["verification", "semanticReceipt", "presentationArtifact", "documentArtifact",
        "intentGraph", "intentGraphEvidence", "actionDraft"].some((key) => rec[key] != null)
    )) {
      const unavailable = semanticUnavailable("invalid advisory response");
      out.push({
        id: rec.id, role: rec.role, at: rec.at,
        text: unavailable.text, source: unavailable.source, terminal: true,
        ...(boundedTimestamp(rec.recordedAt) ? { recordedAt: rec.recordedAt } : {}),
      });
      continue;
    }
    const conversationBinding = normalizeIncidentBinding(rec.conversationBinding);
    const attachments = parseTurnAttachments(rec.attachments);
    const turn: PersistedTurn = {
      id: rec.id,
      role: rec.role,
      text: rec.text,
      at: rec.at,
      ...(assessmentId ? { assessmentId } : {}),
      ...(testContextDraft ? { testContextDraft } : {}),
      ...(boundedTimestamp(rec.recordedAt) ? { recordedAt: rec.recordedAt } : {}),
      ...(boundedString(rec.groundingText, MAX_TURN_TEXT_CHARS)
        ? { groundingText: rec.groundingText }
        : {}),
      ...(attachments.length > 0 ? { attachments } : {}),
      ...(boundedString(rec.source, MAX_TURN_SOURCE_CHARS) ? { source: rec.source } : {}),
      ...(nonnegativeSafeInteger(rec.modelLatencyMs)
        ? { modelLatencyMs: rec.modelLatencyMs }
        : {}),
      ...(modelUsage ? { modelUsage } : {}),
      ...(rec.kind === "message" || rec.kind === "activity" ? { kind: rec.kind } : {}),
      ...(validActivities(rec.activities) ? { activities: rec.activities } : {}),
      ...(validBranches(rec.branches) ? { branches: rec.branches } : {}),
      ...(workProgressShape ? { workProgressShape } : {}),
      ...(rec.kind === "activity" && rec.stopped === true ? { stopped: true } : {}),
      ...(boundedString(rec.agent, MAX_AGENT_NAME_CHARS) ? { agent: rec.agent } : {}),
      ...(validCitations(rec.citations) ? { citations: rec.citations } : {}),
      ...(validFollowUps(rec.followUps) ? { followUps: rec.followUps } : {}),
      ...(typeof rec.terminal === "boolean" ? { terminal: rec.terminal } : {}),
      ...(nonnegativeSafeInteger(rec.revision)
        ? { revision: rec.revision }
        : {}),
      ...(verification ? { verification } : {}),
      ...(answerPlan ? { answerPlan } : {}),
      ...(answerPlanning ? { answerPlanning } : {}),
      ...(delegation ? { delegation } : {}),
      ...(codeArtifacts.length > 0 ? { codeArtifacts } : {}),
      ...(incidentCandidates.length > 0 ? { incidentCandidates } : {}),
      ...(presentationArtifact ? { presentationArtifact } : {}),
      ...(documentArtifact ? { documentArtifact } : {}),
      ...(modelTrace ? { modelTrace } : {}),
      ...(pantheonPromptProfiles ? { pantheonPromptProfiles } : {}),
      ...(turnTiming ? { turnTiming } : {}),
      ...(trajectoryDetail ? { trajectoryDetail } : {}),
      ...(resourceContext ? { resourceContext } : {}),
      ...(intentGraph ? { intentGraph } : {}),
      ...(intentGraphEvidence ? {
        intentGraphEvidence,
        evidenceMode: intentGraphEvidence.evidence_mode,
      } : {}),
      ...(semanticReceipt ? { semanticReceipt } : {}),
      ...(adaptiveAnswer ? { adaptiveAnswer } : {}),
      ...(conversationBinding ? { conversationBinding } : {}),
    };
    out.push(turn);
  }
  return out;
}

function validBranches(value: unknown): value is readonly EvidenceBranch[] {
  if (!Array.isArray(value)) return false;
  const terminalStatuses = ["completed", "unavailable", "failed", "timed_out", "cancelled"];
  return value.length <= MAX_BRANCHES && value.every((item) => {
    if (typeof item !== "object" || item === null || Array.isArray(item)) return false;
    const record = item as Record<string, unknown>;
    return (
      boundedString(record.branchId, 256) &&
      ["tool", "operational", "agent", "public_web"].includes(String(record.kind)) &&
      (record.parentBranchId === null || boundedString(record.parentBranchId, 256)) &&
      terminalStatuses.includes(String(record.status)) &&
      boundedString(record.summary, 512) &&
      boundedTimestamp(record.startedAt) &&
      (record.completedAt === undefined || boundedTimestamp(record.completedAt)) &&
      (record.durationMs === undefined || nonnegativeSafeInteger(record.durationMs)) &&
      Array.isArray(record.evidenceRefs) &&
      record.evidenceRefs.length <= 64 &&
      record.evidenceRefs.every((ref) => boundedString(ref, 1024))
    );
  });
}

function boundedTimestamp(value: unknown): value is string {
  return boundedString(value, MAX_TURN_RECORDED_AT_CHARS) && Number.isFinite(Date.parse(value));
}

function validActivities(value: unknown): value is readonly InvestigationActivity[] {
  if (!Array.isArray(value)) return false;
  return value.length <= MAX_ACTIVITIES && value.every((item) => {
    if (typeof item !== "object" || item === null) return false;
    const record = item as Record<string, unknown>;
    const completed = nullableNonnegativeSafeInteger(record.completed);
    const total = nullableNonnegativeSafeInteger(record.total);
    return (
      boundedString(record.activityId, MAX_ACTIVITY_ID_CHARS) &&
      boundedString(record.kind, MAX_ACTIVITY_KIND_CHARS) &&
      ["pending", "running", "completed", "unavailable", "failed"].includes(
        String(record.status),
      ) &&
      boundedString(record.label, MAX_ACTIVITY_LABEL_CHARS) &&
      (record.agent === undefined || boundedString(record.agent, MAX_AGENT_NAME_CHARS)) &&
      (record.detail === undefined || boundedString(record.detail, MAX_ACTIVITY_DETAIL_CHARS)) &&
      completed !== undefined &&
      total !== undefined &&
      !(completed !== null && total !== null && completed > total) &&
      (record.authority === undefined ||
        boundedString(record.authority, MAX_ACTIVITY_AUTHORITY_CHARS)) &&
      (record.observedAt === undefined ||
        boundedString(record.observedAt, MAX_ACTIVITY_TIMESTAMP_CHARS)) &&
      (record.execution === undefined || validExecution(record.execution))
    );
  });
}

function validExecution(value: unknown): boolean {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  const record = value as Record<string, unknown>;
  return (
    typeof record.tool === "string" &&
    record.tool.length > 0 &&
    record.tool.length <= 64 &&
    typeof record.command === "string" &&
    record.command.length > 0 &&
    record.command.length <= 16 * 1024 &&
    (record.inputKind === undefined || ["command", "query"].includes(String(record.inputKind))) &&
    (record.target === undefined || validExecutionTarget(record.target)) &&
    record.redacted === true &&
    (record.output === undefined ||
      (typeof record.output === "string" && record.output.length <= 64 * 1024)) &&
    (record.outputTruncated === undefined || typeof record.outputTruncated === "boolean") &&
    (record.exitCode === undefined ||
      (typeof record.exitCode === "number" && Number.isSafeInteger(record.exitCode))) &&
    !(record.inputKind === "query" && record.exitCode !== undefined) &&
    (record.startedAt === undefined || boundedString(record.startedAt, 64)) &&
    (record.completedAt === undefined || boundedString(record.completedAt, 64)) &&
    (record.durationMs === undefined ||
      (typeof record.durationMs === "number" &&
        Number.isSafeInteger(record.durationMs) &&
        record.durationMs >= 0))
  );
}

function validExecutionTarget(value: unknown): boolean {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  const record = value as Record<string, unknown>;
  const interfaceKind = String(record.interfaceKind);
  const endpoint = record.endpoint;
  const endpointValid = endpoint === undefined || (
    typeof endpoint === "object" && endpoint !== null && !Array.isArray(endpoint) &&
    ["GET", "POST", "PUT", "PATCH", "DELETE"].includes(
      String((endpoint as Record<string, unknown>).method),
    ) &&
    typeof (endpoint as Record<string, unknown>).path === "string" &&
    /^\/[A-Za-z0-9._~!$&'()*+,;=:@%/-]{1,255}$/.test(
      String((endpoint as Record<string, unknown>).path),
    ) &&
    !String((endpoint as Record<string, unknown>).path).includes("//")
  );
  return (
    ["internal_query", "http", "cli", "sdk"].includes(interfaceKind) &&
    normalizedMachineToken(record.service) &&
    normalizedMachineToken(record.component) &&
    normalizedMachineToken(record.operation) &&
    (record.sourceKind === undefined || normalizedMachineToken(record.sourceKind)) &&
    (record.transport === undefined || ["event_bus", "in_process"].includes(String(record.transport))) &&
    endpointValid &&
    (interfaceKind === "http" ? endpoint !== undefined : endpoint === undefined)
  );
}

function normalizedMachineToken(value: unknown): value is string {
  return typeof value === "string" &&
    value.length > 0 &&
    value.length <= 128 &&
    /^[A-Za-z0-9][A-Za-z0-9_.-]*$/.test(value);
}

function validFollowUps(value: unknown): value is readonly string[] {
  return Array.isArray(value) && value.length <= MAX_FOLLOW_UPS &&
    value.every((item) => boundedString(item, MAX_FOLLOW_UP_CHARS));
}

function validCitations(
  value: unknown,
): value is readonly { readonly label: string; readonly value?: string }[] {
  return Array.isArray(value) && value.length <= MAX_CITATIONS && value.every((item) => {
    if (item === null || typeof item !== "object" || Array.isArray(item)) return false;
    const record = item as Record<string, unknown>;
    return boundedString(record.label, MAX_CITATION_LABEL_CHARS) &&
      (record.value === undefined || boundedString(record.value, MAX_CITATION_VALUE_CHARS));
  });
}

function documentArtifactFromPersisted(
  value: unknown,
): ConversationDocumentArtifact | undefined {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return undefined;
  const record = value as Record<string, unknown>;
  return parseConversationDocumentArtifact({
    source_request_id: record.sourceRequestId,
    expected_rows: record.expectedRows,
    included_rows: record.includedRows,
    complete: record.complete,
    sha256: record.sha256,
    preview_markdown: record.previewMarkdown,
    markdown_url: record.markdownUrl,
    pdf_url: record.pdfUrl,
  });
}

function boundedString(value: unknown, maxChars: number): value is string {
  return typeof value === "string" && value.length > 0 && value.length <= maxChars;
}

function nonnegativeSafeInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function nullableNonnegativeSafeInteger(value: unknown): number | null | undefined {
  if (value === null) return null;
  return nonnegativeSafeInteger(value) ? value : undefined;
}
