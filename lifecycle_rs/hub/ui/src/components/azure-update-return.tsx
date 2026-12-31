// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The way back from an update: the offer, the records that would be missing, and the run itself.
import { useEffect, useState } from "preact/hooks";
import type { ComponentChildren } from "preact";
import type { AzureDirectUpdateJob, AzureReturnPoint, AzureUpdateGoBack } from "../api";
import { tr, type HubLocale } from "../locale";
import { durationText, elapsedSeconds, versionKo } from "../update-progress";
import {
  changeHistoryUrl,
  countText,
  recordGroups,
  returnCause,
  returnLimitText,
  returnTitle,
  stateAfterReturnFailure,
  sum,
  timeText,
} from "../update-return";
import { UpdateReportLinks } from "./azure-update-findings";
import { LiveLog, StageList, UpdateProgress } from "./azure-update-run";

type Start = (goBack: AzureUpdateGoBack, dryRun: boolean) => void;

export function ResultFacts({ rows }: { rows: readonly (readonly [string, ComponentChildren])[] }) {
  return (
    <dl class="lu-result-facts">
      {rows.filter(([, value]) => value !== "").map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** What a person can do to leave the last update again. The apps come first, because this keeps every record. */
export function UpdateReturn({ point, busy, canStart, locale, onStart }: {
  point: AzureReturnPoint;
  busy: boolean;
  /** False when this Hub may only show commands. */
  canStart: boolean;
  locale: HubLocale;
  onStart: Start;
}) {
  const [asking, setAsking] = useState(false);
  useEffect(() => setAsking(false), [point.snapshot, point.went_back]);
  const earlier = point.from_version ? `v${point.from_version}` : tr(locale, "the earlier version", "이전 버전");
  const appsStillNew = point.finished && !point.went_back;
  if (!canStart || (!appsStillNew && !point.data)) return null;
  const start = (mode: AzureUpdateGoBack["mode"], dryRun = false) => onStart({ snapshot: point.snapshot, mode }, dryRun);
  const title = tr(locale, "Going back", "되돌리기");
  return (
    <section class="lu-card lu-return" aria-label={title}>
      <div class="lu-card-head">
        <h3>{title}</h3>
        <span class="soft">
          {point.from_version && point.to_version ? `${point.from_version} → ${point.to_version}, ` : ""}
          {timeText(point.updated_at, locale)}
        </span>
      </div>
      {point.went_back === "data" ? (
        <>
          <p>
            {tr(
              locale,
              "The stored data is as it was before the update. The data from after the update is kept until the next update.",
              "저장된 데이터는 업데이트 전 상태입니다. 업데이트 뒤의 데이터는 다음 업데이트 전까지 따로 보관합니다.",
            )}
          </p>
          <div class="lu-actions">
            <button type="button" class="btn" disabled={busy} onClick={() => start("undo")}>
              {tr(locale, "Use the later data again", "나중 데이터 다시 쓰기")}
            </button>
            <span class="soft">{tr(locale, "Records since going back are then set aside. The apps stay on the earlier version.", "되돌린 뒤 생긴 기록은 빠집니다. 앱은 이전 버전 그대로입니다.")}</span>
          </div>
        </>
      ) : (
        <>
          {appsStillNew && (asking ? (
            <div class="banner" role="alertdialog" aria-labelledby="lu-return-ask">
              <strong id="lu-return-ask">
                {tr(locale, `Go back to ${earlier}?`, point.from_version ? `${versionKo(point.from_version)} 되돌릴까요?` : "이전 버전으로 되돌릴까요?")}
              </strong>
              <span>{tr(locale, "Every stored record stays. The apps restart one after another, about 3 minutes.", "저장된 기록은 모두 그대로 남습니다. 앱을 차례로 다시 시작하며 약 3분 걸립니다.")}</span>
              <div class="acts acts-gap-sm">
                <button type="button" class="btn primary" disabled={busy} onClick={() => start("apps")}>{tr(locale, "Go back", "되돌리기")}</button>
                <button type="button" class="btn" onClick={() => setAsking(false)}>{tr(locale, "Cancel", "취소")}</button>
              </div>
            </div>
          ) : (
            <div class="lu-actions">
              <button type="button" class="btn" disabled={busy} onClick={() => setAsking(true)}>
                {tr(locale, "Go back to the earlier version", "이전 버전으로 되돌리기")}
              </button>
              <span class="soft">{tr(locale, "The stored data stays as it is.", "저장된 데이터는 그대로 둡니다.")}</span>
            </div>
          ))}
          {point.data && (
            <details class="lc-disclosure lc-disclosure--inline">
              <summary>{tr(locale, "Take the stored data back too", "저장된 데이터까지 되돌리기")}</summary>
              <div class="lu-return-data">
                <p>
                  {tr(
                    locale,
                    "Only needed when the data itself is wrong after the update. Changes and records since then are set aside.",
                    "업데이트 뒤 데이터 자체가 잘못됐을 때만 필요합니다. 그 뒤에 바뀌거나 새로 생긴 기록은 빠집니다.",
                  )}
                </p>
                <ResultFacts
                  rows={[
                    [tr(locale, "Return point", "되돌림 지점"), timeText(point.at, locale)],
                    [tr(locale, "Available", "가능한 기간"), returnLimitText(point, locale)],
                  ]}
                />
                <div class="lu-actions">
                  <button type="button" class="btn" disabled={busy} onClick={() => start("data", true)}>
                    {tr(locale, "First show what would be missing", "빠지는 기록 먼저 보기")}
                  </button>
                  <span class="soft">{tr(locale, "This changes nothing.", "아직 아무것도 바꾸지 않습니다.")}</span>
                </div>
              </div>
            </details>
          )}
        </>
      )}
    </section>
  );
}

/** One run that goes back, or that counts what would be missing. */
export function ReturnRun({ job, point, now, busy, consoleUrl, locale, onStart, notice, leave }: {
  job: AzureDirectUpdateJob;
  point: AzureReturnPoint | null;
  now: number;
  busy: boolean;
  consoleUrl: string | null;
  locale: HubLocale;
  onStart: Start;
  /** Shown under the progress while the Hub does not answer. */
  notice: ComponentChildren;
  /** Leads back to the choice. */
  leave: ComponentChildren;
}) {
  const title = returnTitle(job, locale);
  if (job.phase === "running") {
    return (
      <>
        <h3 class="lu-return-title">{title}</h3>
        <UpdateProgress job={job} now={now} locale={locale}>
          {notice}
          <p class="soft">{tr(locale, "You can close this window. Keep the Hub program running.", "이 창을 닫아도 계속됩니다. Hub 프로그램은 켜 두세요.")}</p>
        </UpdateProgress>
      </>
    );
  }
  const ok = job.phase === "ready";
  const lost = job.returned?.lost ?? {};
  const counted = ok && job.dry_run;
  const goBack = job.go_back!;
  const took = durationText(elapsedSeconds(job, now), locale);
  const history = ok && !counted && goBack.mode === "data" ? changeHistoryUrl(consoleUrl, point?.from_version) : null;
  return (
    <>
      <section class={`lu-card lu-result ${!ok ? "is-fail" : counted ? "is-warn" : "is-ok"}`} aria-label={tr(locale, "Result", "결과")}>
        <div role={ok ? "status" : "alert"}><h3>{title}</h3></div>
        {!ok && (
          <ResultFacts
            rows={[
              [tr(locale, "Now", "지금 상태"), stateAfterReturnFailure(job, locale)],
              [tr(locale, "Cause", "원인"), returnCause(job, locale)],
            ]}
          />
        )}
        {counted && (
          <>
            <ResultFacts
              rows={[
                [tr(locale, "Goes back to", "되돌릴 시점"), timeText(job.returned?.at, locale)],
                ...recordGroups(lost, locale).map(({ name, count }) => [name, countText(count, locale)] as const),
              ]}
            />
            <p class="soft">
              {tr(
                locale,
                "Changes to older records since that time also go back. The replaced data is kept until the next update, so this can be undone.",
                "그 뒤에 기존 기록을 고친 내용도 되돌아갑니다. 지금 데이터는 다음 업데이트 전까지 보관하므로 다시 가져올 수 있습니다.",
              )}
            </p>
            {point?.managed && (
              <p class="soft">
                {tr(
                  locale,
                  "Azure restores its backup into a temporary server first. This can take from 10 minutes to some hours, and the server is deleted at the end.",
                  "Azure가 먼저 백업을 임시 서버에 복원합니다. 10분에서 몇 시간까지 걸릴 수 있고, 임시 서버는 끝나면 지웁니다.",
                )}
              </p>
            )}
          </>
        )}
        {ok && !counted && <p class="soft">{tr(locale, `Took ${took}`, `${took} 걸렸습니다`)}</p>}
        {history && (
          <p class="soft">
            {tr(locale, "Changes made in Azure since then can be read again: ", "그동안 Azure에서 바뀐 내용은 다시 읽어 올 수 있습니다: ")}
            <a href={history} target="_blank" rel="noreferrer">{tr(locale, "Change history", "변경 기록")}</a>
          </p>
        )}
        <div class="lu-actions">
          {counted && (
            <button type="button" class="btn danger" disabled={busy} onClick={() => onStart(goBack, false)}>
              {sum(lost) > 0
                ? tr(locale, `Go back without ${countText(sum(lost), locale)}`, `기록 ${countText(sum(lost), locale)}을 빼고 되돌리기`)
                : tr(locale, "Go back with the data", "데이터까지 되돌리기")}
            </button>
          )}
          {!ok && (
            <button type="button" class="btn primary" disabled={busy} onClick={() => onStart(goBack, job.dry_run)}>
              {tr(locale, "Try again", "다시 시도")}
            </button>
          )}
          {ok && !counted && consoleUrl && (
            <a href={consoleUrl} target="_blank" rel="noreferrer" class="btn primary">{tr(locale, "Open Console", "Console 열기")}</a>
          )}
          {leave}
          {job.log_file && !counted && <UpdateReportLinks jobId={job.job_id} locale={locale} />}
        </div>
      </section>
      {ok && !counted && point && <UpdateReturn point={point} busy={busy} canStart locale={locale} onStart={onStart} />}
      <details class="lc-disclosure lc-disclosure--inline lu-details">
        <summary>{tr(locale, "Details", "자세히")}</summary>
        <div class="lu-board">
          <StageList job={job} now={now} locale={locale} />
          <LiveLog job={job} locale={locale} />
        </div>
      </details>
    </>
  );
}
