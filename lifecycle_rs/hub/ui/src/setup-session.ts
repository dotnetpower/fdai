// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Reads the local setup wizard's status for the first page: is an installation running, did it
// stop, or does a reviewed plan wait? Display only; the wizard itself decides what may run next.
import type { BootstrapStatus } from "./api";
import { tr, type HubLocale } from "./locale";

export type SetupSessionKind = "running" | "stopped" | "waiting";

export interface SetupSession {
  readonly kind: SetupSessionKind;
  readonly title: string;
  readonly detail: string;
  readonly action: string;
}

const STOPPED_PHASES: ReadonlySet<string> = new Set(["failed", "interrupted", "blocked"]);

const STAGE_NAMES: Readonly<Record<string, readonly [string, string]>> = {
  providers_rg: ["Providers & resource group", "리소스 공급자 및 리소스 그룹"],
  acr_images: ["Container images", "ACR 및 컨테이너 이미지 준비"],
  identities_rbac: ["Identities & permissions", "관리 ID 및 RBAC 권한 부여"],
  database: ["Database", "데이터베이스 프로비저닝"],
  entra_app: ["Entra ID sign-in app", "Entra ID 인증 앱 구성"],
  runtime_infra: ["Network & runtime", "네트워크 및 런타임 인프라"],
  db_migrations: ["Database migration", "데이터베이스 마이그레이션"],
  workloads_verify: ["Workloads & health check", "워크로드 배포 및 정상 동작 검증"],
};

function elapsedMinutes(startedAt: string | null | undefined, now: Date): number | null {
  const started = Date.parse(startedAt ?? "");
  if (!Number.isFinite(started)) return null;
  const minutes = Math.floor((now.getTime() - started) / 60_000);
  return minutes >= 0 ? minutes : null;
}

/** The wizard session that the first page should point at, or null when nothing is open. */
export function describeSetupSession(
  status: BootstrapStatus | null,
  locale: HubLocale,
  now: Date = new Date(),
): SetupSession | null {
  if (!status) return null;
  const exec = status.execution ?? null;
  const target = exec?.resource_group?.trim() || status.last_decision?.resource_group?.trim() || "";
  const named = target || tr(locale, "FDAI", "FDAI");
  const stageIds = (exec?.stage_timings ?? []).map((stage) => stage.id);
  const stageText = (stageId: string | null | undefined): string => {
    if (!stageId) return "";
    const name = STAGE_NAMES[stageId];
    const position = stageIds.indexOf(stageId) + 1;
    return [
      position > 0
        ? tr(locale, `Stage ${position} of ${stageIds.length}`, `${stageIds.length}단계 중 ${position}단계`)
        : "",
      name ? tr(locale, name[0], name[1]) : "",
    ].filter(Boolean).join(" · ");
  };

  if (status.phase === "working") {
    const installing = exec?.status === "running" && exec.dry_run === false;
    const minutes = installing ? elapsedMinutes(exec?.started_at, now) : null;
    return {
      kind: "running",
      title: installing
        ? tr(locale, `Installing ${named}`, `${named} 설치 중`)
        : tr(locale, "The setup wizard is working", "설치 마법사가 작업 중입니다"),
      detail: installing
        ? [
            stageText(exec?.current_stage),
            minutes === null
              ? ""
              : minutes < 1
                ? tr(locale, "Just started", "방금 시작")
                : tr(locale, `${minutes} min elapsed`, `${minutes}분 지남`),
          ].filter(Boolean).join(" · ")
        : tr(locale, "Open the wizard to follow it.", "마법사를 열면 진행 내용을 볼 수 있습니다."),
      action: tr(locale, "View progress", "진행 보기"),
    };
  }
  // A phase without a plan or a run is only a failed sign-in or lookup, not an installation.
  if (STOPPED_PHASES.has(status.phase) && (exec || status.request_id)) {
    const stage = stageText(exec?.failed_stage || exec?.current_stage);
    return {
      kind: "stopped",
      title: tr(locale, `Installation of ${named} stopped`, `${named} 설치가 멈췄습니다`),
      detail: [
        stage,
        tr(locale, "Finished stages are kept.", "완료한 단계는 그대로 남아 있습니다."),
      ].filter(Boolean).join(" · "),
      action: tr(locale, "Continue", "이어서 진행"),
    };
  }
  const dryRunPassed = status.phase === "unverified" && exec?.dry_run === true && exec.status === "succeeded";
  if (status.phase === "review" || dryRunPassed) {
    return {
      kind: "waiting",
      title: tr(locale, `The plan for ${named} is ready`, `${named} 설치 계획이 준비되었습니다`),
      detail: tr(locale, "Nothing is deployed until you approve it.", "승인해야 배포가 시작됩니다."),
      action: tr(locale, "Review plan", "계획 보기"),
    };
  }
  return null;
}
