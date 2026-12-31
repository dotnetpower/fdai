// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { ComponentChildren } from "preact";
import type { AzureDirectUpdateJob, AzureDirectUpdateRequest } from "../api";
import { tr, type HubLocale } from "../locale";
import {
  backupText,
  changeText,
  databaseDecision,
  pauseLines,
  removalLines,
  spaceText,
} from "../update-database";
import { CommandBlock } from "./azure-update-command";
import { Badge } from "./badge";

type ResultText = readonly [variant: "ok" | "info" | "warn" | "fail" | "mute", en: string, ko: string];

const STOPPED: ResultText = ["warn", "Not running", "중지됨"];
const RESULT: Readonly<Record<string, ResultText>> = {
  ok: ["ok", "Tried", "확인함"],
  updated: ["ok", "Updated", "변경 완료"],
  blocked: ["fail", "Stopped", "멈춤"],
  failed: ["fail", "Failed", "실패"],
  not_checked: ["mute", "Not tried", "확인 못 함"],
};

function lines(values: readonly string[]): ComponentChildren {
  return values.length === 0 ? "" : <ul>{values.map((value) => <li key={value}>{value}</li>)}</ul>;
}

/** What the update does to the database, whether it can, and what a person can decide about it. */
export function UpdateDatabase({ job, locale, busy, canCheck, onCheck }: {
  job: AzureDirectUpdateJob;
  locale: HubLocale;
  busy: boolean;
  /** False when this Hub may only show commands. */
  canCheck: boolean;
  /** Starts a check that tries the change in the database. */
  onCheck: (change: Partial<AzureDirectUpdateRequest>) => void;
}) {
  const database = job.database;
  if (!database) return null;
  const stopped = database.stopped === true;
  const [variant, en, ko] = stopped ? STOPPED : RESULT[database.result] ?? RESULT.not_checked!;
  const removes = removalLines(database, locale);
  const broken = (database.breaks_old ?? []).filter((name) => !(database.removes ?? []).some((row) => row.table === name));
  const pauses = pauseLines(database, locale);
  const known = database.result !== "not_checked" && !stopped;
  const rows: readonly (readonly [string, ComponentChildren])[] = [
    [tr(locale, "Structure changes", "구조 변경"), known ? changeText(database, locale) : ""],
    [tr(locale, "Data removed", "지워지는 데이터"), removes.length > 0 ? lines(removes) : database.result === "ok" ? tr(locale, "None", "없음") : ""],
    [tr(locale, "Earlier version", "이전 버전"), broken.length > 0
      ? tr(locale, `Can no longer use: ${broken.join(", ")}`, `더 이상 쓸 수 없는 표: ${broken.join(", ")}`)
      : ""],
    [tr(locale, "Writes pause for", "쓰기가 잠시 멈추는 표"), lines(pauses)],
    [tr(locale, "Space", "공간"), spaceText(database, locale)],
    [tr(locale, "Backup", "백업"), backupText(database, locale)],
  ];
  const decision = databaseDecision(job, locale);
  const offersCheck = canCheck && job.dry_run && job.phase === "ready" && !known && !stopped;
  return (
    <section class="lu-card lu-database" aria-label={tr(locale, "Database", "데이터베이스")}>
      <div class="lu-card-head">
        <h3>{tr(locale, "Database", "데이터베이스")}</h3>
        <Badge variant={variant}>{tr(locale, en, ko)}</Badge>
      </div>
      <dl class="lu-result-facts">
        {rows.filter(([, value]) => value !== "").map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      {job.dry_run && stopped && (
        <div class="lu-backup">
          <h4>{tr(locale, "Start it", "켜기")}</h4>
          <p class="soft">
            {tr(
              locale,
              "The update starts it by itself. To check the data or to back up first, start it with this command and wait a minute or two. If the installation reaches the internet through a firewall, start the firewall first.",
              "업데이트를 시작하면 자동으로 켜집니다. 데이터를 확인하거나 직접 백업하려면 이 명령으로 먼저 켜고 1~2분 기다리세요. 방화벽을 거쳐 인터넷에 나가는 설치라면 방화벽부터 켜세요.",
            )}
          </p>
          {database.start_command && (
            <CommandBlock
              command={database.start_command}
              label={tr(locale, "Run in a terminal that is signed in to Azure", "Azure에 로그인한 터미널에서 실행")}
              locale={locale}
            />
          )}
        </div>
      )}
      {job.dry_run && database.backup_command && !stopped && (
        <details class="lc-disclosure lc-disclosure--inline">
          <summary>{tr(locale, "Back up yourself (optional)", "직접 백업하기 (선택)")}</summary>
          <div class="lu-return-data">
          <p class="soft">
            {tr(
              locale,
              "The file fdai-manual.dump goes to the volume of the database and uses its space.",
              "백업 파일(fdai-manual.dump)은 데이터베이스 볼륨에 저장되며 그 공간을 씁니다.",
            )}
          </p>
          <CommandBlock
            command={database.backup_command}
            label={tr(locale, "Run in a terminal that is signed in to Azure", "Azure에 로그인한 터미널에서 실행")}
            locale={locale}
          />
          </div>
        </details>
      )}
      {offersCheck && (
        <div class="lu-actions">
          <button type="button" class="btn" disabled={busy} onClick={() => onCheck({})}>
            {tr(locale, "Dry run with the database too", "데이터베이스까지 드라이런")}
          </button>
          <span class="soft">
            {tr(
              locale,
              "Tries the change with your data and undoes it. Recommended with a lot of data.",
              "저장된 데이터로 변경을 시험하고 되돌립니다. 데이터가 많으면 먼저 하세요.",
            )}
          </span>
        </div>
      )}
      {decision && canCheck && (
        <div class="lu-actions">
          <button type="button" class={`btn ${decision.recommended ? "primary" : ""}`} disabled={busy} onClick={() => onCheck(decision.change)}>
            {decision.label}
          </button>
          <span class="soft">{decision.note}</span>
        </div>
      )}
    </section>
  );
}
