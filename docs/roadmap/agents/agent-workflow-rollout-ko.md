---
title: 에이전트 작업 흐름 Shadow 롤아웃
translation_of: agent-workflow-rollout.md
translation_source_sha: 0b162dbeeea8eddc6036b7c4bb3d52f3cdda644c
translation_revised: 2026-12-26
---
# 에이전트 작업 흐름 shadow 롤아웃

이 문서는 에이전트 사이의 흐름이 shadow에서 실제 변경으로 넘어가는 방법을 설명합니다. 흐름 13개는 모두 shadow로 시작하며,
Owner가 ActionType을 하나씩 켭니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 근거 |
|------|------|------|
| shadow에서 동작하는 흐름 13개 | implemented | 흐름별 테스트는 [에이전트 워크플로우](agent-workflows-ko.md#구현-상태)에 있습니다 |
| Owner의 ActionType 승격 | implemented | [`promotion.rs`](../../../crates/core/fdai-agents/src/promotion.rs), [`controls.rs`](../../../console_rs/src/domains/agents/controls.rs) |
| 측정된 shadow 기간, 표본, 정확도 | not-started | 모은 운영 환경이 없습니다 |
| 그 근거로 하는 승격 | not-started | 실제 변경은 시험 설치에서만 실행했습니다 |

### 남은 작업

- [ ] 운영 환경에서 shadow 기간, 표본, 정확도를 모읍니다.
- [ ] 승격하기 전에 측정값마다 시작값을 기록합니다.
- [ ] `config/workflow-promotion-verdicts.json`을 다시 만듭니다. 아직 제거된 Python 런타임의 테스트를 가리키므로 Rust 에이전트의
  근거가 아닙니다.

## 작업 흐름 순서

흐름마다 따로 켜는 스위치는 없습니다. 모드는 ActionType에 속하므로, 그 ActionType을 쓰는 모든 흐름이 함께 바뀝니다. 되돌리기 쉬운
변경부터 시작하세요.

1. 태그. 되돌릴 수 있는 가장 작은 변경입니다.
2. TLS 버전처럼 리소스 하나의 설정.
3. 크기 변경. 되돌리기 예행 연습을 마친 뒤에 켭니다.
4. 사람이 요청하는 훈련과 장애 조치.

회고 가정 분석은 계산만 하므로 항상 shadow로 남습니다.

## 작업 흐름별 exit 게이트

첫 번째 조건을 만족할 때까지 Core가 승격을 거부합니다. 승격한 뒤에도 마지막 조건을 만족할 때까지 변경이 기다립니다. 나머지는
Owner가 승격하기 전에 확인합니다.

- **근거.** 카탈로그에 적힌 shadow 기간, 표본 수, 정확도에 도달했습니다. 콘솔에서 값을 볼 수 있습니다.
- **테스트.** 그 ActionType을 쓰는 모든 흐름에 이벤트 로그를 거치는 테스트가 있습니다.
- **위반 없음.** 정책을 어겼을 shadow 실행이 없습니다.
- **되돌리기.** 이 설치에서 지난 90일 안에 같은 종류의 변경을 되돌렸고, 나중에 수집한 인벤토리에 이전 값이
  보였습니다([Rollback 계약](agent-pantheon-ko.md#75-rollback-계약과-irreversibility)).

승격해도 사람에게 묻는 단계는 없어지지 않습니다. 모든 실제 변경에는 승인이 필요합니다.

## 의존성 및 anti-scope

- 새 릴리스가 스스로 승격하는 것은 없습니다.
- 테스트 결과는 shadow 기간으로 세지 않습니다.
- Owner는 언제든지 ActionType을 shadow로 되돌릴 수 있습니다. 그러면 승인을 기다리던 실행이 끝납니다.

## 온톨로지 게이트 카탈로그 워크플로우

카탈로그의 워크플로우 두 개(`blast-radius-gated-service-restart`, `change-risk-gated-scale-in`)는 승인을 묻기 전에 토폴로지를
확인합니다. 에이전트의 흐름 13개에는 들어가지 않으며 shadow로 남습니다.
[프로세스 자동화](../decisioning/process-automation-ko.md)를 참조하세요.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 흐름과 참여하는 에이전트 | [에이전트 워크플로우](agent-workflows-ko.md) |
| 만든 것과 남은 것 | [에이전트 판테온 구현 계획](agent-pantheon-implementation-ko.md) |
| 승격의 측정값과 한도 | [목표 및 메트릭](../architecture/goals-and-metrics-ko.md) |
