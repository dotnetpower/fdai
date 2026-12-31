// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Words for the restore drill: what it creates and costs, what it proved, and why it stopped.
import type { AzureDirectUpdateJob, AzureRestoreDrillLeftover, AzureRestoreDrillReport } from "./api";
import { tr, type HubLocale } from "./locale";

/** The newest report of the script, or an empty one while it still works. */
export function drillReport(job: AzureDirectUpdateJob): AzureRestoreDrillReport {
  return job.drill?.report ?? { mode: job.drill?.mode ?? "plan", result: "" };
}

/** Servers that earlier drills of this installation have not deleted yet. */
export function drillLeftoversOf(rows: readonly AzureRestoreDrillLeftover[], group: string, subscription: string): string[] {
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  return rows.filter((row) => same(row.resource_group, group) && same(row.subscription_id, subscription)).map((row) => row.server);
}

/** Temporary servers of other installations, so that a server that costs money is seen before its installation is chosen. */
export function drillLeftoversElsewhere(rows: readonly AzureRestoreDrillLeftover[], group: string, subscription: string): readonly AzureRestoreDrillLeftover[] {
  const here = new Set(drillLeftoversOf(rows, group, subscription));
  return rows.filter((row) => !here.has(row.server));
}

/** Dollars with as many digits as a small price needs. */
function dollars(value: number): string {
  return `$${value.toFixed(value < 0.1 ? 3 : 2)}`;
}

export function drillCostText(report: AzureRestoreDrillReport, locale: HubLocale): string {
  const hourly = report.hourly_usd;
  if (!hourly) return tr(locale, "Azure did not tell the price. It is the price of a second database server of the same size.", "가격을 조회하지 못했습니다. 같은 크기의 데이터베이스 서버를 하나 더 쓰는 비용입니다.");
  return tr(locale, `About ${dollars(hourly)} for each hour that the temporary server exists`, `임시 서버가 있는 동안 시간당 약 ${dollars(hourly)}`);
}

export function drillTimeText(report: AzureRestoreDrillReport, locale: HubLocale): string {
  const [least, most] = report.minutes ?? [10, 60];
  return tr(locale, `Usually ${least} to ${most} minutes, longer with a lot of data`, `보통 ${least}~${most}분, 데이터가 많으면 더 걸립니다`);
}

export function drillSizeText(report: AzureRestoreDrillReport): string {
  return [report.sku?.replace(/^Standard_/, ""), report.disk_gb ? `${report.disk_gb} GiB` : ""].filter(Boolean).join(", ");
}

/** Whether the temporary server may still exist and cost money. */
export function drillServerLeft(job: AzureDirectUpdateJob): boolean {
  return job.phase !== "running" && drillReport(job).deleted === false;
}

export function drillTitle(job: AzureDirectUpdateJob, locale: HubLocale): string {
  const mode = job.drill?.mode;
  const report = drillReport(job);
  if (job.phase === "running") {
    if (mode === "plan") return tr(locale, "Checking what a restore drill needs", "복원 훈련 준비 확인 중");
    if (mode === "clean") return tr(locale, "Deleting the temporary server", "임시 서버 지우는 중");
    return tr(locale, "Restore drill", "복원 훈련");
  }
  if (mode === "clean") {
    return job.phase === "ready"
      ? tr(locale, "The temporary server is gone", "임시 서버를 지웠습니다")
      : tr(locale, "The temporary server is still there", "임시 서버가 아직 남아 있습니다");
  }
  if (job.phase === "ready") {
    if (mode === "plan") return tr(locale, "Start the restore drill?", "복원 훈련을 시작할까요?");
    return report.empty?.length
      ? tr(locale, "The backup was read, but some tables are empty", "백업은 읽었지만 비어 있는 표가 있습니다")
      : tr(locale, "The backup can be restored", "백업으로 복원할 수 있습니다");
  }
  if (job.phase === "aborted") return tr(locale, "The restore drill was stopped", "복원 훈련을 멈췄습니다");
  return report.result === "blocked"
    ? tr(locale, "A restore drill is not possible now", "지금은 복원 훈련을 할 수 없습니다")
    : tr(locale, "The restore drill failed", "복원 훈련에 실패했습니다");
}

/** Why the drill did not start or did not finish, with what a person can do about it. */
export function drillCause(job: AzureDirectUpdateJob, locale: HubLocale): string {
  const { reason, missing } = drillReport(job);
  switch (reason) {
    case "self_hosted":
      return tr(locale, "The database runs inside the installation, so Azure keeps no backup of it.", "데이터베이스가 설치 안에서 실행되어 Azure가 보관하는 백업이 없습니다.");
    case "unreadable_address":
      return tr(locale, "The address of the database could not be read. Check the sign-in and the rights on this computer.", "데이터베이스 주소를 읽지 못했습니다. 이 컴퓨터의 Azure 로그인과 권한을 확인하세요.");
    case "elsewhere":
      return tr(locale, "The database server is not in the resource group of the installation.", "데이터베이스 서버가 설치와 다른 리소스 그룹에 있습니다.");
    case "not_ready":
      return tr(locale, "The database server is not running. Start it, then try again.", "데이터베이스 서버가 실행 중이 아닙니다. 서버를 켠 뒤 다시 시도하세요.");
    case "no_private_network":
      return tr(locale, "The database has no private address, and a copy of all records must not be reachable from outside.", "데이터베이스에 비공개 주소가 없습니다. 모든 기록의 사본을 외부에서 닿을 수 있는 곳에 만들지 않습니다.");
    case "no_backup":
      return tr(locale, "Azure has no backup yet. The first one exists some minutes after the server was created.", "아직 Azure 백업이 없습니다. 첫 백업은 서버를 만들고 몇 분 뒤에 생깁니다.");
    case "restore_refused":
      return tr(locale, "Azure could not restore the backup. The log shows the answer of Azure.", "Azure가 백업을 복원하지 못했습니다. Azure의 응답은 로그에 있습니다.");
    case "network":
      return tr(locale, "The temporary server could not get a private address.", "임시 서버에 비공개 주소를 붙이지 못했습니다.");
    case "source_unreachable":
      return tr(locale, "The temporary server could not be reached or refused the sign-in.", "임시 서버에 연결하지 못했거나 로그인이 거부되었습니다.");
    case "used_unreachable":
      return tr(locale, "The database that FDAI uses did not answer, so nothing could be compared. Check that its server is running.", "FDAI가 쓰는 데이터베이스가 응답하지 않아 비교하지 못했습니다. 서버가 켜져 있는지 확인하세요.");
    case "unreadable":
      return tr(locale, "The restored records could not be read in full. Take this seriously: this backup may not bring FDAI back.", "복원한 기록을 끝까지 읽지 못했습니다. 이 백업으로는 FDAI를 되살리지 못할 수 있습니다.");
    case "tables_missing": {
      const names = (missing ?? []).slice(0, 5).join(", ");
      return tr(locale, `Tables are missing in the restored database${names ? `: ${names}` : "."}`, `복원한 데이터베이스에 없는 표가 있습니다${names ? `: ${names}` : "."}`);
    }
    case "no_result":
      return tr(locale, "The check in Azure left no result. The log shows why.", "Azure에서 실행한 확인 작업이 결과를 남기지 못했습니다. 이유는 로그에 있습니다.");
    case "stopped":
      return tr(locale, "It was stopped before the end.", "끝나기 전에 멈췄습니다.");
    default:
      return job.phase === "aborted"
        ? tr(locale, "It was stopped before the end.", "끝나기 전에 멈췄습니다.")
        : job.message.replace(/^ERROR:\s*/, "") || tr(locale, "It ended without a result.", "결과 없이 끝났습니다.");
  }
}
