// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useRef, useState } from "preact/hooks";
import { isOptionalOperatorApiUnavailable, type OperatorApiClient } from "../api";
import {
  AsyncBoundary,
  DataTable,
  EmptyState,
  KpiCard,
  KpiGrid,
  kpiEvidenceLabel,
  PageHeader,
  type AsyncState,
  type Column,
  type PillKind,
} from "../components/ui";
import { SelectField } from "../components/form-controls";
import { StatusBadge, type BadgeTone } from "../components/status-badge";
import { usePublishViewContext } from "../deck/context";
import { TERMS, composeGlossary } from "../deck/glossary";
import { t } from "../i18n";
import { currentRoute, navigate, ROUTE_STATE_EVENT, routeHref } from "../router";
import { schedulerRunsNumber, schedulerRunsText } from "./scheduler-runs.i18n";
import {
  appendSchedulerRunPage,
  decodeSchedulerRunPage,
  formatSchedulerTimestamp,
  schedulerRunTone,
  summarizeSchedulerRuns,
  type SchedulerRunItem,
  type SchedulerRunPage,
  type SchedulerRunStatus,
} from "./scheduler-runs.model";
import type { ConsoleDataMode } from "../console-data-mode";

interface Query {
  readonly taskId: string;
  readonly status: SchedulerRunStatus | "";
}

const PAGE_SIZE = 50;

export function schedulerRunsHref(
  taskId: string,
  status: SchedulerRunStatus | "",
  dataMode: ConsoleDataMode,
): string {
  return routeHref("scheduler-runs", {
    params: {
      task_id: taskId,
      status: status || null,
      data: dataMode === "sample" ? "sample" : null,
    },
  });
}

export function SchedulerRunsRoute({
  client,
  dataMode,
}: {
  readonly client: OperatorApiClient;
  readonly dataMode: ConsoleDataMode;
}) {
  const resolveQuery = (_mode: ConsoleDataMode): Query => {
    const rq = queryFromRoute();
    return !rq.taskId
      ? { ...rq, taskId: "inventory-reconciliation" }
      : rq;
  };
  const initial = resolveQuery(dataMode);
  const [taskInput, setTaskInput] = useState(initial.taskId);
  const [statusInput, setStatusInput] = useState<Query["status"]>(initial.status);
  const [activeQuery, setActiveQuery] = useState<Query | null>(initial.taskId ? initial : null);
  const [state, setState] = useState<AsyncState<SchedulerRunPage>>(
    initial.taskId ? { status: "loading" } : { status: "idle" },
  );
  const [loadingMore, setLoadingMore] = useState(false);
  const [pageError, setPageError] = useState<string | null>(null);
  const generation = useRef(0);

  const load = async (query: Query, cursor: string | null, append: boolean): Promise<void> => {
    const request = append ? generation.current : ++generation.current;
    setPageError(null);
    if (append) setLoadingMore(true);
    else setState({ status: "loading" });
    try {
      const payload = await client.panel<unknown>("/scheduler-runs", {
        task_id: query.taskId,
        limit: String(PAGE_SIZE),
        ...(query.status ? { status: query.status } : {}),
        ...(cursor ? { cursor } : {}),
      });
      const page = decodeSchedulerRunPage(payload);
      assertSchedulerRunTask(page, query.taskId);
      if (request !== generation.current) return;
      setState((current) => append && current.status === "ready"
        ? {
            status: "ready",
            data: cursor === null
              ? current.data
              : appendSchedulerRunPage(current.data, cursor, page),
          }
        : { status: "ready", data: page });
    } catch (error) {
      if (request !== generation.current) return;
      if (append) {
        setPageError(error instanceof Error ? error.message : String(error));
      } else if (isOptionalOperatorApiUnavailable(error)) {
        setState({
          status: "unavailable",
          message: error instanceof Error ? error.message : String(error),
        });
      } else {
        setState({
          status: "error",
          message: error instanceof Error ? error.message : String(error),
        });
      }
    } finally {
      if (request === generation.current) setLoadingMore(false);
    }
  };

  useEffect(() => {
    const sync = () => {
      const next = resolveQuery(dataMode);
      setTaskInput(next.taskId);
      setStatusInput(next.status);
      setActiveQuery(next.taskId ? next : null);
      if (!next.taskId) {
        generation.current += 1;
        setLoadingMore(false);
        setPageError(null);
        setState({ status: "idle" });
      }
    };
    sync();
    window.addEventListener("popstate", sync);
    window.addEventListener("fdai:route-changed", sync);
    window.addEventListener(ROUTE_STATE_EVENT, sync);
    return () => {
      window.removeEventListener("popstate", sync);
      window.removeEventListener("fdai:route-changed", sync);
      window.removeEventListener(ROUTE_STATE_EVENT, sync);
    };
  }, [dataMode]);

  useEffect(() => {
    if (activeQuery !== null) void load(activeQuery, null, false);
    return () => { generation.current += 1; };
  }, [client, dataMode, activeQuery?.taskId, activeQuery?.status]);

  const submit = (event: Event): void => {
    event.preventDefault();
    const taskId = taskInput.trim();
    if (!taskId) return;
    if (activeQuery?.taskId === taskId && activeQuery.status === statusInput) {
      if (state.status !== "loading") void load(activeQuery, null, false);
      return;
    }
    navigate(schedulerRunsHref(taskId, statusInput, dataMode), true);
  };

  return (
    <div class="stack scheduler-runs-route cs-workspace-route">
      <PageHeader
        title={schedulerRunsText("title")}
        subtitle={schedulerRunsText("subtitle")}
      />
      <form class="scheduler-runs-filter" onSubmit={submit}>
        <label class="cs-field">
          <span class="cs-field-label">{schedulerRunsText("taskId")}</span>
          <input
            class="cs-field-control"
            required
            list="scheduler-task-options"
            value={taskInput}
            onInput={(event) => setTaskInput((event.currentTarget as HTMLInputElement).value)}
          />
          <datalist id="scheduler-task-options">
            <option value="inventory-reconciliation" />
            <option value="local-analyzer" />
            <option value="observation-campaign" />
            <option value="all" />
          </datalist>
        </label>
        <SelectField
          label={schedulerRunsText("status")}
          value={statusInput}
          options={[
            { value: "", label: schedulerRunsText("allStatuses") },
            { value: "claimed", label: schedulerRunsText("statusClaimed") },
            { value: "published", label: schedulerRunsText("statusPublished") },
            { value: "failed", label: schedulerRunsText("statusFailed") },
            { value: "lost", label: schedulerRunsText("statusLost") },
          ]}
          onChange={(value) => setStatusInput(value as Query["status"])}
        />
        <button type="submit" class="btn" disabled={state.status === "loading"}>
          {schedulerRunsText("lookup")}
        </button>
      </form>
      <AsyncBoundary
        state={state}
        resourceLabel={schedulerRunsText("resourceLabel")}
        idle={<EmptyState title={schedulerRunsText("idle")} />}
      >
        {(page) => (
          <SchedulerRunsTable
            page={page}
            loadingMore={loadingMore}
            pageError={pageError}
            onLoadMore={() => {
              if (activeQuery && page.next_cursor) {
                void load(activeQuery, page.next_cursor, true);
              }
            }}
          />
        )}
      </AsyncBoundary>
    </div>
  );
}

function SchedulerRunsTable({ page, loadingMore, pageError, onLoadMore }: {
  readonly page: SchedulerRunPage;
  readonly loadingMore: boolean;
  readonly pageError: string | null;
  readonly onLoadMore: () => void;
}) {
  const summary = summarizeSchedulerRuns(page.items);
  const [selectedRunKey, setSelectedRunKey] = useState<string | null>(
    () => page.items[0] ? `${page.items[0].run_id}:${page.items[0].attempt}` : null,
  );
  const selectedRun = page.items.find(
    (item) => `${item.run_id}:${item.attempt}` === selectedRunKey,
  ) ?? page.items[0] ?? null;
  usePublishViewContext(
    () => ({
      routeId: "scheduler-runs",
      routeLabel: schedulerRunsText("title"),
      purpose: "Read-only task dispatch attempts from the configured scheduler ledger. The console cannot retry, cancel, or execute a task.",
      glossary: composeGlossary([TERMS.process], [{
        term: "scheduler run",
        plain: "one recorded attempt to claim and publish a scheduled task at its due time",
        tech: "run_id",
      }]),
      headline: schedulerRunsText("viewHeadline", { taskId: page.task_id, count: page.items.length }),
      capturedAt: new Date().toISOString(),
      facts: [
        { key: "task_id", value: page.task_id, group: "scheduler" },
        { key: "source", value: page.source, group: "provenance" },
        { key: "durable", value: page.durable, group: "provenance" },
        { key: "loaded_runs", value: page.items.length, group: "scheduler" },
        { key: "publish_rate", value: summary.publishRate ?? "unavailable", group: "scheduler" },
        { key: "failed_or_lost", value: summary.failedOrLost, group: "scheduler" },
        { key: "median_close_ms", value: summary.medianCloseMs ?? "unavailable", group: "scheduler" },
        { key: "p95_close_ms", value: summary.p95CloseMs ?? "unavailable", group: "scheduler" },
        { key: "selected_run", value: selectedRun ? `${selectedRun.run_id}:${selectedRun.attempt}` : "-", group: "scheduler" },
        { key: "has_more", value: page.next_cursor !== null, group: "scheduler" },
      ],
      records: {
        runs: page.items.map((item) => ({ ...item })),
      },
    }),
    [page, selectedRun],
  );
  const columns: readonly Column<SchedulerRunItem>[] = [
    {
      key: "run",
      header: schedulerRunsText("runId"),
      render: (item) => item.run_id,
      cellClass: "mono",
    },
    {
      key: "scheduled",
      header: schedulerRunsText("scheduledFor"),
      render: (item) => formatSchedulerTimestamp(item.scheduled_for),
    },
    {
      key: "claimed",
      header: schedulerRunsText("claimedAt"),
      render: (item) => formatSchedulerTimestamp(item.claimed_at),
    },
    {
      key: "status",
      header: schedulerRunsText("status"),
      render: (item) => (
        <StatusBadge tone={pillKindToBadgeTone(schedulerRunTone(item.status))} label={schedulerRunStatusLabel(item.status)} />
      ),
    },
    {
      key: "attempt",
      header: schedulerRunsText("attempt"),
      render: (item) => item.attempt,
      cellClass: "num",
    },
    {
      key: "completed",
      header: schedulerRunsText("completedAt"),
      render: (item) => formatSchedulerTimestamp(item.completed_at),
    },
    {
      key: "error",
      header: schedulerRunsText("errorKind"),
      render: (item) => item.error_kind ?? "-",
      cellClass: "mono",
    },
  ];
  return (
    <section
      id="scheduler-dispatch-history"
      class="stack-section"
      aria-label={schedulerRunsText("tableLabel", { taskId: page.task_id })}
    >
      <div class="filter-summary" aria-label={schedulerRunsText("provenanceLabel")}>
        <span>{schedulerRunsText("source")}: <strong>{page.source}</strong></span>
        <span>{schedulerRunsText("storage")}: <strong>
          {schedulerRunsText(page.durable ? "durable" : "volatile")}
        </strong></span>
      </div>
      <div class="governance-readonly-banner">
        <strong>{schedulerRunsText("metricsTitle")}</strong>
        <span>{schedulerRunsText("metricsBoundary")}</span>
      </div>
      <KpiGrid>
        <KpiCard href="#scheduler-dispatch-history" label={schedulerRunsText("loadedAttempts")} value={schedulerRunsNumber(summary.loaded)} />
        <KpiCard evidenceState={summary.publishRate === null ? "not-measured" : "measured"} href="#scheduler-dispatch-history" label={schedulerRunsText("publishRate")} value={summary.publishRate === null ? kpiEvidenceLabel("not-measured") : `${(summary.publishRate * 100).toFixed(1)}%`} />
        <KpiCard href="#scheduler-dispatch-history" label={schedulerRunsText("failedOrLost")} value={schedulerRunsNumber(summary.failedOrLost)} />
        <KpiCard evidenceState={summary.medianCloseMs === null ? "not-measured" : "measured"} href="#scheduler-dispatch-history" label={schedulerRunsText("medianClose")} value={formatDuration(summary.medianCloseMs)} hint={schedulerRunsText("loadedSample")} />
        <KpiCard evidenceState={summary.p95CloseMs === null ? "not-measured" : "measured"} href="#scheduler-dispatch-history" label={schedulerRunsText("p95Close")} value={formatDuration(summary.p95CloseMs)} hint={schedulerRunsText("loadedSample")} />
      </KpiGrid>
      <div class={`cs-workspace-split${selectedRun ? " has-selection" : ""}`}>
        <div class="cs-workspace-main">
          <DataTable
            columns={columns}
            rows={page.items}
            keyOf={(item) => `${item.run_id}:${item.attempt}`}
            onRowClick={(item) => setSelectedRunKey(`${item.run_id}:${item.attempt}`)}
            isRowActive={(item) => selectedRun !== null && item.run_id === selectedRun.run_id && item.attempt === selectedRun.attempt}
            rowActionLabel={(item) => `${schedulerRunsText("runId")}: ${item.run_id}`}
            rowActionControls="scheduler-run-detail"
            scrollRegionLabel={schedulerRunsText("tableLabel", { taskId: page.task_id })}
            empty={<EmptyState title={schedulerRunsText("empty")} />}
          />
          {page.next_cursor ? (
            <button type="button" class="btn" disabled={loadingMore} onClick={onLoadMore}>
              {loadingMore ? schedulerRunsText("loadingMore") : schedulerRunsText("loadMore")}
            </button>
          ) : null}
          {pageError ? (
            <div class="error" role="alert">
              {schedulerRunsText("loadMoreError", { message: pageError })}
            </div>
          ) : null}
        </div>
        {selectedRun ? (
          <aside id="scheduler-run-detail" class="cs-inspector-pane" aria-label={selectedRun.run_id}>
            <header class="cs-inspector-head">
              <div>
                <span class="cs-inspector-kicker">{page.task_id}</span>
                <h3>{selectedRun.run_id}</h3>
                <p>{schedulerRunsText("attempt")}: {selectedRun.attempt}</p>
              </div>
              <StatusBadge tone={pillKindToBadgeTone(schedulerRunTone(selectedRun.status))} label={schedulerRunStatusLabel(selectedRun.status)} />
            </header>
            <dl class="cs-facts-grid">
              <div><dt>{schedulerRunsText("scheduledFor")}</dt><dd>{formatSchedulerTimestamp(selectedRun.scheduled_for)}</dd></div>
              <div><dt>{schedulerRunsText("claimedAt")}</dt><dd>{formatSchedulerTimestamp(selectedRun.claimed_at)}</dd></div>
              <div><dt>{schedulerRunsText("completedAt")}</dt><dd>{formatSchedulerTimestamp(selectedRun.completed_at)}</dd></div>
              <div><dt>{schedulerRunsText("errorKind")}</dt><dd><code>{selectedRun.error_kind ?? "-"}</code></dd></div>
              <div><dt>{schedulerRunsText("source")}</dt><dd><code>{page.source}</code></dd></div>
              <div><dt>{schedulerRunsText("storage")}</dt><dd>{schedulerRunsText(page.durable ? "durable" : "volatile")}</dd></div>
            </dl>
          </aside>
        ) : null}
      </div>
    </section>
  );
}

function formatDuration(value: number | null): string {
  if (value === null) return "-";
  if (value < 1000) return `${value} ms`;
  return `${(value / 1000).toFixed(1)} s`;
}

export function assertSchedulerRunTask(page: SchedulerRunPage, requestedTaskId: string): void {
  if (page.task_id !== requestedTaskId) {
    throw new Error("scheduler runs response task_id does not match the requested task");
  }
}

function pillKindToBadgeTone(kind: PillKind): BadgeTone {
  if (kind === "success" || kind === "auto" || kind === "enforce") return "live";
  if (kind === "danger") return "sec";
  if (kind === "warning") return "sre";
  if (kind === "hil") return "human";
  if (kind === "info") return "info";
  return "neutral";
}

function schedulerRunStatusLabel(status: SchedulerRunStatus): string {
  const keys = {
    claimed: "statusClaimed",
    published: "statusPublished",
    failed: "statusFailed",
    lost: "statusLost",
  } as const;
  return schedulerRunsText(keys[status]);
}

function queryFromRoute(): Query {
  const search = currentRoute().search;
  const status = search.get("status");
  return {
    taskId: search.get("task_id") ?? "",
    status: status === "claimed" || status === "published" || status === "failed" || status === "lost"
      ? status
      : "",
  };
}
