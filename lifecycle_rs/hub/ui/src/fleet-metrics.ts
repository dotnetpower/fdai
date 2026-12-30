// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { InstallationSummary, LifecycleStage, ReportFreshness } from "./api";
import { tr, type HubLocale } from "./locale";

export const UNREPORTED_VERSION_KEY = "__unreported__";

export interface VersionDistributionBucket {
  readonly key: string;
  readonly label: string;
  readonly count: number;
  readonly percent: number;
  readonly unreported: boolean;
}

export type OperatorRowStatus =
  | "running"
  | "update_available"
  | "upgrade_pending"
  | "awaiting_agent"
  | "stale"
  | "attention";

export interface OperatorStatusInfo {
  readonly key: OperatorRowStatus;
  readonly variant: "ok" | "info" | "warn" | "fail" | "mute";
  readonly label: string;
  readonly detail: string | null;
}

export interface FleetCounts {
  readonly total: number;
  readonly running: number;
  readonly actionNeeded: number;
  readonly awaitingAgent: number;
}

export function resolveReportFreshness(
  row: {
    report_freshness?: ReportFreshness | undefined;
    current_release: string | null;
    reported_at?: string | undefined;
  },
  now: Date = new Date(),
): ReportFreshness {
  if (row.report_freshness) return row.report_freshness;
  if (!row.current_release) return "never_reported";
  if (!row.reported_at) return "stale";
  const parsed = Date.parse(row.reported_at);
  if (Number.isNaN(parsed)) return "stale";
  return now.getTime() - parsed <= 86_400_000 ? "recent" : "stale";
}

export function resolveLifecycleStage(
  row: Pick<
    InstallationSummary,
    "lifecycle_stage" | "current_release" | "target_release_id" | "open_plan_id" | "outcome" | "health"
  >,
): LifecycleStage {
  if (row.lifecycle_stage) return row.lifecycle_stage;
  const hasOpenPlan = Boolean(row.open_plan_id || row.outcome === "issued");
  if (!row.current_release) {
    return hasOpenPlan ? "plan_issued_awaiting_agent" : "enrolled_awaiting_report";
  }
  if (hasOpenPlan) return "upgrade_plan_issued";
  if (row.target_release_id && row.target_release_id !== row.current_release) {
    return "upgrade_available";
  }
  if (row.health !== "healthy") return "attention_needed";
  return "up_to_date";
}

export function freshnessLabel(freshness: ReportFreshness, locale: HubLocale): string {
  if (freshness === "recent") return tr(locale, "Recent report", "최근 보고");
  if (freshness === "stale") return tr(locale, "Report stale", "보고 지연");
  return tr(locale, "Never reported", "미보고");
}

export function freshnessBadgeVariant(freshness: ReportFreshness): "ok" | "warn" | "mute" {
  if (freshness === "recent") return "ok";
  if (freshness === "stale") return "warn";
  return "mute";
}

export function stageLabel(stage: LifecycleStage, locale: HubLocale): string {
  switch (stage) {
    case "plan_issued_awaiting_agent":
      return tr(locale, "Plan issued · awaiting agent", "계획 발급됨 · 에이전트 대기");
    case "enrolled_awaiting_report":
      return tr(locale, "Enrolled · no report yet", "등록됨 · 최초 보고 대기");
    case "upgrade_plan_issued":
      return tr(locale, "Upgrade plan issued", "업그레이드 계획 발급됨");
    case "upgrade_available":
      return tr(locale, "Upgrade available", "업그레이드 가능");
    case "attention_needed":
      return tr(locale, "Attention needed", "상태 확인 필요");
    case "up_to_date":
      return tr(locale, "Up to date", "최신 상태");
  }
}

export function resolveOperatorStatus(
  row: Pick<
    InstallationSummary,
    | "current_release"
    | "target_release_id"
    | "open_plan_id"
    | "outcome"
    | "health"
    | "report_freshness"
    | "reported_at"
  >,
  locale: HubLocale,
  now: Date = new Date(),
): OperatorStatusInfo {
  const hasOpenPlan = Boolean(row.open_plan_id || row.outcome === "issued");
  if (!row.current_release) {
    return {
      key: "awaiting_agent",
      variant: "mute",
      label: tr(locale, "Awaiting connection", "연결 대기"),
      detail: hasOpenPlan
        ? tr(locale, "Deployment Plan ready", "배포 계획 준비됨")
        : tr(locale, "Waiting for first report", "에이전트 최초 보고 대기"),
    };
  }
  if (row.health === "unhealthy" || row.health === "degraded") {
    return {
      key: "attention",
      variant: row.health === "unhealthy" ? "fail" : "warn",
      label: tr(locale, "Needs attention", "점검 필요"),
      detail:
        row.health === "unhealthy"
          ? tr(locale, "Unhealthy", "비정상 상태")
          : tr(locale, "Degraded", "성능 저하"),
    };
  }
  const freshness = resolveReportFreshness(row, now);
  if (freshness === "stale") {
    return {
      key: "stale",
      variant: "warn",
      label: tr(locale, "Response delayed", "응답 지연"),
      detail: null,
    };
  }
  const hasVersionDrift = Boolean(row.target_release_id) && row.target_release_id !== row.current_release;
  if (hasOpenPlan && hasVersionDrift) {
    return {
      key: "upgrade_pending",
      variant: "info",
      label: tr(locale, "Update pending", "업데이트 대기"),
      detail: tr(locale, `Plan issued for v${row.target_release_id}`, `v${row.target_release_id} 계획 발급됨`),
    };
  }
  if (hasVersionDrift) {
    return {
      key: "update_available",
      variant: "info",
      label: tr(locale, "Update available", "업데이트 가능"),
      detail: tr(locale, `v${row.target_release_id} available`, `v${row.target_release_id} 적용 가능`),
    };
  }
  return {
    key: "running",
    variant: "ok",
    label: tr(locale, "Running", "실행 중"),
    detail: null,
  };
}

export function computeFleetCounts(
  rows: readonly InstallationSummary[],
  now: Date = new Date(),
): FleetCounts {
  let running = 0;
  let actionNeeded = 0;
  let awaitingAgent = 0;
  for (const row of rows) {
    const status = resolveOperatorStatus(row, "en", now).key;
    if (status === "running") running += 1;
    else if (status === "awaiting_agent") awaitingAgent += 1;
    else actionNeeded += 1;
  }
  return { total: rows.length, running, actionNeeded, awaitingAgent };
}

export function computeVersionDistribution(
  rows: readonly InstallationSummary[],
  locale: HubLocale,
): VersionDistributionBucket[] {
  if (rows.length === 0) return [];
  const counts = new Map<string, number>();
  for (const row of rows) {
    const key = row.current_release?.trim() || UNREPORTED_VERSION_KEY;
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const total = rows.length;
  return [...counts.entries()]
    .sort(([aKey, aCount], [bKey, bCount]) => {
      if (aKey === UNREPORTED_VERSION_KEY) return 1;
      if (bKey === UNREPORTED_VERSION_KEY) return -1;
      return bCount - aCount || bKey.localeCompare(aKey);
    })
    .map(([key, count]) => ({
      key,
      label:
        key === UNREPORTED_VERSION_KEY
          ? tr(locale, "Unreported / awaiting agent", "미보고 · 에이전트 대기")
          : `v${key}`,
      count,
      percent: Math.round((count / total) * 100),
      unreported: key === UNREPORTED_VERSION_KEY,
    }));
}

/** Key of an installed agent. A request with any other key can be approved, but connects nothing. */
const AGENT_KEY_FILE = "/state/agent-ed25519.pkcs8";

/**
 * Sends the enrollment request from inside the installed agent, so that it carries the key and the
 * ID that the agent uses from then on. The agent image has no shell, hence the lookup outside it.
 */
export function buildAgentConnectCommand(params: {
  runtime: "aks" | "aca";
  resourceGroup: string;
  subscriptionId: string;
  region: string;
  channel: string;
}): string {
  const quoted = (value: string) => `'${value.trim().replace(/'/g, "'\\''")}'`;
  const options = [
    `--channel ${params.channel.trim() || "RELEASE"}`,
    ...(params.region.trim() ? [`--region ${params.region.trim()}`] : []),
    `--key-file ${AGENT_KEY_FILE}`,
  ].join(" ");
  if (params.runtime === "aks") {
    return [
      "AGENT=deploy/fdai-lifecycle-agent",
      `setting() { kubectl -n fdai get "$AGENT" -o jsonpath="{.spec.template.spec.containers[0].env[?(@.name=='$1')].value}"; }`,
      `kubectl -n fdai exec "$AGENT" -- /usr/local/bin/fdai-agent enroll \\`,
      `  --hub-url "$(setting FDAI_AGENT_HUB_URL)" --installation-id "$(setting FDAI_AGENT_INSTALLATION_ID)" \\`,
      `  ${options}`,
    ].join("\n");
  }
  const at = [
    `-g ${quoted(params.resourceGroup || "<resource-group>")}`,
    ...(params.subscriptionId.trim() ? [`--subscription ${quoted(params.subscriptionId)}`] : []),
  ].join(" ");
  return [
    `AT=(${at})`,
    `AGENT=$(az containerapp list "\${AT[@]}" --query "[?contains(name,'lifecycle-agent')].name | [0]" -o tsv)`,
    `setting() { az containerapp show "\${AT[@]}" -n "$AGENT" --query "properties.template.containers[0].env[?name=='$1'].value | [0]" -o tsv; }`,
    `az containerapp exec "\${AT[@]}" -n "$AGENT" --command "/usr/local/bin/fdai-agent enroll \\`,
    `  --hub-url $(setting FDAI_AGENT_HUB_URL) --installation-id $(setting FDAI_AGENT_INSTALLATION_ID) \\`,
    `  ${options}"`,
  ].join("\n");
}

export function buildAzureDeployCommand(params: {
  runtime: "aks" | "container-apps";
  database: "managed" | "self-hosted";
  region: string;
  edition: string;
  releaseHubUrl: string;
  channel?: string;
  releaseId?: string;
  dryRun?: boolean;
}): string {
  const rt = params.runtime === "container-apps" ? "aca" : "aks";
  const parts = [
    "bash scripts/deployment/azure/deploy-console-azure.sh",
    `--runtime ${rt}`,
    `--database ${params.database}`,
    `--region ${params.region || "koreacentral"}`,
    `--edition ${params.edition || "lite-observe-alert"}`,
  ];
  if (params.releaseHubUrl.trim()) {
    parts.push(`--release-hub-url ${params.releaseHubUrl.trim().replace(/\/+$/, "")}`);
  }
  if (params.channel?.trim()) {
    parts.push(`--channel ${params.channel.trim()}`);
  }
  if (params.releaseId?.trim()) {
    parts.push(`--image-tag ${params.releaseId.trim()}`);
  }
  if (params.dryRun) {
    parts.push("--dry-run");
  }
  return parts.join(" \\\n  ");
}
