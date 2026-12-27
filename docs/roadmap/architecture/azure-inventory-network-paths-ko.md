---
title: 제한된 네트워크의 Azure 인벤토리
translation_of: azure-inventory-network-paths.md
translation_source_sha: ea5c52e94020b8ab608bfbafd900fc32e893f117
translation_revised: 2026-11-30
---
# 제한된 네트워크의 Azure 인벤토리

이 문서는 Azure 인벤토리에 필요한 네트워크와, 네트워크 규칙, 경로, DNS, 권한 부족으로 Azure를 읽지 못할 때 일어나는
일을 다룹니다. 기록 자체는 [인벤토리 계약](csp-neutrality-ko.md#5-인벤토리-계약---리소스-그래프)에 있습니다.

## 설계 요약

막힌 읽기는 빈 구독처럼 보이지 않습니다. FDAI는 마지막 인벤토리를 그대로 두고, 실패한 이유를 밝히며, 리소스 사이의
관계가 필요한 작업을 기다리게 합니다.

## 구현 상태

### 구현 범위

2026-12-27에 Rust 코드와 비교해 확인했습니다.

| 영역 | 상태 | 근거 | 참고 |
|------|------|------|------|
| Azure 읽기와 Azure Resource Manager를 통한 두 번째 방법 | implemented | `services_rs/core-control-plane/src/azure_inventory_observer/` | 아래 일곱 단계 가운데 두 가지가 구현되었습니다. |
| 실패 이유 | implemented | `services_rs/core-control-plane/src/azure_inventory_observer/outcome.rs` | 원본, 종류, HTTP 상태만 저장합니다. |
| 마지막 인벤토리 보호 | implemented | `services_rs/core-control-plane/src/azure_inventory_observer/tombstone_guard.rs` | 리소스가 갑자기 줄어도 아무것도 지우지 않습니다. |
| 최신 인벤토리를 기다리는 작업 | implemented | `services_rs/core-control-plane/src/agent_runtime/agents/safeguards.rs` | 작업 유형에 따로 정하지 않으면 한도는 15분입니다. |
| 서브넷의 네트워크 규칙 | implemented | `infra/modules/network/main.tf`; `infra/bootstrap/main.tf` | 이를 확인하는 Rust 테스트는 없습니다. |
| 샌드박스에서 하는 대체 경로 인증 | not-started | `infra/inventory-network-certification/` | Terraform 파일은 있습니다. 시험 프로그램은 Python이었고 없어졌습니다. |

### 구현 이력

제거된 Python 버전의 샌드박스 실행을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/architecture/azure-inventory-network-paths.md)에 있습니다.

### 남은 작업

- [ ] 제한된 네트워크에서 Resource Graph가 Azure Resource Manager로 바뀌었다가 돌아오는 것을 증명합니다.
- [ ] 샌드박스용 Rust 프로그램을 만들지, Terraform 파일을 없앨지 정합니다.

## 격리된 인증 샌드박스

**Rust 버전에는 구현되지 않았습니다.** `infra/inventory-network-certification/`은 별도 네트워크, 비공개 데이터베이스,
결과를 담는 비공개 저장소를 정의하며 이미 있는 설치 환경은 건드리지 않습니다. 그 안에서 실행할 프로그램은 더 이상
없습니다. 이전 계획과 실행 기록은 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/azure-inventory-network-paths-ko.md)에 있습니다.

## 필수 네트워크 경로

노트북이 아니라 Core가 쓰는 서브넷과 ID로 시험합니다.

| 목적 | 경로 | 참고 |
|---|---|---|
| Azure Resource Graph와 Azure Resource Manager | 관리 엔드포인트로 가는 HTTPS `:443`. 서비스 태그 `AzureResourceManager`, 방화벽, 허용 목록이 짧은 프록시, 리소스 관리용 Private Link를 쓸 수 있습니다. | 데이터 서비스의 프라이빗 엔드포인트로는 해결되지 않습니다. |
| AKS 클러스터 안의 객체 | 클러스터 API로 가는 HTTPS `:443` 또는 Core를 호출하는 클러스터 안의 관찰기 | [AKS 아웃바운드 커넥터](aks-outbound-connector-ko.md)를 참고하세요. |
| 로그인 | 플랫폼의 ID 엔드포인트(예: `AzurePlatformIMDS`) | 이를 위해 비밀을 추가하거나 인터넷을 열지 마세요. |
| DNS | Azure DNS나 자체 확인자 | 이름을 찾았다고 경로가 동작한다는 증거는 아닙니다. |
| 결과 저장 | PostgreSQL로 가는 비공개 경로 | 인벤토리는 공개 Console 주소를 거치지 않습니다. |

두 네트워크가 게이트웨이를 함께 쓰면 게이트웨이 쪽 피어링을 먼저 만들고 양쪽이 모두 연결되었는지 확인합니다.

Terraform은 가상 머신이 있는 서브넷에 네트워크 보안 그룹을 추가합니다. 게이트웨이, 프라이빗 DNS 확인자, 프라이빗
엔드포인트, Container Apps, PostgreSQL의 서브넷은 이를 쓰는 Azure 서비스의 규칙을 따릅니다.

## 순서가 지정된 폴백 단계

| 순서 | 방법 | Rust 버전 |
|------|------|-----------|
| 1 | Core에서 Azure Resource Graph 읽기 | 구현됨 |
| 2 | 네트워크 경로가 있는 다른 작업에서 Resource Graph 읽기 | 구현되지 않음 |
| 3 | Private Link로 Resource Graph 읽기 | 네트워크 구성의 문제이며 별도 코드 없음 |
| 4 | Azure Resource Manager의 목록 | 구현됨. Resource Graph가 금지되었거나 등록되지 않았을 때, 그리고 전체 읽기 사이에 씁니다. |
| 5 | Defender for Cloud 같은 다른 승인된 인벤토리 | 구현되지 않음 |
| 6 | 변경만 읽기 | Resource Graph 변경과 활동 로그를 읽지만 전체 읽기를 대신하지 않습니다. |
| 7 | 예상 상태로 쓰는 Terraform이나 배포 내보내기 | 구현되지 않음 |

두 방법의 결과를 섞어 빈 곳을 말없이 채우지 않습니다. Azure Resource Manager의 목록에는 관계가 대부분 없으므로
인벤토리가 무엇이 빠졌는지 알립니다.

리소스 id는 구독의 해시로 시작합니다. 그래서 두 구독에 같은 이름이 있어도 섞이지 않고 구독 id도 보이지 않습니다.

## 실패 및 최신성 정책

- **이름 붙인 이유:** `forbidden`, `throttled`, `timeout`, `transport`, `provider_not_registered`, `page_cap` 등이
  있습니다. 행이 없는 응답을 오류로 쓰지 않습니다.
- **갑작스러운 감소:** 권한이 만료되면 Azure는 오류 없이 더 적은 행을 돌려줍니다. 범위에 남은 것이 없거나 다섯 개 이상인
  리소스의 절반 이상이 사라지게 되면 FDAI는 아무것도 지우지 않고 자기 권한을 먼저 확인합니다.
- **작업은 기다립니다:** 인벤토리가 너무 오래되었으면 Thor는 변경을 시작하지 않습니다.
- **ID 분리:** 읽는 ID와 리소스를 바꾸는 ID는 다릅니다.

예를 들어 네트워크 규칙이 Azure Resource Manager를 막으면 모든 읽기가 `transport`나 `timeout`으로 끝납니다. Console은
이전 인벤토리를 시각과 함께 보여주고, 변경은 읽기가 성공할 때까지 기다립니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 프로바이더 중립 인벤토리 기록과 세대 규칙 | [CSP-중립성 계약](csp-neutrality-ko.md#5-인벤토리-계약---리소스-그래프) |
| 배포 연결 검사 | [네트워크 연결 매트릭스](../deployment/network-connectivity-matrix-ko.md) |
| 보호 배포 preflight | [배포 Preflight](../deployment/deployment-preflight-ko.md) |
