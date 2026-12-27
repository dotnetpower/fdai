---
translation_of: agent-stewardship-operations.md
translation_source_sha: 262b4713de701bad35194c3b2d6a7db54ad093e3
translation_revised: 2026-11-30
title: 에이전트 운영 책임 수명 주기
---
# 에이전트 운영 책임 수명 주기

이 문서는 담당 지도를 최신으로 유지하는 설계입니다. 시작할 때 지도를 확인하는 방법, 떠난 사람을 찾는
방법, 인수인계를 검토된 변경으로 바꾸는 방법, 병합된 변경을 기록하는 방법을 다룹니다. 지도와 용어는
[에이전트 운영 책임과 담당자 인수인계](agent-stewardship-and-handover-ko.md)에 있습니다.

> **현재 상태(2026-12-27 확인):** 이 수명 주기는 Rust 버전에 구현되지 않았습니다. 시작할 때 지도를
> 확인하거나, Microsoft Entra ID에서 사람을 조회하거나, 초안 PR을 열거나, GitHub 웹훅을 받거나, 멤버십을
> 바꾸는 Rust 코드가 없습니다. 있는 것은 두 가지입니다. 하나는 Console이 보여주는 저장된 변환 결과와
> 감사되는 담당자 지정이고([지도 문서](agent-stewardship-and-handover-ko.md#9-console-에이전트-oversight-표면)),
> 다른 하나는 읽는 Rust 서비스가 없는 Terraform 입력입니다. 운영 인수는
> [#458](https://github.com/dotnetpower/fdai/issues/458)에서 추적합니다.

제거된 Python 구현의 설명과 근거는
[Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/agent-stewardship-operations-ko.md)에서 볼 수 있습니다. 그
결과는 지금의 코드를 설명하지 않습니다.

## 설계 개요

수명 주기에는 서로 독립된 안전 경계 네 개가 있습니다.

1. **시작 준비 상태**는 운영 환경에서 지도를 읽고 자리 표시자 신원을 거부합니다.
2. **예약 상태 검사**는 제어 루프와 떨어진 곳에서 활성 사용자를 확인하고, 상태가 바뀔 때만 감사합니다.
3. **초안 전달**은 근거가 있는 인수인계를 초안 PR 하나로 만듭니다. 여러 번 실행해도 하나입니다.
4. **병합 관찰**은 GitHub 서명을 확인하고 병합된 내용을 다시 읽은 뒤 감사 기록을 남기고 새 담당자에게
   알립니다.

![설계 개요. 주요 단계는 Terraform bindings, Production startup validation, GET /stewardship, Scheduled Entra liveness check, Guided registration form, Grounded handover upload, Durable handover draft, Idempotent draft governance PR, Git review and approval, Signed merge webhook, GitHub files and merged YAML re-read, Append-only Saga audit입니다.](../../diagrams/generated/fdai-roadmap-interfaces-agent-stewardship-operations-01.ko.svg)

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| Terraform 입력과 완전성 검사 | in-progress | `infra/production-gates.tf`; `infra/variables.tf` | Terraform은 유지관리자와 자율이 아닌 모든 에이전트의 연결을 요구하고 컨테이너에 전달합니다. Core는 Console 변환 결과를 만들 때 `FDAI_MAINTAINERS`와 `FDAI_STEWARD_<AGENT>`만 읽습니다. |
| 시작 검증과 `GET /stewardship` | not-started | 없음 | 구현되지 않았습니다. Operator 서비스는 `404`를 반환합니다. |
| 예약 신원 상태 검사 | not-started | 없음 | 구현되지 않았습니다. |
| 인수인계 업로드, 초안, 초안 PR | not-started | `services_rs/document-ingestion-api/src/migrated/http.rs` | 업로드와 초안 경로가 등록되어 있지만 처리 코드가 없습니다. |
| GitHub 웹훅과 병합 감사 | not-started | `services_rs/document-ingestion-api/src/migrated/http.rs` | 웹훅 경로가 등록되어 있지만 처리 코드가 없습니다. 서명도 확인하지 않습니다. |
| 멤버십 변경과 복구 | not-started | 없음 | 구현되지 않았습니다. [담당자 지정 계획](human-agent-assignment-implementation-plan-ko.md)을 참고하세요. |
| 준비도 보고서 | not-started | 없음 | 구현되지 않았습니다. |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/agent-stewardship-operations.md)에 있습니다.

### 남은 작업

- [ ] Console이 이미 PR 없이 담당자를 저장하므로, 지도를 검토되는 파일로 둘지 Console 기록으로 둘지
  결정합니다.
- [ ] 시작 검증과 신원 검사를 먼저 구현합니다. 뒤 단계가 여기에 의존합니다.
- [ ] 초안 전달이 필요 없다면 아무도 읽지 않는 Terraform 입력을 제거합니다.

## 수명 주기 계약

이 절의 내용은 모두 설계입니다.

### 운영 시작

지도를 보여주는 서비스는 경로를 열기 전에, 프로세스가 실제로 사용하는 설정으로 지도를 읽습니다. 배포
환경은 실제 유지관리자를 한 명 이상(두 명 권장), 자율이 아닌 모든 에이전트의 책임자, 사람을 확인할
디렉터리를 제공합니다. 로더는 빠진 에이전트, 자리 표시자 id, 형식이 잘못된 대상, 담당자와
`accept_autonomous`를 함께 선언한 에이전트를 거부합니다.

### 예약 신원 상태 검사

워커가 유지관리자와 사용자 id를 60초 이상의 간격으로 확인합니다. 현재 발견 사항은 개정 번호와 함께
저장하고, 마지막으로 성공한 검사 시각은 만료 시각과 함께 따로 저장합니다.

- 결과가 같으면 마지막 성공 시각만 갱신하고 감사 기록은 남기지 않습니다.
- 정상과 만료 상태 사이가 바뀌면 발견 사항 갱신과 감사 기록 하나를 같은 트랜잭션에서 처리합니다.
- 디렉터리가 응답하지 않으면 오류 종류만 기록하고 다시 시도합니다. 모두를 떠난 사람으로 표시하거나
  마지막 성공 시각을 갱신하지 않습니다.
- 두 기록이 모두 유효하고 서로 맞으며 만료되지 않았을 때만 발견 사항을 보여줍니다. 그렇지 않으면 신원
  검사를 사용할 수 없다고 표시하고 지도는 그대로 보여줍니다.

### 초안 PR 생성

저장된 초안은 `config/agent-stewardship.yaml`에 대한 PR 하나가 됩니다. 초안은 검증된 현재 지도에
추가만 합니다. 담당자를 제거하거나 에이전트를 자율로 바꾸지 않습니다. 제거는 사람이 검토하면서 직접
합니다.

| 필드 | 값 |
|------|----|
| 대상 경로 | `config/agent-stewardship.yaml` |
| 라벨 | `shadow`, `governance`, `stewardship` |
| 멱등성 키 | `handover:<upload_id>` |
| 롤백 | 병합된 구성 커밋을 되돌림 |
| 행위자 | 문서를 올린 로그인 사용자 |

쓰기 전에 기존 브랜치를 먼저 확인합니다. 원격 쓰기와 로컬 쓰기 사이에서 중단되더라도 다시 시도하면
두 번째 PR을 열지 않고 첫 번째 PR을 찾습니다.

### 범위별 담당 체계 검토

담당은 전체 지도가 아니라 한 범위와 한 기간에만 적용할 수도 있습니다. 이런 담당에는 서로 독립된 Owner
두 명, 고정된 대체 담당자, 종료일이 필요합니다. 원본을 사용할 수 없는 동안 교체 작업으로 옛 담당이
되살아나면 안 됩니다. 그룹을 선언해도 역할이나 문서 접근 권한은 생기지 않습니다.

### 통제된 멤버십과 복구

사람의 Entra 그룹 멤버십을 바꾸는 일은 권한이 필요한 작업입니다. Core나 Console이 아니라 격리된 쓰기
신원이 담당하며
[실행 계획](human-agent-assignment-implementation-plan-ko.md#묶음-5---통제된-entra-멤버십-적용)을
따릅니다. Reader나 Contributor 권한에는 자격 있는 승인자 한 명, Approver나 Owner 권한에는 두 명이
필요하고, 효과를 따로 확인하며, 되돌리는 변경에는 새 승인을 받습니다.

### 읽기 전용 인수인계 준비도

Owner만 볼 수 있는 보고서가 표본 건수, 잘못된 행, 열린 공백을 셉니다. 10분 뒤 만료되고, 알림을 보내지
않으며, 설치 환경이 준비되었다고 말하지 않습니다.

### 병합 관찰

웹훅은 사용자 로그인 대신 GitHub 서명을 사용하며 최대 1 MiB까지 받습니다. 순서는 다음과 같습니다.

1. 서명을 일정한 시간에 비교합니다.
2. 전달 id와 설정된 저장소를 요구합니다.
3. 병합 커밋이 있는 병합된 PR인지 확인합니다.
4. 변경이 `config/agent-stewardship.yaml`을 포함하는지 확인합니다.
5. 병합 커밋에서 그 파일을 다시 읽어 검증합니다.
6. 이전 지도와 새 지도로 영향받는 에이전트를 계산합니다.
7. 전달을 감사 기록과 함께 점유해 반복 전달이 아무것도 바꾸지 않게 합니다.
8. 영향받는 담당자와 유지관리자에게 알립니다.

GitHub 로그인은 `github:<login>`으로 기록하며 Entra 객체 id처럼 표시하지 않습니다.

## 영향받는 소유자 계산

- 에이전트 항목이 바뀌면 그 에이전트만 영향을 받습니다.
- 유지관리자, 개인 채널, 에스컬레이션 한계가 바뀌면 에이전트 15개가 모두 영향을 받습니다.
- 작업 흐름 파일은 파일에 이름이 나온 에이전트에 영향을 줍니다.

요청은 현재 지도의 담당자에게, 병합은 병합된 지도의 담당자에게 알립니다.

## 배포 구성

Terraform은 여전히 다음 입력을 받아 컨테이너에 전달합니다. 처음 두 개를 빼면 읽는 Rust 서비스가 없으므로
지금은 설정해도 달라지는 것이 없습니다. `enable_stewardship_governance`는 꺼 두세요.

| 입력 | 런타임 설정 | 저장 위치 |
|------|-------------|-----------|
| `stewardship_maintainers` | `FDAI_MAINTAINERS` | 일반 환경 구성 |
| `stewardship_agent_bindings` | `FDAI_STEWARD_<AGENT>` | 일반 환경 구성 |
| `gitops_owner`, `gitops_repo` | `FDAI_GITOPS_OWNER`, `FDAI_GITOPS_REPO` | 일반 환경 구성 |
| `github_app_client_id`, `github_app_installation_id` | `FDAI_GITHUB_APP_CLIENT_ID`, `FDAI_GITHUB_APP_INSTALLATION_ID` | 일반 환경 구성 |
| `github_app_private_key` | `FDAI_GITHUB_APP_PRIVATE_KEY` | Key Vault 참조만 허용 |
| `github_webhook_secret` | `FDAI_GITHUB_WEBHOOK_SECRET` | Key Vault 참조만 허용 |

구현할 때는 콘텐츠, PR, 메타데이터, 라벨 권한만 가진 GitHub App과 수명이 짧은 설치 토큰을 사용해야
합니다. 비밀 값을 채팅, 명령줄, 저장소에 넣지 마세요.

## 실패 및 복구

| 실패 | 의도한 동작 | 복구 |
|------|-------------|------|
| 자리 표시자이거나 없는 담당자 | 계획이나 시작이 실패 | 실제 연결을 제공하고 다시 시작합니다. |
| 디렉터리 사용 불가 | 현재 지도를 계속 쓰며 아무도 떠난 사람으로 표시하지 않음 | 다음 예약 검사를 기다립니다. |
| 게시 중단 | 같은 업로드 id로 다시 시도 | 기존 PR을 찾아 다시 사용합니다. |
| 알림 실패 | 대체 경로를 시도한 뒤 사람이 처리하도록 보관 | 채널을 고치고 감사 기록에서 다시 보냅니다. |
| 잘못된 웹훅 서명 | GitHub를 호출하기 전에 거부 | 웹훅 비밀을 고칩니다. |
| 병합 전달 반복 | 아무것도 바뀌지 않음 | 필요 없습니다. |

## 검증

지금은 이 수명 주기를 확인하는 검사가 없습니다. 이전 검사 스크립트는 Python 버전과
함께 제거되었습니다. 구현한 뒤에는 배포 환경에서 자리 표시자 id가 시작을 막는지, 떠난 사람이
나타나고 사라질 때 감사 기록이 하나씩 남는지, 업로드 하나가 PR 하나를 만드는지, 병합 하나가 감사 기록과
알림을 하나씩 만드는지 확인해야 합니다. 이 근거를 남기는 방법은
[운영 검증 안내](../../user-guide/guides/validate-ownership-handover-ko.md)에 있습니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 남은 음성과 운영 근거 | [검증 가이드](../../user-guide/guides/validate-ownership-handover-ko.md) |
| 소유권 스키마 및 인계 개념 | [agent-stewardship-and-handover-ko.md](agent-stewardship-and-handover-ko.md) |
| 알림 경로 및 대체 경로 | [channels-and-notifications-ko.md](channels-and-notifications-ko.md) |
| 사람 권한 확인 | [user-rbac-and-identity-ko.md](user-rbac-and-identity-ko.md) |
| Azure 배포 입력 | [../deployment/deploy-and-onboard-ko.md](../deployment/deploy-and-onboard-ko.md) |
