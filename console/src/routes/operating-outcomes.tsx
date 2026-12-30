// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { AutonomyPayload, MetricVsBaseline, VerticalSummary } from "../types";
import {
  DataTable,
  KpiCard,
  KpiGrid,
  StatusPill,
  UnavailableState,
  kpiEvidenceLabel,
  type Column,
} from "../components/ui";
import { getLocale } from "../i18n";
import { formatConsoleCompactTimestamp } from "../time-format";
import { t } from "./i18n/analytics";
import { currentRoute, routeHref } from "../router";
import type { AnalyticsData } from "./analytics-data";
import { TrendChart } from "../components/charts";

export const OUTCOME_KEYS = [
  "auto-resolution",
  "human-touchpoints",
  "mttr",
  "change-lead-time",
  "cost-per-resolved-event",
] as const;
export type OutcomeKey = (typeof OUTCOME_KEYS)[number];

interface OutcomeViewContract {
  readonly titleKey: string;
  readonly descriptionKey: string;
  readonly currentLabelKey: string;
  readonly analysisTitleKey: string;
  readonly analysisUnavailableKey: string;
  readonly breakdownTitleKey: string;
  readonly breakdownUnavailableKey: string;
  readonly measuredBreakdown: boolean;
}

export function outcomeViewContract(key: OutcomeKey): OutcomeViewContract {
  return {
    titleKey: `analytics.outcomes.views.${key}.title`,
    descriptionKey: `analytics.outcomes.views.${key}.description`,
    currentLabelKey: `analytics.outcomes.views.${key}.currentLabel`,
    analysisTitleKey: `analytics.outcomes.views.${key}.analysisTitle`,
    analysisUnavailableKey: `analytics.outcomes.views.${key}.analysisUnavailable`,
    breakdownTitleKey: `analytics.outcomes.views.${key}.breakdownTitle`,
    breakdownUnavailableKey: `analytics.outcomes.views.${key}.breakdownUnavailable`,
    measuredBreakdown: key === "auto-resolution",
  };
}

export function outcomeMetric(data: AutonomyPayload, key: OutcomeKey): MetricVsBaseline {
  if (key === "auto-resolution") return data.success.auto_resolution_rate;
  if (key === "human-touchpoints") return data.success.human_touchpoints_per_100;
  if (key === "mttr") return data.success.mttr_seconds;
  if (key === "cost-per-resolved-event") return data.success.cost_per_resolved_event_usd;
  return data.success.change_lead_time_seconds;
}

export function outcomeSampleSize(data: AutonomyPayload, key: OutcomeKey): number {
  if (key === "auto-resolution") return data.metric_samples.auto_resolution_rate;
  if (key === "human-touchpoints") return data.metric_samples.human_touchpoints_per_100;
  if (key === "mttr") return data.metric_samples.mttr_seconds;
  if (key === "cost-per-resolved-event") {
    return data.metric_samples.cost_per_resolved_event_usd;
  }
  return data.metric_samples.change_lead_time_seconds;
}

export function outcomeGapKey(data: AutonomyPayload, key: OutcomeKey): string {
  const sourceMetric = key === "mttr"
    ? "mttr_seconds"
    : key === "change-lead-time"
      ? "change_lead_time_seconds"
      : key === "cost-per-resolved-event"
        ? "attributed_cost_usd"
        : null;
  if (
    key === "human-touchpoints"
    && data.measurement_gaps.includes("unattributed_human_input")
  ) {
    return "analytics.outcomes.unattributedHumanInputHint";
  }
  if (sourceMetric === null) return "analytics.notMeasuredHint";
  if (data.measurement_gaps.includes(`missing_source:${sourceMetric}`)) {
    return "analytics.outcomes.missingSourceHint";
  }
  if (data.measurement_gaps.includes(`incomplete:${sourceMetric}`)) {
    return "analytics.outcomes.incompleteSourceHint";
  }
  if (data.measurement_gaps.includes(`mixed_context:${sourceMetric}`)) {
    return "analytics.outcomes.mixedSourceHint";
  }
  return "analytics.notMeasuredHint";
}

function duration(seconds: number): string {
  if (seconds < 60) return `${Math.round(seconds)}s`;
  if (seconds < 3600) return `${Math.round(seconds / 60)}m`;
  return `${(seconds / 3600).toFixed(1)}h`;
}

export function formatOutcomeMetric(value: number | null, key: OutcomeKey): string {
  if (value === null) return t("analytics.unavailable");
  if (key === "auto-resolution") return `${Math.round(value * 100)}%`;
  if (key === "human-touchpoints") return value.toFixed(1);
  if (key === "cost-per-resolved-event") return `$${value.toFixed(2)}`;
  return duration(value);
}

export function autoResolutionCounts(verticals: readonly VerticalSummary[]): {
  readonly observed: number;
  readonly resolved: number;
} {
  return verticals.reduce(
    (total, vertical) => ({
      observed: total.observed + vertical.events,
      resolved: total.resolved + vertical.auto_resolved,
    }),
    { observed: 0, resolved: 0 },
  );
}

export function OperatingOutcomeBody({
  data,
  active,
}: {
  readonly data: AnalyticsData;
  readonly active: OutcomeKey;
}) {
  const autonomy = data.autonomy!;
  const metric = outcomeMetric(autonomy, active);
  const contract = outcomeViewContract(active);
  const metricLabel = t(`analytics.metric.${active}`);
  const trend = autonomy.trend[active.replaceAll("-", "_")] ??
    (active === "auto-resolution" ? autonomy.trend.auto_resolution_rate : undefined);

  return (
    <div class="stack outcome-view">
      <header class="outcome-intro">
        <div>
          <h2>{t(contract.titleKey)}</h2>
          <p>{t(contract.descriptionKey)}</p>
        </div>
        <span>{t(`analytics.${metric.direction}Better`)}</span>
      </header>
      {autonomy.synthetic ? (
        <section
          class="vertical-boundary-banner outcome-sample-boundary"
          role="note"
          aria-label={t("analytics.outcomes.simulatedTitle")}
        >
          <strong>{t("analytics.outcomes.simulatedTitle")}</strong>
          <span>{t("analytics.outcomes.simulatedEvidenceBoundary")}</span>
        </section>
      ) : null}
      {active === "cost-per-resolved-event" ? <CostReferenceNotice /> : null}
      <EvidenceStrip autonomy={autonomy} />
      <OutcomeKpis autonomy={autonomy} metric={metric} active={active} contract={contract} />
      <div class="outcome-analysis-grid">
        <OutcomeTrendChart values={trend ?? []} active={active} label={t("analytics.outcomes.trend", { metric: metricLabel })} />
        {active === "auto-resolution" ? (
          <GuardBoundary autonomy={autonomy} />
        ) : (
          <ProjectionGap heading={t(contract.analysisTitleKey)} message={t(contract.analysisUnavailableKey)} />
        )}
      </div>
      {contract.measuredBreakdown ? (
        <AutoResolutionBreakdown verticals={autonomy.verticals} />
      ) : (
        <ProjectionGap heading={t(contract.breakdownTitleKey)} message={t(contract.breakdownUnavailableKey)} />
      )}
      <OutcomeEvidenceLinks active={active} windowDays={autonomy.window_days} />
    </div>
  );
}

function EvidenceStrip({ autonomy }: { readonly autonomy: AutonomyPayload }) {
  const locale = getLocale() === "ko" ? "ko-KR" : "en-US";
  const coverage = autonomy.attribution.coverage;
  return (
    <div class="analytics-evidence">
      <strong>{autonomy.synthetic ? t("analytics.simulated") : t("analytics.measured")}</strong>
      <span>{t("analytics.window", { days: autonomy.window_days })}</span>
      <span>{t("analytics.samples", { count: autonomy.sample_size.toLocaleString(locale) })}</span>
      <span>
        {autonomy.confidence === null
          ? t("analytics.confidenceUnavailable")
          : t("analytics.confidence", { value: Math.round(autonomy.confidence * 100) })}
      </span>
      <span>{t("overview.evidence.source", { source: autonomy.source.name })}</span>
      <span>
        {coverage === null
          ? t("analytics.attributionCoverageUnavailable")
          : t("analytics.attributionCoverage", { value: Math.round(coverage * 100) })}
      </span>
      {autonomy.source.as_of ? (
        <span>{t("overview.evidence.asOf", { time: formatConsoleCompactTimestamp(autonomy.source.as_of) })}</span>
      ) : null}
    </div>
  );
}

function OutcomeKpis({
  autonomy,
  metric,
  active,
  contract,
}: {
  readonly autonomy: AutonomyPayload;
  readonly metric: MetricVsBaseline;
  readonly active: OutcomeKey;
  readonly contract: OutcomeViewContract;
}) {
  const locale = getLocale() === "ko" ? "ko-KR" : "en-US";
  const metricSampleSize = outcomeSampleSize(autonomy, active);
  const missingHint = t(outcomeGapKey(autonomy, active));
  const currentHint = metric.value === null
    ? missingHint
    : autonomy.confidence === null
      ? t("analytics.outcomes.provisionalHint")
      : undefined;
  const dataParam = currentRoute().search.get("data") === "sample" ? "sample" : null;
  const auditHref = (outcome?: string) => routeHref("audit", {
    params: { data: dataParam, window: `${autonomy.window_days}d`, outcome },
  });
  if (active === "auto-resolution") {
    const counts = autoResolutionCounts(autonomy.verticals);
    return (
      <KpiGrid>
        <KpiCard
          evidenceState={metric.value === null ? "not-measured" : "measured"}
          href={auditHref("auto")}
          label={t(contract.currentLabelKey)}
          value={metric.value === null ? kpiEvidenceLabel("not-measured") : formatOutcomeMetric(metric.value, active)}
          hint={currentHint}
        />
        <KpiCard
          evidenceState={metric.baseline === null ? "not-measured" : "measured"}
          href={auditHref("auto")}
          label={t("analytics.baseline")}
          value={metric.baseline === null ? t("analytics.outcomes.noBaseline") : formatOutcomeMetric(metric.baseline, active)}
          hint={metric.baseline === null ? t("analytics.outcomes.noBaselineHint") : undefined}
        />
        <KpiCard href={auditHref("auto")} label={t("analytics.outcomes.autoResolvedCount")} value={counts.resolved.toLocaleString(locale)} />
        <KpiCard href={auditHref()} label={t("analytics.outcomes.finalizedEventCount")} value={autonomy.finalization.finalized_events.toLocaleString(locale)} />
        <KpiCard href={auditHref()} label={t("analytics.outcomes.pendingFinalizationCount")} value={autonomy.finalization.pending_events.toLocaleString(locale)} />
        <KpiCard href={auditHref()} label={t("analytics.outcomes.adverseEventCount")} value={autonomy.finalization.adverse_events.toLocaleString(locale)} />
        <KpiCard href={auditHref()} label={t("analytics.outcomes.observedEventCount")} value={counts.observed.toLocaleString(locale)} />
      </KpiGrid>
    );
  }
  const hrefs: Readonly<Record<Exclude<OutcomeKey, "auto-resolution">, readonly [string, string, string, string]>> = {
    "human-touchpoints": [
      routeHref("hil-queue", { params: { data: dataParam } }),
      auditHref("hil"),
      routeHref("hil-queue", { params: { data: dataParam } }),
      auditHref("hil"),
    ],
    mttr: [
      routeHref("incidents", { params: { data: dataParam, status: "resolved" } }),
      routeHref("reports", { params: { data: dataParam } }),
      routeHref("incidents", { params: { data: dataParam, status: "resolved" } }),
      routeHref("reports", { params: { data: dataParam } }),
    ],
    "change-lead-time": [
      auditHref(),
      auditHref(),
      routeHref("promotion-gates", { params: { data: dataParam } }),
      auditHref(),
    ],
    "cost-per-resolved-event": [
      routeHref("llm-cost", { params: { data: dataParam } }),
      auditHref(),
      routeHref("llm-cost", { params: { data: dataParam } }),
      auditHref(),
    ],
  };
  const [currentHref, baselineHref, directionHref, sampleHref] = hrefs[active];
  return (
    <KpiGrid>
      <KpiCard
        evidenceState={metric.value === null ? "not-measured" : "measured"}
        href={currentHref}
        label={t(contract.currentLabelKey)}
        value={metric.value === null ? kpiEvidenceLabel("not-measured") : formatOutcomeMetric(metric.value, active)}
        hint={currentHint}
      />
      <KpiCard
        evidenceState={metric.baseline === null ? "not-measured" : "measured"}
        href={baselineHref}
        label={t("analytics.baseline")}
        value={metric.baseline === null ? t("analytics.outcomes.noBaseline") : formatOutcomeMetric(metric.baseline, active)}
        hint={metric.baseline === null ? t("analytics.outcomes.noBaselineHint") : undefined}
      />
      <KpiCard href={directionHref} label={t("analytics.direction")} value={t(`analytics.${metric.direction}Better`)} />
      <KpiCard href={sampleHref} label={t("analytics.sampleSize")} value={metricSampleSize.toLocaleString(locale)} />
    </KpiGrid>
  );
}

function OutcomeTrendChart({
  values,
  active,
  label,
}: {
  readonly values: readonly number[];
  readonly active: OutcomeKey;
  readonly label: string;
}) {
  if (values.length < 2) return <ProjectionGap heading={label} message={t("analytics.trendUnavailable")} />;
  return (
    <TrendChart
      className="analytics-trend"
      title={label}
      points={values.map((value, index) => ({ label: `${index + 1}`, value }))}
      formatValue={(value) => formatOutcomeMetric(value, active)}
      summary={formatOutcomeMetric(values.at(-1)!, active)}
      referenceLabel={t("analytics.median")}
    />
  );
}

function ProjectionGap({ heading, message }: { readonly heading: string; readonly message: string }) {
  return (
    <section class="analytics-panel outcome-projection-gap">
      <h3>{heading}</h3>
      <UnavailableState message={message} />
    </section>
  );
}

function GuardBoundary({ autonomy }: { readonly autonomy: AutonomyPayload }) {
  if (autonomy.guards.length === 0) {
    return <ProjectionGap heading={t("analytics.outcomes.guardBoundary")} message={t("analytics.outcomes.guardUnavailable")} />;
  }
  const columns: readonly Column<AutonomyPayload["guards"][number]>[] = [
    { key: "guard", header: t("analytics.guard"), render: (row) => t(`overview.guardFull.${row.key}`) },
    { key: "value", header: t("analytics.current"), render: (row) => `${(row.value * 100).toFixed(1)}%`, cellClass: "num" },
    {
      key: "status",
      header: t("analytics.status"),
      render: (row) => autonomy.synthetic
        ? <StatusPill kind="neutral" label={t("analytics.simulatedStatus")} />
        : <StatusPill kind={row.ok ? "success" : "danger"} label={t(row.ok ? "analytics.passing" : "analytics.blocked")} />,
    },
  ];
  return (
    <section class="analytics-panel">
      <h3>{t("analytics.outcomes.guardBoundary")}</h3>
      <DataTable columns={columns} rows={autonomy.guards} keyOf={(row) => row.key} />
    </section>
  );
}

function AutoResolutionBreakdown({ verticals }: { readonly verticals: readonly VerticalSummary[] }) {
  const params = Object.fromEntries(currentRoute().search.entries());
  const columns: readonly Column<VerticalSummary>[] = [
    {
      key: "vertical",
      header: t("analytics.verticalLabel"),
      render: (row) => row.key === "unattributed"
        ? <a href={routeHref("audit", { params })}>{t("analytics.unattributed")}</a>
        : <a href={routeHref("verticals", {
          segments: [verticalRouteSlug(row.key)],
          params,
        })}>{t(`overview.vertical.${row.key}`)}</a>,
    },
    { key: "events", header: t("analytics.events"), render: (row) => row.events, cellClass: "num" },
    { key: "resolved", header: t("analytics.autoResolved"), render: (row) => row.auto_resolved, cellClass: "num" },
    {
      key: "rate",
      header: t("analytics.resolutionRate"),
      render: (row) => row.events === 0 ? t("analytics.unavailable") : `${Math.round(row.auto_resolved / row.events * 100)}%`,
      cellClass: "num",
    },
    { key: "risks", header: t("analytics.openRisks"), render: (row) => row.open_risks, cellClass: "num" },
  ];
  return (
    <section class="analytics-panel">
      <h3>{t("analytics.outcomes.views.auto-resolution.breakdownTitle")}</h3>
      <DataTable columns={columns} rows={verticals} keyOf={(row) => row.key} />
    </section>
  );
}

function CostReferenceNotice() {
  return (
    <aside class="analytics-reference-note" role="note" aria-label={t("analytics.outcomes.costNoticeLabel")}>
      <span class="analytics-reference-icon" aria-hidden="true">i</span>
      <div>
        <strong>{t("analytics.outcomes.costNoticeTitle")}</strong>
        <p>{t("analytics.outcomes.costNoticeBody")}</p>
      </div>
    </aside>
  );
}

function OutcomeEvidenceLinks({ active, windowDays }: { readonly active: OutcomeKey; readonly windowDays: number }) {
  const audit = routeHref("audit", { params: { window: `${windowDays}d` } });
  const links: readonly (readonly [string, string])[] = active === "human-touchpoints"
    ? [[t("analytics.viewApprovals"), routeHref("hil-queue")], [t("analytics.viewAudit"), audit]]
    : active === "mttr"
      ? [[t("analytics.viewIncidents"), routeHref("incidents", { params: { status: "resolved" } })], [t("analytics.viewReports"), routeHref("reports")]]
      : active === "change-lead-time"
        ? [[t("analytics.viewAudit"), audit], [t("analytics.viewPromotion"), routeHref("promotion-gates")]]
        : active === "cost-per-resolved-event"
          ? [[t("analytics.viewLlmCost"), routeHref("llm-cost")], [t("analytics.viewAudit"), audit]]
          : [[t("analytics.viewAudit"), audit], [t("analytics.viewIncidents"), routeHref("incidents")]];
  return (
    <nav class="analytics-links" aria-label={t("analytics.relatedEvidence")}>
      {links.map(([label, href]) => <a key={href} href={href}>{label}<span aria-hidden="true">&rarr;</span></a>)}
    </nav>
  );
}

function verticalRouteSlug(payloadKey: string): string {
  if (payloadKey === "change_safety") return "change-safety";
  if (payloadKey === "cost") return "cost-governance";
  return payloadKey;
}
