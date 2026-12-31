// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// What an update does to the database, in the words of a person. The Hub gets the facts from the update script,
// which tries every change against the stored data and rolls it back (lib/database-guard.sh).
import type { AzureDirectUpdateJob, AzureDirectUpdateRequest, AzureUpdateDatabase } from "./api";
import { tr, type HubLocale } from "./locale";

/** "1.2 GB", or "Less than 1 MB" for an empty table. */
export function sizeText(mb: number, locale: HubLocale): string {
  if (mb < 1) return tr(locale, "Less than 1 MB", "1 MB 미만");
  if (mb < 1024) return `${Math.round(mb)} MB`;
  const gb = mb / 1024;
  return `${gb >= 100 ? Math.round(gb) : Math.round(gb * 10) / 10} GB`;
}

function rowsText(rows: number | null | undefined, locale: HubLocale): string {
  if (rows === null || rows === undefined) return "";
  const count = Math.round(rows).toLocaleString(locale === "ko" ? "ko-KR" : "en-US");
  return tr(locale, `${count} rows`, `${count}행`);
}

function joined(parts: readonly string[]): string {
  return parts.filter(Boolean).join(", ");
}

const REMOVE_TEXT: Readonly<Record<string, readonly [en: string, ko: string]>> = {
  drop: ["whole table", "표 전체"],
  truncate: ["all rows", "모든 행"],
  dropcol: ["one column or more", "일부 열"],
  delete: ["some rows", "일부 행"],
};

/** Stored data that the new version removes, one line for each table. */
export function removalLines(database: AzureUpdateDatabase, locale: HubLocale): string[] {
  return (database.removes ?? []).map((row) => {
    const text = REMOVE_TEXT[row.how];
    return `${row.table} (${joined([text ? tr(locale, text[0], text[1]) : row.how, rowsText(row.rows, locale)])})`;
  });
}

/** Tables that take no new entries while they are changed, the largest first. */
export function pauseLines(database: AzureUpdateDatabase, locale: HubLocale): string[] {
  return (database.tables ?? [])
    .filter((table) => table.pauses)
    .map((table) => `${table.name} (${joined([sizeText(table.mb ?? 0, locale), rowsText(table.rows, locale)])})`);
}

export function changeText(database: AzureUpdateDatabase, locale: HubLocale): string {
  const pending = database.pending ?? 0;
  if (database.result === "updated") {
    const applied = database.applied ?? 0;
    return applied > 0 ? tr(locale, `${applied} applied`, `${applied}건 적용함`) : tr(locale, "None were needed", "바꿀 것이 없었습니다");
  }
  if (pending === 0) return database.result === "ok" ? tr(locale, "None", "없음") : "";
  const tested = database.tested ?? 0;
  if (database.result !== "ok" || database.trial === "none") return tr(locale, `${pending}`, `${pending}건`);
  return tested >= pending
    ? tr(locale, `${pending}, all tried with your data`, `${pending}건, 모두 저장된 데이터로 시험함`)
    : tr(
        locale,
        `${pending}, ${tested} tried with your data. The others change large tables and are undone if they fail.`,
        `${pending}건 중 ${tested}건을 저장된 데이터로 시험함. 나머지는 큰 표를 바꾸며, 실패하면 그 변경은 되돌립니다.`,
      );
}

export function spaceText(database: AzureUpdateDatabase, locale: HubLocale): string {
  const needed = database.need_mb ?? 0;
  return joined([
    database.db_mb !== undefined ? tr(locale, `${sizeText(database.db_mb, locale)} of data`, `데이터 ${sizeText(database.db_mb, locale)}`) : "",
    database.free_mb !== undefined ? tr(locale, `${sizeText(database.free_mb, locale)} free`, `남은 공간 ${sizeText(database.free_mb, locale)}`) : "",
    database.disk_gb !== undefined ? tr(locale, `disk of ${database.disk_gb} GB`, `디스크 ${database.disk_gb} GB`) : "",
    needed > 0 ? tr(locale, `the change needs ${sizeText(needed, locale)}`, `변경에 ${sizeText(needed, locale)} 필요`) : "",
  ]);
}

export function backupText(database: AzureUpdateDatabase, locale: HubLocale): string {
  if (database.backup === "done") {
    return tr(locale, "Made before the change, on the volume of the database", "바꾸기 전에 데이터베이스 볼륨에 만들었습니다");
  }
  if (database.backup === "no_room" && database.result === "ok") {
    return tr(locale, "None will be made, as you decided", "선택한 대로 백업 없이 진행합니다");
  }
  if (database.backup === "no_room") return tr(locale, "Not made, too little free space", "공간이 부족해 만들지 못했습니다");
  if (database.backup === "failed") return tr(locale, "Not made, it failed", "만들지 못했습니다");
  if (database.managed) return tr(locale, "Azure keeps automatic backups", "Azure가 자동으로 백업합니다");
  return database.mode === "check" || database.result === "not_checked"
    ? tr(locale, "The update makes one before the change", "업데이트가 바꾸기 전에 만듭니다")
    : "";
}

/** Why the database stopped the update and what to do now, or nothing when it did not. */
export function databaseCause(job: Pick<AzureDirectUpdateJob, "database">, locale: HubLocale): string {
  const database = job.database;
  if (!database || (database.result !== "blocked" && database.result !== "failed")) return "";
  const where = joined([
    database.table ? tr(locale, `table ${database.table}`, `표 ${database.table}`) : "",
    database.rule ? tr(locale, `rule ${database.rule}`, `규칙 ${database.rule}`) : "",
  ]);
  const at = where ? ` (${where})` : "";
  const missing = Math.max(0, (database.need_mb ?? 0) + (database.reserve_mb ?? 0) - (database.free_mb ?? 0));
  const missingBackup = missing + (database.backup_mb ?? 0) - Math.max(0, (database.free_mb ?? 0) - (database.need_mb ?? 0) - (database.reserve_mb ?? 0));
  switch (database.reason) {
    case "data_conflict":
      return tr(
        locale,
        `Stored data does not fit a rule of the new version${at}. Correct these rows, then run the dry run again.`,
        `저장된 데이터가 새 버전의 규칙에 맞지 않습니다${at}. 해당 행을 고친 뒤 드라이런을 다시 실행하세요.`,
      );
    case "structure_conflict":
      return tr(
        locale,
        `The structure of the database is not as the installed version made it${at}. Somebody probably changed it by hand. Undo that change, then run the dry run again.`,
        `데이터베이스 구조가 설치된 버전이 만든 것과 다릅니다${at}. 누군가 직접 바꿨을 수 있습니다. 그 변경을 되돌린 뒤 드라이런을 다시 실행하세요.`,
      );
    case "disk":
      if (database.grow_to_gb) {
        return tr(locale, "The disk of the database has too little free space. Make the disk larger. No data is deleted.", "데이터베이스 디스크에 남은 공간이 부족합니다. 디스크를 늘리세요. 데이터는 지우지 않습니다.");
      }
      return tr(
        locale,
        `The volume of the database has too little free space${missing > 0 ? `, ${sizeText(missing, locale)} more is needed` : ""}. Enlarge it, then run the dry run again.`,
        `데이터베이스 볼륨에 남은 공간이 부족합니다${missing > 0 ? `. ${sizeText(missing, locale)}가 더 필요합니다` : ""}. 볼륨을 늘린 뒤 드라이런을 다시 실행하세요.`,
      );
    case "read_only":
      return tr(
        locale,
        "The database accepts no changes now. Usually its disk is almost full.",
        "데이터베이스가 지금 변경을 받지 않습니다. 보통 디스크가 거의 찼을 때 이렇게 됩니다.",
      );
    case "needs_consent":
      return (database.removes ?? []).length > 0
        ? tr(locale, "The new version removes stored data. Look at the list below and decide.", "새 버전이 저장된 데이터를 지웁니다. 아래 목록을 보고 결정하세요.")
        : tr(
            locale,
            "After this change the earlier version can no longer use the database. Look at the list below and decide.",
            "이 변경 뒤에는 이전 버전이 데이터베이스를 쓸 수 없습니다. 아래 목록을 보고 결정하세요.",
          );
    case "no_backup":
      if ((database.removes ?? []).length > 0) {
        return tr(
          locale,
          "The update removes stored data, but no backup could be made before it. Enlarge the volume of the database, then run the dry run again.",
          "저장된 데이터를 지우는 업데이트인데 먼저 백업을 만들지 못했습니다. 데이터베이스 볼륨을 늘린 뒤 드라이런을 다시 실행하세요.",
        );
      }
      if (database.backup !== "no_room") {
        return tr(
          locale,
          "No backup of the database could be made before the change. The log says why. Correct that and run the dry run again, or go on without a backup.",
          "바꾸기 전에 데이터베이스를 백업하지 못했습니다. 이유는 로그에 있습니다. 고친 뒤 드라이런을 다시 실행하거나 백업 없이 계속할 수 있습니다.",
        );
      }
      return tr(
        locale,
        `The volume of the database has no room for a backup${missingBackup > 0 ? `, ${sizeText(missingBackup, locale)} more is needed` : ""}. Enlarge it and run the dry run again, or go on without a backup.`,
        `데이터베이스 볼륨에 백업할 공간이 부족합니다${missingBackup > 0 ? `. ${sizeText(missingBackup, locale)}가 더 필요합니다` : ""}. 볼륨을 늘린 뒤 드라이런을 다시 실행하거나 백업 없이 계속할 수 있습니다.`,
      );
    case "stopped":
      return tr(
        locale,
        "The database job was stopped before it finished. Start the update again, and it goes on with the changes that are left.",
        "데이터베이스 작업이 끝나기 전에 중지됐습니다. 업데이트를 다시 시작하면 남은 변경부터 이어서 진행합니다.",
      );
    case "busy":
      return tr(
        locale,
        `Other work used a table for too long${at}. Start again at a quieter time. The update continues where it stopped.`,
        `다른 작업이 표를 오래 쓰고 있어 바꾸지 못했습니다${at}. 한가한 시간에 다시 시작하면 멈춘 곳부터 이어집니다.`,
      );
    case "running":
      return tr(
        locale,
        "Another change of this database is still running. Wait until it ends, then run the dry run again.",
        "이 데이터베이스를 바꾸는 다른 작업이 아직 실행 중입니다. 끝난 뒤 드라이런을 다시 실행하세요.",
      );
    case "permission":
      return tr(
        locale,
        `The database user may not make this change${at}. A database administrator has to grant the right.`,
        `데이터베이스 사용자에게 이 변경을 할 권한이 없습니다${at}. 데이터베이스 관리자가 권한을 주어야 합니다.`,
      );
    case "stopped":
      return tr(
        locale,
        "The database is stopped, so its data cannot be checked. Start it with the command below, then run the dry run again.",
        "데이터베이스가 중지되어 있어 데이터를 확인할 수 없습니다. 아래 명령으로 켠 뒤 드라이런을 다시 실행하세요.",
      );
    case "unreachable":
      return tr(
        locale,
        "The database did not answer. Check that it runs, then run the dry run again.",
        "데이터베이스가 응답하지 않습니다. 실행 중인지 확인한 뒤 드라이런을 다시 실행하세요.",
      );
    default:
      return tr(
        locale,
        `The database could not be changed${at}. The log shows the message of the database.`,
        `데이터베이스를 바꾸지 못했습니다${at}. 데이터베이스가 남긴 메시지는 로그에 있습니다.`,
      );
  }
}

/** What a person can decide on the page after the database stopped the update. */
export interface DatabaseDecision {
  label: string;
  /** What it costs. */
  note: string;
  /** False when repairing the cause is the better way, so the page does not lead to this choice. */
  recommended: boolean;
  change: Pick<AzureDirectUpdateRequest, "accept_database_changes" | "without_database_backup" | "grow_database_disk">;
}

export function databaseDecision(job: Pick<AzureDirectUpdateJob, "database">, locale: HubLocale): DatabaseDecision | null {
  const database = job.database;
  if (database?.result !== "blocked" && database?.result !== "failed") return null;
  if (database.reason === "needs_consent") {
    const removes = (database.removes ?? []).length > 0;
    return {
      label: removes ? tr(locale, "Agree to the removal and run the dry run again", "삭제에 동의하고 드라이런 다시 실행") : tr(locale, "Agree and run the dry run again", "동의하고 드라이런 다시 실행"),
      note: removes
        ? tr(locale, "Nothing is removed before you start the update.", "업데이트를 시작하기 전에는 아무것도 지우지 않습니다.")
        : tr(locale, "Going back to the earlier version then needs a restore of the database.", "이전 버전으로 돌아가려면 데이터베이스를 복원해야 합니다."),
      recommended: true,
      change: { accept_database_changes: true },
    };
  }
  if (database.reason === "no_backup" && (database.removes ?? []).length === 0) {
    return {
      label: tr(locale, "Go on without a backup and run the dry run again", "백업 없이 계속하도록 드라이런 다시 실행"),
      note: tr(
        locale,
        "Without a backup, the database cannot go back to the time before the update.",
        "백업이 없으면 데이터베이스를 업데이트 전으로 되돌릴 수 없습니다.",
      ),
      recommended: false,
      change: { without_database_backup: true },
    };
  }
  if (database.grow_to_gb) {
    return {
      label: tr(locale, `Run the dry run again with a disk of ${database.grow_to_gb} GB`, `디스크를 ${database.grow_to_gb} GB로 늘려 드라이런 다시 실행`),
      note: tr(
        locale,
        "The disk grows only when you start the update. Azure cannot make it smaller again, and a larger disk costs more.",
        "디스크는 업데이트를 시작할 때 늘어납니다. 늘린 디스크는 다시 줄일 수 없고 비용이 늘어납니다.",
      ),
      recommended: true,
      change: { grow_database_disk: database.grow_to_gb },
    };
  }
  return null;
}
