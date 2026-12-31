// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// What a running or finished Azure update means for a person: its stages, the time that is left,
// the work it does now, what a failure left behind, and which addresses it could not reach.
import type { AzureDirectUpdateJob, AzureRestoreDrillMode, AzureUpdateGoBack, AzureUpdateStage } from "./api";
import { tr, type HubLocale } from "./locale";

export interface StageInfo {
  id: string;
  en: string;
  ko: string;
  /** Seconds that the stage took in a measured update of three apps on Container Apps. */
  usual: number;
}

export const LIVE_STAGES: readonly StageInfo[] = [
  { id: "inspect", en: "Find the installation", ko: "설치 확인", usual: 13 },
  { id: "release", en: "Check the signature", ko: "서명 확인", usual: 3 },
  { id: "plan", en: "Plan the changes", ko: "변경 계획", usual: 98 },
  { id: "images", en: "Copy the images", ko: "이미지 준비", usual: 90 },
  { id: "database", en: "Update the database", ko: "데이터베이스 변경", usual: 60 },
  { id: "rollout", en: "Replace the apps", ko: "앱 교체", usual: 125 },
  { id: "settings", en: "Apply settings", ko: "설정 적용", usual: 10 },
  { id: "verify", en: "Final check", ko: "마지막 확인", usual: 12 },
];

/** A check stops after the plan and changes nothing. */
export const CHECK_STAGES: readonly StageInfo[] = LIVE_STAGES.slice(0, 3);

/** A job in the network of the apps gets an image. */
const NETWORK_STAGE: StageInfo = { id: "network", en: "Try the network of the apps", ko: "앱 네트워크 시험", usual: 75 };
export const NETWORK_CHECK_STAGES: readonly StageInfo[] = [...CHECK_STAGES, NETWORK_STAGE];

/** A check that also tries the change in the database and undoes it. */
export const DATABASE_CHECK_STAGES: readonly StageInfo[] = [
  ...CHECK_STAGES,
  { id: "database", en: "Try the database change", ko: "데이터베이스 변경 시험", usual: 90 },
];

const RETURN_STAGES: Readonly<Record<AzureUpdateGoBack["mode"], readonly StageInfo[]>> = {
  apps: [{ id: "rollout", en: "Start the earlier apps", ko: "이전 앱 시작", usual: 125 }],
  data: [
    { id: "rollout", en: "Start the earlier apps", ko: "이전 앱 시작", usual: 125 },
    { id: "database", en: "Take the data back", ko: "데이터 되돌리기", usual: 150 },
  ],
  undo: [{ id: "database", en: "Bring the later data back", ko: "나중 데이터 가져오기", usual: 90 }],
};
const RETURN_CHECK_STAGES: readonly StageInfo[] = [{ id: "database", en: "Count the records", ko: "기록 세기", usual: 260 }];

const DELETE_STAGE: StageInfo = { id: "delete", en: "Delete the temporary server", ko: "임시 서버 삭제", usual: 120 };
const DRILL_STAGES: Readonly<Record<AzureRestoreDrillMode, readonly StageInfo[]>> = {
  plan: LIVE_STAGES.slice(0, 1),
  run: [
    ...CHECK_STAGES,
    { id: "restore", en: "Restore the backup", ko: "백업 복원", usual: 600 },
    { id: "read", en: "Read all records", ko: "모든 기록 읽기", usual: 240 },
    DELETE_STAGE,
  ],
  clean: [DELETE_STAGE],
};

/** Stage names that a Hub used before the script announced its stages. */
const LEGACY_STAGE: Readonly<Record<string, string>> = {
  discover: "inspect", resolve: "release", preflight: "plan", plan: "plan", import: "images",
  migrate: "database", rollout: "rollout", auth_repair: "settings", verify: "verify", done: "verify",
};

export type StageState = "done" | "now" | "failed" | "wait";
export interface StageRow extends StageInfo {
  state: StageState;
  startedAt: number | null;
  seconds: number | null;
  /** The run passed this stage without doing it, such as the database when its change is left out. */
  skipped: boolean;
}

function time(value: string | null | undefined): number | null {
  const at = value ? Date.parse(value) : Number.NaN;
  return Number.isNaN(at) ? null : at;
}

export function stagesOf(job: Pick<AzureDirectUpdateJob, "dry_run" | "check_database" | "go_back" | "drill"> & { cli_command?: string }): readonly StageInfo[] {
  if (job.go_back) return job.dry_run ? RETURN_CHECK_STAGES : RETURN_STAGES[job.go_back.mode];
  if (job.drill) return DRILL_STAGES[job.drill.mode] ?? DRILL_STAGES.run;
  if (!job.dry_run) return LIVE_STAGES;
  const stages = job.check_database ? DATABASE_CHECK_STAGES : CHECK_STAGES;
  return job.cli_command?.includes("--check-pull") ? [...stages.slice(0, 3), NETWORK_STAGE, ...stages.slice(3)] : stages;
}

/** Every stage of the run with its state. `now` is the clock of the Hub in milliseconds. */
export function stageRows(job: AzureDirectUpdateJob, now: number): StageRow[] {
  const stages = stagesOf(job);
  const log = new Map<string, AzureUpdateStage>((job.stage_log ?? []).map((entry) => [entry.id, entry]));
  const current = log.size > 0
    ? [...log.values()].at(-1)!.id
    : LEGACY_STAGE[job.stage] ?? stages[0]!.id;
  const at = Math.max(0, stages.findIndex((stage) => stage.id === current));
  return stages.map((stage, index) => {
    const entry = log.get(stage.id);
    const startedAt = time(entry?.started_at);
    const finishedAt = time(entry?.finished_at);
    let state: StageState = index < at ? "done" : "wait";
    if (job.phase === "ready") state = "done";
    else if (index === at) state = job.phase === "running" ? (entry?.state === "done" || entry?.state === "skipped" ? "done" : "now") : "failed";
    const end = finishedAt ?? (state === "now" ? now : null);
    return {
      ...stage,
      state,
      startedAt,
      skipped: entry?.state === "skipped",
      seconds: startedAt !== null && end !== null ? Math.max(0, Math.round((end - startedAt) / 1000)) : null,
    };
  });
}

/** Stage that runs or failed, else the last one. */
export function currentStage(rows: readonly StageRow[]): StageRow {
  return rows.find((row) => row.state === "now" || row.state === "failed") ?? rows.find((row) => row.state === "wait") ?? rows.at(-1)!;
}

/** Seconds that are probably left. A stage that takes longer than usual never counts below zero. */
export function secondsLeft(rows: readonly StageRow[]): number {
  return rows.reduce((sum, row) => {
    if (row.state === "wait") return sum + row.usual;
    if (row.state === "now") return sum + Math.max(0, row.usual - (row.seconds ?? 0));
    return sum;
  }, 0);
}

export function usualMinutes(stages: readonly StageInfo[]): number {
  return Math.max(1, Math.round(stages.reduce((sum, stage) => sum + stage.usual, 0) / 60));
}

export function durationText(seconds: number, locale: HubLocale): string {
  const minutes = Math.floor(seconds / 60);
  const rest = seconds % 60;
  if (minutes === 0) return tr(locale, `${rest} s`, `${rest}초`);
  if (minutes >= 10 || rest === 0) return tr(locale, `${minutes} min`, `${minutes}분`);
  return tr(locale, `${minutes} min ${rest} s`, `${minutes}분 ${rest}초`);
}

function rolloutIsSlow(rows: readonly StageRow[]): boolean {
  const now = rows.find((row) => row.state === "now");
  return now?.id === "rollout" && (now.seconds ?? 0) > now.usual * 2;
}

/** Azure keeps trying for more than 20 minutes when it can't get an image. The earlier app serves all that time. */
export function slowRolloutText(rows: readonly StageRow[], locale: HubLocale): string | null {
  if (!rolloutIsSlow(rows)) return null;
  return tr(
    locale,
    "The running app keeps working while Azure prepares the new one. If a firewall blocks the download, Azure can take about 20 minutes to give up. The Hub then puts the apps back to the earlier version by itself.",
    "Azure가 새 앱을 준비하는 동안 지금 앱은 계속 작동합니다. 방화벽이 다운로드를 막고 있으면 Azure가 포기하기까지 20분쯤 걸릴 수 있습니다. 그러면 Hub가 앱을 이전 버전으로 자동으로 되돌립니다.",
  );
}

export function timeLeftText(rows: readonly StageRow[], locale: HubLocale): string {
  const now = rows.find((row) => row.state === "now");
  if (now?.id === "database" && (now.seconds ?? 0) > now.usual) {
    return tr(locale, "Takes longer with a lot of data", "데이터가 많아 더 걸립니다");
  }
  if (rolloutIsSlow(rows)) return tr(locale, "Takes longer than usual", "평소보다 오래 걸립니다");
  const left = secondsLeft(rows);
  if (left <= 5) return tr(locale, "Almost done", "거의 끝났습니다");
  if (left < 60) return tr(locale, "Less than 1 min left", "1분 안에 끝납니다");
  const minutes = Math.round(left / 60);
  return tr(locale, `About ${minutes} min left`, `약 ${minutes}분 남음`);
}

export function elapsedSeconds(job: AzureDirectUpdateJob, now: number): number {
  const start = time(job.started_at);
  const end = time(job.finished_at) ?? now;
  return start === null ? 0 : Math.max(0, Math.round((end - start) / 1000));
}

const COMPONENT_NAMES: Readonly<Record<string, readonly [en: string, ko: string]>> = {
  "console-v1": ["Console", "Console"],
  "operator-service": ["Operator", "Operator"],
  "core-control-plane": ["Core", "Core"],
  "pg-migrator": ["Database tool", "데이터베이스 도구"],
  "isolated-executor": ["Executor", "실행기"],
  "document-ingestion-api": ["Document API", "문서 API"],
  "document-processing-worker": ["Document worker", "문서 작업기"],
  "lifecycle-agent": ["Lifecycle Agent", "Lifecycle Agent"],
};

export function componentName(id: string, locale: HubLocale): string {
  const name = COMPONENT_NAMES[id];
  return name ? tr(locale, name[0], name[1]) : id;
}

type Activity = readonly [pattern: RegExp, en: string, ko: string];
/** `$1` stands for the first group: the name of an app, or the id of a component. */
const ACTIVITIES: readonly Activity[] = [
  [/Azure restores the backup/, "Azure restores its backup into a temporary server", "Azure가 백업을 임시 서버에 복원하는 중"],
  [/Reading all restored records/, "Reading all restored records", "복원한 기록을 모두 읽는 중"],
  [/Deleting (?:the|its) temporary (?:database )?server/, "Deleting the temporary server", "임시 서버 지우는 중"],
  [/ROLLBACK/, "Restoring the earlier version", "이전 버전으로 되돌리는 중"],
  [/Starting (\S+), which was stopped/, "Starting $1, which was stopped", "정지된 $1 켜는 중"],
  [/Importing \S*\/fdai-([a-z0-9-]+)@/, "Copying the $1 image", "$1 이미지 가져오는 중"],
  [/Importing DB migrator/, "Copying the database tool image", "데이터베이스 도구 이미지 가져오는 중"],
  [/Copied \d+ image signatures/, "Copied the image signatures", "이미지 서명 복사 완료"],
  [/Running (?:ACA|AKS) DB migration/, "Bringing the database to the new version", "데이터베이스를 새 버전에 맞추는 중"],
  [/Trying whether the apps can get an image/, "Getting an image through the network of the apps", "앱 네트워크에서 이미지를 받아 보는 중"],
  [/Checking the database with the changes/, "Trying the change with the stored data", "저장된 데이터로 변경을 시험하는 중"],
  [/DB migration job succeeded/, "The database is ready", "데이터베이스 준비 완료"],
  [/Rolling out ([a-z0-9-]+) \(/, "Replacing $1", "$1 교체 중"],
  [/Waiting for (?:ACA revision|AKS\S*|\S+) readiness on ([a-z0-9-]+)/, "Waiting until $1 is ready", "$1 준비를 기다리는 중"],
  [/Verified ([a-z0-9-]+) \(/, "$1 runs the new version", "$1 새 버전 확인"],
  [/Repairing Easy Auth/, "Repairing the sign-in settings", "로그인 설정 고치는 중"],
  [/Updating observer access/, "Updating the read permissions", "읽기 권한 맞추는 중"],
  [/Running auth & configuration preflight/, "Checking sign-in, permissions, and network", "로그인, 권한, 네트워크 확인 중"],
  [/Querying Release Hub catalog/, "Reading the release list", "릴리스 목록 확인 중"],
  [/Inspecting existing installation/, "Reading the installed resources", "설치된 리소스 확인 중"],
  [/Verifying live console/, "Checking that the Console answers", "Console 응답 확인 중"],
];

/** The newest step in the log that a person understands, or nothing. */
export function activityText(job: AzureDirectUpdateJob, locale: HubLocale): string {
  const last = job.stage_log?.at(-1);
  if (job.database_progress && last?.id === "database" && last.state === "running") {
    const [done, total] = job.database_progress;
    return tr(locale, `Database change ${done} of ${total}`, `데이터베이스 변경 ${total}건 중 ${done}번째`);
  }
  for (let i = job.logs.length - 1; i >= 0; i -= 1) {
    const message = job.logs[i]!.message;
    for (const [pattern, en, ko] of ACTIVITIES) {
      const match = pattern.exec(message);
      if (match) return tr(locale, en, ko).replace("$1", componentName(match[1] ?? "", locale));
    }
  }
  return "";
}

/** What the installation looks like after a run that did not finish. */
export function stateAfterFailure(job: AzureDirectUpdateJob, locale: HubLocale): string {
  const names = (state: string) =>
    [...new Set((job.rollouts ?? []).filter((row) => row.state === state).map((row) => componentName(row.component, locale)))].join(", ");
  const broken = names("restore_failed");
  if (broken) {
    return tr(
      locale,
      `Could not be brought back to the earlier version: ${broken}. See the report for the command that restores it.`,
      `이전 버전으로 되돌리지 못한 앱: ${broken}. 되돌리는 명령은 보고서에 있습니다.`,
    );
  }
  const restored = names("restored");
  if (restored) {
    if ((job.database?.removes ?? []).length === 0) {
      return tr(
        locale,
        `Running the earlier version again: ${restored}. The stored data is still there. Only the structure of the database is that of the new version.`,
        `이전 버전으로 다시 실행 중인 앱: ${restored}. 저장된 데이터는 그대로이고, 데이터베이스 구조만 새 버전에 맞춰져 있습니다.`,
      );
    }
    return tr(
      locale,
      `Running the earlier version again: ${restored}. The database keeps the changes of the new version.`,
      `이전 버전으로 다시 실행 중인 앱: ${restored}. 데이터베이스에는 새 버전의 변경이 남아 있습니다.`,
    );
  }
  const stage = currentStage(stageRows(job, 0)).id;
  if (job.dry_run || job.error_code === "update_guard_blocked" || ["inspect", "release", "plan", "network"].includes(stage)) {
    return tr(locale, "Nothing was changed. FDAI runs as before.", "아무것도 바뀌지 않았습니다. FDAI는 전과 같이 실행됩니다.");
  }
  if (stage === "images") {
    return tr(locale, "The apps and the database were not changed.", "앱과 데이터베이스는 바뀌지 않았습니다.");
  }
  if (stage === "database" && job.database?.result === "failed") {
    const applied = job.database.applied ?? 0;
    return tr(
      locale,
      `The apps still run the earlier version. The failed change was undone${applied > 0 ? `, and ${applied} earlier change(s) stay` : ""}. The next update continues there.`,
      `앱은 이전 버전 그대로 실행됩니다. 실패한 변경은 되돌렸${applied > 0 ? `고, 먼저 끝난 변경 ${applied}건은 남아 있습니다` : "습니다"}. 다음 업데이트는 그 자리부터 이어집니다.`,
    );
  }
  if (stage === "database") {
    return tr(
      locale,
      "The apps still run the earlier version. The report shows how far the database change came.",
      "앱은 이전 버전 그대로 실행됩니다. 데이터베이스 변경이 어디까지 됐는지는 보고서에 있습니다.",
    );
  }
  const updated = names("done");
  return updated
    ? tr(locale, `Already running the new version: ${updated}.`, `이미 새 버전으로 실행 중인 앱: ${updated}.`)
    : tr(locale, "The report shows which version runs now.", "지금 실행 중인 버전은 보고서에 있습니다.");
}

export interface BlockedAddress {
  host: string;
  purpose: readonly [en: string, ko: string];
  /** The address was needed inside Azure, not on this computer. */
  fromAzure: boolean;
}

const HOST = "([a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)+)";
const UNREACHABLE: readonly RegExp[] = [
  `could not resolve host:? ${HOST}`,
  `failed to connect to ${HOST}`,
  `failed to resolve '?${HOST}`,
  `httpsconnectionpool\\(host='${HOST}'`,
  `dial tcp:? (?:lookup )?${HOST}`,
  `(?:connection to|connect to|connecting to) ${HOST}(?::\\d+)? (?:timed out|refused|was reset)`,
  `failed to fetch release hub catalog from https://${HOST}`,
].map((source) => new RegExp(source, "gi"));

const PURPOSES: readonly (readonly [RegExp, string, string])[] = [
  [/^(?:[a-z0-9-]+-)?hub\./, "Release list", "릴리스 목록"],
  [/^login\.|sts\.windows\.net$/, "Azure sign-in", "Azure 로그인"],
  [/^management\./, "Azure management", "Azure 관리"],
  [/^graph\./, "App registration (Entra ID)", "앱 등록 (Entra ID)"],
  [/\.vault\.azure\.net$/, "Key Vault", "Key Vault"],
  [/azurecr\.io$|^mcr\.|\.blob\.core\.windows\.net$/, "App images", "앱 이미지"],
  [/github|ghcr/, "Tools", "도구"],
];

/** Addresses that the run could not reach, from the words of curl, Azure CLI, and Azure itself. */
export function blockedAddresses(job: AzureDirectUpdateJob): BlockedAddress[] {
  if (job.phase !== "failed") return [];
  const found = new Map<string, BlockedAddress>();
  for (const text of [...job.logs.map((line) => line.message), job.message]) {
    const fromAzure = /revision|pull(?:ing)? image|replica|container app/i.test(text);
    for (const pattern of UNREACHABLE) {
      for (const match of text.matchAll(pattern)) {
        const host = match[1]!.toLowerCase();
        if (/^[\d.]+$/.test(host) || found.has(host)) continue;
        const purpose = PURPOSES.find(([re]) => re.test(host));
        found.set(host, { host, purpose: purpose ? [purpose[1], purpose[2]] : ["Needed by the update", "업데이트에 필요"], fromAzure });
      }
    }
  }
  return [...found.values()];
}

/** Text that a network team can use without this page. */
export function blockedRequestText(
  blocked: readonly BlockedAddress[],
  context: { resourceGroup: string; subscription: string; nextHop: string | null },
  locale: HubLocale,
): string {
  const from = (row: BlockedAddress) => row.fromAzure
    ? tr(locale, "Azure network of FDAI", "FDAI가 있는 Azure 네트워크") + (context.nextHop ? ` (${tr(locale, "through", "경유")} ${context.nextHop})` : "")
    : tr(locale, "computer that runs Lifecycle Hub", "Lifecycle Hub를 실행하는 PC");
  return [
    tr(locale, "The FDAI update cannot reach the addresses below. Please allow outbound TCP 443.", "FDAI 업데이트가 아래 주소에 연결하지 못합니다. 나가는 TCP 443 연결을 허용해 주세요."),
    `${tr(locale, "Subscription", "구독")}: ${context.subscription}`,
    `${tr(locale, "Resource group", "리소스 그룹")}: ${context.resourceGroup}`,
    ...blocked.map((row) => `- ${row.host}:443 (${tr(locale, row.purpose[0], row.purpose[1])}, ${tr(locale, "from", "출발지")}: ${from(row)})`),
  ].join("\n");
}

const SHOWN_AFTER_END_MS = 30 * 60_000;

/**
 * A finished run stays on the page for a while. One from before this page was opened never hides
 * the installation that the link names.
 */
export function showsJob(job: AzureDirectUpdateJob | null, linkedGroup: string, own: { startedHere: boolean; reviewed: boolean }, now: number): boolean {
  if (!job) return false;
  if (job.phase === "running" || own.startedHere) return true;
  const linked = linkedGroup.trim().toLowerCase();
  if (linked && linked !== job.resource_group.trim().toLowerCase()) return false;
  if (own.reviewed) return true;
  const end = time(job.finished_at);
  return end !== null && now - end < SHOWN_AFTER_END_MS;
}

/** "v0.7.1로" or "v0.7.0으로": the ending follows the sound of the last digit. */
export function versionKo(version: string): string {
  return `v${version}${/[036]$/.test(version) ? "으로" : "로"}`;
}
