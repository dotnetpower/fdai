---
title: FDAI Console 대화
translation_of: operator-console.md
translation_source_sha: 9abf9467db605c934d2ab330c5bdb2b8eec627df
translation_revised: 2026-12-29
---
# FDAI Console 대화

이 문서는 사람이 FDAI와 대화하는 방법, 채팅이 할 수 있는 일과 결코 해서는 안 되는 일, 그리고 어떤 채널이
있는지를 다룹니다. Console 상세 문서로 가는 입구이기도 합니다.

> **현재 상태(2026-12-27 확인):** Rust Console에는 웹 채팅이, Operator 서비스에는 Slack 채팅이 있습니다. 둘 다
> 같은 기록으로 답합니다. Teams 채팅, 명령줄 채팅, 역할별 도구 카탈로그, BreakGlass 임시 권한은 구현되지
> 않았습니다. 이전 글은 `console/`의 예전 웹 클라이언트와 제거된 Python 서비스를 설명했으며
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-ko.md)에 있습니다.

> 이 문서의 채널 id, 모델 이름, 리소스 id, 그룹 이름은 모두 예시입니다. 실제 값은 배포 구성에서 정합니다.

## 공통 답변 표시

- 답은 사람이 물은 내용으로 시작합니다. 기록, 단계, 모델은 그 뒤에 있으며 펼쳐 볼 수 있습니다.
- 답마다 근거와 비교한 결과를 보여줍니다. 없거나 완전하지 않은 원본은 0으로 표시하지 않고 이름을 밝힙니다.
- 인용을 누르면 해당 기록의 화면이 열립니다.
- 끝난 단계는 한 줄로 접힙니다. 실패하거나 완전하지 않은 단계는 계속 보입니다.
- 이런 표시는 더 많이 읽거나 승인하거나 바꿀 권한을 주지 않습니다.

## 1. Framing - 무엇인가 (그리고 무엇이 아닌가)

채팅은 FDAI의 기록에 대해 묻고 요청을 준비하는 방법입니다. 작업을 실행하는 또 다른 길도, 판단하는 주체도,
아무 주제나 다루는 도우미도 아닙니다. FDAI가 스스로 보내는 알림은
[채널과 알림](channels-and-notifications-ko.md)에서 다룹니다.

### 1.1 공유 glossary에 추가된 어휘

- **operator-console** - 이 기능의 예전 계약 이름입니다. 제품 이름은 FDAI Console입니다.
- **narrator** - 답을 쓰는 모델입니다. 옮겨 적을 뿐 결정하지 않습니다.
- **operator-conversation** - 한 사람이 한 세션에서 주고받은 질문과 답입니다.
- **console-tool** - 채팅이 쓸 수 있는 읽기입니다. Rust에서는 카탈로그가 아니라 고정된 쿼리입니다.

## 2. 3-layer 아키텍처

![2. 3-layer 아키텍처. 주요 단계는 CLI REPL, Teams (pull), Slack (pull), Web chat (Console SPA), Narrator (LLM)\nT1 translation 기본\nT2 translation 에스컬레이션, 의도 분류\n(read | simulate | approve | breakglass), RBAC gate\n(도구별 역할 하한), 검증기 re-check\n(자동 실행 없음), 세션 상태\n(감사 로그 기반), ControlLoop, RuleIndex / T0Engine, QualityGate입니다.](../../diagrams/generated/fdai-operator-console-01.ko.svg)

그림은 설계를 보여줍니다. Rust에서는 다음과 같이 동작합니다.

- **채널:** 웹 화면과 Slack이 질문 하나를 전달하고 답 하나를 보여줍니다. 그림에는 명령줄과 Teams도 있지만 두
  채팅은 없습니다.
- **준비:** `console_rs/src/domains/chat/`이 사람과 한도를 확인하고, 기록을 읽고, 차례를 저장합니다. Operator
  서비스가 답을 쓰고 확인합니다.
- **기록:** 에이전트와 관찰 프로그램이 남긴 기록은 PostgreSQL에 있습니다. 채팅은 자체 판단을 더하지 않습니다.

### 2.1 모듈 맵

[모듈 지도와 경계](operator-console-module-map-ko.md)를 참고하세요.

## 3. 도구 카탈로그

계획한 도구 카탈로그는 [도구 카탈로그](operator-console-tool-catalog-ko.md)에 있습니다. Rust 채팅은 이를 쓰지
않습니다.

## 4-6. 런타임 모델 (Narrator, DI 경계, 세션 모델)

[세션과 모델](operator-console-runtime-model-ko.md)을 참고하세요.

### 6. 세션 모델 + 기억

[세션 모델과 기억](operator-console-runtime-model-ko.md#6-세션-모델--기억)을 참고하세요.

## 7. 안전 invariant (chat은 이를 약화시키지 않음)

채팅에는 변경으로 가는 별도의 길이 없으므로 [코딩 규칙](../../../.github/instructions/coding-conventions.instructions.md#safety)의
안전장치가 그대로 적용됩니다.

### 7.1 기존 7개 안전조건

채팅에서 시작한 변경도 다른 변경과 같은 요청, 승인, [분리된 실행기](execution-backends-ko.md)를 거칩니다. 거기서
중지 조건, 되돌리는 방법, 영향 범위 제한, 모의 실행, 리소스 잠금, 반복 방지 키, 감사 기록이 필요합니다.

### 7.2 Chat 특화 3 invariant

1. **채팅은 스스로 보내지 않습니다.** 양식을 채울 뿐입니다. 사람이 확인해서 보내고, 그 기능의 엔드포인트가
   역할과 값을 다시 확인합니다(`console_rs/src/domains/chat/planned_orders.rs`).
2. **자기 요청을 스스로 승인할 수 없습니다.** 변경을 요청한 사람은 어떤 역할을 갖고 있든 승인자가 될 수
   없습니다.
3. **채팅에서 비상 권한을 주지 않습니다.** Console은 BreakGlass 역할을 배정하거나 그 역할의 요청을 받는 것을
   거부합니다(`console_rs/src/domains/settings/part3_settings_iam_azure_groups_ge.rs`).

### 7.3 BreakGlass 요청 증적

**구현되지 않았습니다.** 제한된 시간 동안 비상 권한을 주는 요청도, 그에 대한 접수증도 없습니다.

### 7.4 LLM이 쓰기를 제안할 때 사람 승인 fall-through

"그냥 고쳐 줘" 같은 요청에는 아무것도 바꾸지 않았다는 답과 변경 양식을 함께 보여줍니다. 양식을 보내면 변경은
다른 사람의 승인을 기다립니다.

양식에는 실행기가 그 리소스에 실제로 할 수 있는 조치만 나옵니다. 재시작처럼 조치가 없는 요청에는 그런 조치가
없다고 답하고, 할 수 있는 조치를 알려 줍니다.

### 7.5 변경이 가능한지 미리 판단

누군가 변경을 승인하기 전에, 채팅은 그 변경이 가능한지와 무엇이 막는지를 알려 줍니다. "FDAI가 여기에 VM을
만들 수 있어?" 같은 질문에도 같은 확인 결과로 답합니다.

| 확인하는 것 | 읽는 곳 |
|-------------|---------|
| 변경을 실행하는 계정의 권한과 거부 할당 | 실행기가 자기 권한만 읽음(`POST /internal/executor/permissions`) |
| 리소스와 그 상위 범위의 잠금, 삭제할 때는 하위 범위의 잠금까지 | Core |
| Azure Policy, 리전, 리소스 종류(새 리소스만) | Core |
| FDAI에 그 조치가 있는지, 섀도 모드인지, 모든 변경을 멈추는 스위치가 켜져 있는지 | Core |

Core의 `POST /internal/change/judge`가 이 결과를 모읍니다
(`services_rs/core-control-plane/src/azure_inventory_observer/change_judgment.rs`). 아무것도 바꾸지 않습니다.

- **결과는 가능, 불가능, 알 수 없음 가운데 하나입니다.** 읽지 못한 항목이 있으면 가능하다고 답하지 않습니다.
- **이미 있는 리소스를 바꾸거나 지울 때는 Azure Policy를 확인하지 않습니다.** 채팅이 그 사실을 알립니다. 새
  리소스는 종류와 리전만 확인하므로, 세부 설정 때문에 거부될 수 있습니다.
- **FDAI는 리소스를 만들거나 지울 수 없습니다.** 그래도 관련된 잠금, 정책, 보통 필요한 역할은 알려 줍니다.
- **묻는 사람의 권한이 아닙니다.** 사람이 할 수 있는 일은 Console에서 그 사람이 가진 역할에 달려 있습니다.

## 8. 채널 통합 (push vs pull)

| 채널 | FDAI가 보내는 메시지 | FDAI와의 채팅 |
|------|----------------------|---------------|
| 웹 Console | 각 화면의 알림과 승인 | 구현됨 |
| Slack | 구현됨 | 구현됨: 메시지와 `/fdai` 명령. 버튼으로는 알림을 확인하거나 미룰 수 있고 승인할 수는 없습니다. |
| Teams | [채널과 알림](channels-and-notifications-ko.md) 참고 | 구현되지 않음 |
| 이메일 | [채널과 알림](channels-and-notifications-ko.md) 참고 | 계획 없음 |
| 명령줄 | 없음 | 구현되지 않음 |

Slack 사용자는 FDAI 사람과 잇는 구성(`FDAI_SLACK_PRINCIPAL_MAP_JSON`)에 있어야 합니다. 구성에 없는 사람은 답을
받지 못합니다. Slack 엔드포인트로 오는 웹 요청에는 올바른 서명이 필요합니다. 승인은 Console에서만 합니다. Slack에서
승인 버튼을 눌러도 아무것도 기록하지 않고 Console에서 결정하라고 답합니다
(`services_rs/operator-service/src/slack_bidirectional_gateway.rs`).

**구현되지 않은 것.** 코드로 새 사용자를 등록하는 것과, 한 사람이 두 채널에 가진 계정을 잇는 것입니다.

### 8.1 분리된 채널 구성

[`config/notifications-matrix.yaml`](../../../config/notifications-matrix.yaml)은 FDAI가 보내는 메시지만 다루며, 지금은
이 파일을 읽는 Rust 서비스가 없습니다. 채팅 채널의 설정은 따로 있으므로 알림을 켠다고 채팅이 열리지 않습니다.

## 9. 성장 모델 (카탈로그 + 운영자 기억)

채팅은 스스로 학습하지 않고 검토를 거쳐 나아집니다.

- 사람이 이후 답에 쓸 메모를 저장할 수 있습니다.
- 사람이 채팅 답을 규칙 제안으로 만들 수 있고, 제안은 일반적인 검토를 거칩니다.
- 질문마다 무엇을 읽었고 얼마나 걸렸고 어떻게 끝났는지 기록이 남아서 답이 약한 곳을 알 수 있습니다.

**구현되지 않은 것.** 여러 사람이 같은 질문을 한다는 이유로 규칙을 제안하는 기능입니다.

## 10. 롤아웃 조정

| 부분 | Rust의 상태 |
|------|-------------|
| 근거, 확인, 저장된 세션, 메모가 있는 웹 채팅 | 구현됨 |
| Slack 채팅 | 구현됨. 작업 영역을 연결해야 합니다. |
| Slack이나 Teams에서 하는 승인 | 구현되지 않음. Console에서 승인합니다. |
| Teams 채팅과 명령줄 채팅 | 구현되지 않음 |
| 역할이 있는 도구 카탈로그 | 구현되지 않음 |
| 임시 비상 권한 | 구현되지 않음 |

배포된 Console에서 이 부분들이 실제로 동작하는지는 별개의 문제입니다. 이 표는 소스를 읽고 작성했습니다.

## 11. Testability

채팅 테스트는 `console_rs/src/domains/chat_tests/`와 각 모듈 옆에 있고, 주장 확인 테스트는
`crates/core/fdai-domain-core/src/conversation_grounding/tests.rs`에 있습니다. 이번 수정에서는 실행하지
않았습니다.

## 12. 실패 모드

- **모델이 없을 때:** Console이 가진 기록으로 답하고 모델이 응답하지 않았다고 알립니다.
- **모델에 요청이 너무 많을 때:** Operator 서비스가 Azure가 알려 준 시간만큼 최대 8초를 기다리고, 기다린다는
  사실을 화면에 보여 줍니다. 더 오래 기다려야 하면 Console이 기록을 보여 주고 이유를 알립니다. 그 시간이 지날
  때까지 다른 질문도 모델을 부르지 않습니다.
- **답이 중간에 끊길 때:** 끝 표시가 없는 글은 완성된 답으로 보여 주지 않습니다.
- **로그를 읽지 못할 때:** Core의 `POST /internal/log/lines`가 정해진 쿼리 하나로 앱의 오류 줄을 Log Analytics에서
  약 5초 안에 읽습니다. 응답하지 않은 작업 영역은 수를 밝히며, 답변에서 0으로 다루지 않습니다.
- **변경을 막는 것이 있는지 읽지 못할 때:** 알 수 없다고 답합니다. 가능하다고 말하지 않습니다.
- **답이 확인을 두 번 통과하지 못할 때:** 확인된 사실로 만든 정해진 글로 바꿉니다.
- **데이터베이스가 응답하지 않을 때:** 값을 측정되지 않음으로 알립니다.
- **동시에 처리하는 답이 너무 많을 때:** 다음 요청은 `429`를 받습니다.
- **화면이 닫힐 때:** 답은 끝까지 작성되어 저장됩니다.

Console 여러 대가 데이터베이스 하나를 함께 쓸 수 있습니다. 이때 대화가 다루는 항목, 요청 한도, 첨부 파일의
결과는 끝나는 시각과 함께 데이터베이스를 거칩니다(`console_rs/src/repos/chat/shared_state.rs`). 저장된 대화는
사람이 지울 때까지 남습니다. 설정 화면에서 `FDAI_CHAT_RETENTION_DAYS`를 정하면 그 기간이 지난 대화를 지우며,
기본값은 없습니다.

## 13. 데이터 + wire 계약

- [Wire 계약](operator-console-wire-contracts-ko.md) - Console과 Operator 경로의 데이터 형식
- [화면 스냅샷](operator-console-view-snapshot-ko.md) - 화면이 질문과 함께 보내는 것과 실시간 화면
- [인시던트 목록](operator-console-incident-roster-ko.md) - 인시던트 목록과 사람이 결정할 수 있는 것

## 14. MCP 전달 및 managed 카탈로그

Console에는 `/mcp/v1`의 MCP 서버와 `/a2a/v1`의 에이전트 간 통신 경로가 있습니다
(`console_rs/src/domains/agent_gateway/`). 실험실 메뉴에 속합니다.

- **읽기 도구**는 기본으로 켜져 있습니다. 현황, 리소스, 인시던트, 근본 원인, 감사, 권장 사항, 문서입니다.
- **초안 도구**(예: 인시던트 제안)는 기본으로 꺼져 있습니다. 초안이나 사람이 승인해야 하는 요청을 만듭니다.
- **거부하는 도구:** 승인, 역할 부여, 정책 실제 적용 전환, 작업 실행, 장애 주입은 목록에 있지만 항상 거부합니다.
- 호출하는 쪽은 확인된 신원이고 허용 목록에 있어야 합니다. 호출마다 감사 이벤트를 남깁니다.

FDAI는 다른 MCP 서버를 도구로 쓰지 않습니다. 외부 서버를 설치하고 확인하고 끄는 카탈로그는 구현되지 않은
설계입니다. Python 버전의 Azure MCP 클라이언트는 없어졌습니다.

## 15. 결정 상태

- **프롬프트:** 채팅의 프롬프트는 Rust 코드에 있습니다. `rule-catalog/prompts/`의 카탈로그를 읽는 Rust 서비스는
  없습니다.
- **개인 메모:** 사람마다 따로 보관합니다.
- **비상 권한:** 아직 정하지 않았습니다. 설계에는 요청자가 아닌 승인자와, 쓸 때마다 확인하는 종료 시각이
  필요합니다.

## 16. 추가 참고 자료

- [작업 온톨로지](../decisioning/action-ontology-ko.md) - 양식으로 요청할 수 있는 작업의 유형
- [실행 모델](../decisioning/execution-model-ko.md) - 작업에 승인이 필요한지 정하는 주체
- [사용자 RBAC와 신원](user-rbac-and-identity-ko.md) - 역할
- [보안과 신원](../architecture/security-and-identity-ko.md) - 자기 승인 금지와 실행기의 ID
- [프롬프트 구성](../decisioning/prompt-composition-ko.md) - 프롬프트를 만드는 방법
- [규칙 거버넌스](../rules-and-detection/rule-governance-ko.md) - 제안이 규칙이 되는 과정
- [프로젝트 구조](../architecture/project-structure-ko.md) - 소스의 위치

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 Live 설계 | [구현 원장](../../roadmap-implementation/interfaces/operator-console.md), [Live 지표](live-cockpit-metrics-ko.md), [Live와 감사 로그 화면](live-audit-presentation-ko.md) |
