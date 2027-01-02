---
translation_of: runtime-deployment-profiles.md
translation_source_sha: b4102cb3cb502d8e36b426573fd57493fc049079
translation_revised: 2026-12-26
---
# 런타임 배포 프로파일

FDAI는 Azure Container Apps(ACA) 또는 Azure Kubernetes Service(AKS)에서 실행됩니다. 이 문서는 둘을 비교하고, 설치 프로그램이
무엇을 만드는지, 이전 설계 중 무엇이 구현되지 않았는지 설명합니다.

> **배포 방식:** [헌장](../architecture/fdai-constitution-ko.md#제1조-목적과-범위)은 세 가지 설치 경로를 정의합니다. 명령 하나로 하는 소스 배포,
> 서명한 오프라인 패키지, [Hub 관리 수명 주기](hub-managed-lifecycle-ko.md)입니다. 지금 명령으로는 서명한 오프라인 패키지를 설치할
> 수 없습니다.

> **현재 상태(2026-12-27 확인):** 두 런타임 모두 스크립트 하나, `scripts/deployment/azure/deploy-console-azure.sh`로 설치합니다.
> `fdai-up.sh`, `fdaictl provision azure`, [Lifecycle Hub](../../user-guide/lifecycle-hub-get-started-ko.md)가 모두 이 스크립트를
> 씁니다. 단계마다 Terraform 계획을 만들던 조정 프로그램, 클레임과 증적을 남기던 관리 호스트, 노드와 비용 계산, 제품 추가 기능,
> 오프라인 키트는 Python이었고 없어졌습니다. 그 설계는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/deployment/runtime-deployment-profiles-ko.md)에 있습니다. 설치하려면
> [배포 빠른 시작](../../user-guide/deploy-quickstart-ko.md)을 따라 주십시오.

## 설계 개요

설치할 때 런타임과 데이터베이스를 고릅니다. 둘은 항상 같은 지역에서 실행됩니다.

| 선택 | 값 | 기본값 |
|------|----|--------|
| `--runtime` | `aca`(`container-apps`도 가능), `aks` | `aca` |
| `--database` | `managed`(`postgres-flex`도 가능), `self-hosted`(`postgres-aca`, `postgres-aks`도 가능) | `managed` |
| `--network-mode` | `public`, `private-backends`, `full-private` | `public` |
| `--edition` | [에디션](../../user-guide/deploy-quickstart-ko.md#에디션과-trial) 참고 | `lite-observe-alert` |

어떤 조합이든 같은 컨테이너 이미지를 실행하고, 같은 데이터베이스 마이그레이션을 적용하며, 같은 권한을 줍니다. 런타임이 Azure에서
FDAI가 할 수 있는 일을 바꾸지는 않습니다. 이미 설치한 환경의 런타임을 바꾸는 기능은 없으므로, 새로 설치해 주십시오.

**구현되지 않은 것:** 운영자 한 명을 위한 승인 프로필, 추가 기능을 고르는 제품 프로필, 정책 관리를 위한 서명 키입니다.
`FDAI_APPROVAL_PROFILE_JSON`을 읽는 서비스는 없습니다.

## 운영자 계약

```bash
scripts/deployment/azure/fdai-up.sh --hub-public-key <trusted-public.pem> \
  --region <region> --runtime aks --database managed --dry-run
```

`--dry-run`은 계획과 모든 이름을 출력하고 아무것도 바꾸지 않습니다. 터미널에서 실행하면 리소스를 만들기 전에 한 번 묻습니다.
중단되었으면 같은 명령을 다시 실행해 주십시오. 실제 상태를 읽어 끝난 것은 건너뛰고 나머지를 고칩니다. 단계마다 따로 승인하지는
않습니다.

### AKS 브라우저 접근

Console은 클러스터 안의 일반 서비스입니다. 기본으로는 클러스터 안에서만 쓰는 주소를 가집니다. 부하 분산 장치를 쓸 수도
있지만(`--aks-service-type LoadBalancer`), 암호화 없이 Console을 여는 구성은 직접 허용하지 않는 한 스크립트가 거절합니다. 비공개
설치에서는 네트워크 안의 컴퓨터에서 Console을 여십시오. AKS 경로는 API Management나 Static Web App을 만들지 않습니다.

Operator 서비스와 Core는 인터넷에 열리지 않습니다. 클러스터의 네트워크 규칙에 따라 Core에는 Console과 Operator 서비스만, Operator
서비스에는 Console만 접근할 수 있습니다.

### 기본값 및 검증

| 설정 | 기본값 |
|------|--------|
| 노드 | 3개(`--aks-node-count`). AKS 시스템 부분만으로 가상 프로세서 약 2.5개가 필요합니다. |
| 노드 크기 | 해당 지역에서 구독이 쓸 수 있는 첫 번째 일반 크기(`--aks-vm-size`로 선택) |
| 네임스페이스 | `fdai` |
| AKS의 Console과 Operator 서비스 | 각각 2개. Core는 1개 |
| 관리형 데이터베이스 | PostgreSQL 16. 스크립트가 구독에서 쓸 수 있는 크기를 고릅니다. |

FDAI는 모든 컨테이너가 노드에 들어가는지 계산하지 않으며, 설치 전에 가격을 읽지 않습니다.

## 상태 소유권

설치 프로그램은 Terraform 상태를 보관하지 않습니다. Azure가 기준이므로 실행할 때마다 리소스를 다시 읽습니다. 적용한 데이터베이스
마이그레이션의 다이제스트 같은 일부 사실은 태그로 남깁니다. 그 자리에서 바꿀 수 없는 설정이면 스크립트가 거절하고 이유를
알려 줍니다(`FDAI_IMMUTABLE_DRIFT`).

두 런타임 모두 Core의 인벤토리 관측기가 구독의 리소스를 읽습니다. 한도와 오류 뒤의 복구 방법은
[지속적 운영 인스턴스 그래프](../architecture/continuous-operational-instance-graph-ko.md)에 있습니다. 설정
`FDAI_ONTOLOGY_TYPED_SELECTION_SHADOW`와 그 구성 파일은 더 이상 없습니다.

`infra/`의 Terraform 루트는 기여자를 위한 것입니다. 설치 프로그램은 `infra/runtimes/aks`를 쓰지 않습니다.

## 런타임 렌더링

- **ACA:** 서비스마다 컨테이너 앱 하나를 만들고 상태 검사를 붙입니다. 인터넷에 열 수 있는 것은 Console뿐입니다.
- **AKS:** 스크립트가 `deploy_rs/k8s-*.yaml` 파일을 채워 `kubectl`로 적용합니다. 유지 관리 중에도 Console과 Operator 서비스가 각각
  하나 이상 남도록 규칙을 추가하고, 각각 2개에서 4개 사이로 조절합니다.
- AKS의 컨테이너는 root로 실행되지 않고, 읽기 전용 파일 시스템을 쓰며, 모든 Linux 권한을 내려놓습니다.

**서비스 추가.** `scripts/deployment/azure/expand-enterprise-topology.sh`는 이미 설치한 환경에 격리 실행기와 canary를 더합니다. 가장
큰 에디션에서는 비용 수집기와, 바이러스 검사기를 갖춘 문서 처리도 더합니다. canary는
[운영 및 검증](../operations/operating-and-verification-ko.md)에서 설명합니다.
실행기는 `--image-tag`로 지정한 서명된 릴리스에서 가져오며, Azure가 설치 환경의 레지스트리로 복사합니다. 설치한 버전을 지정하세요.

**구현되지 않은 것:** 설치 프로그램에 포함된 근거 검증기, 사설 네트워크 인증, 카탈로그 검토와 보관을 위한 작업입니다.

## 신원 및 secret

서비스마다 자기 관리 ID가 있습니다. AKS에서는 서비스 계정마다 ID 하나를 연결하므로, 컨테이너는 자기 서비스의 권한만 가집니다.
Core의 ID는 Azure를 읽습니다. 기본으로는 테넌트 루트 관리 그룹의 모든 구독을 읽을 수 있습니다. 실행기는 따로 ID를 가집니다.
Owner가 `--approve-executor-rbac --executor-scope`로 범위를 정해 역할을 주기 전에는 아무것도 바꿀 수 없습니다.

비밀 값은 Key Vault에 있습니다. 컨테이너는 AKS의 Key Vault 추가 기능이나 ACA의 비밀 참조로 값을 받습니다. 사람은 Microsoft Entra
ID로 로그인합니다([사용자 RBAC 및 ID](../interfaces/user-rbac-and-identity-ko.md)).

### Hub 경로의 Executor 역할

`infra/runtimes/aks/workloads`에는 수명 주기 에이전트가 관리하는 클러스터를 위한 변수 `hub_managed`가 있습니다. 설치 프로그램은 이
루트를 쓰지 않습니다. [Hub 관리 수명 주기](hub-managed-lifecycle-ko.md)를 참고해 주십시오.

### 외부 Deployment의 정확한 확장 대상

같은 루트의 변수 `executor_external_scale_targets`는 다른 네임스페이스에 있는 지정한 배포의 크기를 조절할 권한을 실행기에
줍니다. **Rust에는 구현되지 않았습니다.** 격리 실행기는 Azure 리소스만 바꾸며 Kubernetes 클라이언트가 없습니다.

### 연결된 신원으로 Kubernetes 인증

**구현되지 않았습니다.** Python 실행기는 관리 ID로 Kubernetes API에 로그인할 수 있었습니다. 실행기의 Terraform 모듈은 여전히
`kubernetes_direct_api`를 받아 `FDAI_KUBERNETES_DIRECT_API_JSON`을 설정하지만, 이를 읽는 Rust 서비스는 없습니다. 이 목적으로 실행기에
클러스터 권한을 주지 마십시오.

### 클러스터 보안 기준

스크립트는 클러스터를 다음 설정으로 만듭니다.

- 컨테이너 사이의 네트워크 규칙(Cilium)과 클러스터용 Azure Policy
- Key Vault 추가 기능, 그리고 Log Analytics 작업 영역이 있으면 Container Insights
- 워크로드 ID와 노드 이미지 자동 업데이트
- `--network-mode full-private`이면 비공개 API 주소. 나가는 트래픽은 방화벽으로 가는 경로 테이블이나 NAT 게이트웨이를
  지납니다(`--egress-mode`).

로컬 계정 없이 Microsoft Entra로 클러스터에 로그인하는 설정은 기본으로 꺼져 있습니다. `FDAI_AKS_DISABLE_LOCAL_ACCOUNTS=1`로 켭니다.

### 상세 비공개 네트워크 프로비저닝

네트워크는 설치할 때 고릅니다. **구현되지 않은 것:** 공개 설치를 비공개로 바꾸는 Console 화면입니다. 사설 네트워크에 필요한 단계와
역할은 [Azure에 FDAI Console 배포](../../user-guide/azure-console-deployment-ko.md)에 있습니다.

## PostgreSQL 프로파일

- **관리형:** Azure Database for PostgreSQL Flexible Server입니다. Azure가 백업을 만들고 특정 시점으로 복원할 수 있습니다.
  프로덕션에는 이것을 쓰십시오.
- **자체 호스팅:** `pgvector`와 영구 디스크가 있는 PostgreSQL 컨테이너 하나를 클러스터나 ACA에서 실행합니다. 연결에는 인증서를
  확인하는 TLS가 필요합니다. 복제본이 하나이며 고가용성이 없습니다. 백업은 직접 책임져야 합니다
  ([클러스터 내 PostgreSQL 운영](../../runbooks/in-cluster-postgres-operations-ko.md)).

`scripts/deployment/azure/migrate-db-to-managed.sh`는 자체 호스팅 데이터베이스를 관리형 서버로 옮깁니다.

## 프로비저닝 그래프

스크립트는 다음 단계를 순서대로 실행하고, 단계마다 완료, 건너뜀, 수리됨 중 하나로 알립니다. 리소스 공급자 등록, 이미지 가져오기
또는 빌드, ID와 역할 만들기, 데이터베이스 만들기, Microsoft Entra ID에 애플리케이션 등록, 런타임 만들기, 마이그레이션 적용, 서비스
시작과 확인입니다.

**구현되지 않은 것:** 변경 전의 클레임, 나머지 변경을 위한 계획, 변경이 없는 두 번째 계획으로 하는 증명입니다.

## 배포 페이로드

Release Hub를 쓰면 서명한 이미지를 다이제스트로 가져옵니다. `--source .`을 쓰면 Docker로 빌드합니다. 실행하는 컴퓨터에는
[빠른 시작](../../user-guide/deploy-quickstart-ko.md#필수-조건)에 적힌 도구와 인터넷 연결이 필요합니다.

## 완료 근거

실행이 끝나면 `[deploy-console-azure] READY`로 시작하는 줄이 나옵니다. 서비스가 상태 검사에 응답했다는 뜻입니다. 백업을 복원할 수
있거나 영역 하나를 잃어도 버틴다는 증명은 아닙니다. 프로덕션에서 쓰기 전에 두 가지를 직접 시험해 주십시오.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현 진행 상태 | [런타임 배포 프로파일 구현](../../roadmap-implementation/deployment/runtime-deployment-profiles.md) |
| 독립 실행 명령과 웹 설치 안내 | [설치 가능한 배포 CLI](installable-deployment-cli-ko.md), [Lifecycle Hub Bootstrap](lifecycle-hub-bootstrap-ko.md) |
| 구체적인 Azure 인벤토리 | [배포 및 온보딩](deploy-and-onboard-ko.md) |
| 프로덕션 게이트 | [프로덕션 배포 강화](production-deployment-hardening-ko.md) |
| 런타임 이식성 | [CSP 중립 계약](../architecture/csp-neutrality-ko.md) |
