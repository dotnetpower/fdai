---
translation_of: aks-outbound-connector-deployment-proposals.md
translation_source_sha: adf6113c089479252a2de5b01c1a31a54c750266
translation_revised: 2026-11-04
---

# AKS 아웃바운드 커넥터 배포 제안

이 문서는 프라이빗 AKS 클러스터 안에서 지켜보는 관찰기를 설치하는 방법을 FDAI가 제안하는 과정을 다룹니다. 등록,
전송, 관찰기 자체는 [AKS 아웃바운드 커넥터](aks-outbound-connector-ko.md)에서 설명합니다.

> **현재 상태(2026-12-27 확인):** API로 요청하면 Core가 제안을 계산하고 확인합니다. FDAI가 스스로 요청하지는
> 않습니다. 프라이빗 클러스터를 발견해도 제안이 만들어지지 않고 Console에도 보이지 않습니다. 별도 확인자가 서명한
> 근거도 구현되지 않았습니다. 제거된 Python 버전에는 둘 다 있었습니다.
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/aks-outbound-connector-deployment-proposals-ko.md)을 참고하세요.

## 설계 개요

1. 누군가 클러스터의 네트워크, 구독, 신원 지원, 노드 풀을 적습니다.
2. Core가 관찰기를 설치할 수 있는 방법을 순서대로 돌려주고 방법마다 부족한 것을 알립니다.
3. 사람이 하나를 고릅니다. Core가 다이제스트가 있는 계획을 만들고 쓰기 전에 다시 확인합니다.
4. 사람이 파일을 적용합니다. Core는 아무것도 설치하지 않습니다.

## 제약 기반 배포 제안

코드는 `crates/core/fdai-domain-core/src/aks_outbound_connector/part2_audit_azure_iam_posture.rs`의
`recommend_runtime_deployment_options`이며 요청에 적힌 사실만 씁니다.

| 정하는 것 | 정하는 방법 |
|-----------|-------------|
| 설치 방법 | GitOps, 이미 네트워크 안에 있는 러너, 관리형 배포 호스트, Run Command 한 번 |
| Core에 닿는 방법 | 내부 부하 분산기, 피어링한 네트워크의 내부 부하 분산기, Private Link 서비스 |
| 로그인 | 클러스터가 지원하고 같은 테넌트면 워크로드 ID, 아니면 스스로 갱신되는 인증서 |
| 네트워크 규칙 | Cilium을 쓰는 클러스터면 Cilium 규칙, 아니면 표준 Kubernetes 규칙 |
| 클러스터 안의 권한 | 네임스페이스로 제한한 읽기 허용 목록 |

방법마다 막는 것, 단점, 먼저 있어야 하는 리소스를 적습니다. 없는 사실은 추측하지 않고 없다고 알립니다.

### 구현된 제안 범위

Core가 다음 경로를 제공합니다(`services_rs/core-control-plane/src/aks_outbound_connector.rs`). 운영자의 제어 토큰이
필요하고 항상 `execution_authority: false`로 답합니다.

| 경로 | 결과 |
|------|------|
| `POST /v1/connector/runtime/recommend` | 가능한 방법 |
| `POST /v1/connector/runtime/configure` | 고른 방법에 대한, 다이제스트가 있는 계획. Core가 클러스터의 가장 최근 계획을 보관합니다. |
| `POST /v1/connector/runtime/verify-plan` | 계획이 적힌 클러스터에 아직 맞는지 |
| `GET /v1/connector/runtime/plans/{cluster_ref}` | 보관한 계획 |
| `POST /v1/connector/render` | 별도 보호 코드로 확인한 Kubernetes 파일 |
| `POST /v1/connector/preflight/capacity` | 노드에 자리가 있는지 |
| `POST /v1/connector/audit/iam` | 필요보다 넓은 Azure 권한 |

Console에는 관찰기를 등록하는 화면이 있지만 이 경로를 쓰는 화면은 없습니다.

### 인증된 읽기 사전 점검

**구현되지 않았습니다.** 관찰기가 무엇을 읽을 수 있는지 별도 확인자가 서명해 알리는 설계였습니다. Rust에서는
관찰기가 직접 알아냅니다. 클러스터가 거부한 읽기는 빠진 부분으로 보고합니다.

### 용량 및 저장소 사전 점검

용량 확인은 요청에 적힌 노드와 Pod로 계산합니다. 노드 선택 조건, 테인트, 허용 조건과 CPU, 메모리, Pod 자리를 모두
봅니다. 수량이 없으면 확인을 멈춥니다. 결과가 자리를 예약하지는 않으며 Kubernetes가 Pod를 받아들인다는 증거도
아닙니다.

저장소 확인은 구현되지 않았습니다. 권장하는 관찰기는 Deployment로 실행되며 저장소가 필요 없습니다. 다른 형태인
StatefulSet은 1 GiB 볼륨을 요청합니다.

### 산출물 사전 점검

**구현되지 않았습니다.** 이미지는 사람이 지정합니다. 운영 환경 계획에는 서명된 릴리스에서 다이제스트로 지정한 이미지를
써야 합니다.

### 게이트웨이 수락 사전 점검

등록된 관찰기는 무언가를 보내기 전에 서명한 시험 경로를 호출할 수 있습니다. 응답은 그 순간 네트워크 경로와 서명이
동작한다는 것을 보여줄 뿐, 네트워크 규칙 전반에 대한 증거는 아닙니다.

### Operator 전달 계약

**구현되지 않았습니다.** Core가 제안을 게시하고, Console이 만료될 때까지 보여주고, Teams나 Slack이 버튼 없는 메시지를
하나 받는 설계였습니다. 규칙은 다음과 같습니다. 제안은 만료되고, 같은 메시지가 반복되어도 바뀌는 것이 없으며, 오래된
제안이 새 제안을 대신하지 않고, 메시지가 설치나 승인을 하지 않습니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 상위 설계 | [AKS 아웃바운드 커넥터](aks-outbound-connector-ko.md) |
| 제공 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/aks-outbound-connector-deployment-proposals.md) |
