// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The parts of the update page that follow one run: steps, progress, failure, and the end.
import { CopyButton } from "./azure-update-command";
import { useEffect, useRef, useState } from "preact/hooks";
import type { ComponentChildren } from "preact";
import type { AzureDirectUpdateJob } from "../api";
import { editionChange } from "../update-edition";
import { tr, type HubLocale } from "../locale";
import {
  activityText,
  blockedAddresses,
  blockedRequestText,
  currentStage,
  durationText,
  elapsedSeconds,
  stageRows,
  stateAfterFailure,
  slowRolloutText,
  timeLeftText,
  versionKo,
} from "../update-progress";
import { sizeText } from "../update-database";
import { recordsKeptText, timeText } from "../update-return";
import { UpdateReportLinks } from "./azure-update-findings";

export type UpdateStep = "choose" | "check" | "update" | "done";
const STEPS: readonly { id: UpdateStep; en: string; ko: string }[] = [
  { id: "choose", en: "Choose", ko: "선택" },
  { id: "check", en: "Dry run", ko: "드라이런" },
  { id: "update", en: "Update", ko: "업데이트" },
  { id: "done", en: "Done", ko: "완료" },
];

export function UpdateSteps({ step, failed, locale }: { step: UpdateStep; failed: boolean; locale: HubLocale }) {
  const at = STEPS.findIndex((entry) => entry.id === step);
  return (
    <ol class="lu-steps" aria-label={tr(locale, "Update steps", "업데이트 단계")}>
      {STEPS.map((entry, index) => {
        const done = index < at || step === "done";
        const state = index === at && failed ? "failed" : done ? "done" : index === at ? "now" : "wait";
        return (
          <li key={entry.id} class={`is-${state}`} aria-current={index === at ? "step" : undefined}>
            <span class="lu-step-mark" aria-hidden="true">{state === "done" ? "✓" : state === "failed" ? "!" : index + 1}</span>
            {tr(locale, entry.en, entry.ko)}
          </li>
        );
      })}
    </ol>
  );
}

export function UpdateFacts({ rows, locale }: { rows: readonly (readonly [label: string, value: ComponentChildren])[]; locale: HubLocale }) {
  return (
    <dl class="lu-facts" aria-label={tr(locale, "Update target", "업데이트 대상")}>
      {rows.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** The output of the update script. It follows new lines until the reader scrolls up. */
export function LiveLog({ job, locale }: { job: AzureDirectUpdateJob; locale: HubLocale }) {
  const box = useRef<HTMLPreElement>(null);
  const follows = useRef(true);
  const last = job.logs.at(-1)?.seq ?? 0;
  useEffect(() => {
    if (box.current && follows.current) box.current.scrollTop = box.current.scrollHeight;
  }, [last]);
  return (
    <section class="lu-log" aria-label={tr(locale, "Live log", "실시간 로그")}>
      <p class="lu-log-head">
        {job.phase === "running" && <span class="lc-live-pulse" aria-hidden="true" />}
        {job.phase === "running" ? tr(locale, "Live log", "실시간 로그") : tr(locale, "Log", "로그")}
      </p>
      <pre
        ref={box}
        tabIndex={0}
        onScroll={(e) => {
          const el = e.currentTarget;
          follows.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
      >
        {job.logs.length > 0
          ? job.logs.map((line) => line.message.replace(/^\[update-console-azure\] /, "")).join("\n")
          : tr(locale, "Waiting for the first line...", "첫 줄을 기다리는 중...")}
      </pre>
    </section>
  );
}

export function UpdateProgress({ job, now, locale, children }: {
  job: AzureDirectUpdateJob;
  now: number;
  locale: HubLocale;
  /** Buttons and notes under the progress. */
  children?: ComponentChildren;
}) {
  const rows = stageRows(job, now);
  const stage = currentStage(rows);
  const number = rows.findIndex((row) => row.id === stage.id) + 1;
  const activity = activityText(job, locale);
  const slow = slowRolloutText(rows, locale);
  return (
    <section class="lu-card lu-progress" aria-label={tr(locale, "Progress", "진행 상황")}>
      <div class="lu-progress-head">
        <div>
          <p class="lu-progress-step">{tr(locale, `Step ${number} of ${rows.length}`, `${rows.length}단계 중 ${number}단계`)}</p>
          <h3>{tr(locale, stage.en, stage.ko)}</h3>
        </div>
        <p class="lu-progress-time">
          <strong>{timeLeftText(rows, locale)}</strong>
          <span>{tr(locale, `${durationText(elapsedSeconds(job, now), locale)} so far`, `${durationText(elapsedSeconds(job, now), locale)} 지남`)}</span>
        </p>
      </div>
      <div class="lu-bar" aria-hidden="true">
        {rows.map((row) => <i key={row.id} class={`is-${row.state}`} />)}
      </div>
      <p class="sr-only" role="status">
        {tr(locale, `Step ${number} of ${rows.length}: ${stage.en}`, `${rows.length}단계 중 ${number}단계: ${stage.ko}`)}
      </p>
      {activity && <p class="lu-activity">{activity}</p>}
      {slow && <p class="lu-activity" role="status">{slow}</p>}
      <div class="lu-board">
        <StageList job={job} now={now} locale={locale} />
        <LiveLog job={job} locale={locale} />
      </div>
      {children}
    </section>
  );
}

export function StageList({ job, now, locale }: { job: AzureDirectUpdateJob; now: number; locale: HubLocale }) {
  return (
    <ol class="lu-stages" aria-label={tr(locale, "Stages", "세부 단계")}>
      {stageRows(job, now).map((row, index) => (
        <li key={row.id} class={`is-${row.state}`}>
          <span class="lu-stage-mark" aria-hidden="true">
            {row.skipped ? "–" : row.state === "done" ? "✓" : row.state === "failed" ? "✕" : row.state === "now" ? <span class="lc-pick-spinner" /> : index + 1}
          </span>
          <span>
            {tr(locale, row.en, row.ko)}
            {row.state === "failed" && <span class="sr-only"> ({tr(locale, "failed", "실패")})</span>}
          </span>
          <span class="lu-stage-time">{row.skipped ? tr(locale, "Skipped", "건너뜀") : row.seconds !== null ? durationText(row.seconds, locale) : ""}</span>
        </li>
      ))}
    </ol>
  );
}

function failureTitle(job: AzureDirectUpdateJob, blocked: number, locale: HubLocale): string {
  if (job.phase === "aborted") return job.dry_run ? tr(locale, "The dry run was stopped", "드라이런을 멈췄습니다") : tr(locale, "The update was stopped", "업데이트를 멈췄습니다");
  if (blocked > 0) return tr(locale, "An address could not be reached", "연결하지 못한 주소가 있습니다");
  if (job.error_code === "update_guard_blocked") return tr(locale, "Something must be repaired first", "먼저 고쳐야 할 것이 있습니다");
  if (job.error_code === "update_rolled_back") return tr(locale, "The update failed and went back", "업데이트에 실패해 되돌렸습니다");
  if (job.error_code === "update_timeout") return tr(locale, "The time limit was reached", "제한 시간을 넘겼습니다");
  return job.dry_run ? tr(locale, "The dry run failed", "드라이런에 실패했습니다") : tr(locale, "The update failed", "업데이트에 실패했습니다");
}

export function UpdateFailure({ job, now, message, subscription, nextHop, locale, children }: {
  job: AzureDirectUpdateJob;
  now: number;
  /** Cause in one sentence. */
  message: string;
  subscription: string;
  nextHop: string | null;
  locale: HubLocale;
  /** What the person can do next. */
  children: ComponentChildren;
}) {
  const blocked = blockedAddresses(job);
  const stage = currentStage(stageRows(job, now));
  return (
    <section class={`lu-card lu-result ${job.phase === "aborted" ? "is-warn" : "is-fail"}`} aria-label={tr(locale, "Result", "결과")}>
      <div role="alert">
        <h3>{failureTitle(job, blocked.length, locale)}</h3>
        <dl class="lu-result-facts">
          <div>
            <dt>{tr(locale, "Now", "지금 상태")}</dt>
            <dd>{stateAfterFailure(job, locale)}</dd>
          </div>
          <div>
            <dt>{tr(locale, "Stopped at", "멈춘 단계")}</dt>
            <dd>{tr(locale, stage.en, stage.ko)}</dd>
          </div>
          {job.phase !== "aborted" && (
            <div>
              <dt>{tr(locale, "Cause", "원인")}</dt>
              <dd class="lu-cause">{message}</dd>
            </div>
          )}
        </dl>
      </div>
      {blocked.length > 0 && (
        <div class="lu-blocked">
          <h4>{tr(locale, "Addresses to open", "열어야 하는 주소")}</h4>
          <ul>
            {blocked.map((row) => (
              <li key={row.host}>
                <strong class="mono">{row.host}</strong>
                <span class="mono">TCP 443</span>
                <span>{tr(locale, row.purpose[0], row.purpose[1])}</span>
                <span class="soft">
                  {row.fromAzure
                    ? nextHop
                      ? tr(locale, `Allow it on the firewall ${nextHop}`, `방화벽 ${nextHop}에서 허용`)
                      : tr(locale, "Allow it for the network of FDAI", "FDAI 네트워크에서 허용")
                    : tr(locale, "Allow it for this computer", "이 PC에서 나가는 연결 허용")}
                </span>
              </li>
            ))}
          </ul>
          <CopyButton
            text={blockedRequestText(blocked, { resourceGroup: job.resource_group, subscription, nextHop }, locale)}
            label={tr(locale, "Copy the request for the network team", "네트워크 담당자에게 보낼 내용 복사")}
            locale={locale}
          />
        </div>
      )}
      <div class="lu-actions">{children}</div>
    </section>
  );
}

export function UpdateDone({ job, now, consoleUrl, isPrivate, locale, children }: {
  job: AzureDirectUpdateJob;
  now: number;
  consoleUrl: string | null;
  isPrivate: boolean;
  locale: HubLocale;
  children: ComponentChildren;
}) {
  const version = job.resolved_version ?? "";
  const kept = recordsKeptText(job, locale);
  const edition = job.edition?.result === "changed" ? editionChange(job.edition, locale) : "";
  const items = job.plan_items ?? [];
  const onlyEdition = edition && items.length > 0 && items.every((item) => item.current_version === item.target_version);
  return (
    <section class="lu-card lu-result is-ok" aria-label={tr(locale, "Result", "결과")}>
      <div role="status"><h3>{onlyEdition
        ? tr(locale, `The edition was changed: ${edition}`, `에디션을 바꿨습니다: ${edition}`)
        : version
        ? tr(locale, `FDAI now runs v${version}`, `FDAI를 ${versionKo(version)} 업데이트했습니다`)
        : tr(locale, "FDAI was updated", "FDAI를 업데이트했습니다")}</h3></div>
      {edition && !onlyEdition && (
        <p>{tr(locale, `Edition: ${edition}`, `에디션: ${edition}`)}</p>
      )}
      {job.edition?.result === "failed" && (
        <p class="banner warn">
          {tr(
            locale,
            "The edition could not be changed, so the earlier one was put back. The log says why. Run the dry run again to repeat it.",
            "에디션은 바꾸지 못해 이전 에디션으로 되돌렸습니다. 이유는 로그에 있습니다. 드라이런을 다시 실행한 뒤 한 번 더 바꿀 수 있습니다.",
          )}
        </p>
      )}
      {kept && (
        <dl class="lu-result-facts">
          <div>
            <dt>{tr(locale, "Stored data", "저장된 데이터")}</dt>
            <dd>{kept}</dd>
          </div>
          {!job.return_point?.managed && job.return_point?.at && (
            <div>
              <dt>{tr(locale, "Return point", "되돌림 지점")}</dt>
              <dd>
                {timeText(job.return_point.at, locale)}
                {job.return_point.mb ? `, ${sizeText(job.return_point.mb, locale)}` : ""}
                {tr(locale, ", read to the end", ", 끝까지 읽어 확인함")}
              </dd>
            </div>
          )}
        </dl>
      )}
      <p class="soft">{tr(locale, `Took ${durationText(elapsedSeconds(job, now), locale)}`, `${durationText(elapsedSeconds(job, now), locale)} 걸렸습니다`)}</p>
      {consoleUrl && (
        <div class="lu-address">
          <span class="mono">{consoleUrl.replace(/\/$/, "")}</span>
          {isPrivate && <span class="soft">{tr(locale, "Opens only from the connected network", "연결된 네트워크에서만 열립니다")}</span>}
          <div class="lu-actions">
            <a href={consoleUrl} target="_blank" rel="noreferrer" class="btn primary">{tr(locale, "Open Console", "Console 열기")}</a>
            <CopyButton text={consoleUrl} label={tr(locale, "Copy address", "주소 복사")} locale={locale} />
          </div>
        </div>
      )}
      <div class="lu-actions">
        {job.log_file && <UpdateReportLinks jobId={job.job_id} locale={locale} />}
        {children}
      </div>
    </section>
  );
}
