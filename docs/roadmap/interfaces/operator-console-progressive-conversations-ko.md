---
title: 오퍼레이터 콘솔 점진적 대화
translation_of: operator-console-progressive-conversations.md
translation_source_sha: b98a76b2f0c36c3bae3ddedf8cc4497710a2d104
translation_revised: 2026-12-26
---
# 오퍼레이터 콘솔 점진적 대화

이 문서는 답이 단계별로 나타나는 방법과, 최종이 되기 전에 고쳐지는 방법을 다룹니다.

> **현재 상태(2026-12-27 확인):** Rust Console은 답을 만드는 단계를 보여주고, 글을 바로 전달하며, 근거와
> 맞지 않으면 바꿉니다. 근거 계획 하나와 답 하나로 처리합니다. 병렬 가지, 확정된 조각, 조사 단계 묶음, 차례
> 예산, 맥락 접수증, Slack과 Teams의 공통 형식은 구현되지 않았습니다. 이전 글의 많은 부분은 Rust 서비스가
> 제공하지 않는 예전 웹 클라이언트 `console/`을 설명했습니다.
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-progressive-conversations-ko.md)에서 볼 수 있습니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| 답을 만드는 동안의 단계와 글 | implemented | `console_rs/src/domains/chat/part2_chat_stream.rs`; `console_rs/assets/js/chat-engine/02-trajectory-and-telemetry.js`; `console_rs/assets/js/chat-engine/04-ag-ui-and-stream.js` | |
| 한 번 다시 쓰기와 안전한 대체 글 | implemented | `crates/core/fdai-domain-core/src/conversation_grounding/`; `crates/adapters/fdai-http-runtime/src/axum_server/part2_dispatch_axum_request.rs` | |
| 읽은 기록으로 그린 차트 | implemented | `console_rs/src/domains/chat/planned_surfaces.rs` | |
| 저장된 대화와 다시 열기 | implemented | `console_rs/src/repos/chat/part2_format_iso_utc_to_kst.rs` | |
| Slack 답변 | implemented | `services_rs/operator-service/src/slack_bidirectional_gateway.rs`; `services_rs/operator-service/src/slack_channel_formatter.rs` | 진행 메시지 하나를 답으로 바꿉니다. |
| Teams 답변 | not-started | `services_rs/operator-service/src/slack_channel_formatter.rs` | 글 형식만 있습니다. |
| 가지, 확정된 조각, 단계 묶음, 예산, 접수증 | not-started | 없음 | `console/src/deck/`은 일부 필드를 읽을 수 있지만 보내는 서버가 없습니다. |
| 진행 지표 | not-started | 없음 | |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/operator-console-progressive-conversations.md)에 있습니다.

### 남은 작업

- [ ] 이제 계획 하나가 모든 기록을 읽으므로 아래의 작업 진행 설계가 여전히 필요한지 결정합니다.
- [ ] `console/`의 이전 클라이언트를 어떻게 할지 결정합니다.
- [ ] 배포된 Console에서 스트리밍, 화면 닫기, 대화 다시 열기를 확인합니다.

## Command Deck 작업 영역 수명 주기

Rust Console에는 채팅 화면과 옆에 열리는 채팅 창이 있고, 창은 전체 화면으로 넓힐 수 있습니다. 대화는 로그인한
사람의 것이므로 다른 화면을 열거나 창을 닫아도 끝나지 않습니다. 답하는 중인 질문은 화면을 닫아도 끝까지
처리하고 저장합니다.

화면은 선택한 기록을 채팅에 넘길 수 있습니다. 이 기록은 무엇에 대한 질문인지 알려 줄 뿐이고 사실은 서버가 직접
읽습니다. [화면 스냅샷](operator-console-view-snapshot-ko.md)을 참고하세요.

## 의미 최종 표현 계획

마지막 응답에는 글, 모델, 출처, 사용량, 확인 결과가 들어갑니다. 글이 먼저 나오고 표와 차트가 뒤따릅니다. 인사나
내장 지식으로 답하는 제품 질문처럼 기록이 필요 없는 답은 그렇게 표시하고 근거가 있다고 주장하지 않습니다.

### 증적에 결속된 답변 권한

답을 얼마나 믿을 수 있는지는 모델이 아니라 서버가 정합니다. 응답은 주장 확인을 통과했는지, 다시 쓴 뒤
통과했는지, 정해진 글로 바뀌었는지 알려 줍니다. 브라우저가 보낸 값으로는 이 결과를 높일 수 없습니다.

**구현되지 않은 것.** 원본마다 권한을 가진 접수증과, 두 원본이 서로 다를 때의 규칙입니다.

## 여러 원본을 사용하는 응답 표시

**설계입니다.** 답이 여러 원본을 쓰면 원본마다 완전성과 한계를 따로 유지합니다. 완전하지 않은 원본이 확인된
0이 되지 않습니다. 답할 수 없으면 무엇이 없고 다음에 무엇을 읽을 수 있는지 알려 줍니다.

지금은 근거 계획이 원본을 따로 읽고, 아무것도 찾지 못했거나 실패한 원본을 알립니다
(`console_rs/src/domains/chat/planned_evidence.rs`).

## 규칙 기반 교차 채널 표현 설계

차트는 모델이 아니라 고정된 코드가 고릅니다. Console은 시간에 따른 측정값은 선으로, 변경은 시간 순서 그림으로
그리며 답 하나에 최대 네 개입니다(`console_rs/src/domains/chat/planned_surfaces.rs`). 사람이 차트를 끌 수
있습니다.

### 결정 표

**설계입니다.** 이 표는 더 많은 차트를 위한 규칙입니다. 첫째와 둘째 행만 구현되었습니다.

| 근거 | 표시 | 필요한 조건 | 조건이 맞지 않을 때 |
|------|------|-------------|---------------------|
| 한 지표의 순서 있는 값 | 선 | 같은 단위와 순서 있는 시각 | 표 |
| 사건이나 변경 | 시간 순서 그림 | 순서 있는 시각 | 표나 목록 |
| 몇 개의 핵심 값 | 요약 | 정확한 값 | 목록 |
| 비교할 수 있는 값 2~12개 | 막대 | 같은 단위, 잘리지 않은 값 | 표 |
| 전체 중 일부 | 비율 | 알려진 전체 값 | 설명이 있는 표 |
| 이전과 이후 | 비교 | 같은 단위 | 표 |
| 한계나 없는 원본 | 안내 | 정확한 이유 | 글 |

### 온톨로지 기반 시각화 선택

**설계입니다.** 온톨로지가 값의 의미(시간에 따른 측정값, 전체의 일부 등)를 알려 주고 고정된 코드가 그에 맞는
차트를 고릅니다. 모델은 차트를 정할 수 없습니다. 두 값의 관련을 원인으로 표시하지 않습니다.

### 버전 및 실패 계약

차트를 그릴 수 없으면 화면은 글만 보여줍니다. Slack과 Teams가 함께 쓸 수 있는 버전이 있는 형식은 구현되지
않았습니다.

## 가지 계약

**구현되지 않았습니다.** 설계는 독립된 읽기 여러 개를 동시에 시작하고 각각에 이름, 상태, 끝을 둡니다. 가지
하나가 실패해도 나머지는 남고, 서로 다른 결과는 둘 다 보관합니다. 지금은 계획 하나가 기록을 읽고 화면은 이를 한
단계로 보여줍니다.

## 확정된 개정판

작성 중인 글은 최종이 아닙니다. 확인을 통과하지 못하면 스트림이 `restart`를 보내고, 새 글이 나오기 시작할 때까지
기존 글이 흐리게 남아 있습니다. 마지막 글만 저장합니다.

**구현되지 않은 것.** 답의 조각을 번호와 함께 하나씩 확정하는 기능입니다.

## 채널별 집약

- **Console:** 단계, 글, 표와 차트 순서로 보여줍니다. 세부 내용은 접혀 있습니다.
- **Slack:** 스레드의 메시지 하나로 작업을 시작했다고 알리고 그 메시지를 답으로 바꿉니다. Slack이 수정을
  거부하면 새 메시지로 답합니다.
- **Teams:** 구현되지 않았습니다.

## 취소, 한계치, 재생

- Console 프로세스 하나에서 동시에 처리하는 답은 최대 32개입니다. 다음 요청은 `429`를 받습니다.
- 요청 본문은 64 KiB, 모델에 보내는 근거는 20,000자까지입니다.
- 모델 호출마다 시간 제한이 있습니다. [세션과 모델](operator-console-runtime-model-ko.md)을 참고하세요.
- 화면을 닫아도 답은 취소되지 않습니다.
- 저장된 대화는 모델을 다시 호출하지 않고 보여줍니다.

## 작업 진행 계약

스트림은 작업의 부분마다 `trajectory` 단계를 하나씩 보냅니다. 질문 이해, 기록 읽기, 규칙과 감사 확인, 근거
정리, 작성입니다. 단계에는 걸린 시간과 짧은 설명이 있습니다. 비밀이나 모델의 숨은 추론은 들어가지 않습니다.

**구현되지 않은 것.** 다음은 여러 차례 읽는 긴 조사를 위한 생각입니다.

- 처음 읽기 전에 정하는, 차례 수와 읽기 수가 있는 계획
- 화면에 보여줄 수 있는 모델 호출, 토큰, 시간 예산
- 답에 영향을 준 개인 설정의 접수증
- 한도 때문에 작업이 끝났을 때 계속하기 위한 별도의 새 요청
- 단계마다 읽기, 모의 실행, 초안 작성을 구분하는 표시

무엇을 만들든 발견한 사실과 제안하는 변경은 분리하고, 어떤 단계도 실행을 허용하지 않습니다.

### 실시간 모델 호출 진행

Console은 계획 호출과 작성 단계를 실행하는 동안 모델 이름과 시간을 함께 보여줍니다. Operator 서비스는 다시 쓴
호출을 포함한 모델 호출 목록을 마지막 응답에 담습니다.

**구현되지 않은 것.** 모델 호출마다 보내는 실시간 메시지와 `FDAI_SEMANTIC_MODEL_CALL_PROGRESS` 설정입니다.

## 지표

질문 기록마다 각 단계의 시간을 남깁니다(`console_rs/src/domains/chat/turn_record.rs`). 가지, 수정, 스트림 누락의
합계는 수집하지 않습니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 근거 권한, 재생, 스트림 복구 | [콘솔 근거와 복원력](console-evidence-and-resilience-ko.md) |
| 화면 간 근거 권한 | [오퍼레이터 콘솔 화면 스냅샷](operator-console-view-snapshot-ko.md) |
| 대화 모듈 소유권 | [오퍼레이터 콘솔 모듈 지도](operator-console-module-map-ko.md) |
