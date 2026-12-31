---
title: 사용자 RBAC 및 Entra 아이덴티티
translation_of: user-rbac-and-identity.md
translation_source_sha: dac01fec223eaa6a0697859be3924a664b36ecb8
translation_revised: 2026-12-31
---
# 사용자 RBAC 및 Entra 아이덴티티

사람은 Microsoft Entra ID로 FDAI에 로그인하며, 토큰의 앱 역할이 할 수 있는 일을 정합니다. 이 문서는 Rust
코드의 역할, 로그인, 검사를 설명하며, 사람의 신원에 대한 기준 문서입니다. 서비스의 신원은
[보안과 아이덴티티](../architecture/security-and-identity-ko.md)에 있습니다.

> **서로 다른 두 질문.** RBAC은 사람이 무엇을 할 수 있는지 정합니다.
> [에이전트 스튜어드십](agent-stewardship-and-handover-ko.md)은 누가 에이전트를 책임지는지 정하며, 그
> 자체로는 권한을 주지 않습니다. [사람 보고 라인](human-report-lines-and-approval-routing-ko.md)도 같습니다.

> **고객 비종속.** 그룹 이름, 앱 이름, ID는 자리표시자입니다. 실제 값은 fork가 구성으로 제공합니다
> ([범용 범위](../../../.github/instructions/generic-scope.instructions.md)).

**목표와 현재 코드**: 제목에 *목표*가 있는 절은 만들지 않은 설계를 설명합니다. 나머지는 모두 코드에
있습니다. 주요 소스는 [`auth.rs`](../../../crates/adapters/fdai-http-runtime/src/auth.rs),
[`access_gate.rs`](../../../console_rs/src/access_gate.rs),
[`mutation_auth.rs`](../../../console_rs/src/mutation_auth.rs)입니다.

## 1. 설계 원칙 요약

1. **누구도 자신의 요청을 승인하지 못합니다.** Console, Core, 실행기가 각각 요청한 사람과 승인한 사람을
   비교합니다.
2. **승인은 실행이 아닙니다.** 결정은 사람이 합니다. 승인된 액션으로 고객 리소스를 바꾸는 것은 자체 managed
   identity를 쓰는 격리된 실행기뿐입니다.
3. **역할은 검증된 토큰에서 나옵니다.** 브라우저가 역할을 보낼 수 없고, 저장된 기록이 역할을 높일 수도
   없습니다.
4. **Console에는 고유한 경로가 두 개 있습니다.** Console은 프라이빗 AKS 클러스터의 관찰기를 설치하고 모델
   배포를 만듭니다. Owner가 이를 계획하고 적용하며, 혼자서도 할 수 있습니다. 비상 정지는 두 경로를 모두
   막습니다.

## 2. 롤 모델 (4티어 + Break-Glass)

| # | 역할 | 권장 Entra 그룹 | 할 수 있는 일 |
|---|------|-----------------|---------------|
| 1 | **Reader** | `fdai-readers` | 에디션의 모든 화면을 보고 채팅으로 질문합니다. |
| 2 | **Contributor** | `fdai-contributors` | Reader의 일에 더해 작업을 기록하고, 변경을 요청하고, 규칙을 관리합니다. |
| 3 | **Approver** | `fdai-approvers` | Contributor의 일에 더해 요청된 변경과 예외를 결정합니다. |
| 4 | **Owner** | `fdai-owners` | Approver의 일에 더해 비상 정지, 액션 유형의 실제 변경, 설정을 관리합니다. |
| - | **Break-Glass** | `fdai-break-glass` | 현재 Console에서는 아무것도 할 수 없습니다. 역할은 인식하지만 페이지도 API도 열리지 않습니다. |

- **역할이 여러 개일 때.** 가장 높은 역할을 적용합니다. 자기 승인 금지는 그대로 적용됩니다.
- **Break-Glass는 Owner가 아닙니다.** Console은 이 역할의 할당과 요청을 거절합니다. 활성화, 만료, 경보가
  없으므로, 비상 상황에는 Owner 역할을 가진 사람이 필요합니다.
- **PIM은 선택 사항입니다.** Entra Privileged Identity Management로 그룹을 보호할 수 있습니다. FDAI는
  토큰만 읽습니다.

## 3. 페르소나 → 액션 매트릭스

| 액션 | Reader | Contributor | Approver | Owner |
|------|:------:|:-----------:|:--------:|:-----:|
| 화면을 보고 채팅으로 질문 | 예 | 예 | 예 | 예 |
| 인시던트를 시작하고 작업을 기록 | | 예 | 예 | 예 |
| 경보를 인시던트로 올리거나 예정된 작업으로 표시 | | 예 | 예 | 예 |
| 리소스 변경 요청 | | 예 | 예 | 예 |
| 규칙을 켜거나 끄고, 후보 규칙을 등록 | | 예 | 예 | 예 |
| 저장소를 등록하고 코드 스캔을 요청 | | 예 | 예 | 예 |
| 요청된 변경을 승인 또는 거절 | | | 예 | 예 |
| 예외를 주거나 끝내고, 다른 사람이 등록한 후보 규칙을 활성화 | | | 예 | 예 |
| 에이전트의 스튜어드를 정하고 예약 보고서를 관리 | | | 예 | 예 |
| 비상 정지를 사용하고 액션 유형의 실제 변경을 켬 | | | | 예 |
| 예산, 서비스 목표, Python 작업 설정 | | | | 예 |
| 에이전트가 학습한 규칙을 활성화 또는 철회 | | | | 예 |
| 런타임 설정, 모델 배포, 클러스터 관찰기 변경 | | | | 예 |
| 누가 어떤 역할을 가져야 하는지 기록 | | | | 예 |

- **현재 예외에는 한 사람만 필요합니다.** Approver나 Owner가 혼자 예외를 주며, 그 사람이 승인자로 기록됩니다.
  5절의 두 번째 사람 검토는 목표입니다.
- **Lite 에디션.** 이 에디션은 리소스를 바꿀 수 없으므로 승인 대기열이 없습니다.
- **공유 제어 토큰.** 서비스는 `FDAI_OPERATOR_CONTROL_TOKEN`으로 서로 호출합니다. Console은 승인, 예외,
  후보 규칙 활성화에 이 토큰을 받지 않습니다. 그 밖의 쓰기에서는 이 토큰을 가진 호출자가 모든 역할 검사를
  통과하고 `service:<이름>`으로 기록됩니다. Key Vault에 보관하고 사람에게 주지 마세요.

## 4. Entra ID 아티팩트

### 4.1 목표 App Registration

설치 하나는 Console과 API에 단일 테넌트 앱 등록 **하나**를 사용합니다.
[설치 프로그램](../../../scripts/deployment/azure/deploy-console-azure.sh)이 앱을 만들고, ID 토큰을 켜고,
일상 앱 역할 네 개를 선언합니다. 그다음 설치한 사람에게 Owner 역할을 할당합니다. Entra가 이 단계 중 하나를
거절하면 관리자가 실행할 명령을 출력합니다.

**목표**: 브라우저 앱, API, 승인 봇의 등록을 나눕니다.
[Entra 런북](../../runbooks/entra-app-registration-ko.md)이 이를 설명합니다. 별도의 브라우저 앱이나 Teams
승인이 있을 때 필요하며, 지금은 둘 다 없습니다.

### 4.2 보안 그룹 (slots)

FDAI에는 그룹이 필요하지 않습니다. 앱 역할은 사람에게 직접 줄 수도, 그룹을 통해 줄 수도 있습니다. 서비스는
앱 역할이 없는 토큰을 위해 다음 그룹 ID도 받습니다.

| 역할 | 설정 |
|------|------|
| Reader | `FDAI_RBAC_READERS_GROUP_ID` |
| Contributor | `FDAI_RBAC_CONTRIBUTORS_GROUP_ID` |
| Approver | `FDAI_RBAC_APPROVERS_GROUP_ID` |
| Owner | `FDAI_RBAC_OWNERS_GROUP_ID` |
| Break-Glass | `FDAI_RBAC_BREAK_GLASS_GROUP_ID` |

두 역할이 한 그룹을 함께 쓸 수 없습니다. ID만 의미가 있으므로 이 문서의 이름은 제안입니다.

### 4.3 Conditional 접근

FDAI는 Conditional Access 정책을 만들거나 검사하지 않습니다. 테넌트 관리자가 다음을 설정해야 합니다.

| 대상 | 요구 사항 |
|------|-----------|
| Approver와 Owner | FIDO2나 Windows Hello for Business처럼 피싱에 강한 MFA. 문자 메시지는 안 됩니다. |
| Owner | 추가로 규정을 준수하거나 하이브리드 조인된 장치 |
| Break-Glass | 하드웨어 키가 있는 전용 계정, 지정된 위치, 로그인할 때마다 경보 |
| 모든 사람 | 레거시 인증 금지 |

### 4.4 App Roles (토큰 표면)

`roles` 클레임에는 `Reader`, `Contributor`, `Approver`, `Owner`가 들어갑니다. 앱 역할의 장점은 세 가지입니다.

- **모든 테넌트에서 값이 같습니다.** 그룹 ID는 테넌트마다 다르지만 앱 역할은 같습니다.
- **초과 문제가 없습니다.** 그룹이 많은 사람은 `groups` 클레임을 잃지만 `roles`는 남습니다. FDAI는 그룹을
  숨기고 앱 역할도 없는 토큰을 거절합니다.
- **이 앱에만 적용됩니다.** 다른 애플리케이션에서는 이 역할이 아무 의미도 없습니다.

서비스는 토큰에 정확히 Reader 역할만 있고 그룹이 없을 때만 자신의 신원으로 FDAI를 호출할 수 있습니다.

## 5. 거버넌스 액션 강제 적용 (CI + CODEOWNERS)

저장소의 규칙은 pull request로 바꿉니다. [`CODEOWNERS`](../../../.github/CODEOWNERS)는 보호 경로를 owner 팀
하나에 할당합니다. 아래 내용은 목표입니다.

### 5.1 목표 CODEOWNERS (단일 승인자 그룹, 경로-기반 리뷰어 카운트)

승인자 그룹 하나가 카탈로그를 검토하고, 변경 내용에 따라 동의해야 하는 사람 수가 정해집니다.

| 변경 | 승인 수 |
|------|---------|
| 규칙이나 규칙 집합의 문구, 또는 실제 적용 전환이 없는 파라미터 | **1** |
| audit에서 deny 또는 remediate로 전환 | **2** |
| 새 예외나 갱신한 예외, 또는 재정의 | **2** |
| 승인 경로 변경 | **2** |

### 5.2 목표 CI 검사 (업스트림 제공, fork 구성)

- **작성자는 승인자가 아닙니다.** 작성자와 각 리뷰어의 Entra object ID를 비교합니다.
- **작성자에게 역할이 있습니다.** 초안은 작성자가 Contributor 이상이라는 사실을 기록합니다.
- **이유가 있습니다.** 승인이 두 개 필요한 변경에는 이유를 적습니다.
- **승인이 커밋과 일치합니다.** 승인 뒤에 새 커밋이 생기면 다시 묻습니다.

현재 이 검사를 하는 CI 작업은 없습니다.

### 5.3 앱 수준 사유 (런타임 사람 승인)

Approver나 Owner가 Console에서 결정하고 5자에서 2,000자 사이의 이유를 적습니다. Console은 검증된 로그인에서
사람을 확인하고 첫 번째 결정만 저장합니다. Core는 실행하기 전에 다시 확인합니다.

- 요청한 사람이 다른 사람입니다.
- 질문이 만료되지 않았습니다. 기본값은 72시간이며 Owner가 1시간에서 72시간 사이로 정할 수 있습니다.
- 서로 다른 사람이 충분히 동의했습니다. 되돌릴 수 없는 액션에는 두 명이 필요하며, 위험 표도 두 명을 요구할
  수 있습니다.
- 위험 표가 그 액션을 금지하지 않습니다.

## 6. 목표 아이덴티티 흐름: 콘솔 → 초안 PR → 감사

**목표**: 사람이 Console에서 거버넌스 변경 초안을 쓰면 GitHub App이 pull request를 엽니다. 커밋에는 그
사람의 Entra object ID가 들어가므로 CI가 5.2절을 적용할 수 있습니다. Console은 사람의 GitHub 토큰을 절대
보관하지 않습니다. 이 가운데 만든 것은 없습니다. 지금은 사람이 GitHub에서 pull request를 열고, Console에서
바꾼 규칙과 예외는 감사 항목과 함께 PostgreSQL에 저장합니다.

![6. 목표 아이덴티티 흐름: 콘솔 → 초안 PR → 감사. 주요 단계는 Sign in (MSAL, PKCE), Draft change (JSON) + access_token, Validate token, extract roles claim, schema-check, CI-dryrun, createPR(branch, patch, meta{entra_oid, upn, role, ts, sig}), Signed commit (author=github-app, / trailer: Entra-Author-OID: ), append(actor=entra_oid, action=draft-pr-create, / pr_url, correlation_id)입니다.](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-01.ko.svg)

## 7. ChatOps 사람 승인 흐름

승인은 Console에서만 합니다. Slack과 Teams는 메시지를 받으며, Slack에서 승인 버튼을 누르면 Console에서
결정하라는 답을 받습니다. 결정은 Console에서 Core의 Var로 가고, Thor는 유효한 승인이 있을 때만 계속합니다.
채널은 [채널과 알림](channels-and-notifications-ko.md)이 설명합니다.

**목표**: Console과 같은 신원을 증명하는 Teams 또는 Slack 승인입니다. 그림이 이를 보여 줍니다. 그림의 그룹
이름 `aw-approvers`는 `fdai-approvers`의 이전 이름입니다.

![7. ChatOps 사람 승인 흐름. 주요 단계는 HIL request (action_hash, idempotency_key, ttl), Adaptive Card (Teams SSO), approve / reject + justification, POST /approvals (SSO on-behalf-of), Verify approver OID ∈ aw-approvers, / action_hash matches pending, / approver OID ≠ action originator OID, decision + audit entry (correlation_id), (approved) execute입니다.](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-02.ko.svg)

채널에서 승인하려면 FDAI API에 대한 그 사람의 토큰, 표시했던 액션의 확인, 5.3절과 같은 규칙이 필요합니다. 이
증명이 없는 클릭은 절대 승인으로 세지 않습니다.

## 8. 감사 상관관계

| 출처 | 기록하는 내용 |
|------|---------------|
| Entra 로그인 로그 | 누가, 어떻게, 어디에서 로그인했는지 |
| FDAI의 감사 체인 | 요청, 이유가 있는 결정, 변경, 효과를 상관관계 ID 하나로 기록 |
| GitHub | 카탈로그 변경의 작성자, 리뷰어, 검사 |

감사 체인은 각 결정의 행위자를 저장합니다. Entra와 GitHub는 FDAI의 상관관계 ID를 모르므로, 사람이 시각과
계정으로 연결합니다.

## 9. Fork 와 Upstream 분담

| 항목 | Upstream | Fork |
|------|:--------:|------|
| 역할, 토큰 검사, 자기 승인 금지 | 예 | 변경하지 않음 |
| 앱 등록을 만드는 설치 프로그램 | 예 | 테넌트, 이름, 첫 Owner |
| 그룹 슬롯 | 예 | 그룹을 쓴다면 그룹 ID |
| Conditional Access | 요구 사항만 | 정책 |
| 카탈로그의 리뷰 규칙 | 5절의 목표 | 팀 이름 |

## 10. 사인인 흐름 참조

### 10.1 콘솔 - 플랫폼 로그인

Azure Container Apps에서는 요청이 Console에 닿기 전에 플랫폼이 사람을 로그인시킵니다(Easy Auth). Console은
브라우저에 토큰을 두지 않습니다.

- **신뢰.** Console은 `FDAI_CONSOLE_V1_TRUST_EASY_AUTH`가 켜져 있을 때만 플랫폼 헤더를 읽습니다. 그리고
  헤더를 60초 동안 유효하고 `FDAI_EASY_AUTH_ASSERTION_KEY`로 서명한 확인서로 바꿉니다.
- **세션이 없을 때.** 페이지는 로그인으로 보냅니다. API는 로그인 주소와 함께 `401`을 응답합니다.
- **로그아웃.** Console은 플랫폼의 로그아웃을 사용합니다.
- **AKS.** 설치 프로그램은 로그인을 추가하지 않습니다. 기본 구성의 Console은 클러스터 안에서만 접근할 수 있고 bearer
  토큰만 받습니다. AKS 설치에는 사람을 로그인시키고 토큰을 전달하는 자체 HTTPS 인그레스가 필요합니다.
- **로그인을 구성하지 않았을 때.** 로컬 Console은 로그인 없이 열립니다. 실제 리소스를 바꾸는 요청은 이때도
  거절합니다.

그림은 브라우저 앱을 쓰던 이전 흐름을 보여 줍니다. 현재 흐름에서는 플랫폼이 브라우저 앱과 그 토큰 요청을
대신합니다. Entra와 API의 검사는 같습니다.

![10.1 콘솔 (SPA) - OIDC + PKCE 있는 권한 확인 코드. 주요 단계는 navigate https://console./, /authorize (client_id=spa, scope=api:///access + openid, / response_type=code, PKCE), sign-in prompt, credentials, Conditional Access evaluate / (approvers/owners → phishing-resistant MFA), MFA challenge (if triggered), FIDO2 / WHfB response, /callback?code=..., /token (code + PKCE verifier), id_token + access_token(aud=fdai-api client ID) + refresh_token, GET /me + Authorization: Bearer, verify signature (JWKS), aud, iss, exp; / extract oid, upn, roles입니다.](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-03.ko.svg)

### 10.2 API 토큰 검증

API는 모든 bearer 토큰을 검사하고, 하나라도 실패하면 거절합니다.

1. **서명**: RS256과 테넌트의 키로 확인합니다. FDAI는 키를 한 시간 동안 보관합니다.
2. **대상**: `FDAI_API_AUDIENCE`와 같아야 하며, `api://` 접두사는 있어도 없어도 됩니다.
3. **발급자**: 테넌트의 발급자여야 합니다. 버전 1과 버전 2 토큰을 모두 받습니다.
4. **유효 기간**: 60초의 오차를 허용합니다.
5. **신원**: `oid` 클레임이 있어야 합니다. 이름과 메일 주소로 사람을 식별하지 않습니다.
6. **역할**: `roles`에서 읽고, `roles`가 비어 있으면 그룹 슬롯에서 읽습니다.

| 설정 | 필수 | 용도 |
|------|:----:|------|
| `FDAI_ENTRA_TENANT_ID` | 예 | 설치의 단일 테넌트 |
| `FDAI_API_AUDIENCE` | 예 | 앱 등록의 클라이언트 ID |
| `FDAI_ENTRA_ISSUER` | 아니요 | 다른 발급자 |
| `FDAI_ENTRA_JWKS_URI` | 아니요 | 소버린 클라우드 등에서 쓰는 다른 키 주소 |

필수 설정이 없으면 API는 모든 요청에 `401`을 응답합니다.

### 10.3 첫 사인인 (미할당 사용자)

유효한 Entra 계정이 있지만 FDAI 역할이 없는 사람은 데이터를 볼 수 없습니다. 페이지는 **접근 권한 필요**
화면으로 이동하고, API는 `no_fdai_app_role`과 함께 `403`을 응답합니다. 접근을 요청하는 방법은 11.3절에
있습니다. FDAI가 스스로 역할을 주는 일은 없습니다.

### 10.4 ChatOps (Teams) 사인인

만들지 않았습니다. Teams는 webhook으로 메시지를 받을 뿐 누구도 로그인시키지 않습니다. 7절의 목표에는 봇과,
Teams 토큰을 FDAI API 토큰으로 바꾸는 단계가 필요합니다.

### 10.5 게스트 (Entra B2B) 사용자

게스트도 테넌트에 object ID가 있으므로 FDAI는 게스트를 구성원처럼 다룹니다. FDAI는 계정이 게스트인지 확인하지
않습니다. 따라서 관리자는 다음 정책을 따라야 합니다.

- 게스트에게는 Reader 역할을 주고, 이유가 있을 때만 Contributor를 줍니다.
- 게스트에게 Approver, Owner, Break-Glass 역할을 주지 않습니다.
- 게스트에게도 같은 Conditional Access 정책을 적용합니다.

### 10.6 프로그램 액세스 (로컬 개발, CI)

사람은 FDAI의 영구 암호나 토큰을 받지 않습니다.

| 모드 | 설정 | 결과 |
|------|------|------|
| Azure CLI 세션 | `FDAI_OPERATOR_API_LOCAL_AZURE_CLI`와 `FDAI_OPERATOR_API_LOCAL_AZURE_CLI_CONFIRM` | 로그인한 CLI 사용자를 이 컴퓨터에서만 Contributor로 취급. `FDAI_OPERATOR_API_LOCAL_AZURE_CLI_ROLE`로 `approver`나 `owner`를 정할 수 있음 |
| 개발 모드 | `FDAI_OPERATOR_API_DEV_MODE` | 로그인 없이 모든 역할 |
| 브라우저 테스트 | `FDAI_E2E_BEARER` | 이 토큰을 가진 호출자에게 모든 역할 |

세 모드 모두 `RUNTIME_ENV=dev`가 필요하며, 배포에서는 절대 사용하지 않습니다. CI는 workload identity
federation으로 Azure에 로그인하고 사람의 비밀을 보관하지 않습니다.

### 10.7 Break-Glass 사인인

[보안과 아이덴티티](../architecture/security-and-identity-ko.md)에 따라 하드웨어 키가 있고 로그인마다 경보가
울리는 비상 계정을 Entra에 하나 두세요. Break-Glass 역할은 현재 아무 권한도 주지 않으므로, FDAI에서 이 계정이
작업하려면 Owner 역할이 필요합니다. **목표**: 인시던트, 이유, 스스로 끝나는 만료 시각이 있는 활성화입니다.

## 11. 콘솔 설정과 접근 요청

### 11.0 에디션 간 동일 적용

모든 기본 에디션과 역할 템플릿에는 사용자와 권한 메뉴가 있습니다.
[메뉴 카탈로그](../../../config/console-menu-catalog.json)의 테스트는 이 메뉴가 없는 에디션을 거절합니다.

| 질문 | 규칙 |
|------|------|
| Lite에 이 메뉴가 왜 필요한가요? | 새로운 사람은 어느 에디션에서나 접근을 요청할 수 있으므로, Owner가 답할 곳이 필요합니다. |
| Lite에 여전히 없는 것은? | 승인 대기열과 모든 리소스 변경 |
| 사용자 지정 템플릿 | 이 메뉴를 뺄 수 있습니다. 접근 요청은 계속 사용할 수 있습니다. |

### 11.1 IAM 프로젝션

**설정** > **사용자 · 권한**은 세 가지를 보여 줍니다. 검증된 내 계정, 배포의 신원과 그 Azure 역할, Owner가
기록한 역할입니다.

> **저장한 역할은 제한만 합니다.** 사람은 Entra의 역할과 Owner가 여기에 저장한 역할 중 낮은 쪽을 가집니다. Owner가
> 역할을 회수하면 Entra에 역할이 있어도 전혀 접근할 수 없습니다. 저장한 역할은 Entra보다 많은 권한을 주지
> 않습니다. 그렇지 않으면 데이터베이스에 쓸 수 있는 사람은 누구나 Owner가 될 수 있기 때문입니다.

- [`access_limits.rs`](../../../crates/adapters/fdai-http-runtime/src/access_limits.rs)가 로그인을 사람으로 바꾸는
  곳에서 저장한 역할을 적용하므로 Console, Operator, Core가 같은 규칙을 사용합니다. 저장한 Console에서는 바로,
  나머지에서는 15초 안에 적용됩니다. 다시 로그인할 필요가 없습니다.
- 개체 ID로 저장했든 이메일로 저장했든 그 사람에 대한 가장 새로운 결정이 적용됩니다.
- 접근 요청을 승인하면 승인한 역할보다 낮은 제한이 끝납니다.
- 누구도 자신의 역할을 바꾸거나 회수할 수 없습니다. 그래서 변경하는 Owner는 계속 Owner로 남습니다.
- 서비스가 시작할 때 저장한 역할을 읽지 못하면 읽을 때까지 모두 조회만 할 수 있습니다. 나중에 데이터베이스가
  응답하지 않으면 마지막으로 읽은 역할이 계속 적용됩니다.
- 이 규칙이 생기기 전 버전의 기록은 아무것도 바꾸지 않습니다. 화면이 이를 알려 주며, 역할을 다시 저장하면
  적용됩니다.
- 그룹의 역할과 리소스 그룹 하나에 대한 역할은 기록일 뿐입니다. 그룹의 역할은 Entra에서 정합니다.
- Slack과 Telegram도 같은 기록을 따릅니다
  ([`chat_access.rs`](../../../services_rs/operator-service/src/chat_access.rs)). 접근을 회수한 사람은 그곳에서도
  답을 받지 못하고, Slack에서 알림을 확인 처리하려면 Contributor 이상이어야 합니다. Operator는 Slack 사용자를
  `FDAI_SLACK_PRINCIPAL_MAP_JSON`으로, Telegram 채팅을 연결한 사람으로 구분하며 개체 ID나 이메일로 찾습니다. 이
  규칙이 생기기 전에 연결한 Telegram 채팅은 누구의 것인지 알 수 없어 계속 답을 받습니다.
- FDAI는 사람을 채널이나 메일 수신자에서 직접 뺄 수 없습니다. 역할을 회수하면 그 사람이 아직 볼 수 있는 곳을
  화면에 나열하고, 확인할 수 없는 곳은 확인할 수 없다고 알립니다.
- 적용하지 않는 곳: `az login` 세션을 쓰는 로컬 Console, 공유 제어 토큰을 쓴 요청, 이미 열려 있는 실시간 연결

### 11.2 거버넌스 요청 흐름

- Contributor 이상은 이유와 함께 다른 사람의 역할을 요청할 수 있습니다.
- Owner가 승인하거나 거절합니다. 누구도 자신의 요청을 결정할 수 없습니다.
- Break-Glass는 요청하거나 할당할 수 없습니다. Owner는 자신의 역할을 바꿀 수 없으며, 마지막으로
  기록된 Owner는 회수할 수 없습니다.
- 승인한 뒤 그 사람에게 역할이 없으면 관리자가 Entra에서 앱 역할을 할당합니다. FDAI에는 그렇게 할 권한이
  없습니다.

### 11.3 역할이 없는 첫 로그인

**접근 권한 필요** 화면은 계정을 보여 주고 Reader 역할 요청을 하나 보냅니다. Console은 토큰에서 사람을
확인하므로, 이 화면에서 다른 사람의 역할이나 더 높은 역할을 요청할 수 없습니다. 열린 요청은 한 사람에 하나만
유지합니다. Owner는 같은 메뉴에서 요청을 보고 답합니다. 그다음 11.2절처럼 Entra의 앱 역할이 필요합니다.

### 11.4 소유권 인계 권한과 준비 상태

Approver나 Owner가 에이전트의 스튜어드를 정합니다. 이 할당은 누가 책임지는지 보여 줍니다. 역할을 주지 않고
승인을 대신하지 않으며, 에이전트가 결정을 물을 때 이 할당을 읽지도 않습니다. 규칙은
[에이전트 스튜어드십과 인계](agent-stewardship-and-handover-ko.md)에 있습니다.

### 11.5 사용자와 그룹 찾기

사람을 입력하는 모든 칸은 같은 검색을 사용합니다. 역할, 에이전트 담당자, 권한 요청, 메일 수신자, 보고서 수신자,
장애 담당자가 해당합니다. 이름, 이메일, 로그인 이름 중 두 글자만 입력해도 찾습니다. 콘솔은 선택한 사람만
저장하며, 역할과 담당자, 권한 요청에는 개체 ID를 저장합니다. 검색어와 나머지 결과는 데이터베이스와 로그에
남기지 않습니다.

| 찾는 곳 | 필요한 권한 |
|--------|-------|
| 이 콘솔의 접근 기록에 있는 사람 | 없음 |
| Microsoft Entra ID의 모든 사용자 | 콘솔 관리 ID의 Microsoft Graph 애플리케이션 권한 `User.ReadBasic.All` |
| Microsoft Entra ID의 그룹 | 같은 ID의 `Group.ReadBasic.All` |
| 온톨로지 화면에 나오는 Azure 역할 할당 주체와 운영·보안 보고서, 작업별 알림에 나오는 계정의 이름 | 위의 두 권한, 앱과 관리 ID의 이름에는 `Application.Read.All` |
| 보고서 발송 일정을 만든 계정이 삭제됐는지 | `User.ReadBasic.All`과 `Application.Read.All`. ID가 사람과 앱 중 어느 쪽인지 모르기 때문입니다 |
| 그 계정이 꺼져 있는지 | 사람은 `User.Read.All`, 앱은 `Application.Read.All` |

이 권한들은 읽기 전용이며 관리자가 부여해야 합니다. FDAI가 스스로 요청하거나 부여하지 않습니다. 권한이 없거나
네트워크가 막혔거나 Azure에 로그인하지 않았으면 목록에 일부만 찾은 이유가 표시되고, 이메일이나 개체 ID를 직접
입력할 수 있습니다. 로컬 콘솔은 `az login` 세션으로 검색합니다.

- Microsoft Graph는 단어의 앞부분만 찾고 중간은 찾지 못합니다. 사용자가 999명 이하인 디렉터리에서는 콘솔이
  중간 글자도 비교하며, 이 목록은 메모리에 2분만 보관합니다.
- 게스트의 이메일은 `#EXT#`가 들어간 로그인 이름이 아니라 게스트 본인의 주소입니다.
- 권한 요청의 이름은 요청 내용이 아니라 디렉터리에서 가져옵니다. 따라서 다른 사람의 이름으로 요청할 수 없습니다.
- 역할 할당에는 사용자, 그룹, 앱, 관리 ID의 개체 ID만 있습니다. 콘솔은 Microsoft Graph에서 이름을 읽어 메모리에
  10분만 보관하고 저장하지 않습니다. 디렉터리에 없는 ID는 찾을 수 없는 주체로 표시합니다. 이름을 읽지 못하면
  읽지 못했다는 사실과 이유를 표시합니다.

## 12. 미해결 결정

- [ ] Owner가 여기에서 역할을 높일 수도 있도록 Console이 Entra의 앱 역할을 할당할지
- [ ] 저장소에 대해 5.1절이 요구하는 것처럼, Console의 예외에도 두 번째 사람이 필요한지
- [ ] Owner 한 명이 자신의 관찰기 계획이나 모델 배포 계획을 계속 승인할 수 있는지
- [ ] 비상 계정이 FDAI에서 어떻게 작업하고, 그 접근이 어떻게 끝나는지
- [ ] Console 세션의 최대 길이. Conditional Access에서 최대 24시간을 제안합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 만든 것과 남은 것 | [구현 원장](../../roadmap-implementation/interfaces/user-rbac-and-identity.md) |
| 서비스의 신원 | [보안과 아이덴티티](../architecture/security-and-identity-ko.md) |
| Entra 설정 | [Entra 앱 등록](../../runbooks/entra-app-registration-ko.md) |
| 채널과 메시지 | [채널과 알림](channels-and-notifications-ko.md) |
| 어떤 변경에 누가 필요한지 | [위험 분류](../decisioning/risk-classification-ko.md) |
