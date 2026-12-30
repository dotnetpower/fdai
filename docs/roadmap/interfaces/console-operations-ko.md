---
title: 콘솔 운영
translation_of: console-operations.md
translation_source_sha: e89d0499c51e17f89bce3a244b2429091f7f5d69
translation_revised: 2026-11-08
---

# 콘솔 운영

이 문서는 FDAI Console의 Operations 영역을 설명합니다. 운영자가 무엇을 보고 무엇을 요청할 수 있는지, 누가 요청을
결정하고 실행하는지 다룹니다.

> **현재 상태(2026-12-27 확인):** Console은 Rust 프로그램입니다(`console_rs/`). 아래 패널을 보여주고, 승인 결정을
> 기록하고, 인시던트에 대한 요청을 받습니다. 작업을 한데 모은 화면과 프로세스의 재개, 취소, 다시 시도는 구현되지
> 않았습니다. 긴 화면 설명은 Rust 서비스가 제공하지 않는 이전 웹 클라이언트(`console/`)에 대한 것이며 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/console-operations-ko.md)에 있습니다.
>
> **제품 경계:** 제품은 FDAI Console 하나입니다. Operations는 그 안의 화면 묶음입니다. Console은 실행기의 ID를
> 절대 갖지 않으며 관리 대상 리소스를 바꾸지 않습니다.

## 설계 요약

![설계 요약. 주요 단계는 FDAI Console - Operations, Domain projections, Operator API request routes, Typed event bus, Owning agents, Quality and risk gates, Var approval, Thor execution, Saga audit입니다.](../../diagrams/generated/fdai-roadmap-interfaces-console-operations-01.ko.svg)

Console은 에이전트와 수집기가 저장한 기록을 읽습니다. 사람은 무언가를 요청하거나 요청에 대해 결정할 수 있습니다. 그
뒤의 판단, 실행, 확인, 기록은 에이전트가 합니다.

## 아키텍처 결정

| 부분 | 하는 일 | 권한 |
|------|---------|------|
| Console 화면 | 기록과 양식을 보여줍니다. | 없음 |
| 읽기 함수(`console_rs/src/repos/operations/`) | 패널 하나를 위해 PostgreSQL을 읽습니다. | 읽기 전용 |
| 요청 경로(`console_rs/src/domains/operations/`) | 사람과 양식을 확인하고 감사 기록과 함께 요청을 한 번 저장합니다. | 요청을 받을 뿐 실행하지 않음 |
| 에이전트 | 판단하고, 승인을 기다리고, 실행하고, 확인하고, 기록합니다. | [FDAI 에이전트](../agents/agent-pantheon-ko.md)에서 설명 |

데이터베이스에 쓸 수 없는 Console은 요청을 Operator 서비스로 보냅니다.

## 제품 용어

| 용어 | 뜻 |
|------|----|
| 인시던트 | 닫힐 때까지 추적하는 문제 |
| 승인 | 작업 전에 사람이 내려야 하는 결정 |
| 프로세스 | 워크플로를 한 번 실행한 것 |
| 요청 | 사람이 원하는 것. 결정도 작업도 아님 |
| 감사 기록 | 일어난 일을 오래 남기는 기록 |

일반적인 "작업 항목"은 없습니다. 기록의 종류마다 자체 규칙과 담당이 있습니다.

## 기존 기록

패널 목록은 `console_rs/src/domains/operations/part1_panel_ids.rs`에 있습니다.

| 패널 | 주요 기록 |
|------|-----------|
| `live` | 실시간 활동 |
| `incidents` | `operator_incident_projection`, 사람이 추가한 인시던트와 항목 |
| `hil-queue` | 결정을 기다리는 요청 |
| `alert-quality`, `detection-readiness` | 알림, 감시하고 있는 대상 |
| `code-security`, `vulnerability-risk` | 코드 검사와 알려진 약점 |
| `configuration-baselines` | 기준선과 비교한 확인 결과 |
| `gpu` | GPU 머신과 드라이버 |
| `workflow-apps`, `processes` | `workflow_definition`, `process_runtime`, `process_event` |
| `scheduler-runs` | `scheduled_task`, `schedule_dispatch_run` |
| `background-tasks` | `operator_background_task_projection`, 인벤토리 실행 |
| `change-requests`, `change-calendar` | `change_request`, `change_window`(`console_rs/src/domains/changes.rs`) |

기록이 빈 패널은 측정한 것이 없다고 알립니다. 0을 결과처럼 보여주지 않습니다.

`process_runtime`, `process_event`, `schedule_dispatch_run`, `operator_background_task_projection`,
`change_request`, `change_window`에 쓰는 Rust 서비스는 없습니다. 새로 설치한 환경에서는 이를 읽는 패널의 해당 부분이
계속 비어 있습니다.

### Operations 작업 화면

**Rust 버전에는 구현되지 않았습니다.** 승인, 프로세스, 검토, 접근 요청을 목록 하나로 보여주는 설계였습니다. 행마다
원래 기록을 밝히고, 작업은 항상 그 기록의 경로로 보냅니다. 이 목록이 기록의 담당이 되는 일은 없습니다.

## 운영 요청

| 요청 | 경로 | 일어나는 일 |
|------|------|-------------|
| 인시던트 만들기 | `POST /api/v1/operations/incidents` | 감사 기록과 함께 저장 |
| 안내, 상태, 담당자, 예외, 에스컬레이션 추가나 닫기 | `POST /api/v1/operations/incidents/intervention` | 인시던트에 저장. 그 항목에 따라 움직이는 것이 없으면 응답에서 알림 |
| 작업 요청 | `POST /api/v1/operations/incidents/hil-request` | 승인 요청이 만들어짐 |
| 승인 결정 | `POST /api/v1/operations/hil-queue/decision` | 한 번 저장되고 에이전트가 이어감 |
| 알림에 대한 결정 | `POST /api/v1/operations/alerts/decision` | 저장 |

**구현되지 않은 것:** 프로세스의 재개, 취소, 다시 시도와 모든 요청이 함께 쓰는 접수 형식입니다.

### 요청 검사

- 다른 웹사이트에서 온 요청은 거부합니다.
- 데이터베이스를 바꾸는 요청에는 확인된 사람이 필요합니다.
- 이유는 5~2,000자입니다.
- 요청에 키를 붙일 수 있어 되풀이해도 두 번 저장되지 않습니다.
- 작업의 매개변수는 브라우저가 아니라 그 작업과 리소스에 대한 Forseti의 마지막 판단에서 가져옵니다
  (`console_rs/src/repos/operations/requested_actions.rs`).
- 되돌리는 방법이나 영향받는 리소스처럼 알 수 없는 값은 승인자가 볼 수 있게 비워 둡니다.

### 승인 결정

- Approver나 Owner 역할이 필요합니다.
- 자기가 올린 요청은 승인할 수 없습니다.
- 첫 번째 결정만 인정하고 두 번째 결정은 거부합니다.
- 응답이 없으면 거부로 봅니다.
- 결정이 무언가를 실행하지는 않습니다. Var와 Thor가 그 기록에서 이어갑니다.

Slack 같은 채널은 Console로 안내하기만 합니다. [채널 및 알림](channels-and-notifications-ko.md)을 참고하세요.

### 채팅에서 온 요청

채팅은 작업을 하지 않습니다. 채팅에서 한 지시는 채워진 양식이나 사람이 보낼 수 있는 화면의 링크가 됩니다.
[Operator Console](operator-console-ko.md)을 참고하세요.

## 에이전트와 실행 권한

- Forseti가 판단하고, Var가 승인을 맡고, Thor가 실행하고, Vidar가 되돌리고, Saga가 기록합니다.
- Console과 Operator 서비스에는 리소스를 바꿀 수 있는 ID가 없습니다.
- 화면은 받은 것을 보여줄 뿐 스스로 권한을 계산하지 않습니다.

## 설정 및 컴포넌트 표현 경계

공용 컨트롤과 컴포넌트의 모양은
[콘솔 설정 및 컴포넌트 표현 참조](../../reference/console-settings-presentation-ko.md)에서 정합니다.

## 남은 작업

- [ ] 작업을 한데 모은 화면이 아직 필요한지 정합니다.
- [ ] 아무도 기록을 쓰지 않는 패널을 연결하거나 없앱니다.
- [ ] 사람에게 필요한 프로세스 작업을 정하고, 작업마다 프로세스 자체 규칙에 맞는 요청을 추가합니다.

## 채택하지 않은 대안

- **별도의 운영 앱:** 제품이 둘인 것처럼 보입니다.
- **일반적인 작업 항목:** 기록마다 두 번째 담당이 생깁니다.
- **일반적인 요청:** 종류마다 다른 확인을 가립니다.
- **에이전트를 지휘하는 Console:** 에이전트는 이벤트에 반응합니다. 화면에서 지휘하는 사람은 없습니다.
- **브라우저가 계산한 권한:** 오래된 화면이 권한을 줄 수 있습니다.
- **실행기의 ID를 가진 Console:** 요청하는 사람과 작업하는 프로그램은 나뉘어 있어야 합니다.
- **온톨로지 직접 변경:** 위험 판단, 승인, 되돌리기, 감사를 건너뜁니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/console-operations.md) |
| 대화형 번역과 채널 도구 | [오퍼레이터 콘솔](operator-console-ko.md) |
| 사람 역할과 연산 기능 | [사용자 RBAC와 Entra 아이덴티티](user-rbac-and-identity-ko.md) |
| Exact 온톨로지 release와 객체 집합 | [운영 온톨로지 플랫폼](../architecture/operating-ontology-platform-ko.md) |
| ActionType 안전성과 실행 상한 | [액션 온톨로지](../decisioning/action-ontology-ko.md)와 [실행 모델](../decisioning/execution-model-ko.md) |
| 고정 pantheon 소유권 | [FDAI 에이전트](../agents/agent-pantheon-ko.md) |
| Operational-readiness 인계 | [운영 준비 상태](../operations/operational-readiness-ko.md) |
| 사람 배정 제공 | [사람-에이전트 배정 구현 계획](human-agent-assignment-implementation-plan-ko.md) |
