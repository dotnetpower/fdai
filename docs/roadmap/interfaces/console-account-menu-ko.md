---
title: Console 계정 메뉴
translation_of: console-account-menu.md
translation_source_sha: 7b0f3d7dbe5f9159cf05354a666e6555ab8478a1
translation_revised: 2026-12-25
---

# Console 계정 메뉴

이 문서는 Rust Console(`fdai-console-v1`)이 상단 바에 로그인한 계정을 표시하는 방식을 소유합니다.
계정 버튼과 패널, 그 바탕이 되는 신원 필드, 로그아웃과 계정 전환, 선택 사항인 프로필 사진과 조직명을
다룹니다.

이 메뉴는 표시만 담당합니다. 역할을 부여하거나 권한 판정을 바꾸지 않으며, 브라우저에 클라우드 자격
증명을 전달하지 않습니다.

## 범위

| Portal 요소 | Console 동작 |
|-------------|--------------|
| 이름, 계정, 아바타 | 검증된 로그인 정보로 표시합니다. 사진이 없으면 아바타에 이니셜을 씁니다. |
| FDAI 역할 | 서버의 역할 판정 결과를 표시합니다. Azure Portal에는 대응하는 요소가 없습니다. |
| 계정 보기 | Microsoft 내 계정과 설정의 **사용자 · 권한** 화면으로 연결합니다. |
| 로그아웃, 다른 계정 사용 | 플랫폼 로그인 엔드포인트를 사용합니다. Console 앞에 해당 엔드포인트가 없으면 숨깁니다. |
| 로그인된 다른 계정 | 표시하지 않습니다. 이 목록은 Microsoft 로그인 세션에 속하며 애플리케이션이 읽을 수 없습니다. |
| 디렉터리 전환 | 표시하지 않습니다. Console은 Entra 테넌트 하나만 허용합니다. |

## 신원 응답

메뉴는 `GET /api/v1/auth/self`만 사용하며, 이 응답은 계속 `no-store`입니다. 기존 필드는 그대로 두고 다음
표시용 필드를 추가합니다.

| 필드 | 출처 | 비어 있는 경우 |
|------|------|----------------|
| `principal.display_name` | 검증된 토큰의 `name` 클레임 또는 로컬 Azure CLI 사용자 | 클레임이 없거나, 너무 길거나, 제어 문자가 있거나, 사용자 이름과 같을 때 |
| `principal.tenant_id` | 검증된 토큰의 `tid` 클레임 또는 로컬 Azure CLI 사용자 | 클레임이 없을 때 |
| `principal.tenant_name` | 아래에서 설명하는 조직명 조회 | 조회가 꺼져 있거나, 아직 응답이 없거나, 실패했을 때 |
| `principal.photo_url` | 고정된 같은 출처 경로 | 사진이 꺼져 있거나 호출자에게 FDAI 역할이 없을 때 |
| `session.source` | `entra`, `azure-cli`, `local-dev` 중 하나 | 없음 |
| `session.interactive` | Console 앞에 플랫폼 로그인 엔드포인트가 있을 때만 `true` | 없음 |
| `session.switch_account_url`, `session.end_session_url` | 고정된 같은 출처 경로 | `session.interactive`가 `false`일 때 |

규칙은 다음과 같습니다.

- 서버는 이미 검증을 통과한 토큰에서만 클레임을 읽습니다. 플랫폼 헤더 원문을 표시용으로 읽지 않습니다.
- 내부 로그인 어설션은 `name`과 `tid`를 추가 클레임으로 전달합니다. 어떤 검증기도 이 값을 역할, 그룹,
  테넌트 판정에 사용하지 않습니다.
- 없는 값은 비워 둡니다. 메뉴는 사용자 이름이나 이니셜로 대신하며 이름을 지어내지 않습니다.
- 요청이 실패하면 계정을 확인할 수 없다고 표시합니다. 이전 계정을 보여 주지 않습니다.

## 조직명

`tid`는 테넌트 ID이며 읽을 수 있는 이름이 아닙니다. 이름을 얻는 방법은 두 가지입니다.

| 방법 | 권한 | 평가 |
|------|------|------|
| A. Azure Resource Manager `GET /tenants` | Microsoft Graph 권한이 필요 없습니다. 응답 문서에 `displayName`과 `defaultDomain`이 있습니다. | **선택.** 관리자 동의가 필요 없습니다. 관리 ID로 호출할 때의 동작은 Microsoft 문서에 없으므로 먼저 실제 환경에서 한 번 확인해야 합니다. |
| B. Microsoft Graph `GET /organization` | 애플리케이션 권한 `Organization.Read.All`과 관리자 동의 | 관리 ID로 A를 호출했을 때 이름이 없으면 사용하는 대안 |

Console은 테넌트 ID가 검증된 `tid`와 같은 항목만 읽습니다. 이름은 메모리에 24시간, 실패는 10분 동안
보관하며 테넌트 ID도 항상 함께 표시합니다. 계정 요청은 새 조회를 최대 1.5초만 기다립니다. 이후 조회는
백그라운드에서 끝나고, 이름은 메뉴를 다음에 열 때 나타납니다.

## 프로필 사진

### 방법 비교

| 방법 | 권한 | 비밀 또는 저장소 | 평가 |
|------|------|------------------|------|
| A. Console 관리 ID로 Graph 조회 | 애플리케이션 권한 `ProfilePhoto.Read.All`, 관리자 동의 | 없음 | **선택.** 배포 변경이 가장 작고 토큰이 브라우저로 가지 않습니다. 관리 ID는 기술적으로 모든 사용자의 사진을 읽을 수 있으므로 서버가 호출자 본인으로 제한합니다. |
| B. 토큰 저장소와 사용자 본인의 토큰 | 위임 권한 `User.Read` | 비공개 Blob 컨테이너, SAS 비밀, on-behalf-of 교환 | 제외. 저장되는 토큰의 대상은 Graph가 아니라 FDAI API입니다. 스토리지 정책이 막을 수 있어 배포에서도 토큰 저장소를 꺼 둡니다. |
| C. 브라우저가 Graph 토큰 요청 | 위임 권한 `User.Read` | 서버에는 없음 | 제외. 인증 라이브러리가 추가되고 Graph 토큰이 브라우저에 놓입니다. |

`User.Read.All`로도 사진을 읽을 수 있지만 전체 프로필이 노출됩니다. `ProfilePhoto.Read.All`을 사용합니다.

### 서버 계약

`GET /api/v1/auth/self/photo`는 사용자, 테넌트, 크기 매개변수를 받지 않습니다.

- FDAI 역할이 있는 검증된 신원이 필요합니다. 공개 경로 목록에 넣지 않습니다.
- 로그인이 없는 로컬 Console은 개발자 본인의 `az login` 세션과 그 사용자의 개체 ID를 사용합니다. 배포된
  Console은 관리 ID만 사용합니다.
- Graph 경로에는 UUID 형식을 확인한 호출자 본인의 개체 ID만 사용합니다.
- 고정 크기 `96x96`을 요청하며 제한 시간은 3초, 최대 크기는 256 KiB입니다. 리디렉션은 따라가지
  않습니다.
- 파일 서명으로 확인한 JPEG 또는 PNG만 `nosniff`, `private, no-store`와 함께 반환합니다.
- 메모리에 최대 256개를 보관합니다. 사진은 1시간, 사진 없음이나 실패는 10분입니다. 데이터베이스, 로그,
  감사 기록에는 아무것도 쓰지 않습니다.
- 실패하면 항상 `204`를 반환하고 메뉴는 이니셜을 유지합니다. 계정이 바뀌거나 더 이상 확인되지 않으면
  브라우저는 사진을 즉시 버립니다.

## 배포 변경

두 기능은 기본으로 꺼져 있으며 로그인과 독립적입니다. 켜거나 꺼도 Easy Auth 구성은 바뀌지 않습니다.

| 항목 | 변경 |
|------|------|
| 설정 | Console 워크로드에 `FDAI_CONSOLE_ACCOUNT_PHOTO=graph`, `FDAI_CONSOLE_ORG_NAME=arm` |
| Entra | Console 관리 ID에 `ProfilePhoto.Read.All` 앱 역할 할당 1건 |
| `deploy-console-azure.sh` | `--account-photo`, `--account-org-name`. 사진 플래그는 할당을 확인하고, 배포자에게 권한이 있으면 생성하며, 없으면 관리자용 명령을 출력하고 계속 진행합니다. |
| `update-console-azure.sh` | 두 설정을 유지합니다. 할당이 없으면 업데이트 계획에 관리자용 명령과 함께 표시하며 직접 부여하지 않습니다. |
| 네트워크 | Microsoft Graph와 Azure Resource Manager로 나가는 HTTPS. 경로가 막히면 이니셜과 테넌트 ID를 유지합니다. |
| 소버린 클라우드 | 설치 스크립트가 활성 클라우드의 로그인 호스트를 `AZURE_AUTHORITY_HOST`로 전달합니다. Console은 이를 고정된 Graph와 Resource Manager 호스트로 바꾸며 요청 값을 사용하지 않습니다. |

사진 권한은 선택 사항이므로 설치 스크립트는 이를 권한 인계 블록으로 출력하지 않습니다. Lifecycle Hub는
그런 블록을 배포 실패의 원인으로 읽습니다.

Graph 애플리케이션 권한에 동의할 수 있는 관리자가 할당을 한 번 실행합니다.

```bash
GRAPH_SP_ID=$(az ad sp show --id 00000003-0000-0000-c000-000000000000 --query id -o tsv)
ROLE_ID=$(az ad sp show --id "$GRAPH_SP_ID" \
  --query "appRoles[?value=='ProfilePhoto.Read.All' && contains(allowedMemberTypes, 'Application')].id | [0]" -o tsv)
az rest --method POST \
  --uri "https://graph.microsoft.com/v1.0/servicePrincipals/$CONSOLE_IDENTITY_OBJECT_ID/appRoleAssignments" \
  --body "{\"principalId\":\"$CONSOLE_IDENTITY_OBJECT_ID\",\"resourceId\":\"$GRAPH_SP_ID\",\"appRoleId\":\"$ROLE_ID\"}"
```

관리 ID 토큰은 캐시되므로 권한을 추가하거나 제거한 뒤 적용되기까지 최대 24시간이 걸릴 수 있습니다.

**되돌리기:** 두 플래그 없이 설치 스크립트를 다시 실행한 다음 앱 역할 할당을 삭제합니다. 새 이미지 없이 이니셜과 테넌트 ID 표시로
돌아갑니다.

## 적용 순서

1. 로그인이 이미 제공하는 클레임만으로 메뉴를 먼저 배포합니다. 새 권한이 필요 없습니다.
2. 사진과 조직명 조회, 배포 플래그를 기본으로 꺼진 상태로 배포합니다.
3. 승인을 받은 뒤 개발 설치 환경에서 `--account-org-name`을 켜고 Console 관리 ID로 `GET /tenants`가
   이름을 반환하는지 확인합니다. 반환하지 않을 때만 방법 B를 선택합니다.
4. 관리자가 `ProfilePhoto.Read.All`을 부여한 뒤 같은 환경에서 `--account-photo`를 켭니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 역할 모델과 접근 요청 | [사용자 RBAC 및 신원](user-rbac-and-identity-ko.md) |
| Console 모듈 | [Operator Console 모듈 맵](operator-console-module-map-ko.md) |
| 전달 상태와 남은 작업 | [Console 계정 메뉴 구현 원장](../../roadmap-implementation/interfaces/console-account-menu.md) |
