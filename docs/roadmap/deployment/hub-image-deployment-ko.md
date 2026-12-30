---
title: Release Hub 이미지로 배포
translation_of: hub-image-deployment.md
translation_source_sha: f5ad6a64e181a3ea612375f902de82127c7df86e
translation_revised: 2026-12-28
---
# Release Hub 이미지로 배포

복제한 저장소에서 `https://hub.msfdai.com`의 사전 빌드 이미지를 선택해 FDAI를 설치합니다.
`fdaictl`은 서명된 Release를 검증한 뒤, 서명된 소스 커밋의 Azure 배포 스크립트를 사용자의
컴퓨터에서 실행합니다. Release Hub는 서명된 메타데이터를 제공하며, Azure 자격 증명을 받거나 배포를
적용하지 않습니다.

> **범위:** 이 경로는 연결된 환경의 이미지 초기 설치이며,
> [Hub 관리형 수명 주기](hub-managed-lifecycle-ko.md) 전체의 완성을 뜻하지 않습니다.
> 등록, 고객 구성 승인, 설치본 로컬 정책과 Agent 실행은 각자의 계약을 유지합니다.
> [소스 빌드](../../user-guide/deploy-quickstart-ko.md)는 Hub에 의존하지 않고 명시적으로 선택할 수
> 있습니다.

## 한눈에 보는 설계

| 관심사 | 결정 |
|--------|------|
| 일반적인 복제 후 배포 | 서비스 이미지를 빌드하는 대신 Release Hub 이미지를 선택 |
| 배포 엔드포인트 | `https://hub.msfdai.com`. 다른 승인된 Release Hub는 명시적인 HTTPS 옵션으로 선택 |
| 신뢰 | 독립적으로 승인한 Ed25519 Release 공개키. 카탈로그와 함께 받았다는 이유만으로 키를 신뢰하지 않음 |
| Release 선택 | 선택 채널에서 회수되지 않은 최신 게시 버전 또는 정확한 버전. 이미지는 다이제스트로 고정 |
| 로컬 소스 | 서명된 소스 커밋과 정확히 같고 마이그레이션이 변경되지 않은 체크아웃. 복제한 저장소가 다른 커밋이면 서명된 커밋의 별도 Git worktree를 생성 |
| 이미지 전달 | 다이제스트를 기준으로 설치본 자체 레지스트리로 이미지를 가져옴 |
| 런타임 | AKS 또는 ACA. PostgreSQL은 관리형 또는 자체 호스팅 |
| 실패 | 신뢰 누락, 잘못된 서명, 만료, 회수, 소스 불일치 시 Azure에 영향을 주기 전에 중단. 소스 빌드로 자동 전환하지 않음 |
| 라이선싱 | 기존 설치본 바인딩 Trial 및 사용권 규칙 유지. 카탈로그 서명은 사용권이나 실행 권한을 부여하지 않음 |

## 설계, 비판과 수정된 경계

**초기 설계:** 모든 소스 빌드를 레지스트리 가져오기로 바꿉니다.

**비판:** 변경 가능한 이미지 태그나 신뢰하지 않는 다운로드와 함께 받은 다이제스트만으로는
신뢰를 확보할 수 없습니다. 서명된 이미지도 저장소의 마이그레이션과 다를 수 있습니다. 또한 Release
이후에도 `main`은 계속 바뀌므로, 복제한 저장소가 이미 서명된 커밋이어야 한다는 조건 때문에 문서의
명령이 거의 모든 새 복제본에서 실패했습니다.

**수정된 경계:** 명시적 소스 모드는 그대로 유지합니다. 일반적인 복제 후 진입점은 서명된 카탈로그와
정확한 매니페스트, 채널 구성, 만료, 회수를 검증한 뒤 서명된 커밋의 체크아웃에서 배포합니다. 변경
가능한 태그가 아니라 다이제스트로 가져옵니다. 검사에 실패해도 소스 빌드를 시작하지 않습니다.

## 복제한 저장소에서 배포

### Release에 필요한 항목

서명된 매니페스트에 `source_commit`, OCI 레지스트리, 그리고 `console-v1`, `operator-service`,
`core-control-plane`의 다이제스트가 있으면 이 방식으로 설치할 수 있습니다. `pg-migrator`와
`lifecycle-agent` 이미지는 선택 사항입니다. 메타데이터를 게시한다고 해서 이미지가 빌드되거나
레지스트리 가용성이 증명되거나 가져오기 권한이 부여되지는 않습니다.

### 설치 입력

먼저 승인된 독립 신뢰 경로로 Release 공개키를 받으세요. 공개 PEM은 저장소 밖에 보관합니다. 이 키는
검증용이며 서명 키나 Azure 자격 증명이 아닙니다. 서명 실패를 없애려고 검증되지 않은 키를 새로
내려받지 마세요.

```bash
az login
az account show --query '{subscription:id,name:name}' --output table
git clone https://github.com/dotnetpower/fdai.git
fdai/scripts/deployment/azure/fdai-up.sh \
  --hub-public-key /trusted/release-hub-public.pem \
  --region <azure-region>
```

| 옵션 | 의미 |
|------|------|
| `--hub <checkout>` | 이 모드를 선택합니다. 원본을 선택하지 않으면 `fdai-up.sh`가 자신의 저장소로 추가합니다 |
| `--hub-public-key <pem>` | 신뢰한 공개키. `FDAI_HUB_PUBLIC_KEY`에 경로를 지정할 수도 있습니다 |
| `--hub-channel <channel>` | `RELEASE`(기본값), `RELEASE_CANDIDATE` 또는 `DEV` |
| `--hub-release <version>` | 정확한 버전. 기본값은 채널의 최신 버전입니다 |
| `--hub-url <https-origin>` | 다른 승인된 Release Hub |
| `--dry-run` | Release를 검증하고 그 커밋을 체크아웃한 뒤 Azure를 변경하지 않고 계획을 출력합니다 |

`--image-tag`와 `--skip-build`는 소스 빌드에만 적용되며 이 모드에서는 거부됩니다.

### 명령이 수행하는 작업

1. **검증 프로그램을 찾습니다.** `FDAI_ENROLLMENT_HELPER`, `PATH`의 `fdai-hub` 순서로 사용하고, 둘 다
   없으면 복제한 저장소에서 `fdai-hub`를 빌드합니다.
2. `fdai-hub verify-installation-release`로 **Release를 검증합니다.**
3. **소스를 준비합니다.** 복제한 저장소가 서명된 커밋과 정확히 같지 않으면
   `.fdai/release-checkouts/<commit>`에 Git worktree를 추가합니다. 변경된 worktree는 고치지 않고
   거부합니다.
4. 그 커밋의 **`deploy-console-azure.sh`를** Hub 주소, 채널, 정확한 버전으로 **실행합니다.** 스크립트는
   이미지를 가져오기 전에 서명을 다시 검증합니다.

워크스테이션에는 [배포 빠른 시작](../../user-guide/deploy-quickstart-ko.md#필수-조건)의 연결된 환경 필수
조건이 필요합니다. 폐쇄망 설치 프로그램이 아닙니다. Release Hub는 서명된 이미지 위치를 제공하고,
해당 레지스트리가 이미지 레이어를 제공합니다.

### 다른 경로를 명시적으로 선택

Hub와 독립적인 소스 빌드에는 기존의 명시적 소스 옵션을 사용합니다.

```bash
fdai/scripts/deployment/azure/fdai-up.sh --source . --region <azure-region>
```

래퍼는 `--source .`을 해석하기 전에 자신의 저장소 위치를 확인합니다. CLI를 설치했다면
`fdaictl provision azure --source <checkout>`을 사용합니다. 소스 모드는 카탈로그를 내려받지 않습니다.
이 버전에서는 오프라인 설치를 사용할 수 없으며 `--offline-kit`은 거부됩니다.

## 설치된 환경 확인

Release Hub에서 설치하거나 업데이트하면, 배포 스크립트가 마지막에 `POST /v1/installation-reports`로 보고를
한 번 보냅니다. 시리얼이나 계정은 필요하지 않습니다. **배포 관리 > 고객 설치본**의 **설치된 환경**에 이
환경들이 표시됩니다.

| 보내는 정보 | 보내지 않는 정보 |
|-------------|------------------|
| 구독 ID, 버전, 리전, 설치 또는 업데이트 여부 | 테넌트 ID, 리소스 그룹 이름, 계정, 고객 이름, Console 주소 |
| 환경을 구분하는 구독 ID와 리소스 그룹 이름의 SHA-256 해시 | Azure 자격 증명, 설정, 리소스 데이터 |

Hub는 첫 보고와 최근 보고의 시각을 함께 기록하며, 환경마다 항목 하나를 유지합니다.

- **안내와 선택:** 무엇을 보내는지 Azure를 바꾸기 전에 계획에 표시합니다. `--installation-report off`를 지정하면
  아무것도 보내지 않습니다. 이 선택은 리소스 그룹 태그 `fdai-installation-report`에 저장되어 이후 업데이트에도
  적용됩니다. Lifecycle Hub 설치 화면에서도 배포를 확인할 때 같은 선택을 할 수 있습니다.
- **설치에 영향 없음:** 보고에 실패하면 안내만 출력하며, 설치는 그대로 성공합니다.
- **증명 아님:** 보고는 누구나 보낼 수 있으므로 목록에 미확인으로 표시합니다. Hub는 자신이 게시한 버전만 받고
  보고 횟수를 제한하며, 보고로 기존 항목의 구독을 바꿀 수 없게 합니다. 설치본 등록은
  [시리얼](hub-managed-lifecycle-entitlement-ko.md#고객-설치-시리얼)로만 합니다.
- **저장 위치:** Blob 스토리지를 사용하면 카탈로그 상태 옆의 `installation-reports.json`에 저장하므로 릴리스를
  막을 수 없습니다. 그 외에는 상태 파일 옆의 파일에 저장합니다.
- **접근 권한:** Hub를 열 수 있는 사람이 로그인해야 목록을 볼 수 있습니다. 보고는 계정 없이 보내지만, 카탈로그를
  공개한 Hub만 보고를 받습니다.

### 업데이트 전후의 상태 코드

업데이트는 무엇인가를 바꾸기 전에 Release Hub에 릴리스 목록을 요청합니다. 미리보기도 마찬가지입니다. 이 요청의
주소에 값 두 개가 붙습니다. `GET /v1/catalog/export?installation=<해시>&status=<코드>` 형식입니다. 해시는 설치
보고에 쓰는 값과 같고, 코드는 그 설치의 [상태 코드](../../user-guide/lite-console/settings-ko.md#상태-코드-읽기)입니다.
코드에는 이름, 계정, 주소, 리소스 정보가 없습니다. **설치된 환경**에서 코드의 뜻과 받은 시각을 확인할 수 있습니다.

- **코드를 읽는 곳:** Console은 15분마다 컨테이너 로그에 `FDAI_STATUS_CODE=<코드>`를 남깁니다. 업데이트 스크립트는
  Azure Resource Manager를 통해 Log Analytics에서 이 값을 읽습니다. 연결된 작업 영역이 없으면 로그 스트림에서,
  AKS에서는 `kubectl logs`로 읽습니다. 그래서 PC에서 Console을 열 수 없는 환경에서도 동작합니다. Console이 직접
  보내는 것은 없으므로 새로 허용할 외부 주소도 없습니다.
- **업데이트 뒤:** Console은 시작하고 2분 뒤에 첫 코드를 남깁니다. 업데이트는 이를 기다리지 않고 끝나며, 별도로
  실행되는 과정이 최대 15분 동안 코드를 찾아 릴리스 목록 요청을 한 번 더 하면서 보냅니다. 그 밖에 보내는 것은
  없습니다. 그 전에 PC를 끄면 다음 미리보기 때 상태가 전달됩니다.
- **읽지 못한 경우:** 업데이트 전에는 최대 10초만 기다린 뒤 `UNREAD`를 보내고, Console 컨테이너 앱이 중지되어 있으면
  `STOPPED`를 보냅니다. 업데이트가 그 앱을 다시 켰으면 교체하기 전에 한 번 더 읽습니다. Release Hub는 이유를
  구분해 표시합니다. 0.7.7보다 이전 버전이라 코드를 남기지 않음, 앱이 꺼져 있었음, 로그를 읽지 못함입니다.
  같은 버전에서 마지막으로 받은 코드는 계속 표시됩니다.
- **목록에 영향 없음:** Release Hub는 어떤 값이 와도 같은 서명된 목록을 돌려주며, 이미 보고한 환경의 올바른 코드만
  저장합니다. 길어진 주소가 거부되면 스크립트는 값을 빼고 다시 요청합니다. 이런 요청의 응답에는 `no-store`를
  표시합니다.
- **선택:** `--installation-report off`와 그 태그는 상태 코드에도 적용됩니다. 실행할 때 실제로 보내는 코드를
  출력하며, Lifecycle Hub의 업데이트 화면에서도 같은 선택을 할 수 있습니다.

이 보고 기능이 생기기 전에 설치한 환경은 다음 업데이트 뒤에 표시됩니다. 소스 빌드, Hub에 연결할 수 없는
네트워크, Lifecycle Agent나 `--rollback`으로 바뀐 버전은 목록에 반영되지 않습니다. 환경을 삭제해도 항목은
남으므로 최근 보고 시각을 확인하세요.

## 구독별 배포 요청 확인

Release Hub에는 자체 신고 배포 요청을 받는 경로가 있습니다. `POST /v1/deployment-requests`는 제한된
메타데이터를 저장하고, `GET /v1/deployment-requests`는 운영자만 사용할 수 있습니다. 배포 명령은 현재
요청을 보내지 않으므로, 복제한 저장소에서 설치한 환경은 **Deployment requests** 화면에 나타나지
않습니다. 이런 환경은 [설치된 환경](#설치된-환경-확인)에 표시됩니다. 요청이 있더라도 배포 성공이나 구독 소유권을 증명하지는 않습니다.

## 현재 한계

- `--hub-release` 없이 다시 실행하면 채널의 최신 Release를 다시 선택합니다. 중단된 실행을 같은 Release로
  이어 가려면 버전을 지정하세요.
- 기존 설치본의 버전을 바꾸려면
  [`update-console-azure.sh`](../../user-guide/azure-console-deployment-ko.md#hubmsfdaicom에서-기존-배포-업데이트)를
  사용합니다.
- `fdaictl teardown azure`는 두 경로로 만든 설치본의 리소스 그룹을 삭제합니다.

## 검증 및 전달 한계

로컬 테스트는 검증 순서, 정확한 커밋 체크아웃, 거부 동작을 확인합니다. 공개 Release Hub를 대상으로 한
시험 실행에서도 게시된 Release를 검증했습니다. 다른 구독의 레지스트리 접근이나 수용된 Azure 설치는
이것으로 확인할 수 없습니다.

## 관련 문서

| 학습 대상 | 문서 |
|-----------|------|
| 복제 후 배포 전제조건 | [배포 빠른 시작](../../user-guide/deploy-quickstart-ko.md) |
| 명시적 소스 빌드와 라이선싱 | [소스 배포](source-deployment-ko.md) |
| 서명된 카탈로그와 채널 계약 | [수명 주기 Release와 채널](lifecycle-releases-and-channels-ko.md) |
| 설치 에이전트 실행 | [Hub 수명 주기 운영자 가이드](../../runbooks/hub-lifecycle-operator-guide-ko.md) |
| 전달 근거와 남은 작업 | [구현 원장](../../roadmap-implementation/deployment/hub-image-deployment.md) |
