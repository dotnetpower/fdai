// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { AzureDirectUpdateJob, AzureManualChange } from "../api";
import { tr } from "../locale";
import { databaseCause } from "../update-database";
import { CommandBlock } from "./azure-update-command";
import { Badge } from "./badge";

type Locale = "en" | "ko";
type Text = readonly [en: string, ko: string];

const CHANGE_TEXT: Readonly<Record<string, Text>> = {
  env_added: ["Settings were added", "설정이 추가됨"],
  env_removed: ["Settings were removed", "설정이 삭제됨"],
  env_changed: ["Settings have another value", "설정 값이 바뀜"],
  scale_changed: ["The number of replicas was changed", "실행 개수(replica)가 바뀜"],
  scale_rules_changed: ["The scale rules were changed", "자동 확장 규칙이 바뀜"],
  resources_changed: ["CPU or memory was changed", "CPU나 메모리가 바뀜"],
  command_changed: ["The start command was changed", "시작 명령이 바뀜"],
  template_changed: ["Volumes, probes or containers were changed", "볼륨, 상태 확인 또는 컨테이너 구성이 바뀜"],
  image_changed: ["Another image was set", "다른 이미지로 바뀜"],
  tags_added: ["Tags were added", "태그가 추가됨"],
  tags_removed: ["Tags were removed", "태그가 삭제됨"],
  config_changed: [
    "Ingress, allowed addresses, domains or the revision mode were changed",
    "접속 경로, 허용 주소, 도메인 또는 리비전 방식이 바뀜",
  ],
  app_stopped: ["The app was stopped", "앱이 중지됨"],
  revision_stopped: ["The running revision was stopped", "실행하던 리비전이 중지됨"],
  traffic_pinned: ["Traffic is fixed to an older revision", "트래픽이 이전 리비전에 고정됨"],
  peering_missing: ["The peering with the hub network was removed", "허브 네트워크와의 피어링이 삭제됨"],
  peering_disconnected: ["The peering with the hub network is not connected", "허브 네트워크와의 피어링이 끊어짐"],
  route_missing: ["The default route to the firewall was removed", "방화벽으로 가는 기본 경로가 삭제됨"],
  route_detached: ["The route table was removed from the subnet", "서브넷에서 라우팅 테이블이 분리됨"],
  route_changed: ["The default route has another next hop", "기본 경로의 다음 홉이 바뀜"],
  endpoint_disconnected: ["The private endpoint is not connected", "프라이빗 엔드포인트가 연결되지 않음"],
  firewall_stopped: ["The firewall that every connection of FDAI goes through does not run", "FDAI의 모든 연결이 거치는 방화벽이 꺼져 있음"],
  firewall_unknown: ["Could not find out whether the firewall runs", "방화벽이 켜져 있는지 확인 못 함"],
  lock_readonly: ["A read-only lock blocks every change", "읽기 전용 잠금이 모든 변경을 막음"],
  no_baseline: [
    "No record of the last installation or update exists. Changed settings cannot be found this time; this update writes the record for the next one.",
    "마지막 설치나 업데이트의 기록이 없어 이번에는 바뀐 설정을 찾을 수 없습니다. 이번 업데이트가 끝나면 다음 비교에 쓸 기록을 남깁니다.",
  ],
  not_readable: ["Could not be read, so it was not compared", "읽을 수 없어 비교하지 못함"],
};

const DECISION_TEXT: Readonly<Record<string, { label: Text; result: Text; variant: "ok" | "info" | "warn" | "fail" | "mute" }>> = {
  stop: { label: ["Stop", "멈춤"], result: ["Repair it first", "먼저 고쳐야 합니다"], variant: "fail" },
  restore: { label: ["Start again", "다시 시작"], result: ["The update starts it again", "업데이트가 다시 시작합니다"], variant: "warn" },
  replace: {
    label: ["Replace", "교체"],
    result: ["Gets the value of the new version", "새 버전의 값으로 바뀝니다"],
    variant: "warn",
  },
  keep: { label: ["Keep", "유지"], result: ["Stays as it is", "바꾼 그대로 둡니다"], variant: "ok" },
  info: { label: ["Note", "참고"], result: ["", ""], variant: "mute" },
};
/** The same results once the update has ended well. */
const DECISION_DONE: Readonly<Record<string, Text>> = {
  restore: ["The update started it again", "업데이트가 다시 시작했습니다"],
  replace: ["Has the value of the new version now", "새 버전의 값으로 바뀌었습니다"],
  keep: ["Stayed as it was", "바꾼 그대로 두었습니다"],
};
const DECISION_ORDER = Object.keys(DECISION_TEXT);

function pick(locale: Locale, text: Text): string {
  return tr(locale, text[0], text[1]);
}

/** What blocks comes first, what needs no action last. */
export function sortedChanges(changes: readonly AzureManualChange[]): AzureManualChange[] {
  const rank = (c: AzureManualChange) => (DECISION_ORDER.includes(c.decision) ? DECISION_ORDER.indexOf(c.decision) : DECISION_ORDER.length);
  return [...changes].sort((a, b) => rank(a) - rank(b));
}

export function changeText(change: AzureManualChange, locale: Locale): string {
  const text = CHANGE_TEXT[change.code];
  return text ? pick(locale, text) : change.code;
}

/** Warnings of the script, once each, without the name of the script. */
export function updateWarnings(job: AzureDirectUpdateJob): string[] {
  const fromLog = job.logs
    .map((l) => /^(?:\[[a-z0-9-]+\] )?WARNING: (.+)$/.exec(l.message.trim())?.[1] ?? "")
    .filter(Boolean);
  return [...new Set([...(job.auth_warnings ?? []), ...fromLog])];
}

const WARNING_KO: readonly (readonly [RegExp, string])[] = [
  [
    /^the database will be updated without a backup, because/,
    "데이터베이스를 백업 없이 업데이트하게 됩니다. 업데이트 전으로 되돌릴 수 없습니다. 저장된 데이터는 지우지 않습니다.",
  ],
  [
    /^mandatory monitoring does not run on this installation/,
    "이 설치에서는 필수 모니터링이 실행되지 않으며, 이번 업데이트도 이를 바꾸지 않습니다. 켜려면 --enable-mandatory-monitoring 옵션으로 업데이트를 다시 실행하세요.",
  ],
  [
    /^the database was updated without a backup, because its volume/,
    "데이터베이스 볼륨에 공간이 부족해 백업 없이 업데이트했습니다. 저장된 데이터는 지우지 않았습니다.",
  ],
  [
    /^the database was updated without a backup, because making it failed/,
    "백업을 만들지 못해 백업 없이 업데이트했습니다. 저장된 데이터는 지우지 않았습니다.",
  ],
  [
    /^the sign-in app could not be changed, .* can run: /,
    "로그인 앱을 바꿀 권한이 없어 빠진 로그인 주소를 추가하지 못했습니다. 업데이트에는 문제가 없지만, Console에서 로그를 켤 때 로그인이 안 될 수 있습니다. Entra 관리자가 Azure Cloud Shell에서 다음 명령을 한 번 실행하면 됩니다: ",
  ],
  [
    /^the sign-in app could not be read, .* can run: /,
    "로그인 앱을 읽을 권한이 없어 로그인 주소를 확인하지 못했습니다. Console에서 로그를 켤 때 로그인이 안 되면, Entra 관리자가 Azure Cloud Shell에서 다음 명령을 한 번 실행하면 됩니다: ",
  ],
  [/^Observer Access: UPDATE REQUIRED/, "관찰용 읽기 권한을 새 버전에 맞게 추가합니다: "],
  ...(
    [
      ["quota", "이 구독과 지역에 남은 모델 할당량이 없습니다. 할당량을 늘리거나 쓰지 않는 모델 배포를 지운 뒤 업데이트를 다시 실행하세요"],
      ["region", "이 지역은 FDAI가 쓰는 모델을 제공하지 않습니다. 다른 지역에 모델을 만든 뒤 Console의 설정 > AI 모델에서 연결하세요"],
      ["dns_zone", "비공개 DNS 영역이 없어 새 AI 계정을 만들지 않았습니다. 영역을 만든 뒤 업데이트를 다시 실행하세요"],
      ["network", "모델에 연결할 프라이빗 엔드포인트를 만들지 못했습니다"],
      ["policy", "Azure Policy가 AI 계정이나 모델 만들기를 막았습니다. 정책 담당자에게 예외를 요청하세요"],
      ["permission", "모델을 만들거나 접근 권한을 줄 권한이 없습니다"],
      ["existing_only", "기존 모델만 쓰도록 선택했지만 쓸 수 있는 채팅 모델이 없습니다"],
      ["[a-z_]+", "모델을 만들지 못했습니다"],
    ] as const
  ).map(([code, ko]) => [new RegExp(`^AI model missing \\(${code}\\): `), `AI 모델이 없어 AI 대화가 동작하지 않습니다. ${ko}. 상세: `] as const),
  [/^Ingress IP Rules: /, "Console에 접속할 수 있는 주소가 제한되어 있습니다: "],
];

/** Known warnings in Korean. Others stay as the script wrote them. */
export function warningText(warning: string, locale: Locale): string {
  if (locale === "en") return warning;
  const [pattern, ko] = WARNING_KO.find(([re]) => re.test(warning)) ?? [];
  if (!pattern || !ko) return warning;
  return ko.endsWith(": ") ? ko + warning.replace(pattern, "").replace(/^[\s(:-]+/, "") : ko;
}

/** A digest of 64 characters hides the version beside it. */
function shortValue(value: string): string {
  return value.replace(/(sha256:[0-9a-f]{12})[0-9a-f]{52}/g, "$1…");
}

function stopCount(job: AzureDirectUpdateJob): number {
  return (job.manual_changes ?? []).filter((c) => c.decision === "stop").length;
}

/** Why a check or an update failed, in one or two sentences. The heading beside it says that it failed. */
export function failureCause(job: AzureDirectUpdateJob, locale: Locale): string {
  if ((job.manual_changes ?? []).some((c) => c.decision === "stop" && c.code === "firewall_stopped")) {
    return tr(
      locale,
      "The firewall does not run, so the apps could not get their new images. Start it with the command below, wait two minutes, then run the dry run again.",
      "방화벽이 꺼져 있어 앱이 새 이미지를 받을 수 없습니다. 아래 명령으로 켜고 2분 뒤 드라이런을 다시 실행하세요.",
    );
  }
  if (job.pull?.result === "failed") {
    return job.pull.reason === "pull"
      ? tr(
          locale,
          `Azure could not get an image through the network of the apps${job.pull.firewall ? ` (firewall ${job.pull.firewall})` : ""}.`,
          `앱 네트워크에서 이미지를 받지 못했습니다${job.pull.firewall ? ` (방화벽 ${job.pull.firewall})` : ""}.`,
        )
      : tr(locale, "Azure did not run the test job in the network of the apps. The log says why.", "앱 네트워크에서 시험 작업을 실행하지 못했습니다. 이유는 로그에 있습니다.");
  }
  const stops = job.error_code === "update_guard_blocked" ? stopCount(job) : 0;
  if (stops > 0) {
    return tr(
      locale,
      `${stops} change(s) made by hand would make the update fail. Repair them, then run the dry run again.`,
      `직접 바꾼 항목 ${stops}건 때문에 업데이트가 실패할 수 있어 멈췄습니다. 고친 뒤 드라이런을 다시 실행하세요.`,
    );
  }
  const database = databaseCause(job, locale);
  if (database) return database;
  const cause = job.message.replace(/^ERROR:\s*/, "");
  if (job.error_code === "update_timeout") {
    return tr(locale, cause, `제한 시간 안에 끝나지 않아 멈췄습니다. ${cause}`);
  }
  return cause;
}

export function UpdateManualChanges({ job, locale }: { job: AzureDirectUpdateJob; locale: Locale }) {
  const changes = sortedChanges(job.manual_changes ?? []);
  if (changes.length === 0) return null;
  const ended = !job.dry_run && job.phase === "ready";
  const title = ended
    ? tr(locale, "Changed by hand before this update", "이번 업데이트 전에 직접 바꾼 항목")
    : tr(locale, "Changed by hand since the last update", "마지막 업데이트 뒤 직접 바꾼 항목");
  return (
    <section class="lc-manual-changes" aria-label={title}>
      <h4>{title}</h4>
      <ul>
        {changes.map((c) => {
          const decision = DECISION_TEXT[c.decision] ?? DECISION_TEXT.info!;
          const result = pick(locale, (ended && DECISION_DONE[c.decision]) || decision.result);
          return (
            <li key={`${c.code}|${c.name}|${c.subject}`}>
              <Badge variant={ended && c.decision !== "info" ? "ok" : decision.variant}>{pick(locale, decision.label)}</Badge>
              <div>
                <p>
                  <strong class="mono">{c.name}</strong> {changeText(c, locale)}
                  {result && <span class="soft"> · {result}</span>}
                </p>
                {c.subject && <p class="mono soft">{c.subject}</p>}
                {(c.before || c.after) && (
                  <p class="mono soft">
                    {shortValue(c.before) || tr(locale, "none", "없음")} → {shortValue(c.after) || tr(locale, "none", "없음")}
                  </p>
                )}
                {c.command && (
                  <details class="lc-disclosure lc-disclosure--inline" open={c.decision === "stop"}>
                    <summary>{tr(locale, "Command that repairs it", "고치는 명령")}</summary>
                    <CommandBlock command={c.command} label={tr(locale, "Run in a terminal", "터미널에서 실행")} locale={locale} />
                  </details>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      {changes.some((c) => c.decision === "stop" && /^(route|peering|endpoint)_/.test(c.code)) && (
        <p class="note">
          {tr(
            locale,
            'If the network was changed on purpose, turn on "Continue although the network was changed" in Version and options.',
            "네트워크를 일부러 바꿨다면 버전과 옵션에서 '네트워크가 바뀌었어도 계속'을 켜세요.",
          )}
        </p>
      )}
    </section>
  );
}

/** The command at the end of a warning, which gets its own box. */
export function warningCommand(warning: string): string {
  return / can run: (az .+)$/.exec(warning)?.[1] ?? "";
}

function WarningRow({ warning, locale }: { warning: string; locale: Locale }) {
  const command = warningCommand(warning);
  const text = warningText(warning, locale);
  if (!command || !text.endsWith(command)) return <li>{text}</li>;
  return (
    <li>
      {text.slice(0, -command.length).replace(/:\s*$/, ".").replace(/\.\.$/, ".")}
      <CommandBlock command={command} label={tr(locale, "Run in Azure Cloud Shell", "Azure Cloud Shell에서 실행")} locale={locale} />
    </li>
  );
}

export function UpdateWarnings({ job, locale }: { job: AzureDirectUpdateJob; locale: Locale }) {
  const warnings = updateWarnings(job);
  if (warnings.length === 0) return null;
  return (
    <details class="lc-disclosure lc-disclosure--inline" open={job.phase !== "running" && warnings.length <= 3}>
      <summary>{tr(locale, `Warnings (${warnings.length})`, `경고 ${warnings.length}건`)}</summary>
      <ul class="lc-update-warnings">
        {warnings.map((w) => (
          <WarningRow key={w} warning={w} locale={locale} />
        ))}
      </ul>
    </details>
  );
}

/** Links to the stored report and the complete output of one run. */
export function UpdateReportLinks({ jobId, locale }: { jobId: string; locale: Locale }) {
  const href = (part: "report" | "log") => `/v1/azure-installations/update/log?part=${part}&job=${encodeURIComponent(jobId)}`;
  return (
    <>
      <a class="btn" href={href("report")} download>
        {tr(locale, "Download report", "보고서 내려받기")}
      </a>
      <a class="btn" href={href("log")} download>
        {tr(locale, "Download full log", "전체 로그 내려받기")}
      </a>
    </>
  );
}
