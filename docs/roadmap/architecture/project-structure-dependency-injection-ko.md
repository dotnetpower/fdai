---
title: 프로젝트 구조 의존성 주입
translation_of: project-structure-dependency-injection.md
translation_source_sha: ddd260b354d6ac11f797c301a88ba0668d2b9d6d
translation_revised: 2026-12-27
---
# 프로젝트 구조 의존성 주입

FDAI는 공급자 세부 사항과 고객별 선택을 코어 크레이트 밖에 둡니다. 이 문서는 배포나 포크가 무언가를 교체할 수
있는 지점, 현재 그 지점에 있는 구현, 그리고 설계만 있고 Rust 코드가 없는 주입 경계를 나열합니다.

> **주입 경계는 권한을 주지 않습니다.** 어댑터, 설정, 카탈로그 파일을 교체해도 구성 요소가 변경을 승인,
> 실행, 실제 적용으로 전환할 권리를 얻지 못합니다.

## 설계 개요

| 주입 경계 | 선택하는 곳 | 현재 런타임에서 사용 |
|-----------|-------------|----------------------|
| 트레이트 | 서비스를 조립하는 Rust 코드 | 일부 사용합니다. [공유 포트 트레이트](#공유-포트-트레이트)와 [서비스 내부 트레이트](#서비스-내부-트레이트)를 참조하세요. |
| 상태 객체 | 설정과 환경 변수 | 모든 서비스에서 사용합니다. |
| 카탈로그와 정책 파일 | 릴리스에 포함된 파일 | 사용합니다. |
| 인프라 변수 | Terraform 입력 | 사용합니다. |
| 확장 크레이트 | Cargo 의존성 | 사용하지 않습니다. |

## 의존성 주입을 통한 커스터마이제이션

공유 컨테이너 객체와 플러그인 로더는 없습니다. 각 서비스는 자신의 `main.rs`에서 구체적인 객체를 조립하며,
보통 `from_env`라는 생성자를 사용합니다. 세 가지 규칙이 적용됩니다.

- **코어 크레이트는 순수하게 유지합니다.** `fdai-agents`와 `fdai-domain-core`는 데이터를 받아 결정을
  반환합니다. I/O는 이를 감싸는 서비스가 수행합니다.
- **없는 의존성은 드러납니다.** 생성자는 아무것도 반환하지 않거나 `unavailable`을 보고하는 상태를 반환합니다.
  가짜 결과는 절대 반환하지 않습니다.
- **새 공급자는 새 어댑터 크레이트나 모듈입니다.** 코어 크레이트에 조건을 추가하지 않습니다.

### 주입 가능한 Seams

#### 공유 포트 트레이트

[`fdai-ports`](../../../crates/ports/fdai-ports)는 공급자 중립 트레이트 6개를 선언합니다.

| 트레이트 | 계약 | 구현 |
|----------|------|------|
| `TransactionalOutboxPort` | 멱등성 키마다 이벤트 하나를 준비합니다. | `fdai-adapter-postgres`의 `CasOutboxAdapter` |
| `EventBusConsumerPort` | outbox에 쓴 뒤에만 오프셋을 커밋합니다. | `fdai-adapter-kafka`의 `ManualCommitKafkaAdapter` |
| `KeylessCloudPort` | 클라우드 어댑터가 관리 ID를 사용하는지 보고합니다. | `fdai-adapter-cloud`의 `KeylessAzureAdapter` |
| `TemporalCausalStorePort` | 근거 기준 시각이 있는 토폴로지 및 텔레메트리 쿼리를 만듭니다. | `fdai-adapter-postgres`의 `PgTemporalCausalAdapter` |
| `DeploymentGatePort` | 배포 파이프라인에 게이트 결정을 게시합니다. | 없음 |
| `ItsmChangeBridgePort` | 서비스 데스크와 변경 요청 및 검토를 주고받습니다. | 없음 |

> **현재 한계:** 이 트레이트를 호출하는 서비스는 없습니다. 서비스는 구체적인 어댑터 유형을 사용하므로, 두 번째
> 공급자를 추가하려면 해당 어댑터를 사용하는 서비스의 코드를 변경해야 합니다.

`change_bridges.rs`에는 앞으로 만들 연결 어댑터가 따라야 하는 규칙도 있습니다. 외부 승인은 거부된 위험
등급(`A4`)을 무효화할 수 없고, 빠진 안전장치를 대신할 수 없습니다.

#### 서비스 내부 트레이트

다음 트레이트에는 런타임 구현과 테스트 구현이 모두 있으므로, 그 뒤의 동작을 네트워크 없이 테스트합니다.

| 트레이트 | 위치 | 런타임 구현 |
|----------|------|-------------|
| `Executor` | [`agent_runtime/mod.rs`](../../../services_rs/core-control-plane/src/agent_runtime/mod.rs) | 모의 실행, 변경, 롤백을 위해 `isolated-executor`를 HTTP로 호출합니다. |
| `Prices` | 같은 파일 | 공개 Azure 가격표를 HTTP로 호출합니다. |
| `MandatoryTelemetrySource` | [`telemetry_source.rs`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/telemetry_source.rs) | 모니터링 관측기의 Azure 텔레메트리 읽기입니다. |
| `AlertSession` | [`alert_intake.rs`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/alert_intake.rs) | 알림을 받는 Kafka 세션입니다. |
| `WorkloadExecutor` | 수명 주기 에이전트의 [`executor.rs`](../../../lifecycle_rs/agent/src/executor.rs) | Kubernetes API, `kubectl`, 또는 Azure Container Apps입니다. |
| `AzureTokenProvider` | 수명 주기 에이전트의 [`azure_auth.rs`](../../../lifecycle_rs/agent/src/azure_auth.rs) | 관리 ID입니다. |

대부분 서비스의 `migrated/` 아래에 있는 다른 트레이트에는 구현이 없으며, 아무 동작도 바꾸지 않습니다.

#### 설정, 카탈로그, 인프라

| 바꿀 대상 | 위치 | 참고 |
|-----------|------|------|
| 엔드포인트, 채널, 한도 | [`runtime-settings-catalog.json`](../../../config/runtime-settings-catalog.json) | 콘솔에서 저장하거나 배포가 설정합니다. [구성 모델](project-structure-ko.md#구성-모델)을 참조하세요. |
| 규칙, 액션 유형, 워크플로 | [`rule-catalog/`](../../../rule-catalog) | Core가 `FDAI_REPO_ROOT`의 트리를 읽고 시작할 때 동기화합니다. |
| 온톨로지 선언 | [`rule-catalog/vocabulary/`](../../../rule-catalog/vocabulary) | `FDAI_RULE_CATALOG_DIR`로 다른 카탈로그를 지정할 수 있습니다. 잘못된 카탈로그는 전체를 거부합니다. |
| 위험 표 | [`risk-classification.yaml`](../../../rule-catalog/risk-classification.yaml) | Core 서비스에 컴파일되므로 변경하려면 새로 빌드해야 합니다. |
| 정책 | [`policies/`](../../../policies) | `FDAI_POLICIES_DIR`과 `FDAI_OPA_BIN`이 파일과 OPA 바이너리를 선택합니다. |
| Azure 링크 매핑 | [`azure-arg-v1.yaml`](../../../rule-catalog/vocabulary/provider-relationship-mappings/azure-arg-v1.yaml) | 인벤토리 관측기에 컴파일됩니다. |
| 런타임과 데이터베이스 | [`infra/variables.tf`](../../../infra/variables.tf) | `compute_kind`는 `container_apps` 또는 `aks`입니다. `state_store_kind`는 `postgres_flex`이며, AKS에서는 `postgres_aks`도 가능합니다. `event_bus_kind`는 현재 값이 하나입니다. |

주입 경계처럼 보이지만 Rust 코드가 읽지 않는 파일도 있습니다. `rule-catalog/` 아래의 `-custom` 및
`-overrides` 디렉터리와 [`notifications-matrix.yaml`](../../../config/notifications-matrix.yaml)이
그렇습니다. 보안 알림 경로는 Core 서비스에 고정되어 있습니다.

#### 이용 권한

Core는 설치의 이용 권한을 읽고, 내장된 발급자 키로 서명을 확인한 뒤 결과를 게시합니다. 실행기는 형식화된 변경
전에 그 결과를 다시 읽으며, 최대 5분 동안만 유효하다고 봅니다. 이용 권한이 없거나 만료되었거나 읽을 수 없으면
변경을 보류합니다. [기능 라이선스](../fork-and-sequencing/capability-licensing-ko.md)를 참조하세요.

### 기능 번들

기능 번들은 선택적 기능을 규칙, 도구, 화면과 함께 하나의 단위로 제공하려는 설계입니다. Rust로 만들어지지
않았습니다. 런타임에 번들을 불러오거나 검증하거나 활성화하는 코드는 없습니다.

현재 [`extensions_rs/`](../../../extensions_rs)의 크레이트 4개는 자리만 잡아 둔 것입니다. 각각 서비스 설명자와
빈 라우터를 제공하며, 다른 크레이트는 이를 사용하지 않습니다. 설계는
[기능 번들 수명 주기](capability-bundle-lifecycle-ko.md)가 담당합니다.

## 설계했지만 만들지 않은 주입 경계

이전 Python 구현에는 주입 경계가 더 많았습니다. Python은 2026-12-08에 제거되었고, 다음 주입 경계에는 Rust
코드가 없습니다. Rust 구현과 테스트가 생기기 전에는 여기에 의존하지 마세요.

| 주입 경계 | 현재 대신 있는 것 |
|-----------|-------------------|
| 비밀, 메트릭, 로그, 추적, 인벤토리, 워크로드 ID의 공급자 인터페이스 | `fdai-adapter-cloud`와 Core 관측기의 구체적인 Azure 코드. 계약은 [CSP 중립성](csp-neutrality-ko.md)에 있습니다. |
| 주입하는 상태 저장소와 이벤트 버스 | 직접 사용하는 PostgreSQL, 에이전트 이벤트 로그, Kafka 어댑터. |
| 브라우저 근거 수집 | 저장된 메타데이터를 읽는 경로. 새 근거를 수집하는 것은 없습니다. |
| 형식화된 외부 RPC 레지스트리 | 없음. |
| 샌드박스 프로필과 실행 백엔드 | 없음. Python 작업은 `isolated-executor`를 통해서만 실행합니다. |
| 맥락 선택 정책과 궤적 데이터 세트 | 없음. |
| 자체 상태 내보내기 소스 | 시작 준비 상태와 Heimdall의 에이전트 상태 이벤트. |
| 전체 권한 개발 프로필 | 없음. 로컬 서비스는 더 넓은 권한을 갖지 않습니다. |

이 중 하나를 만들 때는 위의 규칙을 따르고, 같은 변경에서 [주입 가능한 Seams](#주입-가능한-seams)에 행을
추가합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 상위 설계 | [프로젝트 구조](project-structure-ko.md) |
| 공급자 중립 계약 | [CSP 중립성](csp-neutrality-ko.md) |
| 다운스트림 포크가 변경할 수 있는 것 | [다운스트림 포크 가이드](../fork-and-sequencing/downstream-fork-guide-ko.md) |
| 제공 상태와 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/project-structure-dependency-injection.md) |
