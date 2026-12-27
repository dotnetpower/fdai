---
title: Access-Scoped 대화 검색
translation_of: conversation-search.md
translation_source_sha: 5252a1c7577e0c1d5fcea5b24a959298886a07ca
translation_revised: 2026-12-26
---

# Access-Scoped 대화 검색

이 문서는 로그인한 사람이 자신의 저장된 대화를 읽기 전용으로 검색하는 기능의 설계입니다. 검색의 의미,
누가 무엇을 볼 수 있는지, 영어와 한국어를 맞추는 방법, 결과가 출처를 밝히는 방법, 보존 기간을 다룹니다.

> **현재 상태(2026-12-27 확인):** Rust 버전에는 구현되지 않았습니다. 데이터베이스 테이블과 인덱스는
> 있지만, 대화 차례를 쓰거나 검색하는 Rust 서비스가 없습니다. Console 화면
> `/evidence/conversation-search`는 있지만 다른 것을 보여줍니다. 채널로 내보낸 메시지의 전달 기록입니다.

> **범위:** 검색은 이전 대화를 찾는 데 도움을 줍니다. 운영자 메모리, 의미 검색, 승인이나 실행 경로를
> 대신하지 않습니다.

제거된 Python 구현은 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/conversation-search-ko.md)에서 볼 수 있습니다.

## 한눈에 보는 설계

Operator 서비스는 검색하기 전에 누가 묻는지 확인합니다. 그 사람의 범위는 데이터베이스 쿼리 안에서
적용하고, 요청의 필터는 결과를 좁힐 수만 있습니다. 모델 호출은 필요 없습니다.

![한눈에 보는 설계. 주요 단계는 인증된 operator, GET search API, Server-resolved principal scope, Bounded query 및 filter, Generated trigram projection, Snippet 및 provenance, Authorized neighbor turn, Read-only Evidence panel, Untrusted narrator tool result입니다.](../../diagrams/generated/fdai-roadmap-interfaces-conversation-search-01.ko.svg)

## 계약

- `search`는 개수가 제한되고 순위가 매겨진 결과를 반환합니다.
- `context`는 결과 앞뒤로 최대 세 차례씩 반환합니다.
- `lineage`는 대화와 차례의 순서를 반환합니다.

범위에는 사람의 id와, 서버가 정한 허용 채널 및 허용 대화 목록이 들어갑니다. 요청으로 사람을 지정하거나
목록을 넓힐 수 없습니다. 검색어는 최대 256자, 결과는 최대 50건입니다. 문장 부호나 와일드카드만 있는
검색어는 데이터베이스에 묻기 전에 거부합니다.

## 조회 의미 규칙

| 모드 | 의미 |
|------|------|
| `terms` | 검색어의 모든 단어가 차례에 있습니다. |
| `phrase` | 문구가 그대로 나옵니다. |
| `prefix` | 검색어의 각 단어가 차례에 있는 단어의 앞부분입니다. |

글은 유니코드 NFKC와 대소문자 정리를 거쳐 영어와 한국어를 같은 방식으로 비교합니다. 강조 표시는 원문에서의
위치가 확실할 때만 반환합니다. 데이터베이스의 `search_text` 열은 소문자로 바꾼 글을 담고 트라이그램
인덱스가 있습니다. 검색 값은 매개변수로 전달하며 `%`, `_`, 역슬래시에는 특별한 의미가 없습니다.

## 권한 확인 및 privacy

모든 쿼리는 사람의 id로 시작합니다. 허용된 채널과 대화도 같은 쿼리 안에서 적용합니다.

- 다른 사람의 대화는 결과, 건수, 발췌, 크기 어디에도 나타나지 않습니다.
- 응답은 쿼리에 걸린 시간을 알려 주지 않습니다.
- 결과 id는 같은 범위와 함께 쓸 때만 동작합니다.
- 숨은 추론, 자격 증명, 원본 첨부 파일, 거부된 근거는 원본에 들어가지 않습니다.
- 내레이터에게 보내는 글은 `trusted: false`로 표시하며 어떤 권한도 주지 않습니다.

## Ranking 및 스니펫

트라이그램 유사도로 후보를 줄이고, 정확한 비교와 최종 순위 계산을 이어서 합니다. 순위가 같으면 시간, 대화
id, 차례 id 순으로 정렬합니다. 발췌는 최대 500자와 강조 32개이며 채널, 역할, 시간, 근거 참조를 밝힙니다.

## 영속성 및 보존

`migrations/alembic/0040_20260720_0038_conversation_search.sql`이 `conversation_turn`에 자동 생성 열
`search_text`와 인덱스를 추가하고, `migrations/services/0127_*`가 Operator 역할에 읽기를 허용합니다. 이
열은 원본 행에 속하고 차례는 대화와 함께 삭제되므로, 삭제된 대화가 검색에 남을 수 없습니다.

## 재구축 및 측정

재구축 명령은 없습니다. 자동 생성 열과 인덱스는 PostgreSQL이 스스로 관리합니다. 인덱스를 다시 만들어야
한다면 데이터베이스 관리자가 `REINDEX INDEX CONCURRENTLY`를 사용할 수 있습니다. 이 명령은 새 인덱스가
준비될 때까지 기존 인덱스를 유지합니다.

## API 및 Console

**설계.** Operator 서비스의 GET 경로 세 개입니다. `/me/conversations/search`,
`/me/conversations/search/{result_id}/context`, `/me/conversations/{conversation_id}/lineage`이며 지금은
모두 제공되지 않습니다.

**지금 Console이 하는 일.** `console_rs/src/domains/evidence/part1_panel_ids.rs`의
`GET /api/v1/evidence/conversations`는 먼저 Operator 서비스에 없는 `/conversations/search`를 요청하고,
다음으로 그 서비스가 측정하지 않았다고 답하는 `/me/context`의 대화를 요청합니다. 그 뒤 직접
`conversation_outbound_delivery`를 읽어(`console_rs/src/repos/evidence/part3_browser_evidence.rs`) 글과
채널로 거릅니다. 그래서 두 가지 한계가 있습니다.

- 목록이 로그인한 사람의 것으로 제한되지 않습니다.
- `mode`, `role`, `cursor`는 값이 올바른지만 확인하고 결과에는 반영하지 않습니다.

## 실패 behavior

잘못된 필터에는 `400`을 반환합니다. 범위 밖의 결과는 없는 결과와 똑같이 보입니다. 너무 오래 걸리는 쿼리는
중단합니다. 원본을 읽을 수 없으면 화면에 그렇게 표시하고 추측한 행을 보여주지 않습니다.

## 검증

이 설계의 테스트는 두 언어, 세 모드, 사람 사이의 격리, 삭제, 와일드카드만 있는 검색어 거부를 다뤄야
합니다. 지금은 그런 테스트가 없습니다. Console 경로의 테스트는
`console_rs/src/domains/evidence/tests.rs`에 있습니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| 테이블과 인덱스 | in-progress | `migrations/alembic/0040_20260720_0038_conversation_search.sql` | 존재하지만 `conversation_turn`에 쓰는 Rust 서비스가 없습니다. |
| 비교, 범위, 검색, 앞뒤 대화, 순서 | not-started | 없음 | 구현되지 않았습니다. |
| Operator 경로 | not-started | 없음 | 구현되지 않았습니다. |
| Console 화면 | in-progress | `console_rs/src/domains/evidence/part1_panel_ids.rs` | 대화 차례가 아니라 채널로 내보낸 전달 기록을 보여줍니다. |
| 내레이터 검색 도구 | not-started | 없음 | 구현되지 않았습니다. |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/conversation-search.md)에 있습니다.

### 남은 작업

- [ ] 어떤 저장소를 검색할지 정합니다. Console은 대화를 `conversation_turn`이 아니라 `state_kv`의
  `chat:session:*` 기록으로 저장합니다(`console_rs/src/repos/chat/part2_format_iso_utc_to_kst.rs`).
- [ ] 범위가 적용된 검색을 구현하고 Operator 서비스에서 제공합니다.
- [ ] 그때까지는 Console 화면 이름을 실제로 보여주는 것에 맞추고, 모든 전달 기록을 볼 수 있는 사람에게만
  목록을 보여줍니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|------------|------|
| 대화 영속성 및 consent | [Operator Console](operator-console-ko.md) |
| 프로바이더 및 전달 경계 | [Project Structure](../architecture/project-structure-ko.md) |
| Human 신원 및 역할 | [User RBAC and Entra 신원](user-rbac-and-identity-ko.md) |
| Working-context 수집 | [프롬프트 조립](../decisioning/prompt-composition-ko.md) |
