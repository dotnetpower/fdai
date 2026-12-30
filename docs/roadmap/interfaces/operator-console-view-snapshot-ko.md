---
title: Operator Console - View Snapshot Contract
translation_of: operator-console-view-snapshot.md
translation_source_sha: 45e0da968fec4a76d3626b6f7276cf3ea8515560
translation_revised: 2026-11-30
---

# Operator Console - 화면 스냅샷 계약

> 이 문서는 [operator-console-ko.md](operator-console-ko.md)의 13.4절에 속합니다.

> **현재 상태(2026-12-27 확인):** Rust Console은 질문과 함께 화면 내용을 보내지 않습니다. 질문한 위치와 사람이
> 선택한 기록만 보내고, 사실은 PostgreSQL에서 직접 읽습니다. 화면 스냅샷, 답변 계획, 계획 수립 라운드는
> `console/`에 있는 이전 Console과 제거된 Python 코드의 것입니다. 이전 글은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-view-snapshot-ko.md)에 있습니다.

### 13.4 화면 스냅샷 - self-describing 화면 계약 (web deck)

`console/`의 이전 Console에는 아직 `ViewSnapshot`(`console/src/deck/context.tsx`)이 있습니다. 화면의 목적, 용어,
사실, 보이는 행을 담아 질문마다 서버에 보내려던 것입니다. Rust Operator 서비스에는 이를 읽는 코드가 없습니다.

Rust Console은 `POST /api/v1/chat/stream`에 다음 필드를 보냅니다.

| 필드 | 의미 |
|------|------|
| `context` | 질문이 어디에서 왔는지 나타내는 짧은 이름 |
| `selected_node` | 선택한 리소스 또는 `active-scope` |
| `focus_context` | 화면이 채팅에 넘긴 기록의 종류, id, 제목 |

이 값은 무엇에 대한 질문인지 알려 줄 뿐 근거가 아닙니다.

#### 13.4.1 화면 간 operational 근거

서버는 브라우저에서 사실을 받지 않습니다. 어떤 화면이 열려 있든 인시던트, 발견 항목, 비용, 리소스, 승인, 감사
기록을 고정된 쿼리로 PostgreSQL에서 읽습니다. 찾지 못한 기록은 없다고 알립니다. 순서는
[세션과 모델](operator-console-runtime-model-ko.md)에서 설명합니다.

#### 13.4.2 Progressive 답변 검증

글은 모델이 쓰는 동안 바로 보입니다. 그다음 Operator 서비스가 두 번째 모델 없이 이름, 숫자, 주장을 근거와
비교합니다(`crates/core/fdai-domain-core/src/conversation_grounding/`). 마지막 단어가 빠진 이름은 이어지는 이름이 하나뿐일 때
먼저 채워 넣어서 답을 다시 쓰지 않게 합니다.

1. 답이 통과합니다.
2. 추론이나 예측인 답에는 그렇다고 밝히는 문장을 덧붙입니다.
3. 그 밖의 이유로 통과하지 못하면 모델에 한 번 다시 쓰게 합니다. 처음 글은 새 글이 나오기 시작할
   때까지 흐리게 남아 있습니다.
4. 다시 쓴 글도 통과하지 못하면 근거로 만든 정해진 글로 바꿉니다.

응답에는 `v_claim_passed`, `v_claim_retried_passed`, `fail_closed_verified_evidence` 같은 확인 결과와 이유가
들어갑니다. 마지막 글만 저장합니다.

#### 13.4.2.1 규칙 기반 AnswerPlan

**구현되지 않았습니다.** 답의 구성, 길이, 형식을 정하는 계획은 없습니다. 모델의 근거 계획은 어떤 기록을 읽을지만
정합니다.

#### 13.4.2.2 Shadow 답변 계획 수립 라운드

**구현되지 않았습니다.** 다른 에이전트가 배경에서 답에 의견을 더하지 않으며, 그런 의견을 평가하는 도구도
없습니다.

#### 13.4.3 실시간 관찰 계약

Console의 운영 메뉴에 **실시간** 화면이 있습니다. `GET /api/v1/operations/live/stream`이 3초마다 새 상태를 보냅니다
(`console_rs/src/domains/operations/part1_panel_ids.rs`). 마지막 이벤트를 본 시각, 최근 한 시간과 하루의 이벤트 수,
각 원본의 상태, 최신 감사 기록, 열린 인시던트, 기다리는 승인이 들어 있습니다. Operator 서비스와 데이터베이스가
모두 응답하지 않으면 이유와 함께 `not-measured`로 표시합니다. 동시에 열 수 있는 스트림 수에는 한도가 있고, 스트림
하나는 180번 갱신한 뒤 끝납니다.

**구현되지 않은 것.** 급한 순서로 정렬한 작업 목록, 한 건의 단계를 보여주는 타일, 시간 제한을 기준으로 한 정체
표시, 화면 고정입니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| 질문과 함께 보내는 선택한 기록 | implemented | `console_rs/assets/js/chat-engine/05-tail.js`; `console_rs/src/domains/chat/part1_answerverificationmetrics.rs` | |
| 근거와 답의 비교 | implemented | `crates/core/fdai-domain-core/src/conversation_grounding/`; `crates/adapters/fdai-http-runtime/src/axum_server/part2_dispatch_axum_request.rs` | |
| 실시간 화면 | implemented | `console_rs/src/domains/operations/part1_panel_ids.rs`; `console_rs/assets/js/fdai-console-live.js` | |
| 화면 스냅샷 | not-started | `console/src/deck/context.tsx` | 이전 Console에만 있고 이를 읽는 서버가 없습니다. |
| 답변 계획과 계획 수립 라운드 | not-started | 없음 | |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/operator-console-view-snapshot.md)에 있습니다.

### 남은 작업

- [ ] 질문과 함께 화면에 보이는 행도 보낼지 결정합니다.
- [ ] 실시간 화면에 급한 순서로 정렬한 목록이 필요한지 결정합니다.
