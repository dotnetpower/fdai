---
title: 영구 Background Task Session
translation_of: background-task-sessions.md
translation_source: docs/roadmap/interfaces/background-task-sessions.md
translation_source_sha: 6603498b1e174285016ad059951e332d4b0c7bd6
translation_revised: 2026-12-31
---

# 영구 Background 작업 세션

이 설계는 운영자 대화에서 시작하는 영구 detached 읽기 전용 조사를 정의합니다. 작업 및
시도 상태, 임차 기간, 진행 상황, 취소, 재시작 동작, 대화 인계, 사용자 전달
경계, 운영자 가시성을 다룹니다.

> **범위:** Background 작업은 cloud 변경을 실행하지 않습니다. 변경 요청은 계속 타입이 지정된
> control loop, safety 검사, 사람 승인, Thor 실행, 롤백, Saga 감사를 통과합니다.
> Direct 및 streamed 읽기 조사는 별도의 Core 소유 실행 원장과 append-only 진행 상황 저장소를
> 사용합니다. 플래너와 읽기 프로바이더는 공유하지만 이 detached 시도 상태 머신을 재사용하지 않습니다.

> **현재 상태(2026-12-31 확인):** 간단한 버전이 콘솔에서 동작합니다. 기여자가 **백그라운드 작업** 화면에서
> 조사를 시작하면 콘솔이 뒤에서 채팅으로 답을 만들고, 답은 목록에 남습니다. 이 문서의 영구 버전은 아직
> 없습니다. 콘솔이 다시 시작되면 진행 중이던 조사는 끝나고, Operator에는 이 기능의 경로가 없습니다. 아래
> 내용은 설계입니다. 현재형으로 쓰여 있지만 [지금 동작하는 것](#지금-동작하는-것)에 적은 부분 말고는
> 동작하는 코드를 설명하지 않습니다.

## 지금 동작하는 것

- `POST /api/v1/operations/background-tasks`는 리소스와 질문을 받고 `202`로 답합니다. 기여자 역할이
  필요합니다. 무언가를 바꾸라는 요청과, 한 사람의 네 번째 진행 중 조사는 거절합니다.
- 콘솔은 조사를 한 번에 두 건 실행합니다. 각 조사는 시작한 사람의 권한으로, 채팅의 사용 한도 안에서
  채팅에 묻습니다. 자리가 날 때까지 최대 5분을 기다리고 최대 10분 동안 실행합니다.
- 기록은 `state_kv`의 항목 하나이며 상태, 사유, 답변을 담습니다. 시작, 끝, 취소는 각각 변경 기록을
  남기고, 이 기록에는 질문 내용이 없습니다.
- `POST /api/v1/operations/background-tasks/{id}/cancel`은 요청한 사람과 소유자가 쓸 수 있습니다. 목록에서는
  요청한 사람만 자기 조사를 봅니다. 소유자는 요청한 사람이 기록되지 않은 조사도 봅니다.
- 멈춘 콘솔이 실행하던 조사는 16분 뒤 실패로 표시합니다. 다시 시작하지는 않습니다.
- 질문과 답변은 채팅 대화로도 남으므로 그곳에서 이어서 물을 수 있습니다.

## 설계 요약

기여자가 제한된 작업 기록을 만들면 실행을 기다리지 않고 `202`를 받습니다. 조정기는
임차 기간으로 대기 중 시도를 점유하고, 격리된 타입이 지정된 읽기 서비스를 실행하며, 최종 결과와 pending
완료를 하나의 트랜잭션으로 저장합니다. 별도의 leased 완료 발신함이 출처 이력 라벨이
있는 대화 턴을 추가하고 변경할 수 없는 회신을 영속 대화 전달 원장에 큐에 추가합니다.

![설계 요약. 주요 단계는 Operator conversation, 영구 queued task, CAS lease claim, 읽기 전용 executor, Coalesced progress, Atomic terminal result 및 pending completion, Leased completion outbox, Idempotent conversation turn, Durable reply ledger입니다.](../../diagrams/generated/fdai-roadmap-interfaces-background-task-sessions-01.ko.svg)

## 계약 및 상태

`BackgroundTask`는 소유자 principal, 출처 대화 및 채널, 읽기 전용 kind, 제한된 프롬프트,
맥락 다이제스트, 기능 프로파일, 예산, 상관관계 ID, 멱등성 키, creation 시간,
보존 기한을 저장합니다. 첫 프로파일은 `background.read-only`만 지원합니다.
새 작업은 읽기 조사의 책임 에이전트로 Heimdall도 기록합니다. 기계적인
`background-task-coordinator`는 별도의 실행 워커로 유지하며, 기존 레코드에는 에이전트
귀속을 추론하여 채우지 않고 null로 유지합니다.

`BackgroundTaskAttempt`는 실행 이력을 작업 정의와 분리합니다. 상태는 다음과 같습니다.

```text
queued -> claimed -> running -> succeeded | failed | cancelled | timed_out | unknown
```

대기 중 시도에는 임차 기간과 결과가 없습니다. Claimed 및 running 시도에는 임차 기간이 있고 결과가
없습니다. 최종 시도에는 변경할 수 없는 결과가 있고 임차 기간이 없습니다. 생성자와 database
제약이 같은 규칙을 적용합니다.

각 최종 시도에는 다음 상태 머신을 사용하는 완료 발신함 행 하나가 있습니다.

```text
pending -> sending -> delivered
          -> failed -> sending
          -> abandoned
```

`sending`만 임차 기간을 가집니다. 점유와 함께 전달 시도 개수가 증가하며 최대 8회로 제한됩니다.
`delivered`와 `abandoned`는 최종 완료 상태입니다.

## 점유, 임차 기간 및 재시작 동작

PostgreSQL은 `FOR UPDATE SKIP LOCKED`로 대기 중 행 하나를 점유합니다. 시작, renew, 완료는
하나의 conditional 갱신에서 예상 개정 번호, 임차 기간 토큰, 만료되지 않은 임차 기간, 허용된 이전 상태를
요구합니다. 두 조정기가 같은 시도를 소유할 수 없습니다.

조정기는 실행기가 활성인 동안 임차 기간을 renew합니다. 만료된 claimed 또는 running 시도는
제한된 조정 조회를 통해 `unknown(process_lost)`이 됩니다. 대기 중으로 돌아가지 않고 자동 재시도도
하지 않습니다. 향후 재시도는 명시적으로 retryable인 작업 kind 또는 operator-confirmed 액션에만 linked
시도를 만듭니다.

## 실행 및 격리

목표 실행기는 다음 조건으로 타입이 지정된 read-investigation 서비스를 실행합니다.

- 서버가 소유한 범위, exact 리소스 해석, 등록된 읽기 도구 7개를 사용합니다.
- Narrator 백엔드, 상위 screen 상태, transcript, hidden reasoning, 변경 가능한 기억, event 버스,
 Thor, 실행기 신원을 전달하지 않습니다.
- Raw 프로바이더 출력 대신 정규화된 근거 결과와 범위가 제한된 semantic 진행 상황을 반환합니다.

조정기는 동시성, wall 시간, 토큰, 비용, tool-call, 진행 상황, 임차 기간 사용량을 제한합니다. 시간 초과,
취소, 실행기 오류는 각각 구분된 최종 사유를 생성합니다.
Daily 비용 구간은 task-provided 시각이 아니라 저장소의 UTC 시계를 사용합니다. 할당량이 활성화된
경우 서버 시간과 300초 넘게 차이 나는 creation 시각은 삽입 전에 차단되므로 호출자가 작업을
backdate 또는 future-date하여 다른 할당량 일을 선택할 수 없습니다.

## 진행 상황 및 backpressure

진행 상황은 kind, 제한된 message, 시각, 사용량 및 영속적인 append-order 키로 구성됩니다.
보고기는 구성된 간격마다 최대 한 이벤트를 기록하고 간격 안의 최신 갱신을 coalesce합니다. 저장소는
작업별 event 상한, 작업별 단조 증가 sequence 및 전역 단조 증가 append order를 적용합니다.
별도의 트랜잭션형 projection outbox는 재생 cursor를 전진시키는 대신 미게시 snapshot 및
progress 행을 lease로 점유하므로, 동시 트랜잭션의 commit 순서가 뒤바뀌어도 작업이 누락되지
않습니다. 임의 명령 로그를 대화 기록에 저장하지 않습니다.

목표 Operator API에서는 인증된 운영자가 GET 또는 server-sent events (SSE) 스트림으로 진행
상황을 읽을 수 있습니다. 최종 snapshot은 명시적인 progress watermark를 함께 전달하므로 스트림은
저장된 진행 상황, running 중이거나 선행 progress를 기다리는 동안의 제한된 하트비트, 그리고
projected progress watermark가 충족된 뒤의 최종 event 하나만 전송하고 종료합니다. 다른
소유자의 작업은 없는 작업과 같은 404 응답을 사용합니다.

## Command 및 권한 확인

독립 Operator Service는 고정된 conversation-family 매니페스트에서 다음 경로를 항상 구성합니다.
각 경로는 호출자 권한을 확인하고 주입된 변환 결과 판독기, 제안 발신함 또는 이벤트 스트림으로
위임합니다. 의존성이 없으면 `503`으로 닫힙니다. 버전이 지정된
`background-task-projection` `1.0.0` 전송 계약은 task, progress, completion 쓰기와
같은 트랜잭션 안에서 채워지는 영속 projection outbox에서 Core 소유 snapshot 및 progress
레코드를 점유한 뒤 Operator 소유 `operator_background_task_projection` 및
`operator_background_task_progress` 테이블로 반영합니다. Operator 경로는 이제 이
테이블만 읽고 Core `background_task_*` 테이블을 직접 조회하지 않습니다.

목표 background-task 구체화 로직은 다음 작업별 계약을 적용합니다.

- `POST /background-tasks`는 기여자 `start-read-investigation` 기능이 필요하고 즉시 반환합니다.
- `GET /background-tasks` 및 `GET /background-tasks/{task_id}`는 소유자 범위를 적용합니다.
- `GET /background-tasks/{task_id}/progress` 및 `/progress/stream`은 소유자 범위를 적용합니다.
- `POST /background-tasks/{task_id}/cancel`은 소유자 또는 FDAI Owner가 필요합니다.

생성과 취소는 기존 hash-chained state-store 감사 경계를 통해 기록됩니다. 요청 본문과 예산은
제한됩니다. 멱등성은 소유자 및 키 범위를 사용합니다.

Console은 Live 모드에서만 타입이 지정된 생성 양식과 소유자 범위 취소 명령을 제공합니다.
실패 후 재시도할 때 같은 멱등성 키를 유지하고, 접수 상태를 완료가 아닌 대기 중으로 표시하며,
Sample 모드는 읽기 전용으로 유지합니다. Operator 대화 경계는 영속 제안을 추가하기 전에
`ReadInvestigationProposalBody`로 생성 요청을 검증합니다.

교차 프로세스 읽기 조사 취소 명령은 정본 작업 identity를 대상으로 합니다. Core는 이를 대화형
실행 원장 또는 이 detached 작업 저장소 중 하나로 경로하고 선택된 상태 머신의 단일 writer를
유지합니다. Operator SSE 응답을 닫는 것은 취소 명령이 아닙니다. 전달 구독자만 분리하며 활성
영속 실행 또는 작업은 계속됩니다.

## 완료 발신함 및 재시도

최종 시도 갱신과 `pending` 완료 삽입은 하나의 PostgreSQL 트랜잭션으로 커밋됩니다.
조정기는 `FOR UPDATE SKIP LOCKED`로 due `pending` 또는 `failed` 완료를 점유하고 행을
`sending`으로 변경하며, 최종 compare-and-set 갱신에 임차 기간 토큰을 요구합니다. 싱크 publish 시간 초과는
완료 임차 기간 이내로 제한됩니다.

싱크 실패는 완료 행만 변경합니다. 결과를 다시 작성하거나 작업 실행을 다시 실행하지
않습니다. 재시도는 범위가 제한된 exponential 재시도 대기를 사용하고 조정기가 가장 가까운 due 완료
재시도를 프로세스 안에서 예약합니다. 외부 wake 신호이나 새 작업 생성을 기다리지 않습니다.
8회 시도 후 또는 다음 재시도가 보존 기한에 도달하면 완료는 `abandoned`가 됩니다.
싱크가 구성되지 않은 경우에도 조정은 보존 기한에 남아 있는 `pending` 완료를
`abandoned(retention_expired)`로 종료합니다. 최종 전이는 스키마 동등성을 위해 범위가 제한된
전달 시도 1회를 기록하며, 기존 정리가 작업을 다시 실행하지 않고 제거할 수 있게 합니다.

프로세스가 `sending` 임차 기간을 잃으면 조정이 행을 due `failed`로 변경합니다. 시도 또는
보존 한계가 소진된 경우에는 `abandoned`로 변경합니다. 이후 조정기는 조사를
재생하지 않고 reconciled 행을 점유할 수 있습니다.

## 완료 순서 및 재생

완료 감사, 이력 턴 및 outbound-enqueue 감사 순서는 안전하게 재생할 수 있도록 설계됩니다.
최종 projection 전송은 completion 시점의 progress watermark를 가변 task snapshot과 분리해
저장하며, 점유 쿼리는 해당 watermark 이하의 미게시 progress 행이 모두 확인되기 전에는 최종
snapshot을 넘기지 않습니다. 따라서 재생은 snapshot을 backlog에 묶어 두지 않으면서도 선행
progress가 보이기 전에 클라이언트가 종료되지 않게 합니다. 목표 싱크는
`background-task.completed` 및 `background-task.delivery-enqueued` 감사 이벤트를 영속 상태
표시를 통해 기록하며, 표시와 감사 항목은 원자적으로 커밋됩니다. 시도 및 액션별 규칙 기반
표시가 싱크 재시도 중에도 해당 감사 이벤트를 한 번만 작성하게 합니다.

대화 턴은 규칙 기반 턴 및 멱등성 ID, `[Background task result: ...]` 라벨,
상관관계 메타데이터, `trusted=false`를 유지합니다. Outbound 제출은 고정된 시도 출처를 재사용하므로
영속 회신 원장도 재생을 deduplicate합니다. 프로바이더 전달은 별도의 점유/임차 기간/ack 관심사로
남으며 외부 chat 프로바이더의 exactly-once 전달을 보장하지 않습니다.

## 운영 및 보존

목록 및 상세 변환 결과는 상태, 예산, 임차 기간 만료, 사용량, 진행 상황, 소요 시간 입력, 최종 사유를
표시합니다. 응답 계약은 최대 500자의 요청 요약, 최대 2,000자의 결과 요약, 최대 16개의 근거 참조,
잘림 표시, null이 가능한 책임 에이전트 귀속 및 별도의 실행 워커 라벨도 지원합니다. 버전이 지정된
전송 계약은 이제 이러한 범위 제한 필드를 `operator_background_task_projection`에 채우고,
`operator_background_task_progress`는 작업별로 범위가 제한된 진행 이력을 유지합니다.
Operator는 자기 소유 변환 결과 테이블만 읽고 넓은 맥락이나 다른 principal의 작업 개수를
노출하지 않습니다. Operator 보존 워커는 계약 기한이 지나면 만료된 변환 결과 행과 고아가 된 진행
레코드를 삭제합니다. 보존 정리는
작업 시도가 최종이고 작업 보존 기한이 지났으며 완료가 `delivered` 또는
`abandoned`인 경우에만 행을 선택합니다. 시도를 삭제하면 진행 상황 및 완료 발신함 행이
cascade됩니다. 따라서 pending, sending 또는 retryable 실패한 완료가 있으면 복구를 위해 작업
이력이 유지됩니다.

조정기는 제한된 종료 간격 동안 활성 작업을 배출합니다. 남은 작업은 프로세스 안에서
취소되고 프로세스 loss 뒤 임차 기간이 만료되면 `unknown`이 됩니다.

요청으로 생성된 attempt는 생성 감사 claim fence 뒤에서 시작합니다. Task store는 멱등적인
StateStore 표식과 감사 항목이 commit되고 서비스가 attempt에 표식을 기록하기 전에는 해당 attempt를
claim할 수 있게 만들지 않습니다. 재전달은 같은 표식을 재사용하고 claim fence만 복구합니다. 따라서
감사 또는 표식 실패는 감사되지 않은 provider 읽기를 허용하지 않고 영속 작업을 claim 불가 상태로
유지합니다.

## 검증

이 설계를 구현한 Rust 코드가 없으므로 이를 다루는 Rust 테스트도 없습니다. 구현할 때는 계약 한계,
변경 프로필 거부, 동시 점유, 오래된 개정 번호와 임차 거부, 소유자와 관리자의 취소, 진행 순서와 상한,
시간 초과, 종료, 프로세스 손실, 최종 결과와 발신함의 원자적 커밋, 제한된 전달 재시도, 보존 정리,
다시 실행해도 안전한 대화 인계를 테스트해야 합니다. PostgreSQL 동작은 실제 데이터베이스로 확인해야
합니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| 데이터베이스 테이블 | in-progress | `migrations/alembic/0042_20260720_0040_background_task.sql`; `migrations/alembic/0053_20260722_0051_background_task_completion.sql`; `migrations/services/0142_branches__operator-service__versions__20260829_operator_background_task_projection_transport.sql` | 마이그레이션이 작업, 진행, 완료, 변환 결과 테이블을 만듭니다. 이 테이블에 쓰는 Rust 코드는 없습니다. |
| 콘솔이 실행하는 조사 | implemented | `console_rs/src/domains/chat/investigations.rs`; `console_rs/src/repos/operations/investigations.rs` | [지금 동작하는 것](#지금-동작하는-것)을 참고하세요. PostgreSQL과 AI 모델이 없는 브라우저에서 확인했고, 배포된 설치에서는 확인하지 않았습니다. |
| 영구 저장소, 조정기, 실행기, 완료 전달 | not-started | 없음 | Rust 버전에는 구현되지 않았습니다. |
| Operator API 경로 | not-started | `crates/adapters/fdai-http-runtime/src/console_routes.rs` | `GET /background-tasks`는 사유 `not_implemented`와 함께 `503`을 반환합니다. 생성, 취소, 진행 경로 중 기록을 남기는 것은 없습니다. |
| Console 화면 | in-progress | `console_rs/src/repos/operations/background_tasks.rs`; `console_rs/templates/operations/panels/background-tasks.html` | 화면에서 조사를 시작하고, 진행을 보고, 취소합니다. 에이전트 토론과 이전 인벤토리 수집도 보여 줍니다. `operator_background_task_projection`은 쓰는 코드가 없어 읽지 않습니다. |
| 토픽과 설정 | in-progress | `infra/services/operator-service/modules/operator-service/main.tf` | Terraform은 여전히 읽기 조사 토픽 이름을 서비스에 설정합니다. 이 값을 읽는 Rust 서비스는 없습니다. |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/background-task-sessions.md)에 있습니다.

### 남은 작업

- [ ] 읽기 전용 실행기를 구현합니다. 역시 구현되지 않은
  [Azure 읽기 조사](azure-read-investigations-ko.md)의 도구도 필요합니다.
- [ ] 저장소, 조정기, 재조정, 할당량, 취소, 보존 정리를 구현합니다.
- [ ] 소유자 범위로 읽는 Operator 경로와 변환 결과 전송을 구현합니다.
- [x] Console 양식에서 조사를 실행하고 답을 목록과 대화에 남깁니다.
- [ ] 정한 기간이 지난 조사를 지웁니다.
- [ ] 배포된 환경에서 재시작, 프로세스 손실, 재시도, 보존 동작을 입증합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 격리된 조사 워커 | [제한된 작업 워커](../agents/bounded-task-workers-ko.md) |
| Operator 대화 경계 | [Operator Console](operator-console-ko.md) |
| 사용자 전달 내구성 | [영구 대화 전달](durable-conversation-delivery-ko.md) |
| 런타임 parity | [런타임 Parity](../deployment/dev-and-deploy-parity-ko.md) |
