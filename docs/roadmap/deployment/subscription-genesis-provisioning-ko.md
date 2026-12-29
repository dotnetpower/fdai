---
title: 구독 초기 프로비저닝
translation_of: subscription-genesis-provisioning.md
translation_source_sha: 43c76855c192749af52a8c0746e3b40a5ccafe00
translation_revised: 2026-12-29
---
# 구독 초기 프로비저닝

이 문서는 FDAI가 없는 Azure 구독에서 동작하는 설치 환경까지 가는 방법과, 리소스의 첫 스캔이 끝났는지 확인하는 방법을
설명합니다.

> **현재 상태(2026-12-27 확인):** 설치는 스크립트 하나입니다. 이전에 여기서 설명하던 여러 단계의 실행, 곧 Azure의 관리 호스트,
> 단계마다의 Terraform 계획과 승인, 서명한 실행 기록, `fdaictl provision inspect`, `fdaictl provision init`, `fdaictl onboard`
> 명령은 Python이었고 없어졌습니다. `scripts/deployment/azure/genesis-up.sh`는 남아 있지만 없어진 프로그램을 시작하므로 실행할 수
> 없습니다. 그 설계는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/deployment/subscription-genesis-provisioning-ko.md)에 있습니다.

## 한눈에 보는 설계

```text
az login -> fdai-up.sh 또는 Lifecycle Hub -> deploy-console-azure.sh
  -> 공급자 -> 이미지 -> ID -> 데이터베이스 -> Entra 애플리케이션 -> 런타임 -> 마이그레이션 -> 확인
  -> Core가 카탈로그를 불러오고 Azure를 처음 읽음 -> Console이 진행 상황을 보여 줌
```

- [배포 빠른 시작](../../user-guide/deploy-quickstart-ko.md)에서 시작하십시오. 안내를 받으며 설치하거나 사설 네트워크를 쓴다면
  [Lifecycle Hub](../../user-guide/lifecycle-hub-get-started-ko.md)를 쓰십시오.
- 선택할 수 있는 것과 설정은 [런타임 배포 프로파일](runtime-deployment-profiles-ko.md)에 있습니다.
- 스크립트는 리소스를 만들기 전에 한 번 묻습니다. 단계마다 묻지는 않습니다.

## 새 구독과 일부만 구성된 구독

- 스크립트가 필요한 리소스 공급자를 등록합니다. 사용하는 계정에 그 권한이 있어야 합니다.
- 이미 있는 것을 읽습니다. 끝난 부분은 건너뛰고, 손상된 부분은 고치며, 그 자리에서 바꿀 수 없는 부분은 이유를 알리고 멈춥니다.
  자리를 만들려고 데이터베이스를 지우는 일은 없습니다.
- `--dry-run`으로 계획과 이름을 먼저 볼 수 있습니다.
- 기존 PostgreSQL 서버를 쓰려면 `--pg-server`와 `--pg-rg`로 지정합니다.

**구현되지 않은 것:** 있어야 할 모든 것을 적은 서명 목록, 다른 곳에서 만든 리소스를 넘겨받는 기능, 설치 전의 비용 한도입니다.

## 데이터베이스 및 의미 초기 구성

1. 스크립트는 `migrations/0000_execution_order.json`의 순서대로 `migrations/`의 SQL 파일을 적용합니다. 적용한 파일의 다이제스트는
   서버나 리소스 그룹의 태그에 남습니다.
2. Core는 시작할 때 자기 이미지에 있는 규칙, 작업 유형, 워크플로, 온톨로지를 데이터베이스로 불러옵니다. 기준은 여전히 저장소의
   카탈로그입니다.
3. 모든 작업 유형은 shadow 모드로 시작합니다. 설치가 변경을 켜는 일은 없습니다.

**구현되지 않은 것:** 데이터베이스와 카탈로그를 모두 확인한 뒤에만 서비스를 시작하게 하는 표시와, 실행 중인 서비스의 ID로 하는
확인입니다.

## 모델

설치는 채팅 모델이 이미 있는 Azure OpenAI 계정을 사용합니다. 구독에 없으면 기본적으로 계정과 채팅 모델 하나를
만듭니다(`--ai-model auto`). `--ai-model existing`은 새로 만들지 않습니다. 설치 스크립트는 리전에서 제공되고 할당량이 남은
모델을 고릅니다. 비공개 방식에서는 새 계정에 Private Endpoint를 만들고 공용 접근을 끕니다. 여기서 실패해도 설치는 멈추지
않습니다. 다시 실행하거나 업데이트해서 성공할 때까지 AI 채팅만 꺼져 있습니다.

업데이트도 같은 확인을 합니다. 모델이 연결된 앱이 없으면 승인 후 모델을 연결하거나 만들고, 이미 있는 모델은 바꾸지 않습니다.
실패해도 업데이트는 멈추지 않고 원인을 알려 줍니다.

모델은 나중에 Console에서 관리합니다
([모델 기능 수명 주기](../architecture/model-capability-lifecycle-ko.md)). FDAI는 할당량이 사용량에 충분한지 측정하지 않습니다.

## 최초 인벤토리 진행률

Core는 실행되자마자 Azure를 읽기 시작합니다. Console은 이 첫 탐색을 보여 주는 화면을 엽니다.

- 확인, 리소스, 관계, 규칙 단계와 완료를 보여 줍니다. 구독마다 찾은 리소스 수도 보여 줍니다.
- 리소스 수는 먼저 Azure Resource Graph에서 받습니다. 그래서 전체 수는 그 시점에 Azure가 센 값이며, 읽는 동안 바뀔 수 있습니다.
- Core는 진행 상황을 메모리에만 둡니다. Core가 다시 시작되거나 끝난 지 하루가 지나면 보여 줄 것이 없습니다. 첫 스캔을 이미 마친
  설치 환경에서는 다시 나타나지 않습니다.
- Core가 답하지 못하면 화면은 열리지 않습니다.

Console은 `/api/v1/settings/first-discovery`에서 진행 상황을 읽습니다. 코드는
`services_rs/core-control-plane/src/azure_inventory_observer/discovery_progress.rs`에 있습니다. "완료"는 첫 스캔과 첫 규칙 검사가
끝났다는 뜻입니다. FDAI에 읽을 권한이 없는 구독은 알 수 없는 상태로 남습니다.

비공개 AKS 클러스터는 밖에서 읽을 수 없으며, FDAI가 스스로 관측기를 제안하지도 않습니다.
[AKS 아웃바운드 커넥터](../architecture/aks-outbound-connector-ko.md)에 적힌 대로 Console에서 설정해 주십시오.

**구현되지 않은 것:** 첫 스캔을 오래 보관하는 기록과, 그 결과를 따로 확인하는 프로그램입니다.

## 실패, 롤백, 재개

실패한 뒤에는 같은 명령을 다시 실행해 주십시오. 그것으로 부족하면
[배포 복구](../../runbooks/deployment-recovery-ko.md)를 참고해 주십시오. 첫 설치를 자동으로 되돌리는 기능은 없습니다. 테스트 설치를
없애려면 `fdaictl teardown azure`를 쓰십시오. 리소스 그룹 전체를 지웁니다.

## 승인 기준

새 설치 환경을 믿고 쓰기 전에 다음을 직접 확인해 주십시오.

- Console이 열리고 사람들이 알맞은 역할로 로그인합니다.
- 첫 탐색이 끝났고, 기대한 구독마다 수가 나옵니다.
- 알림이 사람에게 도착합니다.
- 데이터베이스 백업을 복원할 수 있습니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구체적인 Azure 리소스와 부트스트랩 순서 | [배포와 온보딩](deploy-and-onboard-ko.md) |
| CLI 설치와 하위 명령 | [설치형 배포 CLI](installable-deployment-cli-ko.md) |
| 호스트, 전송, 접근 선택 | [프로비저닝 실행 프로필](provisioning-execution-profiles-ko.md) |
| 배포 가능성 점검 | [배포 사전 점검](deployment-preflight-ko.md) |
| 모델 기능 선택 | [LLM 전략](../architecture/llm-strategy-ko.md) |
| 지속 인벤토리 의미 | [지속 운영 인스턴스 그래프](../architecture/continuous-operational-instance-graph-ko.md) |
| 단계 간 안전 및 완전성 게이트 | [구독 초기 구성 보증](subscription-genesis-assurance-ko.md) |
