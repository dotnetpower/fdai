---
title: Lifecycle Hub 시작하기
description: 로컬 PC, SSH/Bastion 터널을 통한 Azure Linux VM, 또는 Azure 상시 서비스로 FDAI Lifecycle Hub를 설치하고 실행합니다.
translation_of: lifecycle-hub-get-started.md
translation_source_sha: df95a58b3ff06c7352975cc4df13fd2cd9472066
translation_revised: 2026-12-31
---

# Lifecycle Hub 시작하기

FDAI Lifecycle Hub(`fdai-hub`)는 Pure-Rust 기반의 FDAI 설치기이자 플릿 수명 주기 관리자입니다. 두 가지 용도로 사용할 수 있습니다. 생성 전 리소스 이름 검증을 거쳐 FDAI Console을 Azure에 배포하는 일회성 **Bootstrap 런처**로 쓰거나, 여러 설치본의 서명된 채널 업그레이드와 설정 차이를 관리하는 **상시 Hub 서비스**로 운영할 수 있습니다.

> **초기 설치 완료 후:** FDAI Console이 Azure에 배포되고 준비 완료가 검증되면 자체적으로 24시간 상시 실행됩니다. 초기 설치만 목적이었다면 로컬 PC나 점프박스 VM의 `fdai-hub` 프로세스를 안전하게 종료해도 됩니다.

## 시작 환경 선택

| 환경 | `fdai-hub` 실행 위치 | 접속 및 Azure 로그인 방식 | 적합한 환경 |
|------|----------------------|--------------------------|-------------|
| **1. 로컬 PC / WSL2** | 운영자 워크스테이션 (`127.0.0.1:8021`) | 로컬 브라우저 (`http://127.0.0.1:8021/setup`) + 대화형 `az login` | 운영자 PC에서 Azure API에 직접 접근할 수 있는 빠른 초기 설치 및 PoC |
| **2. Azure Linux VM (Jumpbox / 프라이빗 VNet)** | 고객 VNet 내부 Linux VM (`127.0.0.1:8021`) | SSH 포트 포워딩 (`ssh -L 127.0.0.1:8021:127.0.0.1:8021`) 또는 Azure Bastion 터널 + `az login --use-device-code` (또는 VM Managed Identity) | 사내 PC 직접 접근이 제한된 보안 환경, Private VNet / Private Endpoint 접근, VM 공인 포트 개방 0건 |
| **3. Azure 상시 서비스** | Azure Container Apps / AKS (`infra/lifecycle-hub`) 또는 전용 Linux VM (`systemd` + HTTPS 프록시) | 사내 HTTPS 도메인 기반 Entra ID 인증 (`operator_auth`) | 여러 설치본의 지속적인 채널 업그레이드, 롤백, 설정 차이 관리 |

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
| **1. 리소스 프로비저닝** | Azure `Contributor` 또는 `Owner` | 대상 구독 | 리소스 그룹, VNet, ACR, ACA/AKS, PostgreSQL, 스토리지, Key Vault, Managed Identity 생성 |
| **2. Managed Identity RBAC 위임** | Azure `Owner` 또는 `User Access Administrator` | 대상 구독, ACR, Key Vault. 모든 구독을 관측하려면 관리 그룹도 포함 | `az role assignment create`(`Microsoft.Authorization/roleAssignments/write`)로 워크로드 UAMI에 `AcrPull`, 각자 사용하는 비밀의 `Key Vault Secrets User`, `Reader` 및 선택 관측 역할 할당 |
| **3. Entra ID 앱 등록** | 사람 계정의 Entra `Application Developer`, `Cloud Application Administrator`, `Application Administrator` 또는 `Global Administrator` | Microsoft Entra 테넌트 | Entra 앱 등록(`az ad app create`), 리디렉션 URI 및 App Role 구성 |

> **Entra 관리자와 Azure RBAC 관리자를 혼동하지 마세요:** Entra ID 전용 관리자(예: `Cloud Application Administrator`, `User Administrator`)에는 Azure 구독의 `Microsoft.Authorization/roleAssignments/write` 권한이 없으며, 순수 `Contributor` 역시 RBAC 역할을 할당할 수 없습니다. `/setup`이 **Azure RBAC 핸드오프(`az role assignment create`)**에서 일시 중지되면 Entra 전용 계정이 아니라 반드시 Azure 구독의 **`Owner`** 또는 **`User Access Administrator`** 계정으로 해당 명령을 실행하세요.

**관리 ID에는 Entra 역할이 필요 없습니다.** 세 번째 행은 로그인용 앱을 등록하는 사람에게만 해당합니다. FDAI는 관리 ID에 `Cloud Application Administrator` 같은 Entra 디렉터리 역할을 부여하지 않습니다. 로그인 방식에 따라 할 일이 다릅니다:

| 1단계의 로그인 방식 | 콘솔 로그인용 앱 |
|---------------------|------------------|
| 앱을 등록할 수 있는 사람 | 설치가 앱을 만듭니다. 더 할 일이 없습니다. |
| 앱을 등록할 수 없는 사람 | 앱 없이 설치를 끝냅니다. 4단계에 Entra 관리자가 실행할 명령이 하나 나옵니다. 그 전에는 아무도 콘솔에 로그인할 수 없습니다. |
| VM의 관리 ID | 바로 위 행과 같습니다. 관리 ID에 Entra 역할을 주지 마세요. |

권한이 부족해도 콘솔을 시작할 수 있으면 설치는 멈추지 않습니다. 2단계에서 설치 전에 지금 권한으로 가능한 것, 관리자 도움이 필요한 것, 복사해서 보낼 요청문을 보여 줍니다. 설치 뒤에는 남은 일을 콘솔과 설치 로그에 표시합니다.

**`az login`이 정책으로 막힌 경우:** 정책을 우회하지 마세요. 정책 안에서 쓸 수 있는 방법은 세 가지입니다. Azure VM의 관리 ID로 설치하거나, 조직이 Azure CLI 로그인을 허용한 컴퓨터에서 Lifecycle Hub를 실행하거나, 관리자에게 예외를 요청합니다. 어떤 정책이 막았는지는 관리자가 Entra 로그인 로그에서 확인할 수 있습니다.

### 필요한 Azure 리소스 공급자 (사전 등록)

Azure 인프라 배포와 실시간 FDAI 관측을 위해 대상 구독에 아래 두 그룹의 Azure 리소스 공급자(Resource Provider)가 등록되어 있어야 합니다. 로그인한 계정에 구독 단위 공급자 등록 권한이 없는 경우(예: 리소스 그룹 범위 `Contributor`), 구독 `Contributor` 또는 `Owner` 권한 계정으로 설치 전에 미리 등록하세요:

**1. 핵심 배포 리소스 공급자 (11개)** - FDAI Console 및 상시 Lifecycle Hub 인프라 프로비저닝에 필요:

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

**2. 실시간 탐색 및 보안/운영 현황 리소스 공급자 (7개)** - FDAI 실시간 인벤토리, 보안, 비용, 규정 준수 관측에 필요:

| 리소스 공급자 | 용도 |
|---------------|------|
| `Microsoft.ResourceGraph` | 리소스 인벤토리 및 토폴로지 탐색 |
| `Microsoft.PolicyInsights` | Azure Policy 준수 현황 조회 |
| `Microsoft.Security` | Microsoft Defender for Cloud 보안 평가 조회 |
| `Microsoft.CostManagement` | 비용 관리(Cost Management) 및 FinOps 조회 |
| `Microsoft.ResourceHealth` | Azure Resource Health 상태 관측 |
| `Microsoft.RecoveryServices` | Recovery Services 백업 및 자격 증명 모음 현황 조회 |
| `Microsoft.Insights` | Activity Log, 메트릭, 진단 설정 및 경고 조회, Application Insights 리소스(없어도 설치는 계속됨) |

먼저 대상 구독을 선택합니다. 블록 전체를 한 번에 붙여넣으세요. 번호 메뉴가 나오면 번호를 입력하고 Enter를 누릅니다.

```bash
{
  IFS=$'\n'
  echo "대상 구독:"
  select TARGET_SUBSCRIPTION in $(az account list --query "[?state=='Enabled'].name" -o tsv); do [ -n "$TARGET_SUBSCRIPTION" ] && break; done
  az account set --subscription "$TARGET_SUBSCRIPTION"
  unset IFS
}
```

Azure CLI로 두 그룹의 리소스 공급자를 한 번에 등록하고 상태를 확인할 수 있습니다:

```bash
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

> **단일 바이너리 적용 범위 참고:** `fdai-hub` 바이너리에는 UI, 배포 스크립트, AKS 매니페스트, SQL 마이그레이션이 내장되어 있어 ACA와 AKS를 모두 배포할 수 있습니다. AKS에는 `kubectl`도 필요합니다. 원라인 설치는 현재 Linux x86-64(WSL2 포함)용 `fdai-hub`를 제공합니다. 다른 플랫폼에서는 **경로 B(저장소 체크아웃)**를 사용하세요.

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

브라우저에서 **`http://127.0.0.1:8021`**을 열고 **설치 시작**을 선택하거나, 설치 마법사 **`http://127.0.0.1:8021/setup`**을 바로 엽니다. 설치가 진행 중이거나 멈춘 상태면 첫 화면에 해당 단계와 이어서 진행하는 버튼이 표시됩니다.

## 방법 2: Azure Linux VM (Jumpbox / 프라이빗 VNet)에서 시작하기

Linux VM에서는 `fdai-hub`를 반드시 **루프백(`127.0.0.1:8021`)에만 연결**하세요. 공인 IP나 NSG 인바운드 규칙으로 `8021` 포트를 외부에 열지 마세요. `/setup` API는 기본적으로 루프백 Origin과 CSRF 보안 경계를 강제합니다.

### 선택: 새 Azure Linux VM 생성 및 SSH 접속

아직 사용할 Linux 점프박스 VM이 없다면 Ubuntu 24.04 VM을 새로 생성하고 SSH(`22`번 포트) 인바운드를 현재 본인 공인 IP로만 제한할 수 있습니다. 이 명령은 VM에 공인 IP를 만듭니다. 정책상 공인 IP를 쓸 수 없다면 [공인 IP 없이 사설망에 설치하기](#공인-ip-없이-사설망에-설치하기)를 따르세요:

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
ssh -o ExitOnForwardFailure=yes -L 127.0.0.1:8021:127.0.0.1:8021 "${ADMIN_USER}@${VM_IP}"

# 터미널만 단독 접속할 때:
# ssh "${ADMIN_USER}@${VM_IP}"
```

> **참고:** 점프박스 VM 리전과 FDAI 배포 대상 리전이 반드시 같을 필요는 없습니다(예: VM은 `westus3`나 `eastus2`에 두고 FDAI는 `koreacentral`에 배포 가능). 테스트가 끝나면 `az group delete --name "$RG" --yes --no-wait` 명령으로 임시 VM 리소스 그룹을 정리할 수 있습니다.

### 선택: VM 캐시와 임시 디스크 암호화

Microsoft Defender for Cloud는 호스트 암호화가 없는 VM을 지적합니다. 이 지적을 피하려면 VM을 만들기 **전에** 구독마다 한 번 기능을 등록하고, `az vm create` 명령에 `--encryption-at-host true`를 추가하세요.

```bash
az feature register --namespace Microsoft.Compute --name EncryptionAtHost -o none
# "Registered"가 나올 때까지 반복합니다. 몇 분 걸릴 수 있습니다
az feature show --namespace Microsoft.Compute --name EncryptionAtHost --query properties.state -o tsv
az provider register --namespace Microsoft.Compute
```

이미 만든 VM은 `az vm deallocate`로 멈춘 뒤, VM 이름과 리소스 그룹을 지정해 `az vm update --set securityProfile.encryptionAtHost=true`를 실행하고 다시 켜세요.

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

먼저 VM을 찾습니다. 블록 전체를 한 번에 붙여넣으세요. 번호 메뉴가 나오면 번호를 입력하고 Enter를 누릅니다.

```bash
{
  IFS=$'\n'
  echo "VM이 있는 구독:"
  select VM_SUBSCRIPTION in $(az account list --query "[?state=='Enabled'].name" -o tsv); do [ -n "$VM_SUBSCRIPTION" ] && break; done
  az account set --subscription "$VM_SUBSCRIPTION"
  echo "VM:"
  select VM_ID in $(az vm list --query "[].id" -o tsv); do [ -n "$VM_ID" ] && break; done
  unset IFS
  ADMIN_USER=$(az vm show --ids "$VM_ID" --query osProfile.adminUsername -o tsv)
  VM_HOST=$(az vm show --show-details --ids "$VM_ID" --query "publicIps || privateIps" -o tsv)
  printf '%s\n' "ADMIN_USER=$ADMIN_USER" "VM_HOST=$VM_HOST"
}
```

이어서 터널을 엽니다:

```bash
# 127.0.0.1을 명시해 WSL2/Linux의 IPv6([::1]) 단독 연결 방지
ssh -N -o ExitOnForwardFailure=yes -L 127.0.0.1:8021:127.0.0.1:8021 "$ADMIN_USER@$VM_HOST"
```

Azure Bastion으로만 VM에 접속할 수 있다면 SSH를 Bastion으로 연결합니다. 같은 터미널에서 실행하고 터미널을 열어 두세요:

```bash
{
  echo "Bastion:"
  select BASTION_ID in $(az network bastion list --query "[].id" -o tsv); do [ -n "$BASTION_ID" ] && break; done
  az network bastion tunnel \
    --name "$(basename "$BASTION_ID")" \
    --resource-group "$(az resource show --ids "$BASTION_ID" --query resourceGroup -o tsv)" \
    --target-resource-id "$VM_ID" \
    --resource-port 22 --port 50022 &
  sleep 10
  ssh -N -o ExitOnForwardFailure=yes -p 50022 -L 127.0.0.1:8021:127.0.0.1:8021 "$ADMIN_USER@127.0.0.1"
}
```

연결 후 운영자 PC의 로컬 브라우저에서 **`http://127.0.0.1:8021/setup`** 에 접속합니다. 브라우저가 `127.0.0.1:8021`로 접속하므로 VM 인바운드 포트를 열지 않고도 모든 CSRF 및 동일 출처 보안 검증이 안전하게 동작합니다. 마법사 1단계에서 재로그인이 필요하면 **로그인 옵션**을 열고 **디바이스 코드로 로그인**을 체크하세요.

## 공인 IP 없이 사설망에 설치하기

FDAI Console에 공인 주소가 있으면 안 되는 환경에서는 이 절을 따르세요. ACA와 AKS 모두 지원합니다. Console은 내부 인그레스만 사용하며 VPN, ExpressRoute 또는 피어링된 VNet을 통해 접속합니다.

사설 VNet에는 기본 아웃바운드 경로가 없으므로, FDAI가 Azure와 Release Hub에 연결할 방법을 선택해야 합니다:

| 아웃바운드 경로 | 트래픽 흐름 | FDAI 설치에 생기는 공인 IP |
|-----------------|-------------|----------------------------|
| **허브 경유(UDR)** `udr` | 라우팅 테이블이 모든 아웃바운드 트래픽을 허브 VNet의 내부 로드 밸런서 또는 방화벽으로 보냄 | 없음 |
| **NAT 게이트웨이** `nat` | FDAI 리소스 그룹에 만든 NAT 게이트웨이 사용 | 1개, 아웃바운드 전용 |

### 허브에 미리 준비할 항목

네트워크 담당자에게 아래 항목을 요청하세요. 허브는 같은 Microsoft Entra 테넌트의 다른 구독에 있어도 됩니다.

| 항목 | 조건 |
|------|------|
| 허브 VNet | 마법사가 계정으로 읽을 수 있는 VNet을 찾아 보여 주므로 이름만 알면 됩니다. |
| 다음 홉 IP (`udr`만 해당) | Azure Firewall의 사설 IP 또는 HA 포트 규칙이 있는 Standard 내부 로드 밸런서의 사설 IP. 로드 밸런서 뒤의 방화벽 VM에는 IP 전달이 켜져 있어야 합니다. |
| VPN 또는 ExpressRoute 게이트웨이 | 허브 VNet에 있고 상태가 `Succeeded`여야 합니다. 운영자 PC는 이 게이트웨이로 접속합니다. |
| VPN 사용자용 DNS | Azure DNS(`168.63.129.16`)로 전달하는 허브 안의 DNS 서버(예: Azure DNS Private Resolver 인바운드 엔드포인트). VPN 클라이언트가 Console의 사설 주소를 찾을 때 사용합니다. |
| 방화벽 규칙 (`udr`만 해당) | 마법사 3단계에 표시되는 주소로 나가는 아웃바운드 허용. |
| 허브 VNet 권한 | `Network Contributor`가 있으면 양쪽 피어링을 자동으로 만듭니다. 없으면 허브 VNet과 FDAI VNet 양쪽에 이 역할이 있는 관리자가 실행할 명령을 마법사가 보여 줍니다. |

### 1. 공인 IP 없는 점프박스 VM 만들기

VPN으로 접속할 수 있는 Linux VM이 이미 있다면 건너뛰세요. 점프박스 서브넷에는 허브 방화벽이나 NAT 게이트웨이 같은 자체 아웃바운드 경로가 필요합니다.

PC에서 `az login`으로 로그인한 뒤 허브를 선택합니다. 블록 전체를 한 번에 붙여넣으세요. 번호 메뉴가 나오면 번호를 입력하고 Enter를 누릅니다.

```bash
{
  IFS=$'\n'
  echo "허브 구독:"
  select HUB_SUBSCRIPTION in $(az account list --query "[?state=='Enabled'].name" -o tsv); do [ -n "$HUB_SUBSCRIPTION" ] && break; done
  az account set --subscription "$HUB_SUBSCRIPTION"
  echo "허브 VNet:"
  select HUB_VNET_ID in $(az network vnet list --query "[?subnets[?name=='GatewaySubnet']].id" -o tsv); do [ -n "$HUB_VNET_ID" ] && break; done
  echo "점프박스를 둘 서브넷:"
  select JUMPBOX_SUBNET_ID in $(az network vnet show --ids "$HUB_VNET_ID" --query "subnets[].id" -o tsv | grep -Ev '/(Gateway|RouteServer|Azure[A-Za-z]*)Subnet$'); do [ -n "$JUMPBOX_SUBNET_ID" ] && break; done
  unset IFS
  LOCATION=$(az network vnet show --ids "$HUB_VNET_ID" --query location -o tsv)
  HUB_RG=$(az network vnet show --ids "$HUB_VNET_ID" --query resourceGroup -o tsv)
  VPN_CLIENT_CIDR=$(az network vnet-gateway list --resource-group "$HUB_RG" --query "[].vpnClientConfiguration.vpnClientAddressPool.addressPrefixes[] | [0]" -o tsv)
  [ -n "$VPN_CLIENT_CIDR" ] || read -rp "PC가 있는 네트워크의 주소 대역(예: 10.0.0.0/24): " VPN_CLIENT_CIDR
  echo "$LOCATION에서 사용할 수 있는 VM 크기를 찾는 중..."
  VM_SIZES=$(az rest --method get --url "https://management.azure.com/subscriptions/{subscriptionId}/providers/Microsoft.Compute/skus?api-version=2021-07-01&\$filter=location eq '$LOCATION'" --query "value[?resourceType=='virtualMachines' && length(restrictions[?type=='Location'])==\`0\`].name" -o tsv)
  for VM_SIZE in Standard_B2als_v2 Standard_B2s_v2 Standard_B2s Standard_D2as_v5 Standard_D2s_v5 Standard_D2s_v3 ""; do
    grep -qx "$VM_SIZE" <<<"$VM_SIZES" && break
  done
  printf '%s\n' "LOCATION=$LOCATION" "VPN_CLIENT_CIDR=$VPN_CLIENT_CIDR" "VM_SIZE=$VM_SIZE"
}
```

`VM_SIZE`가 비어 있으면 이 구독이 해당 리전에서 쓸 수 있는 적합한 크기가 없는 것입니다. 다른 리전의 허브를 사용하거나 할당량을 요청하세요. 값이 있으면 같은 터미널에서 VM을 만듭니다. 캐시까지 암호화하려면 먼저 [선택: VM 캐시와 임시 디스크 암호화](#선택-vm-캐시와-임시-디스크-암호화)를 확인하세요:

```bash
{
  JUMPBOX_RG="rg-fdai-jumpbox"
  az group create --name "$JUMPBOX_RG" --location "$LOCATION" -o none

  # 공인 IP 없이, SSH 규칙도 아직 없이 생성
  VM_IP=$(az vm create \
    --resource-group "$JUMPBOX_RG" \
    --name vm-fdai-jumpbox \
    --location "$LOCATION" \
    --image Ubuntu2404 \
    --size "$VM_SIZE" \
    --subnet "$JUMPBOX_SUBNET_ID" \
    --public-ip-address "" \
    --nsg-rule NONE \
    --admin-username azureuser \
    --generate-ssh-keys \
    --query privateIpAddress -o tsv)

  # VPN 클라이언트에서 오는 SSH만 허용
  az network nsg rule create \
    --resource-group "$JUMPBOX_RG" \
    --nsg-name vm-fdai-jumpboxNSG \
    --name allow-ssh-from-vpn \
    --priority 1000 \
    --direction Inbound \
    --access Allow \
    --protocol Tcp \
    --source-address-prefixes "$VPN_CLIENT_CIDR" \
    --destination-port-ranges 22 \
    -o none

  echo "VM_IP=$VM_IP"
}
```

### 2. VPN으로 접속해 `fdai-hub` 설치

PC에서 VPN을 연결한 뒤, `8021` 포트 포워딩을 포함한 SSH 세션 하나를 엽니다:

```bash
VM_IP=$(az vm list-ip-addresses --resource-group rg-fdai-jumpbox --name vm-fdai-jumpbox --query "[0].virtualMachine.network.privateIpAddresses[0]" -o tsv)
ssh -o ExitOnForwardFailure=yes -L 127.0.0.1:8021:127.0.0.1:8021 "azureuser@$VM_IP"
```

1번에서 만든 VM이 아니라면 [포트 터널 연결](#3-운영자-pc에서-8021-포트-터널-연결)의 메뉴를 사용하세요. PC에서 `8021` 포트를 이미 사용 중이라면 `-L 127.0.0.1:18021:127.0.0.1:8021`처럼 다른 로컬 포트를 지정하고, 나중에 `http://127.0.0.1:18021/setup`을 여세요.

SSH 세션에서 [사전 도구를 설치](#선택-클린-linux-vm에-사전-도구-설치)하고, [`fdai-hub`를 설치](#1-linux-vm에-fdai-hub-설치-또는-저장소-클론)한 다음 `az login --use-device-code`를 실행합니다.

### 3. 사설망 옵션으로 `fdai-hub` 실행

둘 중 하나만 실행합니다. 허브를 경유하고 공인 IP를 만들지 않으려면:

```bash
FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start --lang ko --region koreacentral --runtime aca \
  --network-mode private-backends --egress-mode udr
```

아웃바운드 공인 IP 1개로 NAT 게이트웨이를 사용하려면(VPN 사용자가 Console에 접속하도록 마법사에서 허브 VNet도 선택하세요):

```bash
FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start --lang ko --region koreacentral --runtime aca \
  --network-mode private-backends --egress-mode nat
```

- AKS는 `--runtime aks`를 사용합니다. AKS API 서버까지 비공개로 만들려면 `--network-mode full-private`를 사용하세요.
- 허브 VNet과 다음 홉은 마법사 2단계의 목록에서 고릅니다. 값을 미리 지정하려면 `--hub-vnet-id`와 `--egress-next-hop-ip`를 사용하세요.

> **버전을 먼저 확인하세요:** 이전 버전은 이 옵션을 오류 없이 무시하며 공인 IP를 만들 수 있습니다. 진행하기 전에 마법사 2단계에서 사설 격리 모드를 선택했을 때 **아웃바운드 경로**가 표시되는지 확인하세요. 표시되지 않으면 중단하고 [`fdai-hub`를 업그레이드](#fdai-hub-자체-업그레이드)하세요.

PC에서 **`http://127.0.0.1:8021/setup`** 을 엽니다.

### 4. 네트워크 점검 및 배포

1. 2단계에서 **대상 구독**을 선택합니다. 허브 구독과 달라도 됩니다.
2. **네트워크 격리 및 Private Endpoint**에서 격리 모드와 아웃바운드 경로를 확인합니다.
3. **허브 VNet**과 **다음 홉**을 선택합니다. 마법사가 계정으로 볼 수 있는 구독을 검색하며, 맞는 후보가 하나뿐이면 미리 선택합니다. 허브가 목록에 없으면 허브의 `Reader` 권한을 받은 뒤 **다시 검색**을 누르거나 **직접 입력**을 선택하세요.
4. 피어링을 이미 만들었으면 **피어링**에서 선택합니다. 대상 구독과 리전에서 이 허브와 연결된 VNet이 목록에 나오며, 선택한 피어링의 VNet과 리소스 그룹에 FDAI를 설치합니다. 아직 만들지 않았으면 **새 피어링 만들기**를 그대로 두고 **FDAI 쪽 피어링 이름**과 **허브 쪽 피어링 이름**을 확인합니다. 두 이름은 VNet 이름으로 자동으로 채워지며(예: `vnet-fdai_to_vnet-hub`, `vnet-hub_to_vnet-fdai`), 직접 바꾸기 전까지는 VNet 이름을 바꾸면 함께 바뀝니다. 네트워크 담당자가 정한 규칙이 다르면 그 이름을 입력하세요. Azure에서는 피어링 이름을 바꿀 수 없습니다. 나중에 바꾸려면 양쪽 피어링을 모두 삭제한 뒤 직접 다시 만들거나, 새 이름을 입력하고 네트워크 테스트를 다시 실행하세요. 그동안 FDAI VNet과 허브의 연결이 끊기므로 FDAI를 사용하기 전에 하세요. 이후에 Lifecycle Hub를 다시 실행하면 이름이 아니라 연결된 VNet으로 피어링을 찾으므로 바뀐 이름의 피어링을 그대로 사용합니다. 피어링을 직접 만들 때는 양쪽 모두 **전달된 트래픽 허용**을 켜세요.
   준비해 둔 VNet에 설치하려면 그 VNet을 대상 리소스 그룹에 만들어 두세요. 그다음 **애플리케이션 서브넷**과 **Private Endpoint 서브넷**을 선택하거나, **새 서브넷 만들기**를 그대로 두어 VNet의 빈 대역을 사용합니다. 애플리케이션 서브넷은 Container Apps에서 `/27` 이상, AKS에서 `/25` 이상이어야 하고 다른 리소스가 쓰지 않아야 합니다. 그 서브넷의 라우팅 테이블은 그대로 두므로 `0.0.0.0/0`이 다음 홉으로 향해야 합니다. 드라이런과 배포가 첫 변경 전에 이 내용을 모두 확인합니다.
5. **허브 연결 확인**을 누릅니다. 허브, 피어링, 주소 대역, 다음 홉을 조회만 하며 리소스를 만들지 않습니다. 확인하는 동안 결과와 실행 중인 명령이 차례로 표시됩니다. 실패한 항목을 모두 해결한 뒤 진행하세요.
6. 3단계에서 설치, 설치 후 운영, 업데이트에 필요한 방화벽 요청을 한 번에 준비합니다.
   1. **연결할 기능 고르기**를 열고 Microsoft Teams, Slack, 텔레그램, 메일, 코드 저장소처럼 쓸 계획이 있는 기능을 고릅니다. 모든 설치에 필요한 주소에 더해, 고른 기능의 주소만 요청에 들어갑니다.
   2. **문서 내려받기**를 눌러 받은 문서를 네트워크 담당자에게 전달합니다. HTML 파일 하나에 아키텍처 다이어그램, 서브넷과 경로, 출발지·목적지·포트·이유를 적은 연결 목록, DNS 설정, Private Endpoint, 만들 리소스, 필요한 권한이 들어 있습니다. PDF가 필요하면 브라우저에서 인쇄하세요.
   3. 요청문만 보내려면 **방화벽 요청문 복사**를 누릅니다. 사용자 PC에서 콘솔로 가는 연결도 들어 있습니다. 정확한 주소는 설치한 뒤에 정해지므로 VNet 대역으로 적혀 있습니다.

   2단계에서 VNet 대역을 먼저 입력하세요. 대역을 자동으로 두면 요청문에 출발지를 적을 수 없습니다. 문서를 받지 않아도 배포할 수 있습니다.
7. **네트워크 테스트**에서 **테스트 시작**을 누릅니다(권장). 리소스 그룹, VNet, 피어링, 라우팅 테이블을 만든 뒤 VNet 안의 임시 컨테이너에서 필요한 모든 주소와 고른 기능의 주소에 접속해 봅니다. 기능의 주소는 그 기능에만 필요하므로 막혀 있으면 경고로 표시합니다. 와일드카드 주소는 시험할 수 없습니다. 허브를 쓰는 설치에서는 Hub를 실행한 컴퓨터에서 VNet의 TCP `443`에 닿는지도 확인하므로, 콘솔을 사용할 사람들과 같은 네트워크에서 실행하세요. 방화벽이 연결을 버리지 않고 거부 응답을 보내면 열린 것으로 보일 수 있습니다. 카드에 현재 단계가 표시되고, 주소별 결과도 나오는 대로 바로 표시됩니다. 연결하지 못한 주소가 있으면 그 아래에 **네트워크 담당자에게 전달할 상세 내용**이 나타납니다. **상세 내용 복사**를 눌러 네트워크 담당자에게 전달하세요. 시각, 출발지 대역, 다음 홉, 주소별 실패 단계, 피어링 상태, 방화벽 로그에서 확인할 내용이 들어 있습니다. 실제 배포는 이 네트워크를 그대로 사용합니다.
8. 필요하면 **드라이런 시작**을 누릅니다(선택). 만들 리소스를 Azure가 허용하는지 미리 물어보며, 아무것도 바꾸지 않고 문제를 한 번에 모두 보여 줍니다. 보통 1분 안에 끝나고 다음 항목을 확인합니다.
   - 만들 리소스마다 Azure Policy
   - Azure의 배포 검증을 통한 리전, 크기, 할당량
   - Azure 전역에서 고유해야 하는 이름(컨테이너 레지스트리, Key Vault, 스토리지 계정, PostgreSQL 서버)
   - 리전의 PostgreSQL과 AKS 노드 크기
   - 읽기 전용 잠금, 기존 프라이빗 DNS 영역, 릴리스와 이미지 서명, 이 컴퓨터의 도구

   배포도 같은 확인부터 시작하고, Azure가 거부할 내용이 있으면 아무것도 바꾸기 전에 멈춥니다. Azure 장애나 리소스를 만드는 동안 생기는 지연은 미리 알 수 없습니다. 결과가 잘못되었다면 Hub를 `FDAI_SKIP_PLAN_CHECK=1`로 실행해 이 확인 없이 배포할 수 있습니다.
9. **실제 배포**에서 **배포 시작**을 누르고 확인합니다. 구독 ID, 버전, 리전을 Release Hub에 보내지 않으려면 먼저 **이 설치를 Release Hub에 알리기**를 해제하세요.

네트워크 테스트와 드라이런은 모두 건너뛸 수 있습니다. 테스트를 통과하지 않고 배포하면 마법사가 한 번 더 확인하고, 배포가 설치하는 동안 주소를 함께 테스트합니다. Azure가 앱을 시작할 때 필요한 주소(`login.microsoftonline.com`, `mcr.microsoft.com`, AKS는 `management.azure.com`과 패키지 주소도 포함)가 막혀 있으면 최대 1시간 기다리고, 주소를 허용하면 스스로 이어서 진행합니다. 그 밖의 주소는 막혀 있어도 설치가 멈추지 않습니다. 허용할 때까지 어떤 기능이 동작하지 않는지 로그에 표시하며, 다시 설치할 필요는 없습니다. 방화벽 변경을 기다리는 동안 15분짜리 계획이 만료되면 **같은 값으로 계획 다시 만들기**를 눌러 같은 값으로 이어서 진행하세요. 새 경로는 적용되기까지 몇 분 걸릴 수 있어, 테스트는 필수 주소마다 최대 3분 동안 다시 시도합니다.

### 5. 결과 확인 및 Console 접속

Hub는 실행할 때마다 전체 출력을 홈 디렉터리의 `.fdai/install-logs`에 저장하고 최근 40번의 기록을 보관합니다. 로그 옆에는 보고서(`.report.md`)가 있습니다. 결과와 원인, 단계별 시간, 막힌 주소, 경고와 오류, 이번 실행에서 바로잡은 내용, 끝난 시점의 모든 리소스 상태가 들어 있습니다. 비밀번호, 토큰, 키는 지우고 저장합니다. 두 파일을 받으려면 **로그 보기**를 누른 뒤 **보고서 받기** 또는 **전체 로그 받기**를 누르세요.

설치를 복구하려면 같은 설치를 다시 실행하세요. 먼저 실행 중인 설치를 계획과 비교해 손으로 바꾼 내용을 알려 줍니다. 없어진 리소스, 공용 접속, 경로, 피어링, Private Endpoint, 중지된 앱, 공인 IP가 대상입니다. 항목마다 이번 실행에서 바로잡는지, 그대로 두는지, 직접 결정해야 해서 멈추는지 함께 표시합니다.

FDAI가 만든 리소스에 예상하지 않은 공인 IP가 있으면 배포가 실패로 끝납니다. 같은 리소스 그룹에 직접 만든 공인 IP는 그대로 두고 로그에 이름을 표시합니다. 직접 확인하려면 사용할 수 있는 모든 구독의 공인 IP를 조회하세요:

```bash
for SUBSCRIPTION in $(az account list --query "[?state=='Enabled'].id" -o tsv); do
  az network public-ip list --subscription "$SUBSCRIPTION" \
    --query "[].{name:name, group:resourceGroup, ip:ipAddress}" -o table
done
```

`udr`에서는 FDAI 리소스 그룹과 관리형 그룹(이름이 보통 ACA는 `ME_`, AKS는 `MC_`로 시작)에 속한 행이 없어야 합니다. `nat`에서는 FDAI 리소스 그룹에 속한 행이 1개입니다.

VPN이나 ExpressRoute로 연결된 사내망에서 마법사 4단계에 표시된 Console 주소를 엽니다. 4단계에는 주소의 **프라이빗 DNS 영역**도 표시되며, 공인 DNS에서는 이 주소가 조회되지 않습니다. VPN을 사용한다면, VPN 클라이언트는 연결할 때만 새 VNet의 경로를 받으므로, 설치가 끝나면 VPN을 한 번 다시 연결하세요.

VM의 관리 ID처럼 설치를 실행한 계정에 Microsoft Graph 권한이 없으면 4단계에 **콘솔 로그인 설정 마치기**도 표시됩니다. Entra 애플리케이션 관리자가 이 명령을 한 번 실행해야 합니다. 이 명령은 앱 등록에 리디렉션 주소와 역할, 첫 번째 Owner를 설정하며, 그 전에는 아무도 Console에 로그인할 수 없습니다.

> **AKS:** Console 서비스에는 내부 로드 밸런서 주소가 할당됩니다. 사용자가 브라우저로 접속하기 전에 Entra ID 로그인을 적용한 사내 HTTPS 인그레스로 게시하세요.

### 사설망 설치가 되지 않을 때

| 증상 | 원인 및 해결 |
|------|--------------|
| 점프박스 SSH 접속 시간 초과 | VPN이 연결되지 않았거나, VM의 보안 그룹이 VPN 클라이언트 대역의 `22`번 포트를 허용하지 않습니다. |
| `hub-vnet` 실패 | 로그인한 계정이 허브 VNet을 읽을 수 없거나 리소스 ID가 잘못되었습니다. 허브 VNet의 `Reader` 권한을 요청하세요. |
| `next-hop` 실패 | 입력한 IP가 Azure Firewall 또는 HA 포트 규칙이 있는 Standard 내부 로드 밸런서의 주소가 아닙니다. |
| `address-overlap` 실패 | FDAI VNet 대역이 허브, 허브의 피어 또는 VPN 클라이언트 대역과 겹칩니다. 2단계의 **네트워크** 그룹에서 다른 **FDAI VNet 대역**을 입력하세요. 선택한 허브나 그 피어가 쓰는 대역은 2단계가 미리 막고 빈 대역을 제안합니다. |
| `channel:` 항목이 `TCP 443`으로 실패 | 허브 방화벽이 항목 이름에 표시된 주소를 차단하거나, 새 VNet 대역의 주소 변환(SNAT) 또는 응답 경로가 없습니다. 방화벽 설정을 고친 뒤 다시 테스트하세요. |
| `channel:` 항목이 `TCP 연결은 되지만`, `TLS는 정상이지만` 또는 `TLS`로 실패 | `443`번 포트는 열려 있지만 경로의 장비가 HTTPS 연결을 막고 있습니다. 방화벽의 URL 필터나 애플리케이션 필터에서 주소를 허용하고, TLS 검사 대상에서 제외하고, 경로의 패킷 크기(MTU)를 확인하세요. |
| `channel:` 항목이 `DNS`로 실패 | 새 VNet에서 이름을 조회할 수 없습니다. VNet에 사용자 지정 DNS 서버를 쓰고 있다면, 그 서버가 VNet 대역에 응답하는지와 서버로 가는 `53`번 포트(UDP, TCP)가 열려 있는지 확인하세요. |
| PC에서 Console 이름을 찾지 못함 | VPN 클라이언트가 허브의 DNS 서버를 사용하지 않거나, 사설 DNS 영역이 허브 VNet에 연결되지 않았습니다. 연결 명령은 4단계에 표시됩니다. 사설 DNS 영역을 변경하고 허브 VNet에 연결할 권한이 있는 계정으로 실행하세요. |
| Console 로그인이 실패하거나 역할 없이 열림 | 앱 등록 설정이 끝나지 않았습니다. 4단계의 **콘솔 로그인 설정 마치기** 명령을 실행한 뒤 다시 로그인하세요. |
| 이름은 찾지만 화면이 열리지 않음 | PC가 새 VNet의 경로를 받도록 VPN을 다시 연결하세요. |

## 방법 3: Azure 상시 서비스로 Lifecycle Hub 운영하기

여러 FDAI 설치본의 서명된 채널 업그레이드, 롤백, 설정 차이 감시를 지속적으로 운영해야 한다면 일회성 로컬 실행 대신 관리형 상시 서비스로 배포하세요:

- **설치 마법사(`/setup`) 원클릭 배포 (가장 간편, 권장):** 방법 1 또는 방법 2로 **`/setup`** 을 연 뒤 2단계에서 **상시 Lifecycle Hub (ACA)** 를 선택하고 상태 저장소(**Azure Files 내구성 상태** 또는 **관리형 PostgreSQL Flexible Server**)를 골라 바로 배포합니다. **Contributor + Entra 담당자 2단계 핸드오프**를 기본 지원합니다(순수 `Contributor`로 FDAI 관리 콘솔을 배포할 때는 **Azure 구독 `Owner` 또는 `User Access Administrator`**의 1회성 RBAC 핸드오프가 추가로 필요합니다):
  1. **1단계 (Azure Contributor, Entra 권한 불필요):** Entra 항목을 비워 두고 배포하면 안전 잠금(fail-closed) 대기 상태로 Container App이 먼저 배포되고 정확한 HTTPS 주소가 발급됩니다.
     새 Hub는 서명이 확인된 최신 공개 Hub 이미지로 설치하고, 실행 중인 Hub는 쓰던 이미지를 유지합니다. 다른 이미지를 쓰려면 **상시 Hub 세부 설정**에서 다이제스트와 함께 입력하세요. 드라이런과 배포 시작 단계에서 FDAI 설치와 같은 내용을 Azure에 확인하고, Container Apps가 로그인 없이 이미지를 받을 수 있는지도 확인합니다. 거부될 내용이 있으면 아무것도 바꾸기 전에 멈춥니다.
     Hub는 `rg-fdai-hub-<리전>-<해시>`처럼 전용 이름을 쓰며, FDAI에 입력한 명명 규칙은 적용하지 않습니다. 리소스 그룹, VNet, Container App 이름은 직접 정할 수 있습니다. Hub가 쓸 이름이 이미 FDAI의 리소스이거나 FDAI가 설치된 리소스 그룹을 고르면, 드라이런과 배포가 아무것도 바꾸기 전에 멈춥니다. 이미 실행 중인 Hub에는 영향이 없습니다.
     Azure는 삭제된 Hub의 Key Vault를 최대 90일 동안 보관합니다. 리소스 그룹, 리전, 볼트 이름이 같으면 새 Hub가 그 볼트를 복구해 씁니다. 리소스 그룹이나 리전이 다르면 드라이런에서 그 이름을 언제까지 쓸 수 없는지 알려 줍니다.
  2. **2단계 (Entra 운영자 인증 핸드오프):** 4단계 화면에서 자동 생성된 **SPA Redirect URI** 또는 **Entra 담당자 CLI** 명령을 복사해 Entra 담당자에게 전달한 뒤, 발급받은 Tenant ID와 App Client ID를 입력하고 **Entra 운영자 인증 연결**을 누르면 완료됩니다(또는 `scripts/deployment/azure/deploy-lifecycle-hub-azure.sh --bind-entra-only` 실행).
- **엔터프라이즈 Terraform IaC 배포:** 사내 표준상 검토된 Terraform 상태 파일, 커스텀 도메인, 또는 서명된 TUF 카탈로그 자동 채택 정책이 필요한 경우 [infra/lifecycle-hub/README.md](../../infra/lifecycle-hub/README.md)를 사용합니다.
- **고객사 전용 Linux VM (`systemd`):** `fdai-hub`를 `127.0.0.1:8021`로 연결한 `systemd` 서비스로 구동하고, 앞단에 사내 HTTPS 리버스 프록시(Nginx 또는 Caddy)와 원격 Entra ID 운영자 인증(`FDAI_ENTRA_TENANT_ID`, `FDAI_HUB_REMOTE_ORIGIN` 또는 `FDAI_LIFECYCLE_HUB_REMOTE_ORIGIN`, `FDAI_HUB_SPA_CLIENT_ID` 또는 `FDAI_API_AUDIENCE`, `FDAI_HUB_OPERATOR_SCOPE`, `FDAI_HUB_OPERATOR_IDS`)을 구성합니다.

## 4단계 설치 마법사 (`/setup`) 진행 순서

1. **1단계 - Azure 연결:** Hub를 실행하는 컴퓨터에서 `az login`으로 로그인한 계정이 하나뿐이면, 마법사가 그 로그인이 유효한지 확인해 자동으로 연결하고 2단계로 넘어갑니다. 2단계에는 연결된 계정과 **다른 계정으로 로그인** 버튼이 표시됩니다. 계정이 여러 개면 하나를 선택합니다. 유효한 로그인이 없으면 **Azure 로그인**을 클릭합니다.
2. **2단계 - 설치 대상 및 리소스 명명 규칙 선택:**
   - **대상 구독**을 선택합니다. 기본값은 현재 Azure CLI 구독입니다.
   - 배포할 대상(**FDAI 관리 콘솔** 또는 **상시 Lifecycle Hub (ACA)**)을 선택합니다.
   - 런타임(**ACA** 또는 **AKS**)과 동일 리전 저장소(**자체 호스팅 PostgreSQL 16** / **Azure Files 내구성 상태** 또는 **관리형 PostgreSQL Flexible Server**)를 선택합니다.
   - 네트워크 격리 모드를 선택합니다. 기본값은 **백엔드 Private Endpoint**이며, 콘솔은 VPN, Bastion 또는 피어링된 VNet에서만 열립니다. 인터넷에서 열리는 콘솔이 필요하거나, 이미 공개로 설치한 환경을 다시 설치한다면 **공개**를 선택하세요. 설치된 환경의 모드는 바꿀 수 없습니다. 사설 모드에는 아웃바운드 경로도 필요합니다. [공인 IP 없이 사설망에 설치하기](#공인-ip-없이-사설망에-설치하기)를 참고하세요.
   - 같은 **네트워크** 그룹에서 FDAI VNet의 이름과 대역을 정합니다. 사설 모드에서는 두 칸이 항상 보이며, 대역을 비워 두면 설치할 때 빈 /24 대역을 자동으로 할당합니다. 사내망에서 쓰는 대역은 Azure에서 알 수 없으므로 허브 연결 확인에는 주의로 표시됩니다. 공개 모드에서는 기본값을 한 줄로 보여 주고 필요할 때 펼칠 수 있습니다.
   - **읽기 권한을 부여할 범위**를 선택합니다. 관리 그룹(기본값: 루트), 설치 구독만, 선택한 리소스 그룹 중 하나입니다. FDAI가 읽을 수 있는 최대 범위이며, 실제로 관제할 대상은 설치 후 콘솔의 **설정** > **관제 범위**에서 고릅니다. 역할을 부여할 수 없는 계정이어도 설치는 계속되고 관리자가 실행할 명령을 보여 줍니다.
   - 콘솔 배포 시 **조직(Prefix) · 리소스 명명 규칙** 카드에서 **기본 CAF**, **조직 표준**, 또는 **커스텀 템플릿**을 선택해 생성 전 리소스 이름을 검증합니다. 조직 규칙을 쓰면 같은 카드에서 서브넷, Private Endpoint, Private Service 연결, 스토리지 계정의 약어를 바로 바꿀 수 있습니다(예: `snet` 대신 `sbn`). 나머지 약어는 **전체 약어 보기**에 있습니다. 이름 하나에서 약어를 바꾸면 같은 종류의 이름에 모두 적용할지 마법사가 묻습니다. 상시 Lifecycle Hub 배포 시에는 필요에 따라 **상시 Hub 세부 설정**을 열어 Container App 이름, 이미지, 또는 인라인 Entra 운영자 인증을 지정할 수 있습니다.
   - **전역 고유** 표시가 있는 이름(컨테이너 레지스트리, Key Vault, 스토리지 계정, PostgreSQL 서버)은 쓸 수 있는지 마법사가 Azure에 확인합니다. 다른 Azure 사용자, 다른 리소스 그룹, 삭제된 Key Vault가 이미 쓰는 이름이면 이유를 보여 주고, 이름을 바꿀 때까지 계획을 만들지 않습니다. Azure에서 확인하지 못하면 그대로 계속할 수 있습니다.
   - 마지막 계획에 쓴 이름과 지역은 `~/.config/fdai/setup-names.json`에 저장되며, Hub를 재설치해도 다시 채워집니다. **기본값으로 되돌리기**를 누르면 지워집니다. 구독, 네트워크 대역 같은 다른 설정은 여기에 저장하지 않습니다.
   - 리소스 태그나 릴리스 버전 같은 나머지 설정에는 바로 쓸 수 있는 기본값이 있습니다. 바꿀 때만 **선택 항목**을 펼치세요.
3. **3단계 - 계획 검토 및 실행:** 계획 다이제스트에 잠긴 정확한 리소스 이름 목록을 검토합니다. 배포 전에 두 가지를 확인할 수 있습니다. 사설망의 **네트워크 테스트**는 권장 사항이고, **드라이런**은 Azure를 바꾸지 않는 선택 사항입니다(Azure Policy 필수 태그·허용 값·허용 리전·Public Network Access 충돌이 감지되면 초기화 없이 인라인으로 수정 후 재검증 가능). 이후 **실제 배포**에서 **배포 시작**을 누릅니다. 이 버튼은 Hub를 `FDAI_BOOTSTRAP_EXECUTE=1`로 실행했을 때 쓸 수 있습니다. 콘솔 로그인용 Entra 앱처럼 **참고사항**으로 표시된 항목은 설치 시작을 막지 않습니다. 계정으로 앱을 등록할 수 없으면 나머지 설치를 끝내고 4단계에서 Entra 관리자가 실행할 명령을 보여 줍니다.
   - 설치 중에는 지금 진행 중인 단계, 남은 시간, 단계별 소요 시간, 실시간 로그를 보여 줍니다. 브라우저 창은 닫아도 되지만 Hub 프로그램은 켜 두세요. **설치 중단**은 한 번 더 확인한 뒤 멈춥니다. 지금까지 만든 Azure 리소스는 남고 비용도 계속 발생합니다.
   - 단계가 실패하면 카드 하나에 원인, Azure 오류 원문, **N단계부터 다시 시작** 버튼이 나옵니다. 완료된 단계는 확인만 하고 건너뜁니다. 저장된 상태 점검, **설정 초기화**, 진단은 **다른 방법**에 있습니다.
    - `udr`이나 `nat` 설치가 막힌 주소 때문에 실패했을 수 있으면 그 카드 아래에 **네트워크 다시 테스트** 버튼이 나옵니다. 시작하기 전에 한 번 확인하고, 약 2~5분 걸리며, 설치 기록과 다시 시작할 단계는 그대로 남습니다. 막힌 주소를 방화벽에서 허용하고 다시 테스트한 뒤 설치를 다시 시작하세요. 테스트 없이 바로 다시 시작해도 됩니다. 할당량, 정책, 권한 때문에 실패했거나 직접 설치를 중단했을 때는 이 버튼이 나오지 않습니다.
   - 관리자 작업이 필요하면 전달할 명령을 보여 줍니다. 관리자가 명령을 실행한 뒤 **확인하고 이어서 설치**를 누릅니다.
4. **4단계 - 설치 완료:** 첫 관리자에게 Owner 역할을 주는 것처럼 남은 일을 순서대로 보여 주고, 검증된 HTTPS 주소(FDAI Console 또는 상시 Lifecycle Hub)를 엽니다. 단계별 시간과 로그는 **설치 기록**에 남습니다. 인라인 Entra 인증 없이 배포한 상시 Lifecycle Hub라면 이 화면에서 바로 **2단계: Entra 운영자 인증 핸드오프**를 마무리할 수 있습니다.

> **주의 (콘솔 허용 IP):** 새 사설망 설치에는 공개 인그레스가 없으므로 허용 IP를 사용하지 않습니다. 공개 인그레스를 쓰는 콘솔이라면 2단계의 **콘솔 HTTPS 허용 IP CIDR**은 엄격한 IP 제한이 꼭 필요한 경우가 아니면 **비워 두는 것을 권장**합니다(콘솔은 이미 Microsoft Entra ID Easy Auth로 보호됩니다). 입력할 경우 반드시 **접속할 브라우저/사내 공인 출구 IP**를 입력해야 하며, Azure Jumpbox VM의 공인/사설 IP나 VNet CIDR(`10.x`, `172.16-31.x`, `192.168.x`)을 입력하면 일반 브라우저 접속 시 HTTP 403 `RBAC: access denied` 오류가 발생합니다.

## 아래 명령을 실행할 설치 환경 선택

다음 절의 명령은 `$FDAI_RG`와 `$CONSOLE_APP`을 사용합니다. 새 터미널마다 이 블록을 한 번 실행하세요. 블록 전체를 한 번에 붙여넣으세요. 번호 메뉴가 나오면 번호를 입력하고 Enter를 누릅니다.

```bash
{
  IFS=$'\n'
  echo "구독:"
  select FDAI_SUBSCRIPTION in $(az account list --query "[?state=='Enabled'].name" -o tsv); do [ -n "$FDAI_SUBSCRIPTION" ] && break; done
  az account set --subscription "$FDAI_SUBSCRIPTION"
  echo "FDAI 리소스 그룹:"
  select FDAI_RG in $(az group list --tag fdai:managed-by=fdai-lifecycle-hub --query "[].name" -o tsv | grep -Ev '^(ME|MC)_'); do [ -n "$FDAI_RG" ] && break; done
  unset IFS
  CONSOLE_APP=$(az containerapp list --resource-group "$FDAI_RG" --query "[?tags.\"fdai:component\"=='console'].name | [0]" -o tsv 2>/dev/null)
  printf '%s\n' "FDAI_RG=$FDAI_RG" "CONSOLE_APP=$CONSOLE_APP"
}
```

## 콘솔 로그인용 클라이언트 시크릿 새로 만들기

Azure Container Apps에 설치한 콘솔은 로그인에 클라이언트 시크릿을 사용하며, 이 시크릿은 만든 날부터 1년 뒤 만료됩니다. 만료되면 아무도 로그인할 수 없습니다. 만료 30일 전부터 업데이트할 때 경고가 나옵니다. 새로 만들려면 [설치 환경을 선택](#아래-명령을-실행할-설치-환경-선택)한 뒤, 로그인용 앱의 소유자나 Entra 애플리케이션 관리자 계정으로 이 블록을 실행하세요. 이 계정에는 Key Vault의 `Key Vault Secrets Officer`와 리소스 그룹의 `Contributor`도 필요합니다. Key Vault가 공개 접속을 막고 있으면 사설망에 연결된 컴퓨터에서 실행하세요.

```bash
{
  APP_ID=$(az containerapp auth show -g "$FDAI_RG" -n "$CONSOLE_APP" --query identityProviders.azureActiveDirectory.registration.clientId -o tsv)
  SECRET_URL=$(az containerapp show -g "$FDAI_RG" -n "$CONSOLE_APP" --query "properties.configuration.secrets[?name=='microsoft-provider-authentication-secret'].keyVaultUrl | [0]" -o tsv)
  IDENTITY=$(az containerapp show -g "$FDAI_RG" -n "$CONSOLE_APP" --query "properties.configuration.secrets[?name=='microsoft-provider-authentication-secret'].identity | [0]" -o tsv)
  VAULT=${SECRET_URL#https://}; VAULT=${VAULT%%.*}
  SECRET_NAME=${SECRET_URL##*/secrets/}; SECRET_NAME=${SECRET_NAME%%/*}
  (umask 077; az ad app credential reset --id "$APP_ID" --append --display-name fdai-console --years 1 --query password -o tsv | tr -d '\r\n' > fdai-secret.txt)
  [ -s fdai-secret.txt ] && az keyvault secret set --vault-name "$VAULT" --name "$SECRET_NAME" --file fdai-secret.txt -o none &&
    az containerapp secret set -g "$FDAI_RG" -n "$CONSOLE_APP" --secrets "microsoft-provider-authentication-secret=keyvaultref:$SECRET_URL,identityref:$IDENTITY" -o none &&
    az containerapp revision restart -g "$FDAI_RG" -n "$CONSOLE_APP" --revision "$(az containerapp show -g "$FDAI_RG" -n "$CONSOLE_APP" --query properties.latestReadyRevisionName -o tsv)"
  rm -f fdai-secret.txt
}
```

이전 시크릿은 원래 만료일까지 유효하므로 로그인이 끊기지 않습니다. AKS 설치는 자체 인그레스를 사용하므로 이 시크릿이 없습니다.

## 문제 해결 (Troubleshooting)

### 설치 완료 후 콘솔 접속 시 `RBAC: access denied` (HTTP 403)가 표시되는 경우

Azure Container Apps에서 `RBAC: access denied`는 Entra ID나 Azure RBAC 권한 오류가 아니라 **Envoy 인그레스 IP 허용 목록 필터**(`ipSecurityRestrictions`)가 클라이언트 IP를 차단할 때 반환하는 메시지입니다. 주로 `콘솔 HTTPS 허용 IP CIDR`에 Jumpbox VM IP 등 브라우저 공인 출구 IP와 다른 `/32` 주소가 설정된 경우 발생합니다:

먼저 [설치 환경을 선택](#아래-명령을-실행할-설치-환경-선택)한 뒤 현재 규칙을 확인합니다:

```bash
az containerapp ingress access-restriction list -g "$FDAI_RG" -n "$CONSOLE_APP" -o table
```

그다음 한 가지 방법만 실행합니다. 방법 A(권장)는 Entra ID 로그인 보호만으로 충분할 때 IP 제한을 제거합니다:

```bash
az containerapp ingress access-restriction remove -g "$FDAI_RG" -n "$CONSOLE_APP" --rule-name allow-cidr-1
```

방법 B는 IP 제한을 유지하고 브라우저의 공인 IP를 추가합니다:

```bash
read -rp "브라우저에서 https://ifconfig.me 를 열어 확인한 공인 IP: " BROWSER_IP && \
az containerapp ingress access-restriction set -g "$FDAI_RG" -n "$CONSOLE_APP" \
  --rule-name allow-office --ip-address "$BROWSER_IP/32" --action Allow
```

### Hub 재시작 후 설치 마법사에 "이전 배포가 아직 실행 중입니다"가 표시되는 경우

배포 스크립트가 실행되는 동안 `fdai-hub`가 재시작되면 스크립트는 계속 실행되고, 설치 마법사는 해당 실행을 `still_running`으로 표시합니다. 같은 리소스 그룹에 배포 스크립트 두 개가 동시에 실행되지 않도록, 해당 프로세스가 끝날 때까지 이어서 설치하거나 설정을 초기화할 수 없습니다.

1. 스크립트가 끝날 때까지 기다리거나(**상태 새로 고침** 후 이어서 설치할 수 있다는 안내가 나옵니다),
2. **남은 배포 중지**를 누르고 `STOP`을 입력해 확인합니다. Hub는 `SIGTERM`을 보내고 짧은 유예 시간 후 `SIGKILL`을 보냅니다.
3. **중단할 때 만들던 리소스**를 펼쳐 확인합니다. 진행 중이던 단계, 해당 단계에서 생성 중이었을 가능성이 있는 Azure 리소스, 리소스 그룹이 표시됩니다. 약 1분 기다린 뒤 리소스 그룹의 **배포 / 활동 로그**를 확인하고 **이어서 설치**를 누르세요.

다른 Lifecycle Hub 프로세스가 체크포인트를 보유 중이라는 안내(`bootstrap_checkpoint_locked`)가 표시되면 해당 Hub를 사용하거나 먼저 종료하세요. 이 화면에서는 중지할 수 없습니다.

### 실패 분류 `transient_in_progress`

Azure가 이전 작업(`AnotherOperationInProgress`, `DeploymentActive`, `ServerBusy` 또는 요청 제한)을 아직 처리 중입니다. 계획 자체에는 문제가 없습니다. 2~5분 기다린 뒤 **N단계부터 다시 시작**을 누르세요. 동시에 두 번째 배포를 시작하지 마세요.

### 설치 환경 키 교체 또는 해제 (Approver)

**설치 현황** > 해당 설치 환경 > **관리** 탭을 엽니다. 두 작업 모두 **Approver** 역할이 필요하며(`403`이면 "Approver 역할이 필요합니다"로 표시) 감사 로그에 기록됩니다.

- **설치 키 교체:** 새 Ed25519 공개 키(base64, 32바이트), 새 키 서명, 교체 메시지(도메인 `fdai.hub.installation-key-rotation.v1`)에 대한 현재 키 서명을 붙여 넣습니다. 현재 키를 분실했다면 **브레이크글래스**를 선택하고 10자 이상의 사유를 입력하세요. 확인을 위해 `rotate key <installation-id>`(또는 `rotate key <installation-id> break-glass`)를 입력합니다.
- **설치 환경 해제:** 사유를 입력하고 `decommission <installation-id>`를 입력합니다. 열린 계획은 대체(무효화)되고 설치 환경은 더 이상 보고를 받지 않습니다. Azure 리소스는 삭제되지 않습니다.

### 로컬 로그인 감사 신원

로컬 Hub 운영자가 브라우저 MSAL(PKCE) 흐름으로 로그인했지만 활성 Azure CLI 프로필로 해당 계정을 검증할 수 없으면, 감사 로그에 인증 방식 `entra-msal-pkce-client-asserted`로 기록됩니다. Azure CLI로 검증된 세션으로 기록하려면 같은 계정으로 `az login`하세요.

## 배포 완료 후 `hub.msfdai.com` 최신 버전으로 콘솔 업데이트

Lifecycle Hub로 FDAI 관리 콘솔(ACA 또는 AKS)을 배포한 뒤에는 단일 바이너리 `fdai-hub`,
저장소 스크립트, 또는 Lifecycle Hub 웹 UI를 사용해 `https://hub.msfdai.com`의 최신 게시(미회수)
릴리스로 직접 업데이트할 수 있습니다.

### Release Hub 서명 공개 키

업데이트 도구는 Release Hub 카탈로그의 Ed25519 서명을 검증하며 **실패 시 차단(fail-closed)**
방식으로 동작합니다. `https://hub.msfdai.com`의 공개 키는 `fdai-hub`와 업데이트 스크립트에 들어
있으므로 키를 입력하거나 만들 필요가 없습니다.

다른 Release Hub를 쓰거나, `hub.msfdai.com`이 새 서명 키를 공지했는데 `fdai-hub`가 그보다 오래된
경우에만 키가 필요합니다. `--hub-public-key <path-or-base64>`를 지정하거나
`FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64`를 export하세요. 직접 지정한 키가 기본으로 들어 있는 키보다
우선합니다. 다른 Release Hub의 키가 없으면 스크립트는 `Release Hub Ed25519 public key is required`
메시지를 출력하고 Azure를 변경하기 전에 종료 코드 `2`로 종료합니다.

Release Hub는 `GET /v1/catalog/public-key`에서 공개 키를 JSON으로 제공합니다. 응답에는 `key_id`,
`algorithm`(`Ed25519`), `public_key_b64`(32바이트 원시 키의 base64), `public_key_pem`이 포함됩니다.

```bash
# Fetch the Release Hub public key (base64 form for --hub-public-key)
curl --proto '=https' --tlsv1.2 -fsSL https://hub.msfdai.com/v1/catalog/public-key \
  | jq -r '.key_id, .public_key_b64'

# Export it for update-console
export FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64="$(curl --proto '=https' --tlsv1.2 -fsSL \
  https://hub.msfdai.com/v1/catalog/public-key | jq -r '.public_key_b64')"

# Or save the PEM form to a file (also accepted by --hub-public-key and by the installer --public-key)
curl --proto '=https' --tlsv1.2 -fsSL https://hub.msfdai.com/v1/catalog/public-key \
  | jq -r '.public_key_pem' > release-hub-ed25519.pem
```

신뢰하려는 원본에서 키를 직접 받아오는 방식은 최초 사용 시 신뢰(trust-on-first-use)에 해당합니다.
출력된 `key_id`를 FDAI 릴리스 담당자가 별도 경로로 전달한 값과 비교하고, 업데이트할 때마다 다시
받지 말고 한 번 고정(pin)해서 사용하세요.

`--allow-unsigned`(또는 `FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1`)는 서명 검증을 건너뛰고 서명되지
않은 `/v1/catalog/export`를 읽습니다. **실습(lab) 환경에서만** 사용하고, 고객 또는 운영 설치에는
절대 사용하지 마세요.

### 이미 설치된 FDAI 연결

1. 첫 화면에서 **찾아서 연결**을 누르거나 **Deploy** > **이미 설치된 FDAI 연결**을 엽니다.
2. Hub가 구독을 검색해 찾은 FDAI의 버전과 Console을 목록으로 보여 줍니다. 목록의 FDAI는 모두 연결되어
   **설치 현황**에 계속 표시됩니다. 이름을 정하거나 명령을 실행할 필요가 없습니다.
3. 목록에 없으면 **목록에 없나요? 리소스 그룹 직접 입력**을 누릅니다.

**에이전트로 중앙 관리 (선택)**은 Lifecycle Agent가 있는 설치 환경을, 에이전트가 접속할 수 있는 HTTPS 주소의
Hub에 연결할 때 씁니다. 여기에 나오는 명령은 설치된 에이전트 안에서 연결 요청을 보내므로, 요청에 에이전트의
키가 담깁니다. 그다음 **클러스터 연결 승인** 화면에서 키 ID를 비교하고 요청을 승인합니다.

### 업데이트할 때 데이터베이스 처리

새 버전은 데이터베이스 구조를 바꿀 수 있습니다. 업데이트는 앱을 교체하기 전에 다음을 확인합니다.

| 확인 | 문제가 있을 때 |
|------|----------------|
| **순서:** 건너뛴 버전까지 포함해 아직 적용하지 않은 모든 변경 | 순서대로 적용합니다. 이미 적용한 변경은 반복하지 않습니다. |
| **공간:** 데이터 크기, 남은 공간, 변경에 필요한 공간 | 업데이트를 멈춥니다. Azure Database for PostgreSQL은 버튼 한 번으로 디스크를 늘릴 수 있습니다. |
| **데이터:** 저장된 데이터로 변경을 시험하고 되돌립니다 | 업데이트를 멈추고 데이터가 어긋난 표와 규칙을 알려 줍니다. 아주 큰 표의 변경은 시험하지 않습니다. 시험하면 표가 두 번 멈추기 때문입니다. |
| **삭제:** 새 버전이 지우는 표, 열, 행과 이전 버전이 아직 쓰는 항목 | 동의할 때까지 업데이트를 멈춥니다. |

멈추면 아무것도 바뀌지 않고 FDAI는 계속 실행됩니다. 공간을 만들려고 데이터를 지우는 일은 없습니다.

- **큰 표:** 데이터가 많으면 변경에 몇 시간이 걸릴 수 있습니다. 화면에 몇 건을 마쳤는지와 그동안 쓰기가 멈추는
  표가 나옵니다. 각 변경은 전부 적용되거나 전혀 적용되지 않습니다.
- **중단:** 업데이트를 다시 시작하면 마지막으로 마친 변경 다음부터 이어집니다. 앱은 모든 변경이 끝난 뒤에
  교체하므로 그때까지 이전 버전이 계속 실행됩니다.
- **점검의 한계:** 점검한 뒤에도 데이터는 계속 쌓이므로, 업데이트는 바꾸기 직전에 다시 확인합니다.

업데이트를 결정하기 전에 데이터베이스를 확인하려면 업데이트 화면에서 **데이터베이스까지 점검**을 누르거나
다음을 실행합니다.

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --dry-run --check-database
```

이 점검은 이미지 하나를 레지스트리로 복사하고 작업 하나를 실행한 뒤 그 작업을 지웁니다. 일반 점검은 둘 다 하지 않습니다.

### 데이터베이스 백업과 복원

따로 준비할 것은 없습니다. 업데이트는 바꾸기 직전에 데이터베이스 사본을 만들고 끝까지 읽어 확인합니다. 이 사본이
되돌림 지점입니다. Azure Database for PostgreSQL은 자동으로 백업되므로 업데이트 직전 시각이 되돌림 지점이 됩니다.
업데이트가 끝나면 화면에 업데이트 전후로 센 기록 수와 되돌리는 방법이 나옵니다. [업데이트 롤백](#업데이트-롤백)을
참고하세요.

볼륨에 백업할 공간이 부족하면 업데이트는 바꾸기 전에 멈추고, 다음 중 하나를 고르게 합니다.

- **볼륨 늘리기:** 늘린 뒤 다시 점검합니다. Azure Container Apps에서는 볼륨이 파일 공유입니다. 더 큰 크기를 GiB로
  지정합니다. `az storage share-rm update -g "$FDAI_RG" --storage-account <계정> -n <공유> --quota <GiB>`. AKS에서는
  스토리지 클래스가 허용하면 `fdai-postgres`의 볼륨 클레임을 늘립니다.
- **백업 없이 계속하기:** 화면에서 고르거나 `--without-database-backup`을 씁니다. 이 경우 데이터베이스를 업데이트
  전으로 되돌릴 수 없습니다. 저장된 데이터를 지우는 업데이트는 백업 없이 실행되지 않습니다.

백업은 데이터베이스 볼륨에 `fdai-pre-update.dump`로 남고, 다음 백업이 이 파일을 덮어씁니다. 볼륨 자체가
삭제되면 백업도 함께 사라집니다. 직접 백업하려면 업데이트 화면의 **데이터베이스**
카드에서 명령을 복사합니다. Azure Container Apps에서는 PC나 VM에서 다음을 실행해도 됩니다. 이 백업은
`fdai-manual.dump`로 남고 업데이트가 덮어쓰지 않습니다.

```bash
{
echo "데이터베이스 컨테이너:"
select DB_APP in $(az containerapp list --resource-group "$FDAI_RG" --query "[?contains(properties.template.containers[0].image, 'pgvector')].name" -o tsv); do [ -n "$DB_APP" ] && break; done
DB_USER=$(az containerapp show --resource-group "$FDAI_RG" --name "$DB_APP" --query "properties.template.containers[0].env[?name=='POSTGRES_USER'].value | [0]" -o tsv)
DB_NAME=$(az containerapp show --resource-group "$FDAI_RG" --name "$DB_APP" --query "properties.template.containers[0].env[?name=='POSTGRES_DB'].value | [0]" -o tsv)
az containerapp exec --resource-group "$FDAI_RG" --name "$DB_APP" \
  --command "pg_dump -U $DB_USER -d $DB_NAME -Fc -f /var/lib/postgresql/data/fdai-manual.dump"
}
```

업데이트의 되돌림 지점으로 돌아가려면 업데이트 화면이나 `--return-data`를 씁니다. 그것으로 부족할 때만 직접 만든 파일을
복원합니다. 먼저 별도의 데이터베이스에 복원합니다. FDAI에는 영향이 없고, 파일이 온전한지 확인할 수 있습니다.

```bash
in_db() { az containerapp exec --resource-group "$FDAI_RG" --name "$DB_APP" --command "$1"; }
DUMP=/var/lib/postgresql/data/fdai-manual.dump
# 데이터를 한 벌 더 담을 빈 공간이 필요합니다
in_db "createdb -U $DB_USER fdai_restore_check"
in_db "pg_restore -U $DB_USER -d fdai_restore_check --no-owner $DUMP"
```

오류 없이 끝났을 때만 계속합니다. Core, Operator, Console 앱을 중지해 새로 쓰는 것이 없게 한 뒤 데이터베이스를
바꿉니다. 백업 뒤에 저장된 내용은 사라집니다.

```bash
in_db "dropdb -U $DB_USER --force $DB_NAME"
in_db "createdb -U $DB_USER $DB_NAME"
in_db "pg_restore -U $DB_USER -d $DB_NAME --no-owner $DUMP"
in_db "dropdb -U $DB_USER fdai_restore_check"
```

그다음 백업과 맞는 버전으로 앱을 시작합니다.

`--pre-migration-dump`는 백업을 실행한 PC에 저장하지만, 그 PC에서 데이터베이스에 접속할 수 있을 때만
동작합니다.

### 복원 훈련

Azure Database for PostgreSQL의 백업으로 FDAI를 되살릴 수 있는지, 얼마나 걸리는지 확인합니다. Azure가 최신 백업을
임시 서버에 복원하고, 작업 하나가 전부 읽은 뒤 서버를 지웁니다. FDAI는 계속 실행되고, 쓰고 있는 데이터베이스는
읽기만 합니다.

1. 업데이트 화면에서 FDAI를 고르고 **복원 훈련**의 **비용과 시간 먼저 보기**를 누릅니다. 아직 아무것도 만들지 않습니다.
2. 비용, 시간, 만들 서버를 확인하고 **복원 훈련 시작**을 누릅니다.
3. Hub를 켜 둡니다. 브라우저는 닫아도 됩니다. **멈추기**를 눌러도 서버를 지운 뒤에 끝납니다.
4. 결과를 Console의 **설정** > **시스템 상태 진단** > **백업과 복원**에 기록합니다.

훈련 중에 컴퓨터가 꺼졌다면 Hub를 다시 실행하세요. Hub가 임시 서버를 스스로 지우고, Azure가 삭제를 확인할 때까지
화면에 표시합니다. 훈련하려면 데이터베이스에 비공개 주소가 있어야 합니다. 설치 안에서 실행하는 데이터베이스는 Azure
백업이 없으므로 `--return-data --dry-run`으로 사본을 시험합니다.

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --restore-drill plan
```

`plan` 대신 `run`을 쓰면 훈련을 시작하고, `clean`을 쓰면 중단된 훈련이 남긴 것을 지웁니다.

### CLI로 업데이트 (`fdai-hub update-console`)

먼저 [설치 환경을 선택](#아래-명령을-실행할-설치-환경-선택)하세요.

먼저 드라이런을 실행합니다. 설치 환경을 바꾸지 않고 현재 버전과 최신 릴리스를 비교합니다. 앱의 네트워크까지
시험하려면 `--check-pull`을 추가하세요([드라이런이 실제로 해 보는 것](#드라이런이-실제로-해-보는-것) 참고):

```bash
fdai-hub update-console --resource-group "$FDAI_RG" \
  --hub-public-key "$FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64" --dry-run --check-pull
```

전체 업데이트를 **실제로 적용**합니다(DB 마이그레이션, core, operator, console-v1 순서):

```bash
fdai-hub update-console --resource-group "$FDAI_RG" \
  --hub-public-key "$FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64" --yes
```

한 구성 요소만 **실제로 업데이트**합니다(예: `console-v1`):

```bash
fdai-hub update-console --resource-group "$FDAI_RG" \
  --hub-public-key ./release-hub-ed25519.pem --only console-v1 --yes
```

고객 ACR로 가져오지 않고 원본 레지스트리에서 익명으로 받아 **실제로 업데이트**합니다:

```bash
fdai-hub update-console --resource-group "$FDAI_RG" \
  --hub-public-key ./release-hub-ed25519.pem --direct-pull --yes
```

저장소 체크아웃에서는 `scripts/deployment/azure/update-console-azure.sh`가 동일한 플래그를
지원합니다. 스크립트는 `fdai-hub` 도우미로 서명된 카탈로그를 검증하므로, 스크립트를 직접 실행할 때는
`fdai-hub`가 `PATH`에 있어야 합니다(또는 `FDAI_ENROLLMENT_HELPER` 지정). 그렇지 않으면 서명되지 않은
카탈로그로 대체하지 않고 실행을 거부합니다. `fdai-hub update-console`은 자기 자신을 도우미로
지정합니다.

### `update-console` 플래그

| 플래그 | 기본값 | 설명 |
|--------|--------|------|
| `--resource-group`, `-g` | 필수 | FDAI Console 설치가 있는 기존 리소스 그룹. |
| `--hub-public-key <path-or-base64>` | `FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64` | Release Hub Ed25519 키(base64, 원시 키 파일 또는 PEM 파일). `https://hub.msfdai.com`의 키는 기본으로 들어 있으며, 다른 Release Hub는 `--allow-unsigned`가 아니면 필수. |
| `--allow-unsigned` | 꺼짐 | 실습 전용: 카탈로그 서명 검증을 건너뛰고, 올바른 서명이 없는 이미지도 허용. |
| `--subscription`, `-s` | 현재 `az` 구독 | 모든 ARM 조회/변경을 이 구독으로 한정합니다. Azure CLI 전역 기본 구독은 바꾸지 않습니다. |
| `--runtime`, `-r` | `auto` | `auto`, `aca`, `aks` 중 하나. `auto`는 설치된 런타임을 자동 감지합니다. |
| `--hub-url` | `FDAI_RELEASE_HUB_URL` 또는 `https://hub.msfdai.com` | Release Hub HTTPS 원본. |
| `--channel` | `FDAI_RELEASE_CHANNEL` 또는 `RELEASE` | `RELEASE`, `RELEASE_CANDIDATE`, `DEV`, `all`. `DEV`는 `--allow-dev`도 필요합니다. |
| `--version` | 최신 적격 릴리스 | 대상 릴리스(정규 SemVer, 예: `0.5.7`). |
| `--only <list>` | 전체 컴포넌트 | `core-control-plane`, `operator-service`, `console-v1` 중 쉼표로 구분한 일부. 항상 core -> operator -> console 순서로 적용됩니다. |
| `--acr-name <name>` | 자동 감지 | digest 고정 이미지를 가져올 대상 고객 ACR(소문자 영숫자 5-50자). 자동 감지를 대신합니다. |
| `--direct-pull` | 꺼짐 | 고객 ACR로 import하지 않고 원본 레지스트리에서 익명으로 pull합니다. |
| `--skip-migrations` | 꺼짐 | `fdai-pg-migrator` DB 마이그레이션 단계를 건너뜁니다. |
| `--skip-observer-access` | 꺼짐 | 부족한 읽기 전용 신원과 역할 할당을 만들지 않습니다. [모든 구독 관측](azure-console-deployment-ko.md#모든-구독-관측)을 참고하세요. |
| `--no-verify-live` | 꺼짐 | 배포 후 ACA 콘솔의 외부 HTTPS `/healthz`, `/readyz` 확인을 건너뜁니다. ARM 재조회 검증은 계속 수행합니다. |
| `--allow-rollback` | 꺼짐 | 현재보다 오래된 대상 릴리스(다운그레이드)를 허용합니다. |
| `--override-lifecycle-agent` | 꺼짐 | Lifecycle Agent가 관리하는 리소스 그룹이어도 계속 진행합니다. |
| `--accept-network-changes` | 꺼짐 | 마지막 실행이 기록한 피어링, 경로 또는 프라이빗 엔드포인트가 없어도 계속합니다. 네트워크를 일부러 바꿨을 때만 사용하세요. |
| `--dry-run` | 꺼짐 | 업데이트 계획만 출력하고 Azure를 변경하지 않은 채 종료합니다. |
| `--check-database` | 꺼짐 | `--dry-run`과 함께 사용: 저장된 데이터로 데이터베이스 변경까지 시험하고 되돌립니다. 실제 업데이트는 항상 이 확인을 합니다. |
| `--accept-database-changes` | 꺼짐 | 점검에 나온 저장된 데이터를 새 버전이 지우는 것에 동의합니다. |
| `--without-database-backup` | 꺼짐 | 설치 안의 데이터베이스 볼륨에 백업할 공간이 없어도 바꿉니다. 이 옵션이 없으면 업데이트가 멈춥니다. 저장된 데이터를 지우는 업데이트에는 적용되지 않습니다. |
| `--rollback <스냅샷>` | | 이 스냅샷의 업데이트 전 버전으로 되돌립니다. |
| `--return-data` | 꺼짐 | `--rollback`과 함께 쓰면 저장된 데이터도 되돌립니다. `--dry-run`을 더하면 빠지는 기록만 셉니다. |
| `--undo-return-data` | 꺼짐 | `--rollback`과 함께 쓰면 `--return-data`가 바꾼 데이터를 다시 가져옵니다. |
| `--restore-drill` | 꺼짐 | `plan`은 비용과 시간을 보여 주고, `run`은 백업을 임시 서버에 복원해 읽은 뒤 지우며, `clean`은 남은 것을 지웁니다. 업데이트는 하지 않습니다. |
| `--grow-database-disk <GiB>` | 꺼짐 | 바꾸기 전에 Azure Database for PostgreSQL의 디스크를 늘립니다. 다시 줄일 수 없고 비용이 늘어납니다. |
| `--edition <lite\|standard\|enterprise>` | 설치된 에디션 | 업데이트하면서 에디션을 바꿉니다. 에디션은 Console에 보이는 메뉴를 정합니다. 데이터를 지우거나 Azure 리소스를 추가하지 않습니다. 이미 최신 버전이어도 바꿀 수 있습니다. |
| `--yes`, `-y` | 꺼짐 | 확인 질문을 생략합니다. 비대화형 셸에서는 필수입니다(없으면 종료 코드 `2`). |

기타 플래그: `--allow-dev`, `--ca-console-name`, `--ca-operator-name`, `--ca-core-name`,
`--aks-cluster`, `--k8s-namespace`(기본값 `fdai`). 전체 사용법은 `fdai-hub update-console --help`로
확인하세요. 종료 코드: `0` 성공, 변경 없음 또는 dry-run, `1` 업데이트 실패(자동 롤백 후), `2` 잘못된
입력, 공개 키 누락 또는 `--yes` 없는 비대화형 실행, `3` `--allow-rollback` 없는 다운그레이드,
Lifecycle Agent 감지, 업데이트를 실패하게 만들 직접 변경 또는 변경할 준비가 되지 않은 데이터베이스.

### 웹에서 업데이트: 직접 업데이트 패널

1. 첫 화면에서 **업데이트할 FDAI 고르기**를 누르거나 **Deploy** > **기존 FDAI 업데이트**를 엽니다.
2. **업데이트할 FDAI 선택**의 목록에서 하나를 고릅니다. 화면을 열면 Hub가 구독에서 ACA와 AKS 설치를
   찾으며, 처음에는 15초쯤 걸립니다. 설치가 하나뿐이면 자동으로 선택됩니다. 계정이 여러 구독을 쓸 수
   있으면 찾을 구독을 고릅니다. FDAI를 고르면 구독 이름, 현재 버전과 새 버전, 네트워크, 설치된
   리소스의 구성도가 나옵니다.
   목록에 없으면 **목록에 없나요? 리소스 그룹 직접 입력**을 누릅니다. AKS 설치는 클러스터에
   `fdai:component=aks-runtime` 태그가 있을 때만 목록에 나옵니다. 이 태그는 설치 프로그램이 붙입니다.
3. 에디션도 바꾸려면 **에디션**에서 고릅니다. 고르지 않으면 설치된 에디션을 그대로 둡니다. Standard와 Enterprise는
   메뉴를 더 보여 주지만, 활성화하기 전에는 FDAI가 관찰만 하고 모든 화면에 그 안내가 나옵니다. `--rollback`은 에디션을
   되돌리지 않으므로, 되돌리려면 여기에서 이전 에디션을 고릅니다.
4. **점검 시작**을 누릅니다. 점검은 약 2분 걸리며 아무것도 바꾸지 않습니다. 다른 버전이나 채널,
   일부 앱만 업데이트하려면 먼저 **버전과 옵션**을 엽니다.
5. **데이터베이스**에서 데이터베이스까지 점검했는지 확인합니다. 데이터가 많거나 여러 버전을 건너뛰었다면 먼저
   **데이터베이스까지 점검**을 누릅니다. 막는 것이 있으면 원인과 다음에 할 일(예: 디스크 늘리기)이 나옵니다.
   누군가 데이터베이스를 중지했다면 켜는 명령이 나옵니다. 업데이트도 중지된 앱을 데이터베이스부터 자동으로 켭니다.
6. 구성도에서 교체할 앱을 확인하고 **업데이트 시작**을 누릅니다. 업데이트는 점검한 내용 그대로
   실행됩니다. DB 마이그레이션 건너뛰기, 이전 버전 허용, 디스크 늘리기, 삭제 동의, 백업 없이 계속하기처럼 위험한 옵션을 켰을 때만 확인을 위해
   리소스 그룹 이름을 입력합니다.
7. 진행 화면에는 현재 단계, 남은 시간, 앱별 상태, 실시간 로그가 나옵니다. 창을 닫아도 업데이트는
   계속되지만 Hub 프로그램은 켜 두어야 합니다. 끝나면 **Console 열기**를 누릅니다.

웹 UI에서 실제 업데이트를 실행하려면 `fdai-hub`를 `FDAI_BOOTSTRAP_EXECUTE=1`로 시작해야 합니다
(예: `FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start`). 이 설정이 없으면 점검만 할 수 있으며, 화면에는
업데이트 버튼 대신 **명령 복사**가 나옵니다.

- **멈추기:** 현재 단계 이름을 보여 주며 확인을 요청합니다. 데이터베이스를 바꾸는 동안에는 멈출 수
  없습니다.
- **차단된 주소:** 주소에 연결하지 못해 실패하면 열어야 하는 주소와, PC와 Azure 중 어디에서 허용해야
  하는지 보여 줍니다. **네트워크 담당자에게 보낼 내용 복사**로 요청 내용을 복사할 수 있습니다.
- **상태 조회:** Hub에 연결할 수 없으면 조회 간격을 점차 늘리고, 연결이 복구될 때까지 패널에
  상태를 확인할 수 없게 된 시각을 표시합니다.
- **409 `catalog_trust_not_configured`:** Hub가 `hub.msfdai.com`이 아닌 Release Hub에 연결되어 있고
  그 공개 키가 없습니다. 한 번만 등록하면 됩니다. **Release Hub · 신뢰**를 열어 표시된 키 ID를 Release Hub의 신뢰 화면과 대조하고,
  **검토용으로 입력란 채우기**를 누른 뒤 사유를 적고 **서명 공개 키 승인 및 등록**을 누르세요. CLI에서는
  `--hub-public-key`로 지정합니다. v0.2.49보다 오래된 Hub는 키가 들어 있지 않아 `hub.msfdai.com`에서도
  이 오류를 냅니다. 이때는 다음 절처럼 Hub를 새로 받으세요.

### 방화벽(UDR) 뒤의 FDAI 업데이트

Hub가 v0.2.49보다 오래됐으면 먼저 교체합니다. 실행 중인 Hub를 종료하고 그 자리에 최신 Hub를 설치한 뒤,
같은 컴퓨터에서 같은 사용자로, **처음 실행했던 폴더에서** 시작하세요. Hub는 상태, 서명 키, 업데이트 보고서를
그 폴더의 `.fdai/`에 저장합니다. 다른 폴더에서 시작하면 이전 기록 없이 시작합니다. `~/.fdai`에는 이미지
스냅샷과 설치 진행 기록만 있습니다. 폴더를 모르면 `find ~ -name lifecycle-hub-state.json 2>/dev/null`을
실행하세요. 나온 `.fdai/`가 들어 있는 폴더가 처음 실행한 폴더입니다. `FDAI_LIFECYCLE_HUB_STATE_PATH`를
지정했다면 폴더 대신 같은 값을 다시 지정하세요.

```bash
curl -fsSL https://hub.msfdai.com/install | sh -s -- --tool fdai-hub --dir "$HOME/.local/bin"
fdai-hub --version
FDAI_BOOTSTRAP_EXECUTE=1 fdai-hub start --lang ko
```

업데이트에는 시리얼 키도 Release Hub 키도 필요하지 않습니다. 나가는 TCP 443으로 다음 주소가 필요합니다.

| 출발지 | 주소 | 용도 |
|--------|------|------|
| FDAI 네트워크 (방화벽) | `login.microsoftonline.com` | Azure가 이미지를 받기 전에 관리 ID로 로그인 |
| FDAI 네트워크 (방화벽) | `mcr.microsoft.com`, `*.data.mcr.microsoft.com` | Container Apps 플랫폼의 Microsoft 기본 이미지 |
| Hub를 실행하는 컴퓨터 | `hub.msfdai.com` | 릴리스 목록과 서명 |
| Hub를 실행하는 컴퓨터 | `login.microsoftonline.com`, `management.azure.com`, `graph.microsoft.com` | Azure CLI |
| Hub를 실행하는 컴퓨터와 FDAI 네트워크 | `*.hcp.<region>.azmk8s.io` | AKS만 해당: 클러스터의 API 서버 |
| Hub를 실행하는 컴퓨터 | 로그에 원본으로 표시되는 레지스트리(`<name>.azurecr.io`)와 그 데이터 주소(`<name>.<region>.data.azurecr.io`) | 이미지 서명. 막혀 있으면 경고만 하고 계속합니다 |

이미지는 Azure가 레지스트리 사이에서 직접 복사하므로 FDAI 네트워크에는 Release Hub나 그 레지스트리의
주소가 필요하지 않습니다. Console의 기능에는 업데이트보다 많은 주소가 필요할 수 있습니다.

방화벽이 `login.microsoftonline.com`을 막으면 업데이트는 앱을 교체하기 전에 멈추고 화면에 이 주소를
보여 줍니다. 앱을 교체하는 도중에 막히면 Azure가 포기하기까지 약 20분이 걸릴 수 있습니다. 그동안 앱은
이전 버전으로 계속 실행됩니다.

### 직접 바꾼 항목

업데이트가 성공하면 이미지, 설정 이름, 실행 개수, 앱과 리소스 그룹의 태그, 네트워크 상태를 기록해 둡니다. 기록에는 이름과
지문만 들어가며 설정값은 들어가지 않습니다. 다음 업데이트는 설치 환경을 이 기록과 비교하고, 무엇이든
바꾸기 전에 차이를 계획에 보여 줍니다.

| 판단 | 의미 | 예 |
|------|------|----|
| 유지 | 바꾼 그대로 둡니다. | 추가한 설정, 바꾼 실행 개수, 태그 |
| 교체 | 새 버전이 이 값을 다시 정합니다. | 직접 바꾼 이미지 |
| 다시 시작 | 중지된 것을 업데이트가 다시 시작합니다. | 중지된 앱 또는 리비전 |
| 멈춤 | 업데이트가 실패할 상황이므로 아무것도 바꾸기 전에 끝내고 고치는 명령을 보여 줍니다. | 삭제된 피어링, 경로 또는 프라이빗 엔드포인트 |

기록이 없는 설치 환경은 첫 업데이트에서 기록이 없다고 알려 줍니다. 그 업데이트가 기록을 남기므로 다음
업데이트부터 찾을 수 있습니다. 네트워크를 일부러 바꿨다면 **버전과 옵션**에서 **네트워크가 바뀌었어도
계속**을 켜거나 `--accept-network-changes`를 지정하세요.

### 드라이런이 실제로 해 보는 것

설치와 업데이트는 모두 **드라이런**으로 시작합니다. 드라이런은 설치 환경을 실제로 바꾸지 않고 미리 확인하는
단계입니다. 설정만 읽어서는 방화벽이 꺼져 있는지 알 수 없으므로, 웹에서 시작한 업데이트 드라이런은 실제
업데이트가 지나갈 길도 직접 시험합니다.

| 확인 | 방법 |
|------|------|
| 방화벽 장비 | 앱의 트래픽이 연결된 네트워크의 주소로 나가면 그 주소를 쓰는 가상 머신이나 Azure Firewall을 찾습니다. 꺼져 있으면 아무것도 바꾸기 전에 멈추고 켜는 명령을 보여 줍니다. |
| 로그인과 Azure 연결 | 앱과 같은 네트워크, 같은 관리 ID로 `caj-fdai-update-pull`이라는 임시 작업을 실행합니다. 현재 Console 이미지를 받고 Azure 로그인 주소와 관리 주소에 여섯 번씩 연결합니다. |
| 새 이미지 | 실제 업데이트는 데이터베이스를 바꾸기 전에 새 이미지를 모두 Azure에 확인합니다. |

임시 작업은 확인이 끝나면 바로 삭제합니다. 화면에는 다음 중 하나가 나옵니다.

- **확인됨:** 모든 시도가 성공했습니다.
- **가끔 끊김:** 일부 시도가 실패했습니다. 업데이트도 같은 이유로 실패할 수 있으니 방화벽을 먼저 살펴보세요.
- **막힌 주소 있음:** 이미지는 받았지만 어떤 주소에는 한 번도 연결하지 못했습니다. 업데이트할 수 있지만 그 주소가
  필요한 기능은 동작하지 않으니, 그 주소로 가는 TCP 443 허용을 요청하세요.
- **실패:** Azure가 이미지를 받지 못했습니다. 막힌 주소와 방화벽을 알려 줍니다.
- **확인 못 함:** 시험하지 못했으며 이유를 함께 보여 줍니다. 통과로 치지 않습니다. AKS이거나 현재 이미지를 작업으로
  실행할 수 없는 설치 환경도 이 결과가 나옵니다.

### 업데이트 보고서 읽기

웹에서 시작한 드라이런과 실제 업데이트는 매번 Hub 상태 파일 옆의 `update-logs/`에 보고서와 전체 로그를
저장합니다. 보고서에는 버전, 선택한 옵션, 단계별 시간, 경고, 직접 바꾼 항목, 앱별 최종 상태, 실패 원인이
있습니다. **보고서 내려받기**와 **전체 로그 내려받기**로 받을 수 있으며, Hub를 다시 시작한 뒤에도 받을 수
있습니다. Hub를 실행하는 사용자만 파일을 읽을 수 있고, 비밀은 지워지며, 최근 40번의 실행을 보관합니다.

### 업데이트 롤백

새 버전의 앱이 시작되지 않으면 업데이트가 스스로 이전 버전으로 되돌립니다. 저장된 데이터는 그대로 남습니다.

성공한 업데이트를 되돌리려면 해당 설치의 업데이트 화면에서 **되돌리기** 카드를 사용합니다.

| 선택 | 하는 일 | 사용할 때 |
|------|---------|-----------|
| **이전 버전으로 되돌리기** | 앱을 이전 버전으로 시작합니다. 저장된 기록은 모두 남습니다. | 새 버전이 맞지 않을 때 |
| **저장된 데이터까지 되돌리기** | 되돌림 지점 뒤에 새로 생긴 기록을 먼저 세어 보여 줍니다. 동의하면 데이터도 되돌립니다. | 업데이트 뒤 데이터 자체가 잘못됐을 때 |
| **나중 데이터 다시 쓰기** | 두 번째 선택을 취소합니다. | 데이터까지 되돌린 뒤 빠진 기록이 필요할 때 |

데이터까지 되돌리면 그 뒤에 기존 기록을 고친 내용도 되돌아가며, 이 수정은 세어 보여 주는 수에 들어가지 않습니다. 바뀐
데이터는 다음 업데이트 전까지 데이터베이스에 남으므로 데이터를 한 벌 더 담을 빈 공간이 필요합니다. 다음 업데이트는 되돌림
지점을 새로 만듭니다.

Azure Database for PostgreSQL에서는 Azure가 먼저 백업을 임시 서버에 복원합니다. 10분에서 몇 시간까지 걸릴 수
있습니다. 데이터는 임시 서버에서 기존 서버로 복사하며, 기존 서버의 이름과 주소는 그대로입니다. 임시 서버는 끝나면
지우고, 실패해도 지웁니다. 임시 서버가 있는 동안 Azure 비용이 발생합니다. Azure가 그 시각의 백업을 보관하는 동안 되돌릴 수
있습니다.

업데이트 기록은 업데이트를 실행한 컴퓨터의 `~/.fdai/update-snapshots/`에 저장되므로 카드는 그 컴퓨터에서만
나옵니다. 터미널에서는 먼저 업데이트를 고릅니다.

```bash
select SNAPSHOT in $(ls ~/.fdai/update-snapshots/); do [ -n "$SNAPSHOT" ] && break; done
```

앱만 되돌리려면 다음을 실행합니다.

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --rollback "$SNAPSHOT"
```

아무것도 바꾸지 않고 빠지는 기록만 세려면 다음을 실행합니다.

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --rollback "$SNAPSHOT" --return-data --dry-run
```

데이터까지 되돌리려면 다음을 실행합니다.

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --rollback "$SNAPSHOT" --return-data
```

나중 데이터를 다시 가져오려면 다음을 실행합니다.

```bash
fdai-hub update-console --resource-group "$FDAI_RG" --rollback "$SNAPSHOT" --undo-return-data
```

### 이전 릴리스로 다운그레이드

업데이트 도구는 현재보다 오래된 대상 릴리스를 거부합니다(종료 코드 `3`). 의도적으로
다운그레이드하려면 버전을 지정하고 `--allow-rollback`을 함께 전달하세요.

```bash
{
read -rp "되돌릴 이전 버전(예: 0.6.0): " OLDER_VERSION
fdai-hub update-console --resource-group "$FDAI_RG" \
  --hub-public-key "$FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64" \
  --version "$OLDER_VERSION" --allow-rollback --dry-run
}
```

드라이런 결과를 검토한 뒤 `--dry-run` 대신 `--yes`로 다시 실행합니다.

### 업데이트 문제 해결

| 증상 | 원인 및 해결 |
|------|--------------|
| 종료 코드 `2`: `Release Hub Ed25519 public key is required` | 서명 키가 없습니다. `--hub-public-key`를 지정하거나 `FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64`를 export하세요([Release Hub 서명 공개 키](#release-hub-서명-공개-키) 참고). |
| `live_execute_not_enabled` (HTTP 403) | 웹 UI 실제 업데이트에는 `FDAI_BOOTSTRAP_EXECUTE=1`로 시작한 `fdai-hub`가 필요합니다. 다시 시작하거나 반환된 CLI 명령을 실행하세요. |
| `catalog_trust_not_configured` (HTTP 409) | Hub에 카탈로그 신뢰/공개 키가 설정되지 않았습니다. Release Hub 연결 / 카탈로그 신뢰에서 설정하거나 CLI에서 `--hub-public-key`를 사용하세요. |
| `Lifecycle Agent detected` (종료 코드 `3`) | Lifecycle Agent가 이 리소스 그룹을 조정(reconcile)하고 있어 수동 업데이트를 덮어쓸 수 있습니다. Lifecycle Hub로 릴리스를 실제 적용으로 전환하거나, 수동 업데이트가 의도된 경우 `--override-lifecycle-agent`를 지정하세요. |
| `update_guard_blocked` (종료 코드 `3`): 직접 바꾼 항목 때문에 업데이트가 실패할 상황 | 아무것도 바꾸지 않았습니다. 계획에 나온 고치는 명령을 실행한 뒤 드라이런을 다시 시작하세요. [직접 바꾼 항목](#직접-바꾼-항목)을 참고하세요. |
| `update_guard_blocked` (종료 코드 `3`): 방화벽이 꺼져 있음 | 앱의 트래픽이 꺼진 장비로 나가고 있습니다. 야간 자동 종료가 흔한 원인입니다. 화면에 나온 명령으로 켠 뒤 드라이런을 다시 시작하세요. |
| `WebhookValidationTimeout` | Azure가 제한 시간 안에 새 이미지를 확인하지 못했습니다. 방화벽이 꺼져 있거나 레지스트리 또는 로그인 주소를 막는 경우가 대부분입니다. 네트워크까지 확인하는 드라이런이 막힌 주소를 알려 줍니다. |
| `update_guard_blocked` (종료 코드 `3`): `The database was not changed` | 데이터베이스가 준비되지 않았습니다. 변경이나 백업에 쓸 공간 부족, 새 규칙에 맞지 않는 데이터, 동의가 필요한 삭제, 아직 실행 중인 변경이 원인입니다. 화면과 로그에 원인이 나옵니다. [업데이트할 때 데이터베이스 처리](#업데이트할-때-데이터베이스-처리)를 참고하세요. |
| `transient_in_progress`, `update_already_running` 또는 "another operation in progress" | 다른 업데이트나 Azure 작업이 아직 실행 중입니다. 해당 작업이 끝날 때까지 기다린 뒤(패널의 실행 중 작업 또는 `az containerapp revision list`로 확인) 업데이트를 재개하거나 다시 시도하세요. |

## `fdai-hub` 자체 업그레이드

`fdai-hub`에는 자체 업데이트 명령이 없습니다. 설치 스크립트를 다시 실행하면 바이너리를 제자리에서
교체합니다. 설치는 원자적으로 이루어지며 모든 바이너리의 SHA-256을 검증합니다.

```bash
curl -fsSL https://hub.msfdai.com/install | sh -s -- --tool fdai-hub --dir "$HOME/.local/bin"
command -v fdai-hub
```

실행 중인 `fdai-hub start` 프로세스를 먼저 중지하고, 업그레이드 후 다시 시작하세요. 소스 체크아웃을
사용하는 경우 `git pull` 후 `make lifecycle-hub-up`을 다시 실행합니다.

### 실행 전 설치 스크립트 검증

설치 스크립트(`/install`, `/install.sh`로도 제공)는 셸 스크립트이며, Release Hub는 스크립트 자체에
대한 별도 체크섬을 게시하지 않습니다. 내려받아 내용을 확인한 뒤 실행하는 방식을 권장합니다.

```bash
curl --proto '=https' --tlsv1.2 -fsSL https://hub.msfdai.com/install -o fdai-install.sh
less fdai-install.sh

# Optional: also verify the Ed25519 signature of the download manifest
curl --proto '=https' --tlsv1.2 -fsSL https://hub.msfdai.com/v1/catalog/public-key \
  | jq -r '.public_key_pem' > release-hub-ed25519.pem
sh fdai-install.sh --tool fdai-hub --dir "$HOME/.local/bin" --public-key release-hub-ed25519.pem
```

설치 스크립트는 바이너리마다 `X-FDAI-SHA256` 응답 헤더를 `/v1/downloads/checksums.txt` 및 내려받은
파일의 SHA-256과 비교하고, `--public-key`를 지정하면 서명된 `/v1/downloads/manifest.sig`도
검증합니다. 바이너리를 직접 검증하려면 다음과 같이 합니다.

```bash
TARGET=linux-x86_64   # or linux-aarch64, darwin-x86_64, darwin-aarch64
curl --proto '=https' --tlsv1.2 -fsSL https://hub.msfdai.com/v1/downloads/checksums.txt -o checksums.txt
curl --proto '=https' --tlsv1.2 -fsSL "https://hub.msfdai.com/v1/downloads/fdai-hub/${TARGET}" -o fdai-hub
grep " fdai-hub-${TARGET}\$" checksums.txt
sha256sum fdai-hub
```

## 제거 및 정리

```bash
# 1. Stop fdai-hub, then remove the binary
rm -f "$HOME/.local/bin/fdai-hub"

# 2. Remove local Hub state (bootstrap checkpoint, update snapshots)
rm -rf "$HOME/.fdai"            # or "$XDG_STATE_HOME/fdai" when XDG_STATE_HOME is set

# 3. Remove the Hub state and signing key in the directory where you ran `fdai-hub start`
rm -rf ./.fdai                  # lifecycle-hub-state.json, lifecycle-hub-ed25519.pkcs8

# 4. Optional: forget the names and region that a later installation fills in again
rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/fdai/setup-names.json"
```

`FDAI_LIFECYCLE_HUB_STATE_PATH`와 `FDAI_LIFECYCLE_HUB_KEY_FILE`로 상태 파일과 키 파일 위치를 바꿨다면
해당 파일도 삭제하세요. 상태 파일 위치를 직접 정했다면 `setup-names.json`은 상태 파일과 같은 폴더에 있습니다.

Azure에 배포한 FDAI Console을 제거하려면 해당 리소스 그룹을 삭제합니다.

먼저 [설치 환경을 선택](#아래-명령을-실행할-설치-환경-선택)하세요.

```bash
# 삭제될 리소스를 보여 준 뒤 확인을 요청
az resource list --resource-group "$FDAI_RG" --query "[].{type:type, name:name}" -o table
az group delete --name "$FDAI_RG"
```

> **경고:** `az group delete`는 PostgreSQL 데이터베이스와 데이터, Key Vault 비밀, ACR 이미지를 포함해
> 그룹 안의 **모든** 리소스를 영구 삭제합니다. 그룹에 FDAI 리소스만 있는지, 필요한 백업이 있는지
> 먼저 확인하세요. Azure는 삭제된 Key Vault를 7일 동안 보관합니다. 리소스 그룹, 리전, 볼트 이름을
> 똑같이 지정해 다시 설치하면 그 볼트와 비밀을 복구해 사용합니다. 자세한 내용은
> [Key Vault에 저장하는 애플리케이션 비밀](azure-console-deployment-ko.md#key-vault에-저장하는-애플리케이션-비밀)을 참고하세요.

## 주요 옵션 및 환경 변수

| 환경 변수 또는 플래그 | 기본값 | 설명 |
|-----------------------|--------|------|
| `FDAI_BOOTSTRAP_EXECUTE=1` | 미설정 (Dry-run 전용) | 3단계에서 **실제 Azure에 배포** 실행 옵션을 활성화합니다. |
| `--region` / `FDAI_BOOTSTRAP_REGION` | `koreacentral` | 기본 Azure 리전 (예: `koreacentral`, `eastus2`). |
| `--lang` / `FDAI_BOOTSTRAP_LANG` | `en` | 초기 UI 언어 (`en` 또는 `ko`). |
| `--runtime` / `FDAI_BOOTSTRAP_RUNTIME` | `aca` | 초기 컴퓨트 런타임 (`aca` 또는 `aks`). |
| `--network-mode` | `private-backends` | 네트워크 격리: `public`, `private-backends`, `full-private`. |
| `--egress-mode` | 없음 | 사설망의 아웃바운드 경로: `udr` 또는 `nat`. 새 사설망 설치에 필수입니다. |
| `--hub-vnet-id` | 없음 | 허브 VNet 리소스 ID. 마법사 2단계에서 선택해도 됩니다. `udr` 계획에는 필요하고 `nat`에서는 선택 사항입니다. |
| `--egress-next-hop-ip` | 없음 | `udr`에 사용할 허브 로드 밸런서 또는 방화벽의 사설 IP. 마법사 2단계에서 선택해도 됩니다. |
| `--resource-group` | 자동 생성 | 설치 대상 리소스 그룹. |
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
