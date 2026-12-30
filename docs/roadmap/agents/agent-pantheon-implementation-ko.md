---
title: FDAI 에이전트 구현 계획
translation_of: agent-pantheon-implementation.md
translation_source_sha: b9e6b8e1f0e2ddb198bf8e1d715558dbb38afcb8
translation_revised: 2026-12-26
---

# FDAI 에이전트 구현 계획

이 문서는 15개 에이전트에서 무엇을 만들었는지, 무엇으로 확인했는지, 무엇이 남았는지 적습니다. 에이전트의 책임은
[FDAI 에이전트](agent-pantheon-ko.md)에, 에이전트 사이의 흐름은 [에이전트 워크플로우](agent-workflows-ko.md)에 있습니다.

> **범위:** 이 계획은 특정 고객에 종속되지 않으며 Azure만 대상으로 합니다. 포크는 한도와 채널을 정합니다. 에이전트 이름이나
> 역할을 바꾸거나 shadow를 건너뛰지 않습니다.

## 구현 상태

### 구현 범위

에이전트는 Core 서비스 안에서 Rust로 실행됩니다. 여기에 적은 테스트는 실제 PostgreSQL에서 실행하며, 실행기와 Azure는
흉내 낸 것을 사용합니다.

| 영역 | 상태 | 근거 |
|------|------|------|
| 레지스트리, 토픽, 순수 판단 | implemented | [`fdai-agents`](../../../crates/core/fdai-agents/src/spec.rs)와 테스트 |
| 영속 이벤트 로그, 재시도, 순서, 복제본 2개 | implemented | [`agent_runtime/store.rs`](../../../services_rs/core-control-plane/src/agent_runtime/store.rs), [`tests.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tests.rs) |
| 발견 사항, 판정, 승인, 변경, 관측된 효과, 되돌리기, 사례 | implemented | [`agents/`](../../../services_rs/core-control-plane/src/agent_runtime/agents/mod.rs), 같은 테스트 |
| 실제 변경의 안전장치: 중단 조건, 영향 범위, 시험한 되돌리기, 모의 실행의 승인, 상태 | implemented | [`safeguard.rs`](../../../crates/core/fdai-agents/src/safeguard.rs), [`safeguards.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/safeguards.rs), [실행기](../../../services_rs/isolated-executor/src/executor_gateway.rs), [`tests/safeguards.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tests/safeguards.rs)와 실행기의 테스트. Azure에서 실행한 적은 없습니다 |
| 규칙이 없는 신호: 비슷한 사례와 토론 | implemented | [`similar.rs`](../../../crates/core/fdai-agents/src/similar.rs), [`part6_unsolved_signals.rs`](../../../services_rs/core-control-plane/src/pantheon_deliberation/part6_unsolved_signals.rs) |
| 사례에서 학습. 활성화와 철회는 사람이 결정 | implemented | [`learning.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/learning.rs), 같은 테스트 |
| 주간 검토, 월 예산, 훈련, 되돌리기 예행 연습 | implemented | [`review.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/review.rs), [`cost.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/cost.rs), [`domain.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/domain.rs) |
| Azure의 일별 비용 | partial | [`cost_collection.rs`](../../../services_rs/core-control-plane/src/cost_collection.rs). 조회는 Azure에서 확인했습니다. 배포된 Core에서 수집기를 실행한 적은 없습니다 |
| 콘솔 제어: 긴급 정지, 실제 변경, 예산, 학습된 규칙, 초안, Python 작업 | implemented | [`controls.rs`](../../../console_rs/src/domains/agents/controls.rs)와 브라우저 검사 |
| Azure의 실제 변경 | partial | [격리 실행기](../../../services_rs/isolated-executor/src/executor_gateway.rs)가 ActionType 16개를 수행합니다. Azure에서 실행한 작업은 [에이전트 워크플로우](agent-workflows-ko.md#구현-상태)에 있습니다 |
| 배포된 설치 | partial | 2026-12-25와 2026-12-26에 Container Apps와 AKS의 임시 설치에서 에이전트를 실행했습니다. 2026-12-26에 만든 부분은 아직 배포하지 않았습니다 |
| 운영 근거로 하는 실제 적용 전환 | not-started | shadow 기간과 표본을 모은 환경이 없습니다 |

### 구현 이력

| 날짜 | 상태 | 변경 |
|------|------|------|
| 2026-12-26 | implemented | 선언만 하던 안전장치를 실제로 확인합니다. 카탈로그의 중단 조건(훈련 중에도), 온톨로지로 센 영향 범위, 성공을 확인한 되돌리기, 모의 실행에 묶인 승인, 실행기의 거부 기록, 실제 안전장치의 다이제스트입니다. 메트릭이 없는 변경은 `unverified`로 끝납니다 |
| 2026-12-26 | implemented | 비슷한 사례, 풀지 못한 신호의 토론, 주간 검토, 예산, 일별 비용, 원시 메트릭, 학습된 규칙의 철회, 크기 변경의 되돌리기 예행 연습을 더했습니다 |
| 2026-12-26 | implemented | 규칙 8개의 실행기를 더 만들고, 사람이 요청한 훈련을 AKS에서 끝까지 실행했습니다 |
| 2026-12-25 | implemented | 실행기, 되돌리기, 콘솔 제어, 흐름 12를 만들고 Azure에서 변경을 실행했습니다 |
| 2026-12-25 | implemented | Python 런타임을 PostgreSQL 이벤트 로그 위의 Rust 에이전트 15개로 바꿨습니다 |

이전 기록은 [구현 원장](../../roadmap-implementation/agents/agent-pantheon.md)에 있습니다. 제거된 Python 런타임의 기록이므로
Rust 에이전트의 근거가 아닙니다.

### 남은 작업

- [ ] 2026-12-26에 만든 부분을 배포하고 확인합니다. 원시 메트릭, 일별 비용, 예산, 주간 검토, 풀지 못한 신호의 토론입니다.
- [ ] Azure 없이 시험한 실행기를 Azure에서 한 번씩 실행하고 변경을 되돌립니다.
- [ ] 확인하는 안전장치로 Azure에서 실제 변경을 실행합니다. 되돌리기 시험부터 근거까지 확인합니다.
- [ ] `error_rate_above`, `latency_p99_above_ms`처럼 선언했지만 아직 평가하지 않는 중단 조건을 측정합니다.
- [ ] 풀지 못한 신호의 토론을 실제 모델로 실행합니다. 테스트는 결론을 데이터베이스에 직접 넣습니다.
- [ ] 격리 실행기의 한계를 해결합니다.
  - Azure 문서에는 네트워크 보안 그룹의 `If-Match`가 없어서, 같은 순간의 두 쓰기를 막는다고 보장할 수 없습니다.
  - SQL 데이터베이스 암호화의 되돌리기는 실행기가 기다리는 시간보다 오래 걸릴 수 있습니다.
  - Key Vault와 SQL 서버의 공용 액세스를 바꾸려면 기본보다 많은 역할이 필요합니다.
- [ ] 서비스마다 자체 데이터베이스 계정을 줍니다. 지금은 한 설치의 모든 서비스가 관리자 계정 하나를 씁니다. 그래서 실행기는 승인에
  Core의 봉인을 요구하며, Core가 읽기 전의 사람 결정은 보호하지 못합니다.
- [ ] 운영 환경에서 shadow 기간, 표본, 정확도를 모은 뒤 ActionType 하나를 실제 적용으로 전환합니다.
- [ ] 에이전트별 기준선을 측정한 뒤 목표를 정합니다.

다음은 일부러 범위에서 뺐습니다. GitHub PR에서 오는 신호, 인계용 GitHub 이슈, Mimir가 스스로 내려받는 규칙, Odin의 가중치,
개인의 선호입니다. 이유는 [에이전트 워크플로우](agent-workflows-ko.md)와 [FDAI 에이전트](agent-pantheon-ko.md)의 3.1, 6.4, 6.5절에
있습니다. 새 규칙 출처에는 검토가 필요하므로 Mimir는 릴리스에 들어 있는 카탈로그를 읽습니다.

## 설계 개요

| 부분 | 위치 | 하는 일 |
|------|------|---------|
| 레지스트리와 순수 판단 | `crates/core/fdai-agents` | 에이전트, 토픽, 판정, 중재, 학습, 변경 계획. I/O 없음 |
| 이벤트 로그와 처리기 | `services_rs/core-control-plane/src/agent_runtime` | 이벤트를 저장하고 전달하며 15개 에이전트를 실행 |
| 토론 | `services_rs/core-control-plane/src/pantheon_deliberation` | 에이전트가 모델로 주제를 토론. 읽기 전용 |
| 격리 실행기 | `services_rs/isolated-executor` | Azure를 바꾸는 유일한 서비스 |
| 콘솔 | `console_rs/src/domains/agents` | 에이전트 목록, 활동, 승인, 제어 |

## 11. Wave 7 - Shadow 로 cross-agent workflows

흐름 13개를 모두 연결했으며 shadow로 시작합니다. 흐름은 [에이전트 워크플로우](agent-workflows-ko.md)에서, 실제 변경 전에 필요한
것은 [에이전트 작업 흐름 Shadow 롤아웃](agent-workflow-rollout-ko.md)에서 설명합니다.

## 런타임 조립 계약

데이터베이스가 설정되어 있으면 Core가 다른 서비스와 함께 에이전트를 시작합니다. Core의 모든 복제본이 같은 작업자를 실행하고, 어느
쪽이 이벤트를 받을지는 데이터베이스가 정합니다.

### 영속 권한과 재생

- **트랜잭션 하나.** 에이전트의 상태, 발행하는 이벤트, 전달의 완료를 함께 커밋합니다. 중단되면 아무 일도 없던 것이 되고, 다른
  작업자가 처음부터 다시 합니다.
- **두 번째 효과 없음.** 모든 이벤트에는 멱등성 키가 있고, 같은 키는 무시합니다. 실행기 호출은 실행마다 키 하나를 쓰므로 호출을
  반복해도 같은 변경이 이어집니다.
- **리소스별 순서.** 한 에이전트는 한 리소스의 이벤트를 차례로 처리합니다.
- **실패.** 전달은 약 30분 동안 14번 시도한 뒤 따로 보관합니다. 운영자가 콘솔에서 다시 보낼 수 있습니다. Thor, Vidar, Saga에서는
  그때까지 같은 리소스의 다음 이벤트가 기다립니다.
- **승인.** 결정은 요청 하나, 모드 하나, 값 한 벌에만 적용됩니다. shadow에서 받은 승인으로 실제 변경을 할 수 없습니다.

#### 범위가 제한된 공유 상태

- 에이전트는 자기 이름으로 `agent_state`에 기억을 저장합니다. 다른 에이전트의 기억은 쓰지 않습니다.
- Muninn이 이벤트는 30일, 측정값은 2일이 지나면 지웁니다. 감사 로그의 영수증과 인벤토리 변경은 원본이 감사 로그와
  온톨로지에 있으므로 7일이 지나면 지웁니다. 이벤트는 모든 구독자가 처리한 뒤에만 지웁니다. 감사
  체인은 남습니다.
- 닫힌 사례는 400일 동안 보관합니다. 법적 보존 대상이 아니면 그로부터 30일 뒤에 Muninn이 지웁니다.
- 긴급 정지, ActionType의 모드, 예산, 런타임 정책처럼 사람이 바꾸는 설정은 `state_kv`에 있습니다. 에이전트는 읽기만 합니다.

### 학습 및 예측 결과 경계

예측, 학습된 패턴, 비슷한 사례, 모델의 답은 조언입니다. 제안을 시작할 수는 있지만 규칙보다 큰 권한을 갖지 않습니다.

| 출처 | 이어질 수 있는 결과 |
|------|---------------------|
| Heimdall이나 Freyr의 예측 | Forseti가 다른 제안과 똑같이 판정하는 제안 |
| 학습된 `allow_auto` | shadow에서 묻지 않음. 실제 변경에는 여전히 사람이 필요 |
| 학습된 `require_approval`, `stop_proposing` | 더 엄격한 판정 |
| 잘 끝난 비슷한 사례(T1) | 사람에게 묻는 것까지 |
| 토론의 결론(T2) | 사람이 결정하는 shadow 실행 |

- **실제 변경.** ActionType의 모드, 사람의 승인, 긴급 정지, 에이전트의 상태, 모의 실행이 결정합니다. 학습된 값은 이 중 어느 것도
  대신하지 않습니다.
- **확인.** Heimdall의 모든 예측이 맞았는지 확인하고, Norns가 그 결과에서 배웁니다. Freyr의 용량 예측은 아직 아무도 확인하지
  않습니다. 모든 판정도 나중에 나온 사람의 답과 측정값에 비교합니다.
- **활성화.** 학습된 규칙은 사람만 활성화하고, Owner가 철회할 수 있습니다.

## 거버넌스와 롤백

- 에이전트의 새 동작은 shadow로 시작하고 `agent_runtime/tests.rs`에 테스트가 있어야 합니다.
- 에이전트를 바꿀 때의 규칙은
  [agent-pantheon.instructions.md](../../../.github/instructions/agent-pantheon.instructions.md)에 있습니다. 테스트가 그 표와
  [FDAI 에이전트](agent-pantheon-ko.md)를 코드와 비교합니다.
- Owner는 긴급 정지로 모든 변경을 멈추거나, ActionType 하나를 shadow로 되돌릴 수 있습니다. 그러면 승인을 기다리던 실행은 아무것도
  바꾸지 못합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 에이전트의 책임, 토픽, 한도 | [FDAI 에이전트](agent-pantheon-ko.md) |
| 흐름과 테스트 | [에이전트 워크플로우](agent-workflows-ko.md) |
| 실제 변경 전의 게이트 | [에이전트 작업 흐름 Shadow 롤아웃](agent-workflow-rollout-ko.md) |
| 에이전트 사이의 토론 | [대화형 숙의](conversational-deliberation-ko.md) |
| 결과가 근거가 되는 방법 | [운영 학습 온톨로지](../rules-and-detection/operational-learning-ontology-ko.md) |
| 이전 기록 | [구현 원장](../../roadmap-implementation/agents/agent-pantheon.md) |
