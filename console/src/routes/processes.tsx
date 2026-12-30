// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useReducer, useState } from "preact/hooks";
import type { OperatorApiClient } from "../api";
import {
  AsyncBoundary,
  EmptyState,
  PageHeader,
  type AsyncState,
  type PillKind,
} from "../components/ui";
import { StatusBadge, type BadgeTone } from "../components/status-badge";
import { Tooltip } from "../components/tooltip";
import { usePublishViewContext } from "../deck/context";
import { TERMS, composeGlossary } from "../deck/glossary";
import {
  currentRoute,
  replaceRouteState,
  ROUTE_STATE_EVENT,
  routeHref,
} from "../router";
import { formatConsoleTimestamp } from "../time-format";
import { ProcessWidget, RenderedRegion } from "./process-view-renderer";
import { schedulerRunsText } from "./scheduler-runs.i18n";
import { SchedulerRunsRoute } from "./scheduler-runs";
import {
  decodeProcessList,
  decodeProcessJournal,
  decodeRenderedProcessView,
    assertProcessDetailSelection,
    displayValue,
    INITIAL_PROCESS_REFRESH,
    type ProcessDetailData,
    type ProcessEvent,
    type InvestigationRoom as InvestigationRoomData,
    type PlanningRoom as PlanningRoomData,
  defaultProcessId,
  processHref,
  processRouteHref,
  processEventHref,
  processIdFromHash,
  processListFailure,
  processTone,
  reduceProcessRefresh,
  type ProcessListResponse,
  type ProcessSummary,
  type RenderedProcessView,
} from "./processes.model";
import { ProcessControlPanel } from "./process-control-panel";
import { t } from "./i18n/processes";
import type { ConsoleDataMode } from "../console-data-mode";
import { humanizeName } from "./workflow-builder.helpers";
import { statusLabel } from "./i18n/workflow";
import "./processes.css";

interface Props {
  readonly client: OperatorApiClient;
  readonly dataMode: ConsoleDataMode;
}

interface LoadedProcessList {
  readonly response: ProcessListResponse;
  readonly generation: number;
}

export function processViewAriaControls(
  view: "workspace" | "provenance",
  activeView: "workspace" | "provenance",
  listReady: boolean,
): string | undefined {
  return listReady && activeView === view ? `process-${view}-panel` : undefined;
}

export function processSchedulerRunsHref(dataMode: ConsoleDataMode): string {
  return routeHref("scheduler-runs", {
    params: { data: dataMode === "sample" ? "sample" : null },
  });
}

export function ProcessesRoute({ client, dataMode }: Props) {
  if (currentRoute().segments[0] === "scheduler-runs") {
    return <SchedulerRunsRoute client={client} dataMode={dataMode} />;
  }
  return <ProcessRuntimeRoute client={client} dataMode={dataMode} />;
}

function ProcessRuntimeRoute({ client, dataMode }: Props) {
  const [listState, setListState] = useState<AsyncState<LoadedProcessList>>({ status: "loading" });
  const [selectedId, setSelectedId] = useState<string | null>(() => currentRoute().segments[0] ?? null);
  const [detailState, setDetailState] = useState<AsyncState<ProcessDetailData>>({ status: "idle" });
  const [refreshCycle, dispatchRefresh] = useReducer(reduceProcessRefresh, INITIAL_PROCESS_REFRESH);
  const [activeView, setActiveView] = useState<"workspace" | "provenance">("workspace");

  useEffect(() => {
    const sync = () => setSelectedId(currentRoute().segments[0] ?? null);
    window.addEventListener("popstate", sync);
    window.addEventListener("fdai:route-changed", sync);
    window.addEventListener(ROUTE_STATE_EVENT, sync);
    return () => {
      window.removeEventListener("popstate", sync);
      window.removeEventListener("fdai:route-changed", sync);
      window.removeEventListener(ROUTE_STATE_EVENT, sync);
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    setListState({ status: "loading" });
    setDetailState({ status: "idle" });
    client.panel<unknown>("/views/process").then(
      (payload) => {
        if (cancelled) return;
        let data: ProcessListResponse;
        try {
          data = decodeProcessList(payload);
        } catch (error) {
          setListState(processListFailure(error));
          dispatchRefresh({ type: "finish", generation: refreshCycle.generation });
          return;
        }
        setListState({
          status: "ready",
          data: { response: data, generation: refreshCycle.generation },
        });
        const defaultId = currentRoute().segments[0] ?? defaultProcessId(data.items, "");
        if (!currentRoute().segments[0] && defaultId) {
          replaceRouteState(processRouteHref(defaultId, dataMode));
          setSelectedId(defaultId);
        } else if (!defaultId) {
          dispatchRefresh({ type: "finish", generation: refreshCycle.generation });
        }
      },
      (error: unknown) => {
        if (cancelled) return;
        setListState(processListFailure(error));
        dispatchRefresh({ type: "finish", generation: refreshCycle.generation });
      },
    );
    return () => { cancelled = true; };
  }, [client, dataMode, refreshCycle.generation]);

  useEffect(() => {
    if (listState.status !== "ready") return;
    const generation = listState.data.generation;
    if (!selectedId) {
      setDetailState({ status: "idle" });
      dispatchRefresh({ type: "finish", generation });
      return;
    }
    let cancelled = false;
    setDetailState({ status: "loading" });
    const encodedId = encodeURIComponent(selectedId);
    void (async () => {
      try {
        const journalPayload = await client.panel<unknown>(`/views/process/${encodedId}/events`);
        const journal = decodeProcessJournal(journalPayload);
        const viewPayload = journal.process.has_view
          ? await client.panel<unknown>(`/views/process/${encodedId}`)
          : null;
        const view = viewPayload === null ? null : decodeRenderedProcessView(viewPayload);
        assertProcessDetailSelection(selectedId, journal, view);
        if (!cancelled) {
          setDetailState({
            status: "ready",
            data: {
              journal,
              view,
            },
          });
        }
      } catch (error) {
        if (!cancelled) {
          setDetailState({ status: "error", message: error instanceof Error ? error.message : String(error) });
        }
      } finally {
        if (!cancelled) dispatchRefresh({ type: "finish", generation });
      }
    })();
    return () => { cancelled = true; };
  }, [client, selectedId, listState]);

  return (
    <div class="stack process-route">
      <PageHeader
        title={t("route.processes")}
        subtitle={t("processesView.subtitle")}
      />
      <div class="process-toolbar">
        <div class="process-view-switch" role="group" aria-label={t("processesView.views")}>
          {(["workspace", "provenance"] as const).map((view) => (
            <button
              key={view}
              type="button"
              class="btn btn-small"
              aria-pressed={activeView === view}
              aria-controls={processViewAriaControls(view, activeView, listState.status === "ready")}
              onClick={() => setActiveView(view)}
            >
              {t(`processesView.${view}`)}
            </button>
          ))}
        </div>
        <div class="process-toolbar-actions">
          <a class="btn btn-small" href={processSchedulerRunsHref(dataMode)}>
            {schedulerRunsText("title")}
          </a>
          <button
            type="button"
            class="btn btn-small"
            disabled={refreshCycle.refreshing || listState.status === "loading" || detailState.status === "loading"}
            aria-busy={refreshCycle.refreshing}
            onClick={() => dispatchRefresh({ type: "start" })}
          >
            {refreshCycle.refreshing ? t("processesView.refreshing") : t("processesView.refresh")}
          </button>
        </div>
      </div>
      <AsyncBoundary state={listState} resourceLabel={t("processesView.resourceLabel")}>
        {(data) => (
          <ProcessWorkspace
            processList={data.response}
            selectedId={selectedId}
            detailState={detailState}
            activeView={activeView}
            dataMode={dataMode}
          />
        )}
      </AsyncBoundary>
    </div>
  );
}

function ProcessWorkspace({ processList, selectedId, detailState, activeView, dataMode }: {
  readonly processList: ProcessListResponse;
  readonly selectedId: string | null;
  readonly detailState: AsyncState<ProcessDetailData>;
  readonly activeView: "workspace" | "provenance";
  readonly dataMode: ConsoleDataMode;
}) {
  const processes = processList.items;
  const selected = processes.find((item) => item.id === selectedId) ?? null;
  usePublishViewContext(
    () => ({
      routeId: "processes",
      routeLabel: t("route.processes"),
      purpose: t("processesView.viewPurpose"),
      glossary: composeGlossary([TERMS.process, TERMS.viewSpec]),
      headline: selected
        ? t("processesView.viewHeadlineSelected", { count: processes.length, workflow: selected.workflow_ref, status: selected.status })
        : t("processesView.viewHeadline", { count: processes.length }),
      capturedAt: selected?.updated_at ?? new Date().toISOString(),
      facts: [
        { key: "process_count", value: processes.length, group: "process" },
        { key: "source", value: processList.source, group: "process" },
        { key: "synthetic", value: processList.synthetic, group: "process" },
        { key: "durable", value: processList.durable, group: "process" },
        { key: "principal_scoped", value: processList.principal_scoped, group: "process" },
        { key: "selected", value: selected?.id ?? "-", group: "process" },
        { key: "status", value: selected?.status ?? "-", group: "process" },
      ],
      records: {
        processes: processes.map((process) => ({
          id: process.id,
          workflow_ref: process.workflow_ref,
          workflow_version: process.workflow_version,
          status: process.status,
          current_step: process.current_step,
          target_resource_id: process.target_resource_id,
          updated_at: process.updated_at,
          has_view: process.has_view,
        })),
      },
    }),
    [processList, processes, selected],
  );
  const hasRenderableProcess = processes.some((process) => process.has_view);
  return (
    <div class="stack process-status-workspace">
      {processList.synthetic === true ? (
        <details class="process-sample-note">
          <summary>{t("processesView.sampleTitle")}</summary>
          <p>{t("processesView.sampleBody")}</p>
        </details>
      ) : null}
      <ProcessStatusSummary processes={processes} />
      <section id="process-workspace-panel" hidden={activeView !== "workspace"} aria-labelledby="process-workspace-title">
        <header class="process-workspace-heading">
          <h3 id="process-workspace-title">{t("processesView.workspaceTitle")}</h3>
          <p class="muted">{t("processesView.workspaceBody")}</p>
        </header>
        {processes.length === 0 ? (
          <EmptyState title={t("processesView.emptyTitle")} body={t("processesView.emptyBody")} />
        ) : (
          <div class="process-workspace">
            <aside class="process-list" aria-label={t("processesView.listLabel")}>
              <h4>{t("processesView.listLabel")}</h4>
              <div class="process-list-items">
                {processes.map((process) => (
                  <a
                    key={process.id}
                    href={processRouteHref(process.id, dataMode)}
                    class={`process-list-entry ${process.id === selectedId ? "is-active" : ""}`}
                    aria-current={process.id === selectedId ? "page" : undefined}
                  >
                    <ProcessListLabel process={process} />
                  </a>
                ))}
              </div>
            </aside>
            <section class="process-view-stage">
              <AsyncBoundary state={detailState} resourceLabel={t("processesView.detailResourceLabel")} idle={<p class="muted">{hasRenderableProcess ? t("processesView.select") : t("processesView.selectJournal")}</p>}>
                {(detail) => <ProcessDetail key={detail.journal.process.id} detail={detail} />}
              </AsyncBoundary>
            </section>
          </div>
        )}
      </section>
      <section id="process-provenance-panel" hidden={activeView !== "provenance"} aria-labelledby="process-provenance-title">
        <header class="process-workspace-heading">
          <h3 id="process-provenance-title">{t("processesView.provenanceLabel")}</h3>
        </header>
        <dl class="process-provenance">
          <div><dt>{t("processesView.source")}</dt><dd>{processList.source}</dd></div>
          <div><dt>{t("processesView.evidence")}</dt><dd>
            {processList.synthetic === true ? t("processesView.synthetic") : processList.synthetic === false ? t("processesView.observed") : t("processesView.unknown")}
          </dd></div>
          <div><dt>{t("processesView.storage")}</dt><dd>
            {processList.durable === true ? t("processesView.durable") : processList.durable === false ? t("processesView.volatile") : t("processesView.unknown")}
          </dd></div>
          <div><dt>{t("processesView.principalScope")}</dt><dd>{t("processesView.principalScoped")}</dd></div>
        </dl>
      </section>
    </div>
  );
}

function ProcessListLabel({ process }: {
  readonly process: ProcessSummary;
}) {
  return (
    <>
      <div>
        <strong>{humanizeName(process.workflow_ref)}</strong>
        <small>{t("processesView.runSummary", {
          target: process.target_resource_id,
          step: process.current_step || t("processesView.terminal"),
          status: statusLabel(process.status),
        })}</small>
      </div>
    </>
  );
}

function ProcessStatusSummary({ processes }: { readonly processes: readonly ProcessSummary[] }) {
  const active = processes.filter((process) => ["pending", "running", "waiting", "compensating"].includes(process.status)).length;
  const failed = processes.filter((process) => ["failed", "cancelled", "timed_out"].includes(process.status)).length;
  const completed = processes.length - active - failed;
  return (
    <dl class="process-status-summary" aria-label={t("processesView.summaryLabel")}>
      <div><dt>{t("processesView.summaryRuns")}</dt><dd><strong>{processes.length}</strong><small>{t("processesView.loadedOnly")}</small></dd></div>
      <div><dt>{t("processesView.summaryActive")}</dt><dd><strong>{active}</strong><small>{t("processesView.activeHint")}</small></dd></div>
      <div><dt>{t("processesView.summaryCompleted")}</dt><dd><strong>{completed}</strong><small>{t("processesView.completedHint")}</small></dd></div>
      <div><dt>{t("processesView.summaryFailed")}</dt><dd><strong>{failed}</strong><small>{t("processesView.failedHint")}</small></dd></div>
    </dl>
  );
}

function ProcessDetail({
  detail,
}: {
  readonly detail: ProcessDetailData;
}) {
  const { process, events } = detail.journal;
  return (
    <div class="process-detail">
      <header class="process-view-header">
        <h3>{humanizeName(process.workflow_ref)}</h3>
      </header>
      <div class="process-detail-body">
        <p class="muted">{t("processesView.runSummary", {
          target: process.target_resource_id,
          step: process.current_step || t("processesView.terminal"),
          status: statusLabel(process.status),
        })}</p>
        <dl class="process-runtime-meta">
          <div><dt>{t("processesView.process")}</dt><dd><code>{process.id}</code></dd></div>
          <div><dt>{t("processesView.workflow")}</dt><dd><code>{process.workflow_ref}@{process.workflow_version}</code></dd></div>
          <div><dt>{t("processesView.target")}</dt><dd><code>{process.target_resource_id}</code></dd></div>
          <div><dt>{t("processesView.state")}</dt><dd><StatusBadge tone={pillKindToBadgeTone(processTone(process.status))} label={statusLabel(process.status)} /></dd></div>
          <div><dt>{t("processesView.currentStep")}</dt><dd><code>{process.current_step || t("processesView.terminal")}</code></dd></div>
          <div><dt>{t("processesView.revision")}</dt><dd>{process.revision}</dd></div>
          <div><dt>{t("processesView.started")}</dt><dd>{formatConsoleTimestamp(process.started_at)}</dd></div>
          <div><dt>{t("processesView.updated")}</dt><dd>{formatConsoleTimestamp(process.updated_at)}</dd></div>
          <div><dt>{t("processesView.journalEvents")}</dt><dd>{detail.journal.count}</dd></div>
        </dl>
        <details class="process-detail-section">
          <summary>{t("processesView.controlTitle")}</summary>
          <ProcessControlPanel processId={process.id} control={detail.journal.control} />
        </details>
        {detail.journal.investigation ? (
          <details class="process-detail-section">
            <summary>{t("processesView.investigationTitle")}</summary>
            <InvestigationRoom investigation={detail.journal.investigation} processStatus={process.status} />
          </details>
        ) : null}
        {detail.journal.planning ? (
          <details class="process-detail-section">
            <summary>{t("processesView.planningTitle")}</summary>
            <PlanningRoom planning={detail.journal.planning} />
          </details>
        ) : null}
        <details class="process-detail-section" open={currentRoute().search.has("event")}>
          <summary>{t("processesView.executionJournal")}</summary>
          <ProcessJournal processId={process.id} events={events} />
        </details>
        <details class="process-detail-section">
          <summary>{t("processesView.domainView")}</summary>
          {detail.view ? <RenderedProcess view={detail.view} compactHeader /> : (
            <p class="process-generic-note muted">{t("processesView.noViewSpec")}</p>
          )}
        </details>
      </div>
    </div>
  );
}

function InvestigationRoom({
  investigation,
  processStatus,
}: {
  readonly investigation: InvestigationRoomData;
  readonly processStatus: string;
}) {
  const terminal = investigation.terminal;
  const effectiveStatus = terminal?.disposition ?? processStatus;
  const observedExecutions = investigation.rounds.flatMap((round) =>
    round.execution ? [round.execution] : []);
  const usedQueries = terminal?.used_queries ?? observedExecutions.length;
  const usedCostUnits = terminal?.used_cost_units
    ?? observedExecutions.reduce(
      (total, execution) => total + (execution.actual_cost_units ?? execution.reserved_cost_units),
      0,
    );
  return (
    <section class="investigation-room" aria-labelledby="investigation-room-title">
      <div class="process-section-heading">
        <div>
          <span class="eyebrow">{t("processesView.investigationEyebrow")}</span>
          <h3 id="investigation-room-title">{t("processesView.investigationTitle")}</h3>
          <p class="muted">{t("processesView.investigationBody")}</p>
          {investigation.closure ? (
            <p class="muted">{investigation.closure.reason}</p>
          ) : null}
        </div>
        <StatusBadge
          tone={effectiveStatus === "converged" ? "live" : pillKindToBadgeTone(processTone(effectiveStatus))}
          label={effectiveStatus === "running" ? t("processesView.investigationRunning") : effectiveStatus}
        />
      </div>
      <dl class="investigation-meta">
        <div><dt>{t("processesView.investigationIncident")}</dt><dd><code>{investigation.incident_id}</code></dd></div>
        <div><dt>{t("processesView.investigationRounds")}</dt><dd>{investigation.round_count} / {investigation.budget.max_rounds}</dd></div>
        <div><dt>{t("processesView.investigationQueries")}</dt><dd>{usedQueries} / {investigation.budget.max_queries}</dd></div>
        <div><dt>{t("processesView.investigationCost")}</dt><dd>{usedCostUnits} / {investigation.budget.max_cost_units}</dd></div>
      </dl>
      <ol class="investigation-rounds" aria-label={t("processesView.investigationRounds")}>
        {investigation.rounds.map((round) => (
          <li key={round.iteration_digest}>
            <div class="investigation-round-head">
              <strong>{t("processesView.investigationRound", { round: round.round_index })}</strong>
              <span>{formatConsoleTimestamp(round.evidence_cutoff)}</span>
            </div>
            <p>
              {t("processesView.investigationHypotheses", { count: round.active_hypothesis_ids.length })}
              {" - "}
              {round.selected_candidate_id ?? round.hold_reason ?? t("processesView.investigationNoSelection")}
            </p>
            <div class="investigation-hypotheses">
              {round.active_hypothesis_ids.map((hypothesis) => (
                <Tooltip key={hypothesis} content={hypothesis} placement="top">
                  <code>{investigationHypothesisLabel(hypothesis)}</code>
                </Tooltip>
              ))}
            </div>
            {round.execution?.source_metadata ? (
              <dl class="investigation-meta investigation-source-meta">
                <div>
                  <dt>{t("processesView.investigationRecipe")}</dt>
                  <dd><code>{round.execution.source_metadata.recipe_id}@{round.execution.source_metadata.recipe_version}</code></dd>
                </div>
                <div>
                  <dt>{t("processesView.investigationSourceState")}</dt>
                  <dd>{round.execution.source_metadata.disposition}</dd>
                </div>
                <div>
                  <dt>{t("processesView.investigationRouteCoverage")}</dt>
                  <dd>{round.execution.source_metadata.queried_route_count} / {round.execution.source_metadata.route_count}</dd>
                </div>
                <div>
                  <dt>{t("processesView.investigationRows")}</dt>
                  <dd>{round.execution.source_metadata.row_count}</dd>
                </div>
                <div>
                  <dt>{t("processesView.investigationLatency")}</dt>
                  <dd>{round.execution.source_metadata.latency_ms} ms</dd>
                </div>
                <div>
                  <dt>{t("processesView.investigationObservedUntil")}</dt>
                  <dd>{round.execution.source_metadata.observed_until
                    ? formatConsoleTimestamp(round.execution.source_metadata.observed_until)
                    : t("processesView.investigationUnavailable")}</dd>
                </div>
              </dl>
            ) : null}
            <small>
              {t("processesView.investigationSeparation", {
                separated: round.separated_pair_count,
                total: round.total_pair_count,
              })}
              {round.revision ? ` - ${round.revision.disposition}` : ""}
            </small>
            {round.shadow_comparison_digest ? (
              <small>{t("processesView.investigationShadow")} <code>{round.shadow_comparison_digest}</code></small>
            ) : null}
          </li>
        ))}
      </ol>
    </section>
  );
}

function investigationHypothesisLabel(hypothesis: string): string {
  switch (hypothesis) {
    case "telemetry:failed_requests": return t("processesView.telemetryMechanism.failedRequests");
    case "telemetry:error_timeline": return t("processesView.telemetryMechanism.errorTimeline");
    case "telemetry:dependency_latency": return t("processesView.telemetryMechanism.dependencyLatency");
    case "telemetry:slow_traces": return t("processesView.telemetryMechanism.slowTraces");
    case "telemetry:guest_shutdown": return t("processesView.telemetryMechanism.guestShutdown");
    case "telemetry:container_restarts": return t("processesView.telemetryMechanism.containerRestarts");
    case "telemetry:throttling": return t("processesView.telemetryMechanism.throttling");
    case "telemetry:resource_saturation": return t("processesView.telemetryMechanism.resourceSaturation");
    default: return hypothesis;
  }
}

function PlanningRoom({ planning }: { readonly planning: PlanningRoomData }) {
  const plan = planning.plan;
  return (
    <section class="planning-room" aria-labelledby="planning-room-title">
      <div class="process-section-heading">
        <div>
          <span class="eyebrow">{t("processesView.planningEyebrow")}</span>
          <h3 id="planning-room-title">{t("processesView.planningTitle")}</h3>
          <p class="muted">{t("processesView.planningBody")}</p>
        </div>
        <StatusBadge tone={plan?.complete ? "live" : "sre"} label={planning.current_phase} />
      </div>
      <ol class="planning-phase-list" aria-label={t("processesView.planningPhases")}>
        {planning.phases.map((phase) => (
          <li key={phase.event_id}>
            <strong>{phase.phase.replaceAll("_", " ")}</strong>
            <span>{phase.actor_agent}</span>
            <time dateTime={phase.recorded_at}>{formatConsoleTimestamp(phase.recorded_at)}</time>
          </li>
        ))}
      </ol>
      {plan ? (
        <>
          <dl class="planning-plan-meta">
            <div><dt>{t("processesView.planningPlan")}</dt><dd><code>{plan.plan_id}</code></dd></div>
            <div><dt>{t("processesView.planningSelection")}</dt><dd>{plan.selected_option_id ?? t("processesView.planningHeld")}</dd></div>
            <div><dt>{t("processesView.planningReview")}</dt><dd>{plan.requires_human_approval ? t("processesView.planningRequired") : t("processesView.planningNotRequired")}</dd></div>
            <div><dt>{t("processesView.planningMargin")}</dt><dd>{plan.margin === null ? "-" : plan.margin.toFixed(3)}</dd></div>
          </dl>
          <div class="planning-candidate-table" role="region" aria-label={t("processesView.planningCandidates")}>
            <table>
              <thead><tr>
                <th>{t("processesView.planningCandidate")}</th>
                <th>{t("processesView.planningAgents")}</th>
                <th>{t("processesView.planningAction")}</th>
                <th>{t("processesView.planningStatus")}</th>
                <th>{t("processesView.planningEffects")}</th>
                <th>{t("processesView.planningEvidence")}</th>
              </tr></thead>
              <tbody>
                {plan.candidates.map((candidate) => (
                  <tr key={candidate.candidate_id}>
                    <td><strong>{candidate.candidate_id}</strong>{candidate.reasons.length ? <small>{candidate.reasons.join(", ")}</small> : null}</td>
                    <td>{candidate.proposing_agents.join(", ") || "-"}</td>
                    <td><code>{candidate.action_type ?? "hold"}</code></td>
                    <td><StatusBadge tone={candidate.disposition === "selected" ? "live" : candidate.disposition === "ineligible" ? "sec" : "info"} label={candidate.disposition} /></td>
                    <td>{candidate.expected_effects.map((effect) => `${effect.metric}: ${effect.expected_min ?? "?"}..${effect.expected_max ?? "?"}`).join("; ")}</td>
                    <td>{candidate.logic_receipt_refs.length + candidate.simulation_receipt_refs.length + candidate.constraint_evaluation_refs.length}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      ) : <p class="muted planning-pending">{t("processesView.planningPending")}</p>}
    </section>
  );
}

function ProcessJournal({
  processId,
  events,
}: {
  readonly processId: string;
  readonly events: readonly ProcessEvent[];
}) {
  const selectedEvent = currentRoute().search.get("event");
  return (
    <section class="process-journal" aria-labelledby="process-journal-title">
      <div class="process-section-heading">
        <div><span class="eyebrow">{t("processesView.executionJournal")}</span><h3 id="process-journal-title">{t("processesView.stepTimeline")}</h3></div>
        <span class="muted">{t("processesView.oldestToNewest")}</span>
      </div>
      <ol class="process-timeline">
        {events.map((event) => (
          <li key={event.event_id}>
            <span class="process-timeline-marker" aria-hidden="true" />
            <div>
              <div class="process-event-head">
                <strong>{event.kind.replaceAll(".", " ")}</strong>
                <a
                  class="mono small"
                  href={processEventHref(processId, event.event_id)}
                >
                  {event.event_id}
                </a>
                <time dateTime={event.recorded_at}>{formatConsoleTimestamp(event.recorded_at)}</time>
              </div>
              <p>{event.step_id ? <span class="mono">{event.step_id}</span> : t("processesView.lifecycle")}{eventSummary(event) ? ` - ${eventSummary(event)}` : ""}</p>
              <details class="process-event-detail" open={selectedEvent === event.event_id}>
                <summary class="details-summary">{t("processesView.recordedEvent")}</summary>
                <dl>
                  <div><dt>{t("processesView.eventId")}</dt><dd><code>{event.event_id}</code></dd></div>
                  <div><dt>{t("processesView.correlation")}</dt><dd><code>{event.correlation_id}</code></dd></div>
                  <div><dt>{t("processesView.causation")}</dt><dd><code>{event.causation_id ?? "-"}</code></dd></div>
                  <div><dt>{t("processesView.attempt")}</dt><dd>{event.attempt}</dd></div>
                </dl>
                <pre class="mono small entry-json">{JSON.stringify(event.payload, null, 2)}</pre>
              </details>
            </div>
          </li>
        ))}
      </ol>
    </section>
  );
}

function eventSummary(event: ProcessEvent): string {
  for (const key of ["reason", "outcome", "decision", "terminal_outcome", "branch"]) {
    if (event.payload[key] !== undefined) return displayValue(event.payload[key]);
  }
  return "";
}

function RenderedProcess({ view, compactHeader = false }: { readonly view: RenderedProcessView; readonly compactHeader?: boolean }) {
  return (
    <div class="stack process-domain-view">
      <header class={compactHeader ? "process-section-heading" : "process-view-header"}>
        <div><span class="eyebrow">{view.process.workflow_ref}</span><h2>{view.name}</h2><p class="muted">{view.description}</p></div>
        {!compactHeader ? <div class="process-view-status"><StatusBadge tone={pillKindToBadgeTone(processTone(view.process.status))} label={view.process.status} /><span class="mono">{view.process.current_step || t("processesView.terminal")}</span></div> : null}
      </header>
      <div class="process-region-grid">
        {view.regions.map((region) => (
          <RenderedRegion key={region.id} span={region.column_span}>
            <div class="process-widget-grid">
              {region.report.widgets.map((widget) => <ProcessWidget key={widget.id} widget={widget} />)}
            </div>
          </RenderedRegion>
        ))}
      </div>
    </div>
  );
}

function pillKindToBadgeTone(kind: PillKind): BadgeTone {
  if (kind === "success" || kind === "auto" || kind === "enforce") return "live";
  if (kind === "danger") return "sec";
  if (kind === "warning") return "sre";
  if (kind === "hil") return "human";
  if (kind === "info") return "info";
  return "neutral";
}
