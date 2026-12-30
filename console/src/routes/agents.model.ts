// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * Now > Agents route state model (Track B, Phase 2).
 *
 * Folds the three agent-activity SSE message kinds into a view state:
 *
 * - `agents` - the 15 pantheon agents keyed by name, each carrying its
 *   current status ring + the incident it is engaged on.
 * - `incidents` - open/collaborating/resolved incident tickets keyed by
 *   `correlation_id`, each accumulating its agent-to-agent conversation
 *   turns.
 *
 * Pure reducer: no I/O, deterministic, so it is trivially testable.
 */

import type {
  AgentActivityMessage,
  AgentStatus,
  ConversationTurnMessage,
  HandlerActivityPhase,
  TicketStatus,
} from "../hooks/use-agent-stream";
import type {
  AgentOperationalActivityMessage,
  ObservationDomain,
  OperationalActivityKind,
} from "../agent-operational-activity";
import type { FrameSource } from "../hooks/observation-source";
import type { IncidentSummary } from "../types";

/** Cognitive layer of each agent (drives the node colour). */
export type AgentLayer =
  | "sensing"
  | "judge"
  | "executor"
  | "approver"
  | "conversational"
  | "auditor"
  | "governance"
  | "domain";

/** The 15 pantheon agents in a stable display order, with their layer. */
export const PANTHEON: readonly { readonly name: string; readonly layer: AgentLayer }[] = [
  { name: "Odin", layer: "judge" },
  { name: "Heimdall", layer: "sensing" },
  { name: "Huginn", layer: "sensing" },
  { name: "Forseti", layer: "judge" },
  { name: "Var", layer: "approver" },
  { name: "Thor", layer: "executor" },
  { name: "Vidar", layer: "executor" },
  { name: "Saga", layer: "auditor" },
  { name: "Bragi", layer: "conversational" },
  { name: "Njord", layer: "domain" },
  { name: "Freyr", layer: "domain" },
  { name: "Loki", layer: "domain" },
  { name: "Mimir", layer: "governance" },
  { name: "Norns", layer: "governance" },
  { name: "Muninn", layer: "governance" },
];

export type AgentRuntimeBinding =
  | "event-bus subscriber"
  | "raw ingress subscriber"
  | "external adapter"
  | "scheduled trigger";

export const AGENT_RUNTIME_BINDING: Readonly<Record<string, AgentRuntimeBinding>> = {
  Odin: "event-bus subscriber",
  Thor: "event-bus subscriber",
  Forseti: "event-bus subscriber",
  Huginn: "raw ingress subscriber",
  Heimdall: "event-bus subscriber",
  Vidar: "event-bus subscriber",
  Var: "event-bus subscriber",
  Bragi: "event-bus subscriber",
  Saga: "event-bus subscriber",
  Mimir: "event-bus subscriber",
  Muninn: "event-bus subscriber",
  Norns: "event-bus subscriber",
  Njord: "external adapter",
  Freyr: "external adapter",
  Loki: "scheduled trigger",
};

export function runtimeConsumerCount(): number {
  return Object.values(AGENT_RUNTIME_BINDING).filter(
    (binding) => binding === "event-bus subscriber" || binding === "raw ingress subscriber",
  ).length;
}

const _LAYER_OF: Record<string, AgentLayer> = Object.fromEntries(
  PANTHEON.map((a) => [a.name, a.layer]),
);

export interface AgentNode {
  readonly name: string;
  readonly layer: AgentLayer;
  readonly state: AgentStatus;
  readonly observed: boolean;
  readonly correlationId: string | null;
  readonly since: string;
  /** Free-text task description streamed with the state (may be null). */
  readonly detail: string | null;
}

export interface Incident {
  readonly correlationId: string;
  readonly ticketId: string;
  readonly title: string;
  readonly severity: string;
  readonly status: TicketStatus;
  readonly involved: readonly string[];
  readonly rca: string | null;
  readonly turns: readonly ConversationTurnMessage[];
  readonly updatedAt: string;
}

export interface AgentsState {
  readonly agents: Record<string, AgentNode>;
  readonly incidents: Record<string, Incident>;
  /** Incident correlation ids, newest first. */
  readonly incidentOrder: readonly string[];
  /** Observed SSE frames from this browser connection, newest first. */
  readonly liveActivity: readonly LiveAgentActivityEvent[];
  /** Monotonic browser-session identity for observed live frames. */
  readonly nextLiveActivitySequence: number;
}

export interface LiveAgentActivityEvent {
  readonly sequence: number;
  readonly kind: AgentActivityMessage["type"];
  readonly agent: string;
  readonly agents: readonly string[];
  readonly state: AgentStatus | null;
  readonly summary: string;
  readonly detail: string | null;
  readonly correlationId: string | null;
  readonly ts: string;
  readonly source: FrameSource;
  readonly activityId: string | null;
  readonly activityPhase?: HandlerActivityPhase;
  readonly topic?: string;
  readonly eventId?: string;
  readonly eventType?: string;
  readonly resourceRef?: string;
  readonly resourceName?: string;
  readonly resourceType?: string;
  readonly startedAt?: string;
  readonly completedAt?: string;
  readonly durationMs?: number;
  readonly operationalKind: OperationalActivityKind | null;
  readonly observationDomain: ObservationDomain | null;
  readonly retained?: boolean;
}

/** Cap retained incidents so a long-lived tab cannot grow without bound. */
const MAX_INCIDENTS = 30;
const MAX_INCIDENT_TURNS = 100;
/** Cap live frames so a long-lived tab has stable memory use. */
const MAX_OPERATIONAL_ACTIVITY = 600;
const MAX_OTHER_LIVE_ACTIVITY = 100;

export function makeInitialState(): AgentsState {
  const agents: Record<string, AgentNode> = {};
  for (const { name, layer } of PANTHEON) {
    agents[name] = {
      name,
      layer,
      state: "idle",
      observed: false,
      correlationId: null,
      since: "",
      detail: null,
    };
  }
  return {
    agents,
    incidents: {},
    incidentOrder: [],
    liveActivity: [],
    nextLiveActivitySequence: 1,
  };
}

function projectLiveActivity(
  msg: AgentActivityMessage,
  sequence: number,
  sourceOverride?: FrameSource,
): LiveAgentActivityEvent | null {
  if (msg.type === "agent.state") {
    if (_LAYER_OF[msg.agent] === undefined) return null;
    return {
      sequence,
      kind: msg.type,
      agent: msg.agent,
      agents: [msg.agent],
      state: msg.state,
      summary: msg.detail ?? msg.state,
      detail: msg.detail,
      correlationId: msg.activity_correlation_id ?? msg.correlation_id,
      ts: msg.ts,
      source: msg.source ?? "unknown",
      activityId: msg.activity_id ?? null,
      ...(msg.phase === undefined ? {} : { activityPhase: msg.phase }),
      ...(msg.topic === undefined ? {} : { topic: msg.topic }),
      ...(msg.event_id === undefined ? {} : { eventId: msg.event_id }),
      ...(msg.event_type === undefined ? {} : { eventType: msg.event_type }),
      ...(msg.resource_ref === undefined ? {} : { resourceRef: msg.resource_ref }),
      ...(msg.resource_name === undefined ? {} : { resourceName: msg.resource_name }),
      ...(msg.resource_type === undefined ? {} : { resourceType: msg.resource_type }),
      ...(msg.started_at === undefined ? {} : { startedAt: msg.started_at }),
      ...(msg.completed_at === undefined ? {} : { completedAt: msg.completed_at }),
      ...(msg.duration_ms === undefined ? {} : { durationMs: msg.duration_ms }),
      operationalKind: null,
      observationDomain: null,
      retained: false,
    };
  }
  if (msg.type === "incident.ticket") {
    const agents = msg.involved_agents.filter((agent) => _LAYER_OF[agent] !== undefined);
    return {
      sequence,
      kind: msg.type,
      agent: agents[0] ?? "System",
      agents,
      state: null,
      summary: `${msg.title} - ${msg.status}`,
      detail: msg.rca,
      correlationId: msg.correlation_id,
      ts: msg.ts,
      source: msg.source ?? "unknown",
      activityId: null,
      operationalKind: null,
      observationDomain: null,
      retained: false,
    };
  }
  if (msg.type === "agent.operational-activity") {
    const activeState: AgentStatus = msg.kind === "inventory.scan" ? "collecting" : "analyzing";
    return {
      sequence,
      kind: msg.type,
      agent: msg.owner_agent,
      agents: [msg.owner_agent],
      state: msg.status === "started" ? activeState : "watching",
      summary: `${msg.kind} - ${msg.status}`,
      detail: operationalActivityDetail(msg),
      correlationId: msg.correlation_id,
      ts: msg.observed_at,
      source: sourceOverride ?? "runtime-observed",
      activityId: msg.activity_id,
      operationalKind: msg.kind,
      observationDomain: msg.observation_domain,
      retained: sourceOverride === "replay",
    };
  }
  const agents = [msg.from_agent, msg.to_agent].filter(
    (agent, index, names) => _LAYER_OF[agent] !== undefined && names.indexOf(agent) === index,
  );
  return {
    sequence,
    kind: msg.type,
    agent: msg.from_agent,
    agents,
    state: null,
    summary: `${msg.from_agent} to ${msg.to_agent} - ${msg.kind}`,
    detail: msg.text,
    correlationId: msg.correlation_id,
    ts: msg.ts,
    source: msg.source ?? "unknown",
    activityId: null,
    operationalKind: null,
    observationDomain: null,
    retained: false,
  };
}

export function operationalActivityDetail(
  message: AgentOperationalActivityMessage,
): string {
  const result = message.schema_version === "1.3.0"
    ? message.result_state === "measured"
      ? `${message.result_count} ${message.result_unit}`
      : message.result_state
    : message.evidence_count > 0
      ? `${message.evidence_count} evidence-items`
      : "not-recorded";
  const duration = message.duration_ms === null
    ? "duration not-recorded"
    : `${message.duration_ms} ms`;
  const reasons = message.reason_codes.length > 0
    ? ` - ${message.reason_codes.join(",")}`
    : "";
  return `${message.producer} - ${message.source} - ${message.freshness} - ${result} - ${duration}${reasons}`;
}

export function operationalActivityInstanceKey(
  activityId: string | null,
  operationalKind: OperationalActivityKind | null,
): string | null {
  if (activityId === null || operationalKind === null) return null;
  return activityId.replace(/:(started|completed|failed|degraded|superseded)$/, "");
}

function isOperationalActivityStarted(event: LiveAgentActivityEvent): boolean {
  return event.operationalKind !== null && event.summary.endsWith(" - started");
}

function findOperationalActivityIndex(
  events: readonly LiveAgentActivityEvent[],
  projected: LiveAgentActivityEvent,
): number {
  if (projected.activityId === null) return -1;
  const exactIndex = events.findIndex(
    (candidate) => candidate.activityId === projected.activityId,
  );
  if (exactIndex >= 0) return exactIndex;
  const instanceKey = operationalActivityInstanceKey(
    projected.activityId,
    projected.operationalKind,
  );
  if (instanceKey === null) return -1;
  return events.findIndex(
    (candidate) =>
      operationalActivityInstanceKey(candidate.activityId, candidate.operationalKind) ===
        instanceKey,
  );
}

function recordLiveActivity(
  state: AgentsState,
  msg: AgentActivityMessage,
  sourceOverride?: FrameSource,
): AgentsState {
  if (isRuntimeInitializationSnapshot(msg)) return state;
  const projected = projectLiveActivity(
    msg,
    state.nextLiveActivitySequence,
    sourceOverride,
  );
  if (projected === null) return state;
  const latestComparable = state.liveActivity.find(
    (event) => event.kind === projected.kind && event.agent === projected.agent,
  );
  if (latestComparable && sameLiveActivity(latestComparable, projected)) {
    return state;
  }
  const duplicateIndex = findOperationalActivityIndex(state.liveActivity, projected);
  if (duplicateIndex >= 0) {
    const duplicate = state.liveActivity[duplicateIndex];
    if (
      projected.kind === "agent.state" &&
      duplicate?.kind === "agent.state" &&
      projected.activityPhase !== undefined &&
      duplicate.activityPhase !== projected.activityPhase
    ) {
      return {
        ...state,
        liveActivity: boundLiveActivity([
          projected,
          ...state.liveActivity.filter((_, index) => index !== duplicateIndex),
        ]),
        nextLiveActivitySequence: state.nextLiveActivitySequence + 1,
      };
    }
    if (
      projected.operationalKind !== null &&
      duplicate !== undefined &&
      duplicate.operationalKind !== null &&
      duplicate.activityId !== projected.activityId
    ) {
      if (isOperationalActivityStarted(projected) && !isOperationalActivityStarted(duplicate)) {
        return state;
      }
      return {
        ...state,
        liveActivity: boundLiveActivity([
          { ...projected, retained: duplicate.retained === true || projected.retained === true },
          ...state.liveActivity.filter((_, index) => index !== duplicateIndex),
        ]),
        nextLiveActivitySequence: state.nextLiveActivitySequence + 1,
      };
    }
    if (
      sourceOverride === "replay" &&
      duplicate !== undefined &&
      duplicate.retained !== true
    ) {
      return {
        ...state,
        liveActivity: boundLiveActivity(
          state.liveActivity.map((event, index) =>
            index === duplicateIndex
              ? { ...event, retained: true }
              : event
          ),
        ),
      };
    }
    if (sourceOverride === undefined && duplicate?.source === "replay") {
      return {
        ...state,
        liveActivity: boundLiveActivity([
          { ...projected, retained: duplicate.retained === true },
          ...state.liveActivity.filter((_, index) => index !== duplicateIndex),
        ]),
        nextLiveActivitySequence: state.nextLiveActivitySequence + 1,
      };
    }
    return state;
  }
  if (isRepeatedPassiveState(state.liveActivity, projected)) return state;
  return {
    ...state,
    liveActivity: boundLiveActivity([projected, ...state.liveActivity]),
    nextLiveActivitySequence: state.nextLiveActivitySequence + 1,
  };
}

function sameLiveActivity(
  left: LiveAgentActivityEvent,
  right: LiveAgentActivityEvent,
): boolean {
  return left.kind === right.kind &&
    left.agent === right.agent &&
    left.agents.length === right.agents.length &&
    left.agents.every((agent, index) => agent === right.agents[index]) &&
    left.state === right.state &&
    left.summary === right.summary &&
    left.detail === right.detail &&
    left.correlationId === right.correlationId &&
    left.ts === right.ts &&
    left.source === right.source &&
    left.activityId === right.activityId &&
    left.operationalKind === right.operationalKind &&
    left.observationDomain === right.observationDomain;
}

function boundLiveActivity(
  events: readonly LiveAgentActivityEvent[],
): readonly LiveAgentActivityEvent[] {
  // Callers keep this collection newest-first, so one pass can preserve order and both caps.
  const bounded: LiveAgentActivityEvent[] = [];
  let operationalCount = 0;
  let otherCount = 0;
  for (const event of events) {
    if (event.operationalKind !== null) {
      if (operationalCount >= MAX_OPERATIONAL_ACTIVITY) continue;
      operationalCount += 1;
    } else {
      if (otherCount >= MAX_OTHER_LIVE_ACTIVITY) continue;
      otherCount += 1;
    }
    bounded.push(event);
  }
  return bounded;
}

function isRuntimeInitializationSnapshot(msg: AgentActivityMessage): boolean {
  return msg.type === "agent.state" &&
    (msg.state === "idle" || msg.state === "watching") &&
    msg.correlation_id === null &&
    msg.detail === "Runtime agent initialized" &&
    msg.source === "runtime-observed";
}

function isRepeatedPassiveState(
  events: readonly LiveAgentActivityEvent[],
  candidate: LiveAgentActivityEvent,
): boolean {
  if (
    candidate.kind !== "agent.state" ||
    candidate.activityId !== null ||
    (candidate.state !== "idle" && candidate.state !== "watching")
  ) return false;
  const previous = events.find((event) => event.agent === candidate.agent);
  return previous !== undefined &&
    previous.kind === candidate.kind &&
    previous.state === candidate.state &&
    previous.detail === candidate.detail &&
    previous.correlationId === candidate.correlationId &&
    previous.source === candidate.source;
}

function applyAgentState(
  state: AgentsState,
  msg: Extract<AgentActivityMessage, { type: "agent.state" }>,
): AgentsState {
  const prev = state.agents[msg.agent];
  if (prev === undefined) return state;
  const stateUnchanged = prev.observed &&
    prev.state === msg.state &&
    prev.correlationId === msg.correlation_id &&
    prev.detail === msg.detail;
  if (stateUnchanged) return state;
  const node: AgentNode = {
    name: msg.agent,
    layer: prev.layer,
    state: msg.state,
    observed: true,
    correlationId: msg.correlation_id,
    since: stateUnchanged ? prev.since : msg.ts,
    detail: msg.detail,
  };
  return { ...state, agents: { ...state.agents, [msg.agent]: node } };
}

function applyTicket(
  state: AgentsState,
  msg: Extract<AgentActivityMessage, { type: "incident.ticket" }>,
): AgentsState {
  const existing = state.incidents[msg.correlation_id];
  const rca = msg.rca ?? existing?.rca ?? null;
  const involved = [...(existing?.involved ?? []), ...msg.involved_agents].filter(
    (name, index, names) => state.agents[name] !== undefined && names.indexOf(name) === index,
  );
  if (
    existing !== undefined &&
    existing.ticketId === msg.ticket_id &&
    existing.title === msg.title &&
    existing.severity === msg.severity &&
    existing.status === msg.status &&
    existing.involved.length === involved.length &&
    existing.involved.every((agent, index) => agent === involved[index]) &&
    existing.rca === rca &&
    existing.updatedAt === msg.ts
  ) return state;
  const incident: Incident = {
    correlationId: msg.correlation_id,
    ticketId: msg.ticket_id,
    title: msg.title,
    severity: msg.severity,
    status: msg.status,
    involved,
    rca,
    turns: existing?.turns ?? [],
    updatedAt: msg.ts,
  };
  const isNew = existing === undefined;
  const incidentOrder = isNew
    ? [msg.correlation_id, ...state.incidentOrder].slice(0, MAX_INCIDENTS)
    : state.incidentOrder;
  const incidents = { ...state.incidents, [msg.correlation_id]: incident };
  // Drop incidents that fell off the order cap.
  if (isNew) {
    for (const id of Object.keys(incidents)) {
      if (!incidentOrder.includes(id)) delete incidents[id];
    }
  }
  return { ...state, incidents, incidentOrder };
}

function applyTurn(
  state: AgentsState,
  msg: Extract<AgentActivityMessage, { type: "conversation.turn" }>,
): AgentsState {
  const existing = state.incidents[msg.correlation_id];
  const participants = [msg.from_agent, msg.to_agent].filter(
    (name, index, names) => state.agents[name] !== undefined && names.indexOf(name) === index,
  );
  if (existing === undefined) {
    // A turn can arrive before its ticket in a lossy stream; seed a stub.
    const stub: Incident = {
      correlationId: msg.correlation_id,
      ticketId: "",
      title: "(incident forming)",
      severity: "unknown",
      status: "open",
      involved: participants,
      rca: null,
      turns: [msg],
      updatedAt: msg.ts,
    };
    const incidentOrder = [msg.correlation_id, ...state.incidentOrder].slice(0, MAX_INCIDENTS);
    return {
      ...state,
      incidents: Object.fromEntries(
        Object.entries({ ...state.incidents, [msg.correlation_id]: stub })
          .filter(([id]) => incidentOrder.includes(id)),
      ),
      incidentOrder,
    };
  }
  if (existing.turns.some((turn) => sameConversationTurn(turn, msg))) {
    return state;
  }
  const incident: Incident = {
    ...existing,
    involved: [...existing.involved, ...participants].filter(
      (name, index, names) => names.indexOf(name) === index,
    ),
    turns: [...existing.turns, msg].slice(-MAX_INCIDENT_TURNS),
    updatedAt: msg.ts,
  };
  return { ...state, incidents: { ...state.incidents, [msg.correlation_id]: incident } };
}

function sameConversationTurn(
  left: ConversationTurnMessage,
  right: ConversationTurnMessage,
): boolean {
  return left.correlation_id === right.correlation_id &&
    left.from_agent === right.from_agent &&
    left.to_agent === right.to_agent &&
    left.kind === right.kind &&
    left.text === right.text &&
    left.ts === right.ts &&
    left.source === right.source;
}

function applyOperationalActivity(
  state: AgentsState,
  msg: Extract<AgentActivityMessage, { type: "agent.operational-activity" }>,
): AgentsState {
  const previous = state.agents[msg.owner_agent];
  const next = operationalAgentNode(previous, msg);
  if (next === null) return state;
  if (
    previous !== undefined &&
    previous.state === next.state &&
    previous.observed === next.observed &&
    previous.correlationId === next.correlationId &&
    previous.since === next.since &&
    previous.detail === next.detail
  ) return state;
  return {
    ...state,
    agents: {
      ...state.agents,
      [msg.owner_agent]: next,
    },
  };
}

function operationalAgentNode(
  previous: AgentNode | undefined,
  msg: Extract<AgentActivityMessage, { type: "agent.operational-activity" }>,
): AgentNode | null {
  if (previous === undefined) return null;
  if (previous.since && new Date(previous.since).getTime() > new Date(msg.observed_at).getTime()) {
    return null;
  }
  const activeState: AgentStatus = msg.kind === "inventory.scan" ? "collecting" : "analyzing";
  return {
    ...previous,
    state: msg.status === "started" ? activeState : "watching",
    observed: true,
    correlationId: msg.status === "started" ? msg.correlation_id : null,
    since: msg.observed_at,
    detail: `${msg.kind} ${msg.status} (${msg.producer})`,
  };
}

export type AgentsAction =
  | { readonly kind: "message"; readonly msg: AgentActivityMessage }
  | { readonly kind: "messages"; readonly messages: readonly AgentActivityMessage[] }
  | { readonly kind: "hydrate"; readonly incidents: readonly IncidentSummary[] }
  | {
    readonly kind: "hydrate-activity";
    readonly activities: readonly AgentOperationalActivityMessage[];
  }
  | { readonly kind: "reset" };

function hydrateOperationalActivity(
  state: AgentsState,
  activities: readonly AgentOperationalActivityMessage[],
): AgentsState {
  const agents = { ...state.agents };
  const liveActivity = [...state.liveActivity];
  const activityIndexes = new Map<string, number>();
  liveActivity.forEach((event, index) => {
    if (event.activityId !== null && !activityIndexes.has(event.activityId)) {
      activityIndexes.set(event.activityId, index);
    }
    const instanceKey = operationalActivityInstanceKey(event.activityId, event.operationalKind);
    if (instanceKey !== null && !activityIndexes.has(instanceKey)) {
      activityIndexes.set(instanceKey, index);
    }
  });
  let nextSequence = state.nextLiveActivitySequence;

  for (const message of [...activities].reverse()) {
    const projected = projectLiveActivity(message, nextSequence, "replay");
    if (projected !== null && projected.activityId !== null) {
      const instanceKey = operationalActivityInstanceKey(
        projected.activityId,
        projected.operationalKind,
      );
      const duplicateIndex =
        activityIndexes.get(projected.activityId) ??
        (instanceKey !== null ? activityIndexes.get(instanceKey) : undefined);
      if (duplicateIndex === undefined) {
        activityIndexes.set(projected.activityId, liveActivity.length);
        if (instanceKey !== null) activityIndexes.set(instanceKey, liveActivity.length);
        liveActivity.push(projected);
        nextSequence += 1;
      } else {
        const duplicate = liveActivity[duplicateIndex];
        if (duplicate !== undefined) {
          if (isOperationalActivityStarted(duplicate) && !isOperationalActivityStarted(projected)) {
            liveActivity[duplicateIndex] = {
              ...projected,
              sequence: duplicate.sequence,
              source: duplicate.source,
              retained: true,
            };
            activityIndexes.set(projected.activityId, duplicateIndex);
          } else if (duplicate.retained !== true) {
            liveActivity[duplicateIndex] = { ...duplicate, retained: true };
          }
        }
      }
    }
    const nextAgent = operationalAgentNode(agents[message.owner_agent], message);
    if (nextAgent !== null) agents[message.owner_agent] = nextAgent;
  }

  liveActivity.sort((left, right) => right.sequence - left.sequence);
  return {
    ...state,
    agents,
    liveActivity: boundLiveActivity(liveActivity),
    nextLiveActivitySequence: nextSequence,
  };
}

function hydrateIncidents(
  state: AgentsState,
  summaries: readonly IncidentSummary[],
): AgentsState {
  const incidents = { ...state.incidents };
  for (const summary of summaries) {
    const existing = incidents[summary.correlation_id];
    if (
      existing &&
      new Date(existing.updatedAt).getTime() > new Date(summary.last_updated_at).getTime()
    ) continue;
    incidents[summary.correlation_id] = {
      correlationId: summary.correlation_id,
      ticketId:
        summary.ticket_id ??
        summary.incident_number ??
        summary.incident_id ??
        `INC-${summary.correlation_id}`,
      title: summary.title,
      severity: summary.severity,
      status: summary.status === "in_progress" ? "investigating" : summary.status,
      involved: summary.involved_agents,
      rca: existing?.rca ?? null,
      turns: existing?.turns ?? [],
      updatedAt: summary.last_updated_at,
    };
  }
  const agents = { ...state.agents };
  const awaitingApproval = summaries.find(
    (summary) =>
      summary.disposition === "awaiting_hil" &&
      summary.status !== "resolved" &&
      summary.involved_agents.includes("Var"),
  );
  const currentVar = agents.Var;
  if (
    awaitingApproval &&
    currentVar &&
    new Date(currentVar.since || 0).getTime() <=
      new Date(awaitingApproval.last_updated_at).getTime()
  ) {
    agents.Var = {
      ...currentVar,
      state: "approving",
      observed: true,
      correlationId: awaitingApproval.correlation_id,
      since: awaitingApproval.last_updated_at,
      detail: "awaiting human approval",
    };
  }
  const incidentOrder = [
    ...summaries.map((summary) => summary.correlation_id),
    ...state.incidentOrder,
  ].filter((id, index, all) => all.indexOf(id) === index).slice(0, MAX_INCIDENTS);
  return {
    ...state,
    agents,
    incidents: Object.fromEntries(
      Object.entries(incidents).filter(([id]) => incidentOrder.includes(id)),
    ),
    incidentOrder,
  };
}

export function reducer(state: AgentsState, action: AgentsAction): AgentsState {
  if (action.kind === "reset") return makeInitialState();
  if (action.kind === "hydrate") return hydrateIncidents(state, action.incidents);
  if (action.kind === "hydrate-activity") {
    return hydrateOperationalActivity(state, action.activities);
  }
  if (action.kind === "messages") {
    return action.messages.reduce(
      (current, msg) => reduceAgentMessage(current, msg),
      state,
    );
  }
  return reduceAgentMessage(state, action.msg);
}

function reduceAgentMessage(
  state: AgentsState,
  msg: AgentActivityMessage,
): AgentsState {
  if (
    msg.type === "conversation.turn" &&
    state.incidents[msg.correlation_id]?.turns.some(
      (turn) => sameConversationTurn(turn, msg),
    )
  ) return state;
  const next = recordLiveActivity(state, msg);
  switch (msg.type) {
    case "agent.state":
      return applyAgentState(next, msg);
    case "incident.ticket":
      return applyTicket(next, msg);
    case "conversation.turn":
      return applyTurn(next, msg);
    case "agent.operational-activity":
      return applyOperationalActivity(next, msg);
    default:
      return next;
  }
}

/** Count of agents currently engaged (not idle/watching). */
export function activeAgentCount(state: AgentsState): number {
  return Object.values(state.agents).filter(
    (a) => a.state !== "idle" && a.state !== "watching",
  ).length;
}

export function currentRuntimeCount(streamOpen: boolean, count: number): number | null {
  return streamOpen ? count : null;
}

/** True when an agent is actively working (not resting or merely watching). */
export function isEngaged(node: AgentNode): boolean {
  return node.state !== "idle" && node.state !== "watching";
}

export function liveActivityForAgent(
  events: readonly LiveAgentActivityEvent[],
  agent: string | null,
): readonly LiveAgentActivityEvent[] {
  return agent === null ? events : events.filter((event) => event.agents.includes(agent));
}

export function isLiveWorkActivity(event: LiveAgentActivityEvent): boolean {
  return event.kind !== "agent.state" || (
    event.state !== "idle" && event.state !== "watching"
  );
}

/**
 * A one-line, human-readable description of what an agent doing `state`
 * is working on. Used by the constellation hover card so an operator can
 * tell collecting from analyzing from executing at a glance.
 */
export const STATE_TASK: Readonly<Record<AgentStatus, string>> = {
  idle: "Resting - no active work",
  watching: "On standby watch, sensing signals",
  collecting: "Ingesting and correlating signals for an event",
  analyzing: "Root-cause reasoning on the incident",
  deciding: "Issuing a verdict at the risk gate",
  executing: "Applying an approved remediation",
  approving: "Reviewing a human-in-the-loop approval",
  auditing: "Writing the append-only audit record",
};

/** One cluster of agents currently co-engaged on the same incident. */
export interface EngagedGroup {
  readonly correlationId: string;
  /** Engaged agent names, sorted for a stable render order. */
  readonly agents: readonly string[];
  /** The incident they collaborate on, when its ticket has arrived. */
  readonly incident: Incident | null;
}

/**
 * Group every currently-engaged agent by the incident (`correlationId`)
 * it is working on. This is the source of truth for the constellation's
 * connection lines: each returned group becomes one set of links tying
 * the collaborating agents to a single ticket, so an operator can see
 * *who is working on which ticket with whom* at a glance.
 *
 * Agents that are idle, merely watching, or not attached to any
 * correlation id are excluded. Groups are returned newest-incident-first
 * (by incident order) with unknown incidents last, so colours stay stable.
 */
export function engagedGroups(state: AgentsState): EngagedGroup[] {
  const byCorr = new Map<string, string[]>();
  for (const node of Object.values(state.agents)) {
    if (!isEngaged(node) || node.correlationId === null) continue;
    const arr = byCorr.get(node.correlationId) ?? [];
    arr.push(node.name);
    byCorr.set(node.correlationId, arr);
  }
  const order = (id: string): number => {
    const idx = state.incidentOrder.indexOf(id);
    return idx === -1 ? Number.MAX_SAFE_INTEGER : idx;
  };
  return [...byCorr.entries()]
    .map(([correlationId, agents]) => ({
      correlationId,
      agents: [...agents].sort(),
      incident: state.incidents[correlationId] ?? null,
    }))
    .sort((a, b) => order(a.correlationId) - order(b.correlationId));
}

/** Role card for one agent: its title, one-line duty, and reporting line. */
export interface AgentRole {
  readonly title: string;
  readonly summary: string;
  /** Manager in the org chart, or null for the top (Odin). */
  readonly reportsTo: string | null;
  /** True for a staff agent (dotted line to Odin, off the operations line). */
  readonly staff: boolean;
}

/**
 * The fixed pantheon org chart (see docs/roadmap/agents/agent-pantheon.md
 * § 2). Two lines report to Odin - Thor (operations) and Forseti
 * (judgment); four governance staff report as staff (dotted) to Odin;
 * recovery/approval/narration sit under Thor and sensing/domain sit under
 * Forseti. Fork-locked upstream, so a static map is safe.
 */
export const AGENT_ROLE: Readonly<Record<string, AgentRole>> = {
  Odin: {
    title: "Master Planner",
    summary: "Cross-vertical arbitration; final tie-breaker before a verdict is finalized.",
    reportsTo: null,
    staff: false,
  },
  Thor: {
    title: "Responder",
    summary: "Dispatches verdicts and is the sole privileged executor; never judges.",
    reportsTo: "Odin",
    staff: false,
  },
  Forseti: {
    title: "Judge",
    summary: "Issues the verdict (auto / hil / deny) after cross-check, verifier, grounding.",
    reportsTo: "Odin",
    staff: false,
  },
  Vidar: {
    title: "Recovery",
    summary: "Rollback and disaster-recovery failover principal.",
    reportsTo: "Thor",
    staff: false,
  },
  Bragi: {
    title: "Narrator",
    summary: "Conversational-port translator only; never calls an executor directly.",
    reportsTo: "Thor",
    staff: false,
  },
  Var: {
    title: "Approver",
    summary: "Human-in-the-loop approval principal; stays distinct from Thor.",
    reportsTo: "Thor",
    staff: false,
  },
  Huginn: {
    title: "Event Collector",
    summary: "Owns real-time resource discovery ingress and normalizes events; cloud I/O stays in adapters.",
    reportsTo: "Forseti",
    staff: false,
  },
  Heimdall: {
    title: "Observer",
    summary: "Monitors discovery freshness and coverage, then correlates signals into findings.",
    reportsTo: "Forseti",
    staff: false,
  },
  Njord: {
    title: "Cost",
    summary: "Cost / FinOps domain specialist; advises Forseti, does not execute.",
    reportsTo: "Forseti",
    staff: false,
  },
  Freyr: {
    title: "Capacity",
    summary: "Capacity / forecast domain specialist; advises Forseti, does not execute.",
    reportsTo: "Forseti",
    staff: false,
  },
  Loki: {
    title: "Chaos",
    summary: "Chaos / resilience specialist; schedules experiments, advises Forseti.",
    reportsTo: "Forseti",
    staff: false,
  },
  Mimir: {
    title: "Rule Steward",
    summary: "Owns the rule catalog; grounds Forseti's judgments in current rules.",
    reportsTo: "Odin",
    staff: true,
  },
  Muninn: {
    title: "Memory",
    summary: "Memory / context store; supplies prior-incident context to Forseti and Bragi.",
    reportsTo: "Odin",
    staff: true,
  },
  Saga: {
    title: "Auditor",
    summary: "Append-only audit of every terminal state; materializes handoffs.",
    reportsTo: "Odin",
    staff: true,
  },
  Norns: {
    title: "Learner",
    summary: "Learns from audited outcomes and proposes rule revisions to Mimir.",
    reportsTo: "Odin",
    staff: true,
  },
};

export interface AgentContract {
  readonly owns: readonly string[];
  readonly hotPathLlm?: boolean;
  readonly offPathLlm?: boolean;
  readonly hardDependency?: boolean;
}

/** Fixed ownership and safety boundaries projected by the Fleet details view. */
export const AGENT_CONTRACT: Readonly<Record<string, AgentContract>> = {
  Odin: { owns: ["ArbitrationDecision"] },
  Thor: { owns: ["ActionRun"] },
  Forseti: {
    owns: ["Verdict", "SecurityEvent", "ArbitrationRequest"],
    hotPathLlm: true,
  },
  Huginn: { owns: ["Event"] },
  Heimdall: { owns: ["Anomaly", "Drift", "Forecast", "ForecastOutcome"] },
  Vidar: { owns: ["Rollback"], hardDependency: true },
  Var: { owns: ["Approval"] },
  Bragi: { owns: ["Conversation", "Turn", "UserPreference"], hotPathLlm: true },
  Saga: { owns: ["AuditEntry", "Issue"], hardDependency: true },
  Mimir: { owns: ["Rule", "Policy"] },
  Muninn: { owns: ["StateSnapshot", "ContextIndex"] },
  Norns: { owns: ["RuleCandidate", "Pattern"], offPathLlm: true },
  Njord: { owns: ["CostAnomaly"] },
  Freyr: { owns: ["CapacityForecast"] },
  Loki: { owns: ["ChaosExperiment", "ResilienceScore"] },
};

/** One manager and its direct reports in the org-chart layout. */
export interface OrgLine {
  readonly manager: string;
  readonly reports: readonly string[];
}

/**
 * The org-chart layout skeleton: the root, the two operations/judgment
 * lines under it, and the staff cluster. Drives the hierarchical
 * "Org chart" view and the reporting-line overlay.
 */
export const ORG_CHART: {
  readonly root: string;
  readonly lines: readonly OrgLine[];
  readonly staff: readonly string[];
} = {
  root: "Odin",
  lines: [
    { manager: "Thor", reports: ["Vidar", "Bragi", "Var"] },
    { manager: "Forseti", reports: ["Huginn", "Heimdall", "Njord", "Freyr", "Loki"] },
  ],
  staff: ["Mimir", "Muninn", "Saga", "Norns"],
};

/**
 * Every incident (newest first) an agent participates in - the ticket lists
 * the agent in `involved_agents`. Powers the "click an agent to see its
 * events" focus panel.
 */
export function incidentsForAgent(state: AgentsState, agent: string): Incident[] {
  return state.incidentOrder
    .map((id) => state.incidents[id])
    .filter((inc): inc is Incident => inc !== undefined && inc.involved.includes(agent));
}

export function completedHandlerCountForAgent(state: AgentsState, agent: string): number {
  let count = 0;
  for (const event of state.liveActivity) {
    if (
      (event.agent === agent || event.agents.includes(agent)) &&
      (event.activityPhase === "completed" || event.operationalKind !== null)
    ) {
      count += 1;
    }
  }
  return count;
}

export function lastHandlerDurationMsForAgent(
  state: AgentsState,
  agent: string,
): number | null {
  for (const event of state.liveActivity) {
    if (
      (event.agent === agent || event.agents.includes(agent)) &&
      typeof event.durationMs === "number" &&
      Number.isFinite(event.durationMs)
    ) {
      return event.durationMs;
    }
  }
  return null;
}

export function recentlyCompletedAgents(
  state: AgentsState,
  withinMs = 5_000,
  now = Date.now(),
): readonly string[] {
  const cutoff = now - Math.max(0, withinMs);
  const recent = new Set<string>();
  for (const event of state.liveActivity) {
    if (event.activityPhase !== "completed" && event.operationalKind === null) continue;
    const completedMs = Date.parse(event.completedAt ?? event.ts);
    if (!Number.isFinite(completedMs) || completedMs < cutoff || completedMs > now) continue;
    for (const agent of event.agents.length > 0 ? event.agents : [event.agent]) {
      if (_LAYER_OF[agent] !== undefined) recent.add(agent);
    }
  }
  return [...recent].sort((left, right) => left.localeCompare(right));
}

export function agentActivitySummary(
  state: AgentsState,
  agent: string,
): {
  readonly incidentsCount: number;
  readonly completedHandlerCount: number;
  readonly lastDurationMs: number | null;
} {
  return {
    incidentsCount: incidentsForAgent(state, agent).length,
    completedHandlerCount: completedHandlerCountForAgent(state, agent),
    lastDurationMs: lastHandlerDurationMsForAgent(state, agent),
  };
}

/**
 * Build the grounding context injected into the deck when an operator starts
 * a conversation about one agent. It summarizes the agent's role, live state,
 * and recent incidents (newest first) so the narrator can answer questions
 * about "what has this agent been doing" immediately, grounded in real
 * activity. English (L0 pipeline); `incidents` is expected to already be
 * scoped to this agent (see {@link incidentsForAgent}).
 */
export function agentChatContext(node: AgentNode, incidents: readonly Incident[]): string {
  const role = AGENT_ROLE[node.name];
  const lines: string[] = [];
  lines.push(
    `Context for a conversation about the FDAI agent ${node.name}` +
      (role ? ` (${role.title})` : "") +
      ".",
  );
  if (role) {
    lines.push(`Role: ${role.summary}`);
    if (role.reportsTo) {
      lines.push(`Reports to ${role.reportsTo}${role.staff ? " (staff)" : ""}.`);
    }
  }
  const task = STATE_TASK[node.state] ?? node.state;
  lines.push(`Current state: ${node.state} - ${task}.`);
  if (incidents.length === 0) {
    lines.push(`${node.name} has not participated in any incident yet.`);
  } else {
    lines.push(`Recent incidents ${node.name} worked (newest first):`);
    for (const inc of incidents.slice(0, 6)) {
      const ticket = inc.ticketId || inc.correlationId;
      const rca = inc.rca ? ` - RCA: ${inc.rca}` : "";
      lines.push(`- ${ticket} (${inc.status}, ${inc.severity}) ${inc.title}${rca}`);
    }
  }
  lines.push(
    `Answer the operator's questions about what ${node.name} has been doing, ` +
      "grounded in this activity.",
  );
  return lines.join("\n");
}

/** Build the concise opening report shown for an agent-scoped conversation. */
export function agentConversationBriefing(
  node: AgentNode,
  incidents: readonly Incident[],
): string {
  const role = AGENT_ROLE[node.name];
  const currentWork = node.detail?.trim() || (node.observed
    ? STATE_TASK[node.state] || node.state
    : "Unavailable without a runtime signal");
  const activeIncident = node.correlationId
    ? incidents.find((incident) => incident.correlationId === node.correlationId)
    : undefined;
  const lines = [
    `**${node.observed
      ? `${node.name} is ${node.state}`
      : `${node.name} has no current runtime signal`}.**`,
    ...(role ? [role.summary] : []),
    `**Current work:** ${currentWork}.`,
  ];
  if (activeIncident) {
    lines.push(
      `**Active incident:** ${activeIncident.title} ` +
        `(${activeIncident.status}, ${activeIncident.severity}).`,
    );
  } else if (node.correlationId) {
    lines.push("**Active incident:** Linked, but its summary is not in the retained stream.");
  } else {
    lines.push("**Active incident:** None linked in the current runtime state.");
  }

  if (incidents.length === 0) {
    lines.push("**Recent activity:** No incident participation observed.");
  } else {
    const counts = new Map<string, number>();
    for (const incident of incidents) {
      counts.set(incident.status, (counts.get(incident.status) ?? 0) + 1);
    }
    const statuses = [...counts]
      .map(([status, count]) => `${count} ${status}`)
      .join(", ");
    const highSeverity = incidents.filter((incident) => incident.severity === "high").length;
    const severity = highSeverity > 0 ? `; ${highSeverity} high severity` : "";
    lines.push(
      `**Recent activity:** ${incidents.length} incident${incidents.length === 1 ? "" : "s"} ` +
        `- ${statuses}${severity}.`,
    );
  }

  lines.push(`**Evidence:** ${node.observed ? "Runtime observed" : "No runtime signal observed"}.`);
  return lines.join("\n");
}
