---
title: 에이전트 워크플로우
translation_of: agent-workflows.md
translation_source_sha: 12c492022441c74f554d19d144fb1f08553e9aed
translation_revised: 2026-12-26
---

# 에이전트 워크플로우

이 문서에서는 판테온이 여러 에이전트를 조합해 제품 기능으로 구성하는 13개 에이전트 간
워크플로우를 살펴봅니다. 각 워크플로우에는 참여 에이전트, 트리거, 처음부터 끝까지의
실행 순서, 종료 조건이 명시되어 있습니다. 모든 워크플로우는 먼저 shadow 모드로 배포되며
([agent-pantheon-implementation.md § Wave 7](agent-pantheon-implementation-ko.md#11-wave-7---shadow-로-cross-agent-workflows)),
Wave 8에서 KPI를 측정한 후 워크플로우별로 승격됩니다.

> **범위:** 워크플로우는 특정 고객에 종속되지 않습니다. 예시에 사용된 구체적인 리소스 이름은 자리 표시자입니다([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
>
> **계약:** 모든 단계는 스키마 검증을 거친 토픽에서 pub/sub 이벤트로 처리됩니다([agent-pantheon.md § 6.1](agent-pantheon-ko.md#61-타입이-지정된-포트) 참고). 어떤 워크플로우도 에이전트 간 직접 RPC를 사용하지 않습니다. HIL 단계는 Var를 거치고 감사는 Saga를 거칩니다. 우회 경로는 없습니다.
>
> **기계가 읽을 수 있는 형식.** 배포된 실행 가능 워크플로우는 [`rule-catalog/workflows/`](../../../rule-catalog/workflows) 또는 각 패키지가 소유한 동등한 위치에 있습니다. 정확한 ID를 기준으로 관리하는 경계 목록에는 현재 `predictive-scale`과 선택적 `cost-aware-remediation` 패키지 워크플로우가 연결되어 있습니다. 나머지 11개 설계 워크플로우는 에이전트 간 작업 조율을 정의하는 메타데이터로만 존재하며, 각 섹션에 대응하는 파일이 하나씩 있다는 의미는 아닙니다. 이름이 비슷하더라도 명칭이 다른 `Process` 워크플로우는 별도의 카탈로그 항목입니다. 스키마, `Process` ObjectType, Runbook으로 컴파일하는 연결 구성은 [process-automation.md](../decisioning/process-automation-ko.md)에 정의되어 있습니다.

## 구현 상태

### 구현 범위

15개 에이전트는 Rust 런타임에서 이 흐름을 기본 shadow로 실행합니다. 테스트는
[`agent_runtime/tests.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tests.rs)에 있으며 실제 PostgreSQL에서 실행합니다. 2026-12-25에
Azure Container Apps와 AKS에 임시로 설치해 승인된 변경, 되돌리기, 장애 조치, 흐름 12를 실행했습니다. 확인한 내용은
*Azure의 실제 변경* 표에 있습니다. 아래 각 절에 지금 동작하는 부분과 아직 없는 부분을 적었습니다.

| 흐름 | 상태 | 테스트 |
|------|------|--------|
| 1. Cost-aware fix | partial | `an_approval_shows_the_values_and_the_price_of_a_change` |
| 2. Predictive scale | partial | `a_change_that_takes_long_is_continued_and_never_starts_over` |
| 3. DR drill orchestration | partial | `a_drill_restores_the_resource_and_counts_its_problems` |
| 4. Override -> Discovery | implemented | `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment` |
| 5. Security escalation | implemented | `security_events_of_one_person_become_one_message_with_a_counter` |
| 6. Handoff -> Capability | partial | `an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it` |
| 7. Agent health degradation | implemented | `an_agent_that_gets_slower_than_usual_is_reported` |
| 8. Judgment coherence audit | implemented | `forseti_repeats_its_judgments_and_reports_a_difference` |
| 9. Rollback rehearsal | partial | `once_a_month_a_real_undo_is_rehearsed_where_the_owner_allows_it` |
| 10. Retrospective what-if | partial | `an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it` |
| 11. Operational readiness handoff | partial | `a_handover_tag_asks_once_and_the_review_names_wide_rights_and_missing_backups` |
| 12. Scheduled governed Python task | partial | `a_schedule_runs_a_stored_task_after_a_person_approves_each_run` |
| 13. Detection readiness assurance | implemented | `a_resource_that_nobody_measures_or_judges_needs_a_person` |

| 영역 | 상태 | 참고 |
|------|------|------|
| Azure의 실제 변경 | partial | 격리 실행기는 태그, 스토리지 계정·Key Vault·데이터베이스·캐시·컨테이너 레지스트리·네트워크 보안 그룹의 설정, 가상 머신의 ID와 전원, 확장 집합과 App Service 요금제의 인스턴스 개수를 바꾸고 복원합니다. 저장된 Python 작업도 실행하지만 이것은 되돌릴 수 없습니다. 모든 작업은 shadow로 시작합니다. Azure에서 실행한 작업은 다음 표에 있습니다. |
| 측정된 승격 게이트 | not-started | 이 문서의 shadow 기간이나 KPI 기준선을 만든 운영 환경이 없습니다. |
| 승격 판정 | stale | [`workflow-promotion-verdicts.json`](../../../config/workflow-promotion-verdicts.json)은 아직 제거된 Python 런타임의 레지스트리를 설명합니다. |
| 순서도 | stale | 설계한 메시지를 보여줍니다. 실제 메시지는 [agent-pantheon.md](agent-pantheon-ko.md#61-타입이-지정된-포트)의 토픽 표에 있습니다. |

**2026-12-25에 확인한 Azure의 실제 변경.** *확인*은 Heimdall이 Azure에서 새 값을 다시 읽었다는 뜻입니다. *되돌림*은 Vidar가
이전 값을 복원했다는 뜻입니다. 훈련을 뺀 나머지는 변경의 효과가 없는 것처럼 꾸며 되돌리기를 실행했습니다.

| 변경 | 확인 | 되돌림 | 실행기에 필요한 역할 |
|------|------|--------|----------------------|
| 태그 | 예 | 예 | Tag Contributor |
| blob 일시 삭제, blob 버전 관리, HTTPS 전용 | 예 | blob 일시 삭제 | Storage Account Contributor |
| blob 공용 액세스, 공유 키 액세스 | 아니요 | 아니요 | Storage Account Contributor |
| Azure RBAC를 통한 Key Vault 액세스 | 예 | 아니요 | Key Vault Contributor와 Role Based Access Control Administrator |
| Key Vault 공용 네트워크 액세스 | 아니요 | 아니요 | Key Vault Contributor |
| 가상 머신 중지와 시작 | 예 | 중지 | Virtual Machine Contributor |
| 확장 집합의 인스턴스 개수 | 예 | 예 | Virtual Machine Contributor |
| App Service 요금제의 인스턴스 개수 | 예 | 아니요 | Web Plan Contributor |
| PostgreSQL 백업 보존 일수 | 예 | 예 | 서버의 Contributor |
| PostgreSQL을 다른 영역으로 장애 조치 | 예 | 불가능 | 서버의 Contributor |
| 확장 집합의 인스턴스 하나를 빼는 훈련(2026-12-26에 확인) | 예 | 예, 10분 뒤 자동으로 | Virtual Machine Contributor |
| Linux 가상 머신의 Python 작업 | 종료 코드 0과 3 | 불가능 | Virtual Machine Contributor |
| 네트워크 보안 그룹이 인터넷에 연 SSH 또는 RDP | 실행 안 함 | 실행 안 함 | Network Contributor |
| 스토리지 계정, SQL 서버, PostgreSQL 서버, Redis 캐시, Cosmos DB 계정, 컨테이너 레지스트리의 공용 네트워크 액세스. 승인된 프라이빗 엔드포인트가 있을 때만 | 실행 안 함 | 실행 안 함 | Storage Account Contributor, SQL Server Contributor, Redis Cache Contributor, DocumentDB Account Contributor 또는 리소스의 Contributor |
| PostgreSQL이 암호화된 연결만 받음 | 실행 안 함 | 실행 안 함 | 서버의 Contributor |
| SQL 데이터베이스의 투명한 데이터 암호화 | 실행 안 함 | 실행 안 함 | SQL Security Manager |
| ID가 없는 가상 머신의 시스템 할당 ID | 실행 안 함 | 실행 안 함 | Virtual Machine Contributor |

*확인*이 *아니요*인 값은 시험 테넌트의 정책이 이미 설정해 두어 쓰지 못했습니다. *실행 안 함*은 Azure를 흉내 낸 테스트로만 확인한
변경입니다. Python 작업이 한 일은 Heimdall이 측정할 수 없으므로,
종료 코드가 0이면 실행이 `unverified`로, 아니면 `failed`로 끝납니다.

### 구현 이력

| 날짜 | 상태 | 변경 | 근거 | 남은 작업 |
|------|------|------|------|-----------|
| 2026-12-26 | implemented | 엄선한 규칙 8개가 찾은 문제를 고치는 실행기를 만들었습니다. 열린 SSH와 RDP 포트, 프라이빗 엔드포인트가 있는데도 열린 공용 네트워크 액세스, PostgreSQL의 암호화된 연결, SQL 데이터베이스 암호화, 가상 머신에 없는 ID입니다. 보안 그룹을 바꿀 때 다른 규칙은 모두 그대로 둡니다. | `change.rs`, `open_port.rs`, `executor_gateway/tests.rs` | 각각 Azure에서 한 번씩 실행합니다. |
| 2026-12-26 | implemented | 사람이 요청한 훈련을 AKS에서 끝까지 실행했습니다. 확장 집합의 인스턴스가 2대에서 1대로 줄었습니다. 10분 뒤 Vidar가 복원을 요청했고, 1분 안에 Azure의 인스턴스가 다시 2대가 되었으며, 사례가 성공으로 저장되었습니다. | 임시 Azure 설치 | 정책이 이미 정해 둔 설정을 써 보고, 승격 게이트의 근거를 모읍니다. |
| 2026-12-25 | implemented | 나머지 작업, 되돌리기, Python 작업을 AKS에서 실행했습니다. 길이 없이 보내던 VM 전원 호출, 사라지던 거부 이유, 확인되지 않던 blob 설정, 2분뿐이던 재시도, 두 번째 Core를 시작하던 예약 작업, 가득 찬 승인 목록에 가려지던 긴급 질문, 사람이 요청하면 복원되지 않던 드릴을 고쳤습니다. | `agent_runtime/tests.rs`, `executor_gateway/tests.rs`, 임시 Azure 설치 | 정책이 이미 정해 둔 설정을 써 보고, Azure에서 드릴을 끝까지 실행하고, 승격 게이트의 근거를 모읍니다. |
| 2026-12-25 | implemented | 설정, 용량, 전원, 장애 조치, Python 작업의 실행기와 콘솔 제어 화면을 만들고 흐름 12를 연결했습니다. Azure에서 변경, 관측된 효과, 되돌리기를 확인했습니다. | `agent_runtime/tests.rs`, 임시 Azure 설치의 변경 3건 | 나머지 작업을 Azure에서 실행하고 승격 게이트의 근거를 모읍니다. |
| 2026-12-25 | implemented | 15개 에이전트를 PostgreSQL 이벤트 로그 위의 Rust 런타임으로 옮기고, 13개 흐름 중 12개를 연결했습니다. 이전 행의 근거는 제거된 Python 런타임입니다. | `agent_runtime/tests.rs` | 배포 환경에서 확인하고, 태그 외 작업의 실행기를 만듭니다. |
| 2026-10-15 | implemented | 작업 흐름 13개 모두에 대해 메타데이터와 실행 카탈로그 사이의 비일대일 경계를 기록하고 게이트로 고정했습니다. 정확한 ID가 같은 2개 항목만 연결하고 나머지 11개는 메타데이터로 유지하며, 이름만 비슷한 항목으로 대체하거나 같은 ID를 중복 선언하면 안전한 쪽으로 차단합니다. | `current change`; 작업 흐름 판정 구성, 스키마, 검사기; 집중 검사기 테스트 10개 | 승격 대상 작업 흐름의 운영 shadow 기간, KPI 기준선, 정책 위반 탈출 및 추적 근거를 보존합니다. |
| 2026-10-15 | implemented | 실행 가능한 YAML 작업 흐름 16개 전체로 경계를 확장했습니다. 독립 프로세스 카탈로그 항목 14개를 명시하고, 트리거, 단계, 기본 모드, 승격 게이트 또는 그 밖의 선언 필드가 바뀌면 정규 정의 다이제스트가 인벤토리를 무효화합니다. | `current change`; 작업 흐름 판정 구성, 스키마, 검사기; 집중 검사기 테스트 15개 | 승격 대상 작업 흐름의 운영 shadow 기간, KPI 기준선, 정책 위반 탈출 및 추적 근거를 보존합니다. |
| 2026-10-01 | implemented | I12 일괄 작업에서 구현된 작업 흐름 단계를 작업 흐름 레지스트리, 추적 assertion, 계획된 에이전트 종료 조건, 문서 parity 테스트에 기록했으며 작업 흐름 모드는 변경하지 않았습니다. | `current change`; `services/core-control-plane/src/fdai/agents/_framework/workflows.py`; `services/core-control-plane/tests/agents/test_wave7_workflows.py`; `docs/roadmap/agents/agent-workflows.md`; `docs/roadmap/agents/agent-workflows-ko.md`; focused Wave 7, Pantheon doc parity, localization, roadmap, link, punctuation, readable-Hangul, core-import 검사 | 어떤 적용 모드 변경 전에도 운영 shadow 기간, KPI 기준선, 정책 위반 탈출, 승격 근거를 보존합니다. |
| 2026-09-16 | implemented | 구현 추적을 운영 측정값으로 취급하지 않고 모든 메타데이터 작업 흐름에 실패 폐쇄형 판정을 하나씩 기록했습니다. 정확한 카탈로그 및 정의 다이제스트를 사용하므로 새 작업 흐름이나 변경된 작업 흐름은 판정을 다시 검토할 때까지 인벤토리 게이트를 통과하지 못합니다. | `current change`; `config/workflow-promotion-verdicts{,.schema}.json`; `scripts/quality/architecture/check-workflow-promotion-verdicts.py`; 집중 검사기 테스트 7개 통과 | 보류 판정을 교체하기 전에 이름이 명시된 런타임 기간, KPI 기준선, 가드 회귀, 정책 위반 탈출 근거를 보존합니다. 작업 흐름 모드는 변경하지 않았습니다. |
| 2026-08-20 | validated | 수정한 작업 흐름 다이어그램에 대해 정확한 소스의 CI, Pages 배포 및 실제 이중 언어 geometry 근거를 보존했습니다. 배포된 SVG 24개는 모든 노드에 메시지 본문을 표시하고 순서를 오차 없이 중앙에 배치하며 text overflow와 node overlap이 모두 0건입니다. 영어 및 한국어 route도 desktop, constrained desktop 및 mobile 너비에서 page 또는 diagram host overflow가 없습니다. | 커밋 `c22ea624b`, [CI 실행 32336843459](https://github.com/dotnetpower/fdai/actions/runs/32336843459), [Pages 실행 32336843527](https://github.com/dotnetpower/fdai/actions/runs/32336843527), 실제 `1440x900`, `993x641`, `390x844` 검사 | 게시된 순서도 회귀에 남은 작업은 없습니다. 런타임 승격 근거는 별도 열린 작업으로 유지합니다. |
| 2026-08-20 | implemented | 실제 화면 검토에서 모든 작업 흐름이 왼쪽에 치우친 좁은 에이전트 연결로 축소되고 타입이 지정된 메시지는 카드에서 보이지 않으며 Njord 같은 반환 화살표 송신자가 잘리는 문제를 확인한 뒤 게시된 순서도 표현을 수정했습니다. 이제 순서 카드는 범위가 제한된 메시지 본문을 표시하고 정렬된 연결을 중앙에 배치하며 완전한 참여자 별칭을 보존합니다. | `current change`, 이중 언어 작업 흐름 spec 12개와 미러 자산, diagram compiler 테스트 95개, typecheck, 자산 최신성, public migration pair 35개, 집중 site 계약 10개 및 EN/KO 직접 geometry 검사에서 text overflow와 node overlap 0건 | 시각적 회귀를 닫기 전에 정확한 소스의 Pages 배포 근거를 보존합니다. 런타임 승격 근거는 별도 열린 작업으로 유지합니다. |
| 2026-08-13 | implemented | 구현 원장을 도입하고 작업 흐름 인벤토리를 메타데이터 레지스트리 및 집중 shadow 테스트와 대조했습니다. 이전 구현 이력은 재구성하지 않았습니다. | 현재 변경; 집중 작업 흐름 테스트 | 필요한 카탈로그 투영을 완료하고 운영 shadow 근거를 보존하며 승격 게이트를 독립적으로 평가합니다. |

### 남은 작업

- [x] 설계 작업 흐름 13개와 실행 가능한 YAML 작업 흐름 16개의 정확한 ID 카탈로그 경계를 기록하고 게이트로 고정합니다. 정확한 ID 2개는 연결하고, 설계 작업 흐름 11개는 메타데이터로만 유지하며, 실행 가능한 작업 흐름 14개는 프로세스 카탈로그 전용으로 명시합니다.
- [ ] 운영 환경에서 작업 흐름별 shadow 기간, KPI 기준선, 정책 위반 탈출, 추적 근거를 보존합니다.
- [x] 모든 메타데이터 작업 흐름에 정확한 정의와 연결된 승격 판정을 하나씩 기록합니다. 현재 인벤토리는 이름이 명시된 근거가 없어 작업 흐름 12개를 보류하고 회고적 가정 분석을 영구적으로 shadow에 유지하며, 어떤 권한도 부여하지 않습니다.

## 0. 워크플로우 형태

모든 워크플로우 선언은 같은 구조를 따릅니다:

- **용도** - 워크플로우가 전달하는 비즈니스 기능.
- **트리거** - 흐름을 시작하는 이벤트 또는 스케줄.
- **에이전트** - 역할이 표시된 주 에이전트와 지원 에이전트.
- **순서** - 타입 지정 포트의 메시지를 보여 주는 정적 SVG 다이어그램.
- **Exit criteria** - shadow 추적이 성공했는지 측정할 수 있는 조건.
- **승격 게이트** - 강제 적용 모드에 필요한 KPI 임계값.
- **Anti-scope** - 워크플로우가 의도적으로 하지 않는 것.

워크플로우는 새 온톨로지 타입이나 ActionType을 추가하지 않습니다.
`rule-catalog/action-types/`의 기존 카탈로그와
`rule-catalog/vocabulary/object-types/`의 객체 타입을 소비한다. 새
타입이 필요한 워크플로우라면 먼저 업스트림 문서 PR을 열어야 합니다.

## 1. 비용을 고려한 수정

**용도.** 모든 SRE 교정에 비용 영향을 첨부하여 판정에 신뢰성과 재무를
모두 반영합니다. 당직 시간 1달러를 아끼려고 컴퓨팅 비용 10달러를 쓰는 자동화를
방지합니다.

**트리거.** Heimdall이 기존 룰 매칭이 있는 리소스에서 `object.drift`
(선언한 상태와 실제 상태의 불일치) 또는 `object.anomaly`를 발행합니다.

**에이전트.** Heimdall (initiator), Njord (비용 advisor), Forseti (판정자),
Thor (실행기), Saga (auditor).

**지금 동작하는 부분.** Njord, Forseti, Var, Thor, Saga. 모든 판정에 비용 방향(`increase`, `decrease`, `none`,
`unknown`)을 담은 `cost_impact`가 붙습니다. 크기나 개수를 바꾸는 변경에는 Njord가 공개 정가로 계산한 월 금액을 더하고, 승인 요청에 표시합니다.
최근 7일 안에 Njord가 같은 범위에서 비용 급증을 찾았다면, 비용을 늘리는 변경은 사람이 승인해야 합니다.

**아직 없는 부분.** 할인과 예약입니다. 금액은 정가 기준이며, 정가를 알 수 없으면 `not_measured`로 남습니다.

![1. Cost-aware 교정. 주요 단계는 object.drift {resource, delta}, typed query {proposed_action, target_resource}, cost_estimate {monthly_delta_usd, confidence}, verdict = auto|hil|deny + cost_annotation, object.verdict {risk_verdict, cost_annotation}, dispatch by risk_verdict, object.action-run {outcome, execution_audit_receipt}, attribution event (async)입니다.](../../diagrams/generated/fdai-agent-workflows-01.ko.svg)

**Exit criteria.**

- 런타임 테스트 `a_scale_out_during_a_cost_peak_needs_a_person_and_shows_why`와
  `an_approval_shows_the_values_and_the_price_of_a_change`가 통과합니다.

**승격 게이트.** 14일 shadow; 이 워크플로우 감사 샘플에서 Njord
비용 예측 MAPE < 20%; 교정에서 cost_annotation 누락 zero.

**Anti-scope.** 예산을 강제하지 않습니다. Njord는 이를 위해 `CostAnomaly`를
별도로 발행합니다. 이 워크플로우는 SRE 액션에 비용 정보만 첨부합니다.

## 2. Predictive 규모

**용도.** Heimdall이 포화를 감지한 뒤 반응적으로 확장하는 대신,
Freyr 예측이 임계값을 넘기 전에 선제적으로 확장합니다.

**트리거.** Freyr가 매시간 예측을 실행합니다.
`fork_config.predictive_horizon`(기본값 2시간) 이내에 임계값 위반이
예상되면 시작합니다.

**에이전트.** Freyr (initiator), Heimdall (early-signal 교차 검증), Njord
(비용 검사), Odin (비용이 규모 블록 시 중재), Forseti, Thor.

**지금 동작하는 부분.** Freyr, Forseti, Odin, Var, Thor, Heimdall, Saga. Freyr가 리소스가 부족해지는 시점을 예측하면 Forseti가
`ops.scale-out` 제안으로 바꾸고, 한 리소스에 서로 반대되는 제안이 있으면 Odin이 결정합니다. 승인하면 격리 실행기가 가상 머신 확장 집합이나
App Service 요금제에 인스턴스 하나를 더하고, Heimdall이 새 개수를 확인합니다.

**아직 없는 부분.** 다른 리소스 유형의 확장입니다.

![2. Predictive 규모. 주요 단계는 proposed_action {scale_out, target, size}, typed query {resource, recent_signals}, signal_confirm {leading_indicators, confidence}, cost_impact query, cost_estimate, arbitration_request {sre_intent, cost_block}, arbitration_response, verdict {scale_out, size}, dispatch (auto if under ceiling)입니다.](../../diagrams/generated/fdai-agent-workflows-02.ko.svg)

**Exit criteria.**

- 런타임 테스트 `freyr_warns_before_a_disk_is_full_and_heimdall_settles_forecasts`와
  `a_change_that_takes_long_is_continued_and_never_starts_over`가 통과합니다.

**승격 게이트.** 30일 shadow; 이 워크플로우 샘플에서 Freyr 예측
MAPE < 15%; false-positive 규모 비율 < 5%.

**Anti-scope.** 자동 크기 조정 규칙이 아니며 기존 플랫폼의 자동 크기 조정은 계속 실행됩니다.
이 워크플로우는 Freyr 예측에 귀속되는 *의도적인* 크기 조정 액션을 시작합니다.

## 3. DR 훈련 orchestration

**용도.** 실제 인시던트를 기다리지 않고 정기적으로 재해 복구 예행 연습을 수행합니다.
Vidar의 롤백 경로, DR 장애 조치 메커니즘, 관측성이 모두
계속 작동하는지 검증합니다.

**트리거.** Loki 일정으로 시작합니다. 기본값은 매주이며 포크에서 구성할 수 있습니다.

**에이전트.** Loki (플래너), Forseti (판정자), Var (승인자), Vidar (실행),
Heimdall (관측), Norns (learning), Saga.

**지금 동작하는 부분.** Loki, Forseti, Var, Thor, Heimdall, Vidar, Norns, Saga. Loki가 일주일에 한 번 복원력 점수가 가장 낮은 리소스의
훈련을 제안하고, 모든 훈련은 사람이 결정합니다. 실제 훈련은 `fdai-drill: allowed` 태그가 있는 리소스에서만 실행합니다. 확장 집합이나 App Service
요금제의 인스턴스 하나를 빼거나, PostgreSQL 서버를 장애 조치합니다. Heimdall이 훈련 중에 생긴 문제를 세고, 10분 뒤 Vidar가 리소스를 복원합니다.

**아직 없는 부분.** 다른 리소스 유형의 훈련과 리전 전체의 훈련입니다.

![3. DR 훈련 orchestration. 주요 단계는 proposed_action {dr_drill, scope, blast_radius}, verdict = hil (drills are always HIL), approval, verdict {execute_drill}, execute rollback / failover in shadow env, observe_request, observations, object.rollback {result, observations, recovery_time}, audit signal, compare to baseline, emit drift signal if MTTR degraded입니다.](../../diagrams/generated/fdai-agent-workflows-03.ko.svg)

**Exit criteria.**

- 런타임 테스트 `loki_proposes_one_drill_a_week_and_a_person_decides`와
  `a_drill_restores_the_resource_and_counts_its_problems`가 통과합니다.

**승격 게이트.** Shadow에서 훈련을 3회 성공하고, 훈련 소요 시간이 선언된 예산보다
짧으며, 계획하지 않은 프로덕션 부작용이 0건이어야 합니다. 부작용은 Heimdall의
영향 범위 감사로 측정합니다.

**Anti-scope.** 실제 DR이 아니라 예행 연습입니다. 실제 DR 장애 조치는
동일한 Vidar 액션 타입을 사용하지만, 인시던트로 분류된 비상 상황이라는
다른 트리거로 시작합니다.

## 4. 재정의 -> 발견

**용도.** 사람이 규칙 판정을 재정의한 모든 사례를 규칙을 다듬기 위한 신호로 사용합니다.
같은 규칙을 자주 재정의한다면 규칙이 잘못되었거나, 적용 범위가 지나치게 넓거나,
중요한 예외가 빠졌다는 의미입니다.

**트리거.** Var가 Forseti가 제안한 판정과 다른 운영자 결정의
`Approval`을 기록합니다. 예를 들어 거부 판정에 승인하거나 자동 실행 판정에 거부하는 경우입니다.

**에이전트.** Var (initiator), Saga (aggregator), Norns (learner), Mimir
(룰 담당자).

**지금 동작하는 부분.** Var, Saga, Norns, Mimir, Forseti. 같은 규칙과 작업을 다섯 번 거절하면 패턴이 됩니다. Mimir가 사람에게 활성화를
요청하고, 활성화되면 다음 판정부터 반영됩니다.

**아직 없는 부분.** 없습니다.

![4. 재정의 -> 발견. 주요 단계는 object.approval {rule_id, override_signal}, signal (batched), rolling count per rule_id, threshold check, object.rule-candidate {rule_id, pattern, proposed_revision}, shadow evaluation on override cases입니다.](../../diagrams/generated/fdai-agent-workflows-04.ko.svg)

**Exit criteria.**

- 런타임 테스트 `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment`가 통과합니다.

**승격 게이트.** 60일 shadow; override-to-candidate 전환율이 예상
패턴과 일치 (즉, 모든 재정의가 후보가 되지는 않음); false-candidate
비율 < 10% (Mimir 거부 비율).

**Anti-scope.** 규칙을 자동으로 수정하지 않습니다. 모든 후보는 Mimir의
정규 승격 파이프라인을 통과합니다.

## 5. Security 에스컬레이션

**용도.**
[agent-pantheon.md § 9](agent-pantheon-ko.md#9-보안-및-권한-초과-감시)
의 권한 초과 감시 흐름을 승격 게이트가 있는 일급 워크플로우로
공식화합니다.

**트리거.** Forseti가 `type: privilege_escalation_attempt`로
`object.security-event`를 발행합니다.

**에이전트.** Forseti (initiator), Heimdall (correlator), Odin (critical
심각도 경로), Var (ChatOps를 통한 admin 알림 배송), Saga.

**지금 동작하는 부분.** Huginn, Forseti, Heimdall, Bragi, Saga. 보안 이벤트가 사람에게 전달되고, 짧은 시간에 몰리면 critical 이상
하나로 합쳐집니다. 같은 사람의 반복 이벤트는 횟수가 있는 메시지 하나가 되므로 시간당 한도가 필요하지 않습니다.

**아직 없는 부분.** 없습니다.

![5. Security 에스컬레이션. 주요 단계는 object.security-event {initiator, action, severity_hint}, audit, correlate with recent events (rolling window), classify severity: low|medium|high|critical, propose notify_admin_privilege_violation, verdict = auto (governance notification), audit (card sent), escalate {evidence}, page on-call security channel입니다.](../../diagrams/generated/fdai-agent-workflows-05.ko.svg)

**Exit criteria.**

- 런타임 테스트 `security_events_reach_a_person_and_a_burst_becomes_one_critical_anomaly`와
  `security_events_of_one_person_become_one_message_with_a_counter`가 통과합니다.
- 모든 RBAC 거부가 정확히 하나의 `SecurityEvent`를 생성합니다.
- 심각도는 카운터와 표만으로 결정론적으로 분류합니다.

**승격 게이트.** 30일 shadow를 거치고, 주입된 critical 패턴의 미탐이
0건이며, high에서 오탐 비율이 5% 미만이어야 합니다.

**Anti-scope.** Permission-upgrade 흐름을 구현하지 않음 (future 작업,
pantheon § 9.5 참고).

## 6. 인계 -> 기능

**용도.** 처리하지 못해 인계한 모든 요청은 기능 공백을 나타냅니다. 같은
지문으로 반복되는 인계는 새 규칙이나 새 에이전트 기능으로
전환해야 합니다.

**트리거.** Saga가 (`escalate_to_github_issue` 액션을 통해)
`object.issue`를 기록합니다. Norns가 지문별로 집계합니다.

**에이전트.** Saga (initiator), Norns (aggregator), Mimir (룰 담당자),
Bragi (기능 전달 시 업데이트).

**지금 동작하는 부분.** Forseti, Bragi, Saga, Norns, Mimir. 안전한 작업이 없는 신호는 사람에게 전달됩니다. 다섯 번 쌓이면 Norns가 새 규칙을
제안하고 Mimir가 근거와 함께 초안을 만듭니다. Owner가 콘솔에서 초안의 작업을 고르거나 초안을 버립니다. 그다음부터 에이전트가 그 규칙을 사용하고,
관련된 이전 메시지를 닫습니다. 고친 뒤 다시 생긴 문제는 사람이 결정합니다.

**아직 없는 부분.** 신호가 오기 전에 인벤토리에서 문제를 찾는 검사입니다. 이 규칙은 사람이 작성합니다.

![6. 인계 -> 기능. 주요 단계는 object.issue (open), aggregate by fingerprint (rolling), object.rule-candidate {source: handoff, evidence}, shadow evaluation, rule promoted, close_issue signal, comment on GitHub issue + close, capability update (visible in operator briefing)입니다.](../../diagrams/generated/fdai-agent-workflows-06.ko.svg)

**Exit criteria.**

- 런타임 테스트 `a_problem_that_returns_after_a_fix_needs_a_person`와
  `an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it`가 통과합니다.
- 인계 지문 발생 개수를 단조적으로 추적한다.

**승격 게이트.** 90일 shadow; 전환율 (인계 -> promoted 룰)
기준선 캡처; false-close 비율 < 2%.

**Anti-scope.** 규칙 텍스트를 자동으로 작성하지 않습니다. 후보에는 근거와
제안 형식을 포함하며, Mimir와 사람이 검토하고 다듬습니다.

## 7. 에이전트 상태 성능 저하

**용도.** 에이전트 자체에 장애가 생기면 시스템이 이를 감지하고 포트폴리오
우선순위를 조정하며 운영자에게 알립니다. 문제가 드러나지 않은 채 성능이 저하되다가
워크플로우가 깨진 뒤에야 발견되는 상황을 방지합니다.

**트리거.** Heimdall이 매분 하트비트와 기준선 대비 KPI를 주기적으로 검사합니다.
하트비트 공백, 높은 오류율 또는 KPI 드리프트를
감지하면 시작합니다.

**에이전트.** Heimdall (detector), Odin (portfolio re-planner), Bragi
(운영자 briefing), Saga.

**지금 동작하는 부분.** Heimdall, Odin, Bragi, Saga. Heimdall이 멈춘 에이전트와, 평소보다 느려지거나 재시도가 늘어난 에이전트를
보고합니다. Odin이 포트폴리오를 갱신하고 Bragi가 사람에게 알립니다. 필수 에이전트가 멈춘 동안에는 변경도 멈춥니다.

**아직 없는 부분.** 없습니다.

![7. 에이전트 상태 성능 저하. 주요 단계는 probe each agent (heartbeat + KPI), audit event, agent_health_signal {agent, severity, evidence}, apply degradation policy per pantheon 11, briefing_update {impact, mitigation_active}, proactive card to admins입니다.](../../diagrams/generated/fdai-agent-workflows-07.ko.svg)

**Exit criteria.**

- 런타임 테스트 `a_stopped_agent_is_reported_once_and_the_roster_shows_it`와
  `an_agent_that_gets_slower_than_usual_is_reported`가 통과합니다.

**승격 게이트.** 30일 shadow; 선언된 모든 성능 저하 정책이 주입된
실패로 최소 한 번 테스트; briefing 지연 시간 p99 < 60s.

**Anti-scope.** 자체 복구가 아니며 Heimdall은 실패한 에이전트를 다시 시작하지
않습니다. 복구는 별도의 운영자 액션입니다. 롤백 경로가 있으면 Vidar를 거칩니다.

## 8. Judgment coherence 감사

**용도.** 시간이 지나도 Forseti의 판정이 일관되는지 검증합니다.
규칙이 바뀌지 않았다면 같은 입력은 같은 판정을 생성해야 합니다. 모델 드리프트,
규칙 카탈로그 손상, 비결정성 버그를 찾아냅니다.

**트리거.** Forseti가 매일 자체 테스트를 실행하여 최근 판정을
표본 추출하고 다시 실행한 뒤 비교합니다.

**에이전트.** Forseti (self-tester), Muninn (감사 샘플), Norns (표류 analyzer),
Mimir (표류가 룰 변경으로 인한 것인 경우 리뷰), Saga.

**지금 동작하는 부분.** Forseti, Norns, Mimir, Bragi, Saga. Forseti가 하루에 한 번 지난 하루의 판정을 기록된 근거로 다시 판단합니다(최대
500건). 결과가 다르면 사람에게 알립니다. Norns는 새 릴리스가 다르게 판단한 경우와 재현할 수 없는 판단을 구분하고, Mimir는 재현할 수 없는
판단의 조사를 요청합니다.

**아직 없는 부분.** 없습니다.

![8. Judgment coherence 감사. 주요 단계는 fetch recent audit sample (N=1000), re-run judgment on same inputs, coherence_report {mismatches}, classify: rule_change | model_drift | non_determinism, confirm rule delta explains mismatch, object.rule-candidate {type: coherence_alert}, audit alert입니다.](../../diagrams/generated/fdai-agent-workflows-08.ko.svg)

**Exit criteria.**

- 런타임 테스트 `forseti_repeats_its_judgments_and_reports_a_difference`가 통과합니다.

**승격 게이트.** 60일 shadow; mismatch 비율 기준선 캡처;
false-drift-alert 비율 < 5%.

**Anti-scope.** 규칙 변경을 자동으로 롤백하지 않습니다. 모든 경보는
조사용입니다.

## 9. Rollback 예행 연습

**용도.** ActionType의 `rollback_contract`에 선언된 롤백 경로가
실제로 작동하는지 미리 테스트합니다. 인시던트가 발생한 뒤에야 롤백에 문제가 있음을
발견하는 상황을 방지합니다.

**트리거.** Loki 스케줄 (monthly). `fork_config.rollback_rehearsal_scope`
에 기반한 ActionType 서브셋 선택.

**에이전트.** Loki (플래너), Forseti (판정자), Var (승인자), Vidar (rehearser),
Heimdall (관찰기), Saga.

**지금 동작하는 부분.** Loki, Forseti, Var, Thor, Heimdall, Vidar, Saga. shadow 변경의 모의 실행이 현재 값을 읽고, Vidar가 되돌릴 때 복원할
값을 `rehearsed` 롤백으로 기록합니다. Loki는 한 달에 한 번 `fdai-drill: allowed` 태그가 있는 리소스에서 실제 되돌리기도 제안합니다. 승인하면
FDAI가 해가 없는 태그 하나를 추가하고, 인벤토리에 나타난 것을 확인한 뒤 다시 제거합니다.

**아직 없는 부분.** 태그 변경이 아닌 작업의 월간 예행 연습입니다.

![9. Rollback 예행 연습. 주요 단계는 proposed_action {rehearse_rollback, action_type_id}, verdict = hil (all rehearsals HIL), approval, verdict {execute}, apply mutation in shadow env, invoke rollback per rollback_contract, observe post-rollback state, state matches pre-mutation baseline?, audit {rehearsal_result, deviation}입니다.](../../diagrams/generated/fdai-agent-workflows-09.ko.svg)

**Exit criteria.**

- 런타임 테스트 `a_shadow_change_rehearses_its_own_rollback`와
  `once_a_month_a_real_undo_is_rehearsed_where_the_owner_allows_it`가 통과합니다.

**승격 게이트.** 각 ActionType 별 3회 성공적 예행 연습 후 shadow
밖에서 강제 적용 모드 자격. 예행 연습 cadence는 Loki 스케줄로 강제된다.

**Anti-scope.** 프로덕션 롤백 아님 (Vidar가 실제 실패에 반응할 때
실제 경로 사용).

## 10. 회고적 가정 분석

**용도.** 감사 로그의 과거 인시던트를 다른 규칙 구성으로 다시 판단하여
"당시에 이 규칙이 있었다면 인시던트를 예방했을까?"에 답합니다.
이는 Mimir의 규칙 승격 결정에 중요합니다.

**트리거.** 수동 (Bragi를 통해 운영자) 또는 scheduled
(post-incident).

**에이전트.** Saga (데이터 출처), Forseti (re-judge), Norns (delta
분석), Mimir (룰 평가), Bragi (리포트).

**지금 동작하는 부분.** Forseti, Norns, Mimir, Var, Saga. 사람이 학습된 변경을 활성화하기 전에 Mimir가 이전 판정을 최대 200건까지 다시
판단해, 사람 없이 실행될 건수, 사람이 필요한 건수, 제안되지 않을 건수를 보여줍니다. 운영자는 콘솔에서 초안 규칙과 작업에 대해서도 같은 질문을 할 수 있습니다.

**아직 없는 부분.** Bragi와 대화하면서 묻는 기능과, 인벤토리를 검사하는 규칙의 가정 분석입니다.

![10. 회고적 가정 분석. 주요 단계는 if rule X existed on 2026-07-01, what would have happened?, fetch audit slice, fetch rule X (shadow overlay), replay with overlay, what-if verdicts, delta analysis, diff summary, report입니다.](../../diagrams/generated/fdai-agent-workflows-10.ko.svg)

**Exit criteria.**

- 런타임 테스트 `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment`와
  `an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it`가 통과합니다.
- 재생은 판단만 하며 액션을 다시 실행하지 않습니다.

**승격 게이트.** 적용 안 됨 (이 워크플로우는 본질적으로 shadow - 절대
변경을 실행하지 않음).

**Anti-scope.** Saga 감사 로그는 수정하지 않습니다. 오버레이는 읽는 시점의
변환 결과입니다.

## 11. Operational 준비 상태 인계

**용도.** 개발팀에서 운영팀으로 인계하는 경계를 통제합니다. 개발팀이 소유한 범위가
운영팀의 책임이 되기 전에 누적된 거버넌스, 보안, RBAC, 신뢰성 상태를 검토하고
판정 하나(`clear` / `needs_review` / `blocked`)를 반환합니다. 권한이 과도한 워크로드 신원,
Owner 역할이 있는 게스트, 백업 누락처럼 변경별 검토가 놓치는 공백을 찾아냅니다.
어느 한 변경이 공백 전체를 만든 것은 아니기 때문입니다. 전체 설계:
[operational-readiness-ko.md](../operations/operational-readiness-ko.md).

**트리거.** Huginn이 `ownership_transfer` 신호 (인계 PR 라벨,
`lifecycle-stage: handoff` 태그, 또는 운영자 `request_ops_handoff`) 을
정규화 - 대상 범위, submitter, 대상 환경을 실음.

**에이전트.** Huginn (수집기), Mimir (적용 룰 집합), Forseti (판정자 /
ReadinessReport), Var (차단된 인계 + 제안된 fix에 대한 HIL 승인자),
Thor (승인된 fix의 실행기), Saga (auditor).

**지금 동작하는 부분.** Huginn, Forseti, Bragi, Saga. 리소스 그룹의 `lifecycle-stage: handoff` 태그나 종류가 `ownership_transfer`로 끝나는
신호가 검토를 한 번 시작합니다. Forseti가 그 범위의 열린 발견 사항을 세고, 넓은 권한과 누락된 백업을 알려줍니다. 결과는 `clear`, `needs_review`,
`blocked` 중 하나이며, `clear`가 아니면 사람에게 알립니다.

**아직 없는 부분.** PR 라벨에서 신호를 만드는 기능입니다.

![11. Operational 준비 상태 인계. 주요 단계는 object.ownership-transfer {scope, submitter, environment}, applicable rules for scope, rule set (+ profile mode), run assurance-twin + deploy-preflight over scope, compose ReadinessReport (clear|needs_review|blocked), audit {verdict, blocks_handoff}, request approval + shadow remediation-PR proposals, approved fixes, object.action-run {result}입니다.](../../diagrams/generated/fdai-agent-workflows-11.ko.svg)

**Exit criteria.**

- 런타임 테스트 `a_handover_is_reviewed_with_the_open_findings_of_its_scope`와
  `a_handover_tag_asks_once_and_the_review_names_wide_rights_and_missing_backups`가 통과합니다.

**승격 게이트.** 환경 당 30일 shadow; 주입된 critical 아이덴티티
패턴에 대해 false 부정 zero; 차단 발견 사항의 false-positive 비율
< 5%.

**Anti-scope.** fix를 직접 실행하지 않음 (제안만; RBAC fix는
`remediate.right-size-role`로 HIL 라우팅). 환경 모델을 정의하지 않음
([scope-expansion-ko.md](../fork-and-sequencing/scope-expansion-ko.md) 를 consume). per-deploy 체크가
아님 (그것은 [deployment-preflight-ko.md](../deployment/deployment-preflight-ko.md)).

## 12. Scheduled 통제된 Python 작업

**용도.** 작성 화면에 VM 신원을 제공하거나 셸 텍스트를 받지 않고,
변경할 수 없는 생성된 Python 산출물을 인벤토리에서 선택한 GPU VM 하나에서
실행합니다.

**트리거.** 대상 Resource와 `PythonTask` 산출물 연결을 포함해 스케줄러가
구체화한 엄격한 5필드 cron 예약입니다.

**에이전트.** Bragi는 authoring translation, Forseti는 risk 판정, Var는 Owner HIL
승인, Thor는 Managed Run Command 실행, Saga는 감사 기록을 담당합니다.
현재 런타임은 이러한 책임을 콘솔, Huginn의 예약 확인, Forseti, Var, 격리 실행기에 매핑합니다.

**지금 동작하는 부분.** Huginn, Forseti, Var, Thor, Heimdall, Saga. Owner가 콘솔에서 버전이 있는 작업을 저장하고, Linux 가상 머신 하나에서 실행할
시각을 UTC 기준 5필드 cron 식으로 예약합니다. Huginn이 예약 시각마다 신호 하나를 만들고, 사람이 실행할 때마다 승인하며, 실행기가 작업을 한 번
시작합니다. 실행기 밖으로는 종료 코드만 나갑니다. 작업이 한 일은 되돌릴 수 없으며, 승인 요청에 그렇게 적습니다.

**아직 없는 부분.** GPU 드라이버처럼 실행 전에 머신을 확인하는 검사와 Bragi를 통한 작성입니다.

![12. Scheduled 통제된 Python 작업. 주요 단계는 raw operator_request {artifact_ref, target}, canonical Event plus trusted inventory context, validate ActionType, capability, freshness, blast radius, Owner HIL request, approval, tool.run-python-on-vm, stage, rehash cache, preflight, bounded execute, VmTaskRun receipt입니다.](../../diagrams/generated/fdai-agent-workflows-12.ko.svg)

**Exit criteria.**

- 런타임 테스트 `a_schedule_runs_a_stored_task_after_a_person_approves_each_run`가 통과합니다.

**승격 게이트.** 14일 및 shadow 계획 30개, accuracy >= 99%, 정책 escape zero,
Owner가 이 작업의 실제 적용을 켜기 전에 명시적으로 검토해야 합니다.

**Anti-scope.** VM을 provision 하거나 패키지 또는 driver를 설치하거나 셸
명령을 받거나 출처를 이벤트 버스로 전달하거나 risk 게이트를 우회하지 않습니다.

## 13. Detection 준비 상태 assurance

**용도.** 대상별 탐지 파이프라인 신호를 6개 차원(발견, 수집기 구성, 텔레메트리,
감지기 연결, 파이프라인 커버리지, 액션 거버넌스)에 걸쳐 종합하여 권위 있는 준비 상태
판정 하나를 만듭니다. 불완전하거나 형식이 잘못되었거나 오래된 탐지 커버리지로는
해당 대상의 자동 실행 판정이 `shadow`보다 높아질 수 없게 합니다.

**트리거.** raw ingress 토픽에 도착하는 `detection.readiness.observed`
이벤트 - 대상 및 pass 당 준비 상태 차원 하나씩.

**에이전트.** Huginn은 원시 관측을 수집하고 멱등성 키로
중복을 제거합니다. Heimdall은 완료된 검사의 6개 차원 관측을 리소스별
준비 상태 판단(`ready`, `partial`, `blocked`, `stale`, `unauthorized`,
`unknown`) 하나로 종합하여 `object.drift`를 발행합니다. 진행 중인 검사는
완료될 때까지 시간이 겹치거나 이후에 시작한 검사로 대체하지 않으며, 완료된
drift를 같은 리소스의 새 검사에 대해 다시 발행하지 않습니다.
Muninn은 리소스당 정확히 하나의 영속 스냅샷을 보존하며 `generated_at`을
기준으로 중복되거나 순서가 어긋난 전달을 거부합니다. Saga는 그 결과인
state-snapshot 전환의 감사 기록을 남깁니다. Forseti는 자신의 drift 스트림에 준비 상태 판단을
기록하되 위험 판정을 생성하지 않습니다. 이후 해당 리소스의 준비 상태 상한이
필요 수준 미만인 동안에는 그 리소스의 자동 실행 판정을 `hil`로
강등합니다. Bragi는 운영자 표시를 담당하도록 계획되어 있으며, 현재 런타임은
아직 탐지 준비 상태 트래픽을 Bragi로 라우팅하지 않습니다.

**지금 동작하는 부분.** Heimdall, Forseti, Bragi, Saga. Heimdall이 리소스 점검의 상태를 `ready`, `stale`, `unknown`으로 보고합니다.
`ready`가 아니면 모든 변경에 사람이 필요하고, 점검이 멈추면 사람에게 알립니다. Heimdall은 여섯 차원으로 리소스별 상태도 판단합니다. `blocked`
리소스에는 항상 사람이 필요하고, `partial` 리소스는 측정값에서만 효과가 보이는 변경에 사람이 필요합니다.

**아직 없는 부분.** 없습니다.

**Exit criteria.**

- 런타임 테스트 `without_a_working_resource_check_every_change_needs_a_person_and_people_are_told`와
  `a_resource_that_nobody_measures_or_judges_needs_a_person`가 통과합니다.

**승격 게이트.** 대상별 30일 shadow; false-ready 스냅샷 zero; stale 탐지
p99 < 15분.

**Anti-scope.** 액션 자체를 실행하거나 검증하지 않으며, risk verdict를
직접 생성하지 않고(일반 이벤트 경로에서 발생한 판정만 강등), 불완전하거나
형식이 잘못된 관측 집합을 ready로 취급하지 않으며, 늦거나 중복된
스냅샷에 대한 Muninn의 순서 및 중복 제거 검사를 우회하지 않습니다.

## 14. 워크플로우 카탈로그 요약

| # | 이름 | 트리거 | 기본 에이전트 | 강제 적용 전제조건 |
|---|------|---------|---------------|-----------------|
| 1 | Cost-aware 교정 | 표류 / anomaly | Heimdall + Njord | 비용 예측 MAPE < 20% |
| 2 | Predictive 규모 | Freyr 예측 (hourly) | Freyr | 예측 MAPE < 15%, FP < 5% |
| 3 | DR 훈련 orchestration | Loki 스케줄 (weekly) | Loki | 3회 shadow 훈련 clean |
| 4 | 재정의 -> 발견 | Var 재정의 이벤트 | Var | 전환율 기준선 |
| 5 | Security 에스컬레이션 | Forseti RBAC 거부 | Forseti | Critical FN zero, FP < 5% |
| 6 | 인계 -> 기능 | Saga issue 생성 | Saga | 전환 기준선, FC < 2% |
| 7 | 에이전트 상태 성능 저하 | Heimdall 탐색 | Heimdall | 모든 성능 저하 테스트 |
| 8 | Judgment coherence 감사 | Forseti self-test | Forseti | Drift-alert FP < 5% |
| 9 | Rollback 예행 연습 | Loki 스케줄 (monthly) | Loki | ActionType 당 3회 예행 연습 |
| 10 | 회고적 가정 분석 | Operator 또는 post-incident | Bragi | (본질적으로 shadow) |
| 11 | Operational 준비 상태 인계 | `ownership_transfer` 신호 | Forseti | env당 30일 shadow, critical FN zero, FP < 5% |
| 12 | Scheduled 통제된 Python 작업 | Strict cron 예약 | Forseti + Thor | 계획 30개, accuracy >= 99%, escape zero, Owner HIL |
| 13 | Detection 준비 상태 assurance | `detection.readiness.observed` | Heimdall | 대상별 30일 shadow, false-ready zero, stale p99 < 15분 |
## Next 단계

| 학습 주제 | 읽기 |
|----------|------|
| 위에서 참조된 판테온 역할 | [agent-pantheon.md](agent-pantheon-ko.md) |
| 각 워크플로우를 착지시키는 웨이브 계획 | [agent-pantheon-implementation.md § Wave 7](agent-pantheon-implementation-ko.md#11-wave-7---shadow-로-cross-agent-workflows) |
| 각 워크플로우가 소비하는 ActionType 스키마 | [action-ontology.md](../decisioning/action-ontology-ko.md) |
| 각 판정이 대응하는 risk 분류 | [risk-classification.md](../decisioning/risk-classification-ko.md) |
