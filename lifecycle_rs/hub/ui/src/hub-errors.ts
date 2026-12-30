// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { HubApiError } from "./api";
import { tr, type HubLocale } from "./locale";

export { HUB_AUTH_REQUIRED_EVENT } from "./api";

export interface HubAuthRequiredDetail {
  status: 401 | 403;
  reasonCode: string;
}

const REASON_MESSAGES: Readonly<Record<string, { en: string; ko: string }>> = {
  unauthenticated: {
    en: "Your operator session is missing or expired. Sign in again.",
    ko: "운영자 세션이 없거나 만료되었습니다. 다시 로그인하세요.",
  },
  forbidden: {
    en: "Your operator identity is not allowed to perform this action.",
    ko: "현재 운영자 신원으로는 이 작업을 수행할 수 없습니다.",
  },
  origin_not_allowed: {
    en: "The request origin is not allowed by the Hub mutation policy.",
    ko: "Hub 변경 정책에서 허용하지 않는 요청 출처입니다.",
  },
  catalog_trust_not_configured: {
    en: "Catalog trust is not configured: register the Release Hub signing public key before updating.",
    ko: "카탈로그 신뢰가 구성되지 않았습니다. 업데이트 전에 Release Hub 서명 공개 키를 등록하세요.",
  },
  live_execute_not_enabled: {
    en: "Live execution from the browser is disabled. Start fdai-hub with FDAI_BOOTSTRAP_EXECUTE=1.",
    ko: "브라우저에서의 실제 실행이 비활성화되어 있습니다. FDAI_BOOTSTRAP_EXECUTE=1로 fdai-hub를 실행하세요.",
  },
  update_already_running: {
    en: "Another update is already running. Wait for it to finish, then retry.",
    ko: "다른 업데이트가 이미 실행 중입니다. 완료될 때까지 기다린 뒤 다시 시도하세요.",
  },
  update_abort_during_migration: {
    en: "The database is being changed, so the update can't be stopped now. Try again when this stage has finished.",
    ko: "데이터베이스를 바꾸는 중이라 지금은 멈출 수 없습니다. 이 단계가 끝난 뒤 다시 시도하세요.",
  },
  azure_resources_unavailable: {
    en: "Azure did not return the resources of this installation.",
    ko: "Azure에서 이 설치의 리소스를 읽지 못했습니다.",
  },
  transient_in_progress: {
    en: "Another operation is in progress. Wait for it to finish, then resume.",
    ko: "다른 작업이 진행 중입니다. 완료될 때까지 기다린 뒤 재개하세요.",
  },
  invalid_update_request: {
    en: "The Hub rejected the update request parameters.",
    ko: "Hub가 업데이트 요청 매개변수를 거부했습니다.",
  },
  invalid_component: {
    en: "One of the selected components is not recognized.",
    ko: "선택한 컴포넌트 중 인식할 수 없는 항목이 있습니다.",
  },
  confirmation_mismatch: {
    en: "The confirmation did not match the target installation.",
    ko: "확인 값이 대상 설치 환경과 일치하지 않습니다.",
  },
  decision_confirmation_invalid: {
    en: "The decision confirmation or reason is invalid.",
    ko: "결정 확인 값 또는 사유가 올바르지 않습니다.",
  },
  confirmation_invalidated: {
    en: "The Plan changed, so this confirmation was invalidated.",
    ko: "계획이 변경되어 이 확인이 무효화되었습니다.",
  },
  confirmation_already_decided: {
    en: "This confirmation was already decided.",
    ko: "이 확인은 이미 결정되었습니다.",
  },
  unknown_installation: {
    en: "The installation is not known to this Hub.",
    ko: "이 Hub에 등록되지 않은 설치 환경입니다.",
  },
  suppression_invalid: {
    en: "The suppression request is invalid.",
    ko: "억제 요청이 올바르지 않습니다.",
  },
  command_invalid: {
    en: "The lifecycle command is invalid.",
    ko: "수명 주기 명령이 올바르지 않습니다.",
  },
  request_timeout: {
    en: "The Hub did not answer in time.",
    ko: "Hub가 제한 시간 내에 응답하지 않았습니다.",
  },
  network_unavailable: {
    en: "The Hub could not be reached.",
    ko: "Hub에 연결할 수 없습니다.",
  },
  insufficient_operator_role: {
    en: "This action requires the Approver role.",
    ko: "이 작업에는 Approver 역할이 필요합니다.",
  },
  break_glass_window_too_long: {
    en: "The break-glass window is longer than the Hub allows (at most 24 hours, or FDAI_LIFECYCLE_HUB_BREAK_GLASS_MAX_HOURS if lower). Shorten the duration.",
    ko: "브레이크글래스 기간이 Hub 허용치(최대 24시간, FDAI_LIFECYCLE_HUB_BREAK_GLASS_MAX_HOURS가 더 낮으면 그 값)보다 깁니다. 기간을 줄이세요.",
  },
  command_window_invalid: {
    en: "The command window is invalid: it must end in the future and after it starts.",
    ko: "명령 기간이 올바르지 않습니다. 종료 시각은 미래이면서 시작 시각보다 뒤여야 합니다.",
  },
  key_rotation_reason_required: {
    en: "Enter a key rotation reason (3-512 characters).",
    ko: "키 교체 사유를 입력하세요 (3~512자).",
  },
  break_glass_reason_required: {
    en: "Break-glass key rotation needs a reason of at least 10 characters.",
    ko: "브레이크글래스 키 교체에는 10자 이상의 사유가 필요합니다.",
  },
  installation_public_key_invalid: {
    en: "The new public key must be a base64-encoded 32-byte Ed25519 key.",
    ko: "새 공개 키는 base64로 인코딩된 32바이트 Ed25519 키여야 합니다.",
  },
  installation_key_id_mismatch: {
    en: "The key id does not match the new public key.",
    ko: "키 ID가 새 공개 키와 일치하지 않습니다.",
  },
  installation_key_unchanged: {
    en: "The new key is the same as the current installation key.",
    ko: "새 키가 현재 설치 키와 같습니다.",
  },
  new_key_signature_invalid: {
    en: "The new-key signature does not verify. Sign the rotation message with the new private key.",
    ko: "새 키 서명이 검증되지 않습니다. 새 개인 키로 교체 메시지에 서명하세요.",
  },
  old_key_signature_required: {
    en: "A valid signature from the current installation key is required (or use break-glass with a reason).",
    ko: "현재 설치 키의 유효한 서명이 필요합니다 (또는 사유와 함께 브레이크글래스를 사용하세요).",
  },
  installation_decommissioned: {
    en: "This installation is decommissioned.",
    ko: "이 설치 환경은 해제(폐기)되었습니다.",
  },
  installation_already_decommissioned: {
    en: "This installation is already decommissioned.",
    ko: "이 설치 환경은 이미 해제(폐기)되었습니다.",
  },
  decommission_reason_required: {
    en: "Enter a decommission reason (3-512 characters).",
    ko: "해제 사유를 입력하세요 (3~512자).",
  },
};

/**
 * Localized message for a failed Approver-gated action: a 403 without a more specific reason code
 * means the operator lacks the Approver role.
 */
const NON_ROLE_FORBIDDEN_CODES: ReadonlySet<string> = new Set([
  "origin_not_allowed",
  "catalog_trust_not_configured",
  "live_execute_not_enabled",
  "new_key_signature_invalid",
  "old_key_signature_required",
]);

export function isApproverRequired(error: unknown): boolean {
  return error instanceof HubApiError && error.status === 403 && !NON_ROLE_FORBIDDEN_CODES.has(error.reasonCode);
}

export function describeApproverActionError(error: unknown, locale: HubLocale): string {
  if (isApproverRequired(error) && error instanceof HubApiError) {
    return `${hubReasonMessage("insufficient_operator_role", locale)} (${error.reasonCode})`;
  }
  return describeHubError(error, locale);
}

/** Localized message for a Hub reason code, or null if the code is unknown. */
export function hubReasonMessage(reasonCode: string, locale: HubLocale): string | null {
  const entry = REASON_MESSAGES[reasonCode];
  return entry ? tr(locale, entry.en, entry.ko) : null;
}

/** Localized, operator-facing description of any API failure (never a raw English stack text). */
export function describeHubError(error: unknown, locale: HubLocale): string {
  if (error instanceof HubApiError) {
    const known = hubReasonMessage(error.reasonCode, locale);
    if (known) return `${known} (${error.reasonCode})`;
    if (error.status === 401) return `${hubReasonMessage("unauthenticated", locale)} (${error.reasonCode})`;
    if (error.status === 403) return `${hubReasonMessage("forbidden", locale)} (${error.reasonCode})`;
    return tr(
      locale,
      `The Hub rejected the request (HTTP ${error.status}, ${error.reasonCode}).`,
      `Hub가 요청을 거부했습니다 (HTTP ${error.status}, ${error.reasonCode}).`,
    );
  }
  if (error instanceof DOMException && (error.name === "TimeoutError" || error.name === "AbortError")) {
    return hubReasonMessage("request_timeout", locale)!;
  }
  if (error instanceof TypeError) return hubReasonMessage("network_unavailable", locale)!;
  return error instanceof Error && error.message
    ? error.message
    : tr(locale, "Unexpected error.", "예기치 않은 오류가 발생했습니다.");
}

export function isAuthFailure(error: unknown): boolean {
  return error instanceof HubApiError && (error.status === 401 || error.status === 403);
}
