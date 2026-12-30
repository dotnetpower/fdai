---
title: 에이전트 워크플로우
translation_of: agent-workflows.md
translation_source_sha: 0f875b94faf80ac255e406471aa3e39e529b6c0c
translation_revised: 2026-12-26
---

# 에이전트 워크플로우

이 문서는 여러 에이전트가 함께 일하는 흐름 13개를 설명합니다. 흐름마다 무엇이 시작하는지, 지금 무엇이
동작하는지, FDAI가 무엇을 일부러 뺐는지, 어떤 테스트가 확인하는지 적었습니다. 모든 흐름은 shadow로 시작하며,
shadow에서는 Azure를 바꾸지 않습니다.

> **범위:** 워크플로우는 특정 고객에 종속되지 않습니다. 예시에 사용된 구체적인 리소스 이름은 자리 표시자입니다([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
>
> **계약:** 모든 단계는 소유자가 하나인 토픽의 이벤트입니다([agent-pantheon.md § 6.1](agent-pantheon-ko.md#61-타입이-지정된-포트) 참고).
> 에이전트는 다른 에이전트를 직접 호출하지 않습니다. 모든 승인은 Var를 거치고, Saga가 모든 단계를 기록합니다.
>
> **프로세스 워크플로우는 다릅니다.** [`rule-catalog/workflows/`](../../../rule-catalog/workflows)의 파일은 프로세스
> 엔진이 실행하는 프로세스입니다. `predictive-scale`과 선택적 `cost-aware-remediation` 패키지는 이 문서의 흐름과 ID가
> 같습니다. 나머지 흐름 11개는 에이전트 코드에만 있습니다. 프로세스 엔진은
> [process-automation.md](../decisioning/process-automation-ko.md)에서 설명합니다.

## 구현 상태

### 구현 범위

15개 에이전트는 Rust 런타임에서 이 흐름을 기본 shadow로 실행합니다. 테스트는
[`agent_runtime/tests.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tests.rs)에 있으며 실제 PostgreSQL에서 실행합니다. 2026-12-25에
Azure Container Apps와 AKS에 임시로 설치해 승인된 변경, 되돌리기, 장애 조치, 흐름 12를 실행했습니다. 확인한 내용은
*Azure의 실제 변경* 표에 있습니다. *implemented*는 이 설계가 요구하는 일을 흐름이 모두
한다는 뜻입니다. 아래 각 절에 범위에서 뺀 부분과 이유도 적었습니다.

| 흐름 | 상태 | 테스트 |
|------|------|--------|
| 1. Cost-aware fix | implemented | `an_approval_shows_the_values_and_the_price_of_a_change` |
| 2. Predictive scale | implemented | `a_change_that_takes_long_is_continued_and_never_starts_over` |
| 3. DR drill orchestration | implemented | `a_drill_restores_the_resource_and_counts_its_problems` |
| 4. Override -> Discovery | implemented | `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment` |
| 5. Security escalation | implemented | `security_events_of_one_person_become_one_message_with_a_counter` |
| 6. Handoff -> Capability | implemented | `an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it` |
| 7. Agent health degradation | implemented | `an_agent_that_gets_slower_than_usual_is_reported` |
| 8. Judgment coherence audit | implemented | `forseti_repeats_its_judgments_and_reports_a_difference` |
| 9. Rollback rehearsal | implemented | `once_a_month_a_real_undo_is_rehearsed_where_the_owner_allows_it` |
| 10. Retrospective what-if | implemented | `an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it` |
| 11. Operational readiness handoff | implemented | `a_handover_tag_asks_once_and_the_review_names_wide_rights_and_missing_backups` |
| 12. Scheduled governed Python task | implemented | `a_schedule_runs_a_stored_task_after_a_person_approves_each_run` |
| 13. Detection readiness assurance | implemented | `a_resource_that_nobody_measures_or_judges_needs_a_person` |

| 영역 | 상태 | 참고 |
|------|------|------|
| Azure의 실제 변경 | partial | 격리 실행기는 태그, 스토리지 계정·Key Vault·데이터베이스·캐시·컨테이너 레지스트리·네트워크 보안 그룹의 설정, 가상 머신의 ID와 전원, 확장 집합과 App Service 요금제의 인스턴스 개수를 바꾸고 복원합니다. 저장된 Python 작업도 실행하지만 이것은 되돌릴 수 없습니다. 모든 작업은 shadow로 시작합니다. Azure에서 실행한 작업은 다음 표에 있습니다. |
| 측정된 실제 적용 조건 | not-started | 이 문서의 shadow 기간이나 KPI 기준선을 만든 운영 환경이 없습니다. |
| 실제 적용 판정 | not-started | 제거된 Python 런타임의 판정 파일은 삭제했습니다. 새 판정을 쓰는 Rust 프로그램은 없습니다. |
| 순서도 | stale | 설계한 메시지를 보여줍니다. 실제 메시지는 [agent-pantheon.md](agent-pantheon-ko.md#61-타입이-지정된-포트)의 토픽 표에 있습니다. |

**2026-12-25와 2026-12-26에 확인한 Azure의 실제 변경.** *확인*은 Heimdall이 Azure에서 새 값을 다시 읽었다는 뜻입니다. *되돌림*은 Vidar가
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
| 네트워크 보안 그룹이 인터넷에 연 SSH. RDP도 같은 코드를 씁니다. | 예 | 예 | Network Contributor |
| PostgreSQL 서버 또는 컨테이너 레지스트리의 공용 네트워크 액세스. 승인된 프라이빗 엔드포인트가 있을 때만 | 예 | 예 | 리소스의 Contributor |
| 스토리지 계정, SQL 서버, Cosmos DB 계정의 공용 네트워크 액세스. 승인된 프라이빗 엔드포인트가 있을 때만 | 아니요 | 아니요 | Storage Account Contributor, SQL Server Contributor 또는 DocumentDB Account Contributor |
| Redis 캐시의 공용 네트워크 액세스. 승인된 프라이빗 엔드포인트가 있을 때만 | 실행 안 함 | 실행 안 함 | Redis Cache Contributor |
| PostgreSQL이 암호화된 연결만 받음 | 예 | 예 | 서버의 Contributor |
| SQL 데이터베이스의 투명한 데이터 암호화 | 예 | 예 | SQL Security Manager. 실패한 이유를 읽으려면 리소스 그룹의 Reader도 필요 |
| ID가 없는 가상 머신의 시스템 할당 ID | 예 | 예 | Virtual Machine Contributor |
| 가상 머신, 웹앱, 컨테이너 앱의 재시작과 컨테이너 앱 복제본 하나 늘리기 또는 줄이기 | 실행 안 함 | 재시작은 불가능, 복제본은 실행 안 함 | Virtual Machine Contributor, Website Contributor 또는 Container Apps Contributor |

*확인*이 *아니요*인 값은 시험 테넌트의 정책이 이미 설정해 두어 쓰지 못했습니다. *실행 안 함*은 Azure를 흉내 낸 테스트로만 확인한
변경입니다. Azure가 이 종류의 캐시를 더는 만들지 않거나,
아직 Azure에서 실행해 보지 않았기 때문입니다. 승인된 프라이빗 엔드포인트가 없는 레지스트리를 닫는 요청은 실행기가
거부했습니다. Python 작업이 한 일은 Heimdall이 측정할 수 없으므로,
종료 코드가 0이면 실행이 `unverified`로, 아니면 `failed`로 끝납니다.

### 구현 이력

| 날짜 | 상태 | 변경 | 근거 | 남은 작업 |
|------|------|------|------|-----------|
| 2026-12-27 | implemented | 규칙 8개의 실행기와 되돌리기를 AKS에서 실행했습니다. Azure가 받아들인 뒤 포기한 요청을 고쳤습니다. 실행기가 이유를 남기지 않고 17초마다 다시 보내고 있었습니다. | `executor_gateway/tests.rs`, 임시 Azure 설치 | 실제 적용 전환 관문에 쓸 근거를 모읍니다. |
| 2026-12-26 | implemented | 중단 조건에 해당하면 훈련이 바로 끝나고, 메트릭이 없는 훈련은 아무것도 증명하지 않습니다. 실제 변경은 같은 종류의 되돌리기를 확인할 때까지 기다리며, Loki가 그 시험을 제안합니다. | `agent_runtime/tests/safeguards.rs`, `executor_gateway/tests.rs` | 이 확인을 거치는 훈련과 되돌리기 시험을 Azure에서 실행합니다. |
| 2026-12-26 | implemented | 흐름을 완성했습니다. 규칙이 없는 신호에 쓰는 비슷한 사례와 토론, 주간 검토, 월 예산, 두 가지 되돌리기 예행 연습, 원시 메트릭입니다. 나머지는 이유를 적고 범위에서 뺐습니다. | `agent_runtime/tests.rs` | 새로 만든 부분을 배포된 설치에서 실행합니다. |
| 2026-12-26 | implemented | 엄선한 규칙 8개가 찾은 문제를 고치는 실행기를 만들었습니다. 열린 SSH와 RDP 포트, 프라이빗 엔드포인트가 있는데도 열린 공용 네트워크 액세스, PostgreSQL의 암호화된 연결, SQL 데이터베이스 암호화, 가상 머신에 없는 ID입니다. 보안 그룹을 바꿀 때 다른 규칙은 모두 그대로 둡니다. | `change.rs`, `open_port.rs`, `executor_gateway/tests.rs` | 각각 Azure에서 한 번씩 실행합니다. |
| 2026-12-26 | implemented | 사람이 요청한 훈련을 AKS에서 끝까지 실행했습니다. 확장 집합의 인스턴스가 2대에서 1대로 줄었습니다. 10분 뒤 Vidar가 복원을 요청했고, 1분 안에 Azure의 인스턴스가 다시 2대가 되었으며, 사례가 성공으로 저장되었습니다. | 임시 Azure 설치 | 정책이 이미 정해 둔 설정을 써 보고, 실제 적용 조건의 근거를 모읍니다. |
| 2026-12-25 | implemented | 나머지 작업, 되돌리기, Python 작업을 AKS에서 실행했습니다. 길이 없이 보내던 VM 전원 호출, 사라지던 거부 이유, 확인되지 않던 blob 설정, 2분뿐이던 재시도, 두 번째 Core를 시작하던 예약 작업, 가득 찬 승인 목록에 가려지던 긴급 질문, 사람이 요청하면 복원되지 않던 드릴을 고쳤습니다. | `agent_runtime/tests.rs`, `executor_gateway/tests.rs`, 임시 Azure 설치 | 정책이 이미 정해 둔 설정을 써 보고, Azure에서 드릴을 끝까지 실행하고, 실제 적용 조건의 근거를 모읍니다. |
| 2026-12-25 | implemented | 설정, 용량, 전원, 장애 조치, Python 작업의 실행기와 콘솔 제어 화면을 만들고 흐름 12를 연결했습니다. Azure에서 변경, 관측된 효과, 되돌리기를 확인했습니다. | `agent_runtime/tests.rs`, 임시 Azure 설치의 변경 3건 | 나머지 작업을 Azure에서 실행하고 실제 적용 조건의 근거를 모읍니다. |
| 2026-12-25 | implemented | 15개 에이전트를 PostgreSQL 이벤트 로그 위의 Rust 런타임으로 옮기고, 13개 흐름 중 12개를 연결했습니다. 이전 행의 근거는 제거된 Python 런타임입니다. | `agent_runtime/tests.rs` | 배포 환경에서 확인하고, 태그 외 작업의 실행기를 만듭니다. |

### 남은 작업

- [x] 흐름 13개를 Rust 런타임에 모두 연결합니다.
- [x] 범위에서 뺄 부분을 정하고 각 절에 이유를 적습니다.
- [x] 실행기를 Azure에서 한 번씩 실행합니다. Azure가 더는 만들지 않는 Redis 캐시용은 뺍니다.
- [ ] 운영 환경에서 shadow 기간, 정확도, 14절의 목표를 측정합니다.
- [ ] 아직 Python 런타임을 설명하는 실제 적용 판정과 순서도를 바꿉니다.

## 0. 워크플로우 형태

아래 각 절은 같은 항목으로 구성됩니다.

- **용도** - 클라우드를 운영하는 사람이 이 흐름에서 얻는 것.
- **트리거** - 흐름을 시작하는 이벤트나 시각.
- **지금 동작하는 부분** - 참여하는 에이전트와 하는 일. 모든 문장은 코드와 테스트로 확인했습니다.
- **범위에서 뺀 부분** - FDAI가 일부러 만들지 않는 것과 그 이유.
- **테스트** - 흐름을 확인하는 런타임 테스트.
- **Anti-scope** - 이 흐름이 절대 하지 않는 일.

흐름은 객체 타입이나 ActionType을 추가하지 않습니다. `rule-catalog/action-types/`의 카탈로그와
`rule-catalog/vocabulary/object-types/`의 객체 타입을 사용합니다. 새 타입이 필요하면 업스트림 문서를
먼저 바꿉니다.

## 1. 비용을 고려한 수정

**용도.** 누군가 승인하기 전에 수정 비용을 보여줍니다. 작은 수고를 아끼려고 큰 컴퓨팅 비용을 쓰는 일을
막습니다.

**트리거.** 발견 사항, 신호, 예측이 변경 제안으로 이어질 때입니다.

**지금 동작하는 부분.** Njord, Forseti, Var, Thor, Saga. 모든 판정에 비용 방향(`increase`, `decrease`, `none`,
`unknown`)을 담은 `cost_impact`가 붙습니다. 크기나 개수를 바꾸는 변경에는 Njord가 공개 정가로 계산한 월
금액을 더하고, 승인 요청에 표시합니다. 최근 7일 안에 Njord가 같은 범위에서 비용 급증을 찾았다면, 비용을
늘리는 변경은 사람이 승인해야 합니다.

Owner는 콘솔에서 범위별 월 예산도 정할 수 있습니다. Njord가 6시간마다 이번 달 비용을 예산과 비교합니다.
예산을 다 썼을 때 한 번, 지금 속도로 이번 달에 예산을 넘을 것 같을 때 한 번 알립니다.

**범위에서 뺀 부분.** 할인과 예약입니다. 고객의 계약에 따라 다르므로 FDAI는 공개 정가를 보여주고, 가격을
모르면 `not_measured`라고 표시합니다.

![1. Cost-aware 교정. 주요 단계는 object.drift {resource, delta}, typed query {proposed_action, target_resource}, cost_estimate {monthly_delta_usd, confidence}, verdict = auto|hil|deny + cost_annotation, object.verdict {risk_verdict, cost_annotation}, dispatch by risk_verdict, object.action-run {outcome, execution_audit_receipt}, attribution event (async)입니다.](../../diagrams/generated/fdai-agent-workflows-01.ko.svg)

**테스트.** `a_scale_out_during_a_cost_peak_needs_a_person_and_shows_why`,
`an_approval_shows_the_values_and_the_price_of_a_change`,
`a_budget_is_set_by_an_owner_and_reported_once_when_it_is_used_up`.

**Anti-scope.** 예산은 변경을 막지 않습니다. 사람에게 알리기만 합니다.

## 2. Predictive 규모

**용도.** 첫 장애가 난 뒤가 아니라, 리소스가 가득 차기 전에 용량을 늘립니다.

**트리거.** Freyr의 예측에서 측정값이 72시간 안에 90%에 도달할 때입니다.

**지금 동작하는 부분.** Freyr, Forseti, Odin, Var, Thor, Heimdall, Saga. Freyr가 한 번 알리고, 3일이 지나도
달라지지 않으면 한 번 더 알립니다. Forseti가 예측을 `ops.scale-out` 제안으로 바꾸고, 한 리소스에 서로
반대되는 제안이 있으면 Odin이 결정합니다. 승인하면 격리 실행기가 가상 머신 확장 집합이나 App Service
요금제에 인스턴스 하나를 더하고, Heimdall이 새 개수를 확인합니다.

**범위에서 뺀 부분.** 다른 리소스 유형의 크기 변경입니다. 대부분 재시작이나 이전이 필요하고, 안전하게 되돌릴
방법이 없습니다. 예측은 그대로 사람에게 전달됩니다.

![2. Predictive 규모. 주요 단계는 proposed_action {scale_out, target, size}, typed query {resource, recent_signals}, signal_confirm {leading_indicators, confidence}, cost_impact query, cost_estimate, arbitration_request {sre_intent, cost_block}, arbitration_response, verdict {scale_out, size}, dispatch (auto if under ceiling)입니다.](../../diagrams/generated/fdai-agent-workflows-02.ko.svg)

**테스트.** `freyr_warns_before_a_disk_is_full_and_heimdall_settles_forecasts`,
`a_change_that_takes_long_is_continued_and_never_starts_over`.

**Anti-scope.** 플랫폼의 자동 크기 조정 규칙을 대신하지 않습니다. 그 규칙은 계속 동작합니다.

## 3. DR 훈련 orchestration

**용도.** 일부러 장애를 내 봅니다. 실제 인시던트가 나기 전에 감지와 복원이 되는지 알 수 있습니다.

**트리거.** Loki가 일주일에 훈련 하나를 제안합니다. 사람이 요청할 수도 있습니다.

**지금 동작하는 부분.** Loki, Forseti, Var, Thor, Heimdall, Vidar, Norns, Saga. Loki가 복원력 점수가 가장 낮은
리소스를 고르고, 모든 훈련은 사람이 결정합니다. 실제 훈련은 `fdai-drill: allowed` 태그가 있는 리소스에서만
실행합니다. 확장 집합이나 App Service 요금제의 인스턴스 하나를 빼거나, PostgreSQL 서버를 장애 조치합니다.
Heimdall이 훈련 중에 생긴 문제를 세고, 10분 뒤 Vidar가 리소스를 복원합니다. 장애 조치는 한 번 더 장애 조치해서
복원합니다. 훈련의 영향이 너무 커지면 바로 끝냅니다. 기준은
[수명 주기 상태 머신](agent-pantheon-ko.md#72-수명-주기-상태-머신)에 있습니다. 훈련 중의 메트릭이 없으면 `unverified`로
끝나며 복원력 점수를 바꾸지 않습니다.

**범위에서 뺀 부분.** 다른 리소스 유형의 훈련과 리전 전체의 훈련입니다. 훈련은 시험을 거친 복원으로 스스로
끝나야 하는데, FDAI에는 이런 복원 방법이 없습니다.

![3. DR 훈련 orchestration. 주요 단계는 proposed_action {dr_drill, scope, blast_radius}, verdict = hil (drills are always HIL), approval, verdict {execute_drill}, execute rollback / failover in shadow env, observe_request, observations, object.rollback {result, observations, recovery_time}, audit signal, compare to baseline, emit drift signal if MTTR degraded입니다.](../../diagrams/generated/fdai-agent-workflows-03.ko.svg)

**테스트.** `loki_proposes_one_drill_a_week_and_a_person_decides`,
`a_drill_restores_the_resource_and_counts_its_problems`,
`a_drill_that_a_person_asked_for_is_restored_too`,
`a_drill_ends_at_once_when_it_reaches_a_dependent_resource`,
`a_drill_ends_at_once_when_its_target_reaches_a_critical_level`,
`a_drill_without_measurements_proves_no_resilience`.

**Anti-scope.** 연습이며 재해 복구가 아닙니다. 실제 장애 조치는 인시던트에서 시작합니다.

## 4. 재정의 -> 발견

**용도.** 사람이 제안을 거절한 사례에서 배웁니다. 한 규칙을 자주 거절한다면 규칙이 틀렸거나, 너무 넓거나,
예외가 빠졌다는 뜻입니다.

**트리거.** Var가 사람의 결정을 기록할 때입니다.

**지금 동작하는 부분.** Var, Muninn, Norns, Mimir, Forseti. 같은 규칙과 작업을 다섯 번 이상 거절했고 그 비율이
80% 이상이면, Norns가 더는 제안하지 말자고 제안합니다. Mimir가 사람에게 활성화를 요청하고, 활성화되면 다음
판정부터 반영됩니다. 사람이 이 변경을 거절하면 Norns는 근거가 두 배로 쌓일 때까지 기다립니다.

**범위에서 뺀 부분.** 없습니다.

![4. 재정의 -> 발견. 주요 단계는 object.approval {rule_id, override_signal}, signal (batched), rolling count per rule_id, threshold check, object.rule-candidate {rule_id, pattern, proposed_revision}, shadow evaluation on override cases입니다.](../../diagrams/generated/fdai-agent-workflows-04.ko.svg)

**테스트.** `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment`.

**Anti-scope.** 에이전트는 스스로 규칙을 바꾸지 않습니다.

## 5. Security 에스컬레이션

**용도.** 의심스러운 접근을 알립니다. 메시지를 쏟아내지 않고 횟수가 있는 메시지 하나로 알립니다.

**트리거.** Huginn이 거부된 접근이나 Defender 경고처럼 보안에 관한 신호를 받을 때입니다.

**지금 동작하는 부분.** Huginn, Forseti, Heimdall, Bragi, Saga. 보안 이벤트가 사람에게 전달됩니다. 같은 사람의
이벤트가 한 시간 안에 세 번 생기면 critical 이상 하나가 됩니다. 같은 사람의 반복 이벤트는 횟수가 있는 메시지
하나가 되므로 시간당 한도가 필요하지 않습니다.

**범위에서 뺀 부분.** 없습니다.

![5. Security 에스컬레이션. 주요 단계는 object.security-event {initiator, action, severity_hint}, audit, correlate with recent events (rolling window), classify severity: low|medium|high|critical, propose notify_admin_privilege_violation, verdict = auto (governance notification), audit (card sent), escalate {evidence}, page on-call security channel입니다.](../../diagrams/generated/fdai-agent-workflows-05.ko.svg)

**테스트.** `security_events_reach_a_person_and_a_burst_becomes_one_critical_anomaly`,
`security_events_of_one_person_become_one_message_with_a_counter`.

**Anti-scope.** 이 흐름은 권한을 주거나 빼앗지 않습니다.

## 6. 인계 -> 기능

**용도.** 에이전트가 풀지 못한 문제를 다음에 쓸 수 있는 규칙으로 바꿉니다.

**트리거.** 안전한 작업이 없는 신호가 사람에게 전달될 때입니다.

**지금 동작하는 부분.** Forseti, Bragi, Saga, Norns, Mimir. 먼저 Forseti가 같은 리소스 유형에서 잘 끝난 비슷한
사례를 찾고, 에이전트에게 토론을 요청할 수도 있습니다. 두 방법 모두 사람이 결정하는 제안까지만 만듭니다. 풀지
못한 같은 종류의 신호가 다섯 번 쌓이면 Norns가 새 규칙을 제안하고, Mimir가 근거와 함께 초안을 만듭니다. Owner가
콘솔에서 초안의 작업을 고르거나 초안을 버립니다. 그다음부터 에이전트가 그 규칙을 사용하고, 관련된 이전 메시지를
닫습니다. 고친 뒤 다시 생긴 문제는 사람이 결정합니다.

**범위에서 뺀 부분.** 신호가 오기 전에 인벤토리에서 문제를 찾는 검사를 작성하는 일입니다. 잘못된 검사는 모든
리소스에 틀린 결과를 내므로 사람이 작성하고 검토합니다.

![6. 인계 -> 기능. 주요 단계는 object.issue (open), aggregate by fingerprint (rolling), object.rule-candidate {source: handoff, evidence}, shadow evaluation, rule promoted, close_issue signal, comment on GitHub issue + close, capability update (visible in operator briefing)입니다.](../../diagrams/generated/fdai-agent-workflows-06.ko.svg)

**테스트.** `an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it`,
`a_signal_without_a_rule_uses_what_worked_for_similar_signals`,
`the_conclusion_of_a_discussion_becomes_a_dry_run_that_a_person_decides`,
`a_problem_that_returns_after_a_fix_needs_a_person`.

**Anti-scope.** Owner 없이 활성화되는 초안은 없습니다.

## 7. 에이전트 상태 성능 저하

**용도.** 흐름이 깨지기 전에 문제가 있는 에이전트를 알아차립니다.

**트리거.** Heimdall이 주기마다 에이전트를 점검합니다.

**지금 동작하는 부분.** Heimdall, Odin, Bragi, Saga. Heimdall은 2분 동안 보이지 않은 에이전트, 이벤트 처리가 여덟
번 실패한 에이전트, 지난 72시간보다 느려지거나 재시도가 늘어난 에이전트를 보고합니다. Bragi가 한 번 알리고,
Saga는 회복도 기록합니다. Thor, Forseti, Heimdall, Vidar, Saga 중 하나라도 멈춘 동안에는 변경도 멈춥니다. Odin은
주간 검토에 상태가 나쁜 에이전트를 적습니다.

**범위에서 뺀 부분.** 없습니다.

![7. 에이전트 상태 성능 저하. 주요 단계는 probe each agent (heartbeat + KPI), audit event, agent_health_signal {agent, severity, evidence}, apply degradation policy per pantheon 11, briefing_update {impact, mitigation_active}, proactive card to admins입니다.](../../diagrams/generated/fdai-agent-workflows-07.ko.svg)

**테스트.** `a_stopped_agent_is_reported_once_and_the_roster_shows_it`,
`an_agent_that_gets_slower_than_usual_is_reported`, `odin_reviews_the_week_and_people_read_it`.

**Anti-scope.** Heimdall은 에이전트를 다시 시작하지 않습니다. 서비스는 플랫폼이 다시 시작합니다.

## 8. Judgment coherence 감사

**용도.** 같은 사실이 지금도 같은 판정으로 이어지는지 증명합니다.

**트리거.** Forseti가 하루에 한 번 스스로 시험합니다.

**지금 동작하는 부분.** Forseti, Norns, Mimir, Bragi, Saga. Forseti가 지난 하루의 판정을 기록된 근거로 다시
판단합니다(최대 500건). Norns는 새 릴리스가 다르게 판단한 경우와 재현할 수 없는 판단을 구분합니다. 재현할 수
없는 판단은 사람에게 경고로 전달되고, Mimir가 조사를 요청합니다.

**범위에서 뺀 부분.** 없습니다.

![8. Judgment coherence 감사. 주요 단계는 fetch recent audit sample (N=1000), re-run judgment on same inputs, coherence_report {mismatches}, classify: rule_change | model_drift | non_determinism, confirm rule delta explains mismatch, object.rule-candidate {type: coherence_alert}, audit alert입니다.](../../diagrams/generated/fdai-agent-workflows-08.ko.svg)

**테스트.** `forseti_repeats_its_judgments_and_reports_a_difference`.

**Anti-scope.** 이 시험은 규칙이나 이전 판정을 바꾸지 않습니다.

## 9. Rollback 예행 연습

**용도.** 필요해지기 전에 되돌리기가 고장 났는지 알아냅니다.

**트리거.** 모든 shadow 변경, Loki의 월간 제안, 그리고 되돌리기가 되는 것을 아무도 확인하지 않아서 기다리는 실제
변경입니다.

**지금 동작하는 부분.** Loki, Forseti, Var, Thor, Heimdall, Vidar, Saga. shadow 변경의 모의 실행이 현재 값을 읽고,
Vidar가 되돌릴 때 복원할 값을 `rehearsed` 롤백으로 기록합니다. Loki는 한 달에 한 번 `fdai-drill: allowed` 태그가
있는 리소스에서 실제 되돌리기도 제안합니다. 해가 없는 태그 변경과, 확장 집합 또는 App Service 요금제에 인스턴스
하나를 더하는 변경을 번갈아 제안합니다. 승인하면 FDAI가 변경하고, 인벤토리에 나타난 것을 확인한 뒤 이전 값을
복원합니다. 그다음 Heimdall이 이전 값이 있는 인벤토리를 기다립니다. 이것만 실제 변경의 근거가
됩니다([Rollback 계약](agent-pantheon-ko.md#75-rollback-계약과-irreversibility)).

실제 변경이 이 근거를 기다리면 Loki가 태그가 있는 리소스에 같은 종류의 변경을 제안합니다. 종류마다 일주일에 한 번까지
제안합니다.

**범위에서 뺀 부분.** 모든 작업의 월간 예행 연습입니다. 대부분의 작업은 보안 설정을 바꾸며, 보호 설정을 껐다 켜는 것은
위험합니다. FDAI는 변경에 근거가 필요할 때만, Owner가 허용한 리소스에서, 승인을 받은 뒤에 합니다.

![9. Rollback 예행 연습. 주요 단계는 proposed_action {rehearse_rollback, action_type_id}, verdict = hil (all rehearsals HIL), approval, verdict {execute}, apply mutation in shadow env, invoke rollback per rollback_contract, observe post-rollback state, state matches pre-mutation baseline?, audit {rehearsal_result, deviation}입니다.](../../diagrams/generated/fdai-agent-workflows-09.ko.svg)

**테스트.** `a_shadow_change_rehearses_its_own_rollback`,
`once_a_month_a_real_undo_is_rehearsed_where_the_owner_allows_it`,
`the_undo_rehearsal_also_covers_a_change_of_size`,
`a_change_waits_until_somebody_has_seen_its_kind_of_undo_work`,
`an_undo_that_nobody_can_see_proves_nothing`.

**Anti-scope.** 실제 실패를 되돌리는 일이 아닙니다. 그 일은 Vidar가 스스로 시작합니다.

## 10. 회고적 가정 분석

**용도.** 규칙 변경을 활성화하기 전에, 그 변경이 이전 사례를 어떻게 바꿨을지 보여줍니다.

**트리거.** Mimir가 활성화 요청을 준비하거나, 운영자가 콘솔에서 물을 때입니다.

**지금 동작하는 부분.** Forseti, Norns, Mimir, Var, Saga. 사람이 학습된 변경을 활성화하기 전에 Mimir가 이전 판정을
최대 200건까지 다시 판단해, 사람 없이 실행될 건수, 사람이 필요한 건수, 제안되지 않을 건수를 보여줍니다. 운영자는
콘솔에서 초안 규칙과 작업에 대해서도 같은 질문을 할 수 있습니다.

**범위에서 뺀 부분.** Bragi와 대화하면서 묻는 기능입니다. 콘솔에서 이미 답을 볼 수 있습니다. 인벤토리를 검사하는
규칙도 뺐습니다. 가정 분석은 기록된 판정을 읽으며, 인벤토리의 이전 상태는 읽지 않기 때문입니다.

![10. 회고적 가정 분석. 주요 단계는 if rule X existed on 2026-07-01, what would have happened?, fetch audit slice, fetch rule X (shadow overlay), replay with overlay, what-if verdicts, delta analysis, diff summary, report입니다.](../../diagrams/generated/fdai-agent-workflows-10.ko.svg)

**테스트.** `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment`,
`an_owner_gives_a_drafted_rule_its_action_and_the_agents_use_it`.

**Anti-scope.** 가정 분석은 읽기만 합니다. 감사 로그를 바꾸거나 작업을 시작하지 않습니다.

## 11. Operational 준비 상태 인계

**용도.** 개발팀이 운영팀에 범위를 넘기기 전에 검토합니다. 권한이 너무 많은 ID나 빠진 백업처럼, 변경 하나만
봐서는 보이지 않는 빈틈을 찾습니다. 전체 설계:
[operational-readiness-ko.md](../operations/operational-readiness-ko.md).

**트리거.** 리소스 그룹의 `lifecycle-stage: handoff` 태그나 종류가 `ownership_transfer`로 끝나는 신호입니다.

**지금 동작하는 부분.** Huginn, Forseti, Bragi, Saga. Huginn이 새 태그마다 한 번 요청합니다. Forseti가 그 범위의 열린
발견 사항을 세고, 넓은 권한과 누락된 백업을 알려줍니다. 결과는 `clear`, `needs_review`, `blocked` 중 하나입니다.
누군가 요청한 검토이므로, 어떤 결과든 사람에게 알림을 보냅니다.

**범위에서 뺀 부분.** PR 라벨에서 신호를 만드는 기능입니다. FDAI는 GitHub 웹훅을 받지 않으며, 태그나 신호로 같은
검토를 시작할 수 있습니다.

![11. Operational 준비 상태 인계. 주요 단계는 object.ownership-transfer {scope, submitter, environment}, applicable rules for scope, rule set (+ profile mode), run assurance-twin + deploy-preflight over scope, compose ReadinessReport (clear|needs_review|blocked), audit {verdict, blocks_handoff}, request approval + shadow remediation-PR proposals, approved fixes, object.action-run {result}입니다.](../../diagrams/generated/fdai-agent-workflows-11.ko.svg)

**테스트.** `a_handover_is_reviewed_with_the_open_findings_of_its_scope`,
`a_handover_tag_asks_once_and_the_review_names_wide_rights_and_missing_backups`.

**Anti-scope.** 검토는 아무것도 고치지 않으며 배포 점검이 아닙니다
([deployment-preflight-ko.md](../deployment/deployment-preflight-ko.md)). 환경 모델은
[scope-expansion-ko.md](../fork-and-sequencing/scope-expansion-ko.md)에서 정합니다.

## 12. Scheduled 통제된 Python 작업

**용도.** 아무에게도 셸을 주지 않고, 검토한 Python 작업을 정한 시각에 가상 머신에서 실행합니다.

**트리거.** Owner가 콘솔에 저장한 UTC 기준 5필드 cron 식입니다.

**지금 동작하는 부분.** Huginn, Forseti, Var, Thor, Heimdall, Saga. Owner가 콘솔에서 버전이 있는 작업을 저장하고
Linux 가상 머신 하나에 예약합니다. Huginn이 예약 시각마다 신호 하나를 만들고, 사람이 실행할 때마다 승인하며,
실행기가 작업을 한 번 시작합니다. 실행기는 먼저 머신이 켜져 있고 머신의 에이전트가 응답하는지 확인합니다. 실행기
밖으로는 종료 코드만 나갑니다. 작업이 한 일은 되돌릴 수 없으며, 승인 요청에 그렇게 적습니다.

**범위에서 뺀 부분.** GPU 드라이버 검사입니다. 필요한 것은 작업이 가장 잘 알고, 종료 코드로 알릴 수 있습니다.
Bragi와 대화하면서 작업을 작성하는 기능도 뺐습니다. 머신에서 실행되는 코드에는 편집기와 검토가 필요합니다.

![12. Scheduled 통제된 Python 작업. 주요 단계는 raw operator_request {artifact_ref, target}, canonical Event plus trusted inventory context, validate ActionType, capability, freshness, blast radius, Owner HIL request, approval, tool.run-python-on-vm, stage, rehash cache, preflight, bounded execute, VmTaskRun receipt입니다.](../../diagrams/generated/fdai-agent-workflows-12.ko.svg)

**테스트.** `a_schedule_runs_a_stored_task_after_a_person_approves_each_run`.

**Anti-scope.** FDAI는 작업을 위해 가상 머신을 만들지 않고, 패키지나 드라이버를 설치하지 않으며, 셸 명령을 받지
않습니다.

## 13. Detection 준비 상태 assurance

**용도.** 충분히 볼 수 없는 리소스에서 에이전트가 움직이지 못하게 합니다.

**트리거.** Heimdall이 주기마다 리소스 점검 자체를 확인하고, 5분마다 각 리소스를 확인합니다.

**지금 동작하는 부분.** Heimdall, Forseti, Bragi, Saga. Heimdall이 리소스 점검의 상태를 `ready`, `stale`,
`unknown`으로 보고합니다. `ready`가 아니면 모든 변경에 사람이 필요하고, 점검이 멈추면 사람에게 알립니다.

Heimdall은 여섯 차원(발견, 수집기 구성, 텔레메트리, 감지기 연결, 파이프라인 커버리지, 액션 거버넌스)으로 리소스별
상태도 판단합니다. `blocked` 리소스에는 항상 사람이 필요합니다. `partial` 리소스는 측정값에서만 효과가 보이는
변경에 사람이 필요합니다.

**범위에서 뺀 부분.** 없습니다.

**테스트.** `without_a_working_resource_check_every_change_needs_a_person_and_people_are_told`,
`a_resource_that_nobody_measures_or_judges_needs_a_person`.

**Anti-scope.** 이 흐름은 작업을 시작하지 않습니다. 다른 판정을 더 엄격하게 만들 뿐입니다.

## 14. 워크플로우 카탈로그 요약

코드는 ActionType마다 게이트 하나를 강제합니다. 카탈로그가 정한 shadow 기간, 표본 수, 정확도를 채워야 Owner가 실제
변경을 켤 수 있습니다. 마지막 열은 흐름 전체에 대한 설계 목표입니다. 아직 어떤 운영 환경에서도 측정하지 않았고,
코드도 확인하지 않습니다.

| # | 이름 | 시작 | 주 에이전트 | 실제 변경 전의 목표 |
|---|------|------|-------------|---------------------|
| 1 | Cost-aware 교정 | 모든 변경 제안 | Njord, Forseti | 14일, 모든 수정에 비용 표시 |
| 2 | Predictive 규모 | 예측 | Freyr | 30일, 예측 오차 15% 미만, 잘못된 경고 5% 미만 |
| 3 | DR 훈련 orchestration | 주간 제안 | Loki, Vidar | 문제없이 끝난 훈련 3회 |
| 4 | 재정의 -> 발견 | 사람의 결정 | Norns, Mimir | 60일, 제안한 규칙의 거절 10% 미만 |
| 5 | Security 에스컬레이션 | 보안 신호 | Forseti, Heimdall | 30일, 놓친 critical 0건, 잘못된 경보 5% 미만 |
| 6 | 인계 -> 기능 | 풀지 못한 신호 | Norns, Mimir | 90일, 잘못 닫은 메시지 2% 미만 |
| 7 | 에이전트 상태 성능 저하 | 상태 점검 | Heimdall | 30일, 실패 유형마다 1회 시험 |
| 8 | Judgment coherence 감사 | 매일 자체 시험 | Forseti | 60일, 잘못된 경보 5% 미만 |
| 9 | Rollback 예행 연습 | 모의 실행, 월간 제안 | Loki, Vidar | ActionType마다 예행 연습 3회 |
| 10 | 회고적 가정 분석 | 활성화 요청, 운영자 | Mimir | 없음. 읽기만 합니다 |
| 11 | Operational 준비 상태 인계 | 태그나 신호 | Huginn, Forseti | 환경마다 30일, 놓친 critical ID 0건 |
| 12 | Scheduled 통제된 Python 작업 | cron 예약 | Huginn, Thor | 14일과 계획 30개, 99%가 예상대로 |
| 13 | Detection 준비 상태 assurance | 상태 점검 | Heimdall, Forseti | 30일, 잘못 ready로 본 리소스 0건 |

## 다음 단계

| 학습 주제 | 읽기 |
|----------|------|
| 15개 에이전트와 토픽 | [agent-pantheon-ko.md](agent-pantheon-ko.md) |
| 만든 것과 남은 것 | [agent-pantheon-implementation-ko.md](agent-pantheon-implementation-ko.md) |
| 에이전트가 문제를 토론하는 방법 | [conversational-deliberation-ko.md](conversational-deliberation-ko.md) |
| ActionType 스키마 | [action-ontology.md](../decisioning/action-ontology-ko.md) |
| 위험이 경로로 이어지는 방법 | [risk-classification.md](../decisioning/risk-classification-ko.md) |
