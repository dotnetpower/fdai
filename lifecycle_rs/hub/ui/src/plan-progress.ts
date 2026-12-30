// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { PlanDetail } from "./api";
import { tr, type HubLocale } from "./locale";

export type StepState = "done" | "active" | "pending" | "failed" | "skipped";

export interface RolloutStep {
  readonly id: "issued" | "agent-started" | "rollout-verify" | "terminal";
  readonly title: string;
  readonly detail: string;
  readonly state: StepState;
  readonly timestamp: string | null;
}

export interface TargetComponentEntry {
  readonly component: string;
  readonly digest: string;
  readonly shortDigest: string;
  readonly order: number;
}

export interface PlanProgressView {
  readonly phase: "waiting_agent" | "applying" | "applied" | "rolled_back" | "rejected" | "expired" | "superseded";
  readonly headline: string;
  readonly guidance: string;
  readonly variant: "ok" | "info" | "warn" | "fail" | "mute";
  readonly shouldAutoPoll: boolean;
  readonly startedAt: string | null;
  readonly finishedAt: string | null;
  readonly elapsedLabel: string | null;
  readonly steps: readonly RolloutStep[];
}

const COMPONENT_ROLLOUT_RANK: Record<string, number> = {
  "core-control-plane": 1,
  "operator-service": 2,
  "document-ingestion-api": 3,
  "document-processing-worker": 4,
  "isolated-executor": 5,
  "system-knowledge-service": 6,
  "console-v1": 7,
};

/** Format elapsed milliseconds as a compact localized duration string. */
export function formatElapsedDuration(ms: number, locale: HubLocale = "en"): string {
  const safeSecs = Math.max(0, Math.floor(ms / 1000));
  const hrs = Math.floor(safeSecs / 3600);
  const mins = Math.floor((safeSecs % 3600) / 60);
  const secs = safeSecs % 60;
  if (hrs > 0) {
    return locale === "ko" ? `${hrs}시간 ${mins}분 ${secs}초` : `${hrs}h ${mins}m ${secs}s`;
  }
  if (mins > 0) {
    return locale === "ko" ? `${mins}분 ${secs}초` : `${mins}m ${secs}s`;
  }
  return locale === "ko" ? `${secs}초` : `${secs}s`;
}

/** Order target workload images in actual ACA/K8s rollout sequence (Core -> Operator -> Console). */
export function orderedTargetComponents(
  targetImages: Record<string, string> | null | undefined,
): TargetComponentEntry[] {
  if (!targetImages) return [];
  return Object.entries(targetImages)
    .sort(([a], [b]) => {
      const ra = COMPONENT_ROLLOUT_RANK[a] ?? 50;
      const rb = COMPONENT_ROLLOUT_RANK[b] ?? 50;
      return ra - rb || a.localeCompare(b);
    })
    .map(([component, digest], idx) => ({
      component,
      digest,
      shortDigest: digest.length > 23 ? `${digest.slice(0, 19)}…` : digest,
      order: idx + 1,
    }));
}

/** Human-readable localized label for a Plan report outcome. */
export function reportOutcomeLabel(outcome: string, locale: HubLocale = "en"): string {
  switch (outcome) {
    case "apply-started":
      return tr(locale, "Rollout started", "업데이트 적용 시작");
    case "applied":
      return tr(locale, "Applied & verified", "적용 및 헬스 검증 완료");
    case "rolled-back":
      return tr(locale, "Automatically rolled back", "자동 롤백 완료");
    case "rejected":
      return tr(locale, "Rejected by agent", "에이전트 검증 거부");
    default:
      return outcome;
  }
}

/** Derive live rollout stepper, phase summary, auto-poll eligibility, and elapsed timing from a PlanDetail. */
export function derivePlanProgress(
  plan: Pick<PlanDetail, "status" | "expires_at" | "target_release_id" | "events" | "reports">,
  now = Date.now(),
  locale: HubLocale = "en",
): PlanProgressView {
  const issuedEvent = plan.events.find((e) => e.kind.toUpperCase() === "ISSUED") ?? plan.events[0] ?? null;
  const startedReport = plan.reports.find((r) => r.outcome === "apply-started") ?? null;
  const latestReport = plan.reports.length > 0 ? plan.reports[plan.reports.length - 1]! : null;
  const isExpired = Date.parse(plan.expires_at) <= now;

  const startedAt = startedReport?.received_at ?? issuedEvent?.recorded_at ?? null;
  const isTerminalOutcome =
    latestReport?.outcome === "applied" ||
    latestReport?.outcome === "rolled-back" ||
    latestReport?.outcome === "rejected";
  const finishedAt = isTerminalOutcome ? latestReport?.received_at ?? null : null;

  let elapsedLabel: string | null = null;
  if (startedAt) {
    const startMs = Date.parse(startedAt);
    const endMs = finishedAt ? Date.parse(finishedAt) : now;
    if (Number.isFinite(startMs) && Number.isFinite(endMs) && endMs >= startMs) {
      elapsedLabel = formatElapsedDuration(endMs - startMs, locale);
    }
  }

  if (latestReport?.outcome === "applied") {
    return {
      phase: "applied",
      variant: "ok",
      shouldAutoPoll: false,
      startedAt,
      finishedAt,
      elapsedLabel,
      headline: tr(
        locale,
        `Release v${plan.target_release_id} applied and health-verified`,
        `v${plan.target_release_id} 업데이트 적용 및 헬스 검증 완료`,
      ),
      guidance: tr(
        locale,
        "All target workloads are healthy on the pinned digests. No extra steps are needed in the Console — simply refresh an open Console tab to load the updated UI.",
        "대상 워크로드가 모두 새 다이제스트 이미지로 정상 기동되었습니다. 콘솔 웹에서 별도로 작업할 내용은 없으며, 이미 열어 둔 콘솔 탭만 새로고침하면 최신 화면이 반영됩니다.",
      ),
      steps: [
        {
          id: "issued",
          title: tr(locale, "Plan signed & issued", "계획 서명 · 발급"),
          detail: tr(locale, `Target v${plan.target_release_id}`, `목표 v${plan.target_release_id}`),
          state: "done",
          timestamp: issuedEvent?.recorded_at ?? null,
        },
        {
          id: "agent-started",
          title: tr(locale, "Agent verified & started", "에이전트 수신 · 검증"),
          detail: tr(locale, "Signature & dry-run passed", "서명 · 사전 점검 통과"),
          state: "done",
          timestamp: startedReport?.received_at ?? latestReport.received_at,
        },
        {
          id: "rollout-verify",
          title: tr(locale, "Workloads & health check", "워크로드 전환 · 헬스 검증"),
          detail: tr(locale, "Core → Operator → Console healthy", "Core → Operator → Console 정상"),
          state: "done",
          timestamp: latestReport.received_at,
        },
        {
          id: "terminal",
          title: tr(locale, "Completed", "업데이트 완료"),
          detail: tr(locale, `Running v${plan.target_release_id}`, `v${plan.target_release_id} 운영 중`),
          state: "done",
          timestamp: latestReport.received_at,
        },
      ],
    };
  }

  if (latestReport?.outcome === "rolled-back") {
    return {
      phase: "rolled_back",
      variant: "fail",
      shouldAutoPoll: false,
      startedAt,
      finishedAt,
      elapsedLabel,
      headline: tr(
        locale,
        `Update to v${plan.target_release_id} failed verification and rolled back automatically`,
        `v${plan.target_release_id} 업데이트 검증 실패로 이전 버전으로 자동 롤백됨`,
      ),
      guidance: tr(
        locale,
        "The agent restored the previous healthy release automatically so the Console remains available. Review the execution report below before retrying with a fixed release.",
        "에이전트가 새 리비전의 기동·헬스 검증 실패를 감지해 이전 정상 버전으로 자동 복구했습니다. 콘솔 서비스는 기존 버전으로 계속 정상 동작하며, 아래 실행 보고서의 원인을 확인한 뒤 수정된 릴리스로 다시 업데이트하세요.",
      ),
      steps: [
        {
          id: "issued",
          title: tr(locale, "Plan signed & issued", "계획 서명 · 발급"),
          detail: tr(locale, `Target v${plan.target_release_id}`, `목표 v${plan.target_release_id}`),
          state: "done",
          timestamp: issuedEvent?.recorded_at ?? null,
        },
        {
          id: "agent-started",
          title: tr(locale, "Agent verified & started", "에이전트 수신 · 검증"),
          detail: tr(locale, "Rollout started", "롤아웃 시작됨"),
          state: "done",
          timestamp: startedReport?.received_at ?? null,
        },
        {
          id: "rollout-verify",
          title: tr(locale, "Workloads & health check", "워크로드 전환 · 헬스 검증"),
          detail: tr(locale, "Health or convergence check failed", "리비전 기동 · 헬스 검증 실패"),
          state: "failed",
          timestamp: latestReport.received_at,
        },
        {
          id: "terminal",
          title: tr(locale, "Rolled back safely", "이전 버전 자동 복구"),
          detail: latestReport.reason_code,
          state: "failed",
          timestamp: latestReport.received_at,
        },
      ],
    };
  }

  if (latestReport?.outcome === "rejected") {
    return {
      phase: "rejected",
      variant: "fail",
      shouldAutoPoll: false,
      startedAt,
      finishedAt,
      elapsedLabel,
      headline: tr(
        locale,
        `Plan rejected by agent before rollout`,
        `에이전트가 롤아웃 전 계획을 거부함`,
      ),
      guidance: tr(
        locale,
        "No workload images were changed. Inspect the rejection reason in the execution report below.",
        "워크로드 이미지는 변경되지 않았습니다. 아래 실행 보고서에서 거부 사유를 확인하세요.",
      ),
      steps: [
        {
          id: "issued",
          title: tr(locale, "Plan signed & issued", "계획 서명 · 발급"),
          detail: tr(locale, `Target v${plan.target_release_id}`, `목표 v${plan.target_release_id}`),
          state: "done",
          timestamp: issuedEvent?.recorded_at ?? null,
        },
        {
          id: "agent-started",
          title: tr(locale, "Agent preflight check", "에이전트 사전 검증"),
          detail: latestReport.reason_code,
          state: "failed",
          timestamp: latestReport.received_at,
        },
        {
          id: "rollout-verify",
          title: tr(locale, "Workloads & health check", "워크로드 전환 · 헬스 검증"),
          detail: tr(locale, "Skipped", "건너뜀"),
          state: "skipped",
          timestamp: null,
        },
        {
          id: "terminal",
          title: tr(locale, "Stopped", "중단됨"),
          detail: tr(locale, "Existing release unchanged", "기존 버전 유지"),
          state: "failed",
          timestamp: latestReport.received_at,
        },
      ],
    };
  }

  if (plan.status === "superseded") {
    return {
      phase: "superseded",
      variant: "mute",
      shouldAutoPoll: false,
      startedAt,
      finishedAt,
      elapsedLabel,
      headline: tr(locale, "Superseded by a newer plan", "새 계획으로 대체됨"),
      guidance: tr(
        locale,
        "This historical plan is no longer active. Check the environment page for the latest active plan.",
        "이 계획은 더 이상 실행되지 않습니다. 환경 상세 페이지에서 최신 계획을 확인하세요.",
      ),
      steps: [
        {
          id: "issued",
          title: tr(locale, "Plan signed & issued", "계획 서명 · 발급"),
          detail: tr(locale, `Target v${plan.target_release_id}`, `목표 v${plan.target_release_id}`),
          state: "done",
          timestamp: issuedEvent?.recorded_at ?? null,
        },
        {
          id: "agent-started",
          title: tr(locale, "Agent execution", "에이전트 실행"),
          detail: startedReport
            ? tr(locale, "Started before superseding", "대체 전 시작됨")
            : tr(locale, "Not started", "시작 전 대체됨"),
          state: startedReport ? "done" : "skipped",
          timestamp: startedReport?.received_at ?? null,
        },
        {
          id: "rollout-verify",
          title: tr(locale, "Workloads & health check", "워크로드 전환 · 헬스 검증"),
          detail: tr(locale, "Superseded", "대체됨"),
          state: "skipped",
          timestamp: null,
        },
        {
          id: "terminal",
          title: tr(locale, "Superseded", "대체됨"),
          detail: tr(locale, "Historical record", "이력 전용"),
          state: "skipped",
          timestamp: null,
        },
      ],
    };
  }

  if (isExpired) {
    return {
      phase: "expired",
      variant: "warn",
      shouldAutoPoll: false,
      startedAt,
      finishedAt,
      elapsedLabel,
      headline: tr(locale, "Plan expired before completion", "완료 전 계획 만료됨"),
      guidance: tr(
        locale,
        "Issue a new upgrade plan from Deploy & Connect if you still want to upgrade this environment.",
        "이 환경을 계속 업그레이드하려면 설치 · 연결 화면에서 새 업데이트 계획을 발급하세요.",
      ),
      steps: [
        {
          id: "issued",
          title: tr(locale, "Plan signed & issued", "계획 서명 · 발급"),
          detail: tr(locale, `Target v${plan.target_release_id}`, `목표 v${plan.target_release_id}`),
          state: "done",
          timestamp: issuedEvent?.recorded_at ?? null,
        },
        {
          id: "agent-started",
          title: tr(locale, "Agent execution", "에이전트 실행"),
          detail: startedReport
            ? tr(locale, "Started", "시작됨")
            : tr(locale, "Did not report before expiry", "만료 전 보고 없음"),
          state: startedReport ? "done" : "failed",
          timestamp: startedReport?.received_at ?? null,
        },
        {
          id: "rollout-verify",
          title: tr(locale, "Workloads & health check", "워크로드 전환 · 헬스 검증"),
          detail: tr(locale, "Timed out", "시간 초과"),
          state: "failed",
          timestamp: null,
        },
        {
          id: "terminal",
          title: tr(locale, "Expired", "만료됨"),
          detail: tr(locale, "Not dispatchable", "실행 불가"),
          state: "failed",
          timestamp: plan.expires_at,
        },
      ],
    };
  }

  if (latestReport?.outcome === "apply-started") {
    return {
      phase: "applying",
      variant: "info",
      shouldAutoPoll: true,
      startedAt,
      finishedAt: null,
      elapsedLabel,
      headline: tr(
        locale,
        `Agent is rolling out v${plan.target_release_id} now`,
        `에이전트가 v${plan.target_release_id} 업데이트를 순차 적용 중입니다`,
      ),
      guidance: tr(
        locale,
        "Workloads update sequentially (Core → Operator → Console) with live health verification — typically 1–3 minutes. If any revision fails readiness, the agent rolls back automatically. This page refreshes automatically every 5 seconds; no action is needed in the Console web app.",
        "에이전트가 Core → Operator → Console 순으로 이미지를 교체하고 헬스 체크를 검증 중입니다(보통 1~3분 소요, 이상 시 자동 롤백). 이 화면은 5초마다 자동으로 갱신되며, 콘솔 웹에서는 따로 작업할 필요가 없습니다.",
      ),
      steps: [
        {
          id: "issued",
          title: tr(locale, "Plan signed & issued", "계획 서명 · 발급"),
          detail: tr(locale, `Target v${plan.target_release_id}`, `목표 v${plan.target_release_id}`),
          state: "done",
          timestamp: issuedEvent?.recorded_at ?? null,
        },
        {
          id: "agent-started",
          title: tr(locale, "Agent verified & started", "에이전트 수신 · 검증"),
          detail: tr(locale, "Apply started report received", "적용 시작 보고 수신"),
          state: "done",
          timestamp: startedReport?.received_at ?? null,
        },
        {
          id: "rollout-verify",
          title: tr(locale, "Workloads & health check", "워크로드 전환 · 헬스 검증"),
          detail: tr(locale, "Updating containers & checking health...", "컨테이너 리비전 전환 · 헬스 확인 중..."),
          state: "active",
          timestamp: null,
        },
        {
          id: "terminal",
          title: tr(locale, "Completion report", "최종 완료 보고"),
          detail: tr(locale, "Waiting for verified report", "검증 완료 보고 대기"),
          state: "pending",
          timestamp: null,
        },
      ],
    };
  }

  return {
    phase: "waiting_agent",
    variant: "info",
    shouldAutoPoll: true,
    startedAt,
    finishedAt: null,
    elapsedLabel,
    headline: tr(
      locale,
      `Waiting for agent to pick up v${plan.target_release_id}`,
      `에이전트가 v${plan.target_release_id} 계획을 수신하길 기다리는 중입니다`,
    ),
    guidance: tr(
      locale,
      "The Installation Agent polls this Hub every ~30 seconds and starts applying automatically once picked up. This page auto-refreshes every 5 seconds; no action is needed in the Console web app.",
      "설치 환경의 에이전트가 약 30초 주기로 이 Hub를 폴링해 계획을 가져간 뒤 자동으로 롤아웃을 시작합니다. 이 화면은 5초마다 자동 갱신되며, 콘솔 웹에서는 별도 작업이 필요 없습니다.",
    ),
    steps: [
      {
        id: "issued",
        title: tr(locale, "Plan signed & issued", "계획 서명 · 발급"),
        detail: tr(locale, `Target v${plan.target_release_id}`, `목표 v${plan.target_release_id}`),
        state: "done",
        timestamp: issuedEvent?.recorded_at ?? null,
      },
      {
        id: "agent-started",
        title: tr(locale, "Agent pickup", "에이전트 수신 대기"),
        detail: tr(locale, "Next poll cycle (~30s)", "다음 폴링 주기(약 30초) 대기 중"),
        state: "active",
        timestamp: null,
      },
      {
        id: "rollout-verify",
        title: tr(locale, "Workloads & health check", "워크로드 전환 · 헬스 검증"),
        detail: tr(locale, "Pending", "대기 중"),
        state: "pending",
        timestamp: null,
      },
      {
        id: "terminal",
        title: tr(locale, "Completion report", "최종 완료 보고"),
        detail: tr(locale, "Pending", "대기 중"),
        state: "pending",
        timestamp: null,
      },
    ],
  };
}
