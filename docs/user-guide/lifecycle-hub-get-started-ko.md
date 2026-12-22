---
title: Lifecycle Hub 시작하기
description: 로컬 PC, SSH/Bastion 터널을 통한 Azure Linux VM, 또는 Azure 상시 서비스로 FDAI Lifecycle Hub를 설치하고 실행합니다.
translation_of: lifecycle-hub-get-started.md
translation_source_sha: 2e3417e0b46df1f4189ff3711099b272db43585e
translation_revised: 2026-12-22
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

- **클라우드 네이티브 Azure 배포 (권장):** [infra/lifecycle-hub/README.md](../../infra/lifecycle-hub/README.md)의 Terraform 구성을 사용해 전용 PostgreSQL, Entra ID 인증(`operator_auth`), HTTPS 커스텀 도메인, 풀 전용 서명 카탈로그 동기화를 갖춘 `fdai-hub`를 배포합니다.
- **고객사 전용 Linux VM (`systemd`):** `fdai-hub`를 `127.0.0.1:8021`로 바인딩한 `systemd` 서비스로 구동하고, 앞단에 사내 HTTPS 리버스 프록시(Nginx 또는 Caddy)와 Entra ID 인증(`FDAI_ENTRA_TENANT_ID`, `FDAI_HUB_REMOTE_ORIGIN`)을 구성합니다.

## 4단계 설치 마법사 (`/setup`) 진행 순서

1. **1단계 - Azure 연결:** **현재 구독 새로 고침** (또는 **Azure 로그인**)을 클릭해 활성 Azure CLI 구독을 연결합니다.
2. **2단계 - 설치 대상 및 리소스 명명 규칙 선택:**
   - 런타임(**ACA** 또는 **AKS**)과 동일 리전 데이터베이스(**자체 호스팅 PostgreSQL 16** 또는 **관리형 PostgreSQL Flexible Server**)를 선택합니다.
   - **조직(Prefix) · 리소스 명명 규칙** 카드에서 **기본 CAF**, **조직 표준**(`acme` 같은 조직 코드, 시스템 코드, 선택 환경 코드 입력), 또는 **커스텀 템플릿**(`{org}`, `{system}`, `{system_short}`, `{env}`, `{region}`, `{type}`, `{role}`, `{mgmt}`, `{zone}`, `{index}`, `{uniq}` 토큰 조합 및 JSON 프로필 내보내기/불러오기)을 선택합니다.
   - 자동 생성된 **설치 리소스 그룹**과 **대상 가상 네트워크(VNet)**를 확인하고, 전체 리소스 이름 미리보기 표를 열어 생성될 모든 리소스(ACA+자체 호스팅 PG 20종 또는 AKS+관리형 PG 11종)의 이름, 길이 제한, ARM 규칙 검증 결과를 확인하거나 개별 수정합니다.
3. **3단계 - 계획 검토 및 실행:** 계획 다이제스트에 잠긴 정확한 리소스 이름 목록을 검토합니다. 먼저 **드라이런 검증**으로 Azure 변경 없이 점검한 뒤, `FDAI_BOOTSTRAP_EXECUTE=1` 모드에서 **실제 Azure에 배포**를 실행합니다.
4. **4단계 - 설치 완료:** 검증된 HTTPS FDAI Console 주소를 복사하거나 바로 엽니다.

## 주요 옵션 및 환경 변수

| 환경 변수 또는 플래그 | 기본값 | 설명 |
|-----------------------|--------|------|
| `FDAI_BOOTSTRAP_EXECUTE=1` | 미설정 (Dry-run 전용) | 3단계에서 **실제 Azure에 배포** 실행 옵션을 활성화합니다. |
| `--region` / `FDAI_BOOTSTRAP_REGION` | `westus3` | 기본 Azure 리전 (예: `koreacentral`, `eastus2`). |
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
