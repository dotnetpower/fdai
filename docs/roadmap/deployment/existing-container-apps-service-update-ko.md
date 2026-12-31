---
translation_of: existing-container-apps-service-update.md
translation_source_sha: 98166ba796c90f464b738dd9c35f3495e9a43268
translation_revised: 2026-12-31
---
# 기존 Container Apps 서비스 업데이트

이 문서는 Azure Container Apps에 이미 설치된 환경에서 서비스 하나를 업데이트하는 방법을 다룹니다.

> **현재 상태(2026-12-27 확인):** 이 문서가 설명하던, Operator 서비스의 확인, 계획, 승인, 적용 단계를 나눈 도구는
> Python이었으며 제거되었습니다. 그대로 대신하는 Rust 명령은 없습니다. 지금은 Lifecycle Hub로 설치 환경을
> 업데이트합니다. 이전 절차는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/deployment/existing-container-apps-service-update-ko.md)에 있습니다.

## 지금의 업데이트 방법

방법은 두 가지입니다.

| 방법 | 쓰는 때 | 코드 |
|------|---------|------|
| Hub에서 업데이트 | Hub가 Azure 구독에 닿을 수 있을 때 | `lifecycle_rs/hub/src/hub_azure_update.rs`가 설치 환경을 찾아 잠그고 `update-console-azure.sh`를 실행합니다. 드라이런도 할 수 있습니다. |
| Lifecycle Agent | 설치 환경이 Hub에 할 일을 물을 때 | `lifecycle_rs/agent/src/reconciler.rs`가 서명된 계획을 받아 확인한 뒤에만 움직입니다. |

Hub의 업데이트는 끝난 상태를 기록합니다(`scripts/deployment/azure/lib/manual-changes.sh`). Container Apps는 리소스
그룹의 태그에, AKS는 ConfigMap에 남깁니다. 다음 업데이트는 설치 환경을 이 기록과 비교해 직접 바꾼 항목마다 판단(유지,
교체, 복구, 멈춤)을 보여 주고, 빠진 네트워크 때문에 실패할 상황이면 아무것도 바꾸기 전에 끝냅니다. 웹에서 실행할 때마다
보고서와 전체 로그가 Hub 상태 파일 옆에 남습니다(`lifecycle_rs/hub/src/hub_azure_update_report.rs`).

웹에서 시작한 드라이런은 업데이트에 필요한 연결도 직접 시험합니다(`--check-pull`,
`scripts/deployment/azure/lib/pull-check.sh`). 앱과 같은 네트워크와 관리 ID를 쓰는 임시 작업이 실행 중인 Console 이미지를
받고 로그인 주소와 관리 주소에 여러 번 연결한 뒤 삭제됩니다. 결과는 `ok`, `unstable`, `failed`, `not_checked` 중
하나이며, `not_checked`는 통과로 보여 주지 않습니다. 기본 경로가 가리키는 방화벽의 전원 상태도 읽어, 꺼져 있으면
아무것도 바꾸기 전에 업데이트를 끝냅니다. 실제 업데이트는 데이터베이스 단계 전에 새 이미지를 모두 Azure에 확인하므로,
받을 수 없는 이미지 때문에 데이터베이스만 바뀐 채 멈추지 않습니다.

Lifecycle Agent는 다음 순서로 Container App을 바꿉니다(`lifecycle_rs/agent/src/aca_executor.rs`).

1. 자기 목록에 있는 앱과 다이제스트로 지정한 이미지만 받아들입니다.
2. 현재 상태를 기록하고, 실제로 바꾸지 않은 채 계획한 변경을 확인합니다.
3. Core, Operator 서비스, Console 순서로 업데이트합니다. 비밀, 수신 설정, 도메인, 로그인, 확장 설정은 그대로 둡니다.
4. Azure에서 결과를 읽고 앱마다 상태와 로그인을 확인합니다.
5. 확인에 실패하면 거꾸로 되돌린 뒤 상태를 다시 확인합니다.

사용자 관점의 설명은 [Hub 관리형 수명 주기](hub-managed-lifecycle-ko.md)를 참고하세요.

## 플랫폼 사전 조건

`infra/operator-platform-prerequisite`는 오래된 개발 환경을 위한 작은 Terraform 루트입니다. Cost Governance의 가명에
쓰는 임의 키, 그 Key Vault 비밀, Operator 서비스가 이를 읽을 권한을 추가합니다. 이를 실행하던 Python 도구는
없어졌으며 실행하는 Rust 명령도 없습니다.

## 지켜야 할 규칙

이전 설계의 다음 규칙은 새 업데이트 방법에도 적용합니다.

- 사람이 정확한 계획을 승인합니다. 계획이 바뀌면 다시 승인받습니다.
- 승인하는 사람과 적용하는 ID는 서로 다릅니다.
- 명령이 끝난 것은 증거가 아닙니다. 새 이미지와 그 상태를 Azure에서 읽습니다.
- 결과를 알 수 없으면 먼저 무슨 일이 있었는지 확인합니다. 다시 적용하지 않습니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 런타임 선택과 상태 소유권 | [런타임 배포 프로파일](runtime-deployment-profiles-ko.md) |
| 비공개 호스트 배포 규칙 | [프로비저닝 실행 프로파일](provisioning-execution-profiles-ko.md) |
| 구현 진행 상황 | [기존 Container Apps 서비스 업데이트 구현](../../roadmap-implementation/deployment/existing-container-apps-service-update.md) |
