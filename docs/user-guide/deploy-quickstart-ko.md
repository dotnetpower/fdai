---
title: 배포 빠른 시작
description: 서명된 Release Hub 이미지 또는 명시적 소스 빌드로 FDAI를 Azure에 배포합니다.
translation_of: deploy-quickstart.md
translation_source_sha: 6816a8c67940b4d435a4974b83c0d20600554a7b
translation_revised: 2026-12-27
---

# 배포 빠른 시작

한 번의 대화형 Azure 로그인 뒤 복제한 저장소에서 FDAI를 자신의 Azure 구독에 배포할 수 있습니다.
명령은 기본적으로 `https://hub.msfdai.com`의 최신 서명된 Release를 검증하고 사전 빌드 이미지를
배포합니다. Release 공개키가 필요하지만 비공개 서명 키나 GitHub 설정은 필요하지 않습니다.
`--source .`을 사용하면 복제한 저장소에서 이미지를 빌드하므로 Hub와 게시된 Release가 필요하지
않습니다.

두 경로 모두 같은 배포 스크립트
[`deploy-console-azure.sh`](azure-console-deployment-ko.md)를 실행합니다.

## 배포 경로 선택

| 환경 | 시작 방법 | 필요한 것 |
|------|-----------|-----------|
| 연결된 환경의 복제 후 배포 | `az login` 뒤 복제한 저장소에서 `scripts/deployment/azure/fdai-up.sh --hub-public-key <trusted-public.pem> --region <region>` 실행 | Release 공개키와 `hub.msfdai.com` 접근 |
| 자체 구독의 명시적 소스 빌드 | `az login` 뒤 `scripts/deployment/azure/fdai-up.sh --source . --region <region>` 실행 | 내 컴퓨터에서 이미지를 빌드할 Docker |
| 안내형 설정 또는 공용 엔드포인트가 없는 네트워크 | [Lifecycle Hub](lifecycle-hub-get-started-ko.md) | `hub.msfdai.com`과 Azure에 접근할 수 있는 컴퓨터 |

> **이 버전에서는 오프라인 설치를 사용할 수 없습니다.** 오프라인 패키지를 만들거나 설치하는 FDAI
> 명령은 없습니다. `fdai-up.sh`와 `fdaictl`은 아무것도 변경하기 전에 `--offline-kit`을 거부합니다.
> [연결이 끊긴 배포](../roadmap/deployment/disconnected-deployment-ko.md) 문서는 목표 설계를
> 설명합니다.

GitHub Actions는 저장소를 테스트합니다. 대상 환경에 배포하는 전달 경로가 아닙니다.

## Clone에서 배포

### 필수 조건

시작하기 전에 다음 요구 사항을 확인하세요.

- **워크스테이션:** Bash, `git`, `curl`, `jq`, `openssl`, Azure CLI, Rust stable 도구 체인(`rustup` /
  `cargo`)이 설치된 Linux x86-64. Windows에서는 WSL2를 사용하고 도구를 Linux 안에 설치합니다.
- **데이터베이스 클라이언트:** 기본값인 관리형 PostgreSQL 서버에는 `psql`이 필요합니다. 스크립트는
  아무것도 변경하기 전에 이를 확인합니다.
- **런타임 도구:** `--runtime aks`에는 `kubectl`, `--source`에는 Docker가 필요합니다.
- **Azure 권한:** Azure와 Microsoft Entra 역할은
  [사전 요구 사항](azure-console-deployment-ko.md#사전-요구-사항)을 참조하세요.
- **Azure 용량:** 선택한 리전에 런타임과 PostgreSQL 용량이 있어야 합니다.
- **Release 공개키:** 기본 경로에서는 FDAI 릴리스 담당자에게 공개 PEM을 받으세요. Hub도
  `https://hub.msfdai.com/v1/catalog/public-key`에서 공개키를 보여 주지만, 검증하려는 서버에서 받은
  키만으로는 신뢰를 확인하기 어렵습니다. `key_id`를 릴리스 담당자가 알려 준 값과 비교하세요. 비공개
  키는 절대 제공하지 마세요.

### 명령을 한 번 설치

이 단계는 선택 사항입니다. `fdai-up.sh` 래퍼는 아무것도 설치하지 않고 clone에서 실행됩니다. 같은
명령을 어느 디렉터리에서나 실행하려는 경우에만 `fdaictl`을 설치합니다.

저장소를 복제하는 것만으로 셸 명령이 자동 등록되지는 않습니다. 복제한 저장소 루트에서
Pure-Rust `fdaictl` 바이너리를 Cargo 사용자 명령 디렉터리(`~/.cargo/bin`)에 설치합니다.
이미 FDAI를 복제했다면 처음 두 명령을 건너뛰고 저장소 루트에서 시작합니다.

```bash
git clone https://github.com/dotnetpower/fdai.git
cd fdai
cargo install --path tools_rs/fdai-deployment-cli --bin fdaictl --locked
```

`--locked` 옵션은 런타임 의존성 버전을 저장소 `Cargo.lock`과 일치시킵니다. 바이너리는
현재 복제본에서 직접 빌드되며 Azure 로그인, FDAI 유지관리자 키, `sudo`, Python 없이 동작하고
Azure 리소스를 배포하지 않습니다. 설치가 실패하면 중단하고, 이전 실행 파일로 계속 진행하지 마세요.

`~/.cargo/bin`이 `PATH`에 포함되어 있는지 확인한 뒤 명령을 검증합니다.

```bash
export PATH="$HOME/.cargo/bin:$PATH"
command -v fdaictl
fdaictl
fdaictl version
fdaictl provision azure --help
```

`command -v` 결과는 `$HOME/.cargo/bin` 안의 `fdaictl`이어야 합니다. 이후에는 복제한 디렉터리
밖에서도 명령을 사용할 수 있습니다. 인자 없는 `fdaictl`, `version`, `--help`는 로그인이나
배포를 수행하지 않습니다.

| 증상 | 확인 또는 조치 |
|------|----------------|
| `cargo: command not found` | [rustup](https://rustup.rs/)으로 Rust stable 툴체인을 설치한 뒤 터미널을 다시 엽니다. |
| `fdaictl: command not found` | `$HOME/.cargo/bin/fdaictl` 존재를 확인하고 셸 프로파일에 `export PATH="$HOME/.cargo/bin:$PATH"`를 추가합니다. |
| 다른 `fdaictl`이 선택됨 | `type -a fdaictl`을 확인합니다. `--force`로 무조건 덮어쓰지 말고 충돌한 실행 파일을 먼저 확인합니다. |
| 복제본의 변경이 반영되지 않음 | 설치된 바이너리는 특정 시점의 복사본입니다. 갱신한 저장소 루트에서 `cargo install --path tools_rs/fdai-deployment-cli --bin fdaictl --locked --force`를 다시 실행합니다. |
| 인자 없는 `fdaictl`이 여전히 필수 명령 오류를 표시함 | 선택된 설치본이 Pure-Rust CLI 이전 버전입니다. `command -v fdaictl`을 확인하고 갱신한 복제본에서 위 Cargo 잠금 설치 명령으로 다시 설치합니다. |

로컬 CLI를 개발할 때는 저장소 루트에서 `cargo run --locked -p fdai-deployment-cli -- ...`를
직접 실행하면 재설치 없이 소스 변경이 바로 반영됩니다. 일반 사용자는 위의 특정 시점 설치 또는
`scripts/deployment/azure/fdai-up.sh`를 사용하는 것이 좋습니다.

### 명령을 안전하게 탐색

| 명령 | 표시 내용 |
|------|-----------|
| `fdaictl` 또는 `fdaictl --help` | 명령별 설명과 짧은 시작 예제 |
| `fdaictl provision` | 배포 명령 목록 |
| `fdaictl provision azure --help` | 필수 산출물 원본 선택, Release Hub와 소스 옵션, 기본값 |
| `fdaictl --version` | 설치된 버전. 스크립트에서는 기존 `fdaictl version --output json`도 사용 가능 |

이 탐색 명령은 Azure 접근, 다운로드, 배포 상태 변경, 입력 요청 없이 정적 텍스트를 표시하고
정상 종료합니다. 개별 명령을 실행하려면 필수 옵션을 제공하세요. 잘못된 명령, 불완전한 인자,
충돌하는 산출물 원본은 다음 도움말 안내와 함께 사용법 오류 `2`를 반환하며 배포를 시작하지
않습니다. 긴 옵션은 축약하지 않고 전체 이름을 입력하세요.

### 배포 실행

선택한 구독을 확인하고 계획을 미리 본 뒤 원하는 Azure 리전에 배포합니다.

```bash
az login
az account show --query '{subscription:id,name:name}' --output table
git clone https://github.com/dotnetpower/fdai.git
fdai/scripts/deployment/azure/fdai-up.sh \
  --hub-public-key /trusted/release-hub-public.pem --region koreacentral --dry-run
fdai/scripts/deployment/azure/fdai-up.sh \
  --hub-public-key /trusted/release-hub-public.pem --region koreacentral
```

Release Hub 모드에서 명령은 다음을 수행합니다.

1. 카탈로그와 선택한 Release의 Ed25519 서명을 검증합니다. 실패하면 명령이 중단되며, 대신 이미지를
   빌드하지 않습니다.
2. 복제한 저장소가 서명된 소스 커밋과 다르면 저장소 안의 `.fdai/release-checkouts/`에 정확한 커밋을
   체크아웃합니다. 사용자의 브랜치와 파일은 그대로 유지됩니다.
3. 그 커밋의 배포 스크립트를 실행합니다. 스크립트는 다이제스트를 기준으로 이미지를 자신의 레지스트리로
   가져오고, 데이터베이스 마이그레이션을 적용하고, Core, Operator 서비스, 콘솔을 배포합니다.

`--dry-run`은 1단계와 2단계를 수행한 뒤 Azure를 변경하지 않고 계획과 리소스 이름을 출력합니다.
대화형 터미널에서는 스크립트가 리소스를 만들기 전에 확인을 요청합니다. 터미널이 아니면 바로
시작합니다.

다른 Release를 선택하려면 `--hub-channel RELEASE_CANDIDATE` 또는 `--hub-release <version>`을
사용합니다. 모든 옵션은 [Release Hub 이미지로 배포](../roadmap/deployment/hub-image-deployment-ko.md)를
참조하세요.

서명된 커밋을 체크아웃할 수 없다는 메시지가 나오면 복제한 저장소에 그 커밋이 없는 것입니다. 메시지에
표시된 `git fetch` 명령을 실행한 뒤 다시 시작하세요.

### 다시 실행 또는 업데이트

- **중단된 실행 이후:** 같은 명령을 다시 실행합니다. 스크립트는 Azure의 실제 상태를 읽어 완료된 작업은
  건너뛰고 나머지를 복구합니다. 기본값은 최신 Release를 선택하므로, 처음 시작한 버전을 유지하려면
  `--hub-release <version>`을 추가합니다.
- **나중에 업데이트할 때:** [`update-console-azure.sh`](azure-console-deployment-ko.md#hubmsfdaicom에서-기존-배포-업데이트)를
  사용합니다.
- **테스트 설치를 제거할 때:** `fdaictl teardown azure --resource-group <rg> --confirm-delete-rg <rg>`를
  실행합니다. 리소스 그룹 전체를 삭제합니다.

### 에디션과 Trial

기본 에디션은 관찰과 알림을 제공하는 `lite-observe-alert`입니다. 이 에디션에는 실행기가 없어
관찰하는 Azure 리소스를 변경할 수 없습니다. Trial도 없습니다. `--edition`으로 다른
에디션을 선택하면 새 리소스 그룹의 첫 설치에서 30일 Trial이 한 번 시작됩니다. 다시 실행해도 Trial은
갱신되지 않습니다. Trial이 끝나면 FDAI는 계속 관찰하지만 새 변경 작업에는 이 설치본의 사용권이
필요합니다. 배포 명령은 사용권을 발급하지 않습니다.
[사용권](../roadmap/deployment/hub-managed-lifecycle-entitlement-ko.md)을 참조하세요.

사용권은 기능을 사용 가능하게 만들 뿐입니다. 런타임 실제 적용 전환, 위험 검사, 사람 승인은 계속
독립적인 제어입니다.

## 결과 이해

성공한 실행은 `[deploy-console-azure] READY`로 시작하는 줄로 끝납니다. Container Apps에서는 이 줄에
콘솔 주소가 있습니다. 설치를 확인하려면
[Azure에 FDAI 관리 콘솔 배포](azure-console-deployment-ko.md)를 참조하세요.

분석기 대상을 직접 구성할 때는 논리 FDAI Resource에 `resource_id`를 사용하고, 메트릭 조회에
사용하는 정확한 Azure 리소스 ID에는 `provider_resource_id`를 사용하세요. 인벤토리를 사용할 수
있으면 FDAI가 기존 Azure ID를 논리 Resource로 조정할 수 있습니다. 인벤토리가 없으면 두 필드를
메트릭 기반 대상에 모두 제공하여 발견된 문제와 Incident가 공급자 신원을 대상으로 노출하지
않도록 하세요. Pod 수명 주기 근거와 같은 비메트릭 대상은 논리 ID만 사용합니다.

역할 할당 검사에는 배포가 부여하지 않는 테넌트 권한이 필요합니다. 테넌트 관리자가 인벤토리 ID에
구독 할당을 판단하기 위한 Microsoft Graph `User.Read.All`과 `GroupMember.Read.All` 애플리케이션
권한을, 관리 ID 할당을 판단하기 위한 테넌트 루트 관리 그룹의 `Reader`를 부여해야 합니다. 그 전까지
이 검사는 통과하지 않고 `unknown`을 보고합니다. 자세한 내용은
[배포 및 온보딩](../roadmap/deployment/deploy-and-onboard-ko.md)을 참조하세요.

스크립트는 설치 자격 증명과 Trial 증적을 `~/.fdai/native-installations/`에 보관합니다. 이 디렉터리를
공유하거나 삭제하지 마세요.

## 내부 및 고급 경로

다음 도구는 공개 대상 환경 배포 진입점이 아닙니다.

- `genesis-up.sh`는 제거된 Python 프로그램을 시작하므로 실행할 수 없습니다. `infra/` Terraform 직접 실행은
  기여자용입니다. Terraform 루트는 제거된 Python 프로그램이 아직 필요한 부분을 거부합니다.
- `azd-up.sh`는 Container Apps에 Core만 배포하는 개발용 bootstrap입니다.
- `.github/workflows/` 아래 배포 워크플로는 저장소 CI, release 및 과거 자동화를 위한 것입니다. 대상 환경
  설치 프로그램으로 지원되지 않습니다.

## 다음 단계

| 알아볼 내용 | 참조 문서 |
|------------|-----------|
| 호스팅 선택, 네트워크 모드, 전체 스크립트 옵션 | [Azure에 FDAI 관리 콘솔 배포](azure-console-deployment-ko.md) |
| Release 검증과 옵션 | [Release Hub 이미지로 배포](../roadmap/deployment/hub-image-deployment-ko.md) |
| 브라우저의 안내형 설정 | [Lifecycle Hub 시작하기](lifecycle-hub-get-started-ko.md) |
| 전체 배포 토폴로지 | [배포와 온보딩](../roadmap/deployment/deploy-and-onboard-ko.md) |
| 클러스터 내부 데이터베이스의 백업, 감사 보존, 암호 교체 | [클러스터 내부 PostgreSQL 운영](../runbooks/in-cluster-postgres-operations-ko.md) |
| 완료되지 않은 실행 이후 복구 | [배포 복구](../runbooks/deployment-recovery-ko.md) |
