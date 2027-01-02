---
title: Operator Console - Data and Wire Contracts
translation_of: operator-console-wire-contracts.md
translation_source_sha: e58e8ee8b3fd60d7ebf2472017d0cde134574b63
translation_revised: 2026-12-29
---

# Operator Console - 데이터와 통신 계약

브라우저, Console 서버, Operator 서비스, Core를 연결하는 요청과 응답을 설명합니다. 절 번호는
[Operator Console](operator-console-ko.md) 설계에서 이어집니다.

## 13. 데이터 + wire 계약

> **현재 상태(2026-12-27 확인):** Rust 코드가 제공하는 계약을 짧게 정리한 목록입니다. 기준은 코드이며, 이 메시지를 설명하는
> 스키마 파일은 없습니다. 이전 글에는 의미 요청, 증적, 워크벤치 변환 결과, 작업 진행 이벤트처럼 Python 버전을 위한 계약이 훨씬
> 많았습니다. 이제 없으며, 필드 목록은 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-wire-contracts-ko.md)에 있습니다.

| 구성 요소 | 호출하는 쪽 | 접두사 |
|-----------|-------------|--------|
| Console 서버 | 브라우저 | `/api/v1/` |
| Operator 서비스 | Console 서버 | `/chat/`, `/kpi`, `/audit`, `/iam`, `/hil-queue` 등 |
| Core | Console 서버 | `/internal/`, `/ontology/`, `/api/v1/ingress/` |

모두에 적용되는 규칙은 다음과 같습니다.

- 브라우저는 Console 서버와만 통신하고, 모든 요청에는 로그인한 사용자가 필요합니다.
- 무언가를 바꾸는 요청은 서버에서 역할을 다시 확인합니다. 숨긴 버튼은 보호 장치가 아닙니다.
- 구현되지 않은 경로는 503 상태와 `not_implemented` 이유로 답합니다. 데이터베이스에 데이터가 없는 경로는
  `store_unavailable`로 답합니다. 목록은 [`console_routes.rs`](../../../crates/adapters/fdai-http-runtime/src/console_routes.rs)에 있습니다.
- 빈 목록과 실패한 조회는 다르게 보입니다. 실패한 조회는 이유를 밝힙니다.

### 13.1 감사 항목 - `console.turn` action_kind

**구현되지 않았습니다.** 채팅 턴은 Console의 채팅 기록에 저장됩니다. `console.turn`이라는 감사 항목을 쓰는 Rust 코드는
없습니다. 결정과 변경은 감사 로그에 남습니다.

### 13.2 CLI REPL wire 계약

**구현되지 않았습니다.** 터미널에서 쓰는 채팅은 없습니다. `fdaictl`에는 명령만 있고 대화 기능은 없습니다.

### 13.3 Operator API 승인 콜백

> **현재 Rust 런타임(2026-12-27):** 승인은 FDAI Console에서만 합니다. Slack과 Teams는 결정을 기록하지 않습니다. Slack의
> 승인 버튼을 누르면 "Console에서 결정하십시오"라는 답을 받습니다.

Console은 결정을 `POST /api/v1/operations/hil-queue/decision`으로 보냅니다.

| 필드 | 규칙 |
|------|------|
| `approval_id` | 결정할 요청 |
| `decision` | `approve` 또는 `reject` |
| `reason` | 5자~2,000자 |
| `idempotency_key` | 선택 사항 |

서버는 본문이 아니라 로그인 정보에서 사람을 확인합니다. 변경을 요청한 사람의 결정과 같은 요청에 대한 두 번째 결정은
거부합니다. Console은 결정을 기록하기만 합니다. Core가 이를 읽어 다시 확인하고, 격리된 실행기만 Azure를 바꿉니다. 코드는
[`part2_operations_incident_interven.rs`](../../../console_rs/src/domains/operations/part2_operations_incident_interven.rs)에 있습니다.

### 13.6 의미 기반 작업 초안 및 타입이 지정된 확인

별도의 초안 계약이나 확인 경로는 없습니다. 오퍼레이터가 채팅에서 변경을 요청하면 답변에 값이 채워진 양식이 들어 있습니다.
오퍼레이터가 해당 기능의 일반 엔드포인트로 양식을 보내면, 그 엔드포인트가 역할과 값을 확인합니다.
[계층형 대화 계획](hierarchical-conversation-planning-ko.md#출시된-console-채팅의-타입-기반-근거-계획)을 참고해 주십시오.

### 13.7 Python VM 작업 workbench

| 요청 | 하는 일 |
|------|---------|
| `GET /api/v1/agents/controls/python-tasks` | 저장된 작업을 나열합니다 |
| `POST /api/v1/agents/controls/python-tasks` | 작업을 저장합니다. Owner만 할 수 있습니다 |
| `POST /api/v1/agents/controls/python-schedule` | 저장된 작업을 가상 머신에 예약합니다. Owner만 할 수 있습니다 |

여기에서는 작업을 실행하지 않습니다. 시간이 되면 에이전트가 실행 여부를 판단하고, 사람이 승인하고, 실행기만 작업을
시작합니다. FDAI는 글을 보고 작업을 대신 작성하지 않으며, 파일에 대한 shadow 계획도 없습니다.

### 13.8 채팅 답변의 그라운딩된 코드

채팅은 코드 블록을 복사 버튼이 있는 텍스트로 보여 줍니다. FDAI는 답변에 있는 코드를 절대 실행하지 않습니다. 서버는 블록의
문법을 검사하지 않으며, 답변에 별도의 코드 산출물 목록도 없습니다.

### 13.9 온톨로지 레지스트리 변환 결과

Console은 `/api/v1/governance/ontology/` 아래에서 유형 그래프, 상태가 있는 인스턴스, 계보를 읽습니다. 모두 PostgreSQL
조회입니다. 정의는 `rule-catalog/`의 파일에서 나오며 Core가 시작할 때 불러옵니다. 페이지 전체를 릴리스 하나에 고정하는
스냅샷은 없습니다.

### 13.10 온톨로지 워크벤치 변환 결과 묶음

**구현되지 않았습니다.** 상세, 참조 목록, 근거 상태, 릴리스 비교용 묶음은 Python이었습니다. Console에는 자체 응답을 쓰는
유형 페이지와 인스턴스 페이지가 있습니다.

### 13.11 채팅 스트림 이벤트

`POST /api/v1/chat/stream`은 서버 전송 이벤트로 답합니다. 브라우저는 모르는 이벤트를 무시해야 합니다.

| 이벤트 | 내용 |
|--------|------|
| `status` | 현재 단계에 대한 짧은 문장 |
| `trajectory` | 조회처럼 끝난 단계 하나 |
| `delta` | 답변의 다음 부분 |
| `restart` | 지금까지의 텍스트가 검사를 통과하지 못했으므로 버립니다 |
| `meta`, `insight`, `constitutional` | 턴에 대한 세부 정보 |
| `done` | 레코드와 검사 결과가 있는 최종 답변 |
| `error` | 턴이 실패했습니다 |

`work_progress` 이벤트는 없습니다.

### 13.12 요청의 로그인 증명

Console은 사용자의 토큰을 Operator 서비스와 Core에 전달하고, 각 서비스가 토큰을 확인합니다. 별도의 로그인 증적을 담는
메시지는 없습니다.

### 13.13 라이선스 상태

Console은 `GET /v1/licensing/notice`에서 라이선스 상태를 읽습니다. Operator 서비스의 다른 응답에는 라이선스 상태가 없습니다.

### 13.14 규칙 점검 결과 요약

`GET /api/v1/governance/rules/findings-summary`는 저장된 평가에서 규칙마다 위반한 리소스 수를 셉니다.

| 필드 | 의미 |
|------|------|
| `measurement_status` | `measured` 또는 측정값이 없는 이유 |
| `evaluated` | 저장된 평가가 없으면 false |
| `counts` | 규칙별 위반 리소스 수 |
| `evaluated_events`, `compliant_events`, `abstain_events` | 평가가 끝난 결과 |
| `total_rules`, `mandatory_rules`, `active_rules` | 규칙의 수 |

0은 `evaluated`가 true일 때만 의미가 있습니다.

### 13.15 프레임워크 컨트롤

Console은 Microsoft 클라우드 보안 벤치마크 같은 프레임워크의 컨트롤을 연결된 규칙으로 평가합니다. 연결된 규칙이나 데이터가
없는 컨트롤은 충족한 것으로 보여 주지 않습니다. [WARA 평가](../rules-and-detection/wara-assessment-ko.md)를 참고해 주십시오.

### 13.16 전역 비상 정지 요청

`POST /api/v1/agents/controls/kill-switch`에는 Owner가 필요합니다. 본문에는 true나 false인 `stopped`와 선택 항목인
최대 1,000자의 `reason`이 있습니다. Console은 로그인한 사람을 더해 Core의 `POST /internal/agents/kill-switch`를 호출합니다. Core는 상태를
저장하고 감사 로그에 남을 이벤트를 게시합니다. 응답은 저장된 상태를 돌려주며, `GET /api/v1/agents/controls`로 다시 확인할 수
있습니다.

`POST /api/v1/agents/controls/action-mode`에도 Owner가 필요합니다. 본문에는 `action_type`, `shadow`나 `enforce`인 `mode`,
선택 항목인 `reason`이 있습니다. 증거가 부족하면 `enforce`는 `not_enough_shadow_evidence`로 거부됩니다. `override: true`를
넣으면 받아들이고 따로 표시합니다.
[귀속된 운영자 재정의 실제 적용 전환](../decisioning/operator-governance-profiles-ko.md#귀속된-운영자-재정의-실제-적용-전환)을
참고하세요. `GET /api/v1/agents/controls` 응답의 `returned`에는 FDAI가 조치를 관찰 전용으로 되돌린 변경의 `cause`,
`resource_ref`, `run_id`가 있습니다.

예산, 목표, 규칙 초안, 학습된 규칙, Python 작업 저장에서도 `reason`은 선택 항목입니다. Python 예약을 정하거나 다시 시작할 때만
10자에서 200자의 이유가 필요합니다. 예약이 요청하는 모든 실행에 이 이유가 함께 전달되기 때문입니다.

### 13.17 운영 규칙

| 요청 | 응답 |
|------|------|
| `GET /api/v1/governance/rules/index` | 켜고 끌 수 있는 모든 규칙, 규칙의 상태, 발견한 내용. `subscription`을 넣으면 한 구독의 결과만 반환 |
| `GET /api/v1/governance/rules/reference` | FDAI가 평가하지 않는 카탈로그 규칙. 켜고 끌 수 없음 |
| `PATCH /api/v1/governance/rules/{rule_id}/activation` | 규칙을 켜거나 끔. 본문에는 true나 false인 `enabled`가 있음 |
| `GET /api/v1/governance/rules/changes` | 규칙을 켜거나 끈 사람과 시각. `rule_id`를 넣으면 한 규칙의 기록만 반환 |

규칙 목록에는 규칙마다 리소스 이름이 최대 `named_per_rule`개 있으며, `violated`가 전체 수입니다. 연결할 규칙이 없는
Azure Policy나 Defender의 결과는 `findings`에 있습니다.

허용된 역할의 사용자는 심각도와 관계없이 모든 규칙을 끌 수 있습니다. 변경과 기록은 한 트랜잭션으로 저장되므로 기록 없는
변경은 생길 수 없습니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/operator-console-wire-contracts.md) |
