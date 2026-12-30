// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useState } from "preact/hooks";
import { hubApi, type InstallationDetail } from "../api";
import { AsyncBoundary } from "../components/async-boundary";
import { Badge, OutcomeBadge } from "../components/badge";
import { Link } from "../components/link";
import { ConstraintResults } from "../components/constraint-results";
import { formatTimestamp } from "../format";
import { useAsync } from "../hooks/use-async";
import { nextPollDelay } from "../polling";
import { tr, useHubLocale } from "../locale";
import {
  derivePlanProgress,
  orderedTargetComponents,
  reportOutcomeLabel,
  type StepState,
} from "../plan-progress";
import { planDispatchEligibility, planDisplayStatus } from "../plan-status";
import { reportSeverity, reportSeverityClass, reportSeverityIcon } from "../report-status";
import { installationPath, installationsPath } from "../router";

// "issued" is a genuine positive event (the Hub signed a new Plan). "superseded" and "reported"
// are procedural - they don't by themselves say whether the outcome was good, so they stay
// neutral; a report's own severity is already shown in the Reports list below.
const EVENT_CLASS: Partial<Record<string, string>> = { issued: "ok" };

const AUTO_POLL_MS = 5_000;
const MAX_POLL_BACKOFF_MS = 60_000;

function stepMarker(state: StepState, index: number): string {
  if (state === "done") return "✓";
  if (state === "failed") return "✕";
  if (state === "skipped") return "–";
  return String(index + 1);
}

export function PlanPage({
  installationId,
  planId,
}: {
  installationId: string;
  planId: string;
}) {
  const [locale] = useHubLocale();
  const plan = useAsync(() => hubApi.getPlan(installationId, planId), [installationId, planId]);
  const [installation, setInstallation] = useState<InstallationDetail | null>(null);
  const [autoPoll, setAutoPoll] = useState(true);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [lastSyncedAt, setLastSyncedAt] = useState<string | null>(null);

  const shouldPoll =
    autoPoll &&
    plan.status === "ready" &&
    derivePlanProgress(plan.data, nowMs, locale).shouldAutoPoll;

  useEffect(() => {
    if (plan.status === "ready") {
      setLastSyncedAt(new Date().toISOString());
    }
  }, [plan.status, plan.data, plan.refreshing]);

  useEffect(() => {
    let active = true;
    void hubApi
      .getInstallation(installationId)
      .then((detail) => {
        if (active) setInstallation(detail);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [installationId, lastSyncedAt]);

  // Sequential polling: the next reload is scheduled only after the previous one settled,
  // backs off after failures (the last good Plan stays visible with a stale banner), and
  // pauses while the tab is hidden.
  const [pollFailures, setPollFailures] = useState(0);
  const [pageHidden, setPageHidden] = useState(() => typeof document !== "undefined" && document.hidden);
  useEffect(() => {
    if (plan.status !== "ready" || plan.refreshing) return;
    setPollFailures((count) => (plan.staleError ? count + 1 : 0));
  }, [plan.status, plan.data, plan.staleError, plan.refreshing]);

  useEffect(() => {
    const sync = () => setPageHidden(document.hidden);
    document.addEventListener("visibilitychange", sync);
    return () => document.removeEventListener("visibilitychange", sync);
  }, []);

  useEffect(() => {
    if (!shouldPoll || plan.refreshing || pageHidden) return;
    const pollId = window.setTimeout(() => {
      setNowMs(Date.now());
      plan.reload();
    }, nextPollDelay(AUTO_POLL_MS, pollFailures, MAX_POLL_BACKOFF_MS));
    return () => window.clearTimeout(pollId);
  }, [shouldPoll, plan.refreshing, plan.reload, plan.data, plan.staleError, pollFailures, pageHidden]);

  useEffect(() => {
    if (!shouldPoll || pageHidden) return;
    const tickId = window.setInterval(() => {
      setNowMs(Date.now());
    }, 1_000);
    return () => window.clearInterval(tickId);
  }, [shouldPoll, pageHidden]);

  return (
    <AsyncBoundary state={plan}>
      {(record) => {
        const status = planDisplayStatus(record, nowMs, locale);
        const eligibility = planDispatchEligibility(record, nowMs, locale);
        const progress = derivePlanProgress(record, nowMs, locale);
        const targetComponents = orderedTargetComponents(record.target_images);
        const consoleUrl = installation?.console_url?.trim() || null;

        return (
          <>
            <div class="crumb">
              <Link href={installationsPath()}>{tr(locale, "Installations", "설치 환경")}</Link> ›{" "}
              <Link href={installationPath(installationId)}>{installationId}</Link> ›{" "}
              {record.plan_id}
            </div>
            <div class="m-head">
              <div>
                <h1>{record.plan_id}</h1>
                <div class="sub">
                  {tr(locale, "Sequence", "시퀀스")} {record.sequence} ·{" "}
                  {tr(locale, "installation", "설치 환경")} {installationId} ·{" "}
                  <span>{eligibility.label}</span>
                </div>
              </div>
              <div class="acts">
                <span class={`badge ${status.variant}`}>{status.label}</span>
                {progress.shouldAutoPoll && (
                  <button
                    type="button"
                    class={`btn lc-poll-toggle${autoPoll ? " is-live" : ""}`}
                    aria-pressed={autoPoll}
                    onClick={() => setAutoPoll((v) => !v)}
                  >
                    <span class={`lc-live-dot${autoPoll ? " is-pulsing" : ""}`} aria-hidden="true" />
                    {autoPoll
                      ? tr(locale, "Auto-refresh 5s", "자동 갱신 5초")
                      : tr(locale, "Auto-refresh paused", "자동 갱신 일시정지")}
                  </button>
                )}
                {consoleUrl && (
                  <a
                    href={consoleUrl}
                    target="_blank"
                    rel="noopener noreferrer"
                    class="btn"
                  >
                    {tr(locale, "Open Console ↗", "콘솔 열기 ↗")}
                  </a>
                )}
                <button
                  type="button"
                  class="btn"
                  disabled={plan.refreshing}
                  onClick={() => {
                    setNowMs(Date.now());
                    plan.reload();
                  }}
                >
                  {plan.refreshing
                    ? tr(locale, "Refreshing...", "갱신 중...")
                    : tr(locale, "Refresh", "새로 고침")}
                </button>
              </div>
            </div>

            <section
              class="lc-plan-progress-card"
              aria-label={tr(locale, "Rollout progress", "업데이트 진행 현황")}
              aria-live="polite"
            >
              <div class="lc-plan-progress-head">
                <div class="lc-plan-progress-title">
                  <Badge variant={progress.variant}>
                    {progress.phase === "applying"
                      ? tr(locale, "Applying now", "적용 진행 중")
                      : progress.phase === "waiting_agent"
                        ? tr(locale, "Waiting for agent", "에이전트 대기 중")
                        : progress.phase === "applied"
                          ? tr(locale, "Applied", "적용 완료")
                          : progress.phase === "rolled_back"
                            ? tr(locale, "Rolled back", "자동 롤백")
                            : status.label}
                  </Badge>
                  <h2>{progress.headline}</h2>
                </div>
                <div class="lc-plan-progress-meta">
                  {progress.elapsedLabel && (
                    <span class="mono">
                      {progress.finishedAt
                        ? tr(locale, `Duration ${progress.elapsedLabel}`, `소요 시간 ${progress.elapsedLabel}`)
                        : tr(locale, `Elapsed ${progress.elapsedLabel}`, `경과 ${progress.elapsedLabel}`)}
                    </span>
                  )}
                  {installation?.current_release && (
                    <span class="mono">
                      {tr(locale, "Installed", "현재 운영")}: v{installation.current_release}
                    </span>
                  )}
                  {lastSyncedAt && (
                    <span class="soft">
                      {tr(locale, "Checked", "확인")} {formatTimestamp(lastSyncedAt, undefined, locale)}
                    </span>
                  )}
                </div>
              </div>

              <ol class="lc-plan-stepper">
                {progress.steps.map((step, index) => (
                  <li key={step.id} class={`lc-plan-step is-${step.state}`}>
                    <span class="lc-plan-step-marker" aria-hidden="true">
                      {stepMarker(step.state, index)}
                    </span>
                    <div class="lc-plan-step-body">
                      <div class="lc-plan-step-title">{step.title}</div>
                      <div class="lc-plan-step-detail">{step.detail}</div>
                      {step.timestamp && (
                        <div class="lc-plan-step-time">
                          {formatTimestamp(step.timestamp, undefined, locale)}
                        </div>
                      )}
                    </div>
                  </li>
                ))}
              </ol>

              <p class="lc-plan-guidance">{progress.guidance}</p>
            </section>

            <div class="kv">
              <div>
                <div class="k">{tr(locale, "Target release", "대상 릴리스")}</div>
                <div class="v">v{record.target_release_id}</div>
              </div>
              <div>
                <div class="k">{tr(locale, "Plan type", "계획 유형")}</div>
                <div class="v small">{record.plan_type}</div>
              </div>
              <div>
                <div class="k">{tr(locale, "Entities", "엔티티")}</div>
                <div class="v small">{record.entity_ids.join(", ")}</div>
              </div>
              <div>
                <div class="k">{tr(locale, "Expires", "만료 시각")}</div>
                <div class="v small">{formatTimestamp(record.expires_at, undefined, locale)}</div>
              </div>
            </div>

            {targetComponents.length > 0 && (
              <section
                aria-label={tr(locale, "Target workload images", "대상 워크로드 이미지")}
                class="lc-plan-workloads"
              >
                <div class="lc-plan-workloads-head">
                  <h2 class="panel-title">
                    {tr(locale, "Target workloads (rollout order)", "대상 워크로드 (적용 순서)")}
                  </h2>
                  <span class="hint">
                    {tr(
                      locale,
                      "Pinned immutable SHA-256 digests applied sequentially by the Installation Agent",
                      "설치 에이전트가 아래 순서대로 불변 SHA-256 다이제스트 이미지를 적용하고 헬스를 검증합니다",
                    )}
                  </span>
                </div>
                <ol class="lc-plan-workload-list">
                  {targetComponents.map((entry) => (
                    <li key={entry.component} class="lc-plan-workload-item">
                      <span class="lc-plan-workload-order">{entry.order}</span>
                      <span class="mono lc-plan-workload-name">{entry.component}</span>
                      <code class="mono lc-plan-workload-digest" title={entry.digest}>
                        {entry.digest}
                      </code>
                    </li>
                  ))}
                </ol>
              </section>
            )}

            <section aria-label={tr(locale, "Constraint evaluations", "제약 조건 평가")} class="constraint-section">
              <h2 class="panel-title">{tr(locale, "Constraint evaluations", "제약 조건 평가")}</h2>
              {record.evaluations.length === 0 ? (
                <p class="note">
                  {tr(locale, "No evaluations recorded for this Plan.", "이 계획에 대해 기록된 평가가 없습니다.")}
                </p>
              ) : (
                record.evaluations.map((evaluation, index) => (
                  <details key={index} open={index === record.evaluations.length - 1}>
                    <summary>
                      <span>{formatTimestamp(evaluation.evaluated_at, undefined, locale)}</span>{" "}
                      <OutcomeBadge outcome={evaluation.outcome} />
                    </summary>
                    <ConstraintResults checks={evaluation.checks} />
                  </details>
                ))
              )}
            </section>

            <div class="cols">
              <section aria-label={tr(locale, "Plan events", "계획 이벤트")}>
                <h2 class="panel-title">
                  {tr(locale, "Events", "이벤트")}{" "}
                  <span class="hint">
                    {tr(
                      locale,
                      "Recorded as the Hub and the agent exchanged them",
                      "Hub와 에이전트 간 교환된 순서대로 기록됨",
                    )}
                  </span>
                </h2>
                <ol class="timeline">
                  {record.events.map((event, index) => (
                    <li key={index} class={EVENT_CLASS[event.kind.toLowerCase()] ?? ""}>
                      <div class="when">{formatTimestamp(event.recorded_at, undefined, locale)}</div>
                      {event.kind}
                    </li>
                  ))}
                </ol>
              </section>
              <section aria-label={tr(locale, "Execution reports", "실행 보고서")}>
                <h2 class="panel-title">{tr(locale, "Execution reports", "실행 보고서")}</h2>
                {record.reports.length === 0 ? (
                  <p class="note">{tr(locale, "No execution report yet.", "아직 실행 보고서가 없습니다.")}</p>
                ) : (
                  <ul class="list">
                    {record.reports.map((report) => (
                      <li key={report.attempt}>
                        <span class={`ic ${reportSeverityClass(reportSeverity(report.outcome))}`}>
                          {reportSeverityIcon(report.outcome)}
                        </span>
                        <span>
                          <strong>
                            {tr(locale, "Attempt", "시도")} {report.attempt}: {reportOutcomeLabel(report.outcome, locale)}
                          </strong>{" "}
                          <span class="soft mono">({report.reason_code})</span>
                          <div class="soft">{report.summary}</div>
                        </span>
                        <span class="soft">{formatTimestamp(report.received_at, undefined, locale)}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </section>
            </div>
          </>
        );
      }}
    </AsyncBoundary>
  );
}
