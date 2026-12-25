---
title: 코드 맵
translation_of: code-map.md
translation_source_sha: bd1ffe7ceaf674183711ba720fb18ed81145538c
translation_revised: 2026-12-25
---
# 코드 맵

이 페이지는 FDAI 런타임 배포 단위와 저장소 영역을 소스, 테스트, 소유 설계 문서에 연결합니다. 기능 상태나 구현 이력을 기록하는 대신 구현 경계를 찾을 때 사용합니다.

> **범위:** 이 인덱스는 안정적인 저장소 소유권을 기록합니다. 동작과 현재 구현 원장은 연결된 각 설계 문서가 소유합니다.
>
> **과거 기록:** 폐기된 혼합 목적 상태 원장은 [보관된 코드 맵 구현 원장](../../roadmap-implementation/architecture/code-map.md)에 남아 있습니다.

## 설계 개요

- **헥사고널 크레이트 소유권:** 순수 도메인 로직은 I/O 금지 경계인 `crates/core/fdai-domain-core`에, 공급자 트레이트는 `crates/ports/fdai-ports`에, 와이어 계약은 `crates/contracts/`에, 비동기 런타임/인프라 드라이버는 `crates/adapters/`에 배치합니다.
- **서비스 소유권:** `services_rs/` 및 `lifecycle_rs/` 아래의 배포 가능한 각 Rust 서비스는 자체 `Cargo.toml`, Axum 진입점, 핸들러, 테스트를 소유합니다.
- **독립형 콘솔:** `console_rs/`(`fdai-console-v1`)는 Node.js 런타임 없이 Axum으로 Pure-Rust 운영자 웹 콘솔을 직접 제공합니다.
- **워크스페이스 게이트:** `tools_rs/fdai-xtask/`가 Zero-Python 활성 경계, 헥사고널 코어 격리, SQL 마이그레이션 순서(`migrations/`), 저장소 위생을 강제합니다. 기존 Python 코드는 `_archive/python/`에 읽기 전용 보관합니다.

## 물리 크레이트 및 서비스 소유권

| 소유자 | 크레이트 / 소스 | 테스트 | 바이너리 / 라이브러리 |
|--------|-----------------|--------|-----------------------|
| Core 컨트롤 플레인 | [services_rs/core-control-plane](../../../services_rs/core-control-plane/src/) | `cargo test -p fdai-core-control-plane` | `fdai-core-control-plane` |
| Operator Service | [services_rs/operator-service](../../../services_rs/operator-service/src/) | `cargo test -p fdai-operator-service` | `fdai-operator-service` |
| Document Ingestion API | [services_rs/document-ingestion-api](../../../services_rs/document-ingestion-api/src/) | `cargo test -p fdai-document-ingestion-api` | `fdai-document-ingestion-api` |
| Document Processing Worker | [services_rs/document-processing-worker](../../../services_rs/document-processing-worker/src/) | `cargo test -p fdai-document-processing-worker` | `fdai-document-processing-worker` |
| Isolated Executor | [services_rs/isolated-executor](../../../services_rs/isolated-executor/src/) | `cargo test -p fdai-isolated-executor` | `fdai-isolated-executor` |
| System Knowledge Service | [services_rs/system-knowledge-service](../../../services_rs/system-knowledge-service/src/) | `cargo test -p fdai-system-knowledge-service` | `fdai-system-knowledge-service` |
| 운영자 콘솔 v1 | [console_rs](../../../console_rs/src/) | `cargo test -p fdai-console-v1` | `fdai-console-v1` |
| 도메인 코어 (I/O 금지) | [crates/core/fdai-domain-core](../../../crates/core/fdai-domain-core/src/) | `cargo test -p fdai-domain-core` | `fdai-domain-core` |
| 공급자 포트 | [crates/ports/fdai-ports](../../../crates/ports/fdai-ports/src/) | `cargo test -p fdai-ports` | `fdai-ports` |
| 서비스 계약 | [crates/contracts/fdai-contracts](../../../crates/contracts/fdai-contracts/src/) | `cargo test -p fdai-contracts` | `fdai-contracts` |
| 런타임 진단 | [crates/contracts/fdai-diagnostics](../../../crates/contracts/fdai-diagnostics/src/) | `cargo test -p fdai-diagnostics` | `fdai-diagnostics` |
| 인프라 어댑터 | [crates/adapters](../../../crates/adapters/) (`postgres`, `kafka`, `cloud`, `http-runtime`) | `cargo test -p fdai-adapter-postgres -p fdai-adapter-kafka -p fdai-adapter-cloud -p fdai-http-runtime` | 워크스페이스 어댑터 크레이트 |
| 수명 주기 허브 / 에이전트 / 매니저 / 릴리스 허브 | [lifecycle_rs](../../../lifecycle_rs/) (`hub`, `agent`, `manager`, `release-hub`) | `cargo test -p fdai-hub -p fdai-agent -p fdai-manager -p fdai-release-hub` | 수명 주기 바이너리 |
| 선택적 확장 패키지 | [extensions_rs](../../../extensions_rs/) (`aks-commerce`, `code-assurance`, `cost-governance`, `governed-chaos-provider`) | `cargo test -p fdai-aks-commerce -p fdai-code-assurance -p fdai-cost-governance -p fdai-governed-chaos-provider` | 확장 크레이트 |
| 배포 CLI 및 워크스페이스 게이트 | [tools_rs/fdai-deployment-cli](../../../tools_rs/fdai-deployment-cli/src/) 및 [tools_rs/fdai-xtask](../../../tools_rs/fdai-xtask/src/) | `cargo test -p fdai-deployment-cli -p fdai-xtask` | `fdai-deployment-cli`, `fdai-xtask` |
| 평가 SDK 및 벤치마크 | [crates/domain/evaluation-sdk](../../../crates/domain/evaluation-sdk/src/) 및 [benchmarks_rs](../../../benchmarks_rs/) (`cybergym`, `sregym`) | `cargo test -p fdai-evaluation-sdk -p fdai-bench-cybergym -p fdai-bench-sregym` | 평가 및 벤치마크 크레이트 |

## Core 컨트롤 플레인 및 도메인 지도

도메인 로직은 I/O 금지 경계인 [`fdai-domain-core`](../../../crates/core/fdai-domain-core/src/) 크레이트와 런타임 바이너리 [`services_rs/core-control-plane`](../../../services_rs/core-control-plane/src/)로 명확히 분리됩니다.

| 영역 | 소스 | 소유 설계 |
|------|------|-----------|
| 컨트롤 루프, 판테온 런타임 및 숙의 | [pantheon_control_loop/](../../../services_rs/core-control-plane/src/pantheon_control_loop/), [pantheon_deliberation/](../../../services_rs/core-control-plane/src/pantheon_deliberation/), [fdai-domain-core](../../../crates/core/fdai-domain-core/src/) | [실행 모델](../decisioning/execution-model-ko.md) 및 [에이전트 Pantheon](../agents/agent-pantheon-ko.md) |
| 대화 근거화, 환각 방지 및 커맨드 덱 | [conversation_grounding/](../../../crates/core/fdai-domain-core/src/conversation_grounding/), [anti_hallucination.rs](../../../crates/core/fdai-domain-core/src/anti_hallucination.rs), [constitutional_command_deck.rs](../../../crates/core/fdai-domain-core/src/constitutional_command_deck.rs) | [계층형 대화 계획](../interfaces/hierarchical-conversation-planning-ko.md) |
| 인과 온톨로지, 보증 트윈 및 카탈로그 동기화 | [causal_ontology.rs](../../../crates/core/fdai-domain-core/src/causal_ontology.rs), [assurance_twin_core.rs](../../../crates/core/fdai-domain-core/src/assurance_twin_core.rs), [ontology_catalog_sync.rs](../../../services_rs/core-control-plane/src/ontology_catalog_sync.rs), [catalog_sync.rs](../../../services_rs/core-control-plane/src/catalog_sync.rs) | [운영 온톨로지 플랫폼](operating-ontology-platform-ko.md) |
| 변경 관리 및 검증 | [change_management.rs](../../../crates/core/fdai-domain-core/src/change_management.rs), [change_verification.rs](../../../crates/core/fdai-domain-core/src/change_verification.rs) | [상용 변경 관리 연동](../change-management/commercial-change-management-integration-ko.md) |
| 관측기, AKS 아웃바운드 커넥터 및 워크로드/네트워크 분석기 | [azure_inventory_observer/](../../../services_rs/core-control-plane/src/azure_inventory_observer/), [azure_log_observer.rs](../../../services_rs/core-control-plane/src/azure_log_observer.rs), [aks_outbound_connector.rs](../../../services_rs/core-control-plane/src/aks_outbound_connector.rs), [k8s_workload_analyzer.rs](../../../crates/core/fdai-domain-core/src/k8s_workload_analyzer.rs), [network_posture_analyzer.rs](../../../crates/core/fdai-domain-core/src/network_posture_analyzer.rs) | [관측성과 감지](../rules-and-detection/observability-and-detection-ko.md) 및 [AKS 아웃바운드 커넥터](aks-outbound-connector-ko.md) |
| 엔터프라이즈 코드 보안 및 공급망 보호 | [code_security_enterprise.rs](../../../crates/core/fdai-domain-core/src/code_security_enterprise.rs), [extensions_rs/code-assurance](../../../extensions_rs/code-assurance/src/), [rule-catalog/code-security](../../../rule-catalog/code-security/) | [코드 보안 점검 결과](../operations/code-security-findings-ko.md) 및 [코드 보안 스캔](../operations/code-security-scanning-ko.md) |
| Azure IAM 권한 그룹 | [azure_iam_catalog.rs](../../../crates/core/fdai-domain-core/src/azure_iam_catalog.rs), [azure_iam_groups.rs](../../../crates/contracts/fdai-contracts/src/azure_iam_groups.rs) | [Azure IAM 권한 그룹](azure-iam-permission-groups-ko.md) |
| AI MCP 및 규칙 진화 | [ai_mcp_and_rule_evolution.rs](../../../services_rs/core-control-plane/src/ai_mcp_and_rule_evolution.rs) | [규칙 거버넌스](../rules-and-detection/rule-governance-ko.md) |
| 고차 모니터링 및 이관 코어 모듈 | [higher_order_monitor.rs](../../../crates/core/fdai-domain-core/src/higher_order_monitor.rs), [services_rs/core-control-plane/src/migrated](../../../services_rs/core-control-plane/src/migrated/) | [프로젝트 구조](project-structure-ko.md) |

## 독립 서비스 지도

| 서비스 | 책임 | 크레이트 지도 |
|--------|------|---------------|
| Operator Service | 인증된 운영자 API, 조회 모델, 승인 채널, 구독 보호 투영 및 영속 대화 변환 | [services_rs/operator-service](../../../services_rs/operator-service/src/) 및 [설계](../interfaces/operator-console-ko.md) |
| Document Ingestion API | 업로드 접수, 커넥터 상태, 문서 정책, 수집 게시 | [services_rs/document-ingestion-api](../../../services_rs/document-ingestion-api/src/) 및 [설계](../interfaces/document-ingestion-ko.md) |
| Document Processing Worker | 영속 추출, 로컬 Rust OCR, 인덱싱, 게시 | [services_rs/document-processing-worker](../../../services_rs/document-processing-worker/src/) 및 [설계](../interfaces/document-lifecycle-governance-ko.md) |
| Isolated Executor | Thor 소유 명령 처리, 공급자 효과, 실행 증적 | [services_rs/isolated-executor](../../../services_rs/isolated-executor/src/) 및 [설계](../decisioning/execution-model-ko.md) |
| System Knowledge Service | 상호 배타적인 Bot Framework 또는 HMAC 인증 Outgoing Webhook 멘션 유입을 통한 release 연결 저장소 지식 검색, 운영 권한 없음 | [services_rs/system-knowledge-service](../../../services_rs/system-knowledge-service/src/) 및 [설계](../interfaces/system-knowledge-service-ko.md) |
| 운영자 콘솔 v1 | 8개 도메인 허브, 라이브 PostgreSQL 조회 투영, 스트리밍 채팅, Typst PDF 보고서를 제공하는 Pure-Rust Axum SSR 콘솔 | [console_rs](../../../console_rs/) 및 [설계](../interfaces/operator-console-ko.md) |
| 수명 주기 허브 및 릴리스 허브 | 플릿 릴리스 카탈로그, 서명 번들 거버넌스, 관리형 업그레이드 컨트롤 플레인 | [lifecycle_rs/hub](../../../lifecycle_rs/hub/) 및 [lifecycle_rs/release-hub](../../../lifecycle_rs/release-hub/) |

서비스는 다른 서비스 구현 크레이트가 아니라 [`fdai-contracts`](../../../crates/contracts/fdai-contracts/)와 [`fdai-ports`](../../../crates/ports/fdai-ports/)에 의존합니다. 로컬 및 배포 조립은 같은 논리 topic, 멱등성, 준비 상태, 증적 경계를 유지합니다.

## 공유 크레이트

| 크레이트 | 책임 | 소스 |
|----------|------|------|
| `fdai-contracts` | 서비스 조립이나 공급자 I/O가 없는 버전별 프로세스 간 wire 서술자, codec, 준비 상태 레코드, 호환성 검사 | [crates/contracts/fdai-contracts](../../../crates/contracts/fdai-contracts/src/) |
| `fdai-diagnostics` | 제품 또는 실행 권한 없이 명시적으로 활성화하는 로컬 전용 CPU, 메모리, 프로세스 및 단계 프로파일링 계약 | [crates/contracts/fdai-diagnostics](../../../crates/contracts/fdai-diagnostics/src/) |
| `fdai-ports` | 상태 저장소, 이벤트 버스, 클라우드 공급자, 시크릿, 변경 브리지를 위한 공급자 중립 트레이트 | [crates/ports/fdai-ports](../../../crates/ports/fdai-ports/src/) |
| `fdai-adapter-postgres`, `fdai-adapter-kafka`, `fdai-adapter-cloud`, `fdai-http-runtime` | 공급자 포트, 인증, SSE, 로컬 OCR, 라이브 인프라 연결을 구현하는 실제 비동기 Tokio/Axum/rustls 드라이버 | [crates/adapters](../../../crates/adapters/) |

[공유 계약 런타임 참조](../../reference/shared-contract-runtime-ko.md)에서 버전 협상, 논리 topic, 실행 장소, 호환성 규칙을 설명합니다.

## 기타 저장소 소유자

| 경로 | 책임 |
|------|------|
| [Cargo.toml](../../../Cargo.toml) 및 [deny.toml](../../../deny.toml) | Pure-Rust 워크스페이스 매니페스트, 엄격한 린트 정책 및 금지 크레이트 강제 |
| [migrations](../../../migrations/) | `fdai-xtask check-migrations`로 검증하는 순서 보장 순수 SQL 스키마 마이그레이션 (`0000_execution_order.json`) |
| [deploy_rs](../../../deploy_rs/) | Distroless Dockerfile, Kubernetes 매니페스트 및 로컬 9-서비스 Rust 풀스택 실행 스크립트 |
| [eval](../../../eval/) 및 [benchmarks_rs](../../../benchmarks_rs/) | 이중 언어 평가 데이터셋 및 CyberGym / SREGym Rust 벤치마크 하네스 |
| [rule-catalog](../../../rule-catalog/) | Catalog-as-code 스키마, 어휘, 규칙, 수집 원본 |
| [policies](../../../policies/) | OPA/Rego policy-as-code |
| [infra](../../../infra/) | Terraform 모듈과 배포 루트 |
| [console](../../../console/) 및 [cli](../../../cli/) | 기존 SPA UI 소스 및 운영자 CLI 도구 |
| [scripts](../../../scripts/) | 저장소 무결성, 배포 및 문서 링크 검증 보조 스크립트 |
| [_archive/python](https://github.com/dotnetpower/fdai/tree/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python) | 전환 이전 Python 구현의 읽기 전용 이력 보관소 (빌드 및 배포 제외) |

## 이 지도 유지 관리

- 안정적인 소유자, 소스 루트, 테스트 루트, 배포 단위, 소유 설계가 바뀔 때만 이 페이지를 업데이트합니다.
- 동작, 구현 상태, 검증 근거, 제공 이력은 소유 설계 문서와 해당 구현 원장에 기록합니다.
- 항목은 하위 시스템 또는 패키지 수준으로 유지합니다. 기능 설명을 추가하는 대신 집중 문서에 연결합니다.
- 영문과 한국어 페이지를 함께 업데이트합니다. 문서 크기 게이트는 이 인덱스가 다시 상태 원장이 되지 않도록 제한합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 물리 서비스와 패키지 소유권 | [다중 서비스 저장소 레이아웃](multi-service-repository-layout-ko.md) |
| 모듈 경계와 의존성 주입 | [프로젝트 구조](project-structure-ko.md) |
| 서비스 작업 패키지와 로컬 우선 순서 | [서비스 분해 실행 계획](service-decomposition-execution-plan-ko.md) |
| 서비스 승격, 데이터 소유권, 롤백 | [서비스 승격과 데이터 소유권](service-graduation-and-ownership-ko.md) |
| 컨트롤 루프 권한 | [아키텍처 instructions](../../../.github/instructions/architecture.instructions.md) |
| 에이전트 역할과 권한 | [에이전트 Pantheon](../agents/agent-pantheon-ko.md) |
