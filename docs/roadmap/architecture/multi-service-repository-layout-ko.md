---
title: 다중 서비스 저장소 레이아웃
translation_of: multi-service-repository-layout.md
translation_source_sha: 644335fd8fcbe61c07e6c1c97c2f2e4db5d0b199
translation_revised: 2026-12-24
---
# 다중 서비스 저장소 레이아웃

FDAI는 6개의 독립 배포 백엔드 서비스(`services_rs/`), 독립형 운영자 콘솔(`console_rs/`),
4개의 수명 주기 구성 요소(`lifecycle_rs/`), 4개의 선택적 확장(`extensions_rs/`), 공유
헥사고널 코어/포트/계약/어댑터 라이브러리(`crates/`), CLI 및 검증 도구(`tools_rs/`),
벤치마크 하네스(`benchmarks_rs/`)를 포함한 28개 크레이트 규모의 단일 Pure-Rust Cargo
워크스페이스([`Cargo.toml`](../../../Cargo.toml) + `Cargo.lock`)를 사용합니다. Pure-Rust
전환 결정은 [ADR-0005](decisions/0005-pure-rust-runtime-cutover-ko.md)를 참조하세요. 기존
Python 패키지는 `_archive/python/`에 읽기 전용 보관합니다.

공유 의존성 제약과 보안 하한은 [`Cargo.toml`](../../../Cargo.toml)의
`[workspace.dependencies]`에 단일 정의하고 `Cargo.lock`에 고정하며, 내장 Python 런타임
(`pyo3`, `rustpython`, `inline-python`)을 금지하는 [`deny.toml`](../../../deny.toml)로
감사합니다.

## 패키징 계약

| 표면 | 소유권 계약 |
|------|-------------|
| 백엔드 서비스 (`services_rs/*`) | 각 `services_rs/*` 크레이트가 자체 `Cargo.toml`, Axum 바이너리 진입점(`src/main.rs`), 라우트/핸들러 라이브러리(`src/lib.rs`, 옮겨 온 경로 표를 아직 제공하는 서비스는 `src/migrated/` 포함), 단위/통합 테스트를 소유합니다. 6개 서비스는 `core-control-plane`, `operator-service`, `document-ingestion-api`, `document-processing-worker`, `isolated-executor`, `system-knowledge-service`입니다. |
| 헥사고널 공유 크레이트 (`crates/*`) | `crates/core/fdai-domain-core`는 순수 도메인 로직을 소유하며 네트워크, DB, 프로세스 I/O(`axum`, `reqwest`, `sqlx`, `rdkafka`, `azure_`, `tokio`, `std::net`, `std::process::Command`)가 금지됩니다. `crates/ports/fdai-ports`는 공급자 중립 트레이트를, `crates/contracts/{fdai-contracts,fdai-diagnostics}`는 버전 관리되는 서비스 간 와이어 타입과 로컬 진단 계약을, `crates/adapters/{fdai-adapter-postgres,fdai-adapter-kafka,fdai-adapter-cloud,fdai-http-runtime}`는 실제 비동기 Tokio/Axum/rustls 드라이버를 소유합니다. |
| 운영자 콘솔 (`console_rs/`) | `fdai-console-v1`은 Node.js 런타임 없이 8개 도메인 허브, 내장 템플릿, 모듈화 바닐라 JS/CSS 자산, 라이브 PostgreSQL 조회 투영, SSE 채팅 스트리밍, Typst PDF 보고서 생성을 제공하는 독립형 Pure-Rust Axum SSR 콘솔입니다. |
| 수명 주기 및 릴리스 허브 (`lifecycle_rs/*`) | `lifecycle_rs/{agent,hub,manager,release-hub}`는 플릿 릴리스 거버넌스, 서명 번들 메타데이터, 관리형 수명 주기 운영을 소유하며 `lifecycle_rs/{hub,release-hub}/ui/dist`에 사전 빌드된 UI 번들을 포함합니다. |
| 선택적 확장 (`extensions_rs/*`) | `extensions_rs/{aks-commerce,code-assurance,cost-governance,governed-chaos-provider}`는 코어 크레이트를 오염시키지 않고 선택적 기능을 독립 패키징합니다. |
| CLI 및 워크스페이스 게이트 (`tools_rs/*`) | `tools_rs/fdai-deployment-cli`는 Azure/오프라인 배포 CLI(`fdaictl`)를 소유합니다. `tools_rs/fdai-xtask`는 Zero-Python 활성 경로, 헥사고널 코어 격리, SQL 마이그레이션 무결성, 프레임워크 표면 매니페스트, 저장소 위생을 강제합니다(`make gates`). |
| 순서 보장 SQL 마이그레이션 (`migrations/`) | 모든 데이터베이스 스키마 마이그레이션은 `migrations/0000_execution_order.json`으로 순서가 정의된 순수 SQL 파일이며 `cargo run -p fdai-xtask -- check-migrations`로 대칭 검증합니다. |
| Distroless 컨테이너 이미지 (`deploy_rs/`) | `deploy_rs/Dockerfile.distroless`, `deploy_rs/Dockerfile.hubs.rust`, `deploy_rs/Dockerfile.aks-observer`로 경량 Rust 런타임 이미지를 빌드하며 `deploy_rs/start-fullstack-rust.sh`로 로컬 9개 Pure-Rust Axum 서비스를 기동합니다(`make rust-fullstack-up`). |
| 서비스 통신 | 서비스는 PostgreSQL 소유 투영과 Kafka 와이어 프로토콜 이벤트 버스를 통해 버전 관리되는 계약(`crates/contracts/fdai-contracts`)을 교환합니다. 한 서비스 바이너리는 다른 서비스 바이너리를 가져오지 않으며, `isolated-executor`만 클라우드 변경 권한을 보유할 수 있습니다. |

## 다중 서비스 저장소 레이아웃

```text
fdai/
├── Cargo.toml                         # Pure-Rust 워크스페이스 매니페스트 (28개 크레이트) + 엄격한 Clippy/forbid(unsafe_code) 린트
├── Cargo.lock                         # 단일 잠금 워크스페이스 의존성 그래프
├── deny.toml                          # 라이선스/보안 권고 정책 + pyo3 / rustpython / inline-python 금지
├── rust_cutover_manifest.json         # 전환 상태 (`cutover_complete: true`) 및 관리 크레이트 해시 목록
├── crates/                            # 헥사고널 공유 라이브러리
│   ├── core/fdai-domain-core/         # I/O 금지 도메인 코어: 인과 온톨로지(Pearl Rung 2/3), 환각 방지, 보증 트윈, 변경 검증, 대화 근거화, 커맨드 덱, IAM 카탈로그, 코드 보안, K8s/네트워크 분석기
│   ├── ports/fdai-ports/              # CSP 중립 트레이트 및 포트 (상태 저장소, 이벤트 버스, 클라우드, 시크릿, 변경 브리지)
│   ├── contracts/
│   │   ├── fdai-contracts/            # 버전 관리 와이어 계약, IAM 그룹, 변경 관리, AKS 커넥터, 고차 모니터
│   │   └── fdai-diagnostics/          # 로컬 전용 런타임 진단 계약
│   ├── adapters/
│   │   ├── fdai-adapter-postgres/     # 비동기 PostgreSQL + pgvector + 시계열/인과 온톨로지 드라이버 (tokio-rustls)
│   │   ├── fdai-adapter-kafka/        # 비동기 Kafka 와이어 프로토콜 이벤트 버스 드라이버 (tokio-rustls)
│   │   ├── fdai-adapter-cloud/        # 비동기 Azure REST/OpenAI/모델 프로비저닝 어댑터 (hyper-rustls)
│   │   └── fdai-http-runtime/         # 공유 Axum 0.8 런타임, Entra 인증, CORS, SSE, 로컬 Rust OCR, 라이브 인프라 연결
│   └── domain/evaluation-sdk/         # 평가 및 벤치마크 SDK 계약
├── services_rs/                       # 독립 배포 가능한 6개 Pure-Rust Axum 서비스
│   ├── core-control-plane/            # 판테온 컨트롤 루프, 숙의, Azure 관측기, AKS 아웃바운드 커넥터, 온톨로지 동기화, AI MCP 및 규칙 진화
│   ├── operator-service/              # 인증된 운영자 API, 조회 모델, SSE 중계, 구독 보호 투영
│   ├── document-ingestion-api/        # 문서 업로드 접수, 커넥터 상태, 수집 정책
│   ├── document-processing-worker/    # 영속 추출, Rust OCR, 인덱싱, 게시
│   ├── isolated-executor/             # Thor 소유 명령 실행, 안전장치, 실행 영수증
│   └── system-knowledge-service/      # 릴리스 고정 저장소 지식 검색 (읽기 전용)
├── console_rs/                        # Pure-Rust Axum SSR 운영자 콘솔 v1 (`fdai-console-v1`, :5290) + Typst PDF 엔진
├── lifecycle_rs/                      # 관리형 플릿 수명 주기: `agent/`, `hub/` (:8021), `manager/`, `release-hub/` (:8022)
├── extensions_rs/                     # 선택적 기능: `aks-commerce/`, `code-assurance/`, `cost-governance/`, `governed-chaos-provider/`
├── tools_rs/                          # `fdai-deployment-cli/` (`fdaictl`) 및 `fdai-xtask/` (워크스페이스 품질/아키텍처 게이트)
├── benchmarks_rs/                     # `cybergym/` 및 `sregym/` Rust 벤치마크 하네스
├── migrations/                        # 순서 보장 순수 SQL 마이그레이션 (`0000_execution_order.json`, `0000_migration_manifest.json`)
├── deploy_rs/                         # Distroless Dockerfile, K8s 매니페스트, `start-fullstack-rust.sh` / `stop-fullstack-rust.sh`
├── rule-catalog/                      # 코드형 카탈로그 스키마, 어휘, 규칙, 프롬프트, 수집 원본
├── policies/                          # T0 및 T2 검증기가 사용하는 OPA/Rego 코드형 정책
├── infra/                             # Terraform (HCL) 모듈 + 로컬 docker-compose (`infra/local/`)
├── console/ & cli/                    # 기존 Vite/Preact SPA 소스 및 Ink 운영자 CLI
├── site/                              # Astro / Starlight 이중 언어 문서 사이트
├── docs/roadmap/ & docs/roadmap-implementation/  # 설계 문서(EN+KO) 및 추가 전용 구현 원장
├── scripts/ & .githooks/              # 무결성, 배포, 문서 링크 검증 및 Pure-Rust pre-commit/pre-push 훅
├── _archive/python/                   # 전환 이전 Python 구현의 읽기 전용 이력 보관소
└── .github/                           # 지침, 스킬 및 CI/CD 워크플로
```

> 디렉터리와 크레이트 이름은 [language.instructions.md](../../../.github/instructions/language.instructions.md)의
> 정본 어휘를 따릅니다: `trust-router`, `deterministic-engine`, `rule-catalog`, `risk-gate`,
> `remediation-pr`, `shadow-mode`, `HIL`.
> 각 크레이트가 자체 단위 및 통합 테스트(`cargo test -p <crate>`)를 소유하며 `make check`로 전체 워크스페이스를 검증합니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| Pure-Rust 전환 결정 | [ADR-0005](decisions/0005-pure-rust-runtime-cutover-ko.md) |
| 모듈 경계, 확장 seam 및 조립 | [프로젝트 구조](project-structure-ko.md) |
| 서비스 추출 근거 및 폐기된 호환 경로 | [서비스 분해 실행 계획](service-decomposition-execution-plan-ko.md) |
| 서비스 승격 및 데이터 소유권 | [서비스 승격과 데이터 소유권](service-graduation-and-ownership-ko.md) |
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/multi-service-repository-layout.md) |
