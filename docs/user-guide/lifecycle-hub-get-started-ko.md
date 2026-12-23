---
title: Lifecycle Hub 시작하기
description: 로컬 PC, SSH/Bastion 터널을 통한 Azure Linux VM, 또는 Azure 상시 서비스로 FDAI Lifecycle Hub를 설치하고 실행합니다.
translation_of: lifecycle-hub-get-started.md
translation_source_sha: 31b563240a368e7da53443d6dac2b09e59b4b7db
translation_revised: 2026-12-23
---

# Lifecycle Hub 시작하기

FDAI Lifecycle Hub(`fdai-hub`)는 Pure-Rust 기반의 FDAI 설치기이자 플릿 수명 주기 관리자입니다. 두 가지 용도로 사용할 수 있습니다. 생성 전 리소스 이름 검증을 거쳐 FDAI Console을 Azure에 배포하는 일회성 **Bootstrap 런처**로 쓰거나, 여러 설치본의 서명된 채널 업그레이드와 드리프트를 관리하는 **상시 Hub 서비스**로 운영할 수 있습니다.

> **초기 설치 완료 후:** FDAI Console이 Azure에 배포되고 준비 완료가 검증되면 자체적으로 24시간 상시 실행됩니다. 초기 설치만 목적이었다면 로컬 PC나 점프박스 VM의 `fdai-hub` 프로세스를 안전하게 종료해도 됩니다.

## 시작 환경 선택

| 환경 | `fdai-hub` 실행 위치 | 접속 및 Azure 로그인 방식 | 적합한 환경 |
|------|----------------------|--------------------------|-------------|
| **1. 로컬 PC / WSL2** | 운영자 워크스테이션 (`127.0.0.1:8021`) | 로컬 브라우저 (`http://127.0.0.1:8021/setup`) + 대화형 `az login` | 운영자 PC에서 Azure API에 직접 접근할 수 있는 빠른 초기 설치 및 PoC |
| **2. Azure Linux VM (Jumpbox / 프라이빗 VNet)** | 고객 VNet 내부 Linux VM (`127.0.0.1:8021`) | SSH 포트 포워딩 (`ssh -L 127.0.0.1:8021:127.0.0.1:8021`) 또는 Azure Bastion 터널 + `az login --use-device-code` (또는 VM Managed Identity) | 사내 PC 직접 접근이 제한된 보안 환경, Private VNet / Private Endpoint 접근, VM 공인 포트 개방 0건 |
| **3. Azure 상시 서비스** | Azure Container Apps / AKS (`infra/lifecycle-hub`) 또는 전용 Linux VM (`systemd` + HTTPS 프록시) | 사내 HTTPS 도메인 기반 Entra ID 인증 (`operator_auth`) | 여러 설치본의 지속적인 채널 업그레이드, 롤백, 드리프트 거버넌스 |

## 사전 요구 사항

`fdai-hub`를 실행하는 장비(Linux x86-64/ARM64, macOS, Windows WSL2)에 아래 도구가 필요합니다:

- **모든 Azure 배포 필수:** `bash`, `az` (Azure CLI), `jq`, `openssl`
- **AKS 배포 시 필수:** `kubectl`
- **소스 체크아웃(`git clone`) 실행 시에만 필요:** `git`, Rust stable (`cargo`), `make`
- **실행에 불필요:** Python과 Node.js는 필요하지 않습니다(사전 빌드된 UI 번들이 `fdai-hub` 바이너리에 내장되어 있으며 `lifecycle_rs/hub/ui/dist`에도 커밋되어 있습니다).

### 필요한 Azure 및 Entra ID 권한 (분리 권한 핸드오프)

`/setup` 마법사로 배포할 때는 아래 세 가지 권한 영역이 구분됩니다. 세 권한을 모두 가진 단일 계정으로 중단 없이 설치하거나, 역할이 분리된 계정 간에 1회성 CLI 핸드오프로 나누어 진행할 수 있습니다:

| 권한 영역 | 필요한 역할 | 적용 범위 | 수행 작업 |
|-----------|-------------|-----------|-----------|
| **1. 리소스 프로비저닝** | Azure `Contributor` 또는 `Owner` | 대상 구독 | 리소스 그룹, VNet, ACR, ACA/AKS, PostgreSQL, 스토리지, Managed Identity 생성 |
| **2. Managed Identity RBAC 위임** | Azure `Owner` 또는 `User Access Administrator` | 대상 구독 및 ACR | `az role assignment create`(`Microsoft.Authorization/roleAssignments/write`)로 워크로드 UAMI에 `AcrPull`, `Reader` 및 선택 관측 역할 할당 |
| **3. Entra ID 앱 등록** | Entra `Cloud Application Administrator`, `Application Administrator` 또는 `Global Administrator` | Microsoft Entra 테넌트 | Entra 앱 등록(`az ad app create`), 리디렉션 URI 및 App Role 구성 |

> **Entra 관리자와 Azure RBAC 관리자를 혼동하지 마세요:** Entra ID 전용 관리자(예: `Cloud Application Administrator`, `User Administrator`)에는 Azure 구독의 `Microsoft.Authorization/roleAssignments/write` 권한이 없으며, 순수 `Contributor` 역시 RBAC 역할을 할당할 수 없습니다. `/setup`이 **Azure RBAC 핸드오프(`az role assignment create`)**에서 일시 중지되면 Entra 전용 계정이 아니라 반드시 Azure 구독의 **`Owner`** 또는 **`User Access Administrator`** 계정으로 해당 명령을 실행하세요.

### 필요한 Azure 리소스 공급자 (사전 등록)

Azure 인프라 배포와 실시간 FDAI 관측을 위해 대상 구독에 아래 두 그룹의 Azure 리소스 공급자(Resource Provider)가 등록되어 있어야 합니다. 로그인한 계정에 구독 단위 공급자 등록 권한이 없는 경우(예: 리소스 그룹 범위 `Contributor`), 구독 `Contributor` 또는 `Owner` 권한 계정으로 설치 전에 미리 등록하세요:

**1. 핵심 배포 리소스 공급자 (11개)** — FDAI Console 및 상시 Lifecycle Hub 인프라 프로비저닝에 필요:

| 리소스 공급자 | 용도 |
|---------------|------|
| `Microsoft.App` | Azure Container Apps 환경 및 앱 |
| `Microsoft.ContainerRegistry` | 프라이빗 Azure Container Registry(ACR) |
| `Microsoft.ContainerService` | Azure Kubernetes Service(AKS) 클러스터 |
| `Microsoft.DBforPostgreSQL` | 관리형 PostgreSQL Flexible Server |
| `Microsoft.ManagedIdentity` | 워크로드 사용자 할당 관리 ID(UAMI) |
| `Microsoft.Network` | Virtual Network, 서브넷, Private Endpoint, Private DNS |
| `Microsoft.OperationalInsights` | 컨테이너 로그용 Log Analytics 작업 영역 |
| `Microsoft.Storage` | Azure Storage 계정 및 Azure Files 내구성 상태 |
| `Microsoft.KeyVault` | Azure Key Vault 비밀 및 관리형 키 |
| `Microsoft.CognitiveServices` | Azure OpenAI / AI 서비스 연동 |
| `Microsoft.Authorization` | Azure RBAC 역할 할당 및 정책 점검 |

**2. 실시간 탐색 및 보안/운영 현황 리소스 공급자 (7개)** — FDAI 실시간 인벤토리, 보안, 비용, 규정 준수 관측에 필요:

| 리소스 공급자 | 용도 |
|---------------|------|
| `Microsoft.ResourceGraph` | 리소스 인벤토리 및 토폴로지 탐색 |
| `Microsoft.PolicyInsights` | Azure Policy 준수 현황 조회 |
| `Microsoft.Security` | Microsoft Defender for Cloud 보안 평가 조회 |
| `Microsoft.CostManagement` | 비용 관리(Cost Management) 및 FinOps 조회 |
| `Microsoft.ResourceHealth` | Azure Resource Health 상태 관측 |
| `Microsoft.RecoveryServices` | Recovery Services 백업 및 자격 증명 모음 현황 조회 |
| `Microsoft.Insights` | Activity Log, 메트릭, 진단 설정 및 경고 조회 |

Azure CLI로 두 그룹의 리소스 공급자를 한 번에 등록하고 상태를 확인할 수 있습니다:

```bash
# 선택: 대상 구독 먼저 지정
# az account set --subscription "<SUBSCRIPTION_ID>"

DEPLOYMENT_PROVIDERS=(
  Microsoft.App
  Microsoft.ContainerRegistry
  Microsoft.ContainerService
  Microsoft.DBforPostgreSQL
  Microsoft.ManagedIdentity
  Microsoft.Network
  Microsoft.OperationalInsights
  Microsoft.Storage
  Microsoft.KeyVault
  Microsoft.CognitiveServices
  Microsoft.Authorization
)

DISCOVERY_PROVIDERS=(
  Microsoft.ResourceGraph
  Microsoft.PolicyInsights
  Microsoft.Security
  Microsoft.CostManagement
  Microsoft.ResourceHealth
  Microsoft.RecoveryServices
  Microsoft.Insights
)

for rp in "${DEPLOYMENT_PROVIDERS[@]}" "${DISCOVERY_PROVIDERS[@]}"; do
  az provider register --namespace "$rp"
done

# 등록 상태 확인 (모두 Registered가 될 때까지 1-2분 소요될 수 있음)
for rp in "${DEPLOYMENT_PROVIDERS[@]}" "${DISCOVERY_PROVIDERS[@]}"; do
  printf '%-32s %s\n' "$rp" "$(az provider show --namespace "$rp" --query registrationState -o tsv)"
done
```

### 선택: 클린 Linux VM에 사전 도구 설치

Azure CLI(`az`)나 `jq`가 설치되어 있지 않은 새 Ubuntu/Debian 또는 RHEL/Rocky/AlmaLinux VM에서 시작하는 경우 아래 명령으로 한 번에 설치할 수 있습니다:

```bash
# Ubuntu / Debian: 기본 도구 + Azure CLI 설치
sudo apt-get update && sudo apt-get install -y curl jq openssl ca-certificates git
curl -sL https://aka.ms/InstallAzureCLIDeb | sudo bash

# RHEL / Rocky / AlmaLinux: 기본 도구 + Azure CLI 설치
# sudo dnf install -y curl jq openssl ca-certificates git
# sudo rpm --import https://packages.microsoft.com/keys/microsoft.asc
# sudo dnf install -y https://packages.microsoft.com/config/rhel/9/packages-microsoft-prod.rpm
# sudo dnf install -y azure-cli

# 선택 (AKS 배포 시에만 필요): Azure CLI로 kubectl 설치
sudo az aks install-cli

# 선택 (경로 B 소스 체크아웃 실행 시에만 필요): Rust stable + make 설치
# sudo apt-get install -y build-essential pkg-config libssl-dev
# curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
# source "$HOME/.cargo/env"
```

설치 확인:

```bash
az version && jq --version && openssl version
```

## 방법 1: 로컬 PC 또는 WSL2에서 시작하기

### 경로 A - Release Hub 원라인 단일 바이너리 설치 (Rust 불필요)

```bash
# 1. fdai-hub 단일 바이너리 설치
curl -fsSL https://hub.msfdai.com/install | sh -s -- --tool fdai-hub --dir "$HOME/.local/bin"
export PATH="$HOME/.local/bin:$PATH"

# 2. Azure 로그인
az login

# 3. Lifecycle Hub 실행 (기본값: 안전 Dry-run 모드)
fdai-hub start --lang ko --region koreacentral

# 설정 마법사에서 실제 Azure 배포까지 실행하려면:
FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start --lang ko --region koreacentral
```

> **단일 바이너리 적용 범위 참고:** `fdai-hub` 바이너리에는 UI와 `deploy-console-azure.sh`가 내장되어 있어 사전 빌드된 ACA 배포를 바로 수행할 수 있습니다. **AKS**(`deploy_rs/k8s-*.yaml` 적용)나 `migrations/` 기반 로컬 SQL 마이그레이션이 필요한 경우 해당 매니페스트가 릴리스 아카이브에 번들링되기 전까지는 **경로 B(저장소 체크아웃)**를 사용하세요.

### 경로 B - 저장소에서 바로 실행 (최신 `main`)

```bash
# 1. 저장소 클론
git clone https://github.com/dotnetpower/fdai.git
cd fdai

# 2. Azure 로그인
az login

# 3. Lifecycle Hub 실행
# 안전 Dry-run 검증 모드 (Azure 변경 0건):
make lifecycle-hub-up

# 실제 Azure 배포 허용 모드 (3단계에서 '실제 Azure에 배포' 선택 가능):
FDAI_BOOTSTRAP_EXECUTE=1 FDAI_BOOTSTRAP_REGION=koreacentral FDAI_BOOTSTRAP_LANG=ko make lifecycle-hub-up
```

브라우저에서 **`http://127.0.0.1:8021`** (Deploy Center) 또는 **`http://127.0.0.1:8021/setup`** (설치 마법사)을 엽니다.

## 방법 2: Azure Linux VM (Jumpbox / 프라이빗 VNet)에서 시작하기

Linux VM에서는 `fdai-hub`를 반드시 **루프백(`127.0.0.1:8021`)에만 바인딩**하세요. 공인 IP나 NSG 인바운드 규칙으로 `8021` 포트를 외부에 열지 마세요. `/setup` API는 기본적으로 루프백 Origin과 CSRF 보안 경계를 강제합니다.

### 선택: 새 Azure Linux VM 생성 및 SSH 접속

아직 사용할 Linux 점프박스 VM이 없다면 Ubuntu 24.04 VM을 새로 생성하고 SSH(`22`번 포트) 인바운드를 현재 본인 공인 IP로만 제한할 수 있습니다:

```bash
RG="rg-fdai-vm-test"
LOCATION="koreacentral"        # 다른 리전 예시: westus3, eastus2, japaneast
VM_NAME="vm-fdai-jumpbox"
ADMIN_USER="azureuser"
VM_SIZE="Standard_B2s"         # 리전에서 SkuNotAvailable 발생 시 Standard_D2ds_v7 또는 Standard_D2s_v3 사용

# 1. 리소스 그룹 생성
az group create --name "$RG" --location "$LOCATION" -o none

# 2. Ubuntu 24.04 LTS Linux VM 생성 (필요 시 SSH 키 자동 생성)
VM_IP=$(az vm create \
  --resource-group "$RG" \
  --name "$VM_NAME" \
  --location "$LOCATION" \
  --image Ubuntu2404 \
  --size "$VM_SIZE" \
  --admin-username "$ADMIN_USER" \
  --generate-ssh-keys \
  --public-ip-sku Standard \
  --query publicIpAddress -o tsv)

# 3. SSH(22) 인바운드를 현재 내 공인 IP로만 제한
MY_IP=$(curl -s https://ifconfig.me)
az network nsg rule update \
  --resource-group "$RG" \
  --nsg-name "${VM_NAME}NSG" \
  --name default-allow-ssh \
  --source-address-prefixes "${MY_IP}/32" \
  -o none

echo "VM_IP=$VM_IP"
```

하나의 SSH 세션으로 VM 터미널에 접속하면서 로컬 브라우저용 `8021` 포트 포워딩을 동시에 열 수 있습니다:

```bash
# 터미널 접속 + IPv4 루프백 8021 포트 포워딩 동시 실행:
ssh -L 127.0.0.1:8021:127.0.0.1:8021 "${ADMIN_USER}@${VM_IP}"

# 터미널만 단독 접속할 때:
# ssh "${ADMIN_USER}@${VM_IP}"
```

> **참고:** 점프박스 VM 리전과 FDAI 배포 대상 리전이 반드시 같을 필요는 없습니다(예: VM은 `westus3`나 `eastus2`에 두고 FDAI는 `koreacentral`에 배포 가능). 테스트가 끝나면 `az group delete --name "$RG" --yes --no-wait` 명령으로 임시 VM 리소스 그룹을 정리할 수 있습니다.

### 1. Linux VM에 `fdai-hub` 설치 또는 저장소 클론

새 Linux VM이라면 먼저 [선택: 클린 Linux VM에 사전 도구 설치](#선택-클린-linux-vm에-사전-도구-설치)의 기본 도구(`az`, `jq`, `openssl`, `git` - 경로 B 사용 시 Rust stable과 `make` 포함)를 설치한 뒤, 경로 A 또는 경로 B 중 하나를 실행합니다:

```bash
# 경로 A - Release Hub 원라인 단일 바이너리 설치 (Rust 불필요):
curl -fsSL https://hub.msfdai.com/install | sh -s -- --tool fdai-hub --dir "$HOME/.local/bin"
export PATH="$HOME/.local/bin:$PATH"

# 경로 B - 저장소 클론 (최신 main; 사전 요구 사항의 Rust stable + make 필요):
# git clone https://github.com/dotnetpower/fdai.git
# cd fdai
```

### 2. Linux VM에서 Azure 로그인 및 `fdai-hub` 실행

```bash
# Azure Linux VM에서 브라우저 없이 디바이스 코드로 로그인
az login --use-device-code
# (또는 VM에 대상 구독 권한이 있는 Managed Identity가 연결된 경우:)
# az login --identity

# 경로 A (설치된 단일 바이너리, 루프백 전용):
FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start --host 127.0.0.1 --port 8021 --lang ko --region koreacentral

# 경로 B (클론한 fdai 디렉터리 내부에서 실행, 루프백 전용):
# FDAI_BOOTSTRAP_EXECUTE=1 FDAI_BOOTSTRAP_REGION=koreacentral FDAI_BOOTSTRAP_LANG=ko make lifecycle-hub-up
```

### 3. 운영자 PC에서 `8021` 포트 터널 연결

위에서 이미 `ssh -L 127.0.0.1:8021:127.0.0.1:8021`로 접속했다면 별도 터널을 열 필요 없이 바로 `http://127.0.0.1:8021/setup`에 접속하면 됩니다. 그렇지 않다면 운영자 PC에서 아래 중 하나를 실행하세요:

```bash
# 직접 SSH 포트 포워딩 (127.0.0.1 명시로 WSL2/Linux의 IPv6([::1]) 단독 바인딩 방지):
ssh -N -L 127.0.0.1:8021:127.0.0.1:8021 <vm-user>@<vm-host-or-ip>

# 또는 Azure Bastion 터널 (VM 공인 IP 불필요):
az network bastion tunnel \
  --name <bastion-name> \
  --resource-group <bastion-rg> \
  --target-resource-id <vm-resource-id> \
  --resource-port 8021 \
  --port 8021
```

연결 후 운영자 PC의 로컬 브라우저에서 **`http://127.0.0.1:8021/setup`** 에 접속합니다. 브라우저가 `127.0.0.1:8021`로 접속하므로 VM 인바운드 포트를 열지 않고도 모든 CSRF 및 동일 출처 보안 검증이 안전하게 동작합니다. 마법사 1단계에서 재로그인이 필요하면 **로그인 옵션**을 열고 **디바이스 코드로 로그인**을 체크하세요.

## 방법 3: Azure 상시 서비스로 Lifecycle Hub 운영하기

여러 FDAI 설치본의 서명된 채널 업그레이드, 롤백, 드리프트 감시를 지속적으로 운영해야 한다면 일회성 로컬 실행 대신 관리형 상시 서비스로 배포하세요:

- **설치 마법사(`/setup`) 원클릭 배포 (가장 간편, 권장):** 방법 1 또는 방법 2로 **`/setup`** 을 연 뒤 2단계에서 **상시 Lifecycle Hub (ACA)** 를 선택하고 상태 저장소(**Azure Files 내구성 상태** 또는 **관리형 PostgreSQL Flexible Server**)를 골라 바로 배포합니다. **Contributor + Entra 담당자 2단계 핸드오프**를 기본 지원합니다(순수 `Contributor`로 FDAI 관리 콘솔을 배포할 때는 **Azure 구독 `Owner` 또는 `User Access Administrator`**의 1회성 RBAC 핸드오프가 추가로 필요합니다):
  1. **1단계 (Azure Contributor, Entra 권한 불필요):** Entra 항목을 비워 두고 배포하면 안전 잠금(fail-closed) 대기 상태로 Container App이 먼저 배포되고 정확한 HTTPS 주소가 발급됩니다.
  2. **2단계 (Entra 운영자 인증 핸드오프):** 4단계 화면에서 자동 생성된 **SPA Redirect URI** 또는 **Entra 담당자 CLI** 명령을 복사해 Entra 담당자에게 전달한 뒤, 발급받은 Tenant ID와 App Client ID를 입력하고 **Entra 운영자 인증 연결**을 누르면 완료됩니다(또는 `scripts/deployment/azure/deploy-lifecycle-hub-azure.sh --bind-entra-only` 실행).
- **엔터프라이즈 Terraform IaC 배포:** 사내 표준상 검토된 Terraform 상태 파일, 커스텀 도메인, 또는 서명된 TUF 카탈로그 자동 채택 정책이 필요한 경우 [infra/lifecycle-hub/README.md](../../infra/lifecycle-hub/README.md)를 사용합니다.
- **고객사 전용 Linux VM (`systemd`):** `fdai-hub`를 `127.0.0.1:8021`로 바인딩한 `systemd` 서비스로 구동하고, 앞단에 사내 HTTPS 리버스 프록시(Nginx 또는 Caddy)와 원격 Entra ID 운영자 인증(`FDAI_ENTRA_TENANT_ID`, `FDAI_HUB_REMOTE_ORIGIN` 또는 `FDAI_LIFECYCLE_HUB_REMOTE_ORIGIN`, `FDAI_HUB_SPA_CLIENT_ID` 또는 `FDAI_API_AUDIENCE`, `FDAI_HUB_OPERATOR_SCOPE`, `FDAI_HUB_OPERATOR_IDS`)을 구성합니다.

## 4단계 설치 마법사 (`/setup`) 진행 순서

1. **1단계 - Azure 연결:** **현재 구독 새로 고침** (또는 **Azure 로그인**)을 클릭해 활성 Azure CLI 구독을 연결합니다.
2. **2단계 - 설치 대상 및 리소스 명명 규칙 선택:**
   - 배포할 대상(**FDAI 관리 콘솔** 또는 **상시 Lifecycle Hub (ACA)**)을 선택합니다.
   - 런타임(**ACA** 또는 **AKS**)과 동일 리전 저장소(**자체 호스팅 PostgreSQL 16** / **Azure Files 내구성 상태** 또는 **관리형 PostgreSQL Flexible Server**)를 선택합니다.
   - 콘솔 배포 시 **조직(Prefix) · 리소스 명명 규칙** 카드에서 **기본 CAF**, **조직 표준**, 또는 **커스텀 템플릿**을 선택해 생성 전 리소스 이름을 검증합니다. 상시 Lifecycle Hub 배포 시에는 필요에 따라 **상시 Hub 세부 설정**을 열어 Container App 이름, 이미지, 또는 인라인 Entra 운영자 인증을 지정할 수 있습니다.
3. **3단계 - 계획 검토 및 실행:** 계획 다이제스트에 잠긴 정확한 리소스 이름 목록을 검토합니다. 먼저 **드라이런 검증**으로 Azure 변경 없이 점검합니다(Azure Policy 필수 태그·허용 값·허용 리전·Public Network Access 충돌이 감지되면 초기화 없이 인라인으로 수정 후 재검증 가능). 이후 `FDAI_BOOTSTRAP_EXECUTE=1` 모드에서 **실제 Azure에 배포**를 실행합니다.
4. **4단계 - 설치 완료:** 검증된 HTTPS 주소(FDAI Console 또는 상시 Lifecycle Hub)를 복사하거나 바로 엽니다. 인라인 Entra 인증 없이 배포한 상시 Lifecycle Hub라면 이 화면에서 바로 **2단계: Entra 운영자 인증 핸드오프**를 마무리할 수 있습니다.

> **주의 (`Private Backends` 및 Jumpbox VM 사용 시):** 2단계의 **콘솔 HTTPS 허용 IP CIDR**은 엄격한 IP 제한이 꼭 필요한 경우가 아니면 **비워 두는 것을 권장**합니다(콘솔은 이미 Microsoft Entra ID Easy Auth로 보호됩니다). 입력할 경우 반드시 **접속할 브라우저/사내 공인 출구 IP**를 입력해야 하며, Azure Jumpbox VM의 공인/사설 IP나 VNet CIDR(`10.x`, `172.16-31.x`, `192.168.x`)을 입력하면 일반 브라우저 접속 시 HTTP 403 `RBAC: access denied` 오류가 발생합니다.

## 문제 해결 (Troubleshooting)

### 설치 완료 후 콘솔 접속 시 `RBAC: access denied` (HTTP 403)가 표시되는 경우

Azure Container Apps에서 `RBAC: access denied`는 Entra ID나 Azure RBAC 권한 오류가 아니라 **Envoy 인그레스 IP 허용 목록 필터**(`ipSecurityRestrictions`)가 클라이언트 IP를 차단할 때 반환하는 메시지입니다. 주로 `콘솔 HTTPS 허용 IP CIDR`에 Jumpbox VM IP 등 브라우저 공인 출구 IP와 다른 `/32` 주소가 설정된 경우 발생합니다:

```bash
# 1. 현재 콘솔 Container App의 인그레스 IP 제한 규칙 확인
az containerapp ingress access-restriction list -g <resource-group> -n <console-app-name> -o table

# 2. 방법 A (권장: Entra ID 로그인 보호만으로 충분한 경우 IP 제한 제거)
az containerapp ingress access-restriction remove -g <resource-group> -n <console-app-name> --rule-name allow-cidr-1

# 3. 방법 B (IP 제한 유지 시: 접속할 PC 브라우저에서 https://ifconfig.me 확인 후 공인 IP/CIDR 추가)
az containerapp ingress access-restriction set -g <resource-group> -n <console-app-name> \
  --rule-name allow-office --ip-address "<browser-public-ip>/32" --action Allow
```

## 배포 완료 후 `hub.msfdai.com` 최신 버전으로 콘솔 업데이트

Lifecycle Hub로 FDAI 관리 콘솔(ACA 또는 AKS)을 배포한 뒤에는 단일 바이너리 `fdai-hub` 또는
저장소 스크립트를 실행해 `https://hub.msfdai.com`의 최신 게시(미회수) 릴리스로 직접
업데이트할 수 있습니다.

```bash
# 드라이런: 현재 버전과 hub.msfdai.com 최신 릴리스 diff 확인 (Azure 변경 없음)
fdai-hub update-console --resource-group <resource-group> --dry-run

# 전체 스택 업데이트 적용 (fdai-pg-migrator + core -> operator -> console-v1)
fdai-hub update-console --resource-group <resource-group> --yes

# 단일 컴포넌트만 업데이트(예: console-v1) 또는 고객 ACR import 없는 직접 익명 pull
fdai-hub update-console --resource-group <resource-group> --only console-v1 --yes
fdai-hub update-console --resource-group <resource-group> --direct-pull --yes
```

저장소 체크아웃에서는 `scripts/deployment/azure/update-console-azure.sh`가 동일한 플래그를
지원합니다. 추후 엄격한 Ed25519 카탈로그 서명 검증을 켜려면 `--hub-public-key <path-or-b64>`
(또는 `FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64`)를 함께 지정하세요.

## 주요 옵션 및 환경 변수

| 환경 변수 또는 플래그 | 기본값 | 설명 |
|-----------------------|--------|------|
| `FDAI_BOOTSTRAP_EXECUTE=1` | 미설정 (Dry-run 전용) | 3단계에서 **실제 Azure에 배포** 실행 옵션을 활성화합니다. |
| `--region` / `FDAI_BOOTSTRAP_REGION` | `koreacentral` | 기본 Azure 리전 (예: `koreacentral`, `eastus2`). |
| `--lang` / `FDAI_BOOTSTRAP_LANG` | `en` | 초기 UI 언어 (`en` 또는 `ko`). |
| `--runtime` / `FDAI_BOOTSTRAP_RUNTIME` | `aca` | 초기 컴퓨트 런타임 (`aca` 또는 `aks`). |
| `--release-hub` / `FDAI_RELEASE_HUB_URL` | `https://hub.msfdai.com` | 서명된 Release Hub 원본 URL. |
| `--host` / `--port` | `127.0.0.1` / `8021` | 로컬 HTTP 바인드 주소와 포트. |

## 다음 단계

| 학습 대상 | 문서 |
|-----------|------|
| 전체 Azure 배포 경로 (CLI, 소스, 오프라인) | [배포 빠른 시작](deploy-quickstart-ko.md) |
| 상시 Lifecycle Hub Terraform 배포 | [infra/lifecycle-hub/README.md](../../infra/lifecycle-hub/README.md) |
| Lifecycle Hub 크레이트 및 로컬 개발 참고 | [lifecycle_rs/hub/README.md](../../lifecycle_rs/hub/README.md) |
| 로컬 풀스택 개발 (Console + Hubs + DB) | [로컬 개발 빠른 시작](local-development-quickstart-ko.md) |
| FDAI 제품 개요 및 운영 모델 | [FDAI 시작하기](get-started-ko.md) |
