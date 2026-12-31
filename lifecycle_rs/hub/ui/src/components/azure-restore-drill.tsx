// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The restore drill: the offer, what it would create and cost, the run, and what it proved.
import { useEffect, useState } from "preact/hooks";
import type { ComponentChildren } from "preact";
import type { AzureDirectUpdateJob, AzureRestoreDrillLeftover, AzureRestoreDrillMode } from "../api";
import { tr, type HubLocale } from "../locale";
import { drillCause, drillCostText, drillReport, drillServerLeft, drillSizeText, drillTimeText, drillTitle } from "../restore-drill";
import { countText, timeText } from "../update-return";
import { UpdateReportLinks } from "./azure-update-findings";
import { ResultFacts } from "./azure-update-return";
import { LiveLog, StageList, UpdateProgress } from "./azure-update-run";

type Start = (mode: AzureRestoreDrillMode) => void;

/** A server that an interrupted drill left. The Hub deletes it by itself, and a person can do it at once. */
function Leftover({ servers, busy, locale, onStart }: { servers: readonly string[]; busy: boolean; locale: HubLocale; onStart: Start }) {
  return (
    <div class="banner warn" role="alert">
      <strong>{tr(locale, "A temporary server is still there and costs money", "임시 서버가 남아 있어 비용이 나갑니다")}</strong>
      <span class="mono">{servers.join(", ")}</span>
      <span>{tr(locale, "The Hub tries to delete it every 10 minutes while it runs.", "Hub가 켜져 있는 동안 10분마다 지우기를 다시 시도합니다.")}</span>
      <div class="acts acts-gap-sm">
        <button type="button" class="btn primary" disabled={busy} onClick={() => onStart("clean")}>
          {tr(locale, "Delete it now", "지금 지우기")}
        </button>
      </div>
    </div>
  );
}

/** The same for installations that are not chosen now. It names the one to choose. */
export function LeftoversElsewhere({ rows, locale }: { rows: readonly AzureRestoreDrillLeftover[]; locale: HubLocale }) {
  if (rows.length === 0) return null;
  return (
    <div class="banner warn" role="status">
      <strong>{tr(locale, "A temporary server of a restore drill is still there and costs money", "복원 훈련의 임시 서버가 남아 있어 비용이 나갑니다")}</strong>
      {rows.map((row) => <span key={row.server} class="mono">{row.resource_group}: {row.server}</span>)}
      <span>{tr(
        locale,
        "The Hub tries to delete it every 10 minutes while it runs. To delete it at once, choose its FDAI below.",
        "Hub가 켜져 있는 동안 10분마다 지우기를 다시 시도합니다. 바로 지우려면 아래에서 그 FDAI를 고르세요.",
      )}</span>
    </div>
  );
}

/** Offers the drill for the chosen installation. The first click only reads. */
export function RestoreDrillOffer({ leftovers, busy, locale, onStart }: {
  leftovers: readonly string[];
  busy: boolean;
  locale: HubLocale;
  onStart: Start;
}) {
  const title = tr(locale, "Restore drill", "복원 훈련");
  return (
    <section class="lu-card lu-return" aria-label={title}>
      <div class="lu-card-head"><h3>{title}</h3></div>
      {leftovers.length > 0 && <Leftover servers={leftovers} busy={busy} locale={locale} onStart={onStart} />}
      <p>
        {tr(
          locale,
          "Restores the newest Azure backup of the database into a temporary server and reads all of it. FDAI keeps running, and its database is only read.",
          "Azure의 최신 데이터베이스 백업을 임시 서버에 복원해 끝까지 읽어 봅니다. FDAI는 계속 실행되고, 쓰고 있는 데이터베이스는 읽기만 합니다.",
        )}
      </p>
      <div class="lu-actions">
        <button type="button" class="btn" disabled={busy} onClick={() => onStart("plan")}>
          {tr(locale, "Show cost and time first", "비용과 시간 먼저 보기")}
        </button>
        <span class="soft">{tr(locale, "This creates nothing.", "아직 아무것도 만들지 않습니다.")}</span>
      </div>
    </section>
  );
}

function StopDrill({ job, stopping, locale, onStop }: { job: AzureDirectUpdateJob; stopping: boolean; locale: HubLocale; onStop: () => void }) {
  const [asking, setAsking] = useState(false);
  const deleting = stopping || (job.stage_log ?? []).at(-1)?.id === "delete";
  if (deleting) {
    return <p class="soft" role="status">{tr(locale, "The temporary server is being deleted. The run ends after Azure has confirmed it.", "임시 서버를 지우고 있습니다. Azure가 삭제를 확인해 주면 끝납니다.")}</p>;
  }
  if (asking) {
    return (
      <div class="banner warn" role="alertdialog" aria-labelledby="lu-drill-stop">
        <strong id="lu-drill-stop">{tr(locale, "Stop the restore drill?", "복원 훈련을 멈출까요?")}</strong>
        <span>{tr(locale, "What it created is deleted first. This can take some minutes.", "만든 것을 먼저 지우므로 몇 분 걸릴 수 있습니다.")}</span>
        <div class="acts acts-gap-sm">
          <button type="button" class="btn danger" onClick={onStop}>{tr(locale, "Stop now", "지금 멈추기")}</button>
          <button type="button" class="btn" onClick={() => setAsking(false)}>{tr(locale, "Keep running", "계속 진행")}</button>
        </div>
      </div>
    );
  }
  return (
    <div class="lu-run-foot">
      <span class="soft">{tr(locale, "You can close this window. Keep the Hub program running.", "이 창을 닫아도 계속됩니다. Hub 프로그램은 켜 두세요.")}</span>
      <button type="button" class="btn" onClick={() => setAsking(true)}>{tr(locale, "Stop", "멈추기")}</button>
    </div>
  );
}

/** One run of the drill, its check, or its clean-up. */
export function DrillRun({ job, now, busy, locale, onStart, onStop, notice, leave }: {
  job: AzureDirectUpdateJob;
  now: number;
  busy: boolean;
  locale: HubLocale;
  onStart: Start;
  /** False when the Hub refused to stop. */
  onStop: () => Promise<boolean>;
  notice: ComponentChildren;
  leave: ComponentChildren;
}) {
  const [stopping, setStopping] = useState(false);
  useEffect(() => setStopping(false), [job.job_id]);
  const title = drillTitle(job, locale);
  const mode = job.drill!.mode;
  if (job.phase === "running") {
    return (
      <>
        <h3 class="lu-return-title">{title}</h3>
        <UpdateProgress job={job} now={now} locale={locale}>
          {notice}
          {mode === "run" && (
            <StopDrill
              job={job}
              stopping={stopping}
              locale={locale}
              onStop={() => {
                setStopping(true);
                void onStop().then((ok) => { if (!ok) setStopping(false); });
              }}
            />
          )}
        </UpdateProgress>
      </>
    );
  }
  const ok = job.phase === "ready";
  const report = drillReport(job);
  const left = drillServerLeft(job);
  const asks = ok && mode === "plan";
  const proven = ok && mode === "run";
  const minutes = Math.max(1, Math.ceil((report.total_secs ?? 0) / 60));
  const server = report.deleted === undefined ? "" : left
    ? tr(locale, "Still there", "남아 있음")
    : tr(locale, "Deleted, confirmed by Azure", "삭제됨, Azure에서 확인");
  const rows: readonly (readonly [string, ComponentChildren])[] = asks
    ? [
        [tr(locale, "Cost", "비용"), drillCostText(report, locale)],
        [tr(locale, "Time", "시간"), drillTimeText(report, locale)],
        [tr(locale, "Creates", "만드는 것"), (
          <>
            {tr(locale, `Database server (${drillSizeText(report)}) and its private address`, `데이터베이스 서버(${drillSizeText(report)})와 비공개 주소`)}
            <br />
            <span class="mono">{report.server}</span>
          </>
        )],
        [tr(locale, "Afterwards", "끝나면"), tr(locale, "Both are deleted, also after an error or when you stop it", "둘 다 지웁니다. 실패하거나 멈춰도 지웁니다")],
      ]
    : proven
      ? [
          [tr(locale, "Backup of", "백업 시점"), timeText(report.at, locale)],
          [tr(locale, "Read", "읽은 기록"), tr(locale, `${countText(report.rows ?? 0, locale)} in ${report.tables ?? 0} tables, all of it`, `표 ${report.tables ?? 0}개의 ${countText(report.rows ?? 0, locale)} 전부`)],
          [tr(locale, "Time needed", "걸린 시간"), tr(locale, `${minutes} min`, `${minutes}분`)],
          [tr(locale, "Temporary server", "임시 서버"), server],
        ]
      : ok ? [] : [
          [tr(locale, "Cause", "원인"), drillCause(job, locale)],
          [tr(locale, "FDAI now", "지금 FDAI"), tr(locale, "Runs as before with its own database", "전과 같이 자기 데이터베이스로 실행됩니다")],
          [tr(locale, "Temporary server", "임시 서버"), server],
        ];
  const warn = left || Boolean(report.empty?.length);
  return (
    <>
      <section class={`lu-card lu-result ${!ok ? "is-fail" : warn ? "is-warn" : asks ? "" : "is-ok"}`} aria-label={tr(locale, "Result", "결과")}>
        <div role={ok ? "status" : "alert"}><h3>{title}</h3></div>
        <ResultFacts rows={rows} />
        {left && <Leftover servers={report.server ? [report.server] : []} busy={busy} locale={locale} onStart={onStart} />}
        {proven && Boolean(report.empty?.length) && (
          <p class="banner warn">
            {tr(locale, "Tables with records today that are empty in the backup: ", "지금은 기록이 있지만 백업에서는 비어 있는 표: ")}
            <span class="mono">{report.empty!.slice(0, 10).join(", ")}</span>
          </p>
        )}
        {proven && (
          <p class="soft">
            {tr(
              locale,
              `Record this drill (${minutes} min) in the Console under System Diagnostics, "Backup and restore". The Console then says when the next one is due.`,
              `이 훈련(${minutes}분)을 Console의 시스템 상태 진단에 있는 "백업과 복원"에 기록하세요. 다음 훈련 시기를 Console이 알려 줍니다.`,
            )}
          </p>
        )}
        <div class="lu-actions">
          {asks && (
            <button type="button" class="btn primary" disabled={busy} onClick={() => onStart("run")}>
              {tr(locale, "Start the restore drill", "복원 훈련 시작")}
            </button>
          )}
          {!ok && !left && mode !== "clean" && (
            <button type="button" class="btn" disabled={busy} onClick={() => onStart("plan")}>
              {tr(locale, "Check again", "다시 확인")}
            </button>
          )}
          {leave}
          {job.log_file && !asks && <UpdateReportLinks jobId={job.job_id} locale={locale} />}
        </div>
      </section>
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
