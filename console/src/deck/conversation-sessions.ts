// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { DeckContextMode, IncidentConversationBinding } from "./open-deck";
import { PANTHEON_NAME_SET } from "../pantheon-names";
import { randomId } from "../random-id";
import type { ConversationSummaryPayload } from "../user-context-client";

/**
 * Browser-side conversation index for the command deck.
 *
 * The audit log remains the conversation source of truth. This small index is
 * only a principal-scoped navigation aid: it remembers which cached transcripts
 * are available across browser restarts so the deck can render the same history
 * + new-conversation shell as the design mock.
 */

export const CONVERSATION_INDEX_KEY = "fdai.deck.conversations.v1";
export const GENERAL_CONVERSATION_KEY = "screen";
export const MAX_CONVERSATION_INDEX_ENTRIES = 1000;
export const CONVERSATION_HISTORY_PAGE_SIZE = 20;

function newId(): string {
  return `${Date.now()}-${randomId()}`;
}

/** Produce a stable, non-identifying browser scope for one signed-in user. */
export function conversationUserScope(identity: string | null, devMode: boolean): string {
  const normalized = (identity?.trim().toLowerCase() || (devMode ? "dev" : "anonymous"));
  let hash = 0x811c9dc5;
  for (let index = 0; index < normalized.length; index += 1) {
    hash ^= normalized.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0).toString(16).padStart(8, "0");
}

/** Normalize a route pathname for conversation ownership; query is excluded. */
export function conversationPath(pathname: string): string {
  const pathOnly = pathname.split(/[?#]/, 1)[0] ?? "";
  const withLeadingSlash = pathOnly.startsWith("/") ? pathOnly : `/${pathOnly}`;
  const normalized = withLeadingSlash.replace(/\/+/g, "/").replace(/\/$/, "");
  return normalized === "" ? "/" : normalized.toLowerCase();
}

/** One default Command Deck conversation per user and canonical menu URL. */
export function screenConversationKey(userScope: string, pathname: string): string {
  return `screen:${userScope}:${conversationPath(pathname)}`;
}

export function isScreenConversationKey(key: string): boolean {
  return key === GENERAL_CONVERSATION_KEY || key.startsWith("screen:");
}

/** Scope explicit agent or manually-created conversation keys to one user. */
export function userConversationKey(userScope: string, key: string): string {
  const prefix = `user:${userScope}:`;
  return key.startsWith(prefix) ? key : `${prefix}${key}`;
}

/** Allocate a unique manual or agent-bound conversation key. */
export function newConversationKey(
  userScope: string,
  agent: string | null = null,
  nonce: string = newId(),
): string {
  const namespace = agent ? `agent:${agent}:conversation` : "conversation";
  return userConversationKey(userScope, `${namespace}:${nonce}`);
}

/** Preserve general-conversation identity even when only durable history remains. */
export function newGeneralConversationKey(userScope: string, nonce: string = newId()): string {
  return userConversationKey(userScope, `general:conversation:${nonce}`);
}

function isGeneralConversationKey(key: string): boolean {
  return key.includes(":general:conversation:");
}

/** Accept only fixed Pantheon names as browser-side agent target hints. */
export function normalizeAgentTarget(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const normalized = value.trim();
  return PANTHEON_NAME_SET.has(normalized) ? normalized : null;
}

/** Keep the browser conversation index isolated when accounts change in one tab. */
export function conversationIndexKeyFor(userScope: string): string {
  return `${CONVERSATION_INDEX_KEY}::${userScope}`;
}

export interface ConversationSummary {
  readonly key: string;
  readonly label: string;
  readonly kind: "screen-default" | "screen-thread" | "agent";
  readonly contextMode?: DeckContextMode;
  readonly agent?: string;
  readonly originPath: string;
  readonly originLabel: string;
  readonly createdAt: string;
  readonly updatedAt: string;
  readonly lastReadAt?: string;
  readonly favorite?: boolean;
  readonly binding?: IncidentConversationBinding;
  readonly restoredFromServer?: boolean;
}

export interface ConversationGroups {
  readonly current: readonly ConversationSummary[];
  readonly other: readonly ConversationSummary[];
  readonly agents: readonly ConversationSummary[];
}

/** Restore explicit general namespaces without treating titles or creation routes as context. */
export function conversationContextMode(summary: ConversationSummary | undefined): DeckContextMode {
  return summary?.contextMode ??
    (summary?.agent || summary?.binding || (summary && isGeneralConversationKey(summary.key))
      ? "general" : "screen");
}

export function screenConversationSummary(
  key: string,
  pathname: string,
  routeLabel: string,
  now: string,
  previous?: ConversationSummary,
): ConversationSummary {
  return {
    key,
    label: previous && previous.label !== previous.originLabel ? previous.label : routeLabel,
    kind: "screen-default",
    originPath: conversationPath(pathname),
    originLabel: routeLabel,
    createdAt: previous?.createdAt ?? now,
    updatedAt: previous?.updatedAt ?? now,
    lastReadAt: previous?.lastReadAt ?? previous?.updatedAt ?? now,
  };
}

export function manualConversationSummary(
  key: string,
  pathname: string,
  routeLabel: string,
  now: string,
  label: string,
): ConversationSummary {
  return {
    key,
    label,
    kind: "screen-thread",
    contextMode: "general",
    originPath: conversationPath(pathname),
    originLabel: routeLabel,
    createdAt: now,
    updatedAt: now,
    lastReadAt: now,
  };
}

/** Rebuild minimal navigation metadata for a durable server conversation. */
export function serverConversationSummary(
  record: ConversationSummaryPayload,
  pathname: string,
  routeLabel: string,
): ConversationSummary {
  const screenPath = /^screen:[0-9a-f]{8}:(\/.*)$/.exec(record.conversation_id)?.[1];
  const agentName = normalizeAgentTarget(
    /:agent:([^:]+):conversation:/.exec(record.conversation_id)?.[1],
  );
  return {
    key: record.conversation_id,
    ...(isGeneralConversationKey(record.conversation_id)
      ? { contextMode: "general" as const }
      : {}),
    label: agentName ?? record.first_operator_question ?? routeLabel,
    kind: agentName ? "agent" : isScreenConversationKey(record.conversation_id)
      ? "screen-default"
      : "screen-thread",
    ...(agentName ? { agent: agentName } : {}),
    originPath: conversationPath(screenPath ?? pathname),
    originLabel: routeLabel,
    createdAt: record.started_at,
    updatedAt: record.last_active,
    lastReadAt: record.last_active,
    restoredFromServer: true,
  };
}

/** Parse the principal-scoped browser index defensively. */
export function parseConversationIndex(raw: string | null): ConversationSummary[] {
  if (!raw) return [];
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const out: ConversationSummary[] = [];
  for (const item of parsed) {
    if (item === null || typeof item !== "object" || Array.isArray(item)) continue;
    const record = item as Record<string, unknown>;
    if (typeof record.key !== "string" || record.key.length === 0) continue;
    if (typeof record.label !== "string" || record.label.length === 0) continue;
    if (
      record.kind !== "general" &&
      record.kind !== "screen-default" &&
      record.kind !== "screen-thread" &&
      record.kind !== "agent"
    ) continue;
    if (typeof record.updatedAt !== "string" || Number.isNaN(Date.parse(record.updatedAt))) {
      continue;
    }
    const kind = record.kind === "general"
      ? (isScreenConversationKey(record.key) ? "screen-default" : "screen-thread")
      : record.kind;
    const originPath = typeof record.originPath === "string"
      ? conversationPath(record.originPath)
      : legacyOriginPath(record.key, record.label);
    const originLabel = typeof record.originLabel === "string" && record.originLabel.length > 0
      ? record.originLabel
      : originPath;
    const createdAt = typeof record.createdAt === "string" && !Number.isNaN(Date.parse(record.createdAt))
      ? record.createdAt
      : record.updatedAt;
    out.push({
      key: record.key,
      label: record.label,
      kind,
      ...(record.contextMode === "general" || record.contextMode === "screen"
        ? { contextMode: record.contextMode }
        : {}),
      originPath,
      originLabel,
      createdAt,
      updatedAt: record.updatedAt,
      ...(typeof record.lastReadAt === "string" && !Number.isNaN(Date.parse(record.lastReadAt))
        ? { lastReadAt: record.lastReadAt }
        : {}),
      ...(record.favorite === true ? { favorite: true } : {}),
      ...(typeof record.agent === "string" && record.agent.length > 0
        ? { agent: record.agent }
        : {}),
      ...(parseIncidentBinding(record.binding) ?? {}),
      ...(record.restoredFromServer === true ? { restoredFromServer: true } : {}),
    });
  }
  return out;
}

export function conversationHasUnreadActivity(summary: ConversationSummary): boolean {
  return summary.lastReadAt !== undefined &&
    Date.parse(summary.updatedAt) > Date.parse(summary.lastReadAt);
}

export type ConversationListFilter = "mine" | "unread" | "favorites";

export function conversationMatchesFilter(
  summary: ConversationSummary,
  filter: ConversationListFilter,
): boolean {
  if (filter === "unread") return conversationHasUnreadActivity(summary);
  if (filter === "favorites") return summary.favorite === true;
  return true;
}

export function markConversationRead(
  summary: ConversationSummary,
  readAt: string,
): ConversationSummary {
  return {
    ...summary,
    lastReadAt: Date.parse(readAt) >= Date.parse(summary.updatedAt)
      ? readAt
      : summary.updatedAt,
  };
}

export function mergeConversationActivity(
  existing: ConversationSummary,
  observed: ConversationSummary,
): ConversationSummary {
  const observedTitle = observed.restoredFromServer &&
    observed.label !== observed.originLabel && !observed.agent
    ? observed.label
    : null;
  const hasNewerActivity = Date.parse(observed.updatedAt) > Date.parse(existing.updatedAt);
  const gainedDurableSource = observed.restoredFromServer === true &&
    existing.restoredFromServer !== true;
  if (!hasNewerActivity && observedTitle === null && !gainedDurableSource) return existing;
  return {
    ...existing,
    ...(observedTitle !== null ? { label: observedTitle } : {}),
    ...(gainedDurableSource ? { restoredFromServer: true } : {}),
    ...(hasNewerActivity
      ? {
          updatedAt: observed.updatedAt,
          lastReadAt: existing.lastReadAt ?? existing.updatedAt,
        }
      : {}),
  };
}

export function normalizeIncidentBinding(value: unknown): IncidentConversationBinding | null {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  const rawIncidentId = record.incidentId ?? record.incident_id;
  const rawCorrelationId = record.correlationId ?? record.correlation_id;
  const incidentId = typeof rawIncidentId === "string" ? rawIncidentId.trim() : "";
  const correlationId = typeof rawCorrelationId === "string"
    ? rawCorrelationId.trim()
    : "";
  if (
    record.kind !== "incident" ||
    incidentId.length === 0 ||
    incidentId.length > 256 ||
    correlationId.length === 0 ||
    correlationId.length > 256
  ) return null;
  const selectedAgent = typeof record.selectedAgent === "string"
    ? record.selectedAgent.trim()
    : "";
  return {
    kind: "incident",
    incidentId,
    correlationId,
    ...(PANTHEON_NAME_SET.has(selectedAgent) ? { selectedAgent } : {}),
  };
}

function parseIncidentBinding(value: unknown): { readonly binding: IncidentConversationBinding } | null {
  const binding = normalizeIncidentBinding(value);
  return binding === null ? null : { binding };
}

/** Split the flat cache index into the three operator-facing sections. */
export function conversationGroups(
  conversations: readonly ConversationSummary[],
  pathname: string,
): ConversationGroups {
  const currentPath = conversationPath(pathname);
  const newestFirst = (items: readonly ConversationSummary[]) =>
    [...items].sort((left, right) => Date.parse(right.updatedAt) - Date.parse(left.updatedAt));
  return {
    current: newestFirst(
      conversations.filter(
        (item) => item.kind !== "agent" && item.originPath === currentPath,
      ),
    ),
    other: newestFirst(
      conversations.filter(
        (item) => item.kind !== "agent" && item.originPath !== currentPath,
      ),
    ),
    agents: newestFirst(conversations.filter((item) => item.kind === "agent")),
  };
}

/** Select a safe current-route fallback after removing the active conversation. */
export function conversationFallbackForRoute(
  conversations: readonly ConversationSummary[],
  userScope: string,
  pathname: string,
): ConversationSummary | undefined {
  const currentPath = conversationPath(pathname);
  const defaultKey = screenConversationKey(userScope, currentPath);
  return conversations.find(
    (item) => item.key === defaultKey ||
      (item.kind === "screen-default" && item.originPath === currentPath),
  ) ??
    conversations.find((item) => conversationContextMode(item) === "screen" &&
      item.kind !== "agent" && item.originPath === currentPath);
}

/** Deduplicate, sort newest-first, and cap the browser index. */
export function upsertConversation(
  conversations: readonly ConversationSummary[],
  summary: ConversationSummary,
  maxConversations: number = MAX_CONVERSATION_INDEX_ENTRIES,
): ConversationSummary[] {
  if (maxConversations <= 0) return [];
  const ordered = [summary, ...conversations.filter((item) => item.key !== summary.key)]
    .sort((a, b) => Date.parse(b.updatedAt) - Date.parse(a.updatedAt));
  const retained = ordered.slice(0, maxConversations);
  const screen = ordered.find((item) => isScreenConversationKey(item.key));
  if (screen && !retained.some((item) => item.key === screen.key)) {
    retained[Math.max(0, retained.length - 1)] = screen;
  }
  return retained;
}

export function serializeConversationIndex(
  conversations: readonly ConversationSummary[],
): string {
  return JSON.stringify(conversations);
}

/** Normalize the first operator turn while preserving it for overflow tooltips. */
export function conversationTitle(prompt: string): string {
  return prompt.trim().replace(/\s+/g, " ");
}

export function conversationLabelForPrompt(
  summary: ConversationSummary,
  prompt: string,
  hasOperatorTurn: boolean,
): string {
  if (summary.agent || summary.binding) return summary.label;
  if (!hasOperatorTurn) return conversationTitle(prompt);
  return summary.label;
}

function legacyOriginPath(key: string, label: string): string {
  if (key.startsWith("screen:")) {
    const scopeSeparator = key.indexOf(":", "screen:".length);
    if (scopeSeparator >= 0) return conversationPath(key.slice(scopeSeparator + 1));
  }
  return label.startsWith("/") ? conversationPath(label) : "/";
}
