---
title: FDAI 기능 준비 상태 평가
description: 제품 기능 52개가 지금 하는 일, 실행을 확인한 곳, 남은 일을 정리합니다.
translation_of: functional-readiness.md
translation_source_sha: 508551d2ab9eddd168317c55b660d5dfe5cf2aa0
translation_revised: 2026-12-31
---

# FDAI 기능 준비 상태 평가

이 평가는 [기능정의서](functional-specification-ko.md)의 각 기능이 어디까지 왔는지, 무엇이 증명하는지, 무엇이
남았는지 알려 줍니다. 코드가 있다는 이유만으로 기능이 준비된 것은 아닙니다. 누군가 실제로 동작하는 모습을
보아야 합니다.

> **기준:** 2026-12-27, 이 저장소의 Rust 코드와 2026년 12월의 Azure 점검입니다. 이전 평가는 2026-12-08에
> 제거한 Python 코드를 설명했으므로 그 결과는 더 이상 유효하지 않습니다. 코드를 읽는 동안 어떤 설치도 바꾸지
> 않았으며, 이 평가를 위해 테스트를 실행하지 않았습니다.

**전체:** <span class="fdai-readiness-badge" data-readiness="ready">Ready 1/52</span> <span class="fdai-readiness-badge" data-readiness="partial">Partial 50/52</span> <span class="fdai-readiness-badge" data-readiness="blocked">Blocked 0/52</span> <span class="fdai-readiness-badge" data-readiness="planned">Planned 1/52</span> <span class="fdai-readiness-badge" data-readiness="not-assessed">미평가 0/52</span>

이 숫자는 기능의 수입니다. 여러분의 설치가 정상인지는 알려 주지 않습니다.

## 표 읽는 방법

| 열 | 의미 |
|----|------|
| **상태** | [준비 상태 정의](functional-specification-ko.md#준비-상태-정의)를 따릅니다. *Ready*에는 동작하는 코드와 관찰 기록이 있고, 남은 필수 작업이 없어야 합니다. |
| **되는 일** | 현재 코드가 하는 일과 주요 소스 파일 |
| **실행을 본 곳** | *Azure*는 실제 설치나 실제 리소스입니다. *로컬*은 실행 중인 로컬 설치입니다. *테스트에서만*은 자동 테스트에서만 실행했다는 뜻입니다. |
| **남은 일** | 기능이 준비되기 전에 부족한 것 |

무엇인가를 바꾸는 모든 기능에는 세 가지 사실이 적용됩니다.

- **모든 실제 변경은 사람이 승인합니다.** 요청한 사람이 아닌 다른 사람이 동의해야 합니다.
- **실제 변경은 꺼져 있습니다.** 각 액션 유형은 Owner가 켤 때까지 shadow로 남습니다.
- **설명은 기능이 아닙니다.** FDAI는 약 8,635개 카탈로그 규칙 중 114개를 평가하고 액션 16개를 수행합니다.
  나머지 카탈로그는 참고 자료입니다.

## F01. 운영 환경

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f01-1">F01.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core가 자신의 신원으로 읽을 수 있는 구독을 발견하고, Console이 구독별 진행 상황을 보여 줍니다. [`discovery_progress.rs`](../../../services_rs/core-control-plane/src/azure_inventory_observer/discovery_progress.rs) | Azure와 로컬, 2026-12-27 | 권한이 없는 구독과 50개가 넘는 구독. |
| <span id="f01-2">F01.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Owner가 서비스 목표, 응답 시간, 예산, 백업 나이, 복구 시간을 정합니다. 변경은 영향 한도를 읽습니다. [`objectives.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/objectives.rs) | 배포에서 확인하지 않음 | 알림과 장애에는 점검 기간과 진행 중인 작업이 표시됩니다. 점검 기간이 알림을 멈추거나 변경을 허용하지는 않습니다. |
| <span id="f01-3">F01.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Approver나 Owner가 에이전트마다 스튜어드를 정합니다. 할당은 권한을 주지 않습니다. [`part1_pantheonagentmeta.rs`](../../../console_rs/src/domains/agents/part1_pantheonagentmeta.rs) | 배포에서 확인하지 않음 | 할당을 읽는 에이전트가 없으므로, 스튜어드가 없어도 알리지 않습니다. |

## F02. 리소스 및 관계

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f02-1">F02.1</span> | <span class="fdai-readiness-badge" data-readiness="ready">Ready</span> | Core가 구독의 모든 리소스를 읽고 최신 상태로 유지하며, 사라진 리소스를 표시합니다. [`mod.rs`](../../../services_rs/core-control-plane/src/azure_inventory_observer/mod.rs) | Azure, [2026-12-27에 실제 데이터와 비교](https://github.com/dotnetpower/fdai/issues/3525) | 구독이 몇 개인 설치 하나에는 없음. 중지된 AKS 클러스터는 보지 못했습니다. |
| <span id="f02-2">F02.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 리소스 사이의 링크는 Azure 데이터에서 나오며, 공격 경로가 이를 사용합니다. [`operating-ontology.md`](../../../docs/roadmap/architecture/operating-ontology.md) | Azure, 2026-12-27에 공격 경로를 비교 | Azure가 알려 주지 않을 때, 리소스가 어떤 서비스나 애플리케이션에 속하는지. |
| <span id="f02-3">F02.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | PostgreSQL이 이전 상태를 보관하고, 없는 리소스와 읽지 못한 리소스를 구별합니다. [`temporal_causal_worker.rs`](../../../services_rs/core-control-plane/src/temporal_causal_worker.rs) | 배포에서 확인하지 않음 | 실제 설치에서 이력이 얼마나 오래 남는지, 그리고 그 복원. |

## F03. 관측 및 예방과 예측

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f03-1">F03.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 수집기가 메트릭, 로그, 리소스 상태, Kubernetes를 읽습니다. 빈 곳은 측정하지 않음으로 표시합니다. Core는 인증서와 비밀과 키가 만료되기 전에 알립니다. [`telemetry_series_collector.rs`](../../../services_rs/core-control-plane/src/telemetry_series_collector.rs) | Azure의 AKS 관찰기, 2026-12-27 | 한 설치에서 다른 수집기와 측정된 범위. |
| <span id="f03-2">F03.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Heimdall이 오류, 가용성, 응답 시간을 Owner의 목표와 비교하고, 예산이 빠르게 줄면 알립니다. [`objectives.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/objectives.rs) | 테스트에서만 | 목표가 있는 실제 서비스와 지연에 대한 목표. |
| <span id="f03-3">F03.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Freyr가 늘어나는 부하를 보고 새 크기를 제안하며, Thor가 인스턴스 수를 바꿀 수 있습니다. [`domain.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/domain.rs) | Azure, 확장 집합과 플랜의 인스턴스 수, 2026년 12월 | 실제 부하의 예측과 리전 할당량. |
| <span id="f03-4">F03.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core가 발견, 텔레메트리, 규칙, 액션이 없는 리소스를 알려 줍니다. 반복되는 경보는 묶습니다. [`readiness.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/readiness.rs) | 테스트에서만 | 측정한 거짓 경보 비율. FDAI는 약 8,635개 카탈로그 규칙 중 114개를 평가합니다. |

## F04. 인시던트

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f04-1">F04.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 강한 근거나 사람이 인시던트를 엽니다. 모든 단계를 감사 항목과 함께 저장합니다. [`incident_promotion.rs`](../../../services_rs/core-control-plane/src/pantheon_control_loop/incident_promotion.rs) | 로컬 | 실제 Azure 중단. 개발 예외를 읽는 것이 없습니다. |
| <span id="f04-2">F04.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 에이전트와 사람이 측정된 원인과 이전 조치를 봅니다. Console이 원인 체인을 보여 줍니다. [`background.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/background.rs) | 테스트에서만 | 지목한 원인이 얼마나 자주 맞는지. |
| <span id="f04-3">F04.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 서비스 인시던트는 확인된 변경 뒤에만 끝납니다. 오퍼레이터가 인시던트에서 변경을 요청할 수 있습니다. [`incident_recovery.rs`](../../../services_rs/core-control-plane/src/pantheon_control_loop/incident_recovery.rs) | 테스트에서만 | Azure에서 요청부터 관찰한 효과까지 이어진 인시던트. 공유한 인시던트가 실제 채널에 도착한 기록. |

## F05. 복원력 및 복구

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f05-1">F05.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Owner가 허용한 것보다 오래된 백업을 Heimdall이 알립니다. [`recovery_points.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/recovery_points.rs) | 배포에서 확인하지 않음 | 백업을 복원하거나 복원 시간을 재는 기능이 없습니다. |
| <span id="f05-2">F05.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 승인 후 실행기가 PostgreSQL 서버를 다른 영역으로 옮깁니다. [`change.rs`](../../../crates/core/fdai-agents/src/change.rs) | Azure, 2026년 12월 | 복원 훈련이 없습니다. 되돌리기, 측정한 시간, 두 번째 리전도 없습니다. |
| <span id="f05-3">F05.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 소유자가 태그한 리소스에 Loki가 훈련을 제안합니다. 인스턴스 하나를 제거하고 되돌립니다. [`domain.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/domain.rs) | Azure, 2026-12-26 | 다른 종류의 장애와, 사용자 영향을 재는 중지 조건. |

## F06. 변경 및 아키텍처

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f06-1">F06.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Console이 변경 요청, 달력, 규칙을 저장하고 계획된 변경을 판단합니다. [`changes.rs`](../../../console_rs/src/domains/changes.rs) | 배포에서 확인하지 않음 | 동결 기간과 다른 사람이 그 리소스에서 작업하는 동안에는 Thor가 Owner의 승인을 기다립니다. 그 밖의 판단 결과는 Thor의 변경을 막지 않습니다. |
| <span id="f06-2">F06.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core가 규칙 114개를 평가하고 Forseti가 위험 표로 발견 항목마다 판단합니다. [`forseti.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/forseti.rs) | Azure | 나머지 카탈로그 규칙은 참고 자료입니다. Terraform 상태와 비교하지 않습니다. |
| <span id="f06-3">F06.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 명령 하나가 아키텍처 리뷰의 근거를 검사합니다. [`arb_and_arch.rs`](../../../tools_rs/fdai-deployment-cli/src/ops/arb_and_arch.rs) | 로컬, 2026-12-27 | 실행하는 CI 작업이 없고, 리뷰를 단계별로 진행하는 프로세스도 없습니다. |

## F07. 비용 거버넌스

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f07-1">F07.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core가 Azure에서 리소스별 일일 비용을 읽습니다. [`cost_collection.rs`](../../../services_rs/core-control-plane/src/cost_collection.rs) | Azure에 대한 쿼리만 | 수집기를 배포에서 실행한 적이 없습니다. 팀별로 나누지 않습니다. |
| <span id="f07-2">F07.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Owner가 월 예산을 정하고, 비용이 예산을 넘을 것 같으면 Njord가 알립니다. [`domain.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/domain.rs) | 테스트에서만 | 실제 비용 데이터와 예측 오차. |
| <span id="f07-3">F07.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 제안에 변경이 월 비용에 주는 영향이 보입니다. [`cost.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/cost.rs) | 테스트에서만 | 실제 데이터의 절감액과 서비스에 대한 위험. |
| <span id="f07-4">F07.4</span> | <span class="fdai-readiness-badge" data-readiness="planned">Planned</span> | 실현된 절감의 정의가 있습니다. 변경 전후의 청구를 비교하는 Rust 코드는 없습니다. [`goals-and-metrics.md`](../../../docs/roadmap/architecture/goals-and-metrics.md) | - | 기능 전체. |

## F08. 작업 및 워크플로

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f08-1">F08.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 카탈로그가 액션마다 위험과 되돌리는 방법을 설명합니다. 실행기는 그중 16개를 수행합니다. [`README.md`](../../../rule-catalog/action-types/README.md) | Azure, 2026년 12월 | 나머지 액션은 설명뿐이며, 요청하면 거절합니다. |
| <span id="f08-2">F08.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 비용, 용량, 복원력 전문 에이전트가 의견을 내고 Odin이 조정합니다. [`domain.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/domain.rs) | 테스트에서만 | 계획과 오퍼레이터의 선택 비교. |
| <span id="f08-3">F08.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 발견 항목, 신호, 사람, 일정이 작업을 시작합니다. 저장한 Python 작업은 실행마다 승인을 받아 일정대로 실행됩니다. [`tasks.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tasks.rs) | Azure의 Python 작업, 2026년 12월 | 여러 단계 워크플로에는 실행기가 없습니다. |
| <span id="f08-4">F08.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Thor가 안전장치를 확인하고 dry run을 한 뒤 사람에게 묻고 변경합니다. Heimdall이 효과를 확인하고 Vidar가 되돌립니다. [`thor.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/thor.rs) | Azure, 2026년 12월, 현재 안전장치 이전 | 현재 안전장치를 Azure에서 실행한 적이 없습니다. 실제 적용 근거가 있는 액션 유형이 없습니다. |

## F09. 운영자 조사 및 협업

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f09-1">F09.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 채팅이 저장한 데이터로 답하고, 출처를 밝히고, 변경 양식을 준비합니다. [`turn_record.rs`](../../../console_rs/src/domains/chat/turn_record.rs) | 로컬, 2026-12-27 | 배포한 Console과 채팅 보존 기간. |
| <span id="f09-2">F09.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 에이전트가 발견 항목을 백그라운드에서 논의하고, 사람이 참여할 수 있습니다. 사람이 조사를 시작하면 뒤에서 실행하고 답을 목록에 남깁니다. [`background_tasks.rs`](../../../console_rs/src/repos/operations/background_tasks.rs) | 테스트에서만 | 콘솔이 다시 시작되면 진행 중이던 조사가 끝납니다. |
| <span id="f09-3">F09.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 경보가 Console, webhook, Slack, Teams, 메일로 갑니다. 반복은 묶습니다. 승인을 기다리는 실제 변경을 알리고, 요청이 끝나기 전에 한 번 더 알립니다. [`operational_alert_dispatcher.rs`](../../../services_rs/core-control-plane/src/operational_alert_dispatcher.rs) | 배포에서 보낸 테스트 메일, 2026년 12월 | 배포에서 받는 사람에게 도착한 경보. 당직 일정이 없습니다. |
| <span id="f09-4">F09.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 스튜어드가 에이전트를 인계하고, 채팅은 그 사람에게 남습니다. [`part1_pantheonagentmeta.rs`](../../../console_rs/src/domains/agents/part1_pantheonagentmeta.rs) | 배포에서 확인하지 않음 | 다음 사람을 위한 열린 작업 요약. |

## F10. 지식 및 규칙

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f10-1">F10.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Console이 스캔본을 포함한 문서를 읽고 텍스트와 버전을 저장합니다. [`document_upload_parser.rs`](../../../console_rs/src/repos/governance/document_upload_parser.rs) | 로컬 | 배포에서 업로드부터 삭제까지. |
| <span id="f10-2">F10.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 검색이 저장한 텍스트를 찾고 출처와 버전을 보여 줍니다. [`catalog_documents.rs`](../../../console_rs/src/repos/governance/catalog_documents.rs) | 로컬 | 검색은 의미가 아니라 단어를 비교합니다. 측정한 품질이 없습니다. |
| <span id="f10-3">F10.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 사람이 규칙을 켜고 끄며, 후보를 등록하고, 두 번째 사람이 확인한 뒤 활성화하고, 고친 뒤 규칙을 다시 확인하게 합니다. [`rule.rs`](../../../crates/core/fdai-agents/src/rule.rs) | 로컬 | 예외에는 한 사람만 필요합니다. |
| <span id="f10-4">F10.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 문서가 원인과 규칙의 초안이 되며, 사람이 처리할 때까지 비활성입니다. [`document_causal_distiller.rs`](../../../console_rs/src/repos/governance/document_causal_distiller.rs) | 로컬 | 초안을 사실과 비교하는 검사와 출처의 철회. |

## F11. 평가 및 학습과 실제 적용 전환

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f11-1">F11.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Muninn이 끝난 사례를 저장하고 Norns가 승인과 거절에서 배웁니다. [`learning.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/learning.rs) | 테스트에서만 | 실제 환경의 사례. 채팅 답변의 피드백은 저장하지만 학습에 쓰지 않습니다. |
| <span id="f11-2">F11.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Mimir가 초안 규칙으로 이전 사례를 다시 판단합니다. 오퍼레이터는 what-if 제어로 시험할 수 있습니다. [`learning.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/learning.rs) | 테스트에서만 | 릴리스마다 반복하는 고정된 사례 집합. |
| <span id="f11-3">F11.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core가 액션 유형마다 근거를 셉니다. Owner가 실제 변경을 켜거나 끕니다. [`promotion.rs`](../../../crates/core/fdai-agents/src/promotion.rs) | 테스트에서만 | 사례 100개, 오류 없음, 30일이라는 근거를 모은 환경이 없습니다. |

## F12. 권한 및 근거와 자체 운영

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f12-1">F12.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Entra 로그인, 역할 네 개, 다른 사람의 승인. [`auth.rs`](../../../crates/adapters/fdai-http-runtime/src/auth.rs) | Azure, 2026-12-25의 승인 왕복 | Console에 저장한 역할은 사람의 권한을 낮추지만 높이지는 못합니다. AKS에는 브라우저 로그인이 없습니다. |
| <span id="f12-2">F12.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 위험 표, 비상 정지, 읽기 전용 정책이 모든 변경 전에 결정합니다. [`risk.rs`](../../../crates/core/fdai-agents/src/risk.rs) | 테스트에서만 | 배포에서 측정한 비상 정지 테스트. |
| <span id="f12-3">F12.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 결정과 변경이 해시 체인을 이룹니다. Saga가 매시간 다시 계산해, 바뀌거나 지워진 기록을 알립니다. 사례에는 보존 기간과 법적 보존이 있습니다. [`saga.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/saga.rs) | Azure | 모든 서비스가 데이터베이스 계정 하나를 쓰므로, 그 계정이 있으면 Saga가 기억하는 값도 바꿀 수 있습니다. |
| <span id="f12-4">F12.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Core가 자신과 에이전트를 확인하고, 실패한 이벤트를 다시 시도합니다. [`startup_readiness.rs`](../../../services_rs/core-control-plane/src/startup_readiness.rs) | Azure | 데이터베이스가 없어도 `/readyz`가 응답합니다. 합성 점검이 실패해도 경보가 없습니다. |

## F13. 근거 조회 및 보고서

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f13-1">F13.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Console이 메뉴마다 저장한 데이터를 보여 주고, 측정하지 않은 값은 그렇게 표시합니다. [`console-menu-catalog.json`](../../../config/console-menu-catalog.json) | Azure와 로컬, 2026년 12월 | 코드 보안 페이지의 일부 숫자는 상수이고, 일부 목록에는 출처가 없습니다. |
| <span id="f13-2">F13.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Console이 PDF와 Excel 보고서를 만들고 일정에 따라 보냅니다. [`report_schedules.rs`](../../../console_rs/src/domains/evidence/report_schedules.rs) | 로컬 | 배포에서 받는 사람에게 보낸 예약 보고서. |
| <span id="f13-3">F13.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Odin이 매주 에이전트가 한 일과 그 결과를 요약합니다. [`review.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/review.rs) | 테스트에서만 | 비교할 기준선과 실제 환경의 결과. |

## F14. 설치 및 설정과 확장

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f14-1">F14.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 마법사와 스크립트가 Container Apps나 AKS에, 프라이빗 네트워크에도 FDAI를 설치합니다. [`deploy-console-azure.sh`](../../../scripts/deployment/azure/deploy-console-azure.sh) | Azure, 2026-12-27의 프라이빗 설치 | AKS의 자체 로그인과, FDAI 개발자가 아닌 사람의 설치. |
| <span id="f14-2">F14.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 릴리스가 설치를 업데이트하고, 실패하면 이전 이미지로 돌아갑니다. [`update-console-azure.sh`](../../../scripts/deployment/azure/update-console-azure.sh) | Azure, 2026년 12월 | 인터넷이 없는 설치를 위한 패키지를 만들거나 설치할 수 없습니다. |
| <span id="f14-3">F14.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Console이 설정마다 출처를 보여 주고 Owner가 바꿉니다. [`runtime-settings-catalog.json`](../../../config/runtime-settings-catalog.json) | 로컬 | 배포에서 에디션 변경. |
| <span id="f14-4">F14.4</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 다른 도구가 MCP와 A2A로 FDAI를 읽으며, 도구 설명은 고정됩니다. [`mod.rs`](../../../console_rs/src/domains/agent_gateway/mod.rs) | 테스트에서만 | 추가 기능 패키지 네 개는 빈 껍데기입니다. 확장을 설치하는 기능이 없습니다. |

## F15. 코드 보안

| 기능 | 상태 | 되는 일과 근거 | 실행을 본 곳 | 남은 일 |
|---|---|---|---|---|
| <span id="f15-1">F15.1</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | Console이 등록한 저장소를 일정대로 스캔하고 다른 스캐너의 결과를 가져옵니다. [`scan_schedule.rs`](../../../console_rs/src/repos/code_security_enterprise/scan_schedule.rs) | 로컬, 2026-12-26 | 스캔하는 배포된 Console. |
| <span id="f15-2">F15.2</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 발견 항목에 알려진 악용, 영향받는 패키지, 사람이 정한 상태가 보입니다. [`code_security_api.rs`](../../../console_rs/src/domains/operations/code_security_api.rs) | 로컬, 2026-12-26 | 범위 숫자는 상수입니다. 실행 중에 패키지를 쓰는지 알 수 없습니다. |
| <span id="f15-3">F15.3</span> | <span class="fdai-readiness-badge" data-readiness="partial">Partial</span> | 내려받은 파일이 개발자에게 발견 항목의 수정 방법을 설명합니다. [`code_security_api.rs`](../../../console_rs/src/domains/operations/code_security_api.rs) | 로컬, 2026-12-26 | FDAI는 pull request를 열지 않고, 수정이 병합됐는지 확인하지 않습니다. |

## 다음 단계

- F10부터 F15까지의 필수 작업은 [준비 상태 백로그](functional-readiness-backlog-ko.md)에 있습니다.
- 누군가 기능이 동작하는 모습을 본 뒤에만 상태를 바꾸세요. 이 문서에 날짜와 장소를 적고, 같은 변경에서 백로그와
  기능정의서도 고치세요.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 각 기능이 해야 하는 일 | [기능정의서](functional-specification-ko.md) |
| 설치를 확인하는 방법 | [운영과 검증](../../roadmap/operations/operating-and-verification-ko.md) |
| Azure에서 실행한 변경 | [에이전트 워크플로](../../roadmap/agents/agent-workflows-ko.md) |
| shadow가 실제 변경이 되는 과정 | [Shadow 후 강제 적용](shadow-then-enforce-ko.md) |
