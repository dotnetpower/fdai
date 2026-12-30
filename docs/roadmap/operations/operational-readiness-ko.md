---
title: 운영 준비성 리뷰 (dev-to-ops 핸드오프 게이트)
translation_of: operational-readiness.md
translation_source_sha: ece6e1e27a446a1ec40efadce2508d5cb170b4b7
translation_revised: 2026-10-22
---
# 운영 준비 상태 검토 (dev-to-ops 인계 게이트)

개발 팀이 리소스 그룹이나 워크로드를 운영 팀에 넘기기 전에, FDAI는 그곳에 아직 남은 문제를 확인할 수 있습니다. 이 문서는 이
검토를 설명합니다.

> **현재 상태(2026-12-27 확인):** 검토는 있지만 게이트는 없습니다. Forseti가 해당 범위의 열린 발견 사항과 부족한 점을 읽고 결과를
> 사람에게 알립니다. 인계를 막지 않고 수리도 제안하지 않습니다. 점검 목록, 배포 검사, 저장된 보고서, 제안을 갖춘 더 큰 Python
> 버전은 없어졌습니다. 그 설계는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/operations/operational-readiness-ko.md)에 있습니다.

## 별도의 게이트가 필요한 이유

변경 하나하나는 규칙을 지켜도 범위 전체에는 문제가 남을 수 있습니다. 권한이 너무 많은 ID, 백업이 없는 디스크, 빠진 로그가 그런
예입니다. 이 검토는 변경 하나가 아니라 인계하는 시점에 있는 모든 것을 봅니다.

## 루프에서의 위치

```text
태그 lifecycle-stage=handoff 또는 종류가 ownership_transfer인 변경
  -> Huginn이 이벤트를 발행
  -> Forseti가 범위의 열린 발견 사항, 권한, 백업을 읽음
  -> 종류가 handover_review인 판정: clear, needs_review, blocked
  -> Bragi가 결과를 사람에게 알림
```

코드는 `services_rs/core-control-plane/src/agent_runtime/agents/{huginn,forseti,people}.rs`에 있습니다.

## 트리거

- 리소스나 리소스 그룹에 태그 `lifecycle-stage`를 값 `handoff`로 붙입니다. 다음 인벤토리 갱신 뒤에 Huginn이 찾습니다. 태그
  하나는 한 번만 검토를 요청합니다. 다시 요청하려면 태그를 지웠다가 다시 붙입니다.
- 종류가 `ownership_transfer`로 끝나는 변경 이벤트도 같은 검토를 시작합니다.

이벤트에는 범위가 들어 있습니다. 제출한 사람이나 대상 환경은 들어 있지 않습니다. **구현되지 않은 것:** Console의 버튼과 pull
request 레이블입니다.

## 리뷰 차원

| Forseti가 보는 것 | 결과에 주는 영향 |
|-------------------|------------------|
| 범위 안에 있는 심각도 `critical` 또는 `high`의 열린 발견 사항 | 막음 |
| 전체 제어 권한이 있는 워크로드 ID | 막음 |
| 전체 제어 권한이 있는 다른 조직의 그룹 | 막음 |
| 그 밖의 열린 발견 사항 | 검토 필요 |
| 그룹을 거치지 않고 전체 제어 권한을 가진 사람 | 검토 필요 |
| 백업이 없는 디스크 | 검토 필요 |
| 데이터를 바로 지우는 스토리지 계정 | 검토 필요 |
| 권한 내용을 알 수 없는 역할 | 검토 필요 |
| Heimdall이 탐지가 동작한다고 보고하지 않음 | 검토 필요 |

카탈로그의 다른 규칙은 열린 발견 사항을 통해 반영됩니다. **구현되지 않은 것:** 모범 사례 점검 목록, 저장된 훈련 근거, 계획한
배포를 이 검토에 포함해 확인하는 기능입니다.

## ReadinessReport

결과는 판정 이벤트입니다. 열린 발견 사항과 심각한 발견 사항의 수, 탐지 동작 여부, 부족한 점 목록, 이를 설명하는 문장이 들어
있습니다. **구현되지 않은 것:** 발견 사항마다 근거와 수리 방법을 적은 별도 보고서입니다.

### 결정 의미

| 결과 | 의미 |
|------|------|
| `clear` | 열린 발견 사항과 부족한 점이 없고 탐지가 동작함 |
| `needs_review` | 남은 것이 있지만 위 표에서 막는 항목은 없음 |
| `blocked` | 심각한 발견 사항이나 막는 항목이 하나 이상 있음 |

`blocked`는 권장 사항입니다. 그래도 팀이 인계하면 FDAI가 막지는 않습니다.

### Shadow-first

검토는 읽기만 하므로 shadow 모드가 필요하지 않습니다. 실제 게이트를 만들려면 이유 없이 막는 일이 드물다는 것을 먼저 보여야 합니다.

## 액션 bridging

검토 자체는 아무것도 제안하지 않습니다. 검토가 센 열린 발견 사항은 평소의 길을 따릅니다. 각각 판정을 받을 수 있고, 변경에는
사람의 승인이 필요합니다([risk-classification-ko.md](../decisioning/risk-classification-ko.md)).

### 제안 계약

**구현되지 않았습니다.** 설계에서는 검토가 수리도 제안합니다. 수리 방법이 알려진 발견 사항만, 항상 shadow 모드로 제안하며, 인계를
요청한 사람은 승인할 수 없습니다.

## 다음 환경으로 전환

**구현되지 않았습니다.** 설계에서는 프로덕션으로 옮길 때 더 엄격합니다. 단계의 순서는
[다음 환경으로 전환](../decisioning/risk-classification-ko.md#다음-환경으로-전환-핸드오프-대상)에 있습니다. Rust 검토는 모든 환경을 똑같이
다룹니다.

## 모듈 배치

검토는 Forseti의 함수(`review_handover`)이며 별도 서비스가 필요하지 않습니다. PostgreSQL에 있는 발견 사항과 리소스 그래프를
씁니다. 테스트 두 개가 이 기능을 다룹니다.
`a_handover_is_reviewed_with_the_open_findings_of_its_scope`와
`a_handover_tag_asks_once_and_the_review_names_wide_rights_and_missing_backups`입니다.

## 안전 자세

- 검토는 읽기만 합니다. 리소스를 바꿀 방법이 없습니다.
- Heimdall이 탐지가 동작한다고 보고하지 않았으면 결과는 절대 `clear`가 되지 않습니다.
- 판정과 메시지는 이벤트이므로 감사 체인에 남습니다.

## Next 단계

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 에이전트 워크플로로 본 검토 | [운영 준비 상태 인계](../agents/agent-workflows-ko.md#11-operational-준비-상태-인계) |
| 배포 하나를 하기 전의 확인 | [deployment-preflight-ko.md](../deployment/deployment-preflight-ko.md) |
| 리소스 그래프에서 하는 모의 실행 | [assurance-twin-ko.md](assurance-twin-ko.md) |

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/operations/operational-readiness.md) |
