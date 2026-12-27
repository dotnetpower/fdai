---
title: CSP-중립성 계약
translation_of: csp-neutrality.md
translation_source_sha: bdfe7c224b30960ec1efff1abc27ccedb0a5df6d
translation_revised: 2026-11-30
---

# CSP-중립성 계약

이 문서는 나중에 다른 클라우드를 추가해도 다시 만들지 않도록, FDAI가 클라우드와 만나는 경계에서 어떤 공개 형식과
프로토콜을 쓰려는지 다룹니다. [지금 지원하는 대상은 Azure뿐입니다](../../../.github/copilot-instructions.md#fdai-core-principles-must).

> **현재 상태(2026-12-27 확인):** Rust 버전은 이 생각을 일부만 지킵니다. 규칙, 리소스 종류, 결정하는 코드에는 클라우드
> 이름이 없지만, Core가 Azure를 읽는 코드를 직접 가지고 있고 바꿔 끼울 수 있는 공급자 층은 없습니다. 다른 클라우드를
> 추가하려면 설정만이 아니라 코드를 써야 합니다. 관심사마다 공급자 인터페이스를 두는 더 긴 설계는
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/csp-neutrality-ko.md)에 있습니다.

## 원칙

관심사마다 공개 형식 하나를 쓰고, 한 클라우드에만 있는 것은 가장자리에 둡니다. 결정하는 코드(`crates/core/`)에는
네트워크 호출이 없습니다. Azure와 통신하는 코드는 `crates/adapters/`와
`services_rs/core-control-plane/src/`의 관찰 모듈에 있습니다.

| # | 계약 | 형식 | Rust 버전 |
|---|------|------|-----------|
| 1 | 이벤트 버스 | Kafka 프로토콜 | Azure Monitor 경고에 씁니다. 에이전트는 PostgreSQL을 씁니다. |
| 2 | 런타임 | OCI 이미지 | Container Apps와 AKS |
| 3 | 시크릿 | 환경 변수 | 사용함. 저장한 설정은 Key Vault도 직접 호출합니다. |
| 4 | 워크로드 ID | OIDC 토큰 | 관리 ID를 쓰며 저장한 키가 없습니다. |
| 5 | 인벤토리 | 자체 기록 형식 | Azure Resource Graph와 Azure Resource Manager에서 읽습니다. |
| 6~8 | 메트릭, 로그, 추적 | 없음 | Core가 Azure Monitor와 Log Analytics를 직접 읽습니다. |

## 1. 이벤트버스 계약 - Kafka 와이어 프로토콜

`crates/adapters/fdai-adapter-kafka`는 직접 만든 작은 Kafka 클라이언트입니다. Entra 토큰으로 로그인하고 클라우드
라이브러리가 필요 없으므로, Kafka 프로토콜과 이 로그인 방식을 지원하는 브로커라면 Event Hubs를 대신할 수 있습니다.

쓰는 곳은 한 군데입니다. 인터넷에서 Core를 호출할 수 없으므로 Azure Monitor가 경고를 이벤트 허브에 쓰고 Core가
거기서 읽습니다(`mandatory_monitoring_observer/alert_intake.rs`).

- **전달:** 묶음을 처리한 뒤에 위치를 저장합니다. 경고가 두 번 올 수 있으며 두 번째 것은 id로 알아봅니다.
- **토큰:** 토큰은 Event Hubs 호스트에만 보냅니다.
- **에이전트:** 에이전트 사이의 이벤트는 Kafka 메시지가 아니라 PostgreSQL의 행입니다(`agent_runtime/store.rs`).
  트랜잭션 하나가 에이전트의 결과를 저장하고 이벤트를 끝난 것으로 표시합니다. 계속 실패하는 이벤트는 보관하고
  사람에게 알립니다.

Event Hubs나 Service Bus의 자체 라이브러리를 **쓰지 말고** Dapr도 추가하지 마세요.

## 2. 런타임 계약 - OCI 이미지 + Knative 호환 매니페스트

모든 서비스는 OCI 이미지입니다. Terraform이 Azure Container Apps나 AKS(`infra/runtimes/aks/`)에서 이미지를
시작합니다. 둘을 함께 만들어 내는 공통 매니페스트는 없습니다.

- 서비스는 `/healthz`와 `/readyz`에 응답합니다.
- Dapr나 특정 웹 프록시의 규칙에 의존하지 않습니다.
- 운영 환경에서는 이미지를 다이제스트로 지정합니다.

## 3. 시크릿 계약 - 환경변수 / K8s 시크릿

서비스는 환경 변수에서 시크릿을 읽습니다. Container Apps는 Key Vault에서, AKS는 Kubernetes 시크릿에서 값을
채웁니다. 변수 이름은 어디서나 같습니다.

예외가 하나 있습니다. Console에서 저장한 설정은
`crates/adapters/fdai-adapter-cloud/src/key_vault.rs`를 거치며, 이 코드는 관리 ID로 Key Vault를 호출합니다.

시크릿은 암호화했더라도 커밋하지 **마세요**. 시크릿이 없을 때 코드에 넣어 둔 값을 대신 쓰지도 마세요.

## 4. 워크로드 아이덴티티 계약 - OIDC 토큰

서비스마다 자기 관리 ID가 있고 받는 곳 하나를 위한 짧은 수명의 토큰을 받습니다. FDAI는 클라우드 키를 저장하지
않습니다. 승인하는 ID와 리소스를 바꾸는 ID는 언제나 다릅니다
([보안 및 ID](security-and-identity-ko.md#실행-아이덴티티)).

다른 클라우드라면 서비스 계정용 IAM 역할, 워크로드 ID 연동, SPIFFE가 같은 역할을 맡습니다.

## 5. 인벤토리 계약 - 리소스 그래프

인벤토리는 리소스와 그 사이 연결의 목록입니다. Core가 둘을 PostgreSQL의 `ontology_resource`와 `ontology_link`에
씁니다.

- **중립적인 기록:** 리소스의 종류는 FDAI 어휘에서 고르고 연결에는 `contains` 같은 이름이 있습니다. Azure id는
  속성으로만 보관합니다.
- **읽기:** Core는 Azure Resource Graph를 1,000행 단위로 읽고, 전체 읽기 사이에는 리소스 변경과 활동 로그를
  읽습니다. 한도에 도달하면 Azure가 요구하는 만큼 기다립니다.
- **불완전한 읽기:** 페이지가 빠지거나 응답이 잘리면 아무것도 지우지 않습니다.
- **외부 문자열:** 태그와 이름은 데이터일 뿐 지시가 아닙니다.
- **없는 층:** 쿼리는 `azure_inventory_observer/`에 있습니다. 다른 클라우드를 읽는 코드는 없습니다.

Console은 저장된 기록을 읽고 Azure를 직접 읽지 않습니다.
[네트워크 토폴로지 시각화](../interfaces/network-topology-visualization-ko.md)와
[지속적인 운영 인스턴스 그래프](continuous-operational-instance-graph-ko.md)를 참고하세요.

### 제한적인 NSG egress 환경의 Azure 인벤토리

네트워크 경로와 대체 순서는 [제한된 네트워크의 Azure 인벤토리](azure-inventory-network-paths-ko.md)에 있습니다.

## 6. 메트릭 조회 계약 - CSP-Neutral 샘플 Iterator

**구현되지 않았습니다.** Core가 Azure 메트릭과 Log Analytics를 직접 읽습니다. 설계의 두 규칙은 그대로입니다. 값이 없는
것도 올바른 답이며, 불완전한 결과로 자동 변경을 하지 않습니다.

## 7. 로그 조회 계약 - 구조화된 로그 Records

**구현되지 않았습니다.** 로그 쿼리는 Azure 관찰 모듈에 있는 KQL입니다.

## 8. 추적 조회 계약 - Distributed-Trace Spans

**구현되지 않았습니다.** 여러 서비스를 지나는 요청을 한 가지 형식으로 나타내려는 설계였습니다.

## Azure-Phase 실현 (요약)

지금 Azure에서 쓰는 것은 [원칙](#원칙)의 표에 있습니다.

## 승인된 대안 Azure 구현(Approved 대안 Azure Implementations)

| 관심사 | 지금 쓰는 것 | 나중에 가능하지만 작업이 필요한 것 |
|--------|--------------|------------------------------------|
| 이벤트 버스 | Kafka로 쓰는 Event Hubs | 다른 Kafka 브로커 |
| 런타임 | Container Apps 또는 AKS | |
| 데이터베이스 | Azure Database for PostgreSQL | 없음. 코드가 PostgreSQL 잠금과 SQL을 씁니다. |
| 시크릿 | Key Vault | |
| 인벤토리 | Resource Graph, 그다음 Azure Resource Manager | Defender for Cloud 인벤토리 |

## 비-Azure 경로 (가산)

다른 클라우드에는 다음이 순서대로 필요합니다. 키 없이 로그인하는 방법, 같은 리소스와 연결을 쓰는 읽기 코드, 그 클라우드의
종류를 FDAI 어휘에 맞추는 표, 변경을 실행하는 코드, Terraform 파일입니다. 처음에는 관찰만 합니다. 정해진 날짜는 없습니다.

## Anti-Patterns (간결)

- 여러 자체 큐 서비스를 인터페이스 하나로 감싸기. 동작이 너무 다르므로 Kafka 프로토콜을 씁니다.
- 이식성을 위한 층으로 Dapr 쓰기.
- 자체 라이브러리로 Event Hubs 쓰기.
- 결정하는 코드에서 클라우드 호출하기.
- 관리 ID로 되는 곳에 키 저장하기.

## 관련 문서

| 학습 대상 | 문서 |
|-----------|------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/csp-neutrality.md) |
| 이 계약을 실현하는 구체 스택 | [tech-stack-ko.md](tech-stack-ko.md) |
| 계약에서 렌더링되는 Azure 리소스 인벤토리 | [deploy-and-onboard-ko.md#azure-resource-inventory-minimum-set](../deployment/deploy-and-onboard-ko.md#azure-리소스-인벤토리-최소-세트) |
| 신원 모델과 시크릿 취급 심층 | [security-and-identity-ko.md](security-and-identity-ko.md) |
| 각 계약을 조립 루트에 노출하는 DI 경계 | [project-structure-dependency-injection-ko.md#주입-가능한-seams](project-structure-dependency-injection-ko.md#주입-가능한-seams) |
