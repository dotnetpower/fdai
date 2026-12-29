---
title: 에스컬레이션과 상시 권한(감독형 OODA 루프)
translation_of: escalation-and-standing-authority.md
translation_source_sha: 87a90f45b4a63162e956e8cf0d54a2256e22fb4e
translation_revised: 2026-12-26
---

# 에스컬레이션과 상시 권한(감독형 OODA 루프)

이 문서는 위험한 변경이 사람의 결정을 기다리는데 아무도 응답하지 않을 때 어떻게 해야 하는지 설명합니다. 먼저 단계적으로 더
많은 사람에게 묻고, 드문 경우에는 사람이 미리 준 승인을 씁니다.

> **현재 상태(2026-12-27 확인):** 목표 설계입니다. 지금은 응답이 없는 질문이 그대로 만료되고 아무것도 바뀌지 않습니다. 두 번째
> 그룹에게 묻거나, `rule-catalog/escalation-ladders/`의 파일을 읽거나, 상시 권한을 받아들이는 Rust 코드는 없습니다. 이전의
> Python 모델과 테스트는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/decisioning/escalation-and-standing-authority-ko.md)에 있습니다.

## 지금 일어나는 일

- Var는 사람에게 결정을 묻고 기한을 정합니다. 기본값은 72시간입니다. 설정 `approval_expiry_min`으로 한 시간까지 줄일 수
  있습니다. 그보다 작은 값은 적용되지 않습니다.
- 변경을 요청한 사람은 그 변경을 승인할 수 없습니다. 예외는 재시작 하나뿐입니다. 소유자가 운영 정책에서
  `own_restart_approval`을 켜면 승인자가 본인이 요청한 재시작을 직접 승인할 수 있습니다. 기본값은 꺼짐입니다. 감사 기록에는
  어느 소유자가 언제 켜거나 껐는지, 어떤 승인이 요청한 본인의 승인이었는지 남습니다.
- 기한이 지나면 Var는 결정을 `expired`로 기록합니다. 변경은 실행되지 않습니다. 침묵은 승인으로 보지 않습니다.
- 질문은 Console에 나타나며, 응답도 Console에서만 받습니다
  ([채널과 알림](../interfaces/channels-and-notifications-ko.md)).
- 에이전트에게 도움이 필요하면 Bragi가 설정된 채널로 알림을 보내고 인계로 기록합니다(`object.handoff-escalation`). 채널에 있는
  모든 사람에게 보내는 메시지이며, 담당자를 차례로 부르는 두 번째 단계가 아닙니다.

## 지금의 상시 권한

- 격리 실행기는 상시 권한을 내세운 요청을 모두 `standing_authorization_not_supported` 오류로 거절합니다.
- Core는 예시 허용 범위를 모의로 검사할 수 있습니다(`threat_coverage_gateway.rs`). 그 결과로 시작되는 것은 없습니다.

이 문서의 나머지는 설계입니다.

## 감독 프레임으로서의 OODA

![감독 프레임으로서의 OODA. 주요 단계는 승인이 아직 보류 중인가?, 지금 예보 ETA는? / (lead time 재계산), 무대응 시 영향 범위는?, 긴급도 재계산 / = f(impact, ETA, rung age), 지금 어느 ladder rung이 / 이를 보류해야 하는가?, 상시 권한 / 매치 + envelope 유지 / + 데드라인 경과?, 다음 rung으로 에스컬레이션, 상시 조치 발동 / -> 타입 파이프라인 재진입, 종료성 no-op / (ladder 소진), 감사(Saga)입니다.](../../diagrams/generated/fdai-escalation-and-standing-authority-01.ko.svg)

질문이 기다리는 동안 상황이 나빠질 수 있습니다. 설계에서는 기다리는 질문을 계속 다시 봅니다. 담당자가 아직 응답하지 않는지,
예측한 문제가 가까워졌는지, 영향이 커졌는지 확인합니다. 그런 다음 다음 그룹에게 묻거나 질문을 끝냅니다.

## 에스컬레이션 사다리

사다리는 결정할 수 있는 그룹을 순서대로 적은 목록입니다. 두 번째 채널과는 다릅니다. 두 번째 채널은 메시지를 전달하지 못했을 때
쓰고, 사다리는 전달했는데도 아무도 움직이지 않을 때 씁니다.

- 단계마다 그룹, 응답할 시간, 메시지 종류를 적습니다. 어떤 채널은 알리기만 하며 결정을 받지 않습니다.
- 사다리는 환경, 발견 사항의 종류, 영향의 크기에 따라 달라집니다.
- 모든 단계는 하나의 전체 기한 안에 들어가야 합니다. 기한이 지나면 변경 없이 끝납니다.
- 변경을 요청한 사람은 나중 단계에서도 승인할 수 없습니다.

`rule-catalog/escalation-ladders/`에는 예시 사다리와 스키마가 있습니다. 이 파일을 불러오는 프로그램은 없습니다.

## 시간 감쇠 긴급도

FDAI가 문제를 예측했다면, 문제가 가까워질수록 응답할 시간을 줄일 수 있습니다. 설계는 시간을 늘리지 않고, 사람이 응답할 수
있도록 최소 시간을 두며, 충분히 확실하지 않은 예측은 무시합니다. `urgency.default.yaml`에 예시 값이 있지만 읽는 프로그램은
없습니다.

## 상시 권한(사전 승인 조건부 실행)

서비스 소유자가 "이 조건이 맞고 제때 응답하는 사람이 없으면 이 작은 변경은 실행해도 된다"고 미리 승인할 수 있습니다. 설계의
규칙은 다음과 같습니다.

- 되돌릴 수 있고 되돌리는 방법을 시험한 작업만, 리소스 그룹 이하의 범위에서 허용합니다. 삭제, 구독 전체, 카오스 시험은 절대
  포함하지 않습니다.
- 서로 다른 두 사람이 승인하며, 그중 한 명은 Owner입니다. 요청자와 실행기는 승인자가 될 수 없습니다. 예외는 계획 중인
  [단일 운영자 프로필](operator-governance-profiles-ko.md)뿐입니다.
- 끝나는 날짜가 있고, 정책, 작업 유형, 대상의 정확한 버전에 묶입니다. 그중 하나라도 바뀌면 효력이 끝납니다.
- 모든 사람에게 실제로 묻고 기한이 지난 뒤에만 쓸 수 있습니다.
- 일곱 가지 안전조건이 모두 적용됩니다
  ([자율 작업의 7개 안전조건](../../../.github/instructions/architecture.instructions.md#seven-autonomous-action-safeguards)).
- 위험한 수리보다 용량 추가처럼 시간을 버는 작업이 낫습니다.

아직 풀지 못한 문제가 있습니다. Azure는 자기 트랜잭션 안에서 권한이 아직 유효한지 확인하지 못합니다. Azure가 변경을 받아들이는
바로 그때 사람이 권한을 거둘 수도 있습니다.

## 재결정 경로(우회 없음)

![재결정 경로(우회 없음). 주요 단계는 에스컬레이션 supervisor / (ladder deadline + SA 매치), risk-gate / 재평가, Var / 상시 Approval, Thor / 승인된 HIL 액션 실행, 전달 / remediation-PR / direct-api, 감사(Saga) / reason: standing-authority sa-...id, 종료성 no-op / + A2 alert입니다.](../../diagrams/generated/fdai-escalation-and-standing-authority-02.ko.svg)

상시 권한이 변경을 바로 시작하지는 않습니다. 새 결정으로 Forseti에게 돌아갑니다. Forseti가 여전히 맞는지 확인하고, Var가 승인으로
기록하며, Thor가 실행합니다. 하나라도 맞지 않으면 아무 일도 일어나지 않습니다. 감사 기록에는 그 권한이 남습니다.

## 에이전트 매핑(신규 에이전트 없음)

새 에이전트는 필요하지 않습니다. Heimdall과 Huginn이 다시 살펴보고, Odin이 우선순위를 정하고, Forseti가 판정하고, Var가 묻고,
Thor가 실행하고, Vidar가 되돌릴 수 있으며, Saga가 기록합니다.

## 종단 상태

| 끝 | 조건 | 지금 |
|----|------|------|
| 승인 | 사람이 제때 승인함 | 구현됨 |
| 거절 | 사람이 거절함 | 구현됨 |
| 만료 | 제때 응답이 없음 | 구현됨. 변경 없음 |
| 상시 권한으로 실행 | 응답이 없고, 유효한 권한이 들어맞음 | 구현되지 않음 |

## 롤아웃(shadow 우선)

먼저 어느 그룹에게 언제 물었을지만 기록합니다. 그런 다음 실제로 응답이 없었던 사례와 비교합니다. 상시 권한도 shadow 모드로
시작하고, Owner가 따로 켭니다. 허용 범위를 벗어난 변경은 항상 0건이어야 합니다.

## 미해결 질문

- 그룹은 Microsoft Entra ID에서 가져와야 합니까, 당직 일정에서 가져와야 합니까?
- 응답 시간을 어떤 곡선으로 줄여야 합니까? 먼저 과거 예측으로 시험해 보십시오.

## 다음 단계

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 작업을 분류하는 방법 | [risk-classification-ko.md](risk-classification-ko.md) |
| 예측 | [observability-and-detection-ko.md § 3](../rules-and-detection/observability-and-detection-ko.md#3-예측--예보predictive--forecasting) |
| 메시지 채널 | [channels-and-notifications-ko.md](../interfaces/channels-and-notifications-ko.md) |
| 결정하는 쪽과 실행하는 쪽 | [agent-pantheon-ko.md](../agents/agent-pantheon-ko.md) |

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/decisioning/escalation-and-standing-authority.md) |
