---
title: Azure에 FDAI 관리 콘솔 배포
description: Pure-Rust FDAI 관리 콘솔의 5가지 Azure 호스팅 구성을 비교하고, Entra ID 및 Azure PostgreSQL 연동 배포 방법과 구독 환경 제약 대응법을 안내합니다.
translation_of: azure-console-deployment.md
translation_source_sha: f5fa76ebbe717ac286c73162b600bd79da4f99c4
translation_revised: 2027-01-02
---

# Azure에 FDAI 관리 콘솔 배포

Microsoft Entra ID 로그인, Azure Database for PostgreSQL Flexible Server, 키 없는 Azure OpenAI
채팅을 연동하여 Pure-Rust **FDAI 관리 콘솔**(`fdai-console-v1`)과 동반 서비스
(`fdai-operator-service`, `fdai-core-control-plane`)를 Azure에 배포할 수 있습니다. 이 문서는
동일한 워크로드 기준으로 실제 배포하여 측정한 5가지 Azure 호스팅 구성을 비교하고, 지연 시간,
월간 비용, 신원 분리, 운영 부담 사이에서 환경에 맞는 방식을 선택하도록 안내합니다.

> **배포 범위:** 이 문서는 2x2 동일 리전 매트릭스(`ACA` 또는 `AKS`와 `managed` 또는
> `self-hosted` PostgreSQL 조합, `scripts/deployment/azure/deploy-console-azure.sh`)를 사용한
> 3-서비스 Pure-Rust 콘솔의 간소화된 Azure 배포와 호스팅 구성별 장단점을 다룹니다. 비공개
> Virtual Network 기반 AKS 설치, Release Hub 서명 이미지 검증, Lifecycle Hub 관리형 수명 주기
> 배포는 [배포 빠른 시작](deploy-quickstart-ko.md)과
> [Hub 관리형 수명 주기](../roadmap/deployment/hub-managed-lifecycle-ko.md)를 참조하세요.

## 이 문서에서 다루는 내용

이 기술 가이드는 3-서비스 Pure-Rust 콘솔의 아키텍처와 권한 분리 원칙을 설명합니다. 같은
데이터베이스와 Entra ID 신원으로 5가지 Azure 호스팅 방식을 교차 실측한 결과를 비교하고,
Azure Container Apps(ACA)와 Azure App Service Sidecar 배포 절차, 그리고 새로운 구독에 처음
배포할 때 자주 마주치는 제약 사항 해결법을 정리합니다.

## 목표 아키텍처 및 신원 경계

Pure-Rust 콘솔 스택은 브라우저 화면 제공, API 오케스트레이션, 클라우드 관측 역할을 3개의
distroless 컨테이너로 나누어 최소 권한(least privilege)을 적용합니다. 사람 승인(human-in-the-loop,
HIL)과 변경 실행에 필요한 상위 권한 신원은 콘솔과 분리되어 유지됩니다.

```mermaid
flowchart LR
  Browser["운영자 브라우저<br/>(Entra ID SSO)"] -->|HTTPS 443| Console["fdai-console-v1 :5290<br/>(외부 수신 / Easy Auth v2)"]
  Console -->|내부 HTTP +<br/>Entra JWT 또는 HS256 어설션| Operator["fdai-operator-service :8010<br/>(내부 전용)"]
  Operator -->|내부 HTTP| Core["fdai-core-control-plane :8014<br/>(내부 전용)"]
  Console -->|풀링된 TLS| PG[("Azure PostgreSQL<br/>Flexible Server (SSL)")]
  Operator -->|풀링된 TLS| PG
  Core -->|풀링된 TLS| PG
  Operator -->|Managed Identity<br/>(키 없음)| OpenAI["Azure OpenAI"]
  Core -->|Managed Identity<br/>(Reader)| ARM["Azure Resource Manager"]
```

| 서비스 컨테이너 | 포트 및 노출 범위 | 최소 권한 Managed Identity | 주요 역할 |
|-----------------|-------------------|----------------------------|-----------|
| `fdai-console-v1` | `5290`, 외부 HTTPS | `AcrPull` 전용 | 콘솔 UI 및 `/api/v1/*` 라우트 제공, Easy Auth 세션 검증 및 브리지, Azure 리소스 변경 권한 없음 |
| `fdai-operator-service` | `8010`, 내부 HTTP 전용 | `AcrPull`, `Cognitive Services OpenAI User` | Entra ID RS256 JWKS(및 선택적 내부 HS256 어설션) 기본 차단(fail-closed) 인증 강제, 운영 API 제공, 키 없는 Azure OpenAI 스트리밍 채팅 처리 |
| `fdai-core-control-plane` | `8014`, 내부 HTTP 전용 | `AcrPull`, 관리 그룹 또는 구독별 읽기 전용 역할 | 시작 시 저장소 운영 규칙, 기능 카탈로그, 워크플로우, 담당 체계, 온톨로지 카탈로그 자동 적재, 읽기 전용 실시간 Azure 인벤토리 관측 수행 |

## 5가지 Azure 호스팅 구성 비교

아래 5가지 구성은 동일한 컨테이너 이미지(`fdai-console-v1`, `fdai-operator-service`,
`fdai-core-control-plane`), 동일한 Entra ID v2 앱 등록, 동일한 Azure PostgreSQL Flexible Server
인스턴스(운영 규칙 8,570건, 기능 60종, 워크플로우 16종, 15개 에이전트 담당 체계, 실시간 관측
Azure 리소스 820건 적재), 동일한 키 없는 Azure OpenAI 배포본을 기준으로 동시에 실측했습니다.

| 비교 항목 | 1. ACA 3-서비스 (PG 동일 리전) | 2. ACA 3-서비스 (원격 리전 PG) | 3. App Service B1 Sidecar (`sitecontainers`) | 4. Azure VM + Docker + Caddy + `oauth2-proxy` | 5. ACI 3-컨테이너 그룹 |
|-----------|--------------------------------|--------------------------------|----------------------------------------------|-----------------------------------------------|------------------------|
| 브라우저 Entra ID SSO | 지원 (Easy Auth v2 + HS256 브리지) | 지원 (Easy Auth v2 + HS256 브리지) | 지원 (Easy Auth v2 + 내장 로컬 TokenStore) | 지원 (`oauth2-proxy` Entra OIDC) | 기본 미지원 |
| 비인증 API 차단 | 기본 차단 (`401`) | 기본 차단 (`401`) | 기본 차단 (`401`) | 기본 차단 (`401`) | 기본 차단 (백엔드 `401`) |
| 관리형 HTTPS / 자동 TLS | 지원 (ACA Managed TLS) | 지원 (ACA Managed TLS) | 지원 (App Service Managed TLS) | 지원 (Caddy Let's Encrypt TLS 1.3, HTTP/3) | 미지원 (별도 게이트웨이 없으면 평문 HTTP) |
| DB 왕복 지연 (`db_latency_ms`) | **4 ms** | 147 ms | 142 ms | 40 ms | 147 ms |
| 다중 쿼리 대시보드 (`/api/v1/overview/dashboard`) | **1,084 ms** | 2,842 ms | 3,465 ms | 1,745 ms | 3,070 ms |
| 캐시된 규칙 조회 (`/api/v1/governance/rules`, 8,570건) | 640 ms | **58 ms** | **85 ms** | 709 ms | **30 ms** |
| Core 심의 조회 (`/api/v1/agents/deliberations`) | **631 ms** | 3,897 ms | 4,139 ms | 1,723 ms | 4,251 ms |
| 키 없는 Azure OpenAI 채팅 (`POST /api/v1/chat/stream`) | 통과 (`4.0 s`) | 통과 (`3.2 s`) | 통과 (`3.1 s`) | 통과 (`4.1 s`) | 통과 (`3.4 s`) |
| 예상 월간 컴퓨팅 비용 (DB 제외) | 약 45-75 USD (3개 앱 상시 기동, scale-to-zero로 절감 가능) | 약 45-75 USD (3개 앱 상시 기동) | **약 13 USD 고정** (단일 Linux B1 플랜) | 약 30-65 USD (VM SKU에 따라 상이) | 약 60-75 USD (2 vCPU / 3.5 GB 상시) |
| 운영 부담 | 낮음 (완전 관리형, 서비스별 독립 확장) | 낮음 (완전 관리형) | 낮음 (단일 앱, Always On, 내장 TokenStore) | 높음 (OS 패치, Caddy, `oauth2-proxy`, NSG 관리) | 중간 (단일 YAML, 별도 HTTPS/SSO 게이트웨이 필요) |

> **지연 시간 트레이드오프 참고:** 위 실측에서 구성 2, 3, 5는 운영자와 같은 리전(PostgreSQL
> 리전과 왕복 약 140 ms 거리)에서 실행했고, 구성 1은 PostgreSQL과 동일한 리전, 구성 4는
> 인접 리전(PostgreSQL과 약 40 ms 거리)에서 실행했습니다. 구독에서 운영자 리전에 Azure
> PostgreSQL Flexible Server 생성을 허용한다면, 컴퓨팅과 PostgreSQL을 운영자 리전에 함께
> 배치하여 짧은 클라이언트 응답 시간과 `2-4 ms` DB 지연을 동시에 얻을 수 있습니다.

## 환경별 권장 구성

- **프로덕션 및 다중 팀 운영(권장):** **PostgreSQL과 동일 리전에 배치한 ACA 3-서비스**를
  선택하세요. 각 서비스가 독립적으로 배포되고 확장되며, 서로 다른 Managed Identity를 유지하고
  `fdai-console-v1`만 외부 HTTPS로 노출하므로 FDAI의 최소 권한 경계에 가장 잘 맞습니다.
- **소규모 팀 또는 최저 고정 비용:** **PostgreSQL과 동일 리전에 배치한 App Service Linux B1
  Sidecar(`sitecontainers`)**를 권장합니다. 월 약 13 USD 고정 비용의 B1 인스턴스 1대에서 3개
  컨테이너가 `127.0.0.1`로 통신하며, 외부 Storage Account 없이도 App Service 내장 로컬 파일시스템
  TokenStore(`/.auth/me` HTTP `200`)가 기본 동작합니다.
- **단일 호스트 직접 제어 또는 HTTP/3 요구:** OS 보안 패치, Virtual Network 서브넷 Network
  Security Group(NSG), 리전별 VM SKU 할당량을 직접 운영할 수 있는 팀에 한해 **Azure VM + Docker
  + Caddy + `oauth2-proxy`**를 선택하세요.
- **단기 내부 스모크 테스트:** **ACI 3-컨테이너 그룹**은 단일 YAML로 빠르게 띄우고 정리하는
  용도에 적합합니다. 내장 HTTPS와 Easy Auth가 없으므로 공용 인터넷의 브라우저 대상으로 직접
  노출하지 않는 것이 좋습니다.

## 동일 리전 배포 프로필 선택 (2x2 매트릭스)

리전 간 데이터베이스 왕복 지연(동일 리전 `2-4 ms` 대비 원격 리전 `140 ms` 이상)을 없애기 위해
FDAI의 간소화 Azure 설치 스크립트는 컴퓨팅과 PostgreSQL을 항상 **동일 Azure 리전**에 배치하며,
런타임 플랫폼과 PostgreSQL 호스팅 방식을 각각 선택할 수 있습니다.

| 런타임 (`--runtime`) | 데이터베이스 (`--database`) | PostgreSQL 구성 방식 | 적합한 상황 |
|----------------------|-----------------------------|----------------------|-------------|
| `aca` (동일 리전) | `managed` (`postgres-flex`, 기본값) | Azure Database for PostgreSQL Flexible Server (PG 16, SSL, 자동 백업 및 PITR) | 대상 리전에서 Managed PostgreSQL SKU를 사용할 수 있는 프로덕션 ACA 배포 |
| `aca` (동일 리전) | `self-hosted` (`postgres-aca`) | 내부 TCP Container App (`ca-fdai-postgres:5432`, `pgvector/pgvector:pg16`, 기본으로 VNet + Private Endpoint + Azure Files NFSv4.1 영구 마운트 자동 구성; 임시 테스트만 `--ephemeral-db` 사용) | 구독에서 `Microsoft.DBforPostgreSQL` SKU가 제한된 리전 또는 `publicNetworkAccess: Disabled` 및 `allowSharedKeyAccess: false` 정책을 강제하는 엔터프라이즈 구독 |
| `aks` (동일 리전) | `managed` (`postgres-flex`, 기본값) | Azure Database for PostgreSQL Flexible Server (PG 16, SSL) + AKS Workload Identity 배포 | Kubernetes 운영 표준을 유지하면서 DB 관리는 관리형 서비스에 위임하려는 프로덕션 팀 |
| `aks` (동일 리전) | `self-hosted` (`postgres-aks`) | 클러스터 내부 Kubernetes `StatefulSet` ([`deploy_rs/k8s-postgres-statefulset.yaml`](../../deploy_rs/k8s-postgres-statefulset.yaml), `pgvector/pgvector:pg16`, 32 GiB `managed-csi-premium` PVC, `ClusterIP` `fdai-postgres:5432`) | Managed PostgreSQL SKU 제약이 있는 리전을 포함해 어느 Azure 리전에서나 영구 Managed Disk와 `2 ms` 미만 클러스터 내부 DB 지연이 필요한 경우 |

## `deploy-console-azure.sh` 빠른 배포

저장소에는 `az login`만으로 새로운 Azure 구독에서 바로 실행할 수 있는 고객 중립 단일 명령
배포 스크립트 [`scripts/deployment/azure/deploy-console-azure.sh`](../../scripts/deployment/azure/deploy-console-azure.sh)가
포함되어 있습니다. 기존 [`scripts/deployment/azure/deploy-console-aca.sh`](../../scripts/deployment/azure/deploy-console-aca.sh)는
`--runtime aca`로 위임하는 하위 호환 래퍼로 유지됩니다.

### 사전 요구 사항

스크립트를 실행하기 전에 다음 항목을 확인하세요.

- 대상 구독에 로그인된 Azure CLI 세션(`az login`).
- 아래 세 가지 권한 영역(단일 전체 관리자 계정이 모두 보유하거나, 1회성 CLI 핸드오프로 계정을 분리해 수행 가능):
  - **리소스 프로비저닝 (Azure `Contributor` 또는 `Owner`):** 대상 구독에서 리소스 그룹, Azure Container Registry(ACR), User-Assigned Managed Identity(UAMI), 선택한 런타임(ACA는 `Microsoft.App`, AKS는 `Microsoft.ContainerService` 및 로컬 `kubectl`), 데이터베이스(`managed` 선택 시 `Microsoft.DBforPostgreSQL`) 생성 권한.
  - **UAMI RBAC 역할 할당 (Azure `Owner` 또는 `User Access Administrator`):** `Microsoft.Authorization/roleAssignments/write`(`az role assignment create`) 권한으로 UAMI에 `AcrPull`, 각자 사용하는 Key Vault 비밀의 읽기 권한, 관측용 읽기 역할을 부여할 권한. 이후에 만드는 구독까지 모두 관측하려면 관리 그룹에서 이 권한이 필요합니다.
  - **Entra ID 앱 등록 (사람 계정의 Entra `Application Developer`, `Cloud Application Administrator`, `Application Administrator` 또는 `Global Administrator`):** Microsoft Entra ID에서 앱 등록을 생성하고 운영자 계정에 `Owner` 앱 역할을 할당할 권한. 관리 ID에는 Entra 역할이 필요 없습니다. 이 권한이 없으면 나머지를 모두 설치하고 Entra 관리자가 실행할 명령을 출력합니다.
- 선택 사항: `console.example.com` 같은 사용자 지정 도메인을 연결할 경우 해당 Azure DNS 영역.

> **분리 권한 주의:** Entra ID 디렉터리 역할에는 Azure 구독 RBAC 쓰기 권한(`Microsoft.Authorization/roleAssignments/write`)이 포함되지 않습니다. 구독 `Contributor` 계정으로 배포해 출력된 `az role assignment create` 핸드오프 명령은 Entra 전용 계정이 아니라 반드시 Azure 구독 **`Owner`** 또는 **`User Access Administrator`** 계정으로 실행해야 합니다.

### 배포 스크립트 실행

실제 Azure 리소스를 변경하기 전에 `--dry-run` 옵션으로 선택한 조합의 계획을 먼저 확인할 수
있습니다.

```bash
az login
az account show --query '{subscription:id,name:name}' --output table

# 1. ACA 동일 리전 + Managed PostgreSQL Flexible Server (기본값)
scripts/deployment/azure/deploy-console-azure.sh \
  --runtime aca --database managed \
  --resource-group <resource-group> --region <azure-region>

# 2. ACA 동일 리전 + 설치형 PostgreSQL (내부 TCP 컨테이너)
scripts/deployment/azure/deploy-console-azure.sh \
  --runtime aca --database self-hosted \
  --resource-group <resource-group> --region <azure-region>

# 3. AKS 동일 리전 + Managed PostgreSQL Flexible Server
scripts/deployment/azure/deploy-console-azure.sh \
  --runtime aks --database managed \
  --resource-group <resource-group> --region <azure-region>

# 4. AKS 동일 리전 + 설치형 PostgreSQL StatefulSet (Managed Disk PVC)
scripts/deployment/azure/deploy-console-azure.sh \
  --runtime aks --database self-hosted \
  --resource-group <resource-group> --region <azure-region>
```

ACA Managed TLS와 함께 사용자 지정 도메인을 연결하려면 DNS 옵션을 추가하세요.

```bash
scripts/deployment/azure/deploy-console-azure.sh \
  --runtime aca --database managed \
  --resource-group <resource-group> --region <azure-region> \
  --custom-domain console.example.com \
  --dns-rg <dns-resource-group> \
  --dns-zone example.com
```

`--region`을 생략하면 데이터베이스 모드에 따라 다음과 같이 동작합니다.

- `--database managed`인 경우 구독의 `Microsoft.DBforPostgreSQL` 리전별 가용 SKU를 조회해
  사용 가능한 첫 리전을 자동 선택하므로, PostgreSQL Flexible Server와 컴퓨팅이 항상 같은
  리전에 배치됩니다.
- `--database self-hosted`인 경우 `Microsoft.DBforPostgreSQL` SKU 제약이 없으므로 ACA 또는
  AKS를 지원하는 원하는 리전에 바로 배포할 수 있습니다.

서로 의존하지 않는 작업은 동시에 실행합니다. 프라이빗 엔드포인트, 스토리지, Container Apps 환경이
그런 예입니다. 이 가운데 한 단계가 실패하면 스크립트가 그 단계를 순서대로 한 번 더 실행하므로 오류와
관리자용 명령이 이전과 똑같이 표시됩니다. 로그를 한 단계씩 읽고 싶을 때처럼 모두 순서대로 실행하려면
명령 앞에 `FDAI_PARALLEL_STEPS=0`을 설정하세요.

### 스크립트가 자동으로 처리하는 작업

1. 컴퓨팅과 PostgreSQL이 같은 리전에 배치되도록 대상 리전을 선택하고 리소스 그룹과 ACR을
   생성합니다(`--acr-name`으로 기존 ACR 재사용 가능).
2. 역할이 분리된 2개의 Managed Identity를 생성합니다. 콘솔/Operator 신원에는 `AcrPull`(키 없는
   채팅 시 Azure OpenAI 리소스의 `Cognitive Services OpenAI User` 추가)을, Core 관측 신원에는
   `AcrPull`과 읽기 전용 역할을 부여합니다. 자세한 내용은 [모든 구독 관측](#모든-구독-관측)을
   참고하세요.
3. 선택한 방식에 따라 동일 리전에 PostgreSQL을 구성하고 저장소의 모든 SQL 마이그레이션을
   적용합니다(`--database managed`는 SSL 필수 Azure PostgreSQL Flexible Server 또는 `--pg-server`
   재사용, `--runtime aca --database self-hosted`는 ACA 내부 TCP 컨테이너, `--runtime aks
   --database self-hosted`는 [`deploy_rs/k8s-postgres-statefulset.yaml`](../../deploy_rs/k8s-postgres-statefulset.yaml)
   기반 AKS `StatefulSet`). 자체 호스팅 데이터베이스는 전용 인증서를 사용하고, FDAI는
   `sslmode=verify-full`로 연결합니다. 인증서는 약 10년간 유효하며, 남은 기간이 90일 미만일 때
   스크립트를 다시 실행하면 교체됩니다. 0.5.18보다 오래된 FDAI 이미지는 이 인증서를 검증할 수
   없습니다.
   스크립트는 마지막 단계에서 자체 호스팅 데이터베이스가 TLS 없는 연결을 거부하게 하고, 실제로
   거부하는지 시험합니다. 아직 TLS 없이 연결하는 클라이언트가 있으면 `WARNING`에 그 이름을 표시하고
   데이터베이스 설정을 바꾸지 않습니다. 그 클라이언트를 업데이트한 뒤 스크립트를 다시 실행하세요. 이
   단계에서는 데이터베이스를 다시 시작하지 않습니다.
4. 테넌트에 연결된 Entra ID v2 앱 등록(`Owner`, `Approver`, `Contributor`, `Reader` 역할)을
   생성하고, 실행 계정에 `Owner` 역할을 할당하며, 32바이트 이상의 `FDAI_EASY_AUTH_ASSERTION_KEY`
   시크릿을 생성합니다. 애플리케이션 비밀은 Azure Key Vault에 저장합니다. 자세한 내용은
   [Key Vault에 저장하는 애플리케이션 비밀](#key-vault에-저장하는-애플리케이션-비밀)을 참고하세요.
5. [`deploy_rs/Dockerfile.distroless`](../../deploy_rs/Dockerfile.distroless)로 distroless
   이미지를 빌드하고(기존 태그 재사용 시 `--skip-build` 사용) `fdai-core-control-plane`,
   `fdai-operator-service`, `fdai-console-v1`를 ACA(Easy Auth v2 포함) 또는 AKS(Azure Workload
   Identity 연합 자격 증명 포함)에 배포합니다.
6. `--release-hub-url`을 지정하면 어느 구독에서 어떤 버전을 실행하는지 해당 Release Hub에 알립니다. 자세한
   내용은 [Release Hub에 설치 알리기](#release-hub에-설치-알리기)를 참고하세요.

### Release Hub에 설치 알리기

Release Hub에서 설치하거나 업데이트하면 마지막에 보고를 한 번 보냅니다. Release Hub 운영자는 이 보고로 어느
환경이 어떤 버전을 실행하는지 확인합니다. 보고에는 구독 ID, 버전, 리전, 설치인지 업데이트인지, 환경을 구분하는
해시가 들어 있습니다. 테넌트, 리소스 그룹 이름, 계정 정보는 들어 있지 않습니다. 이 내용은 Azure를 바꾸기 전에
계획에 표시됩니다.

업데이트할 때는 릴리스 목록을 요청하면서 `H1-0.7.5-0-OK-7K` 같은 짧은 상태 코드도 함께 보냅니다. 미리보기도
같으며, 보낸 코드는 출력에 나옵니다. 코드를 읽지 못하면 `UNREAD`나 `STOPPED`를 보내고 업데이트를 계속합니다.
업데이트가 끝나고 몇 분 뒤에는 새 버전의 코드를 같은 방식으로 보냅니다.

아무것도 보내지 않으려면 `--installation-report off`를 추가하세요. 스크립트는 이 선택을 리소스 그룹 태그
`fdai-installation-report`에 저장하고 이후 업데이트에도 적용합니다. 다시 켜려면 `--installation-report on`을
사용하세요. Release Hub에 연결할 수 없어도 설치는 성공합니다. 자세한 내용은
[설치된 환경 확인](../roadmap/deployment/hub-image-deployment-ko.md#설치된-환경-확인)을 참고하세요.

### Key Vault에 저장하는 애플리케이션 비밀

설치마다 전용 Azure Key Vault를 만듭니다. 데이터베이스 연결 문자열, 서비스 토큰, Entra ID 클라이언트
비밀, 자체 호스팅 PostgreSQL 비밀번호, 설치 자격 증명을 여기에 저장하고 앱에는 참조만 둡니다.

- **Container Apps:** 앱마다 자신의 관리 ID로 Key Vault 참조를 통해 비밀을 읽습니다.
- **AKS:** Secrets Store CSI Driver용 Azure Key Vault 공급자가 Workload Identity로 비밀을
  마운트합니다. 앱마다 `fdai-kv-<앱>` 이름의 Kubernetes Secret도 하나씩 채웁니다.
- **최소 권한:** 각 관리 ID에는 볼트 전체가 아니라 필요한 비밀 하나하나에만 `Key Vault Secrets User`
  역할을 부여합니다. 역할을 부여할 수 없는 계정이면 스크립트가 멈추고 관리자가 실행할 명령을
  출력합니다. 명령을 실행한 뒤 스크립트를 다시 실행하세요.
- **설정 화면에서 입력한 비밀값:** 별도 비밀 `fdai-settings-secrets` 하나에 모아 저장합니다. 콘솔과 운영
  API에는 이 비밀 하나에만 `Key Vault Secrets Officer` 역할을 부여하므로, 다른 비밀은 바꿀 수 없습니다.
  스크립트를 다시 실행해도 운영자가 저장한 값은 바뀌지 않습니다.
- **사설 모드:** 볼트의 공개 접근을 끄고 앱은 Private Endpoint로 접속합니다. `--private-dns-mode
  existing`을 사용하면 중앙 DNS 리소스 그룹에 `privatelink.vaultcore.azure.net` 영역도 있어야 합니다.

| 플래그 | 효과 |
|--------|------|
| `--key-vault-name <이름>` | 볼트 이름 지정(3-24자, Azure 전체에서 고유) |
| `--pe-kv-name`, `--pe-kv-psc-name`, `--dns-link-kv-name` | Private Endpoint, 연결, DNS 링크의 이름 지정 |
| `--key-vault-purge-protection` | 제거 보호 사용. 한 번 켠 볼트에서는 다시 끌 수 없음 |

**같은 이름으로 재설치:** Azure는 삭제된 볼트를 7일 동안 보관합니다. 리소스 그룹, 리전, 볼트 이름이
같으면 스크립트가 그 볼트를 복구해 그대로 사용합니다. 삭제된 볼트가 다른 리소스 그룹이나 리전에
있었다면 스크립트가 멈추고 `az keyvault purge` 명령을 출력합니다. 드라이런에서도 아무것도 바꾸기 전에 알려 줍니다. 영구 삭제하면 비밀을 되살릴 수 없으므로
스크립트가 직접 실행하지는 않습니다.

제거 보호를 켜면 7일이 지날 때까지 같은 이름을 쓸 수 없으므로 기본값은 꺼짐입니다. 그래서 FDAI 규칙
`secret-store.purge-protection.enabled`가 이 볼트를 보고합니다. 다시 만들 계획이 없는 설치이거나 Azure
Policy에서 요구하면 제거 보호를 켜세요.

**Key Vault 없이 설치한 환경**은 그대로 동작하며 업데이트해도 바뀌지 않습니다. 비밀을 옮기려면 같은
옵션으로 `deploy-console-azure.sh`를 다시 실행하세요. 앱이 볼트의 값으로 실행된 것을 확인한 뒤에만 기존
Kubernetes Secret을 삭제합니다.

### 설정 화면에서 환경변수 변경

`Owner` 역할이 있는 운영자는 다시 배포하지 않고 **설정** > **실행 환경 · 수집기**에서 서비스 환경변수를
대부분 바꿀 수 있습니다. 목록에는 변수마다 지금 어느 값을 쓰는지가 나옵니다.

- **우선순위:** 콘솔에 저장한 값이 배포값보다 먼저 쓰입니다. **저장값 지우기**를 누르면 배포값으로
  돌아갑니다.
- **적용 시점:** 30초 안에 적용되는지, 서비스를 다시 시작해야 적용되는지 항목마다 표시됩니다.
- **비밀값:** 입력할 수는 있지만 다시 보여 주지 않습니다. 데이터베이스가 아니라 Key Vault에 저장합니다.
- **변수 고정:** 배포 설정의 `FDAI_SETTINGS_LOCKED`에 변수 이름을 쉼표로 구분해 넣으면, 콘솔에서 보이기만
  하고 바꿀 수 없습니다.
- **로컬 실행:** 저장값으로 외부 전송이나 AI 호출을 새로 켤 수 없습니다. 끄는 것은 됩니다.

데이터베이스 주소나 로그인 설정처럼 배포 자체에 속한 값은 이 화면에서 조회만 됩니다. 설치 스크립트가
`FDAI_SETTINGS_KEY_VAULT_URI`와 `FDAI_SETTINGS_SECRET_DIR`를 설정합니다. 두 값이 없으면 콘솔은 비밀값을
저장하지 않습니다. 이전에 설치한 환경에 추가하려면 같은 옵션으로 `deploy-console-azure.sh`를 다시
실행하세요.

한 컴퓨터에서는 리소스 그룹마다 설치나 업데이트를 하나만 실행할 수 있습니다. 두 번째 실행은 아무것도 바꾸기 전에 멈추고, 이미
실행 중인 프로세스를 알려 줍니다. 다른 컴퓨터에서 실행한 작업은 막지 못하므로, 다른 곳에서 스크립트가 실행되는 동안 Hub에서
업데이트를 시작하지 마세요.

### 모든 구독 관측

스크립트는 기본적으로 Core가 설치된 구독뿐 아니라 모든 구독을 읽을 수 있게 구성합니다. 이 설정은
FDAI가 읽을 수 있는 최대 범위입니다. 실제로 관제할 대상은 설치 후 **설정** > **관제 범위**의
**Azure 범위** 카드에서 고릅니다.

- **관리 그룹 우선:** Core에 테넌트 루트 관리 그룹의 읽기 전용 역할을 부여하므로, 이후에 만드는
  구독도 다시 배포하지 않고 관측합니다. 범위를 제한하려면 `--observe-management-group <id>`를
  지정하세요.
- **권한이 없으면 구독별 부여:** 관리 그룹에 역할을 부여할 수 없는 계정이면, 부여할 수 있는
  구독마다 역할을 부여합니다. 이 경우 새 구독은 스크립트나 업데이트를 다시 실행해야 포함됩니다.
- **권한이 부족해도 배포는 계속:** 관리자가 실행할 명령을 출력합니다. 실행하기 전까지
  **설정** > **Azure 범위**에서 해당 구독이 **권한 필요**로 표시됩니다.
- **읽기 전용 신원:** `Reader` 역할만 가진 사용자 할당 신원을 구독 수만큼 최대 20개
  (`id-fdai-arg-reader-00`부터 `-19`까지) 만듭니다. Azure Resource Graph는 신원별로 조회 횟수를
  제한하므로, Core가 변경 감지를 여러 신원에 나누어 처리합니다.

**읽기 전용 신원을 Entra 그룹 하나로 묶기 (선택).** 기본값에서는 읽기 전용 신원마다 `Reader` 역할을 따로
할당합니다. 설치 마법사에서 그룹을 고르거나 `--reader-group create` 또는
`--reader-group <보안 그룹의 개체 ID>`를 지정하면, 범위마다 그룹에 한 번만 할당합니다.

- 이 그룹에는 읽기 전용 신원만 넣습니다. FDAI는 이 그룹에 `Reader`만 부여합니다. 리소스를 바꿀 수 있는
  신원을 넣거나, 이미 다른 역할이 있는 그룹을 쓰지 마세요.
- 그룹을 만들거나 구성원을 추가하려면 Entra 권한이 필요합니다. 그룹을 만들 수 없으면 신원마다 따로
  할당합니다. 구성원만 추가할 수 없으면 그룹 소유자가 실행할 명령을 출력합니다.
- Azure가 새 구성원을 적용하기까지 몇 시간이 걸릴 수 있습니다. 그동안 Core는 자기 신원으로 Azure를 읽으며,
  읽기 전용 신원의 빠른 변경 감지만 동작하지 않습니다.
- 이미 설치한 환경을 그룹으로 바꿔도 개별 할당은 그대로 둡니다. Core가 그룹 권한으로 읽는 것을 확인한 뒤
  관리자가 삭제할 수 있습니다. 선택은 FDAI 리소스 그룹의 `fdai_reader_group` 태그에 저장되며 업데이트해도
  유지됩니다.

쓰기 역할은 부여하지 않습니다. 설치된 구독만 관측하려면 `--observe-scope subscription`을, 해당
리소스 그룹만 관측하려면 `--observe-scope rg`를 지정하세요. 여기에 `--observe-rgs <이름>,<이름>`을
추가하면 같은 구독의 다른 리소스 그룹을 관측합니다. 이때 **설정** > **Azure 범위**는 구독 전체가 아니라
그 리소스 그룹만 선택된 상태로 시작합니다.

여러 구독이나 여러 구독의 리소스 그룹을 고르려면 설치 마법사의 **읽기 권한을 부여할 범위**에서
**구독과 리소스 그룹을 목록에서 선택**을 고르세요. 스크립트에서는
`--observe-scope selected --observe-targets <구독>,<구독>/<리소스 그룹>`을 지정합니다. 최대 100개까지
고를 수 있습니다.

- 선택한 구독과 리소스 그룹에만 Core의 읽기 역할을 부여하고 읽기 전용 신원은 만들지 않습니다.
  **설정** > **Azure 범위**도 선택한 항목으로 시작합니다.
- 역할을 부여할 수 없는 항목이 있어도 설치는 계속되고 관리자가 실행할 명령을 출력합니다.
- 업데이트는 이 범위를 넓히지 않습니다.

Azure Container Apps에 FDAI가 이미 설치되어 있으면 마법사와 스크립트는 그 설치의 범위를 기본값으로
사용하므로, 다시 설치해도 범위가 저절로 넓어지지 않습니다. AKS 설치에서는 기존 범위를 읽지 않으니 같은 범위를
다시 지정하세요. 범위를 좁혀도 이미 부여된 역할은 그대로 남습니다. 필요 없는 역할은 관리자가 제거해야 합니다.

**설정** > **Azure 범위**의 **모든 구독을 자동으로 관제** 옵션은 선택하지 않은 구독까지 포함할지
정합니다. 직접 저장한 범위는 이 옵션을 켜기 전까지 그대로 유지됩니다.

### Microsoft 365 메일 발송 준비

FDAI가 메일을 보내는 방법은 두 가지이며, 설치한 뒤 **설정** > **외부 연동**에서 하나를 고릅니다. 설치
스크립트가 둘 다 준비하지만, 설정을 마치기 전에는 아무 메일도 보내지 않습니다.

**발신 계정으로 로그인**은 간단한 방법입니다. 설치 스크립트가 리소스 그룹에 `logic-fdai-mail`이라는 이름의
Outlook 연결과 Logic App을 만듭니다. 그다음 Owner가 메일 카드에서 발신 계정으로 한 번 로그인합니다. Logic
App은 메일 건수에 따라 요금이 청구되며 Console과 Core만 호출할 수 있습니다. 아웃바운드 트래픽을 제한한다면
`*.logic.azure.com`을 허용하세요. 만들지 않으려면 설치 스크립트에 `--no-mail-logic-app`을, 업데이트
스크립트에 `--skip-mail-logic-app`을 지정하세요. 연결에 역할을 할당하려면 리소스 그룹의 Owner 역할이
필요합니다. 이 역할이 없어도 설치는 계속되며, 나중에 Owner가 업데이트를 실행하면 준비가 끝납니다.

**Microsoft Graph 앱**은 사람의 로그인에 의존하지 않지만 Microsoft 365 관리자의 승인이 필요합니다. 설치
스크립트는 `fdai-mail-<리소스 그룹>`이라는 Microsoft Entra 앱 등록을 하나 만듭니다. FDAI는
Microsoft 365가 Azure와 다른 테넌트에 있을 때 이 앱으로 메일을 보냅니다. Microsoft 365 관리자가
**설정** > **외부 연동**에서 승인하기 전까지 이 앱에는 권한도 시크릿도 없습니다. 이전에 설치한 환경에는
업데이트가 둘 다 추가하며, 계획의 `M365 Mail App`과 `Mail Logic App` 항목에 표시합니다. Container Apps에서는 승인 결과가
돌아올 수 있도록 `/setup/mail-approval` 주소 하나만 로그인 없이 열립니다. 이 주소는 데이터를 표시하지
않으며, 나머지 화면에는 모두 로그인이 필요합니다.

앱을 등록할 권한이 없는 계정이면 설치는 계속 진행되고 메일 카드가 명령을 보여 줍니다. 앱을 만들지
않으려면 설치 스크립트에 `--no-m365-mail-app`을, 업데이트 스크립트에 `--skip-m365-mail-app`을
지정하세요. 설치를 삭제해도 앱은 테넌트에 남으므로, 더 이상 필요하지 않으면 Microsoft Entra에서
삭제하세요. 자세한 내용은
[보고서와 알림 이메일](../roadmap/interfaces/channels-and-notifications-ko.md#72-보고서와-알림-이메일은-microsoft-365로-발송합니다)을
참고하세요.

### 조직명과 프로필 사진 표시

계정 메뉴는 Container Apps와 AKS 모두에서 추가 설정 없이 로그인한 사용자의 이름, 역할, 조직명, 테넌트
ID를 표시합니다. `deploy-console-azure.sh`의 다음 플래그로 표시 내용을 바꿀 수 있습니다.

| 플래그 | 효과 | 권한 |
|--------|------|------|
| `--org-display-name <이름>` | 조직명을 직접 지정 | 없음 |
| `--no-account-org-name` | 조직명을 숨기고 테넌트 ID만 표시 | 없음 |
| `--account-photo` | 이니셜 대신 사용자의 Microsoft 프로필 사진 표시 | Console 관리 ID의 Microsoft Graph 애플리케이션 권한 `ProfilePhoto.Read.All` |

설치 스크립트는 현재 Azure 로그인으로 조직명을 읽어 Console 설정에 저장합니다. 관리 ID는 Azure에서
이름을 받지 못할 수 있습니다. 이름을 받지 못했다는 안내가 나오면 `--org-display-name`을 지정해 다시
실행하세요. 이전에 설치한 Console에 조직명을 추가하려면 설치 스크립트를 다시 실행하세요. 업데이트만으로는
추가되지 않습니다.

Graph 권한을 부여할 수 없으면 설치는 계속 진행되고 관리자용 명령이 출력됩니다. 권한을 받을 때까지 메뉴는
이니셜을 표시합니다. 새 권한이 적용되기까지 최대 24시간이 걸릴 수 있습니다. 설치 스크립트를 다시 실행할
때마다 `--account-photo`나 `--no-account-org-name`을 함께 지정하세요. 업데이트는 현재 설정을 유지합니다.
자세한 내용은 [Console 계정 메뉴](../roadmap/interfaces/console-account-menu-ko.md)를 참고하세요.

### 비공개 AKS 클러스터에서 데이터 받기

비공개 AKS 클러스터의 관측기는 클러스터의 리소스 목록을 FDAI로 보낼 수 있습니다. 관측기가 Console 주소로
FDAI에 접속하게 하려면 다음 순서로 설정하세요.

1. `deploy-console-azure.sh`를 `--observer-relay on` 옵션으로 다시 실행하세요. 이후 실행에서도 선택이
   유지되며, 닫으려면 `--observer-relay off`를 지정하세요. Container Apps에서는 정해진 네 경로가 로그인 없이
   열리며, Core는 올바른 관측기 서명이 있는 요청만 받습니다. AKS에서는 설치 프로그램이 Console 앞의 HTTPS
   게이트웨이 주소를 알 수 없으므로 `--custom-domain`에 그 호스트 이름도 지정하세요.
2. Console에서 **설정** > **배포 · 초기 설정**을 열고 클러스터 카드를 찾으세요.
3. **관측기 등록 · 서명 키**를 펼치고 관측기 ID를 확인한 뒤 **관측기 등록**을 선택하세요.
4. 서명 키를 복사하세요. Console은 키를 한 번만 표시합니다.
5. `kubectl`로 클러스터에 접속할 수 있는 곳에서 카드의 두 명령을 실행하세요.

첫 데이터가 도착하면 카드에 **마지막 수신** 시각이 표시됩니다. 보통 1분 안에 도착합니다. 키를 잃어버렸거나
유출되었으면 **새 키 발급**을 선택하고 명령을 다시 실행하세요. 관측기를 중지하려면 **등록 해제**를 선택하세요.

카드의 배포 계획은 설치된 Core 이미지를 사용하며, 이 이미지에 관측기도 들어 있습니다. 클러스터의 kubelet
ID에는 설치 환경의 레지스트리에 대한 `AcrPull` 역할이 필요하고, 클러스터 노드가 그 레지스트리에 접속할 수
있어야 합니다.

AKS에서 중계를 쓰지 않으려면 Core 앞에 직접 마련한 HTTPS 게이트웨이를 두세요. 배포 계획의 매니페스트에서
`--gateway-origin` 인수와 네트워크 정책에 있는 Console 주소를 게이트웨이 주소로 바꾸세요. 게이트웨이 Pod를
허용하기 전까지 Core는 Operator와 Console의 접속만 받습니다. 다음 정책을 참고하세요.

```yaml
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: observer-gateway-to-core
  namespace: fdai
spec:
  podSelector:
    matchLabels:
      app: fdai-core-control-plane
  policyTypes: [Ingress]
  ingress:
    - from:
        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: <gateway-namespace>
          podSelector:
            matchLabels:
              app: <gateway-app>
      ports:
        - protocol: TCP
          port: 8014
```

게이트웨이는 `/v1/connector/` 아래 경로만 전달하도록 설정하세요. 게이트웨이 인증서를 사설 CA가 서명했다면
CA 인증서를 관측기 Secret에 `FDAI_GATEWAY_CA_PEM`으로 추가하세요.

이전 릴리스로 설치한 환경에서는 `deploy-console-azure.sh`를 한 번 더 실행해야 합니다. 업데이트만으로는 서명
키가 만들어지지 않습니다. 자세한 내용은
[Core로 서명 전송](../roadmap/architecture/aks-outbound-connector-ko.md#core로-서명-전송)을 참고하세요.

## 대안: App Service Linux B1 Sidecar

고정 비용(컴퓨팅 기준 월 약 13 USD)과 내장 Easy Auth TokenStore가 필요한 경우, Azure App
Service `sitecontainers` API를 사용해 단일 Linux B1 App Service에 3개 distroless 컨테이너를
함께 배포할 수 있습니다.

1. Azure PostgreSQL Flexible Server와 같은 리전에 Linux `B1` App Service Plan과 Web App을
   생성하고, User-Assigned Managed Identity(`AcrPull` 및 `Cognitive Services OpenAI User`)를
   연결한 뒤 `alwaysOn: true`를 활성화합니다.
2. Web App의 App Settings에 공통 환경 변수(`FDAI_DATABASE_URL`,
   `FDAI_OPERATOR_URL=http://127.0.0.1:8010`, `FDAI_CORE_URL=http://127.0.0.1:8014`,
   `FDAI_CONSOLE_V1_TRUST_EASY_AUTH=1`, `FDAI_EASY_AUTH_ASSERTION_KEY`, Entra 테넌트/대상
   설정, 키 없는 Azure OpenAI 엔드포인트 및 배포 이름)를 한 번만 구성합니다. 모든 Sidecar
   컨테이너가 이 설정을 상속합니다.
3. ARM `sitecontainers` 엔드포인트로 3개 컨테이너를 등록합니다.
   - `main` (`isMain: true`, `targetPort: 5290`, `fdai-console-v1`)
   - `operator` (`isMain: false`, `targetPort: 8010`, `fdai-operator-service`)
   - `core` (`isMain: false`, `targetPort: 8014`, `fdai-core-control-plane`)
4. Microsoft Entra ID로 App Service 인증(`authsettingsV2`)을 활성화하고
   `login.tokenStore.enabled: true`를 설정한 뒤(App Service는 자체 로컬 파일시스템 TokenStore를
   사용하므로 공용 Storage Account가 필요하지 않음), Entra ID 앱 등록에
   `https://<your-hostname>/.auth/login/aad/callback` 리디렉션 URI를 추가합니다. Console에서 로그를
   켜려면 `https://<your-hostname>/setup/logs`도 단일 페이지 애플리케이션 리디렉션 URI로
   등록합니다. 배포 스크립트는 둘 다 등록합니다.

## FDAI 관리 ID의 권한

설치하는 사람이 권한을 모두 줄 수 없어도 설치는 끝까지 진행됩니다. 부족한 권한은 콘솔의
**설정 > 사용자 · 권한 > 배포 계정**에 표시되고, 소유자에게는 알림도 뜹니다. 항목마다 무엇이 동작하지
않는지, 어느 범위에 어떤 역할이 없는지, 누가 줄 수 있는지 알려 줍니다.

- **권한 주기와 회수:** 콘솔의 소유자가 별도 창에서 Azure에 로그인하고, 바뀔 내용을 확인한 뒤 적용합니다.
  Azure는 로그인한 사람의 권한으로 판단합니다. 해당 범위의 소유자, 사용자 액세스 관리자 또는 역할 기반
  액세스 제어 관리자여야 합니다. 콘솔의 관리 ID에는 권한을 바꿀 수 있는 역할이 없습니다.
- **제한:** 콘솔은 설치 프로그램이 쓰는 역할만 줄 수 있습니다. 소유자, 기여자, 그리고 권한을 줄 수 있는
  역할은 주지 않습니다. 회수는 FDAI 설계에 있는 관리 ID의 권한만 할 수 있고, 계정과 역할과 범위가
  Azure와 같은지 먼저 확인합니다.
- **예전에 설치한 환경:** 설치 프로그램이 남긴 목록이 없으면 FDAI 설계와 비교해 부족한 권한을 찾습니다.
  수집한 기록에서 정확한 범위를 알 수 있을 때만 버튼으로 줄 수 있고, 그렇지 않으면 업데이트를 다시
  실행하도록 안내합니다. Key Vault 역할은 앱이 실제로 읽는 비밀값에 없을 때만 부족하다고 봅니다. Key
  Vault가 없는 설치에는 필요하지 않습니다.
- **AKS의 비밀값:** AKS에서는 앱이 어떤 비밀값을 읽는지 Azure가 알려 주지 않습니다. 그래서 설치와 업데이트가
  관리 ID마다 읽는 비밀값의 이름만 콘솔에 전달하고, 값은 전달하지 않습니다. 예전에 AKS에 설치한 환경은 다음
  업데이트 전까지 역할이 있는지만 비교합니다.
- **업데이트 에이전트:** 예전에 설치한 에이전트는 아직 FDAI 리소스 그룹의 기여자입니다. 콘솔은 좁은 권한
  4개를 먼저 주도록 안내하고, 4개가 모두 있을 때만 기여자를 회수할 수 있게 합니다.
- **로그인 창을 쓸 수 없을 때:** 항목마다 다른 관리자에게 보낼 명령이 있습니다. 콘솔은 Entra 그룹을 바꾸지
  못하므로 읽기 그룹의 구성원 추가는 항상 명령으로 안내합니다.
- **기록:** 누가 어떤 권한을 바꿨는지 감사 기록에 남습니다. 시작 기록을 남기지 못하면 Azure를 바꾸지
  않습니다.

화면의 표는 마지막으로 수집한 결과이므로, 바꾼 내용은 다음 수집 뒤에 반영됩니다.

## 아키텍처 및 운영 검증에서 얻은 핵심 사항

### PostgreSQL 동일 리전 배치와 커넥션 풀링

리전 간에 풀링 없이 TLS PostgreSQL 연결을 매번 맺으면 쿼리마다 TCP와 TLS 핸드셰이크가
반복되어 1,300 ms 이상의 지연이 발생합니다. Pure-Rust PostgreSQL 어댑터
(`crates/adapters/fdai-adapter-postgres`)는 DSN별 유휴 커넥션 풀(최대 12개 유휴 연결,
60초 TTL, 끊긴 소켓 1회 자동 재연결)을 유지합니다. 커넥션 풀 적용만으로 원격 리전 지연이
약 10분의 1(약 145 ms)로 줄어들고, 컴퓨팅과 PostgreSQL을 같은 리전에 두면 단일 쿼리 지연이
`2-4 ms`까지 낮아집니다.

### 엄격한 Storage Account 정책 환경의 Easy Auth v2 대응

엔터프라이즈 Azure Policy는 새 Storage Account에 `publicNetworkAccess=Disabled`와
`allowSharedKeyAccess=false`를 강제하는 경우가 많습니다. ACA에서는 이 정책 때문에 Easy Auth
v2용 외부 Blob TokenStore를 연결하지 못할 수 있으며, TokenStore가 비활성화되면 ACA가
`x-ms-token-aad-access-token` 없이 `x-ms-client-principal`(`auth_typ:
"AuthenticationTypes.Federation"`)과 `x-ms-client-principal-idp: aad`만 전달합니다.

FDAI는 기본 차단 보안 모델을 유지하면서 브라우저 로그인을 지원하도록 다음 구조를 제공합니다.

- `fdai-console-v1`는 명시적으로 활성화한 경우(`FDAI_CONSOLE_V1_TRUST_EASY_AUTH=1`)에만
  검증된 Entra 주체 헤더를 해석해, 32바이트 이상의 `FDAI_EASY_AUTH_ASSERTION_KEY`로 서명된
  60초 유효 기간의 HMAC-SHA256 내부 어설션 JWT를 발급합니다.
- `fdai-operator-service`는 표준 Entra ID RS256 JWKS 베어러 토큰을 기본 검증하며,
  `FDAI_EASY_AUTH_ASSERTION_KEY`가 설정된 경우에만 내부 HS256 어설션을 추가로 허용합니다.
  기본값에서는 두 옵션이 모두 꺼져 있어 인증되지 않은 요청은 HTTP `401`로 차단됩니다.
- App Service Linux는 외부 Storage Account 정책과 무관하게 내장 로컬 파일시스템 TokenStore가
  동작하므로 `/.auth/me`가 HTTP `200`을 반환하고 토큰 갱신도 기본으로 지원됩니다.

### 모든 Azure 컴퓨팅에서 키 없는 Azure OpenAI 사용

`crates/adapters/fdai-adapter-cloud`는 실행 중인 Azure 컴퓨팅의 신원 엔드포인트를 자동으로
감지합니다.

- **ACA 및 App Service:** `IDENTITY_ENDPOINT`와 `X-IDENTITY-HEADER`를 사용하며,
  User-Assigned Managed Identity가 연결된 경우 `AZURE_CLIENT_ID`를 함께 전달합니다.
- **Azure VM 및 ACI:** `169.254.169.254`의 Azure Instance Metadata Service(IMDS)를 사용합니다.

콘솔, Operator, Core Managed Identity에 Azure OpenAI 리소스의 `Cognitive Services OpenAI User`
역할을 부여하고 `AZURE_OPENAI_ENDPOINT`, `AZURE_OPENAI_DEPLOYMENT_NAME`,
`AZURE_OPENAI_API_VERSION`을 설정하면, API 키를 환경 변수나 시크릿에 저장하지 않고도 스트리밍
채팅을 사용할 수 있습니다.

`deploy-console-azure.sh`가 이 작업을 자동으로 수행합니다. 대상 구독에 채팅 모델이 배포된 Azure OpenAI
계정이 있으면 그 계정을 사용하고, 없으면 계정과 채팅 모델 하나를 만듭니다.

- 모델은 리전에서 제공되고 할당량이 남은 것 중에서 고릅니다. 비용은 사용한 토큰만큼 나옵니다.
- 배포 유형은 Global Standard입니다. 남은 할당량이 없으면 Data Zone Standard, Standard 순서로
  시도합니다. 앞의 두 유형은 설치 리전 밖의 Azure에서 요청을 처리할 수 있습니다. 데이터가 리전 안에 있어야 하면 `--ai-model existing`과 직접 만든 계정을 사용하세요.
- API 키는 꺼져 있습니다. 비공개 네트워크 방식에서는 공용 접근도 끄고 Private Endpoint와
  `privatelink.openai.azure.com` 영역을 만듭니다.
- 새 계정은 FDAI 리소스 그룹에 만들고 태그(`fdai:component=ai-model`)를 붙입니다. 같은 구독의 다른
  설치 환경은 이 계정을 사용하지 않습니다.
- 콘솔 신원에는 이 계정에만 `Cognitive Services OpenAI Contributor` 역할을 부여합니다. 그래서 Owner가
  콘솔 설정에서 다른 모델을 만들 수 있습니다. 전부터 있던 계정에는 이 역할을 부여하지 않습니다.

계정을 만들지 않으려면 `--ai-model existing`을 지정하거나 설치 마법사에서 **기존 모델만 사용**을
선택하세요. 계정 이름은 `--ai-account-name`으로 정할 수 있습니다.

할당량이 없는 경우처럼 모델을 만들거나 연결하지 못해도 설치는 그대로 완료되고, 마지막 `READY` 줄
옆에 원인을 담은 `WARNING`을 출력합니다. Azure OpenAI를 연결하기 전까지 채팅은 고정된 상태 문구만
반환합니다. 원인을 해결한 뒤 스크립트를 다시 실행하거나 업데이트하세요. 모델 없이 설치한 기존
환경에서도 둘 다 모델을 만듭니다. 설치 마법사는 완료 화면에 원인을 표시합니다.

다른 구독의 계정을 쓰려면 스크립트를 실행하기 전에 `AZURE_OPENAI_ENDPOINT`를 설정하세요(필요하면
`AZURE_OPENAI_DEPLOYMENT_NAME`도 설정합니다). 스크립트는 읽을 수 있는 모든 구독에서 해당 계정을
찾아 세 신원의 역할을 확인하고, 없으면 부여합니다. 역할이 없는데 부여할 권한도 없으면 설치를
중단하고 Azure RBAC 관리자가 실행할 명령을 출력합니다.

기존 설치에서 스크립트를 다시 실행하면 `AZURE_OPENAI_ENDPOINT`를 따로 설정하지 않는 한 설치된 앱의
Azure OpenAI 설정을 그대로 유지합니다. 설정이 바뀌었으면 이미지가 이미 최신이어도 앱을 업데이트합니다.
설치된 설정을 읽을 수 없으면 덮어쓰지 않고 중단합니다.

### 카탈로그 자동 적재와 단일 기록자 인벤토리 관측

`fdai-core-control-plane`은 시작 시 카탈로그 적재(`--materialize-catalogs`로 수동 실행도
가능)를 자동으로 수행하여 PostgreSQL에 다음 기준 데이터를 채웁니다.

- 저장소의 전체 운영 규칙(활성 및 수집 카탈로그)과 거버넌스 프레임워크(WARA, MCSB, CAF, WAF).
- [`config/capability-catalog.json`](../../config/capability-catalog.json)의 60종 표준 기능
  카탈로그.
- 16종 워크플로우 정의(`state_kv`와 `workflow_definition` 테이블 동시 적재), 15개 에이전트
  담당 체계, 온톨로지 메타모델 타입.

Core는 시작할 때마다 함께 배포된 카탈로그와 저장된 카탈로그를 비교하고, 다르면 다시 씁니다. 따라서
업데이트하면 기존 데이터베이스도 최신 카탈로그로 갱신됩니다. 시작 로그에는
`CATALOG_BOOTSTRAP_CURRENT`(변경 없음), `CATALOG_BOOTSTRAP_OK`(기록 완료), 또는 실패한 항목이 포함된
`CATALOG_BOOTSTRAP_INCOMPLETE`가 표시됩니다. 실패하면 세 번 다시 시도하고, 그래도 실패하면 다음 시작
때 다시 시도합니다.

비교 테스트 등을 위해 여러 콘솔 환경이 하나의 PostgreSQL 데이터베이스를 공유하는 경우에는
기본 Core 인스턴스 1개에만 `FDAI_AZURE_INVENTORY_OBSERVER_ENABLED=1`을 유지하고, 나머지 보조
Core 인스턴스에는 `FDAI_AZURE_INVENTORY_OBSERVER_ENABLED=0`을 설정해 실시간 Azure 인벤토리
쓰기가 경합하지 않도록 구성하세요.

### AKS, Release Hub, Lifecycle Hub와의 일관성

Kubernetes 배포 매니페스트
([`deploy_rs/k8s-console-v1-deployment.yaml`](../../deploy_rs/k8s-console-v1-deployment.yaml),
[`deploy_rs/k8s-core-deployment.yaml`](../../deploy_rs/k8s-core-deployment.yaml))와 통합
distroless Dockerfile([`deploy_rs/Dockerfile.distroless`](../../deploy_rs/Dockerfile.distroless))은
동일한 환경 변수 계약과 시작 시 카탈로그 자동 적재를 공유합니다. 따라서 AKS, Release Hub,
Lifecycle Hub를 통해 배포해도 동일한 데이터 완전성과 채팅 동작을 유지합니다.

콘솔은 `FDAI_ENTRA_TENANT_ID`와 `FDAI_API_AUDIENCE`에 모두 값이 있을 때만 로그인을 확인합니다. 두
값이 없으면 콘솔에 접근할 수 있는 누구나 데이터를 읽을 수 있습니다. 배포 스크립트와 마법사는 두
값을 모두 설정합니다. 콘솔 매니페스트를 `kubectl`로 직접 적용하는 경우, 두 값을 담은 ConfigMap을
만들기 전에는 파드가 시작되지 않습니다.

```bash
kubectl create configmap fdai-console-sign-in \
  --from-literal=FDAI_ENTRA_TENANT_ID=<tenant-id> \
  --from-literal=FDAI_API_AUDIENCE=api://<app-id>
```

Kubernetes는 두 키가 있는지만 확인하고 값이 있는지는 확인하지 않습니다. 값이 비어 있으면 콘솔이
로그인 확인 없이 시작됩니다.

## `hub.msfdai.com`에서 기존 배포 업데이트

Lifecycle Hub 또는 `deploy-console-azure.sh`로 FDAI 관리 콘솔을 배포한 이후에는 초기 인프라
옵션을 다시 입력하지 않고도 실행 중인 ACA/AKS 워크로드를 `https://hub.msfdai.com`의 최신
게시(미회수) 릴리스로 직접 업데이트할 수 있습니다.

```bash
# 1. 최신 RELEASE 버전 및 이미지 다이제스트 diff 미리 보기 (Azure 변경 없음)
scripts/deployment/azure/update-console-azure.sh \
  --resource-group <resource-group> \
  --dry-run

# 2. 전체 3-서비스 스택(core -> operator -> console-v1) + DB 마이그레이터 적용
scripts/deployment/azure/update-console-azure.sh \
  --resource-group <resource-group> \
  --yes

# 3. 단일 컴포넌트만 업데이트 (예: 콘솔웹만 교체)
scripts/deployment/azure/update-console-azure.sh \
  --resource-group <resource-group> \
  --only console-v1 \
  --yes

# 4. 고객 ACR import 없이 익명 pull로 직접 업데이트
scripts/deployment/azure/update-console-azure.sh \
  --resource-group <resource-group> \
  --direct-pull \
  --yes
```

로컬 저장소 체크아웃 없이 단일 바이너리 `fdai-hub`만 설치된 환경에서도 내장 서브커맨드로
동일하게 실행할 수 있습니다.

```bash
fdai-hub update-console --resource-group <resource-group> --dry-run
fdai-hub update-console --resource-group <resource-group> --yes
```

[`scripts/deployment/azure/update-console-azure.sh`](../../scripts/deployment/azure/update-console-azure.sh)의
주요 안전 동작:

- 리소스 그룹에서 기존 ACA Container Apps 또는 AKS Deployment, 대상 ACR, 현재 이미지를 자동
  역조회하며, 계획에 표시된 복구 항목을 제외하고는 VNet, Entra ID 앱, 시크릿 정의를 건드리지
  않습니다.
- Core가 모든 구독을 관측하도록 부족한 읽기 전용 신원과 역할 할당을 만듭니다([모든 구독
  관측](#모든-구독-관측) 참고). `--dry-run`에서는 `Observer Access` 항목으로 표시됩니다.
  `--observe-scope rg` 또는 `--observe-scope subscription`을 직접 지정해 배포한 설치는 범위를
  넓히지 않습니다. 이 단계를 건너뛰려면 `--skip-observer-access`를 사용하세요.
- Core가 필수 보안 관제 데이터를 주기적으로 수집하는지 계획의 `Monitoring` 항목에 표시하며, 이 설정을
  임의로 바꾸지 않습니다. 켜려면 `--enable-mandatory-monitoring`을 지정하세요.
- AKS 클러스터가 중지되어 있으면 멈추고, 시작에 필요한 `az aks start` 명령을 출력합니다.
- 마지막에 버전을 Release Hub에 알립니다. 이미 최신이어도 알립니다. 끄려면 `--installation-report off`를
  사용하세요. 자세한 내용은 [Release Hub에 설치 알리기](#release-hub에-설치-알리기)를 참고하세요.
- Azure OpenAI가 설정된 앱이 해당 계정에 키 없이 접근할 수 있는 역할을 가졌는지 확인합니다. 빠진
  `Cognitive Services OpenAI User` 역할은 계획에 표시되고, 승인하면 부여됩니다. 이미지가 이미
  최신이어도 마찬가지입니다. 역할을 부여할 권한이 없으면 업데이트를 계속하고 Azure RBAC 관리자가
  실행할 명령을 출력합니다. 이 확인을 건너뛰려면 `--skip-openai-access`를 사용하세요.
- AI 모델이 있는지 확인하고 결과를 계획의 `AI model` 항목에 표시합니다. 모델이 연결된 앱이 없거나 FDAI가
  만든 모델이 삭제되었으면, 계획을 승인한 뒤 모델을 연결하거나 만듭니다. 이미 있는 모델과 직접 선택한
  계정은 바꾸지 않습니다. 정책이 막거나 할당량이 없어 모델을 만들 수 없어도 업데이트는 완료되고,
  원인과 할 일을 출력합니다. Azure가 응답하지 않으면 확인은 2분, 만들기는 10분 뒤에 기다리기를 멈추고
  업데이트를 계속합니다. 모델을 만들지 않으려면 `--ai-model existing`을, 확인을 건너뛰려면 `--skip-ai-model`을
  사용하세요. `--ai-model existing`으로 설치한 환경은 이 선택을 리소스 그룹 태그에 보관합니다.
- `https://hub.msfdai.com`에서 만료되지 않고 회수되지 않은(`recalled_at == null`) 최신 SemVer
  릴리스를 자동 선택합니다(기본 `--channel RELEASE`, 특정 버전 지정은 `--version <semver>`).
  향후 `--hub-public-key <path-or-b64>` 또는 `FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64`를 제공하면
  Ed25519 서명 검증이 자동으로 활성화됩니다.
- 다이제스트 고정 이미지(`@sha256:...`)를 크로스 테넌트 익명 pull 호환 `az acr import`로 고객
  ACR에 가져오며, `--direct-pull`로 직접 익명 pull도 지원합니다. 이미지는 Azure가 서버 쪽에서
  복사하므로 공용 네트워크 액세스를 끈 레지스트리는 업데이트 중에도 비공개로 유지됩니다. 이
  레지스트리는 신뢰할 수 있는 Azure 서비스를 허용해야 하며, 설치 프로그램이 이 값을 설정합니다.
- 워크로드 교체 전에 릴리스에 포함된 `fdai-pg-migrator` 작업을 선행 실행하며(`--skip-migrations`로
  생략 가능), `--allow-rollback` 없이는 다운그레이드를 차단하고, Lifecycle Agent가 감지되면
  `--override-lifecycle-agent` 없이는 중단하며, readback 또는 `/healthz`·`/readyz` 검증 실패 시
  업데이트된 컴포넌트를 이전 이미지로 자동 롤백합니다.

### Lifecycle Agent로 업데이트

Lifecycle Agent가 있는 설치는 Lifecycle Hub에서 업데이트를 받습니다. Container Apps에서 에이전트는 승인된 릴리스를
다음 순서로 적용합니다:

1. 릴리스의 모든 이미지를 확인하고 복사합니다.
2. 릴리스의 `fdai-pg-migrator` 이미지로 데이터베이스를 마이그레이션합니다. 이때 임시 작업
   `caj-fdai-update-migrate`를 사용합니다. 마이그레이션이 두 번 실패하면 앱을 바꾸지 않고 Hub에 실패를 보고하며,
   로그를 읽을 수 있도록 작업을 남겨 둡니다.
3. Core, Operator API, Console을 업데이트하고 상태를 확인합니다. 확인에 실패하면 이전 이미지로 되돌립니다.
4. 결과를 Hub에 보고한 뒤 에이전트 자신을 업데이트합니다.

AKS에서는 에이전트가 아직 데이터베이스를 마이그레이션할 수 없습니다. 마이그레이션이 들어 있는 릴리스는 거부하고
Hub에 보고합니다. AKS에서는 대신 `update-console-azure.sh --override-lifecycle-agent`를 사용하세요.

릴리스 0.6.99까지의 에이전트는 비공개 네트워크를 쓰는 Container Apps 설치에서 시작하지 못합니다. 로그에
`health_url must use https:// or loopback`이 보이면 `update-console-azure.sh --override-lifecycle-agent`로 이후
릴리스로 한 번 업데이트하세요. 그다음부터는 에이전트가 스스로 업데이트합니다.

Core가 올바르게 알리려면 에이전트의 계정을 알아야 합니다. 에이전트는 데이터베이스를 마이그레이션하기 전에 Core 앱의
비밀값을 읽으며, Core는 모르는 계정이 읽으면 경고를 냅니다. 이전에 설치한 환경을 에이전트로만 업데이트하면 이 경고가
계속 나옵니다. 새 릴리스 하나를 `update-console-azure.sh --override-lifecycle-agent`로 설치하면 계정이 기록됩니다.
스크립트는 Core를 새 버전으로 바꿀 때 함께 기록하므로, 이미 그 릴리스를 쓰고 있으면 아무것도 바꾸지 않습니다. 최신
릴리스로 새로 설치한 환경에는 이미 기록되어 있습니다.

### 릴리스 이미지의 서명 확인

릴리스 작업 흐름은 릴리스를 게시하기 전에 각 이미지를 [Cosign](https://docs.sigstore.dev/cosign/)으로
서명합니다. 0.6.94가 이미지 서명이 있는 첫 릴리스입니다. 그 이전 릴리스에는 서명이 없으므로 이 확인 없이
설치합니다.

- **확인:** 설치 프로그램과 업데이트 프로그램은 이미지를 복사하거나 시작하기 전에 누가 서명했는지 확인합니다.
  FDAI 릴리스 작업 흐름의 서명이 없는 이미지가 있으면 아무것도 바꾸지 않고 멈춥니다. 이 확인은 `fdai-hub`에
  들어 있으므로 Cosign을 설치하지 않아도 됩니다. `fdai-hub`가 없으면 경고를 표시하고 계속합니다.
- **복사:** 고객 레지스트리에 이미지를 복사할 때 서명도 함께 복사합니다. 그래서 고객 레지스트리를 스캔해도 서명을
  찾을 수 있습니다. 서명을 복사하지 못하면 경고를 표시하고 계속합니다.
- **데이터베이스 이미지:** PostgreSQL을 직접 실행하는 설치는 `fdai-pgvector`를 고정된 다이제스트로 복사하고 서명도
  함께 복사합니다. 이전에 설치한 환경에는 업데이트할 때 서명을 복사합니다. 서명이 없으면 안내를 표시하고
  계속합니다. 다이제스트가 이미 정확한 이미지를 가리키기 때문입니다.
- **네트워크:** `fdai-hub`를 실행하는 컴퓨터가 `crfdairh2610release.azurecr.io`와
  `crfdairh2610release.koreacentral.data.azurecr.io`에서 HTTPS로 서명을 읽습니다. 연결하지 못하면
  컴퓨터의 프록시와 인증서를 쓰는 `curl`로 다시 시도하고, 그다음 Release Hub를 통해 서명을 읽습니다. 어느 경우에나
  같은 방법으로 서명을 확인합니다. 모두 응답하지 않으면 주소와 이유를 경고로 남기고 설치나 업데이트를 계속합니다.
  릴리스에 각 이미지의 다이제스트가 있어서 Azure는 정확히 그 이미지만 복사합니다. 서명이 없거나 잘못된 이미지는
  계속 거부합니다.
- **Lifecycle Agent:** 에이전트도 업데이트 전에 같은 방법으로 서명을 확인하고 복사합니다. 서명된 업그레이드 계획에
  이미 각 이미지의 다이제스트가 있습니다. 그래서 에이전트는 이 주소에 연결할 수 없으면 로그에 경고를 남기고
  계속하지만, 서명이 없거나 잘못된 이미지는 거부합니다.
- **예외:** `FDAI_ALLOW_UNSIGNED_IMAGES=1`을 설정하면 올바른 서명이 없는 이미지도 허용합니다. 릴리스를 직접
  게시한다면 대신 `FDAI_IMAGE_SIGNER_IDENTITY`에 릴리스 작업 흐름의 주소를 설정하세요.

이미지를 직접 확인하려면 Cosign을 설치하고 릴리스 매니페스트에 나온 `image_ref`를 사용하세요:

```bash
cosign verify \
  --certificate-identity https://github.com/dotnetpower/fdai/.github/workflows/release-hub-publish.yml@refs/heads/main \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  <image_ref>
```

FDAI 릴리스 작업 흐름의 서명이 없는 이미지면 명령이 실패합니다.

데이터베이스 이미지 `fdai-pgvector`도 같은 작업 흐름이 서명합니다. 허브 이미지 `fdai-release-hub`와
`fdai-lifecycle-hub`는 다른 작업 흐름이 서명하므로, `release-hub-publish.yml` 대신 `hub-image-publish.yml`을
사용하세요. 직접 빌드한 허브 이미지에는 서명이 없습니다.

## 배포 방식별 시작, 재시작 및 필수 보안 관제

Azure에서는 호스팅 서비스가 FDAI를 자동으로 시작합니다. [필수 보안 관제](../roadmap/rules-and-detection/mandatory-security-monitoring-ko.md)
데이터를 주기적으로 수집하는지는 배포하거나 업데이트한 방법에 따라 다릅니다.

| 배포 방식 | 시작 및 재시작 | 필수 보안 관제 |
|---|---|---|
| ACA에 `deploy-console-azure.sh`로 배포 | ACA가 앱을 시작하고 실패한 복제본을 교체 | 켜짐. `--no-mandatory-monitoring`으로 끔 |
| AKS에 `deploy-console-azure.sh`로 배포 | Kubernetes가 앱을 시작하고 실패한 파드를 교체. `az aks stop` 이후에는 클러스터를 시작할 때까지 실행되지 않음 | 켜짐. `--no-mandatory-monitoring`으로 끔 |
| Terraform(`infra/`) | 호스팅 서비스와 동일 | 꺼짐. `enable_mandatory_35_monitoring = true`와 `enable_monitoring = true` 설정 필요 |
| `update-console-azure.sh` | 앱을 하나씩 교체. AKS 클러스터가 중지되어 있으면 멈춤 | 바꾸지 않음. `--enable-mandatory-monitoring`으로 켬 |
| 로컬(`make console-v1-up` 등) | 사용자가 직접 서비스를 시작 | 꺼짐. Core에 `FDAI_MANDATORY_SCHEDULER_ENABLED=true`를 설정하면 켜짐 |

- **Terraform 기본값:** 알림 규칙에 비용이 들고 구독의 알림 할당량을 차지하므로 기본으로 꺼져 있습니다. 꺼져
  있으면 계획의 `mandatory_35_monitoring_readiness_warnings` 출력이 `BLOCKER [all]`로 시작합니다.
- **직접 끈 설정:** `FDAI_MANDATORY_MONITORING_ENABLED=false`인 설치는 업데이트해도 꺼진 상태를 유지합니다.
  `--enable-mandatory-monitoring`을 지정해야만 다시 켜지며, 이미지가 이미 최신이어도 적용됩니다. 새
  설정으로 Core가 준비되지 않으면 이전 설정으로 되돌립니다.

### 관제에 필요한 로그 켜기

Console에서 **운영 규칙 > 필수 관제**를 엽니다. **먼저 설정할 것**에 빠진 설정이 나옵니다. 적용하기
전에 바뀌는 내용을 그대로 보여 주고, **되돌리기**는 FDAI가 만든 설정만 지웁니다.

| 설정 | 필요한 역할 | 비용 |
|---|---|---|
| 로그인 및 관리자 기록 | Microsoft Entra ID의 보안 관리자, 작업 영역의 Log Analytics 기여자 | Log Analytics 저장 요금. 로그인 기록은 Entra ID P1, 위험 기록은 P2 필요 |
| 앱, Key Vault, AI 서비스 기록 | 구독의 모니터링 기여자, 작업 영역의 Log Analytics 기여자 | Log Analytics 저장 요금 |
| 정상 작업 | Console 소유자 | 없음 |

관리자는 별도 창에서 Microsoft에 로그인합니다. 로그인 정보는 그 창에만 있고, FDAI는 누가 무엇을
바꿨는지만 기록합니다. 예전에 만든 설치에는 그 창의 리디렉션 URI가 없습니다. Container Apps에서는
업데이트가 기존 주소를 그대로 두고 이 주소를 추가합니다. Entra 앱을 바꿀 권한이 없으면 업데이트는
계속 진행하고 Entra 관리자가 실행할 명령을 보여 줍니다.

중지된 AKS 클러스터를 시작하려면 다음 명령을 실행하세요.

```bash
az aks start --resource-group <resource-group> --name <cluster-name>
```

## 배포 결과 확인

배포된 콘솔 URL(`https://console.example.com`)에 대해 다음 순서로 상태를 확인하세요.

```bash
CONSOLE_URL="https://console.example.com"

# 1. 콘솔 준비 상태, PostgreSQL 연결, 내부 Operator 통신 확인
curl -fsS "${CONSOLE_URL}/readyz"

# 2. 기본 차단 인증 확인 (토큰 없이 요청 시 HTTP 401 응답)
curl -s -o /dev/null -w "%{http_code}\n" "${CONSOLE_URL}/api/v1/overview/dashboard"

# 3. 등록된 API 범위의 Entra v2 액세스 토큰으로 주요 라이브 API 확인
TOKEN="$(az account get-access-token --scope "api://<app-client-id>/access" --query accessToken -o tsv)"
curl -fsS -H "Authorization: Bearer ${TOKEN}" "${CONSOLE_URL}/api/v1/overview/dashboard"
curl -fsS -H "Authorization: Bearer ${TOKEN}" "${CONSOLE_URL}/api/v1/governance/rules?limit=5"
curl -fsS -H "Authorization: Bearer ${TOKEN}" "${CONSOLE_URL}/api/v1/agents/capabilities"
curl -fsS -H "Authorization: Bearer ${TOKEN}" "${CONSOLE_URL}/api/v1/chat/health"
```

이어서 브라우저에서 `${CONSOLE_URL}`을 열어 Microsoft Entra ID로 로그인하고, 실시간 데이터
연동 상태가 HTTP `401` 오류 없이 `operator-service+postgres`로 표시되는지와 Command Deck
채팅 패널에서 응답이 정상 스트리밍되는지 확인하세요.

## 자주 발생하는 배포 문제 해결

| 증상 | 주요 원인 | 권장 조치 |
|------|-----------|-----------|
| Entra ID 로그인 후 콘솔 화면에 HTTP `401` 표시 | ACA Easy Auth TokenStore가 비활성화되어 `x-ms-token-aad-access-token`이 전달되지 않거나 어설션 키가 불일치함 | `console-v1`에 `FDAI_CONSOLE_V1_TRUST_EASY_AUTH=1`을 설정하고, `console-v1`와 `operator-service` 양쪽에 동일한 32바이트 이상 `FDAI_EASY_AUTH_ASSERTION_KEY`를 설정하거나 App Service 로컬 TokenStore를 사용하세요 |
| `/rules`는 빠른데 대시보드가 2.5초 이상 걸림 | 컴퓨팅과 PostgreSQL Flexible Server가 서로 다른 Azure 리전에 배치됨 | ACA 또는 App Service를 PostgreSQL Flexible Server와 동일한 리전에 배치하세요 |
| PostgreSQL 또는 VM 생성 시 `SkuNotAvailable` / `NotAvailableForSubscription` 오류 발생 | 해당 구독에서 대상 리전의 PostgreSQL 또는 VM SKU가 제한됨 | `deploy-console-aca.sh`에서 `--region`을 생략해 가용 PostgreSQL 리전을 자동 선택하거나, 사전 프로비저닝 전에 `az rest`로 리전별 SKU 가용성을 확인하세요 |
| Storage Account 생성 실패 또는 Easy Auth Blob TokenStore 차단 | 구독 Azure Policy가 `publicNetworkAccess=Disabled` 또는 `allowSharedKeyAccess=false`를 강제함 | ACA에서는 TokenStore를 끈 채 HS256 어설션 브리지를 사용하거나, 내장 로컬 파일시스템 TokenStore를 제공하는 App Service Linux를 선택하세요 |
| VM 사용자 지정 도메인에서 80/443 포트 시간 초과 발생 | NIC NSG가 허용되어 있어도 서브넷 수준 NSG가 인바운드 `80`, `443`을 차단함 | VM Virtual Network의 NIC NSG와 서브넷 NSG를 모두 점검해 인바운드 `80`/`443` 허용 규칙을 추가하세요 |
| 데이터베이스 클라이언트가 `no pg_hba.conf entry ... no encryption` 오류를 표시함 | 자체 호스팅 데이터베이스는 TLS 없는 연결을 거부함 | `sslmode=verify-full`과 ConfigMap 또는 Container Apps 시크릿 `fdai-postgres-ca`의 CA 인증서로 연결 |
| 새 데이터베이스에서 운영 규칙 일부나 기능/워크플로우가 비어 있음 | `fdai-core-control-plane`의 시작 시 카탈로그 적재가 해당 DB에서 실행되지 않음 | `ca-fdai-core`가 동일한 `FDAI_DATABASE_URL`에 연결되어 있는지 확인하고 시작 로그를 점검하거나, `fdai-core-control-plane --materialize-catalogs`를 1회 실행하세요 |
| 채팅 패널에서 LLM 미구성 또는 `403` 오류 표시 | `Cognitive Services OpenAI User` 역할 누락 또는 UAMI의 `AZURE_CLIENT_ID` 누락 | Operator Managed Identity에 Azure OpenAI 리소스의 `Cognitive Services OpenAI User` 역할을 부여하고 `AZURE_CLIENT_ID`, `AZURE_OPENAI_ENDPOINT`, `AZURE_OPENAI_DEPLOYMENT_NAME`을 확인하세요 |
| `az role assignment create` 핸드오프 실행 시 `AuthorizationFailed` (`Microsoft.Authorization/roleAssignments/write`) 발생 | `Contributor` 계정 또는 Entra ID 전용 관리자 계정(예: 구독에 `Reader`만 가진 `Cloud Application Administrator`)으로 실행함 | Azure 구독 `Owner` 또는 `User Access Administrator` 계정으로 로그인해 `az role assignment create` 핸드오프 명령을 실행한 뒤 `/setup`에서 **권한 반영 확인** 후 **작업 재개**를 누르세요 |

## 다음 단계

| 알아볼 내용 | 참조 문서 |
|-------------|-----------|
| 비공개 네트워크 및 Release Hub 기반 전체 Azure 배포 | [배포 빠른 시작](deploy-quickstart-ko.md) |
| 로컬 Pure-Rust 콘솔 및 9개 서비스 개발 | [로컬 개발 빠른 시작](local-development-quickstart-ko.md) |
| Entra ID 앱 등록 및 RBAC 앱 역할 구성 | [Entra 앱 등록](../runbooks/entra-app-registration-ko.md) |
| 서명된 Release Hub 이미지 초기 설치 | [Release Hub 이미지 배포](../roadmap/deployment/hub-image-deployment-ko.md) |
| Hub 관리형 수명 주기 아키텍처 | [Hub 관리형 수명 주기](../roadmap/deployment/hub-managed-lifecycle-ko.md) |
