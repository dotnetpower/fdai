---
title: 프로젝트 구조
translation_of: project-structure.md
translation_source_sha: 8f70fd1b676ed291be0cc66767da1abd9546423f
translation_revised: 2026-12-30
---
# 프로젝트 구조

FDAI는 하나의 웹 애플리케이션이 아니라, 얇은 콘솔과 채팅 채널을 갖춘 헤드리스 컨트롤 플레인입니다. 이
문서는 저장소를 이루는 부분, 각 부분이 의존할 수 있는 대상, 컨트롤 루프의 연결 방식, 구성값이 서비스에
전달되는 방식을 정의합니다.

> **물리적 배치:** [다중 서비스 저장소 레이아웃](multi-service-repository-layout-ko.md)은 각 패키지를,
> [코드 맵](code-map-ko.md)은 모듈을 나열합니다. 이 문서는 그 사이의 규칙을 담당합니다.

## 설계 개요

| 부분 | 경로 | 담당 |
|------|------|------|
| 코어 크레이트 | [`crates/core/`](../../../crates/core) | I/O 없는 판단. 에이전트 15개와 도메인 로직입니다. |
| 계약 | [`crates/contracts/`](../../../crates/contracts) | 버전이 있는 통신 형식, 런타임 설정, 진단. |
| 포트 | [`crates/ports/fdai-ports/`](../../../crates/ports/fdai-ports) | 공급자 중립 트레이트. |
| 어댑터 | [`crates/adapters/`](../../../crates/adapters) | PostgreSQL, Kafka, 클라우드, HTTP, 문서 I/O. |
| 백엔드 서비스 | [`services_rs/`](../../../services_rs) | 따로 배포할 수 있는 프로세스 6개. |
| 콘솔 | [`console_rs/`](../../../console_rs) | 서버에서 렌더링하는 운영자 화면과 읽기 모델. |
| 수명 주기 | [`lifecycle_rs/`](../../../lifecycle_rs) | Release Hub, Lifecycle Hub, 관리자, 수명 주기 에이전트. |
| 도구 | [`tools_rs/`](../../../tools_rs) | 배포 명령줄 도구, 로그 분석기, 저장소 검사. |
| 규칙과 정책 | [`rule-catalog/`](../../../rule-catalog), [`policies/`](../../../policies) | YAML 카탈로그와 Rego 정책. |
| 데이터베이스와 인프라 | [`migrations/`](../../../migrations), [`infra/`](../../../infra), [`deploy_rs/`](../../../deploy_rs) | SQL, Terraform, 컨테이너 이미지. |

루트 [`Cargo.toml`](../../../Cargo.toml)이 유일한 워크스페이스 매니페스트입니다. 구성원은 35개이고 잠금
파일은 하나입니다. 워크스페이스 린트는 `unsafe` 코드를 금지하고 `unwrap`, `expect`, `panic`을 거부합니다.
런타임이 Rust인 이유는 [ADR-0005](decisions/0005-pure-rust-runtime-cutover-ko.md)에 있습니다.

## 모듈 경계(모듈 Boundaries)

### 의존 방향

의존성은 안쪽을 향합니다. 크레이트는 이 저장소의 크레이트 중 마지막 열에 있는 것만 사용할 수 있습니다.
문서 어댑터인 `fdai-pdf-extract`와 `fdai-table-vision`은 아무것도 사용하지 않고, `fdai-xlsx-export`는
`fdai-contracts`만 사용합니다. 보고서를 만드는 `fdai-report-studio`는 `fdai-domain-core`와
`fdai-pdf-extract`, `fdai-xlsx-export`를 사용합니다.

| 크레이트 | 의존할 수 있는 대상 |
|----------|---------------------|
| `fdai-contracts`, `fdai-agents` | 저장소의 다른 크레이트 없음. |
| `fdai-diagnostics`, `fdai-domain-core` | `fdai-contracts`. |
| `fdai-ports` | `fdai-contracts`, `fdai-domain-core`. |
| `fdai-adapter-postgres`, `fdai-adapter-kafka` | `fdai-ports`. |
| `fdai-adapter-cloud` | `fdai-contracts`, `fdai-domain-core`, `fdai-ports`. |
| `fdai-http-runtime` | 계약, 코어 크레이트, 어댑터. |
| 서비스와 콘솔 | 계약, 코어 크레이트, 포트, 어댑터, `fdai-http-runtime`. |

이 표에서 세 가지 규칙이 나옵니다.

- 서비스 크레이트는 다른 서비스 크레이트에 의존하지 않습니다. 서비스는 버전이 있는 계약, HTTP,
  데이터베이스를 통해 만납니다.
- 코어 크레이트에는 I/O가 없습니다. `fdai-xtask`는 `crates/core/` 아래 모든 크레이트에서 `axum`,
  `reqwest`, `sqlx`, `rdkafka`, `azure_`, `tokio`, `std::net`, `std::process::Command`를 거부합니다.
- 공급자 세부 사항은 어댑터에 남습니다. 코어 크레이트는 중립적인 리소스 id와 유형만 보고, SDK 유형은 보지
  않습니다.

### 코어 크레이트

| 크레이트 | 담당 |
|----------|------|
| [`fdai-agents`](../../../crates/core/fdai-agents) | 정확히 15개인 에이전트의 레지스트리, 토픽마다 하나인 소유자, 판단, 위험, 안전장치, 변경, 비용, 학습 같은 순수 결정 함수. |
| [`fdai-domain-core`](../../../crates/core/fdai-domain-core) | 온톨로지 카탈로그와 릴리스, 인과 분석, 대화 근거 확인, 변경 관리, 코드 보안, 보안 태세 분석. |

에이전트는 다른 에이전트를 직접 호출하지 않습니다. `fdai-agents`의 `spec.rs`가 에이전트마다 소유하는 토픽과
구독하는 토픽을 정하고, 에이전트 런타임이 이를 전달합니다.

### 백엔드 서비스

| 서비스 | 포트 | 담당 |
|--------|------|------|
| [`core-control-plane`](../../../services_rs/core-control-plane) | 8014 | 에이전트 런타임, 관측기, 카탈로그 동기화, 분석, 알림, 라이선스. |
| [`operator-service`](../../../services_rs/operator-service) | 8010 | 인증된 운영자 요청, 채팅, Slack과 Teams 채널. |
| [`document-ingestion-api`](../../../services_rs/document-ingestion-api) | 8011 | 문서 접수. |
| [`document-processing-worker`](../../../services_rs/document-processing-worker) | 8012 | 로컬 문자 인식을 포함한 문서 처리. |
| [`isolated-executor`](../../../services_rs/isolated-executor) | 8013 | 승인된 고객 리소스 변경. |
| [`system-knowledge-service`](../../../services_rs/system-knowledge-service) | 8016 | 제품 자체에 대한 지식. |

서비스 설명자에 `executor_authority`를 선언하는 서비스는 `isolated-executor`뿐입니다. 이 서비스는 자체
관리 ID를 사용하고 안전장치를 다시 확인하므로, 호출자가 자기 변경을 스스로 승인할 수 없습니다.

> **알려진 예외:** 콘솔의 두 흐름은 Thor와 `isolated-executor`를 거치지 않고 Azure를 직접 변경합니다.
> [모델 프로비저닝](../../../console_rs/src/repos/model_provision_executor.rs)과
> [프라이빗 AKS 관측기 설치](../../../console_rs/src/repos/private_aks_executor.rs)입니다. Owner 한 명이
> 계획을 확인합니다. 긴급 정지는 두 흐름에 모두 적용되고, 각 변경 전에 기록을 저장합니다.

### 콘솔, 수명 주기, 선택적 크레이트

- `console_rs/`는 `fdai-console-v1`을 빌드합니다. `console_rs/src/domains/`는 화면을 렌더링하고,
  `console_rs/src/repos/`는 데이터베이스를 읽으며 설정과 요청을 저장합니다.
- `lifecycle_rs/`는 FDAI 자체의 설치를 관리합니다. 수명 주기 에이전트는 설치 옆에서 실행되며 그 설치만
  변경하고, 고객 워크로드는 절대 변경하지 않습니다. 이 구성 요소는 애플리케이션 서비스가 아니므로 위의
  6개에 포함하지 않습니다. [`lifecycle/README.md`](../../../lifecycle/README.md)를 참조하세요.
- `extensions_rs/`에는 선택적 크레이트 4개가 있습니다. 현재는 각각 서비스 설명자와 빈 라우터만 제공하며,
  다른 크레이트는 이를 사용하지 않습니다.
- `benchmarks_rs/`와 `crates/domain/evaluation-sdk/`에는 벤치마크 도구가 있습니다. 어떤 서비스도 이를
  사용하지 않습니다.

## 리포지토리 스크립트 레이아웃

[`scripts/`](../../../scripts) 아래의 셸 스크립트는 용도별로 나뉩니다. `agent`, `automation`, `build`,
`catalog`, `deployment`, `integrity`, `lib`, `operations`, `quality`, `security`입니다. 루트에는
`README.md`와 `verify.sh`만 있습니다. 저장소 검사는 스크립트가 아니라
[`tools_rs/fdai-xtask/`](../../../tools_rs/fdai-xtask)의 Rust 코드입니다.
[`scripts/README.md`](../../../scripts/README.md)를 참조하세요.

## 구조 CI 게이트

`fdai-xtask`는 Git 훅과 [`ci.yml`](../../../.github/workflows/ci.yml)에서 실행됩니다. 다음 구조 규칙을
강제합니다.

| 규칙 | 한도 |
|------|------|
| 코어 격리 | `crates/core/`에서 네트워크, 데이터베이스, 비동기 런타임, 프로세스를 사용할 수 없습니다. |
| 파일 크기 | Rust 파일마다 최대 2,000줄입니다. `/generated/`가 포함된 경로는 제외합니다. |
| 런타임 언어 | Python 파일, Python 인터프리터 호출, Python을 내장하는 크레이트가 없습니다. |
| 실제 어댑터 | 모든 어댑터 크레이트가 실제 네트워크 또는 연산 라이브러리에 의존합니다. |
| 마이그레이션 | SQL 파일, 매니페스트, 실행 순서가 서로 일치합니다. |
| 문서 | 섹션 링크, 번역, 이름으로 언급한 경로, 공개 id가 유효합니다. |

위의 의존성 표 전체를 검사하는 게이트는 없습니다. 순환은 `cargo`가 거부하고, 잘못된 방향의 새 의존성은 리뷰에서
거부합니다. 게이트를 추가하려면 `fdai-xtask`에 함수로 작성하고 `pre-push`에서 호출하며, 통과하는 트리와
실패하는 트리에 대한 테스트를 함께 추가하세요. 변경을 통과시키려고 한도를 완화하지 마세요.

## 의존성 주입을 통한 커스터마이제이션

공급자별 동작과 고객별 동작은 코어 크레이트의 조건문이 아니라 주입 경계를 통해 들어옵니다. 주입 경계는 포트
트레이트, 설정으로 만드는 상태 객체, 카탈로그 파일, 인프라 변수입니다. 서비스는 자신의 `main.rs`에서 구체적인
객체를 조립합니다. 공유 컨테이너 객체는 없습니다.

[프로젝트 구조 의존성 주입](project-structure-dependency-injection-ko.md)은 현재 있는 주입 경계와 그 구현,
그리고 설계만 있고 만들어지지 않은 주입 경계를 나열합니다.

## 컨트롤 루프 배선

![컨트롤 루프 배선. 주요 단계는 events, event-ingest / normalize + dedup, trust-router, t0-deterministic, t1-lightweight, t2-reasoning, quality-gate, risk-gate, executor, HIL approval / via chatops, no-op, delivery: gitops-pr / chatops입니다.](../../diagrams/generated/fdai-roadmap-architecture-project-structure-01.ko.svg)

그림은 논리적 단계를 보여 줍니다. 코드에서는 에이전트가 각 단계를 소유하고,
[`agent_runtime`](../../../services_rs/core-control-plane/src/agent_runtime/mod.rs)이 PostgreSQL의 이벤트
로그로 단계를 연결합니다. 에이전트 이벤트를 전달하는 메시지 브로커는 없습니다.

| 단계 | 소유자 |
|------|--------|
| 접수와 중복 제거 | Huginn. 인벤토리 및 로그 관측기와 외부 신호를 받습니다. |
| 탐지와 효과 확인 | Heimdall. |
| 판단과 위험 | Forseti. [`risk-classification.yaml`](../../../rule-catalog/risk-classification.yaml)의 위험 표를 사용합니다. |
| 사람 승인과 필요한 승인 수 | Var. |
| 변경 시작 | Thor. `isolated-executor`를 통해 시작합니다. |
| 롤백 | Vidar. |
| 감사 체인 | Saga. |

모든 경로에 다음 규칙이 적용됩니다.

- **복제본이 작업을 나눕니다.** 데이터베이스가 전달 건을 잠그므로 어느 복제본이든 가져갈 수 있습니다. 처리기는
  상태와 이벤트를 하나의 트랜잭션으로 커밋합니다.
- **shadow 모드가 먼저입니다.** 액션 유형은 운영자가 enforce 모드로 전환할 때까지 판단하고 기록만 하는
  shadow 모드에 머뭅니다.
- **실행기가 마지막으로 확인합니다.** 실행기는 담당 에이전트가 게시한 승인, 효과, 롤백 지시만 받아들입니다.
  승인자와 실행자는 달라야 하고, 승인 하나는 변경 하나에만 적용됩니다.
- **성공에는 독립적인 관측이 필요합니다.** 실행된 액션은 Heimdall이 효과를 확인한 뒤에만 `succeeded`가
  됩니다. 효과가 없으면 롤백을 시작하고, 측정하지 못한 효과는 `unverified`로 남습니다.
- **공급자 어댑터가 없는 액션은 기록만 합니다.** 완료했다고 보고하지 않습니다.

## 구성 모델

- **소스에 환경 값이 없습니다.** 고객, 테넌트, 환경 값은 환경 변수, 저장된 설정, 비밀 참조로 서비스에
  전달됩니다.
- **하나의 카탈로그가 설정을 설명합니다.**
  [`runtime-settings-catalog.json`](../../../config/runtime-settings-catalog.json)은 변수마다 분류, 사용하는
  서비스, 변경 시 재시작이 필요한지를 선언합니다.
- **저장한 값이 환경 변수보다 우선합니다.** 운영자가 콘솔에서 값을 저장하면 실행 중인 서비스가 30초마다 다시
  읽습니다. `FDAI_SETTINGS_LOCKED`는 배포 값을 고정합니다.
- **배포 환경 밖에서는 외부 전송이 꺼져 있습니다.** `FDAI_EXECUTION_VENUE=deployed`를 선언하지 않은
  프로세스에서는 저장한 값으로 알림이나 모델 호출을 켤 수 없습니다.
- **비밀은 데이터베이스에 저장하지 않습니다.** 배포 환경은 Key Vault에, 개발자 컴퓨터는 비공개 파일에
  저장합니다. 비밀을 로그, 감사 항목, 오류 메시지에 쓰지 마세요.
- **없는 의존성은 안전한 쪽으로 실패합니다.** 영향을 받는 기능은 사용할 수 없다고 보고하며, 결과를
  추측하지 않습니다.

## 저장소 관례

- **언어.** 런타임은 Rust입니다. 카탈로그는 YAML, 정책은 Rego, 인프라는 Terraform, 마이그레이션은 일반
  SQL입니다.
- **계약에는 버전이 있습니다.** 게시한 스키마 버전은 바꾸지 않습니다. 새 필드는 이전 판독기가 무시할 수 있는 새
  버전으로 제공합니다.
- **마이그레이션에는 순서가 있습니다.**
  [`0000_execution_order.json`](../../../migrations/0000_execution_order.json)이 순서를 정하며, 적용한 파일은
  수정하지 않습니다.
- **이미지는 최소한으로 만듭니다.** [`Dockerfile.distroless`](../../../deploy_rs/Dockerfile.distroless)가
  서비스 이미지를 빌드합니다. 로컬 서비스는 [`DEVELOPING.md`](../../../DEVELOPING.md)에 설명한 대로
  `make`로 시작합니다.
- **테스트는 코드 옆에 둡니다.** 안전 규칙을 변경할 때는 안전하지 않은 사례가 거부되는지 보여 주는 테스트를 함께
  추가합니다. 시간 제한이 있는 근거의 테스트는 고정된 시계를 사용합니다.
- **규칙과 정책 변경**은 회귀 테스트와 함께 제공하고 shadow 모드에서 시작합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 물리적 서비스와 패키지 소유권 | [다중 서비스 저장소 레이아웃](multi-service-repository-layout-ko.md) |
| 책임별 모듈 | [코드 맵](code-map-ko.md) |
| 주입 경계와 구현 | [프로젝트 구조 의존성 주입](project-structure-dependency-injection-ko.md) |
| 런타임과 도구 선택 | [기술 스택](tech-stack-ko.md) |
| 에이전트 역할과 경계 | [FDAI 에이전트](../agents/agent-pantheon-ko.md) |
| 제공 상태와 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/project-structure.md) |
