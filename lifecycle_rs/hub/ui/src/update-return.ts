// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Words for the way back from an update: what stays, what would be missing, and why going back stopped.
import type { AzureDirectUpdateJob, AzureReturnPoint } from "./api";
import { formatTimestamp } from "./format";
import { tr, type HubLocale } from "./locale";

/** The way back of the shown installation. The Hub lists only its newest update. */
export function returnPointFor(points: readonly AzureReturnPoint[], group: string, subscription: string): AzureReturnPoint | null {
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  return points.find((point) => same(point.resource_group, group) && (!subscription || !point.subscription_id || same(point.subscription_id, subscription))) ?? null;
}

/** Stored records by what a person calls them. The first pattern that fits wins. */
const KINDS: readonly (readonly [pattern: RegExp, en: string, ko: string])[] = [
  [/^audit_log$|_audit(?:_|$)/, "Operation history", "운영 이력"],
  [/^change_|^external_itsm|^unauthorized_change/, "Changes and approvals", "변경과 승인"],
  [/incident|^case_history/, "Incidents", "장애 기록"],
  [/^conversation_|^question_|^channel_|^principal_conversation|^operator_memory|^user_/, "Conversations and personal settings", "대화와 개인 설정"],
  [/^agent_|^process_|^background_task|^task_worker|^llm_/, "Work of the agents", "에이전트 작업"],
  [/^cost_/, "Cost", "비용"],
  [/^code_security_|^mandatory_monitoring|finding$|^preventive_/, "Findings and required monitoring", "탐지 결과와 필수 모니터링"],
  [/^workflow_|^schedule|^python_task|^programmatic_/, "Automation", "자동화"],
  [/^document_|^knowledge_/, "Documents", "문서"],
  [/^inventory_|^ontology_|^topology_|^causal_|^kubernetes_/, "Resources and their connections", "리소스와 연결 관계"],
  [/^azure_telemetry|^telemetry_|^service_log|^operational_|^forecast_|^hot_/, "Measurements and logs", "측정값과 로그"],
  [/^state_kv$/, "Settings and state", "설정과 상태"],
];

export interface RecordGroup {
  name: string;
  count: number;
}

/** Counts of tables, added up by what a person calls them, the most first. */
export function recordGroups(counts: Readonly<Record<string, number>>, locale: HubLocale): RecordGroup[] {
  const sums = new Map<string, number>();
  for (const [table, count] of Object.entries(counts)) {
    if (!(count > 0)) continue;
    const kind = KINDS.find(([pattern]) => pattern.test(table));
    const name = kind ? tr(locale, kind[1], kind[2]) : tr(locale, "Other", "그 밖의 기록");
    sums.set(name, (sums.get(name) ?? 0) + count);
  }
  return [...sums].map(([name, count]) => ({ name, count })).sort((a, b) => b.count - a.count);
}

export function sum(counts: Readonly<Record<string, number>> | undefined): number {
  return Object.values(counts ?? {}).reduce((total, count) => total + count, 0);
}

export function countText(count: number, locale: HubLocale): string {
  const number = count.toLocaleString(locale === "ko" ? "ko-KR" : "en-US");
  return tr(locale, `${number} record${count === 1 ? "" : "s"}`, `${number}건`);
}

/** Whether the stored records are still there after an update. Nothing when they were not counted. */
export function recordsKeptText(job: AzureDirectUpdateJob, locale: HubLocale): string {
  const records = job.return_point?.records;
  if (!records?.before || !records.after) return "";
  const { before, after } = records;
  const removed = new Set((job.database?.removes ?? []).map((row) => row.table));
  const fewer = Object.keys(before).filter((table) => !removed.has(table) && (after[table] ?? 0) < before[table]!);
  const total = countText(sum(before), locale);
  if (fewer.length === 0) return tr(locale, `Unchanged. ${total} counted before and after the update`, `그대로 있습니다. 업데이트 전후로 ${total}을 세어 확인했습니다`);
  // FDAI keeps running during an update and also cleans up old records.
  return tr(locale, `${total} before the update. Fewer rows afterwards in: ${fewer.join(", ")}`, `업데이트 전 ${total}. 이후 행이 줄어든 표: ${fewer.join(", ")}`);
}

/** Until when the stored data can go back. */
export function returnLimitText(point: AzureReturnPoint, locale: HubLocale): string {
  return point.managed
    ? tr(locale, "As long as Azure keeps the backup of that time", "Azure가 그 시각의 백업을 보관하는 동안")
    : tr(locale, "Until the next update", "다음 업데이트 전까지");
}

export function returnTitle(job: AzureDirectUpdateJob, locale: HubLocale): string {
  const mode = job.go_back?.mode;
  if (job.phase === "running") {
    if (job.dry_run) return tr(locale, "Counting the records that would be missing", "빠지게 될 기록을 세는 중");
    if (mode === "undo") return tr(locale, "Bringing the later data back", "나중 데이터를 다시 가져오는 중");
    return tr(locale, "Going back to the earlier version", "이전 버전으로 되돌리는 중");
  }
  if (job.phase !== "ready") {
    return job.dry_run
      ? tr(locale, "The data cannot go back", "데이터를 되돌릴 수 없습니다")
      : tr(locale, "Going back stopped", "되돌리기를 끝내지 못했습니다");
  }
  if (job.dry_run) {
    return sum(job.returned?.lost) > 0
      ? tr(locale, "These records would be missing", "되돌리면 이 기록이 빠집니다")
      : tr(locale, "No record would be missing", "되돌려도 빠지는 기록이 없습니다");
  }
  if (mode === "undo") return tr(locale, "The later data is back", "나중 데이터를 다시 씁니다");
  const version = job.resolved_version ? `v${job.resolved_version}` : tr(locale, "the earlier version", "이전 버전");
  return mode === "data"
    ? tr(locale, `FDAI is back at ${version} with the data of that time`, `앱과 데이터를 ${version} 때로 되돌렸습니다`)
    : tr(locale, `FDAI runs ${version} again`, `앱을 ${version}으로 되돌렸습니다`);
}

/** Why going back stopped. */
export function returnCause(job: AzureDirectUpdateJob, locale: HubLocale): string {
  switch (job.returned?.result === "blocked" ? job.returned.reason : "") {
    case "no_return_point":
      return tr(locale, "The copy from before the update no longer exists.", "업데이트 전 사본이 남아 있지 않습니다.");
    case "unreachable":
      return tr(locale, "The database did not answer. Check that its server is running.", "데이터베이스가 응답하지 않습니다. 서버가 켜져 있는지 확인하세요.");
    case "other_point":
      return tr(locale, "A later update has replaced the copy from before this update.", "그 뒤의 업데이트가 사본을 새로 만들어, 이 업데이트 전으로는 되돌릴 수 없습니다.");
    case "no_room":
      return tr(locale, "The volume of the database has no room for a second copy. Enlarge the volume, then start again.", "데이터베이스 볼륨에 사본을 펼칠 공간이 부족합니다. 볼륨을 늘린 뒤 다시 시작하세요.");
    case "unreadable":
      return tr(locale, "The copy from before the update could not be read in full.", "업데이트 전 사본을 끝까지 읽지 못했습니다.");
    case "in_use":
      return tr(locale, "Programs kept using the database, so it could not be exchanged. Start again at a quieter time.", "다른 프로그램이 데이터베이스를 계속 쓰고 있어 바꾸지 못했습니다. 한가한 시간에 다시 시작하세요.");
    case "nothing_kept":
      return tr(locale, "The later data is no longer kept.", "나중 데이터가 더는 남아 있지 않습니다.");
    default:
      return job.message.replace(/^ERROR:\s*/, "");
  }
}

/** What runs now after going back stopped. */
export function stateAfterReturnFailure(job: AzureDirectUpdateJob, locale: HubLocale): string {
  if (job.dry_run || job.go_back?.mode === "undo") {
    return tr(locale, "Nothing was changed. FDAI runs as before.", "아무것도 바뀌지 않았습니다. FDAI는 전과 같이 실행됩니다.");
  }
  const appsWentBack = (job.stage_log ?? []).some((stage) => stage.id === "rollout" && stage.state === "done");
  return appsWentBack
    ? tr(locale, "The apps run the earlier version. The stored data was not changed.", "앱은 이전 버전으로 실행됩니다. 저장된 데이터는 바뀌지 않았습니다.")
    : tr(locale, "The stored data was not changed. The log shows which version each app runs.", "저장된 데이터는 바뀌지 않았습니다. 앱별로 실행 중인 버전은 로그에 있습니다.");
}

export function timeText(value: string | null | undefined, locale: HubLocale): string {
  return value ? formatTimestamp(value, undefined, locale) : "";
}

/** The first Console version that reads past changes from Azure again. */
const CHANGE_HISTORY_SINCE = [0, 7, 23] as const;

/** Where the Console fills the changes that were made in Azure during the time that was set aside, or null. */
export function changeHistoryUrl(consoleUrl: string | null, version: string | undefined): string | null {
  const parts = /^v?(\d+)\.(\d+)\.(\d+)/.exec(version ?? "")?.slice(1).map(Number);
  if (!consoleUrl || !parts) return null;
  const at = CHANGE_HISTORY_SINCE.findIndex((want, index) => parts[index] !== want);
  if (at >= 0 && parts[at]! < CHANGE_HISTORY_SINCE[at]!) return null;
  return `${consoleUrl.replace(/\/+$/, "")}/operations/change-history`;
}
