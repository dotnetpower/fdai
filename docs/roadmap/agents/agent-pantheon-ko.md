---
title: FDAI 에이전트
translation_of: agent-pantheon.md
translation_source_sha: e6932579ff5511fa28c14dd63d09b7f69e369523
translation_revised: 2027-01-01
---
# FDAI 에이전트


FDAI에는 고정된 15개 에이전트 팀이 있습니다. 관측하고, 판정하고, 묻고, 바꾸고, 확인하고, 복원하고, 기록하고, 배우며, 이벤트로
함께 일합니다. 이 문서는 각 에이전트가 하는 일, 하면 안 되는 일, 이벤트의 흐름을 설명합니다. 팀은 업스트림에서 정하며, 포크는
에이전트를 추가하거나 이름을 바꾸지 않습니다.

> **범위:** 이 문서는 특정 고객에 종속되지 않습니다. 고객별 설정은 포크에서 관리합니다([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
>
> **구현 초점:** Azure만 구현합니다. 에이전트는 [에이전트 실행 방식](#에이전트-실행-방식)에 설명한 대로 PostgreSQL을 통해 이벤트를 주고받습니다([FDAI 핵심 원칙](../../../.github/copilot-instructions.md#fdai-core-principles-must)).

## 에이전트 실행 방식

15개 에이전트는 Core 서비스 안에서 실행됩니다. 서비스와 함께 시작하며, 사람의 요청이나 서비스 밖의 일정
없이 이벤트에 따라 움직입니다.

- **먼저 저장합니다.** 에이전트는 자신의 상태와 같은 트랜잭션에서 FDAI 데이터베이스의 `agent_event`에
  행을 추가해 이벤트를 발행합니다. 구독하는 에이전트마다 `agent_event_delivery` 행이 하나씩 생깁니다.
- **프로세스 안에서 전달합니다.** Core가 구독자를 직접 깨웁니다. 에이전트는 Event Hubs 같은 메시지
  브로커를 쓰지 않습니다. Event Grid 이벤트나 Azure Monitor 경고처럼 밖에서 오는 신호만 외부 서비스를
  거치며, Huginn이 받습니다.
- **일을 마친 뒤 완료합니다.** 전달은 처리기가 커밋해야 끝납니다. 중단되면 다른 복제본이 이어받습니다.
  실패한 전달은 약 30분 동안 간격을 늘려 다시 시도한 뒤 따로 보관하며, 운영자가 다시 보낼 수 있습니다.
  8번 실패하면 Heimdall이 그 에이전트의 상태를 저하로 알립니다.
- **순서를 지킵니다.** 한 리소스의 이벤트는 한 에이전트에 순서대로 도착합니다. 다른 리소스는 기다리지
  않습니다.
- **발행자는 하나입니다.** 에이전트가 소유하지 않은 토픽의 이벤트는 Core가 저장하지 않습니다.
- **shadow로 시작합니다.** 모든 작업 유형은 Azure를 바꾸지 않는 shadow로 시작합니다. 승인된 shadow
  실행은 `recorded`로 끝납니다. 실제 변경은 소유자가 작업 유형별로 켭니다. Core는 카탈로그가 정한 shadow 기간,
  표본 수, 정확도를 채운 작업 유형만 받아들입니다.

레지스트리는 [`fdai-agents`](../../../crates/core/fdai-agents/src/spec.rs)의 `SPECS`이고, 런타임은
[`agent_runtime`](../../../services_rs/core-control-plane/src/agent_runtime/mod.rs)입니다. 테스트는 실제
PostgreSQL에서 에이전트를 실행합니다. 처음부터 끝까지 동작하는 범위는
[에이전트 워크플로우](agent-workflows-ko.md#구현-상태)에 있습니다.

## 1. 설계 원칙

15개 에이전트는 이름과 책임이 분명한 FDAI 제어 루프입니다.
[architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)의 안전 규칙 안에서 동작하며,
규칙을 우회하지 않습니다.

- **규칙이 먼저입니다.** 규칙과 측정값이 결정합니다. 모델은 규칙이 없는 사례에만 도움을 주고, 그 답은 항상 사람에게
  갑니다(§8).
- **사실은 뒷받침하고, 결정은 에이전트가 합니다.** 운영 온톨로지는 리소스, 관계, 근거를 설명합니다. 판정, 승인, 실행은
  하지 않습니다.
- **측정으로 루프를 닫습니다.** Azure가 호출을 받아들였다고 끝난 것이 아닙니다. Heimdall이 새 값을 다시 읽어야 변경이
  끝납니다.
- **토픽마다 발행자는 하나입니다.** 객체 타입 하나를 에이전트 하나만 발행합니다. 구독은 누구나 할 수 있습니다(§6.1).
- **판정하는 에이전트는 실행하지 않습니다.** Forseti가 판정하고, Var가 승인을 모으고, Thor가 변경을 시작하고, Vidar가
  복원하고, Saga가 기록합니다. 서로의 일을 대신하지 않습니다.
- **근거가 없으면 사람에게 갑니다.** 판정할 수 없는 에이전트는 그렇다고 말합니다. 추측하거나 이벤트를 버리지 않습니다.
- **구성은 고정입니다.** 포크는 §10의 한도를 정합니다. 에이전트를 추가하거나 없애거나 이름을 바꾸지 않습니다.

## 2. 조직도

Thor(운영)와 Forseti(판단)가 Odin에게 보고합니다. 거버넌스 에이전트 4개는 독립적으로 Odin에게 보고합니다. 도메인 전문가와
관측 에이전트는 Forseti에 속하므로, 근거가 실행이 아니라 판단으로 갑니다.

![2. 조직도. 주요 단계는 Odin / (Master Planner), Thor / (Responder), Forseti / (Judge), Mimir / (Rule Steward), Muninn / (Memory), Saga / (Auditor), Norns / (Learner), Vidar / (Recovery), Bragi / (Narrator), Var / (Approver), Huginn / (Event Collector), Heimdall / (Observer)입니다.](../../diagrams/generated/fdai-roadmap-agents-agent-pantheon-01.ko.svg)

## 3. 런타임 관계도

화살표는 토픽의 이벤트입니다. 에이전트는 다른 에이전트를 직접 호출하지 않습니다.

![3. 런타임 관계도. 주요 단계는 Huginn, Heimdall, Forseti, Mimir, Muninn, Njord, Freyr, Loki, Thor, Vidar, Var, Saga입니다.](../../diagrams/generated/fdai-roadmap-agents-agent-pantheon-02.ko.svg)

발견 사항이나 신호는 에이전트를 다음 순서로 지나갑니다.

1. **봅니다.** Huginn이 밖에서 온 신호를 저장하고, 정책 점검이 발견 사항을 저장합니다. Heimdall, Njord, Freyr가 평소와 다른
   동작, 비용, 용량을 찾습니다.
2. **판정합니다.** Forseti가 규칙, 학습된 변경, 근거와 비교해 판정 하나를 발행합니다. `auto`, `hil`, `deny`, `abstain` 중
   하나입니다. 한 리소스에 반대되는 제안이 둘이면 Odin에게 갑니다.
3. **묻습니다.** 사람이 결정해야 하면 Var가 묻습니다.
4. **준비합니다.** 변경하기 전에 Vidar가 리소스를 복원할 방법을 기록합니다.
5. **바꿉니다.** 실제 변경 전에 Thor가 안전장치를 확인하고 격리 실행기에 모의 실행을 요청합니다. 그다음에 Var가 결과를 보여 주며
   사람에게 묻습니다. Thor는 변경 직전에 모의 실행을 한 번 더 합니다. shadow에서는 모의 실행만 합니다.
   Azure는 요청을 받아들인 뒤에 포기하기도 합니다. 그러면 실행기는 이유를 남기고 1분마다 요청을 다시 보냅니다. 조치의 시간
   제한이 지나면 실행은 그 이유와 함께 실패로 끝납니다.
6. **확인합니다.** Heimdall이 리소스를 다시 읽습니다. 효과가 없거나 리소스가 나빠지면 Vidar가 복원합니다.
7. **기억합니다.** Saga가 모든 이벤트를 기록하고, Muninn이 사례를 닫습니다.
8. **배웁니다.** Norns가 닫힌 사례에서 패턴을 찾고, Mimir가 확인하고, 사람이 활성화합니다. 다음 판정부터 반영됩니다.

### 3.1 다목적 중재 (multi-objective 중재)

24시간 안에 한 리소스에 반대되는 제안이 둘 나올 수 있습니다. 예를 들면 인스턴스를 늘리자는 제안과 크기를 줄이자는
제안입니다. 이때 Forseti가 Odin에게 묻습니다.

- 목표의 순서는 보안, 신뢰성, 용량, 비용으로 정해져 있습니다. 더 중요한 목표가 이깁니다.
- 목표가 같으면 사람이 결정합니다. 이긴 쪽의 심각도가 다른 쪽보다 두 단계 이상 낮아도 사람이 결정합니다.
- 진 제안은 철회하고, Saga가 이유를 기록합니다.
- 사람이 반대되는 두 변경 중 하나를 승인하면 다른 질문은 철회됩니다.

Odin에는 조정할 가중치가 없습니다. 정해진 순서는 설명하기 쉽고, 사람은 언제든 다르게 결정할 수 있습니다.

### 3.2 발견 루프 학습기 (Norns)

Norns는 닫힌 사례, 결과가 확인된 예측, 사람의 답에서만 배웁니다. 제안만 하고 규칙을 바꾸지 않습니다.

| 제안 | 필요한 근거 | 사람이 활성화한 뒤의 효과 |
|------|-------------|---------------------------|
| `require_approval` | 실패 2건 이상, 사례의 20%가 실패 | 매번 사람이 결정합니다 |
| `stop_proposing` | 거절 5건 이상, 답의 80%가 거절 | 더는 제안하지 않습니다 |
| `allow_auto` | 사람이 결정한 사례 20건 이상, 실패와 거절 없음 | shadow에서 사람에게 묻지 않습니다 |
| `new_rule` | 아무도 풀지 못한 같은 종류의 신호 5건 | Mimir가 Owner에게 줄 규칙 초안을 만듭니다 |

- **`allow_auto`의 범위는 좁습니다.** shadow에서만 사람에게 묻지 않습니다. 실제 변경에는 언제나 사람이 필요합니다. 한 번이라도
  실패하면 허용을 철회합니다.
- **한도.** Mimir는 심각도가 critical이나 high인 규칙을 느슨하게 만드는 제안을 거부합니다.
- **예측.** 같은 종류의 예측 5건의 결과가 확인되고 그중 2건 이상, 20% 이상이 틀렸으면 Norns가 그 종류에
  `require_approval`을 제안합니다. 예측이 이 방법으로 더 많은 자유를 얻는 일은 없습니다. FDAI가 같은 리소스를 변경한 뒤 한도에
  이르지 않은 예측은 세지 않습니다. 변경 덕분일 수 있기 때문입니다. 5건보다 적으면 아무것도 제안하지 않고, 주간 검토가 아직
  너무 적다고 알립니다.
- **거절된 뒤.** Norns는 근거가 두 배로 쌓일 때까지 기다립니다.
- **되돌리는 방법.** Owner는 콘솔에서 학습된 규칙을 언제든 끌 수 있고, 그러면 Forseti가 열린 발견 사항을 다시 판정합니다.

## 4. 에이전트 카탈로그

> **머신 판독용 원본**: [`crates/core/fdai-agents/src/spec.rs`](../../../crates/core/fdai-agents/src/spec.rs)의
> `SPECS`입니다. [`documents.rs`](../../../crates/core/fdai-agents/tests/documents.rs) 테스트가 두 언어 문서의 이름, 계층,
> 소유 객체 타입, 토픽을 `SPECS`와 비교합니다.

계층: `1` = 도메인 전문가, `2` = 파이프라인(관측, 판정, 운영, 인터페이스), `3` = 거버넌스.

| 이름 | 역할 | 계층 | 소유 객체 타입 | 주요 책임 | 이벤트 경로에서 모델 사용 |
|------|------|------|----------------|-----------|---------------------------|
| Odin | 마스터 플래너 | 3 | ArbitrationDecision, PortfolioReview | 반대되는 제안을 결정하고 한 주를 검토합니다 | no |
| Thor | 응답자 | 2 | ActionRun | 변경을 시작하는 유일한 에이전트입니다 | no |
| Forseti | 판정자 | 2 | Verdict, SecurityEvent, ArbitrationRequest, ProspectiveLineage | 발견 사항과 신호를 판정하며 실행하지 않습니다 | no |
| Huginn | 이벤트 수집기 | 2 | Event, Change | 신호, 측정값, 비용, 예약 시각을 받습니다 | no |
| Heimdall | 관찰자 | 2 | Anomaly, Drift, Forecast, ForecastOutcome, RetrievalValidation, EvidenceConflict, RecoveryEffectObservation, AgentHealth | 평소와 다른 동작을 찾고, 변경의 효과를 확인하고, 에이전트를 지켜봅니다 | no |
| Vidar | 복구 | 2 | Rollback | 되돌리기를 준비하고 요청합니다 | no |
| Var | 승인 담당 | 2 | Approval | 사람에게 묻고, 답할 수 있는 사람을 제한합니다 | no |
| Bragi | 내레이터 | 2 | Conversation, Turn, HandoffEscalation, PostTurnReview | 사람이 알아야 할 것을 알립니다 | no |
| Saga | 감사 | 3 | AuditEntry, Issue | 감사 체인을 쓰고 이슈를 엽니다 | no |
| Mimir | 규칙 담당 | 3 | Rule, Policy, PolicyActivationRequest, RuleGenerationBuildRequest, RuleGenerationBuildResult | 제안된 규칙을 확인하고 활성화를 요청합니다 | no |
| Muninn | 기억 | 3 | StateSnapshot, ContextIndex | 사례를 닫고 오래된 데이터를 지웁니다 | no |
| Norns | 학습 | 3 | RuleCandidate, Pattern | 사례에서 패턴을 찾고 변경을 제안합니다 | no |
| Njord | 비용 | 1 | CostAnomaly | 이상 비용을 찾고, 변경 가격을 계산하고, 예산을 확인합니다 | no |
| Freyr | 용량 | 1 | CapacityForecast, CapacityGraduationRecommendation | 리소스가 가득 차는 때를 예측하고 쓰지 않는 리소스를 찾습니다 | no |
| Loki | 카오스 | 1 | ChaosExperiment, ResilienceScore | 복원력 점수를 매기고 훈련을 제안합니다 | no |

### 4.1 Per-agent 작업 인벤토리

각 에이전트가 이벤트를 받았을 때 하는 일과, 시간이 지나면 스스로 하는 일입니다.

#### Odin

- **이벤트를 받으면.** 중재 요청을 결정합니다. 상태가 나쁜 에이전트를 기억합니다.
- **스스로.** 일주일에 한 번 `object.portfolio-review`를 발행합니다. 목표별 판정, 변경, 복원에 걸린 시간의 중앙값, 사람이 답할
  때까지 걸린 시간의 중앙값, 예측, 사람이 결정할 충돌, 가장 약한 리소스 3개, 90일 넘게 제안하지 않은 규칙, 상태가 나쁜
  에이전트를 담습니다.

#### Thor

- **이벤트를 받으면.** 판정이나 승인을 `ActionRun` 하나로 바꾸고 끝까지 따라갑니다(§7.2).
- **스스로.** 잠금, 실행기, 긴급 정지 해제를 기다리던 실행을 이어갑니다.

#### Forseti

- **이벤트를 받으면.** 신호, 예측, 비용 급증, 훈련을 판정합니다. 규칙, 준비 상태, 다툼이 있는 근거를 기억합니다.
- **스스로.** 주기마다 새 발견 사항을 최대 50건 판정합니다. 다섯 번 실패한 발견 사항은 사람에게 보냅니다. 하루에 한 번 자기
  판정을 시험합니다.
- **이미 아는 사실.** 판정하기 전에 문제에 두 가지 사실을 붙입니다. 평소와 다른 메트릭이나 예측에는 텔레메트리 비교가 지난 하루
  안에 찾은 원인을 최대 세 개 붙입니다. 발견 사항에는 FDAI가 같은 리소스에서 같은 규칙을 이미 고친 변경을 붙입니다. 무언가가 이전
  설정을 되돌려 놓았다는 뜻이기 때문입니다. 에이전트는 원인을 두고 토론하고, 사람은 승인 질문에서 둘 다 읽습니다. 둘 다 판정을
  바꾸지 않습니다. 원인은 시간 순서에서 나온 단서일 뿐 증거가 아닙니다.
- **추가 검토.** 다른 팀이 범위를 넘겨받기 전에 검토합니다.

#### Huginn

- **신호를 받으면.** 저장한 뒤에 받았다고 답합니다. 모든 신호는 `object.change`가 됩니다. 증상, 보안 신호, 인계는 `object.event`도
  됩니다.
- **중복 제거.** 같은 보낸 쪽의 같은 ID는 무시합니다. ID가 없으면 30초 안의 같은 증상을 하나로 셉니다.
- **스스로.** 끝난 시간의 메트릭, 비용의 가장 최근 하루, 인계 태그, Python 작업의 예약 시각을 발행합니다. 원시 메트릭도 읽으므로
  시간별 집계 작업이 멈춰도 계속됩니다.

#### Heimdall

- **이벤트를 받으면.** 증상, 평소와 다른 측정값, 한 시간 안의 많은 변경, 반복된 보안 이벤트를 보고합니다.
- **변경 뒤에.** 새 값이 보일 때까지 최대 45분 동안 리소스를 읽습니다. 리소스에 영향을 줄 수 있는 변경 뒤에는 10분 동안
  지켜보고, 메트릭으로 상태를 알 수 있는지도 보고합니다.
- **되돌린 뒤에.** 나중에 수집한 인벤토리에 이전 값이 다시 보이는지 보고합니다. 이런 종류의 되돌리기가 된다는 근거입니다.
- **스스로.** 에이전트, 리소스 점검, 각 리소스를 변경해도 될 만큼 볼 수 있는지 확인합니다. 자기 예측이 맞았는지, 틀렸는지, FDAI의 변경으로
  예방됐는지도 확인합니다.
  15분마다 요청 오류와 가용성을 Owner가 정한 목표와 비교하고, 허용한 오류를 너무 빨리 쓰거나 다 쓴 서비스를 보고합니다.
  Owner가 허용한 시간보다 오래된 백업도 보고합니다.

#### Vidar

- **변경 전에.** 되돌릴 때 복원할 값을 기록합니다. 복원할 방법이 없으면 사람이 결정해야 합니다.
- **변경 뒤에.** 효과가 없거나, 리소스가 나빠지거나, 훈련이 끝나면 되돌리기를 요청합니다.

#### Var

- **이벤트를 받으면.** 심각한 질문부터 한 번에 최대 20개를 사람에게 묻습니다. 심각한 질문과 지금 일어나는 문제는 목록이 가득 차도
  들어갑니다(§7.2). 사고 화면에서 올린 요청은 실행기가 그 리소스에 할 수 있는 작업이고 매개변수가 맞을 때만 받습니다.
- **답하는 규칙.** 변경을 요청한 사람은 승인할 수 없고, 같은 사람은 한 번만 셉니다. 한 명이 거절하면 질문이 끝납니다.
- **스스로.** 아무도 답하지 않은 질문을 끝냅니다(§7.2).

#### Bragi

- **이벤트를 받으면.** 풀지 못한 심각한 신호, 새로운 심각한 발견 사항, 상태가 나쁜 에이전트, 이슈, 새로 학습된 규칙, 주간 검토를
  알립니다. 반복은 횟수가 있는 메시지 하나로 합칩니다.
- **스스로.** 콘솔 대화가 있었다는 사실만 보고하고, 사람이 쓴 내용은 복사하지 않습니다.

#### Saga

- **이벤트를 받으면.** 모든 이벤트를 감사 체인에 더합니다. 각 항목에는 앞 항목의 해시가 들어 있습니다. 시간별 측정값은 감사하지
  않습니다.
- **이슈.** 되돌리기 실패, 실패했거나 효과를 확인하지 못한 실행, 되돌린 변경, 만료된 승인이 있으면 FDAI 안에 이슈를 엽니다.
  사람은 알림 채널에서 이슈를 봅니다.
- **스스로.** 체인을 조금씩 다시 확인합니다. 바뀐 항목은 critical 이슈가 됩니다. 확인할 때마다 첫 항목과 마지막 항목, 그리고
  비교하는 항목보다 앞에 있는 항목의 수도 기억합니다. 그래서 양쪽 끝에서 지워진 항목도 이슈가 한 번 됩니다. 첫 확인은
  시작점을 기억하기만 합니다. 데이터베이스에서 에이전트의 기억까지 바꿀 수 있는 사람은 삭제를 숨길 수 있습니다.

#### Mimir

- **이벤트를 받으면.** 제안의 근거를 확인하고, 이전 판정을 다시 판단해 보고, 사람에게 활성화를 요청합니다. 아무도 풀지 못한
  신호에는 규칙 초안을 만듭니다.
- **철회.** 학습된 허용은 실행이 처음 실패하면 끕니다. 조치의 실제 변경이 잘못된 것을 처음 확인하면 그 조치를 관찰 전용으로
  되돌립니다. 이 되돌림은 소유자의 결정보다 먼저이며, 소유자가 다시 켤 수 있습니다.

#### Muninn

- **이벤트를 받으면.** 마지막 감사 항목이 기록되면 사례를 닫고 Norns와 Forseti에게 발행합니다. 사례는 400일 동안 보관하고, 그로부터 30일 뒤에 지웁니다.
- **스스로.** 한 시간마다 상태 스냅샷을 발행합니다. 이벤트는 30일, 감사 로그와 온톨로지에 원본이 있는 이벤트는 7일,
  측정값은 2일이 지나면 지우며, 모든 구독자가 처리한 뒤에만
  지웁니다.

#### Norns

- **이벤트를 받으면.** 규칙과 작업마다 결과와 답을 세고, 근거가 충분하면 변경을 제안합니다(§3.2). 결과가 확인된 예측과
  대화에서 반복되는 문제도 셉니다.

#### Njord

- **이벤트를 받으면.** 이전 기록과 크게 다르고 범위 전체에서도 의미가 있는 일별 비용을 보고합니다. 크기나 개수를 바꾸는 제안에는
  월 가격을 더합니다.
- **스스로.** 6시간마다 이번 달 비용을 Owner의 예산과 비교합니다. Azure의 공개 정가를 사용하고, 가격은 7일 동안 보관합니다.

#### Freyr

- **이벤트를 받으면.** 값이 72시간 안에 90%에 도달하면 알립니다. 이틀 동안 쓰지 않은 리소스가 있는데 그 범위의 비용이 늘었다면
  더 작은 크기를 제안합니다.

#### Loki

- **이벤트를 받으면.** 실행과 인시던트로 리소스의 복원력을 0에서 100까지 점수로 매깁니다.
- **스스로.** 일주일에 훈련 하나, 한 달에 실제 되돌리기 하나를 제안합니다. 되돌리기의 근거를 기다리는 변경이 있으면 그 시험도
  제안합니다. 모두 사람이 결정하며, 실제로 실행하는 것은 `fdai-drill: allowed` 태그가 있는 리소스뿐입니다.

### 4.2 Per-agent KPI (성공과 성능 저하 신호)

지금 측정하는 값은 다음과 같습니다.

| 측정하는 것 | 출처 | 사용하는 곳 |
|-------------|------|-------------|
| 에이전트별 지연과 재시도. 지난 72시간과 비교 | 이벤트 로그의 전달 행 | Heimdall이 느려진 에이전트를 보고 |
| 규칙과 ActionType별로 사람이 동의한 판정의 비율 | 닫힌 사례 | 실제 적용 조건, Forseti의 보정 |
| 맞은 예측과 틀린 예측 | Heimdall이 확인한 예측 | Norns, 주간 검토 |
| 복원까지, 그리고 사람이 답할 때까지 걸린 시간의 중앙값 | 실행과 승인 | 주간 검토 |
| 다시 판단하면 달라지는 판정 | Forseti의 매일 자체 시험 | Norns, Mimir, 사람 |

#### 시스템 전체 KPI

에이전트별 목표는 아직 없습니다. 운영 환경의 기준선이 필요한데, 이를 만든 환경이 없습니다. 시스템 전체의 목표는
[목표와 지표](../architecture/goals-and-metrics-ko.md)에 있습니다.

### 4.3 Per-agent 성능 저하 정책

2분 동안 보이지 않으면 *멈춤*, 이벤트 하나가 여덟 번 실패하면 *저하*, 지연이나 재시도가 이전보다 크게 늘면 *평소보다
느림*입니다.

| 에이전트 | 동작하지 않는 동안 생기는 일 |
|----------|------------------------------|
| Thor, Forseti, Heimdall, Vidar, Saga | 새 변경을 시작하지 않습니다. 기다리는 실행은 `agent_not_healthy`를 표시하고 회복하면 이어집니다. |
| Var | 질문이 열린 채로 남고, 답이 없으면 아무것도 실행하지 않습니다. |
| Huginn | 보낸 쪽이 신호를 다시 보냅니다. 측정값과 비용은 나중에 읽습니다. |
| Bragi | 메시지가 이벤트 로그에서 기다렸다가 나중에 나갑니다. |
| Odin | 반대되는 제안이 기다립니다. |
| Muninn, Norns, Mimir | 학습이 기다립니다. 판정은 지금 활성인 규칙을 씁니다. |
| Njord, Freyr, Loki | 경고와 훈련이 늦어집니다. 승인 요청에 가격이 없습니다. |

공통 규칙:

- 멈춘 에이전트의 이벤트는 로그에 남으므로 아무것도 잃지 않습니다.
- Thor, Vidar, Saga는 한 리소스의 이벤트가 실패하면 운영자가 다시 보낼 때까지 그 리소스에서 멈춥니다. 그러지 않으면 다음
  단계가 알 수 없는 상태 위에서 진행됩니다.
- 문제는 사람에게 한 번 알립니다. 회복은 기록하고 콘솔에 표시하며 메시지는 보내지 않습니다.

### 4.4 작업 계층 분류 (per-task LLM 정책)

| 계층 | 사용하는 것 | 이어질 수 있는 결과 |
|------|-------------|---------------------|
| T0 | 규칙, 임계값, 표 | ActionType이 허용하는 모든 경로 |
| T1 | 같은 리소스 유형에서 잘 끝난 비슷한 사례 2건 이상, 실패한 사례 없음 | 사람에게 묻는 것까지 |
| T2 | 에이전트 토론의 결론(§8) | 사람이 결정하는 shadow 실행. 실제 변경은 하지 않습니다 |

Forseti는 신호에만 이 순서로 시도합니다. 발견 사항은 항상 규칙에서 나오므로 T0입니다.

## 5. 온톨로지 통합

`Agent`는 운영 온톨로지의 객체 타입이므로 조직도와 소유권을 다른 타입과 함께 조회할 수 있습니다. 스키마는
[`Agent.yaml`](../../../rule-catalog/vocabulary/object-types/Agent.yaml)에 있습니다.

레지스트리가 두 개이며 서로 다른 질문에 답합니다.

- **이벤트 소유권.** `SPECS`의 `owns`는 `object.<type>`을 어느 에이전트가 발행하는지 정합니다.
- **그래프 소유권.** 객체 타입의 `lifecycle` 블록은 그래프에서 인스턴스를 만들고 닫을 수 있는 에이전트 하나를 정합니다.

타입은 한쪽이나 양쪽에 있을 수도 있고, 어디에도 없을 수 있습니다. 현재 목록은
[운영 온톨로지 - 에이전트 소유권](../architecture/operating-ontology-ko.md#에이전트-소유권)에 있습니다.

## 6. 통신 계약

에이전트는 이벤트로 함께 일합니다(§6.1). 사람은 콘솔에서 FDAI와 대화합니다(§6.2). 대화가 스스로 승인이나 변경이 되는 일은
없습니다(§7.7).

### 6.1 타입이 지정된 포트

이벤트에는 토픽, 페이로드, 상관관계 ID, 멱등성 키가 있습니다. 키가 같은 두 번째 이벤트는 무시합니다. 이벤트에 리소스를 적으면
그 리소스의 이벤트는 순서를 지킵니다.

에이전트가 소유하지 않은 토픽의 이벤트는 코드가 거부합니다. 첫 원인에서 40단계를 넘어선 이벤트도 거부하므로, 에이전트 사이의
순환은 끝납니다.

| 토픽 | 발행자 | 구독자 |
|-------|-----------|-------------|
| object.arbitration-decision | Odin | Forseti, Saga |
| object.portfolio-review | Odin | Bragi, Saga |
| object.action-run | Thor | Heimdall, Vidar, Var, Saga, Mimir, Loki |
| object.verdict | Forseti | Odin, Thor, Bragi, Saga |
| object.security-event | Forseti | Heimdall, Saga |
| object.arbitration-request | Forseti | Odin, Saga |
| object.prospective-lineage | Forseti | Saga |
| object.event | Huginn | Forseti, Heimdall, Saga, Njord, Freyr, Loki |
| object.change | Huginn | Forseti, Heimdall |
| object.anomaly | Heimdall | Forseti, Saga |
| object.drift | Heimdall | Forseti, Saga |
| object.forecast | Heimdall | Forseti, Saga |
| object.forecast-outcome | Heimdall | Saga, Norns |
| object.retrieval-validation | Heimdall | Saga, Mimir |
| object.evidence-conflict | Heimdall | Forseti, Saga |
| object.recovery-effect-observation | Heimdall | Thor, Saga |
| object.agent-health | Heimdall | Odin, Bragi, Saga |
| object.rollback | Vidar | Thor, Forseti, Saga |
| object.approval | Var | Thor, Saga, Mimir, Norns |
| object.conversation | Bragi | Muninn |
| object.turn | Bragi | Muninn |
| object.handoff-escalation | Bragi | Saga |
| object.post-turn-review | Bragi | Norns |
| object.audit-entry | Saga | Muninn, Norns |
| object.issue | Saga | Bragi, Saga, Mimir |
| object.rule | Mimir | Forseti, Bragi, Saga |
| object.policy | Mimir | Saga |
| object.policy-activation-request | Mimir | Var, Saga |
| object.rule-generation-build-request | Mimir | Mimir |
| object.rule-generation-build-result | Mimir | Heimdall |
| object.state-snapshot | Muninn | Saga |
| object.context-index | Muninn | Forseti, Saga, Norns |
| object.rule-candidate | Norns | Saga, Mimir |
| object.pattern | Norns | Saga |
| object.cost-anomaly | Njord | Forseti, Saga, Freyr |
| object.capacity-forecast | Freyr | Forseti, Saga |
| object.capacity-graduation-recommendation | Freyr | Forseti, Saga |
| object.chaos-experiment | Loki | Forseti, Saga |
| object.resilience-score | Loki | Forseti, Saga |

`object.event`에는 `signal.symptom`, `signal.security`, `signal.handover`, `signal.schedule`, 시간별 측정값 같은 종류가 있습니다.
새 종류를 추가할 때 새 토픽은 필요하지 않습니다.

### 6.2 Conversational 포트

콘솔 채팅은 읽기 전용 도구로 질문에 답합니다. 이벤트 경로에 속하지 않으며, 채팅을 기다리는 에이전트는 없습니다.
[내레이터 라우팅과 지연 시간](../interfaces/narrator-routing-and-latency-ko.md)에서 설명합니다.

대화가 끝나면 Bragi가 `object.conversation`, `object.turn`, `object.post-turn-review`를 발행합니다. 횟수와 참조만 담고, 사람이 쓴
말은 담지 않습니다.

### 6.3 NL 조회 오케스트레이션

채팅은 질문에 맞는 도구를 고릅니다. 답에 나오는 에이전트 이름은 그 사실의 소유자입니다. 예를 들어 감사 로그의 소유자는
Saga입니다. 이름이 나온다고 그 에이전트가 시작되지는 않습니다. 사람이 `@`로 에이전트를 지정해도 같습니다. 채팅은 그
에이전트의 이벤트를 읽고 답은 Bragi가 씁니다
([동작 방식](../interfaces/operator-console-runtime-model-ko.md#411-프로세스-간-에이전트-introspection)).

#### 6.3.1 Shadow 답변 계획 수립

Rust 런타임에는 답변을 미리 계획하는 별도의 shadow 단계가 없습니다. 제거된 Python 런타임에 있던 기능입니다.

### 6.4 인계 에스컬레이션 프로토콜

에이전트가 풀지 못한 문제는 사람에게 갑니다.

1. Forseti가 `abstain` 경로와 이유를 담은 판정을 발행합니다.
2. 심각도가 critical이나 high이면 Bragi가 콘솔과 설정된 채널에 보낼 경고를 저장합니다. `object.handoff-escalation`을 발행하고
   Saga가 기록합니다.
3. 한 시간 안에 같은 문제가 생기면 경고의 횟수가 늘어납니다.
4. 풀지 못한 같은 종류의 신호가 다섯 번 쌓이면 Norns가 규칙을 제안하고 Mimir가 초안을 만듭니다.
5. Owner가 초안을 사용하면 Bragi가 관련된 이전 경고를 닫습니다.

심각도가 medium이나 low인 신호는 기록하고 세지만 경고를 보내지 않습니다.

FDAI는 인계 때문에 GitHub 이슈를 만들지 않습니다. 고객 정보가 제품의 이슈 추적기에 들어가면 안 되므로 이슈는 FDAI 안에
둡니다. 필요하면 사람이 경고를 보고 직접 만들 수 있습니다.

### 6.5 대화 상태와 사용자별 컨텍스트

Operator 서비스가 로그인한 사람마다 대화를 저장합니다. 에이전트는 내용을 읽지 않습니다. 개인의 취향이 판정을 바꾸면 안 되므로
Bragi는 사람의 선호를 학습하지 않습니다.

## 7. 온톨로지 액션

ActionType은 변경 하나를 설명합니다. 파라미터, 되돌리는 방법, 한도, Owner가 켜기 전에 필요한 근거를 담습니다. 스키마는
[action-ontology.md](../decisioning/action-ontology-ko.md)에서 정합니다.

### 7.1 전역 액션 역할 연결

역할은 모든 ActionType에서 같습니다.

```yaml
judge: Forseti
approver: Var
executor: Thor
auditor: Saga
rollback_owner: Vidar
```

ActionType은 이 역할을 바꿀 수 없습니다. 카탈로그 항목에 역할 필드가 있으면 스키마 검사를 통과하지 못합니다.

### 7.2 수명 주기 상태 머신

`ActionRun` 하나는 다음 상태를 거칩니다.

| 상태 | 의미 |
|------|------|
| `planned` | Thor가 판정을 받았습니다 |
| `awaiting_approval` | Var가 사람에게 묻고 있습니다 |
| `recommended` | 에디션에 승인 대기열이 없거나 실행기가 이 리소스에서 이 변경을 할 수 없어(`by_hand`) 아무에게도 묻지 않습니다. 문제가 사라지거나 새 판정이 대신하거나 에디션과 실행기가 질문을 허용할 때까지 권장 조치로 남습니다. 에디션이나 실행기의 능력이 바뀌면 기다리는 질문을 다시 분류합니다 |
| `queued`, `held` | 순서, 잠금, 실행기, 에이전트의 회복, 긴급 정지 해제, 새 리소스 그래프, 되돌리기의 근거, 다른 변경이 잘못된 뒤 조치가 관찰 전용으로 돌아가는 것을 기다립니다 |
| `executing`, `executed` | 실행기가 일하고 있거나, 끝나서 Heimdall이 효과를 확인하고 있습니다 |
| `succeeded` | Heimdall이 새 값을 확인했고, 변경 뒤의 메트릭이 평소와 같습니다. 태그 변경에는 메트릭이 필요 없습니다 |
| `effect_missing`, `stopped`, `drill_observed` | Vidar가 리소스를 복원해야 합니다 |
| `rolling_back`, `rolled_back`, `rollback_failed` | 되돌리는 중이거나, 끝났거나, 실패했습니다 |
| `replaced_by_another_change` | 다른 사람이 값을 바꿔서 FDAI가 건드리지 않습니다 |
| `recorded` | shadow 실행이 변경 없이 끝났습니다 |
| `unverified`, `failed` | 효과나 변경 뒤의 상태를 측정할 수 없거나, 변경이 실패했습니다 |
| `rejected`, `expired`, `superseded` | 사람이 거절했거나, 시간이 끝났거나, 이유가 사라졌습니다 |

**시간 한도.** 질문은 72시간 동안 기다립니다. Owner는 런타임 설정 페이지에서 1시간에서 72시간 사이로 줄일 수 있습니다. 승인은
변경이 시작될 때까지 24시간 동안 유효합니다. 그 뒤에는 실행이 `expired`로 끝납니다.

**승인할 사람.** shadow에서는 경로에 따라 사람에게 물을지 정합니다. 실제 변경은 경로가 `auto`여도 항상 사람이 필요합니다.
되돌릴 수 없는 변경에는 서로 다른 두 사람이 필요하고, 재시작에는 한 사람이 필요합니다.

**모두 멈추기.** 콘솔의 긴급 정지는 모든 변경을 멈춥니다. Owner가 런타임 정책을 읽기 전용으로 바꿔도 멈춥니다. Thor가 변경 전에 둘을
확인하고, 격리 실행기가 다시 확인합니다. 되돌리기는 계속 실행할 수 있습니다.

**Core의 봉인.** 한 설치의 모든 서비스가 같은 데이터베이스에 접근하므로, `agent_event`에 적힌 발행자 이름만으로는 아무것도
증명하지 못합니다. Core는 승인과 효과 관측마다 Core와 격리 실행기만 함께 아는 토큰으로 봉인을 붙입니다. 실행기는 승인의 봉인이
저장된 이벤트와 맞을 때만 리소스를 바꿉니다. 이전 되돌리기가 성공했다는 증거에도 같은 규칙을 적용합니다. 이 규칙이 생기기 전의
승인에는 봉인이 없으므로 다시 승인해야 합니다. 되돌리기 지시는 실행기가 기록해 둔 값으로만 되돌릴 수 있으므로 봉인이 필요 없습니다.
Core가 읽기 전의 사람 결정은 봉인으로 보호하지 못합니다. Console이 그 결정을 공용 데이터베이스에 저장하기 때문입니다. 서비스마다
다른 데이터베이스 계정을 쓰는 일은 아직 남아 있습니다.

**중단 조건.** 카탈로그의 ActionType이 선언하며, Core와 실행기가 모두 카탈로그에서 읽습니다. FDAI가 평가하는 종류는 다음과
같습니다.

| `stop_conditions`의 종류 | 측정하는 곳 |
|--------------------------|-------------|
| `provider_api_error_streak` | 실행기가 연속으로 실패한 Azure 호출을 셉니다 |
| `time_box_exceeded_seconds` | 실행기가 Azure의 작업 시간을 잽니다. 훈련에서는 훈련의 길이입니다 |
| `dependent_resource_degraded` | Heimdall이 대상에 의존하는 리소스에서 high나 critical 이상을 찾습니다 |
| `target_resource_degraded` | Heimdall이 대상에서 같은 이상을 찾습니다. FDAI가 모든 변경에 이 종류를 더합니다 |

하나라도 해당하면 Vidar가 이전 값을 복원합니다. 오류율처럼 선언했지만 아무도 측정하지 않는 종류는 승인 요청에 적습니다. 측정할 수
있는 종류가 하나도 없으면 실제 변경을 거부합니다. 실행기는 모르는 조건이나 카탈로그와 다른 조건을 거부합니다.

**훈련의 중단 조건.** Heimdall이 주기마다 확인하고, 해당하면 바로 되돌리기를 시작합니다. 훈련은 일부러 대상에 영향을 주므로 대상의
high 이상 하나는 예상한 결과이며, 훈련을 끝내지 않습니다. 다음 결과가 나오면 끝냅니다.

- 대상의 critical 이상
- 대상의 서로 다른 high 이상 두 개
- 대상에 의존하는 리소스의 high나 critical 이상

**알 수 없는 상태.** 새 값과 상태는 서로 다른 사실입니다. 변경 뒤에 메트릭이 없으면 Heimdall은 상태를 `unknown`으로 보고합니다.
그러면 실행은 `succeeded`가 아니라 `unverified`로 끝나며, 훈련도 같습니다. 이것만으로는 되돌리지 않습니다.

### 7.3 파라미터 검증과 멱등성

- 제안의 파라미터는 ActionType과 맞아야 합니다. 승인 요청에 정확한 값이 나오고, 실행기는 같은 값을 받습니다.
- 실행기는 사람에게 묻기 전에 모의 실행을 합니다. 현재 값을 읽고, 맞지 않는 변경은 거부합니다. 승인 요청에 현재 값과 새 값이
  나옵니다.
- 사람이 채팅이나 장애 화면에서 요청한 변경도 순서가 같습니다. Var가 요청을 바로 Thor에게 넘기고, 콘솔은 확인이 끝난 뒤에만 승인
  버튼을 켭니다. 그래서 한 번만 승인하면 됩니다. 되돌리기 시험을 기다리는 변경은 요청에 그 이유가 나옵니다.
- 승인은 그 모의 실행에만 유효합니다. 시작하기 전이나 마지막 확인과 쓰기 사이에 값이 바뀌면 FDAI는 아무것도 바꾸지 않고 새 값으로
  다시 묻습니다. 앞 질문의 답은 인정하지 않습니다.
- 실행기는 모든 거부를 자기 감사 테이블에 저장합니다. Core가 답을 받지 못해도 기록이 남습니다.
- 한 실행의 모든 호출은 같은 키를 씁니다. 시간이 초과되면 Thor는 같은 실행의 상태를 묻고, 두 번째 변경을 시작하지 않습니다.

### 7.4 영향 범위 와 배치 시맨틱

실행 하나는 리소스 하나를 바꿉니다. Thor가 리소스를 잠그므로 두 실행이 동시에 바꾸지 않습니다. 묶음 실행은 없습니다. 발견 사항이
많으면 실행도 많아지고, 각각 승인, 되돌리기, 감사 기록이 따로 있습니다.

실제 변경 전에 Thor가 온톨로지의 링크로 영향을 받는 리소스를 셉니다.

- 카탈로그의 `graph_derived`는 선언한 링크를 `traversal_depth`까지 따라갑니다. 대상과 대상에 의존하는 리소스가
  `max_affected_resources` 이하여야 합니다.
- 고정 범위 `resource`는 변경을 대상 하나로 제한합니다. 훈련이 쓰는 `resource_group`은 같은 리소스 그룹의 의존 리소스도 최대 50개까지
  허용합니다. 구독 전체에 영향을 줄 수 있는 변경은 거부합니다.
- 인벤토리가 ActionType의 한도보다 오래됐으면 실행이 기다립니다. 한도가 없으면 15분입니다. 그래프에 대상이 없으면 실패합니다.

실행기는 한도를 카탈로그와 비교하고, 개수가 없는 요청을 거부합니다.

### 7.5 Rollback 계약과 irreversibility

- `rollback_contract`가 이전 값을 복원하는 방법을 정합니다. 값 자체는 모의 실행에서 읽습니다.
- 실제 변경은 지난 90일 안에 같은 종류의 되돌리기가 성공했을 때만 시작합니다. 종류는 리소스 유형, 설정, 방향입니다. 태그는 모든
  리소스 유형에서 한 종류입니다. 근거는 Heimdall의 이벤트입니다. 새 값을 봤고, 되돌린 뒤에 이전 값을 다시 봤다는 뜻입니다. 실행기는
  가장 최근 이벤트를 찾으므로, 나중에 Heimdall이 확인하지 못한 되돌리기가 있으면 이전의 성공은 무효가 됩니다. 되돌리기가 실패하면
  Core의 근거도 지웁니다.
- 근거가 없으면 실행은 `undo_not_tested` 이유로 최대 30일 동안 `held` 상태로 기다립니다. Loki가 `fdai-drill: allowed` 태그가 있는
  리소스에 같은 종류의 변경을 제안합니다. 근거 없이 실행할 수 있는 것은 이 시험뿐입니다. 승인 요청에 그렇게 적고, 승인하면 이를
  받아들인 것입니다. 실행기는 시작하기 전에 Azure에서 태그를 읽습니다.
- 태그가 있는 리소스가 없거나 그중에 이런 변경이 필요한 리소스가 없으면 실행을 시작할 수 없습니다. 이때 Owner가 영향을 받아도 되는
  리소스에 태그를 붙입니다.
- AKS 클러스터 안의 앱은 별도의 대상입니다. 클러스터 ID, 네임스페이스, Deployment 이름으로 가리킵니다. 사람이 앱 재시작이나
  복제본 수 변경을 요청할 수 있습니다. Kubernetes와 Azure가 쓰는 네임스페이스는 바꿀 수 없습니다. 실행기는 Entra 로그인을 쓰는
  클러스터에만 들어가며, [`aks-app-rbac`](../../../infra/modules/aks-app-rbac) 모듈의 역할이 필요합니다. 재시작은 요청 시각을 앱에
  적으므로 같은 요청이 두 번 재시작하지 않습니다. 자동 확장이 복제본 수를 정하는 앱은 복제본 수 변경을 거부합니다. 되돌리기 시험은
  클러스터에 태그가 있을 때 기다리는 앱에서 직접 합니다. 결과는 Heimdall이 Core의 읽기 전용 신원으로 클러스터를 보고 확인합니다.
- 되돌릴 방법이 없는 실행은 Vidar가 `unavailable`로 표시하고, `auto`는 `hil`이 됩니다.
- 되돌릴 수 없는 ActionType에는 승인자 두 명이 필요합니다. 재시작에는 한 명이 필요합니다.
- 되돌리기 전에 실행기가 현재 값을 FDAI가 쓴 값과 비교합니다. 다른 사람이 나중에 쓴 값은 그대로 둡니다.

### 7.6 타입이 지정된 전달로서의 인계

인계는 이벤트입니다(§6.4). 원인과 리소스를 담고, Saga가 다른 이벤트처럼 기록합니다.

### 7.7 Conversational 포트 MUST-NOT-Bypass 규칙

대화, 토론, 채팅 도구는 변경을 시작하거나, 승인하거나, 규칙을 활성화하면 안 됩니다(MUST NOT). 작업을 원하는 사람은 콘솔에서
요청합니다. 예를 들면 인시던트에서 요청할 수 있습니다. 요청은 Var, Thor, Heimdall, Vidar, Saga를 똑같이 거칩니다.

### 7.8 포크 재정의 경계

포크는 한도를 더 엄격하게 만들고 승인자를 고를 수 있습니다. §7.1의 역할을 바꾸거나, 되돌리기를 없애거나, 실제 변경에 필요한
근거를 줄일 수 없습니다. 자세한 내용은 [포크 커스터마이제이션](README-ko.md#포크-커스터마이제이션)에 있습니다.

### 7.9 에이전트 별 비율 한도

분당 이벤트 수를 제한하는 에이전트는 없습니다. 대신 다음 한도가 사람과 시스템을 보호합니다.

- 한 번에 열린 질문 20개, 심각도가 high이면 30개까지, critical이거나 계획된 변경이거나 지금 일어나는 문제이면 40개까지. 주기마다
  판정하는 발견 사항 50건
- 리소스마다 한 번에 실행 하나
- 일주일에 훈련 하나, 한 달에 실제 되돌리기 하나, 변경이 기다리는 되돌리기 종류마다 일주일에 시험 하나, 신호 종류마다 일주일에
  토론 하나
- 반복은 횟수가 있는 메시지 하나

## 8. 에이전트 별 LLM 정책

이벤트를 처리하는 동안 모델을 호출하는 에이전트는 없습니다. 모델은 이벤트 경로 밖에서 일하고, 에이전트는 결과만 사용합니다.

| 모델을 쓰는 곳 | 결과의 소유자 | 제한 |
|----------------|---------------|------|
| 콘솔 채팅 | Bragi | 읽기 전용 도구 |
| 에이전트 사이의 토론([conversational-deliberation-ko.md](conversational-deliberation-ko.md)) | Odin이 진행 | 읽기 전용 도구, 발언 수 제한, 토큰 예산 |
| 규칙이 없는 신호에 맞는 작업 | Forseti | 서로 다른 모델 두 개가 알려진 같은 작업을 골라야 합니다. 결과는 사람이 결정하는 shadow 실행입니다 |

FDAI는 모델 없이도 동작합니다. 그러면 규칙과 비슷한 사례가 모두 없는 신호는 바로 사람에게 갑니다.

## 9. 보안 및 권한 초과 감시

보안 이벤트가 사람에게 전달되는 방법은 [지원 부록](README-ko.md#보안-및-권한-초과-감시)에서 설명합니다.

### 9.1 감지

[감지](README-ko.md#감지)를 참조하세요.

### 9.2 상관관계와 심각도

[상관관계와 심각도](README-ko.md#상관관계와-심각도)를 참조하세요.

### 9.3 알림 전달

[알림 전달](README-ko.md#알림-전달)을 참조하세요.

### 9.4 알림 중복 제거와 비율 한도

[알림 중복 제거와 비율 한도](README-ko.md#알림-중복-제거와-비율-한도)를 참조하세요.

### 9.5 정당한 에스컬레이션

[정당한 에스컬레이션](README-ko.md#정당한-에스컬레이션)을 참조하세요.

## 10. 포크 커스터마이제이션

포크가 바꿀 수 있는 것과 고정된 것은 [포크 커스터마이제이션](README-ko.md#포크-커스터마이제이션)에 있습니다.

## 11. Anti-patterns

FDAI가 받아들이지 않는 우회 방식은 [안티패턴](README-ko.md#안티패턴)에 있습니다.

## 다음 단계

| 학습 주제 | 읽기 |
|----------|------|
| 처음부터 끝까지 동작하는 범위 | [agent-workflows-ko.md](agent-workflows-ko.md) |
| 만든 것과 남은 것 | [agent-pantheon-implementation-ko.md](agent-pantheon-implementation-ko.md) |
| ActionType 스키마와 작업 | [action-ontology.md](../decisioning/action-ontology-ko.md) |
| 위험과 실행 경로 | [execution-model.md](../decisioning/execution-model-ko.md) |
| 콘솔 | [operator-console.md](../interfaces/operator-console-ko.md) |
| 사람의 역할 | [user-rbac-and-identity.md](../interfaces/user-rbac-and-identity-ko.md) |
| 알림 채널 | [channels-and-notifications.md](../interfaces/channels-and-notifications-ko.md) |
| 규칙이 Forseti에 도달하는 방법 | [rule-catalog-collection.md](../rules-and-detection/rule-catalog-collection-ko.md), [rule-governance.md](../rules-and-detection/rule-governance-ko.md) |
| 포크의 한도 | [downstream-fork-guide.md](../fork-and-sequencing/downstream-fork-guide-ko.md) |
| 이전 구현 기록 | [구현 원장](../../roadmap-implementation/agents/agent-pantheon.md) |
