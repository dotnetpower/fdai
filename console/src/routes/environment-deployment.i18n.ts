// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { getLocale } from "../i18n";

const en = {
  recover: "Open readiness", retrySource: "Reload deployment evidence",
  retrySourceHint: "Reconnects the read-only evidence source. It does not start or retry a deployment.",
  search: "Find an observer target", status: "Proposal status", all: "All statuses",
  count: "Showing {shown} of {total} loaded observer targets",
  noMatches: "No observer targets match these filters.", clear: "Clear filters",
  expired: "Expired evidence", unavailable: "No current evidence", blockers: "Known blockers",
  missing: "Missing evidence", noBlockers: "No blockers reported", noMissing: "No missing evidence reported",
  unknownReason: "Source-reported prerequisite", kubernetesRead: "Kubernetes read access",
  persistentStorage: "Persistent storage evidence", currentExpiry: "Evidence expired at",
  neverObserved: "No current proposal was provided by the source.",
  expiredHint: "This proposal is no longer current. Refresh evidence to request a new observation, not an installation.",
  sourceError: "Observer evidence could not be loaded or validated.",
  lastFetched: "Last successful read completed: {time}",
  notFetched: "No successful observer-evidence read yet",
  versionTab: "Version",
  versionTitle: "Installation version and lifecycle posture",
  versionSubtitle: "Read-only Release, channel, and revision history for this installation.",
  versionUnboundRelease: "Source / local runtime",
  versionManagedByRuntime: "Local / source runtime",
  versionDurableState: "Durable state store",
  versionEphemeralState: "Ephemeral state store",
  versionNextChangeLive: "No Hub-managed upgrade is scheduled on this runtime.",
  versionUnavailable: "Installation version evidence is unavailable.",
  versionSourceError: "Version posture could not be loaded.",
  versionSampleNote: "Sample data only - not operational evidence. No Hub or cluster connection is active.",
  currentReleaseLabel: "Current Release",
  channelLabel: "Channel",
  managedByLabel: "Managed by",
  hubConnectionLabel: "Hub connection",
  versionHistoryTitle: "Version history",
  versionHistoryEmpty: "No version or configuration transitions recorded yet.",
  versionTimeCol: "Time",
  versionChangeCol: "Change",
  versionResultCol: "Result",
  versionResultSucceeded: "Succeeded",
  versionResultRolledBack: "Rolled back",
  versionNextChangeTitle: "Next change",
  versionBoundaryCallout:
    "This Console version tab is read-only. Channel, version range, and maintenance windows change through the customer configuration repository (reviewed Git merge), and suppression is set in the Lifecycle Hub.",
} as const;
const ko: Record<keyof typeof en, string> = {
  recover: "준비 상태 열기", retrySource: "배포 근거 다시 불러오기",
  retrySourceHint: "읽기 전용 근거 원본에 다시 연결합니다. 배포를 시작하거나 다시 시도하지 않습니다.",
  search: "관측 대상 찾기", status: "제안 상태", all: "모든 상태",
  count: "불러온 관측 대상 {total}개 중 {shown}개 표시",
  noMatches: "필터와 일치하는 관측 대상이 없습니다.", clear: "필터 초기화",
  expired: "근거 만료됨", unavailable: "현재 근거 없음", blockers: "확인된 차단 요인",
  missing: "누락된 근거", noBlockers: "보고된 차단 요인 없음", noMissing: "보고된 누락 근거 없음",
  unknownReason: "원본에서 보고한 사전 조건", kubernetesRead: "Kubernetes 읽기 접근 권한",
  persistentStorage: "영구 저장소 근거", currentExpiry: "근거 만료 시각",
  neverObserved: "원본에서 현재 제안을 제공하지 않았습니다.",
  expiredHint: "이 제안은 더 이상 유효하지 않습니다. 근거를 새로 고치면 설치가 아니라 새 관측 결과를 요청합니다.",
  sourceError: "관측 근거를 불러오거나 검증하지 못했습니다.",
  lastFetched: "마지막 조회 성공 시각: {time}",
  notFetched: "아직 관측 근거 조회에 성공하지 못했습니다",
  versionTab: "버전",
  versionTitle: "설치 버전 및 수명 주기 상태",
  versionSubtitle: "이 설치 환경의 읽기 전용 릴리스, 채널 및 개정 이력입니다.",
  versionUnboundRelease: "소스 / 로컬 런타임",
  versionManagedByRuntime: "로컬 / 소스 런타임",
  versionDurableState: "영구 상태 저장소",
  versionEphemeralState: "임시 상태 저장소",
  versionNextChangeLive: "이 런타임에 예약된 Hub 관리 업그레이드가 없습니다.",
  versionUnavailable: "설치 버전 근거를 사용할 수 없습니다.",
  versionSourceError: "버전 상태를 불러오지 못했습니다.",
  versionSampleNote: "샘플 데이터 전용 - 실제 운영 근거가 아닙니다. 활성 Hub 또는 클러스터 연결이 없습니다.",
  currentReleaseLabel: "현재 릴리스",
  channelLabel: "채널",
  managedByLabel: "관리 주체",
  hubConnectionLabel: "Hub 연결 상태",
  versionHistoryTitle: "버전 이력",
  versionHistoryEmpty: "아직 기록된 버전 또는 구성 전환 이력이 없습니다.",
  versionTimeCol: "시각",
  versionChangeCol: "변경 내용",
  versionResultCol: "결과",
  versionResultSucceeded: "성공",
  versionResultRolledBack: "롤백됨",
  versionNextChangeTitle: "다음 변경 예정",
  versionBoundaryCallout:
    "이 콘솔 버전 탭은 읽기 전용입니다. 채널, 버전 범위 및 유지보수 구간은 고객 구성 저장소(검토된 Git 병합)를 통해 변경하며, 억제는 Lifecycle Hub에서 설정합니다.",
};
export function environmentUxText(key: keyof typeof en, values: Readonly<Record<string, string | number>> = {}): string {
  return ((getLocale() === "ko" ? ko[key] : undefined) || en[key])
    .replace(/\{(\w+)\}/g, (token, name: string) => String(values[name] ?? token));
}
export function observerReasonLabel(code: string): string {
  return environmentUxText(code === "kubernetes_read" ? "kubernetesRead"
    : code === "persistent_storage" ? "persistentStorage" : "unknownReason");
}
