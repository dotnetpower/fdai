---
title: Operator Console Module Map and Boundaries
translation_of: operator-console-module-map.md
translation_source_sha: 7a45ac5eb8b60521f19ca39e4ee4ffb72ac73260
translation_revised: 2026-12-26
---
# Operator Console 모듈 지도 and Boundaries

이 문서는 소스 코드의 어느 부분이 Console의 어느 부분을 담당하는지, 각 부분이 무엇에 의존할 수 있는지
설명합니다.

> **현재 상태(2026-12-27 확인):** Rust 코드의 지도입니다. 이전 지도는 제거된 Python 모듈을 설명했으며
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-module-map-ko.md)에 있습니다.
> [`operator-console-module-inventory.json`](operator-console-module-inventory.json) 파일도 제거된 모듈만
> 담고 있습니다. 기록으로만 두고 안내로 쓰지 마세요.

## 프로그램

| 프로그램 | 소스 | 하는 일 |
|----------|------|---------|
| Console(`fdai-console-v1`) | `console_rs/` | 화면, 화면 데이터, 채팅을 제공합니다. PostgreSQL을 직접 읽습니다. |
| Operator 서비스 | `services_rs/operator-service/` | 채팅 답을 쓰고, Slack을 처리하고, 작은 HTTP API를 제공합니다. |
| Core | `services_rs/core-control-plane/` | 에이전트와 관찰 프로그램을 실행하고 Console에서 알림과 승인 작업을 받습니다. |
| 문서 서비스 | `services_rs/document-ingestion-api/`, `services_rs/document-processing-worker/` | 문서를 받고 글자를 읽습니다. |
| 지식 서비스 | `services_rs/system-knowledge-service/` | 지식 검색입니다. |
| 분리된 실행기 | `services_rs/isolated-executor/` | Azure 리소스를 바꾸는 유일한 프로그램입니다. Console에는 이를 위한 ID가 없습니다. |

`console/`에는 TypeScript로 만든 이전 웹 클라이언트가 남아 있습니다. Rust 서비스는 이를 제공하지 않으며, 이
클라이언트가 호출하는 경로는 대부분 존재하지 않습니다.

## Console 소스 지도

| 경로 | 담당 |
|------|------|
| `console_rs/src/main.rs`, `console_rs/src/lib.rs` | 시작과 종료, 전체 경로 |
| `console_rs/src/access_gate.rs` | 모든 화면과 데이터 경로의 로그인과 역할 |
| `console_rs/src/mutation_auth.rs` | 쓰기 경로가 모두 쓰는 하나의 확인 코드 |
| `console_rs/src/request_guard.rs` | 다른 사이트에서 온 쓰기 거부와 화면의 스크립트 정책 |
| `console_rs/src/upstream.rs` | Operator 서비스 호출 |
| `console_rs/src/domains/service_bridge.rs` | Core, 문서 서비스, 지식 서비스 호출 |
| `console_rs/src/domains/` | 메뉴마다 폴더 하나: `overview`, `operations`, `agents`, `governance`, `evidence`, `settings`, `labs`, `chat` |
| `console_rs/src/repos/` | 같은 메뉴의 데이터베이스 쿼리 |
| `console_rs/templates/`, `console_rs/assets/` | 화면 템플릿, 스타일, 스크립트 |
| `console_rs/src/domains/agent_gateway/` | MCP 서버와 에이전트 간 통신 경로 |

`domains/`의 경로 파일은 요청을 확인하고 응답을 만듭니다. SQL은 `repos/`에 둡니다. 측정하지 않은 값은 0이 아니라
`not-measured`로 알립니다.

## Operator 서비스 소스 지도

| 경로 | 담당 |
|------|------|
| `services_rs/operator-service/src/slack_bidirectional_gateway.rs` | Slack 메시지, 명령, 버튼, 알림 |
| `services_rs/operator-service/src/slack_channel_formatter.rs` | Slack과 Teams의 글 형식 |
| `crates/adapters/fdai-http-runtime/src/axum_server/` | `POST /chat/stream`을 포함한 HTTP 경로 |
| `crates/adapters/fdai-http-runtime/src/live_infra/` | 데이터베이스 읽기 |
| `crates/adapters/fdai-http-runtime/src/runtime_settings_store.rs` | 저장된 설정과 비밀 |

서비스의 `src/migrated/` 아래 파일은 Python에서 기계로 옮긴 것이며 정해진 자리 표시 값만 반환합니다. 거기 있는
경로나 이름을 동작하는 기능으로 보지 마세요.

## 공용 크레이트

| 크레이트 | 담당 | 사용하는 FDAI 크레이트 |
|----------|------|------------------------|
| `crates/contracts/fdai-contracts` | 함께 쓰는 데이터 형식과 설정 | 없음 |
| `crates/core/fdai-domain-core` | 외부 호출이 없는 규칙과 확인 | contracts |
| `crates/core/fdai-agents` | 에이전트 15개의 고정된 사실 | 없음 |
| `crates/ports/fdai-ports` | 외부 시스템과의 인터페이스 | contracts, domain core |
| `crates/adapters/fdai-adapter-cloud` | Azure와 Azure OpenAI | contracts, domain core, ports |
| `crates/adapters/fdai-adapter-postgres` | PostgreSQL | ports |
| `crates/adapters/fdai-http-runtime` | 서비스가 함께 쓰는 HTTP 서버 | contracts, core, 어댑터 |

## 의존성 규칙

contracts와 core 크레이트는 어댑터나 서비스를 쓰면 안 됩니다. Cargo가 순환 의존은 거부하지만, core 크레이트에
어댑터를 추가하는 것을 막는 별도 확인은 없습니다. 검토하는 사람이 `Cargo.toml`을 봐야 합니다.

## 경계 불변식

- 채팅의 글과 모델의 출력은 실행 권한이 되지 않습니다.
- 화면은 해당 기능의 엔드포인트로 변경을 요청합니다. 엔드포인트가 역할을 확인하고 필요하면 다른 사람에게
  승인을 요청합니다.
- 분리된 실행기만 관리 대상 리소스를 바꾸며, 승인된 뒤에만 바꿉니다.
- Console의 데이터베이스 ID는 데이터베이스 쓰기가 허용될 때만 쓸 수 있습니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/operator-console-module-map.md) |
| Console framing, 설정, 운영, RBAC 및 안전성 | [Operator Console](operator-console-ko.md)과 [Console 운영](console-operations-ko.md) |
| 런타임 모델 및 DI 경계 | [Operator Console 런타임 모델](operator-console-runtime-model-ko.md) |
| 영속 채널 전달 | [영속 대화 전달](durable-conversation-delivery-ko.md) |
