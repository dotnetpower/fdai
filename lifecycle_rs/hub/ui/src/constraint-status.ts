// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Whether a blocked candidate Release is waiting out something that resolves on its own (a
// closed maintenance window, an active suppression) or was rejected for a reason that won't
// change until someone acts (a recall, a schema or version mismatch, a missing artifact, data
// residency, an override block, a destructive change). These deserve different colors: the first
// is routine and expected, the second usually needs an operator's attention.
//
// This intentionally mirrors `TIMING_REASONS` in `lifecycle/hub/src/fdai_lifecycle_hub/planning.py`.
// Reason codes are a stable, canonical token shared across the Hub and this UI.
import type { CandidateCheck } from "./api";
import type { HubLocale } from "./locale";

/** Reasons that end as soon as a person approves. They are a question, not a fault. */
const APPROVAL_REASON_CODES = new Set([
  "operator_approval_required",
  "minor_or_major_approval_required",
  "edition_upgrade_approval_required",
]);

const TIMING_REASON_CODES = new Set([
  "maintenance_window_unavailable",
  "maintenance_window_invalid",
  "suppression_window_active",
  "suppression_window_invalid",
  "suppression_scope_invalid",
  "outside_maintenance_window",
  "suppression_active",
]);

const CONSTRAINT_REASON_SENTENCES: Readonly<Record<string, string>> = {
  operator_approval_required: "Waits for the approval of a person.",
  minor_or_major_approval_required: "Only patches install automatically. This release waits for the approval of a person.",
  edition_upgrade_approval_required: "The change of the edition waits for the approval of a person.",
  outside_maintenance_window: "Waits for the next maintenance window.",
  suppression_active: "Updates are on hold at the moment.",
  release_recalled: "This release was recalled and cannot be installed.",
  version_range_mismatch: "This release is outside the version range of the installation.",
  region_not_allowed: "The region of the installation is not in the allowed regions.",
  invalid_image_digest: "This release lacks the exact digest of an image.",
  entitlement_required_for_enterprise: "This edition needs a license or the accepted trial first.",
  invalid_edition: "This edition is unknown.",
  invalid_custom_stencil_panels: "The list of screens names a screen that does not exist.",
  maintenance_window_unavailable: "Waiting for the next open maintenance window that fits the declared duration.",
  maintenance_window_invalid: "The declared maintenance window start/end bounds are invalid.",
  suppression_window_active: "Blocked temporarily while an active suppression window is in effect.",
  suppression_window_invalid: "The declared suppression window bounds or origin are invalid.",
  suppression_scope_invalid: "The suppression window scope selector is malformed.",
  release_version_outside_range: "Candidate release version is outside the installation's subscribed version range.",
  artifact_requirements_missing: "Candidate release manifest declares no required image artifacts.",
  artifact_unavailable: "Required signed release image artifacts are not yet available in the local bundle/registry.",
  data_residency_missing: "Candidate release does not declare supported data-residency regions.",
  data_residency_mismatch: "Candidate release regions do not satisfy the installation's data-residency policy.",
  target_release_digest_mismatch: "Candidate release digest does not match the admitted Plan target digest.",
  plan_type_unsupported: "The requested Plan type is not supported by the lifecycle evaluator.",
  plan_context_mismatch: "Plan context fields do not match the candidate evaluation inputs.",
  schema_downgrade_blocked: "Database schema downgrade is blocked by the forward-only migration contract.",
  schema_step_gap: "Candidate release skips a required intermediate schema revision.",
  recalled_release: "Candidate release has been recalled and cannot be planned.",
  recalled_capability: "Candidate release includes a recalled capability.",
  missing_matching_override_block: "Entity override configuration has no block matching this release version.",
};

const CONSTRAINT_REASON_SENTENCES_KO: Readonly<Record<string, string>> = {
  operator_approval_required: "담당자의 승인을 기다립니다.",
  minor_or_major_approval_required: "패치만 자동으로 설치합니다. 이 릴리스는 담당자의 승인을 기다립니다.",
  edition_upgrade_approval_required: "에디션 변경이 담당자의 승인을 기다립니다.",
  outside_maintenance_window: "다음 유지보수 시간을 기다립니다.",
  suppression_active: "지금은 업데이트를 보류한 상태입니다.",
  release_recalled: "회수된 릴리스라서 설치할 수 없습니다.",
  version_range_mismatch: "이 설치 환경이 받는 버전 범위를 벗어난 릴리스입니다.",
  region_not_allowed: "설치 환경의 리전이 허용된 리전에 없습니다.",
  invalid_image_digest: "이 릴리스에는 이미지의 정확한 다이제스트가 없습니다.",
  entitlement_required_for_enterprise: "이 에디션을 쓰려면 라이선스를 등록하거나 체험판 조건을 먼저 수락해야 합니다.",
  invalid_edition: "알 수 없는 에디션입니다.",
  invalid_custom_stencil_panels: "화면 목록에 존재하지 않는 화면이 있습니다.",
  maintenance_window_unavailable: "선언된 유지 시간을 충족하는 다음 유지보수 구간이 열릴 때까지 대기 중입니다.",
  maintenance_window_invalid: "선언된 유지보수 구간의 시작/종료 범위가 올바르지 않습니다.",
  suppression_window_active: "활성 억제 구간이 적용 중이어서 일시적으로 차단되었습니다.",
  suppression_window_invalid: "선언된 억제 구간의 시간 범위 또는 출처가 올바르지 않습니다.",
  suppression_scope_invalid: "억제 구간의 범위 선택자 형식이 올바르지 않습니다.",
  release_version_outside_range: "후보 릴리스 버전이 설치 환경의 구독 버전 범위를 벗어납니다.",
  artifact_requirements_missing: "후보 릴리스 매니페스트에 필수 이미지 아티팩트가 선언되어 있지 않습니다.",
  artifact_unavailable: "필수 서명 릴리스 이미지 아티팩트가 아직 로컬 번들/레지스트리에 준비되지 않았습니다.",
  data_residency_missing: "후보 릴리스에 지원되는 데이터 상주 리전이 선언되어 있지 않습니다.",
  data_residency_mismatch: "후보 릴리스 리전이 설치 환경의 데이터 상주 정책을 충족하지 않습니다.",
  target_release_digest_mismatch: "후보 릴리스 다이제스트가 허용된 계획 대상 다이제스트와 일치하지 않습니다.",
  plan_type_unsupported: "요청된 계획 유형을 수명 주기 평가기에서 지원하지 않습니다.",
  plan_context_mismatch: "계획 컨텍스트 필드가 후보 평가 입력값과 일치하지 않습니다.",
  schema_downgrade_blocked: "데이터베이스 스키마 다운그레이드가 순방향 전용 마이그레이션 계약에 의해 차단되었습니다.",
  schema_step_gap: "후보 릴리스가 필수 중간 스키마 개정 단계를 건너뜁니다.",
  recalled_release: "후보 릴리스가 회수되어 계획을 수립할 수 없습니다.",
  recalled_capability: "후보 릴리스에 회수된 기능이 포함되어 있습니다.",
  missing_matching_override_block: "엔티티 재정의 구성에 이 릴리스 버전과 일치하는 블록이 없습니다.",
};

export function isTimingReason(reasonCode: string): boolean {
  return TIMING_REASON_CODES.has(reasonCode);
}

export function isApprovalReason(reasonCode: string): boolean {
  return APPROVAL_REASON_CODES.has(reasonCode);
}

/** A reason that neither time nor an approval settles. */
export function isHardReason(reasonCode: string): boolean {
  return !isTimingReason(reasonCode) && !isApprovalReason(reasonCode);
}

export function describeConstraintReason(reasonCode: string, locale: HubLocale = "en"): string {
  if (locale === "ko") {
    return (
      CONSTRAINT_REASON_SENTENCES_KO[reasonCode] ??
      `제약 조건 검사에서 ${reasonCode.replaceAll("_", " ")} 항목이 보고되었습니다.`
    );
  }
  return CONSTRAINT_REASON_SENTENCES[reasonCode] ?? `Constraint check reported ${reasonCode.replaceAll("_", " ")}.`;
}

export function constraintVerdict(check: CandidateCheck): "passed" | "approval" | "waiting" | "blocked" {
  if (check.blocks.length === 0) return "passed";
  if (check.blocks.some((block) => isHardReason(block.reason_code))) return "blocked";
  return check.blocks.some((block) => isApprovalReason(block.reason_code)) ? "approval" : "waiting";
}

export function normalizeConstraintOutcome(
  value: unknown,
): "passed" | "waiting" | "blocking" {
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (trimmed === "passed" || trimmed === "waiting" || trimmed === "blocking") {
      return trimmed;
    }
    if (trimmed === "blocked") {
      return "blocking";
    }
    if (isTimingReason(trimmed) || isApprovalReason(trimmed)) {
      return "waiting";
    }
  }
  return "blocking";
}

export function summarizeConstraintOutcomes(
  outcomes: readonly unknown[],
): { blocking: number; warning: number; passed: number; total: number } {
  let blocking = 0;
  let warning = 0;
  let passed = 0;
  for (const outcome of outcomes) {
    const normalized =
      typeof outcome === "string" && outcome.trim() === "warning"
        ? "waiting"
        : normalizeConstraintOutcome(outcome);
    if (normalized === "passed") {
      passed += 1;
    } else if (normalized === "waiting") {
      warning += 1;
    } else {
      blocking += 1;
    }
  }
  return {
    blocking,
    warning,
    passed,
    total: outcomes.length,
  };
}
