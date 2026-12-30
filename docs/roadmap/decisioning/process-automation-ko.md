---
title: 프로세스 자동화(Process Automation)
translation_of: process-automation.md
translation_source_sha: 85932a20f6756e0aa43b69071df24d260b0dfb13
translation_revised: 2026-12-27
---
# 프로세스 자동화(프로세스 자동화)

[적용 승인을 거치는 타입 선택 읽기](../interfaces/governed-typed-selection-read-ko.md)는
자체 적격 읽기 결속과 기존 고정 역할의 승인/복구 수명주기를 사용합니다. 선택 증적이나 읽기
포인터는 Workflow를 적용 승인하거나 워크플로 단계를 허가하지 않으며 실행 의미도 바꾸지
않습니다. 적격성을 알 수 없으면 보류하고 기존 후보 Function은 결정적이며 네트워크를
사용하지 않는 계약을 유지합니다.

프로세스 자동화는 다단계 비즈니스 프로세스를 1급, 온톨로지 연결, 거버넌스된 아티팩트로 바꾼다. 프로세스는 컨트롤 플레인을 우회하는 스크립트가 아니다. 이는 온톨로지 `ActionType` 호출의 선언적 시퀀스이며, 동일한 trust-routing 컨트롤 루프가 한 번에 한 스텝씩, 단일 교정 과 동일한 안전 불변식 아래에서 전달 한다.

이 문서는 [agent-workflows.md](../agents/agent-workflows-ko.md)에서 실행 가능한 일부 작업 흐름의
기계 판독형 대응물입니다. 에이전트 레지스트리에는 13개의 메타데이터 조율이 있으며, 정확한 ID
인벤토리는 현재 `predictive-scale`과 선택적 Cost Governance `cost-aware-remediation` 작업 흐름만
실행 카탈로그 항목에 연결합니다. 나머지 11개는 메타데이터로만 유지하고 이름이 비슷한 카탈로그
작업 흐름은 독립된 `Process`로 취급합니다. 이 문서는 catalog-as-code 작업 흐름의 카탈로그
스키마, 온톨로지 추가분 및 런타임 배선을 정의합니다.

> **상태(2026-12-27):** 목표 설계입니다. 아직 워크플로를 실행하는 구성 요소는 없습니다. Core는
> 워크플로 정의를 불러오고, Console은 정의를 보여 주고 워크플로를 검증하며 초안을 저장합니다. 이
> 문서가 설명하는 실행기, 실행기가 기록하는 Process 상태, 실행, 재개, 취소, 재시도 경로는
> 제거되었고 Rust 버전이 없습니다. `migrated/` 경로 링크는 이전 커밋의 코드를 가리킵니다.

> **범위.** 여기의 모든 것은 customer-agnostic입니다([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
> 워크플로는 [`rule-catalog/action-types/`](../../../rule-catalog/action-types) 아래의 업스트림 `ActionType` 카탈로그만 참조하며, 새 변경 기본 요소를 선언하지 않습니다.
> 새 기능이 필요한 프로세스는 먼저 업스트림 `ActionType` 문서 PR을 열라는 신호입니다.
## 1. 혼동하면 안 되는 네 가지 개념

프로세스 자동화는 절대 혼동하면 안 되는 네 개념을 조합한다. 각각 단일 책임을
가진다.

| 개념 | 책임 | 백킹 |
|------|------|------|
| **ActionType** | 7개 안전조건(stop, 롤백, 영향 상한, 예행 실행, 잠금, 멱등성, 감사)을 가진 CSP-중립 변경 카테고리 | [`rule-catalog/action-types/`](../../../rule-catalog/action-types), [action-ontology.md](action-ontology-ko.md) |
| **작업 흐름** | 비즈니스 프로세스의 *선언*: 각각 하나의 `ActionType` 을 참조하는 스텝의 순서 리스트 + 트리거 + 실제 적용 조건 + 기본 모드 | [`rule-catalog/workflows/`](../../../rule-catalog/workflows), 아래 스키마 |
| **프로세스** | 실행 중 워크플로의 *런타임 인스턴스와 상태*: 현재 스텝, 대상 리소스, 진행한 발견 사항 | `Process` ObjectType (온톨로지) |
| **런북** | *실행 메커니즘*: 스텝 리스트를 걷고, `on_failure` 를 존중하며, 집계 감사 행 를 기록 | [이전 커밋의 런북 코드](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/runbook) |

분리가 중요합니다. `Workflow`는 *무엇*이 *언제* 실행되는지 선언하고 `Runbook`은 compiled
`Workflow`의 thin 실행기이며 `Process`는 한 번의 실행에 대한 audited 상태입니다. 변경
단계는 `ActionType`에 위임하여 안전성 불변식을 상속합니다. 읽기 전용 `evidence` 단계는 대신
`WorkflowEvidenceDispatcher`를 사용하고 액션 권한이 없으며 브라우저 근거가 사용 불가이면
실패 시 차단됩니다. ([설계](../interfaces/browser-evidence-ko.md))

## 2. 워크플로 카탈로그 스키마

워크플로는 [`rule-catalog/workflows/`](../../../rule-catalog/workflows) 아래의
catalog-as-code 이며, 로드 시
[`fdai_service_contracts/schemas/workflow/1.0.0.json`](../../../crates/contracts/fdai-contracts/src/)
과 `Workflow` pydantic 모델에 대해 검증된다. `description` 과 `anti_scope` 를
제외한 모든 필드는 필수다.

```yaml
schema_version: "1.0.0"
name: cost-aware-remediation          # 안정 dotted id; audit 키
version: "1.0.0"
description: >-                        # <= 200 자, 영어, 마케팅 없음
  Attach a cost impact to every SRE remediation so the verdict reflects
  reliability and finance together.
trigger:
  kind: signal                         # signal | schedule
  signal_type: object.drift            # kind == signal 일 때 필수
  schedule: null                       # kind == schedule 일 때 RFC-5545 형태 cron
default_mode: shadow                   # NEW 워크플로는 shadow 기본값 MUST
promotion_gate:
  min_shadow_days: 14
  min_samples: 100
  min_accuracy: 0.95
  max_policy_escapes: 0
steps:
  - id: estimate_cost
    action_type_ref: remediate.right-size   # ActionType name 으로 resolve MUST
    guard_rule_ref: null                     # 스텝을 gate 하는 선택적 Rule id
    compensated_by: null                     # 이 스텝을 되돌리는 선택적 ActionType
    on_failure: null                         # 실패 시 실행할 선택적 step id
    params:                                  # 선택적 scalar 인자; 문자열은 템플릿 가능
      reason: "drift on ${event.resource_ref}"
  - id: apply_rightsize
    action_type_ref: remediate.right-size
    on_failure: null
anti_scope: >-                          # 선택적; 워크플로가 의도적으로 제외하는 것
  Not a budget enforcement path; it only annotates SRE actions with cost.
```

로더가 강제하는 필드 규칙:

- `name` 은 안정 dotted id (`^[a-z][a-z0-9_.-]{0,79}$`); 로더는 업스트림 과 모든
  포크 추가분에 걸쳐 이 값으로 dedupe 한다.
- `steps` 는 최소 하나; 단계 `id` 는 워크플로 내에서 유일하다.
- 모든 `action_type_ref` 는
  [`load_action_type_catalog`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/action_type.rs)
  의 등록된 `ActionType` 이름 으로 해석 MUST. 오타는 첫 전달 가 아니라
  로드 시 실패한다 - [`rule.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/rule.rs) 의
  `remediates` 링크가 쓰는 동일한 cross-reference 규율.
- `compensated_by` 는 설정 시 역시 `ActionType` 이름 으로 해석 MUST. 그 스텝의
  saga 롤백 액션이다 ([5절](#5-saga-보상saga-보상) 참조).
- `on_failure` 는 설정 시 같은 워크플로 내 스텝 리스트에서 **뒤에 오는** 기존 단계
  `id` 를 참조 MUST (자기 자신이나 앞 스텝은 불가), 정확히
  [`Runbook`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/runbook/models.rs) 스텝처럼. 역방향 대체 경로 은
  러너가 이미 적용된 스텝을 재실행하게 만들므로 로드 시 거부된다.
- `guard_rule_ref` 는 설정 시 로드된 룰 카탈로그의 Rule id 로 해석 MUST.
  가드 는 스텝의 규칙 기반 "언제"다 - policy-as-code 술어이지, 모델 텍스트가
  아니다.
- 업스트림 워크플로는 `default_mode: shadow` MUST. `enforce` 로 출시되는
  워크플로는 업스트림 스키마 위반이다; 강제 적용 전환은 별도의 gated 거버넌스 PR.
- `params` 는 설정 시 스텝의 scalar (문자열 / number / boolean) 인자 맵이다.
  문자열 값은 `${event.resource_ref}` / `${event.trigger_ts}` /
  `${event.event_type}` 토큰을 담을 MAY 하며 오케스트레이터가 런타임에 트리거
  이벤트에서 치환한다; 알 수 없는 토큰은 verbatim 으로 남아 미해결 참조가 감사 에
  보인다. 해결된 params 는 `workflow.step` 감사 행 에 기록된다.

### 2.1 알려진 한계 (P1)

- **해결된 `signal_type` 형식화.** `kind: signal` 트리거는 이제 카탈로그 로드
  시 등록된 관찰 `SignalType` 하나 또는 검토된 `workflow-trigger-events.yaml`
  요청, 명령 또는 워크플로 전용 관찰 이벤트 하나로 정확히 해석되어야 합니다. 알 수 없는 값은 실패 시
  차단되고, 두 어휘에 모두 정확히 있는 값은 모호한 값으로 거부되며, 로드된
  `WorkflowTrigger`는 어떤 어휘가 참조를 해석했는지 기록합니다. `object.drift` 같은
  관찰 스타일 트리거는 기존 `SignalType` 레지스트리에 남고,
  `chaos.experiment.requested` 같은 요청 및 명령 트리거는 T0 룰 전달에 들어가지
  않습니다. `object.capacity-forecast` 워크플로 트리거는 `SignalType` 전달을 넓히지
  않고 운영 계획을 시작할 수 있도록 워크플로 전용 관찰로 카탈로그화됩니다.
- **`on_failure` 는 성공 경로에서도 실행된다.** 컴파일된 런북 러너는 선언된
  모든 스텝을 순서대로 걷는다; `on_failure` 대상은 성공 시에도 실행되는 일반
  스텝이며, 추가로 실패 시 대체 경로 으로도 실행된다. 조건부 분기가 구현되고 테스트되기
  전까지 `on_failure`가 null이 아닌 워크플로우는 강제 적용 전환 대상이 아니며 shadow에
  남아야 합니다. 제공 워크플로우는 이를 null로 두고 `compensated_by`를 사용합니다. 멱등
  대체 경로를 작성해도 실제 적용 차단이 해제되지 않습니다.

> **해결됨.** 분기는 이제 실패 시에만 실행됩니다. 어떤 스텝의 `on_failure` 대상으로
> 지정된 스텝은 성공 경로에서 `fallback_not_triggered` 사유로 건너뛰며, 자신을
> 가리키는 스텝이 실패했을 때만 실행됩니다. 명시적 재개(`start_step_id`)는 여전히
> 대체 스텝으로 직접 진입할 수 있으며, `runbook.terminal` 감사 행이 그 스텝을 기록해
> 재정의가 드러나도록 합니다. 자기 참조, 역방향, 연쇄 대체는 조용히 건너뛰는 대신
> 구성 시점에 거부됩니다.
> [`runner.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/runbook/runner.rs) 와
> [`test_runbook_runner.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/core/runbook/test_runbook_runner.py)
> 를 보세요.

### 2.2 정의, 소유권, 연결

카탈로그 문서와 운영자의 자동화 설정은 별도 기록다.

- **`WorkflowDefinition`**은 변경할 수 없는 content-hash 작업 흐름 문서다.
  `origin` (`upstream`, `tenant`, `user`), `visibility` (`global`, `team`,
  `private`), 수명 주기, 소유자, 출처 이력, 해석된 ActionType 버전,
  ActionType 카탈로그 다이제스트를 기록한다.
- **`WorkflowBinding`**은 인증된 principal 하나에 속하며, 보이는 정의를
  `deck_open`, `schedule`, `signal`에 연결한다. 예약 연결은 strict cron과
  IANA 표준 시간대가 필요하고 신호 연결은 신호 타입이 필요하다. 매개변수는
  scalar로 제한되며 새 액션을 정의할 수 없다.

콘솔은 정의를 **Built-in**, **Shared**, **Mine**으로 그룹화한다. Built-in은
업스트림 git 카탈로그에서 오고, Shared는 검토를 통과한 테넌트 카탈로그 산출물다.
Mine은 비공개 user 정의를 포함한다. **My automations**는 principal 연결을
별도로 표시하므로 새 트리거나 표준 시간대가 단계 그래프를 복제하지 않고 기존
정의를 재사용한다.

모든 액션 단계는 계속 ActionType 카탈로그를 통해 해석된다. 연결은 자율성을
높이거나 등록되지 않은 액션을 추가할 수 없다. 프로세스 시작 전 컴파일러는 작업 흐름
버전, 정의 해시, 해석된 ActionType 버전, 카탈로그 다이제스트를 pin하므로 재생이
현재 카탈로그에 의존하지 않는다. 비공개 정의의 공유 또는 실제 적용 전환은 in-place
가시성 토글이 아니라 검토된 거버넌스 흐름으로 유지한다.

## 3. 온톨로지 추가분

프로세스 자동화는 정확히 하나의 ObjectType 과 두 개의 LinkType 를 추가한다. 이는
감사 로그를 복제하지 않으면서 실행 중 프로세스를 그래프에서 traverse 가능하게
만드는 최소한의 정당한 확장이다.

### 3.1 `Process` ObjectType

[`rule-catalog/vocabulary/object-types/Process.yaml`](../../../rule-catalog/vocabulary/object-types/Process.yaml)
는 한 번의 워크플로 실행에 대한 런타임 상태를 선언한다. 모든 출시 built-in 처럼
`id` 로 키 한다.

| 속성 | 타입 | 의미 |
|------|------|------|
| `id` | 문자열 | `(workflow_ref, target_resource_id, trigger_ts)` 에서 파생한 멱등적 프로세스 id이며 재시도는 이를 재사용합니다. 저장된 모든 프로세스를 Operator API에서 조회할 수 있도록 1-200자의 URL-safe 영문자, 숫자, `_`, `.`, `:`, `-`만 사용합니다. |
| `workflow_ref` | 문자열 | 이 프로세스가 인스턴스화하는 `Workflow` 이름. |
| `workflow_version` | 문자열 | 이 실행에 선택된 불변 작업 흐름 버전. |
| `status` | 문자열 | `pending`, `running`, `waiting`, `compensating`, `compensated`, `succeeded`, `failed`, `cancelled`, `timed_out`. |
| `current_step` | 문자열 | 현재 진행 중 단계 id (최종 일 때 빈 값). |
| `target_resource_id` | 문자열 | 프로세스가 작동하는 주 Resource. |
| `started_at` | datetime | RFC 3339 UTC 시작 타임스탬프. |
| `updated_at` | datetime | 최근 커밋 전이 의 RFC 3339 UTC 타임스탬프. |
| `correlation_id` | 문자열 | 프로세스 저널, 감사 행, 변환 결과 이 공유하는 상관관계 id. |
| `revision` | 정수 | 권위 있는 스냅샷 의 optimistic 동시성 개정 번호. |

### 3.2 LinkType

| LinkType | 엔드포인트 | Cardinality | 플래그 | 의미 |
|----------|-----------|-------------|--------|------|
| `targets` | 프로세스 -> Resource | many_to_one | - | 프로세스가 작동하는 리소스; risk-gate 가 프로세스 대상에 대한 영향 범위 를 계산하게 한다. |
| `advances` | 프로세스 -> 발견 사항 | many_to_many | `temporal_order` | 프로세스가 진행한 순서 있는 발견 사항; 재생 를 위한 시간-존중 체인. |

비즈니스 핵심 링크 - 프로세스 스텝에서 `ActionType` 로 - 는 온톨로지 LinkType 가
아니다. `ActionType` 인스턴스는 카탈로그에 살고 이름 으로 cross-reference 되기
때문이며, 정확히 `remediates` 가 Rule 을 `ActionType` 로 해석 하는 방식이다.
워크플로 로더가 로드 시 그 연결을 강제한다; 온톨로지 LinkType 는 1급 객체 타입
간 런타임 그래프 엣지만 커버한다.

## 4. 컨트롤 루프 통합

집중 [워크플로 컨트롤 루프 통합](workflow-control-loop-integration-ko.md) 문서가 오케스트레이션,
catalog-root, 어댑터 라우팅, 저널, 명령 및 샌드박스 실행 세부 정보를 소유합니다. [알림 과다 수신 관리](../operations/alert-noise-governance-ko.md)는 기본 shadow `1.1.0` 작업 흐름 세 개와, 검토된 공급자 어댑터가 연결될 때까지 보류되는 등록된 공급자 중립 direct-API 작업 네 개에 이 런타임을 재사용합니다. 보존된 연결은 재개 시에도 정확한 계획, 근거, 작업 흐름, 대상, 모드, 상관관계 및 Process를 고정합니다. 독립 Var 필요한 승인 수, 원본 작성자 통제, 실제 적용 전환, 안전장치 및 결과 수락은 여전히 필요합니다. 어댑터는 두 번째 상태 기계나 운영 완료 주장을 만들지 않습니다.

워크플로 액션 전달과 사람 대상 아웃바운드 알림 전달은 서로 다른 런타임 조립으로 유지합니다. 프로세스 스텝은 계속 타입이 지정된 액션 파이프라인으로 다시 들어가며, A2/A4 알림은 이름이 있는 연결과 채널별 영속 fan-out을 갖춘 공급자 중립 알림 라우터를 사용합니다. 런타임은 하나의 공유 조립 도우미로 이 라우터를 구성하므로 인시던트와 담당 체계 워크플로의 엔드포인트, 신뢰 등급, HIL 대체 경로 해석이 어긋나지 않습니다. 명시적인 Teams 또는 Slack shadow 연결은 공급자 페이로드 영속 기록에 같은 런타임 `StateStore`를 사용하며 공급자 전송을 수행하지 않습니다. 알림 연결은 워크플로 스텝을 선택하거나 진행하거나 승인하거나 실행할 수 없습니다.
## 5. saga 보상(saga 보상)

중간에 실패하는 다단계 프로세스는 이미 적용된 스텝을 되돌릴 수 있어야 MUST. 각
스텝은 그것을 되돌리는 `ActionType` 인 `compensated_by` 를 선언 MAY. 보상 계약은:

- 스텝 실패 시, 앞서 적용된 스텝들은 동일 파이프라인을 통해 그들의
  `compensated_by` 액션을 전달 하여 역순으로 보상된다.
- 보상 액션 자체가 `ActionType` 호출이므로 자기만의 롤백 계약 와 감사
  엔트리를 가진다 - 감사 없는 undo 는 없다.
- `compensated_by` 가 없고 non-reversible `ActionType` 인 스텝은 forward 전달을 중단하고
  정확한 부분 상태를 기록하며 복구를 HIL로 라우팅합니다. HIL은 부분 상태를
  사라지게 하지 않습니다.
- Applied 단계 이후 실패, 취소 또는 시간 초과는 정상 최종 상태 전에 reverse-
  의존성 보상을 시작합니다. 병렬 가지는 새 작업을 받지 않고 applied 증적을
  결합한 뒤 보상 순서를 계산합니다.
- 누락된, 실패한 또는 unscorable 보상은 `status=failed`,
  `recovery_incomplete=true`, 적용/보상 증적 및 영향 대상의 영속 자동화 보류로 끝납니다.
  읽기와 별도로 승인된 Vidar 복구만 보류를 통과할 수 있습니다. 검증된 full 보상은
  `status=compensated`를 사용할 수 있지만 부분 결과는 `succeeded`가 될 수 없습니다.

프로세스 오케스트레이터는 이제 선언된 보상을 타입이 지정된 유입으로 전달합니다. 전달 전에 보상 의도를 기록하고 제안 참조를 별도 보존하며 비정상 종료 후에도 같은 프로세스를 재개합니다. 제안 참조는 전달만 입증합니다. `WorkflowOutcomeVerifier`가 각 액션과
보상 증적을 독립적으로 검증해야 forward 단계가 완료되거나 프로세스가 `compensated`가 됩니다. 근거가 없거나 거부되거나 malformed이면 waiting 상태를 유지하거나 `recovery_incomplete`로 끝나며 성공이 되지 않습니다. 검증은 `not_attempted`와 `failed`를 구분하고 대기 중인 근거를 최종 상태로 만들지 않으며, 동일한 액션 식별자, 이벤트 신원, 양의 작업 흐름 시도 번호를 재시도, 보상, HIL 재개, 최종 근거까지 보존합니다. 실행 전 무효과 종료도 프로바이더 호출 없이 이 기록기를 통과하며, 단계 실행기는 검증 권한 없이 결과를 대응시킵니다.
Core는 전달과 동일한 논리 대상 잠금으로 자동화 보류 발행을 직렬화하고, 증적 인코딩과 상태 전이를 분리합니다.
격리 실행기는 프로바이더 입출력 직전에 자신의 대상 잠금 안에서 현재 보류와 정확한 워크플로 권한 부여를
다시 확인합니다. 잘못되었거나 새 기록으로 대체된 권한 부여는 전달을 차단하며, 거부된 시도는
적용 결과로 캐시하지 않습니다. 비동기 전달 증적은 권위 있는 대상 시스템 상태, 잠금 해제,
독립적인 효과 검증과 구분합니다.

실행기 선택 또는 대상 잠금 획득 전에 각 Workflow action 시도는 전체 Action digest, 선택한 실행 경로, 실행 fingerprint, 소스 revision을 결속한 변경 불가 pre-bundle commitment 하나를 기록합니다. 선택한 실행기는 이 commitment와 일치해야 하며 action, retry, compensation, 최종 Process 근거까지 최종 묶음 digest를 전달합니다.
복구 승인 경계는 완전한 `WorkflowApprovalSnapshot` 필요한 승인 수, 정확한 보류 개정, 승인 단계와 시도 번호, 대상 다이제스트, 보상 증적 다이제스트, 서로 다른 요청자, 승인자, 실행기 신원, 소스 개정을 하나의 최신 `DecisionEvidenceAdmission`에 별도로 결속합니다. 이 경계는 타입이 지정된 적격성만 반환하며 보류를 해제하거나 권한을 부여할 수 없습니다. 이슈 #630이 승인의 원자적 사용과 보류 해제를 담당합니다. 이제 보류 원장은 최신 영구 승인 정책과 승인 유효 구간을 같은 트랜잭션에서 확인하고, 승인을 사용하며, fence 세대를 증가시키고, 내용 주소 기반 무권한 해제 증적과 최종 감사를 저장하는 원자적 연산을 제공합니다. 이제 운영 보상 조정기는 이 보호된 연산만 사용하며, 기존의 검증된 복구 해제는 보류 원장에서 제거했습니다. 따라서 어떤 경로도 최신 승인 사용 없이 보류를 해제할 수 없습니다(#630). 운영 안전장치 수명주기 조정기는 Core의 PR, 직접 API, 도구 호출, 안전장치 결속 격리 실행 경로 모두에서 실행기 자신의 논리 대상 잠금 안, 공급자 호출 직전에 최종 디스패치 재검사를 수행합니다(#640). 기대 계보는 디스패치 시점의 보류 기록이 아니라 해당 Process 단계에 결속된 영구 디스패치 권한 부여에서 가져옵니다. 승인된 복구 단계는 자신이 작업할 수 있는 활성 보류 개정 하나를 명시한 보류 범위 권한 부여를 받고, 보호된 해제는 이를 이후 단계가 일치시켜야 할 해제 계보로 교체합니다. 따라서 권한 부여 이후 다시 발행되거나 해제되거나 다시 해제된 보류는 일치로 판정되지 않고 디스패치를 거부하며, 존재하지만 재구성할 수 없는 권한 부여는 권한 부여 없음으로 읽히지 않고 거부됩니다. RiskGate도 같은 증거를 읽습니다. 보류 예외는 정확한 대상, Process, 표준 `recover_<시도>` 단계, 여전히 활성인 보류 개정에 대한 보류 범위 디스패치 권한 부여가 영구 상태에 있을 때만 부여됩니다. 단계 이름은 권한이 아니므로 일반적인 `recover_` 또는 `compensate_` 문자열, 다른 Process의 계보, 대체된 보류 개정은 모두 거부되며, 읽을 수 없는 권한 부여는 보류 없음으로 읽히지 않고 실패 시 차단되어 거부됩니다.

운영 통합은 별도의 승인 후 디스패치 복구 시도를 담당하는 #652, 권위 있는 사후 효과 완료 주장을 담당하는 #656, 주장 fence가 적용된 보류 해제와 비정상 종료에 안전한 Process 및 Saga 최종 처리를 담당하는 #658로 나뉩니다. 변경할 수 없는 실패 보상 제안을 이후 성공한 복구로 다시 표시하지 않습니다.
독립 관측 ingress는 외부 observer 신원이 composition이 제공한 신뢰 집합과 일치할 때만 Heimdall 소유 typed event를 허용합니다. 토픽 소유권만으로 외부 권위를 인증하지 않습니다.

`WorkflowRecoveryCoordinator`는 이 구성 요소들의 운영 조합입니다. 실패한 보상 제안 다이제스트, 보류 개정, 복구 액션 타입, 복구 페이로드 다이제스트, 대상 다이제스트, 소스 개정, 시도 번호에서 하나의 구별되는 시도 신원을 도출하며, 페이로드가 실패한 제안을 재사용하는 시도는 거부합니다. 그 시도에 정확히 결속된 별도의 변경 불가 사람 승인을 요구하며, 현재 승인, 필요한 승인 수, 거부 없음, 살아 있는 만료 시각, 자기 승인 금지, 실행기 분리, 현재 결정 근거 허용 판정을 모두 증명하는 완전한 복구 허용 판정 이전에는 공급자 디스패치가 일어나지 않습니다. 승인이 없으면 기존 승인 저널을 통해 승인을 요청하고 거부 상태로 남습니다. 요청은 결코 승인이 아닙니다. 그다음 대상 fence 아래에서 배타적인 compare-and-set 진행 중 청구를 하나 확보하고 보류 개정을 다시 읽습니다. 따라서 청구와 디스패치 사이에 다시 발행된 보류는 오래된 상태로 판정되고, 동시 복구에서도 공급자는 정확히 한 번만 호출되며 경쟁에서 밀린 호출자는 보류를 다시 발행하지 않고 미확정 상태로 남습니다. 실행기가 자신의 논리 대상 잠금 안에서 안전장치 번들을 확정하므로, Workflow는 운영 디스패치가 보존한 확정 번들을 결속합니다. 보존은 자신의 공급자 호출을 명시하고 수명주기에 결속된 증적을 반환한 실행에만 적용되므로 거부되었거나 중복이거나 결과를 알 수 없는 실행은 그 번들을 제공하지 못하며, 번들이 없으면 시도는 효과를 주장하지 못하고 보류가 그대로 유지됩니다. 공급자 결과를 알 수 없는 디스패치는 의심 상태로 남아 보류를 유지하며, 새 디스패치가 아니라 이후 공급자 조정으로만 해소됩니다. 실행기 및 공급자 신원과 분리된 독립적인 권위 관측이 내용 주소 기반 완료 주장을 생성하고, 새 세대는 이전 주장을 원자적으로 대체합니다. 승인이 보호하는 보류 해제는 정확한 최신 성공 주장만 사용하며, 그 증적은 해제 이전에 알 수 있는 신원으로 색인한 변경 불가 조회 레코드에 기록합니다. 최종 처리는 Process 이벤트와 Saga 감사를 위한 완료 아웃박스를 준비하고, 정확한 완료 다이제스트와 함께 개정 번호 compare-and-set으로 Process 전이를 커밋한 뒤 아웃박스를 배출합니다. 보류 해제, Process compare-and-set, Saga 전달 사이의 비정상 종료는 영구 조회 레코드와 커밋된 완료 다이제스트로 복구하며, 재디스패치나 재해제를 하지 않습니다. 복구는 영구 저장된 보류가 동일한 해제 증적, 해제된 개정, fencing 세대, Process, 소비된 허용 판정을 여전히 증명하는지 검증하고 그 해제가 주장을 소비한 시점을 기준으로 최종 처리하므로, 뒤늦은 복구도 종결되는 반면 일치하지 않거나 다시 발행되었거나 철회된 계보는 실패 시 차단됩니다. 운영 보상 재개 호출자는 자신의 보류 확인보다 먼저 이 복구를 실행합니다. 해제된 보류는 보류 기반 복구 분기에서 보이지 않기 때문입니다. 복구가 보류를 해제했지만 전이를 커밋하지 못한 Process는 임의의 지연 이후 다음 재개에서 수리되고 Saga 전달도 함께 배출되므로, Process가 자신이 해제된 근거인 복구 완료 밖에서 종결되지 않습니다. 관측자 또는 관측 수집 결속이 없으면 조용한 미검증 효과가 아니라 이름이 부여된 `observer_unavailable` 준비 상태 결과로 보고하므로, 마무리되지 않은 배포가 증거 부재처럼 보이지 않고 드러납니다.

[`recovery_attempt.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/recovery_attempt.py)는 시도 신원, 배타적 사전 디스패치 청구, 별도 승인과 안전조건 근거, 안정 멱등성, 내용 주소 검증을 제공합니다. [`recovery_effect_claim.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/recovery_effect_claim.py)는 권위 있는 외부 검증, 신원 분리, 단조 주장, 대체를 제공합니다. [`recovery_terminalization.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/recovery_terminalization.py)는 변경 불가 증적 조회, 독립 Process/Saga outbox 전달, 정확한 최종 보호, 복원 항목 검증을 제공합니다.
[`recovery_effect_ingress.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/recovery_effect_ingress.py)는 Huginn이 정규화하고 Heimdall이 자신이 소유한 `object.recovery-effect-observation` 토픽으로 범위를 제한해 중계한 독립 사후 효과 관측만 받습니다. 수집 지점은 버전, 버스 인증 생산자, 신뢰된 외부 observer 신원, 시도와 대상, 공급자 증적, 효과와 봉투 digest, 신선도, 최종 watermark, containment를 검증합니다. 첫 권위 기록이 승리하고 동일 재전송은 중복이며 다른 후속 기록은 충돌입니다. 영속화 뒤에도 복구 경로가 신원 분리, 최종성, 허용 판정을 다시 검증합니다.
[`hold_dispatch_fence.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/executor/hold_dispatch_fence.py)는 Core 구현을 가져오지 않는 Isolated 실행기 동등 검사와 함께 논리 대상 잠금 안에서 활성, malformed, 읽을 수 없는 보류에 대한 forward 디스패치를 fence합니다.

업스트림 headless 런타임과 운영 Operator API는 shared 영속 상태 저장소에 `StateStoreWorkflowOutcomeLedger`를 연결합니다. 강제 적용 Action 신원이 `ResponseOutcome`과 일치할 때만 증적을 기록하고 성공에는 독립 효과 근거도 필요하며, 해석기는 정확한 제안, Process, 단계 계보를 사용합니다. Shadow, unknown, 누락, 불일치, 채점 불가 결과는 Process를 진행시키지 못합니다.

`StateStoreAutomationHoldLedger`는 recovery-incomplete Process가 종료되기 전에 대상 digest 보류를 기록합니다. 일반 mutation은 활성, 실패, malformed 보류 읽기에서 거부되며 정확히 승인된 복구 계보만 사람 승인 상한으로 안전성 파이프라인에 재진입합니다. 모든 보상에는 독립 효과 근거가 필요합니다. 승인된 release만 보류를 지우고 복구 소유 `compensated` 전이를 허용하며, 남거나 새로 발행된 보류는 `recovery_incomplete`로 닫히고 이전 Process가 해제할 수 없습니다.

`OntologyFunctionGateEvaluator`는 정확한 프로세스 대상에 대해 `OntologyGateReader`로
`gate_ref: ontology-function:<function>`을 해석합니다. 이 게이트는 해당 함수의 완전하고 영수증이 있는
판독이며 나이가 설정된 양수 최대값 이내일 때만 열립니다. 판독이 없거나 불완전하거나 오래되었거나
미래 시각이거나 함수가 다르거나 영수증이 없으면 닫힌 채로 유지합니다. 열린 게이트가 공유 근거 승인을
여전히 요구하도록 `AdmittedWorkflowGuardEvaluator`로 감쌉니다. 판독은 실행 권한을 주지 않습니다.
`RegistryOntologyGateReader`는 온톨로지 함수 registry로 reader를 구현하며([판단 함수](../architecture/operating-ontology-platform-ko.md#판단-함수)), coordinator는 설치 환경이 reader를 제공할 때만 이 평가기를 구성합니다. 카탈로그는 이를 사용하는 shadow 워크플로우 2개(`blast-radius-gated-service-restart`, `change-risk-gated-scale-in`)를 제공하며 reader가 없으면 닫힌 채로 유지됩니다. 기본 런타임은 `OntologyBlastRadiusEvidenceReader`, `OntologyChangeRiskEvidenceReader`를 온톨로지 인스턴스 그래프와 provider가 관측한 변경 피드에 연결하지만, `<게이트 구성>`에 구성된 게이트에 대해서만 연결합니다. Python 버전은 blast-radius와 change-risk 게이트를 구성했습니다. 비용 지연은 게이트가 없는 순위 신호입니다. 비용 임계값은 배포 통화로 정하는 비즈니스 결정이며 FinOps가 담당할 예정입니다. 각 reader는 잘렸거나 오래되었거나 합성이거나 충돌하거나 관측되지 않은 근거를 불완전으로 표시하고, 판단 함수는 그 경우 게이트를 닫습니다. 설계는 실행 권한을 넓히지 않으면서 `ObjectSetWorkflowInput`, `ForEachObjectSetRunner`, 영수증 연결 `${step.<id>.output.<field>}` 치환, `evaluate_ontology_decision_branch`, `OntologyConditionTriggerEvaluator`, `OntologyOwnershipApprovalResolver`, 그리고 Wave 5 타겟/스코프 락·승인권자 브리핑·기권 복구 계획을 결합하는 `OntologyAwareWorkflowRuntime`을 추가합니다.

`ChangeWindowWorkflowGuardEvaluator`는 정확한 프로세스 대상과 evaluation 시간으로
`gate_ref: change-window.active`를 해석합니다. 다른 참조는 기존 가드 평가기에 delegate하므로
architecture-review 운영 게이트는 그대로 유지됩니다. 가드 해석은 실패 시 차단입니다: 오래된 평가 시점,
예외를 던지거나 사용할 수 없는 평가기, 불리언이 아닌 결과는 각각 단계를 차단하고 범위가 제한된
`guard_error`를 기록하며, 깨끗한 정책 차단은 `guard_error`를 null로 유지합니다.
리터럴 불리언 `true`만 작업 흐름 게이트를 열 수 있으며, 그 밖의 참으로 평가되는 값은 차단합니다.
게이트를 여는 것은 긍정적 결정이므로, 조건을 충족한 게이트에는 해당 게이트 참조와 프로세스
계보에 정확히 연결된 최신 공유 의사 결정 핵심 근거 승인 결과가 추가로 필요합니다. 승인
프로바이더가 연결되지 않았거나 승인 결과가 일치하지 않으면 게이트는 닫힌 상태로 유지됩니다.
런타임은 온톨로지 저장소가 구성되지 않은 경우를 포함하여 모든 운영 게이트 평가기를 이 승인
검사로 감쌉니다. 승인 요청, 근거 읽기, 병렬 분기, 대기 또는 결정 단계에서 부수 효과를
만들거나 진행하기 전에 게이트를 평가합니다.

지속된 단계 결과를 수락할 때도 같은 규칙을 적용합니다. `StateStoreWorkflowOutcomeLedger`는
관측된 모든 결과를 계속 기록하지만, 해당 기록과 프로세스 계보에 정확히 일치하는 최신 승인
결과가 있을 때만 증적을 검증된 성공으로 처리합니다. 승인 결과가 없으면 `verify`는 false를
반환하고 `resolve`는 프로세스를 진행시키는 대신 증적을 거부합니다.

적용 모드의 필요한 승인 수도 의사 결정 핵심 근거입니다. 실행기는 승인 단계를 완료로 기록하기
전에 영속 프로세스, 단계, 시도, 개정 번호, 요청자, 필요한 승인 수, 자체 승인 규칙 및 결정 집합을
하나의 승인 요청에 연결합니다. 승인 결과가 없거나 거부되거나 사용할 수 없으면 단계를
명시적으로 실패 처리하며 프로세스를 진행할 수 없습니다.

Shipped `planned-vm-start-change`
작업 흐름은 활성 구간, Owner 필요한 승인 수, `ops.start-vm`, 독립 결과 검증, 변경 요약,
`ops.deallocate-vm` 보상의 재사용 가능한 전체 pattern을 보여 줍니다. Versioned 작업 흐름
design이 이 ActionType들을 pin하며 런타임에서 arbitrary 변경을 선택하는 방식은 의도적으로
지원하지 않습니다.

> **미구현:** 이 절의 공개 실행, 재개, 취소, 재시도 경로를 제공하는 서비스는 없습니다.

공개 작업 흐름 실행 경로는 declared 매개변수 substitution에만 맥락을 사용합니다.
`requester.principal`은 항상 인증된 운영자로 교체하고 호출자가 제공한 `approval.*`,
`action.*`, `compensation.*`, `decision.*`, `parallel.*`, `requester.*`, `wait.*` 키는
거부합니다. 이 이름 공간은 서버가 소유한 프로세스 근거입니다. 공개 요청은 필요한 승인 수,
액션 성공, 복구 또는 control-step 진행 상황을 만들 수 없습니다.

새 `process.created` 이벤트는 해당 프로세스를 정확히 재개하는 데 필요한 최소 서버가 소유한
묶음을 포함합니다. Original 트리거 시간과 모드, `requester.principal`, 작업 흐름 매개변수
템플릿에서 참조한 맥락 키만 기록합니다. `x-fdai-redact` 인자에 사용되는 값은 제외하고
묶음을 불완전한으로 표시하므로 시크릿을 저장하는 대신 재개를 차단합니다.
`POST /workflows/{process_id}/resume`은 요청 본문을 허용하지 않습니다. 경로는 프로세스 스냅샷과
creation 이벤트를 다시 읽고 작업 흐름 이름 및 버전과 derived 프로세스 id를 검증한 뒤 original 대상,
상관관계, 트리거, 모드, safe 맥락을 재사용합니다. 기여자는 shadow 프로세스를 재개할 수
있습니다. 강제 적용 프로세스에는 계속 Owner와 현재 작업 흐름 강제 적용 허용 목록이 필요합니다. 근거가
누락된, 이전 방식, malformed, 민감정보가 제거된, version-mismatched 또는 identity-mismatched 상태이면 타입이 지정된 충돌을
반환하고 단계를 전달하지 않습니다.

`POST /workflows/{process_id}/cancel`도 요청 본문을 허용하지 않으며 같은 영속 묶음을
해석합니다. 기여자는 shadow 프로세스를 취소할 수 있고 강제 적용 프로세스에는 Owner가
필요합니다. 이 명령은 프로세스가 `pending` 또는 `waiting`일 때만
`process.cancellation-requested`를 기록합니다. `running` 프로세스는 in-flight 디스패처가 idle이라고
가정할 수 없으므로 `process_not_at_safe_boundary`를 반환합니다. Waiting 액션은 먼저 권위 있는
결과를 조정합니다. 실행기는 모든 새 단계를 차단하고 검증된 applied 단계는 기존 reverse
보상 경로로 진입합니다. Waiting 승인은 영속 Var 상태와 모든 HIL 자리를 닫으므로 늦은
승인이 취소된 프로세스를 되살릴 수 없습니다. Applied 단계가 없는 취소는 `cancelled`로
종료하고 applied 단계 이후 검증된 복구는 `compensated`로 종료합니다.

액션 전달 및 단계 저널 신원은 명시적인 긍정 `attempt`를 포함하며 호환성
기본값은 `1`입니다. `STEP_STARTED`, `ACTION_DISPATCHED`, 가지, waiting, 완료, 실패,
최종, 감사 id는 시도를 포함하고 `WorkflowActionDispatcher`는 타입이 지정된 제안 멱등성
키에 이를 사용합니다. 따라서 두 시도가 하나의 이벤트 또는 제안으로 합쳐지지 않습니다.
디스패처가 강제 적용 액션을 게시하기 전에 복제본은 시도 범위의 `action.dispatch-claimed`
lease를 기록하고, 그 claim이 현재 claim인 동안에만 게시합니다. 게시한 뒤에는 반환된 참조로 단일
영속 `ACTION_DISPATCHED` 레코드를 기록합니다. claim을 잃은 복제본은 게시하기 전에 멈춥니다.
claim 보유자가 게시 후 기록 전에 중단되면 lease가 만료된 뒤의 재전달이 같은 시도 범위 멱등성
키로 다시 게시하며, 저널은 해당 Process 단계 시도에 대해 정방향 디스패치 레코드를 여전히 하나만
허용합니다. 디스패치 레코드가 없는 claim은 이미 게시되었을 수 있으므로 재시도를 차단합니다.

`POST /workflows/{process_id}/retry`는 `failed` 상태에서 새 시도를 시작하거나 최종 사유가
`approval_timed_out`인 경우에만 `timed_out` 상태에서 시작하며 본문을 받지 않습니다. 최종
시도에는 허용 목록에 포함된 effect-free 사유가 있어야 하며 액션 전달, 취소,
보상 근거가 없어야 합니다. Approval 근거는 최종 `approval_rejected` 또는
`approval_timed_out`에만 허용됩니다. 디스패처 exception은 로컬 전달 이벤트가 없어도
모호한하므로 `retry_requires_recovery`를 반환합니다. Shadow 재시도에는 기여자가 필요하고
강제 적용 재시도에는 Owner와 현재 강제 적용 허용 목록이 필요합니다. 서버가 소유한 시도 한도의
기본값은 3이며 호출자가 높일 수 없습니다.

작업 흐름 승인 상태와 HIL 자리 신원은 프로세스, 단계, 시도에 연결됩니다. 시도 1은 기존 영속 기록을 위해 이전 방식 키를 유지하고 이후 시도는 서로 다른 키를 사용합니다. 한 명의 거절은 전체 승인 시도를 최종으로 만들고 모든 형제 자리를
닫으므로 late 승인이 거절과 경쟁할 수 없습니다. `approval_rejected` 또는 `approval_timed_out` 뒤 범위가 제한된 재시도는 새 시도용 fresh 자리만 만듭니다. 형제 보류 종결이 중단되어도 최종 작업 흐름 CAS가
권위 있는하므로 큐는 stale 또는 만료된 자리를 숨기고 다음 프로바이더 읽기가 physical 보류 상태를 복구합니다. 취소와 시간 초과는 exact 시도를 닫고 거절, 취소, 시간 초과는 서로를 덮어쓰지 않습니다. 작업 흐름 프로바이더가 시간
초과 terminalization을 소유하며 범용 HIL 만료 워커는 작업 흐름 자리를 건너뜁니다. Approval 결정은 영속 기한 전에만 수락됩니다. Late 결정이 먼저 개정 번호를 변경하면 실행기는 해당 시도를 다시 읽고 시간 초과 CAS를
재시도하므로 기한 뒤 완성된 필요한 승인 수가 프로세스를 진행시키지 못합니다. 기한 전에 완성된 필요한 승인 수는 프로세스 조정이 나중에 재개되어도 유효합니다. 콜백과 대화 승인 표면은 no-self-approval을 위해 정규화된 principal을 비교합니다.
Approval 점유 CAS 재시도는 fixed contention 한계 대신 변경할 수 없는 자리 필요한 승인 수에 따라 확장됩니다.

승인 자리 결정의 소유자는 작업 흐름 승인 레지스트리 **뿐** 입니다. `fdai.hil.decisions`에 게시된 영속 결정 레코드는 park의
`decision_route`로 라우팅합니다. `workflow` park는 레지스트리를 통해 기록하고, `action` park만 HIL 코디네이터로 재개하며 이
경로만이 실행기에 도달할 수 있습니다. 슬롯을 코디네이터로 보내면 필요한 승인 수 집계, 중복 승인자 거부, 요청자 자기 승인 거부를
우회하게 되므로, 이제 레지스트리 자체가 `no_self_approval`이 설정된 상태에서 정규화된 principal이 기록된
`requester_principal`과 같은 결정을 거부합니다. 이 거부는 Operator 콜백, 재생된 결정 이벤트, 콘솔 도구에 동일하게 적용됩니다.
소비자는 `approve` 또는 `reject` 값만 라우팅하고 다른 값은 라우팅 전에 dead-letter로 보내며, HIL 코디네이터도 park를 읽기 전에
approve, reject, timeout 외의 결정을 거부합니다. 브로커 메시지는 전달 수단일 뿐 권한이 아닙니다. Operator는 대기 중인 park를
잠그고 검증하는 같은 트랜잭션에서 영속 결정 영수증을 기록한 뒤에 게시합니다. 소비자는 라우트를 읽기 전에 이 영수증이 같은 승인,
park 멱등 키, 영수증 참조, 결정, 승인자, 사유, 결정 시각, 개발 증명을 기록하고 있는지 확인합니다. 영수증이 없거나 내용이 다르면
park, 승인 자리, 실행기를 건드리지 않고 메시지를 dead-letter로 보냅니다. 저장소 오류는 거부가 아닙니다. 소비자는 읽기를 잠시
재시도하고, 저장소를 계속 읽을 수 없으면 메시지를 확인 처리하지 않은 채 소비자를 실패시키므로 브로커가 재시작 후 메시지를 다시
전달합니다. Owner 전용 개발 park는 승인을 허용할 때 같은 영수증을 다시 읽습니다.

작업 흐름 감사는 각 ActionType의 `x-fdai-redact` 경로를 사용합니다. 민감정보가 제거된 필드는 `[REDACTED]`로 표시되며 프로세스
저널에 들어가지 않습니다. 작업 흐름 런타임에는 시크릿 보관 프로바이더가 없으므로 resolved params에 민감정보가 제거된 필드가 있는
강제 적용 액션은 타입이 지정된 전달 전에 실패합니다. Secret-bearing 작업 흐름 단계는 값을 감사 또는 재생 상태에 저장하지 않고
공급할 전용 보관 경계가 생길 때까지 사용 불가 상태를 유지합니다.

ChangeWindow 평가는 온톨로지 vocabulary를 따릅니다. `reviewed`와 `active`는 effective 상태이고 `allow`, `maintenance`,
`emergency`는 게이트를 허용하며 `freeze`, `quiet`는 차단합니다. Malformed, out-of-range, 잘린 근거는 계속 차단됩니다.

복구는 집중된 `recovery_coordinator_*` 단계 모듈과 [`workflow_action_outcome.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/workflow_action_outcome.py)로 구성하므로 어떤 모듈도 두 단계 이상을
소유하지 않습니다. 경로 순서에 대한 권위 있는 기술은 [`recovery_coordinator.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/recovery_coordinator.py)가 계속 유지하며, 각 단계 모듈은 증적과 협업
seam만 보유하고 실행, 승인, 효과 검증 권한은 어느 것도 부여하지 않습니다.

## 6. 거버넌스

- **Shadow-first.** 모든 워크플로는 `default_mode: shadow` 로 출시된다: 각 스텝을
  변경 없이 judge-and-log 한다. 강제 적용 전환은 고정된 시나리오 세트에서
  워크플로의 `promotion_gate` 를 측정하는 명시적, 별도 리뷰된 거버넌스 PR 이다.
- **HIL 은 Var 통해, 감사 은 Saga 통해.** `ActionType` 이 HIL 로 라우팅되는
  스텝은 승인자 principal (Var) 을 거친다; 모든 최종 결과는 Saga 가 감사
  한다. 프로세스 자동화는 새 승인 이나 감사 표면을 추가하지 않는다.
- **Human 재정의 적용.** 스텝을 게이트 하는 룰에 대한 오퍼레이터 재정의 는
  재정의 스코프에서 그 스텝의 실행을 억제하며, 평가기 는 무엇을 했을지
  계속 기록해 발견 루프에 공급한다.
- **주입에 의한 포크 커스터마이즈.** 포크 는 자기 카탈로그 루트 아래 자기
  워크플로를 추가하고 동일 로더 경계 을 통해 등록한다; `core/` 를 편집하지 않는다.

### 6.1 승인자 할당(승인자 배정)

HIL 로 라우팅되는 워크플로 스텝은 "누가 승인하고, 어떻게 도달하는가"에 대한 구체적
답이 필요하다. 프로세스 자동화는 새 승인 표면을 추가하지 않는다;
[`WorkflowApprovalPlanner`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/workflow/approval.rs) 를 통해
워크플로를 기존 HIL 기계장치에 연결한다.

`Workflow` 가 주어지면 플래너는 규칙 기반, 읽기 전용 `ApprovalPlan` 을 만든다 -
스텝마다 하나의 `StepApproval`:

- **게이트인가?** 스텝의 `ActionType` `ceiling_by_tier` 에 `enforce_hil` 티어가
  하나라도 있거나 `prod_downgrade` 가 `enforce_hil` 로 collapse 하면 승인 게이트다.
  이는 risk-gate 가 쓰는 것과 동일한 정본 다; 플래너는 두 번째 규칙을
  만들지 않는다.
- **누가 승인하나요?** 필요한 사람 역할은 HIL 티어 전반의 최상위 `min_role`이며, RBAC
  [`GroupMapping`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/rbac/resolver.rs)을 통해 `aw-approvers` 또는 `aw-owners`로 해석합니다. 일반 승인 단계는 자기 승인 차단을 유지합니다.
  명시적으로 선택한 full-authority 개발 프로필은 신뢰할 수 있는 최신 연결이 정확한 작업 흐름 버전, 단계, 원래 역할, 필요한 승인 수, 자기 승인 차단 값과 일치할 때만 ActionType 및 명시적 승인 단계에 Owner, 실제 필요한 승인 수 1, 동일 인물 승인을 적용할 수 있습니다.
  감사에는 원래 요구 사항을 보존하며 연결이 없거나 일치하지 않으면 프로필 사용을 차단합니다. 타입이 지정된 레코드는 공개 계약 모델 facade를 사용하며 다이제스트 도우미는 권한을 부여하지 않습니다.
- **어떻게 도달하나?** A1 `hil_approval` 경로는
  [`HilChannel`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/hil_channel.rs)
  경계를 통해 전송할 수 있습니다. Teams 봇 전송과 별도로 인증된 콜백은
  [Slack의 발신 전용 Block Kit 게시](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/chatops/slack_adapter.rs)와
  다릅니다. [실패 시 차단하는 연결](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/chatops/slack_binding.rs)이
  Slack 어댑터를 선택합니다. Slack의 `poll`은 보류 상태로 남으며 로컬 게시나 증적만으로 작업 흐름 승인이
  완료되지 않습니다. 영속 재게시 조정과 브라우저 행위자 결합은
  [채널과 알림](../interfaces/channels-and-notifications-ko.md)의 남은 작업입니다.
  이메일은 발신 전용 경보 경로이며 A1 승인 응답 경로가 아닙니다.

알림 경로를 사용할 수 없으면 해당 경로가 필요한 작업 흐름과 인시던트 경로만
권한이 낮아집니다. 런타임은 공백을 보고하고 unrelated 읽기, 거부, 큐 및 shadow 경로를
유지하며 누락된 채널을 delivered 승인 또는 successful 알림으로 처리하지 않습니다.

플랜은 역할 및 채널 배정을 제공합니다. 적용 모드에서는 승인 프로바이더가
공유 영속 StateStore에 필요한 승인 수 인원별 HIL 자리를 보류합니다. 개정 번호 compare-and-set은
증적 변환 결과보다 먼저 정확한 프로세스, 단계, 필수 역할, 정규화된 principal,
결정, 증적, 시간을 Var 감사 항목과 함께 기록합니다. 서명된 콜백과
`approve_hil`은 필수 역할 및 no-self-approval을 다시 검사합니다. 대소문자를 구분하지
않는 동일 principal은 두 자리를 점유할 수 없습니다. 증적 변환 결과가 중단되어도
프로세스는 권위 있는 결정에서 재개할 수 있습니다. Headless 런타임과 운영
Operator API가 이 프로바이더를 연결하며 interactive 로컬 적용 모드는 영속 데이터베이스와
Azure 이벤트 전송 계층도 요구합니다. 구체적인 on-call OID와 채널 카드는 기존
[`HilResumeCoordinator`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/hil_resume/coordinator.rs) 및
[`OnCallResolver`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/oncall/resolver.rs) 통합으로 남으며 두 번째
승인 권한은 추가되지 않습니다.

## 7. 로더와 CI 검증

[`load_workflow_catalog`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/workflow.rs) 는 순수
I/O + 검증이며, `ActionType` 및 ObjectType 로더를 미러한다. 실패 시 차단 다: 어느
파일의 어느 이슈든 모든 파일의 모든 이슈를 담은 하나의 집계 에러를 raise 한다.
각 `action_type_ref` 와 `compensated_by` 를 `ActionType` 카탈로그에 대해, 각
`guard_rule_ref` 를 룰 카탈로그에 대해 cross-reference 하며, 업스트림
shadow-default 정책을 강제한다. 엔트리 포인트는 시작 시 카탈로그를 로드하므로
malformed 워크플로는 첫 전달 가 아니라 부팅을 막는다.

### 7.1 공유 검증 소유자 설계

`Workflow` 모델, 워크플로 enum, 트리거 레지스트리, `PromotionGate`, JSON 스키마,
순수 `load_workflow_from_mapping` 검증기는
[`fdai_service_contracts.workflow_catalog`](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/contracts/fdai-contracts/src/migrated/workflow_catalog)
에 둡니다. Core는 파일 시스템 카탈로그 로더와 YAML 어휘 로더를 유지하고, 기존 모듈에서
이동된 클래스를 다시 내보내 객체 동일성을 보존합니다. Operator는 공유 패키지만 가져오며
Core를 가져오지 않습니다.

Core는 기존 워크플로 팔레트 및 카탈로그 변환 결과 옆에 리비전으로 고정된 검증 컨텍스트
변환 결과 `operator-projection:workflow:workflow.validation-context` 하나를 물질화합니다.
이 변환 결과는 게시된 초안을 검증하는 데 쓰는 ActionType 이름, 룰 id, signal-type
레지스트리, workflow-trigger-event 레지스트리, 스키마 버전, 카탈로그 다이제스트를 담습니다.

**비평.** Operator 전용 모델이나 스키마 사본을 하나 더 만들면 Console에서 통과한 초안을
Core가 나중에 거부할 수 있습니다. Operator가 Core를 가져오면 독립 서비스 경계도 깨집니다.
일반 materialized projection 읽기도 충분하지 않습니다. 검증은 게시된 초안에서 계산되며
초안별 사전 생성 변환 결과를 요구해서는 안 됩니다.

**개정.** `POST /workflows/validate`는 전용 Operator 읽기 처리기입니다. 범위가 제한된 JSON
객체를 파싱하고, 검증 컨텍스트 변환 결과를 읽고, 공유 검증기를 실행한 뒤 카탈로그 로더와
같은 `valid`, `issues`, `yaml_preview` 계약을 반환합니다. 검증 컨텍스트가 없거나 오래되었거나
읽을 수 없으면 `200`과 `valid: false`, `validation_context_*` 이슈를 반환하여 Console의
저장 기능을 비활성 상태로 유지합니다. 잘못된 요청 본문은 계속 `4xx`입니다. 이 라우트는
상태를 쓰지 않고 권한을 부여하지 않습니다.

## 8. 저작 표면 (콘솔 workflow-builder)

오퍼레이터는 YAML 을 기억으로 손수 쓰는 것도, 여러 섹션짜리 폼을 채우는 것도
아니라 콘솔의 **workflow-builder** 뷰를 통해 사용자 정의 비즈니스 프로세스를
저작합니다. 이 표면은 범위가 제한된 authoring 계약을 사용합니다. 검증, 미리보기 및
시각화를 수행하며 명시적 save 는 principal 소유 비공개 `draft` 만 만듭니다.
Publish, 연결, 활성화 및 실행 은 별도로 검토되는 경로로 유지됩니다.

단계 editor와 기타 authoring 그룹은 데이터 카드가 아닌 structural 패널입니다. Drill-down 목적지가
없으므로 editor 또는 섹션 의미 규칙을 사용하며, 데이터 카드는 소유 상세 또는 근거 화면으로
연결되는 요약에만 사용합니다.

보기에는 두 가지 모드가 있습니다. 기본 모드는 **읽기 전용 게시 정의 작업 영역**입니다.
권위 있는 출처와 리비전 다음에 선택한 워크플로 사실 4개, 소유권 및 필터 컨트롤,
카탈로그 레일, 순서가 지정된 계약 경로, 안전 검사기, 원본 카탈로그 YAML 펼침 영역,
사용자 범위 실행 이력을 배치합니다. 사실 4개는 작성된 승인 단계와 HIL이 적용되는
ActionType을 따로 세며, 고정된 검증 결과가 아니라 검토된 카탈로그 상태나 정의 수명 주기를
보고합니다. 텍스트, ActionType 범주, 단계 종류 필터는 표시만 좁힙니다. 계약 경로는 읽기
쉬운 일정(카탈로그 일정은 UTC로 실행), 병렬 분기, 결정 결과, 실패 및 보상 경로를 보여
줍니다. 작업 단계의 검사기는 실제 적용 상태로 연결되고, 실행 이력은 각 Process를 저널로
연결하며 시작 컨트롤은 제공하지 않습니다. 선택적인 사용자 정의 및 Python 작업 기능을
사용할 수 없어도 기본 제공 카탈로그는 숨기지 않습니다. 단일 **"새 워크플로 설계"**
진입점에서 대화형 디자이너를 엽니다. **"새 초안으로 복사"**는 선택한 워크플로의 shadow
복사본으로 같은 디자이너를 열며, 비공개 저장 전에 다시 검증합니다. 두 작성 모드는 URL에
반영되고(`mode=new`, `mode=python`), 선택은 브라우저 기록을 제자리에서 갱신하므로
뒤로 가기로 필터를 잃지 않고 이전 선택을 복원합니다.

### 8.1 대화형 디자이너

디자이너는 폼이 아니라 **오퍼레이터와 함께 워크플로를 공동 설계하는 채팅**입니다.
규칙 기반 인터뷰 엔진은 평문 질문, 이해한 내용의 재진술, 옵션 칩을 제공하며 `ActionType`
팔레트 밖의 변경을 만들지 않습니다. 자유 텍스트의 의미는 서버가 소유하고 검증한 의미
판단에서만 오며 텍스트 전용 브라우저 호출은 어휘 기반 대체 경로를 사용하지 않습니다
([`workflow-builder.chat.ts`](../../../console/src/routes/workflow-builder.chat.ts)).

엔진은 고정된 단계 집합
(`welcome -> need_action -> need_trigger -> confirm_plan -> offer_extra ->
confirm_safety -> confirm_name -> 준비된`) 을 걷고, 각 턴마다 봇 메시지 하나를
반환합니다. 지금 이해한 바의 짧은 설명, 다음 질문, 그리고 값이 엔진으로 다시
echo 되는 클릭 가능한 **옵션 칩**입니다. 설계 속성은 다음과 같습니다.

- welcome 턴은 **작동 예시**를 텍스트로 보여 주어(예: "매주 DR 장애 조치를
  리허설합니다") 오퍼레이터가 어떤 종류의 프로세스를 표현할 수 있는지 알게 합니다.
  입력한 텍스트는 워크플로 설명으로 보관하며 `ActionType`이나 트리거를 선택하지 않습니다.
- 디자이너가 작업을 묻는 동안 **검색 가능한 ActionType 선택기**가 검토된 전체 팔레트를
  범주, 롤백 계약, HIL 단계, 되돌릴 수 없음 여부와 함께 보여 줍니다. 검색과 범주 필터는
  표시만 좁히며, 오퍼레이터가 항목을 클릭하기 전에는 아무것도 선택되지 않습니다.
- 인터뷰 질문, 칩, 신호 레이블은 영어 대체 경로가 있는 경로 메시지 카탈로그에서 오며,
  ActionType 이름, 신호 유형, 생성된 설명은 정본 기계 값으로 유지됩니다.
- 검증된 의미 워크플로 판단은 [`suggestDraftFromJudgment`](../../../console/src/routes/workflow-builder.intent.ts)를
  통해 정확한 trigger와 `ActionType` 식별자를 미리 채울 수 있습니다. `0.75` 이상의
  confidence, 모호하지 않은 결과, `execution_authority=false`가 필요하며 알 수 없거나 중복된
  식별자는 인터뷰에서 채울 필드로 남습니다.
- 각 답변 뒤 엔진은 **이해한 바를 다시 서술**한다 - 한 문장 "when -> do" 로 -
  그리고 `offer_extra` 에서 추가 스텝 (다른 액션, 가드, 알림) 을 오퍼레이터가
  수락하거나 거절하는 칩으로 제안한다;
- 추론된 액션 및 트리거 는 명시적 `confirm_plan` 턴 없이는 진행되지 않습니다.
  범위가 제한된 제안 보다 많은 3개 초과 액션 이 일치하면 확인 에서 추가
  액션 이 생략되었음을 알립니다.
- `confirm_safety` 는 실패 시 차단 행동, shadow 자세 및 실제 적용 기준값 를
  보여줍니다. Operator 는 작업 흐름 이름을 정하기 전에 `anti_scope` 경계 를 기록할
  수 있습니다.
- 워크플로 이름은 목표에서 **자동 제안** (snake_case id) 되고 한 턴에
  확정되므로, 오퍼레이터가 식별자를 지어낼 필요가 없다.

`ready` 단계에서 UI
([`workflow-builder.chatpanel.tsx`](../../../console/src/routes/workflow-builder.chatpanel.tsx))
는 누적된 초안에 기존 validate + 미리 보기 경로를 실행하고, 채팅 안에 인라인으로
렌더한다:

- **인라인 플로우 맵 시각화** (`when -> do -> ... -> done`) 는 워크플로를
  오퍼레이터가
  [`mocks/ui/workflow-builder.html`](../../../mocks/ui/workflow-builder.html)
  에서 익힌 노드 체인으로 그려, 프로세스가 실제로 어떻게 동작할지 채팅이
  보여준다;
- **정본 YAML** 을 복사 가능한 코드 블록으로, "내가 생성한 워크플로가
  여기 있다" 로 제시한다;
- **분리된 검증 및 이력 결과**를 보여줍니다. `POST /workflows/validate`는 구조와 카탈로그
  참조만 검사하고, 인증된 사용자 범위 Process 변환 결과는 일치하는 영속 비합성 과거 기록을
  최대 20개까지 요약하여 정확한 대상과 관측된 워크플로 상태를 보고합니다. 어느 결과도 실제
  기반 환경 변경을 예측하거나 권한을 부여하지 않습니다.
- 확인 과 함께 `POST /workflows/definitions` 를 호출하는 명시적 **Save
  비공개 초안** 액션 은 비공개 `draft` 를 만듭니다. 저장된 정의 은 실행할
  수 없고 Operations 에 나타나지 않습니다.
- 접을 수 있는 **편집 검증된 초안** 표면에서 액션 단계 을 편집할 수 있습니다.
  ActionType 교체, 삽입, 제거, 순서 변경, 단계 id, 가드 및 복구 참조, 기본 요소
  매개변수, 트리거 메타데이터, anti-scope 및 실제 적용 기준값 를 지원합니다. 편집하면
  이전 save 결과가 무효화되고 짧은 debounce 후 동일한 서버 structural 검증 을
  다시 실행합니다.
- 크기가 제한된 `sessionStorage` 에서 탭 범위 초안 를 복구합니다. 방어적 decoder 는
  malformed 또는 oversized 기록 를 신뢰할 수 없는 초안 로 로드하지 않고 폐기합니다.
  **새 초안 시작**은 탭 세션을 명시적으로 폐기합니다.
- git-native 다음 단계: 갱신 가능한 GitHub App 자격 증명 공급자를 사용해 YAML을
  `rule-catalog/workflows/<name>.yaml`로 복사하고 멱등적인 교정 PR을 엽니다.

추가 단계 제안은 명시한 목표에서 일치한 액션 과 communication 후속 조치 으로
제한됩니다. 빌더 는 모든 ActionType category 를 보여 주기 위해 무관한 변경 으로
제안 행을 채우지 않습니다.

엔진의 순수·무상태 조각은 각기 하나의 변경 축을 갖고 DOM 없이 단위 테스트
가능하도록 형제 모듈로 분리되어 있다: 칩 / 폼-슬롯 빌더와 옵션 토큰 문법
([`workflow-builder.chat.builders.ts`](../../../console/src/routes/workflow-builder.chat.builders.ts)),
인라인 마크다운 토크나이저
([`workflow-builder.richtext.ts`](../../../console/src/routes/workflow-builder.richtext.ts)),
플로우 맵 파생
([`workflow-builder.viz.ts`](../../../console/src/routes/workflow-builder.viz.ts)).
오퍼레이터가 직접 친 텍스트는 (마크다운 파서를 거치지 않고) 평문으로 echo 되며,
최신 턴의 칩만 인터랙티브해서 지난 제안이 이후 단계를 오염시킬 수 없다.

세 개의 Reader-gated Operator API 라우트가 검증 및 찾아보기를 뒷받침합니다. 모두 상태를
쓰지 않는 순수 변환 결과입니다 (참조:
[`workflow`](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/families/workflow)):

- **`GET /workflows/catalog`** - 빌트인 작업 흐름 카탈로그. 로드된 `Workflow`
  카탈로그의 읽기 전용 변환 결과 으로 각 워크플로의 전체 내용 (트리거, 단계,
  실제 적용 조건, `step_count`, 정본 YAML) 을 실어, 오퍼레이터가 새로
  작성하기 전에 콘솔이 출시 프로세스를 목록화하고 확인할 수 있게 한다.
- **`GET /workflows/action-types`** - `ActionType` 팔레트. 로드된 `ActionType`
  카탈로그의 변환 결과 (이름, category, `rollback_contract`, `irreversible`,
  `default_mode`, 그리고 상한 이 HIL 로 에스컬레이션하는 계층) 이라, 빌더가
  스텝마다 타입이 지정된 드롭다운을 제공한다. 팔레트에서 고르는 것이 스텝의
  `action_type_ref` 를 부하 시점에 해석 가능하게 만든다 - 빌더는 알 수 없는
  참조를 만들어낼 수 없다.
- **`POST /workflows/validate`** - 카탈로그 로더가 쓰는 것과 동일한
  [`load_workflow_from_mapping`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/contracts/fdai-contracts/src/migrated/workflow_catalog/loader.rs)
  (JSON 스키마 + `Workflow` pydantic 구조 불변식 + `ActionType` / 룰
  / 트리거 cross-reference) 을 실행하는 순수 함수이며, 집계된 이슈와 정본 YAML
  미리보기를 반환합니다. `operator-projection:workflow:workflow.validation-context`를 읽고,
  아무것도 변경하지 않으며 PR도 만들지 않습니다. 컨텍스트가 없거나 오래되었거나 읽을 수
  없으면 `503` 대신 `200`, `valid: false`, 명시적 이슈를 반환합니다.

카탈로그와 팔레트는 검토된 카탈로그 스냅샷에서 물질화됩니다. 초안 검증은 요청마다 공유
검증기와 영속 검증 컨텍스트 변환 결과에서 계산됩니다.

Console 은 privileged 읽기 전용 불변식을 유지합니다
([app-shape.instructions.md](../../../.github/instructions/app-shape.instructions.md)).
Palette 및 카탈로그 는 GET-only `OperatorApiClient` 를 통한 GET이고 검증 은 pure이며,
save 는 principal 소유 비공개 authoring 기록 만 씁니다. Save 경로 는 실행기
신원 를 받지 않으며 정의 을 publish, 연결, 활성화 또는 실행 할 수 없습니다.
커밋된 초안 또는 연결은 Operator 저장소 리비전을 반환하고 해당 principal 의 Mine 또는
My automations 읽기 projection 에만 표시됩니다. 기본 제공 행은 검토된 워크플로 카탈로그에서
시드되며 principal 에게는 읽기 전용으로 남습니다. 데이터베이스 트리거는 비공개 사용자 초안이 아닌
Operator 역할의 정의 삽입과 다른 principal 의 비공개 정의를 참조하는 Operator 역할의 연결을
거부합니다.
유효한 초안 는 `rule-catalog/workflows/<name>.yaml` 에 제안할 YAML 도 제공합니다.
새 카탈로그 항목 는 `shadow` 로 잠기며 강제 적용 전환은 [6절](#6-거버넌스) 의 별도
거버넌스 PR 로 유지됩니다.

### 8.2 동적 런타임 뷰

**Processes** 콘솔 경로 는 프런트엔드 에 architecture-review 로직을 넣지 않고
실행 중이거나 완료된 작업 흐름 인스턴스 를 렌더합니다. 변환 결과 경로는 다음과
같습니다.

```text
Workflow -> Process snapshot + journal -> ontology projection
         -> ontology datasource -> ReportSpec -> ViewSpec
         -> RenderedView API -> generic console widgets
```

각 산출물 는 하나의 책임을 가집니다.

- **작업 흐름** 는 실행과 컨트롤 흐름 를 선언합니다. UI 배치 을 포함하지 않습니다.
- **프로세스 스냅샷 및 저널** 은 권위 있는 변경 가능한 상태 와 이력 입니다.
- **온톨로지 변환 결과** 은 런타임 상태 에 타입이 지정된 도메인 meaning 과 링크 를 제공합니다.
- **ReportSpec** 은 변환 결과 에서 범위가 제한된 데이터셋 및 위젯 데이터 를 선택합니다.
- **ViewSpec** 은 작업 흐름 참조 를 보고 지역 및 열 구간 에 매핑합니다.
  [`rule-catalog/views/`](../../../rule-catalog/views/) 아래 catalog-as-code 입니다.
- **ViewEngine** 은 프로세스, 일치하는 ViewSpec, 보고 를 범위가 제한된 `RenderedView` 로
  해석 합니다. Reader-gated `GET /views/process` 및
  `GET /views/process/{process_id}` 가 목록 및 workflow-specific 상세 변환 결과 을
  제공합니다. `GET /views/process/{process_id}/events` 는 ViewSpec 을 등록하지 않은
  작업 흐름 를 포함한 모든 프로세스 의 권위 있는 스냅샷 및 추가 전용 이벤트
  저널 을 반환합니다.
- **범용 콘솔 렌더러** 는 승인된 위젯 vocabulary 만 지원합니다. 임의의
  온톨로지 속성 를 executable UI 또는 액션 버튼 으로 변환하지 않습니다.

**Processes** 경로는 principal 범위의 실행을 나열하고 활성, 완료 및 실패 수를 요약하며,
선택한 Process 타임라인을 가장 오래된 이벤트부터 최신 이벤트 순으로 표시합니다. 권위 있는
제어 변환 결과는 현재 Process 리비전, 추가 전용 이벤트 및 고정된 검토 Workflow 단계를
결합합니다. 대기 기한, 영속 Var 승인 역할과 리비전, 집계된 증적과 남은 필요한 승인 수, 결정 결과,
고정된 전체 분기 결합 방식의 병렬 분기 증적 및 게이트 근거 상태를 표시합니다.

이 경로는 Operator API가 인증된 역할과 현재 리비전에 허용한 재개, 취소 또는 재시도 요청만
표시합니다. 모든 `POST`는 `If-Match`와 안정적인 멱등성 키를 포함하며 워크플로
런타임이 권한과 상태를 다시 검사합니다. Operator API 수락은 운영 성공이 아니라 런타임 검토
대기로 표시됩니다. 오래됨, 사용 불가, 권한 없음, 자기 승인, 시간 초과 및 잘못된 전환
상태는 낙관적인 성공을 표시하지 않습니다. 사람 승인은 별도의 Var 소유 Approvals 경로에
유지되므로 Process 요청자에게 자기 승인 바로 가기를 제공하지 않습니다. 화면은 여전히 시작
또는 직접 실행 버튼을 제공하지 않습니다.

Operational-planning 프로세스는 추가 전용 `planning.phase.recorded` 하위 이벤트를 동일한 상세
경로의 계획 수립 Room으로 접기합니다. 변환 결과는 accountable 에이전트, 후보 ActionType,
예상 범위, 제약 및 시뮬레이션 증적, rejected 사유, 선택 margin, 사람 검토
상태를 보여 줍니다. 저널에서 재구축할 수 있고 경로를 추가하지 않으며 승인 또는 실행
컨트롤을 포함하지 않습니다.

아키텍처 지도 은 별도입니다. 인벤토리 그래프 가 반환한 실제 infrastructure
토폴로지 를 시각화합니다. 프로세스 화면 는 작업 흐름 상태 및 도메인 변환 결과 을
시각화합니다. 어느 표면 도 다른 표면 의 정본 가 아닙니다.

### 8.3 작업 흐름 앱 및 메뉴 노출

재사용 가능한 읽기 표면 가 필요한 작업 흐름 는 작업 흐름 및 ViewSpec 과 별도로
**WorkflowApp** 매니페스트 를 등록합니다. 매니페스트 는 검색 가능성만 제어합니다. 실행
logic, 액션 버튼, JavaScript 또는 임의 백엔드 경로 를 추가하지 않습니다.

Console 은 Operations 도메인 에 하나의 안정적인 **작업 흐름 apps** 항목을
노출합니다. 이 허브 는 현재 principal 에게 보이는 published 매니페스트 를 나열합니다.
각 앱 은 `/workflow-apps/{app_id}` 를 사용하며 `workflow_ref` 로 필터링된 범용
프로세스 목록, 저널, ViewSpec, ReportSpec 및 위젯 렌더러 를 재사용합니다. 생성된
작업 흐름 자체가 새 compiled `ConsolePanel` 이 되지 않으므로 런타임 카탈로그 증가가
프런트엔드 번들 을 변경하거나 활동 Bar 를 과도하게 늘리지 않습니다.

매니페스트 수명 주기 은 노출을 다음과 같이 제어합니다.

- `draft` 매니페스트 는 authoring 에서만 보이며 Operations 에 들어가지 않습니다.
- `shadow` 매니페스트 는 workflow-specific 프로세스 상세 ViewSpec 을 제공할 수 있지만
  작업 흐름 apps 허브 에는 나타나지 않습니다.
- `published` 매니페스트 는 작업 흐름, ViewSpec 및 역할 cross-reference 검증 후 허브 에
  나타납니다.
- `retired` 매니페스트 는 탐색 에서 사라지지만 기존 감사 및 프로세스 deep 링크 는
  계속 읽을 수 있습니다.

`WorkflowApp` id와 경로는 영구적인 머신 참조입니다. Launchpad, 카탈로그, 상세,
자동화, 채팅 및 Python-task 화면은 parity-checked 경로 카탈로그와 영어 대체 경로로 라벨을
현지화하며 작업 흐름 id, serialized 값 및 검증 결과는 바꾸지 않습니다. Operator API는
principal에게 authorized된 매니페스트만 반환하며 브라우저 hiding은 접근 컨트롤이 아닙니다. 새
interaction 모델이나 executable 프런트엔드 코드는 build-time `EXTRA_PANELS`, injected
`ReadPanel` 및 별도 검토된 release를 사용하고 대화에서 원격 코드로 생성하지 않습니다.

## 9. agent-workflows.md 와의 관계

[agent-workflows.md](../agents/agent-workflows-ko.md) 는 설계 참조다: 12개 워크플로, 그
에이전트, 시퀀스 다이어그램, exit criteria. 이 문서는 그 워크플로가 컴파일되는
구현 계약이다. 둘은 동기화된 채로 유지된다: 새 워크플로는 agent-workflows.md 의
문서 엔트리와 [`rule-catalog/workflows/`](../../../rule-catalog/workflows) 아래
카탈로그 YAML 로, 같은 PR 에서 도착한다.

## 10. 안티패턴

- **새 변경 기본 요소 를 선언하는 워크플로.** 스텝은 기존 `ActionType`
  카탈로그를 참조한다; 빠진 기능 는 inline 스텝 본문 가 아니라 업스트림
  `ActionType` PR 이다.
- **Risk-gate를 우회하는 상태 변경 단계.** 모든 액션 단계는 타입이 지정된 파이프라인에 재진입합니다.
  근거 및 컨트롤 단계는 실행기를 호출할 수 없습니다.
- **상시 구동 프로세스 오케스트레이터.** 프로세스는 event-driven, scale-to-zero 다;
  polling 데몬은 앱 형태 와 모순된다
  ([app-shape.instructions.md](../../../.github/instructions/app-shape.instructions.md)).
- **`enforce` 로 출시되는 워크플로.** 업스트림 워크플로는 shadow-first 다;
  강제 적용 는 별도 gated 실제 적용 전환이다.
- **보상 없는 실패 시 부분 상태.** `compensated_by` 없는 non-reversible 스텝은
  대상을 절반만 바꾼 채 두지 말고 실패를 HIL 로 라우팅 MUST.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/decisioning/process-automation.md) |
