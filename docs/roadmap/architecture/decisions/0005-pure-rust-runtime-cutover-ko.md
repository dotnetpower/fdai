---
title: ADR-0005 Pure-Rust 런타임 전환 및 헥사고널 워크스페이스
translation_of: 0005-pure-rust-runtime-cutover.md
translation_source_sha: ec3f44fb2450819fe6b887b3b2e136c24977489d
translation_revised: 2026-12-24
---
# ADR-0005: Pure-Rust 런타임 전환 및 헥사고널 워크스페이스

이 문서는 FDAI의 런타임 서비스, 공유 계약, 도메인 코어, 운영자 콘솔, 수명 주기 허브,
확장 패키지, 배포 CLI, 검증 도구를 Python에서 단일 Pure-Rust Cargo 워크스페이스로
전환한 아키텍처 결정을 기록합니다.

## 상태

**Accepted:** 2026-11-30. 워크스페이스 전반에 구현 및 전환이 완료되었습니다
([`rust_cutover_manifest.json`](../../../../rust_cutover_manifest.json),
[`Cargo.toml`](../../../../Cargo.toml)).

[기술 스택(`OD-1`)](../tech-stack-ko.md#od-1-core-런타임-언어)의 Python 3.12 런타임 언어
결정과 [다중 서비스 저장소 구조](../multi-service-repository-layout-ko.md)의 기존 Python
패키징 구성을 대체합니다.

## 맥락

초기 FDAI 프로토타입은 Python 3.12+와 FastAPI, Uvicorn, Pydantic, Alembic, uv, pytest,
Ruff, mypy를 사용해 3계층 트러스트 라우터, FDAI 에이전트 15종, 운영 온톨로지, 다중
서비스 컨트롤 플레인을 검증했습니다. 플랫폼이 프로덕션 하드닝과 Distroless 배포 단계로
진입하면서 세 가지 구조적 과제가 드러났습니다.

- **컴파일 타임 안전성과 엄격한 경계:** 안전성 핵심 컨트롤 플레인은 헥사고널 격리
  (`crates/core/fdai-domain-core`에서 네트워크, DB, 프로세스 I/O 금지), `unsafe` 코드 금지,
  `unwrap`/`expect`/`panic`/`todo` 컴파일 타임 차단을 워크스페이스 크레이트 전반에
  적용할 때 신뢰도가 크게 높아집니다.
- **단일 바이너리 운영 경량화:** 정적 링크된 Rust 바이너리 기반 Distroless 컨테이너는
  런타임 공격 표면을 줄이고, 인터프리터/휠 불일치를 제거하며, 프로덕션 이미지에서 Python
  런타임 의존성을 없앱니다.
- **통합 워크스페이스 거버넌스:** Python, Node, 셸 오케스트레이션을 병행 유지하면
  6개 백엔드 서비스, 4개 수명 주기 구성 요소, 4개 확장, 운영자 콘솔 전반에서 매니페스트
  중복과 테스트 콜드 스타트 지연, 패키징 오버헤드가 누적됩니다.

## 결정

FDAI는 헥사고널 경계로 구성된 28개 워크스페이스 크레이트를 포함하는 **100% Pure-Rust
Cargo 워크스페이스**(`Cargo.toml` + `Cargo.lock`)로 운영합니다.

1. **헥사고널 공유 크레이트 (`crates/`):**
   - `crates/core/fdai-domain-core`: 순수 도메인 로직, 운영 온톨로지, 인과 커널(Pearl
     Rung 2/3), 환각 방지 가드, 보증 트윈, 변경 검증, 대화 근거화를 담당합니다. `axum`,
     `reqwest`, `sqlx`, `rdkafka`, `azure_`, `tokio`, `std::net`, `std::process::Command`
     사용을 금지합니다.
   - `crates/ports/fdai-ports`: 공급자 중립 트레이트와 포트를 정의합니다.
   - `crates/contracts/fdai-contracts` 및 `crates/contracts/fdai-diagnostics`: 버전 관리되는
     서비스 간 와이어 타입과 로컬 런타임 진단 계약을 정의합니다.
   - `crates/adapters/`: `tokio`, `axum 0.8`, `hyper-rustls`, `tokio-rustls`, `ring`, `serde`
     기반의 실제 비동기 드라이버(`fdai-adapter-postgres`, `fdai-adapter-kafka`,
     `fdai-adapter-cloud`, `fdai-http-runtime`)를 제공합니다.
   - `crates/domain/evaluation-sdk`: 평가 및 벤치마크 SDK 계약을 제공합니다.
2. **독립 배포 백엔드 서비스 (`services_rs/`):**
   - `services_rs/core-control-plane`, `services_rs/operator-service`,
     `services_rs/document-ingestion-api`, `services_rs/document-processing-worker`,
     `services_rs/isolated-executor`, `services_rs/system-knowledge-service`.
3. **독립형 Pure-Rust 운영자 콘솔 (`console_rs/`):**
   - `fdai-console-v1`은 내장 템플릿, 모듈화된 바닐라 JS/CSS 자산, 라이브 PostgreSQL 조회
     데이터, 스트리밍 채팅, Typst 기반 PDF 보고서 생성을 포함한 운영자 UI를 Axum
     (`http://127.0.0.1:5290`)으로 직접 제공합니다.
4. **수명 주기, 확장, 도구, 벤치마크:**
   - `lifecycle_rs/{agent,hub,manager,release-hub}`
   - `extensions_rs/{aks-commerce,code-assurance,cost-governance,governed-chaos-provider}`
   - `tools_rs/fdai-deployment-cli` 및 `tools_rs/fdai-xtask`
   - `benchmarks_rs/{cybergym,sregym}`
5. **순서 보장 SQL 마이그레이션 및 Distroless 패키징:**
   - 모든 스키마 마이그레이션은 `migrations/0000_execution_order.json`으로 순서가 정의된
     `migrations/` 하위 순수 SQL 파일로 관리하며 `fdai-xtask check-migrations`로 검증합니다.
   - 컨테이너 이미지는 `deploy_rs/Dockerfile.distroless`, `deploy_rs/Dockerfile.hubs.rust`,
     `deploy_rs/Dockerfile.aks-observer`로 빌드합니다.
6. **Zero-Python 강제 및 이력 보관:**
   - `deny.toml`에서 내장 Python 런타임(`pyo3`, `rustpython`, `inline-python`)을 금지합니다.
   - `tools_rs/fdai-xtask`와 `.githooks/pre-commit`, `.githooks/pre-push`가 활성 경로의
     Zero-Python 정책, 헥사고널 코어 격리, SQL 마이그레이션 정합성, 워크스페이스 위생을
     강제합니다.
   - 기존 Python 구현은 감사 추적용으로 `_archive/python/`에 읽기 전용 보관하며 활성 빌드나
     배포에는 포함되지 않습니다.

### 변하지 않는 경계

- [FDAI 헌법](../fdai-constitution-ko.md)의 9대 원칙, 고정된 FDAI 에이전트 15종, 3계층
  트러스트 라우터(`T0` / `T1` / `T2`), 7대 실행 안전장치, 관찰 모드 우선 실제 적용 전환,
  [ADR-0002](0002-independent-runtime-axes-ko.md)의 독립 런타임 축은 그대로 유지됩니다.
- 단일 작성자 서비스 소유권, 클라우드 공급자 중립 어댑터(Azure 구현 대상, OPA/Rego
  코드형 정책, Terraform IaC, Event Hubs Kafka 와이어 프로토콜, PostgreSQL + pgvector),
  보호되는 프레임워크 표면(`scripts/lib/framework-surface.txt`)은 동일하게 적용됩니다.

## 대안

| 선택지 | 결과 |
|--------|------|
| 모든 백엔드 서비스에 Python 3.12+ 유지 | 대체되었습니다. 컨테이너 크기 증가, 런타임 타입 불일치, 15개 이상 배포판의 중복 패키징 부담이 큽니다. |
| PyO3 연결 기반 Rust 코어 + Python 서비스 하이브리드 | 선택되지 않았습니다. FFI 경계 복잡도, 인터프리터 수명 주기 위험, 이중 도구 체인이 생기며 `deny.toml`에서 `pyo3`를 금지합니다. |
| `event-ingest`만 Go로 점진 재작성 | 선택되지 않았습니다. 서비스 간 언어가 분열되면 공유 도메인 계약과 온톨로지 타입을 일관되게 유지하기 어렵습니다. |

## 영향

- **긍정적 영향:** 헥사고널 코어 격리, `unsafe_code = "forbid"`, 엄격한 Clippy 규칙의
  컴파일 타임 강제, 단일 잠금 파일(`Cargo.lock`), 빠른 로컬 기동(`make console-v1-up`,
  `make rust-fullstack-up`), 최소 CVE 표면의 Distroless 런타임 이미지 확보.
- **부정적 영향:** 기여자는 Rust stable 도구 체인(`rustup` / `cargo`)이 필요하며, 빌드
  캐시가 없는 초기 콜드 컴파일 시간은 인터프리터 기동보다 깁니다.
- **운영 영향:** 로컬 및 CI 검증은 `cargo check --workspace`, `cargo test --workspace`,
  `cargo run -p fdai-xtask -- verify|check-migrations|check-hygiene`(`make check`)를 중심으로
  수행합니다.
- **문서 영향:** `docs/roadmap-implementation/`의 이력 원장은 추가 전용 출처를 보존하면서
  활성 Rust 크레이트 경로와 보관된 Python 산출물을 명확히 구분해 기록합니다.

## 근거

- 워크스페이스 매니페스트 및 린트 정책: [`Cargo.toml`](../../../../Cargo.toml),
  [`deny.toml`](../../../../deny.toml)
- 전환 매니페스트: [`rust_cutover_manifest.json`](../../../../rust_cutover_manifest.json)
- 아키텍처 및 Zero-Python 게이트 실행기: [`tools_rs/fdai-xtask/`](../../../../tools_rs/fdai-xtask/)
- 로컬 및 컨테이너 실행 산출물: [`Makefile`](../../../../Makefile),
  [`deploy_rs/`](../../../../deploy_rs/), [`migrations/`](../../../../migrations/)
- 보호되는 프레임워크 표면: [`scripts/lib/framework-surface.txt`](../../../../scripts/lib/framework-surface.txt)

## 다음 단계

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 현행화된 기술 스택 | [기술 스택](../tech-stack-ko.md) |
| 물리적 Rust 워크스페이스 구조 | [다중 서비스 저장소 구조](../multi-service-repository-layout-ko.md) |
| 서브시스템과 크레이트 매핑 | [코드 맵](../code-map-ko.md) |
| 로컬 개발 명령어 | [로컬 개발 설정](../../../../DEVELOPING.md) |
