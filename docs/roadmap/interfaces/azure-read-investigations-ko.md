---
title: Azure 읽기 조사
translation_of: azure-read-investigations.md
translation_source_sha: adedd3154ff7bb480a30d7780582a55cd7d9e3ef
translation_revised: 2026-09-05
---

# Azure 읽기 조사

이 문서는 Azure에 대한 질문에 어떻게 답하는지 설명합니다. FDAI가 어떤 사실을 모으는지, 그 사실이 얼마나 오래되었을 수
있는지, 질문 하나를 위해 Azure를 읽는 제한된 조사에 무엇이 필요한지 다룹니다.

> **현재 상태(2026-12-27 확인):** 조사 서비스는 Rust 버전에 구현되지 않았습니다. 읽기 조사를 받거나 계획하거나
> 저장하는 Rust 코드가 없습니다. FDAI는 Core가 계속 모으는 기록으로 답합니다. Azure MCP 읽기와 분리된 작업을 포함한
> 제거된 Python 조사는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/azure-read-investigations-ko.md)에서 설명합니다.

## 설계 개요

![설계 개요. 주요 단계는 Operator, Bragi conversation, Read investigation planner, Heimdall investigation, Durable background task, Attenuated read-tool gateway, Resource Graph or inventory, Activity Log, Resource Health, Guest or Monitor logs, Normalized evidence입니다.](../../diagrams/generated/fdai-roadmap-interfaces-azure-read-investigations-01.ko.svg)

그림은 조사 서비스의 설계를 보여줍니다.

## 지금 Azure 질문에 답하는 방법

1. Core가 자기 ID로 Azure를 되풀이해 읽고, 본 것을 시각과 함께 저장합니다.
2. 채팅이 읽기를 최대 네 개 골라 그 기록을 읽습니다.
   [온톨로지 조회 커버리지](ontology-query-coverage-implementation-plan-ko.md)를 참고하세요.
3. 답에 기록과 그 시각을 밝힙니다.

| 질문 | 기록 | 모으는 곳 |
|------|------|-----------|
| 어떤 상태인가? 어떻게 설정되어 있나? | 네트워크 규칙과 피어링을 포함한 리소스와 설정의 인벤토리 | `services_rs/core-control-plane/src/azure_inventory_observer/` |
| 누가 바꾸거나 멈췄나? | 활동 로그와 리소스 변경 | `services_rs/core-control-plane/src/azure_log_observer.rs` |
| Azure 자체가 원인인가? | 리소스 상태와 서비스 상태 | `services_rs/core-control-plane/src/observation_campaign_resource_health.rs`, `services_rs/core-control-plane/src/observation_campaign_service_health.rs` |
| 로그에 어떤 오류가 있나? | 로그 테이블별 오류율과 실패한 Azure 작업. 로그 한 줄 한 줄은 보관하지 않습니다. | `services_rs/core-control-plane/src/azure_log_observer.rs` |
| FDAI가 한 일은 무엇인가? | 감사 로그 | 에이전트 |

모델이 계획을 주지 않으면 채팅은 정해진 단어 규칙을 씁니다. 이때 Azure CLI에 로그인된 컴퓨터나 컨테이너에서만 고정된
읽기 두 가지를 추가로 실행할 수 있습니다. 상태가 좋지 않은 리소스 목록과 AKS 클러스터 목록입니다
(`console_rs/src/repos/chat/part2_format_iso_utc_to_kst.rs`). 사람도 모델도 쿼리를 직접 쓸 수 없습니다.

## 소유권 및 경계

| 부분 | 하는 일 | 하지 않는 일 |
|------|---------|--------------|
| Core | Azure를 읽고 사실을 저장합니다. | 질문에 답하기 |
| Console | 질문에 필요한 저장된 사실을 읽습니다. | 실행기의 ID 사용 |
| Operator 서비스 | 답을 쓰고 확인합니다. | 답을 위해 Azure 읽기 |
| 분리된 실행기 | 승인된 뒤 리소스를 바꿉니다. | 질문을 위해 Azure 읽기 |

## 근거 규칙

지금의 기록에도, 조사를 구현할 경우에도 적용하는 규칙입니다.

- **허용은 도달 가능이 아닙니다:** 포트를 허용하는 네트워크 규칙이 그 포트에 닿을 수 있다는 증거는 아닙니다.
- **기록이 없다고 "아무도 안 했다"는 뜻이 아닙니다:** 활동 로그에 중지가 없어도 아무도 멈추지 않았다는 증거가 아닙니다.
  로그는 늦게 도착하고, 일정 기간 뒤 삭제되며, 머신 안에서 종료한 것은 보여주지 않습니다.
- **시간 순서는 원인이 아닙니다:** 인시던트 직전의 변경은 단서입니다.
- **없는 값은 0이 아닙니다:** 읽을 수 없는 원본은 사용할 수 없다고 밝힙니다.
- **Azure에서 온 글은 데이터입니다:** 지시로 다루지 않습니다.

## 조사 서비스 (설계, 구현되지 않음)

저장된 사실은 몇 분 전 것일 수 있고, 머신 안의 종료 로그처럼 모으지 않는 사실도 있습니다. 조사는 질문 하나를 위해
Azure를 읽습니다.

### 요청과 계획

모델이 질문의 종류와 리소스를 제안하고 코드가 둘 다 확인합니다. 종류는 일곱 가지입니다.

- `resource_state` - 리소스의 현재 상태
- `change_attribution` - 작업을 실행한 주체
- `resource_change_history` - 리소스 하나의 최근 변경
- `platform_health` - Azure가 알리는 자체 가용성
- `guest_shutdown` - 머신 안에서 한 종료
- `network_security` - 네트워크 규칙과 적용되는 곳
- `network_peering` - 네트워크 피어링의 상태

맞는 이름이 없으면 "찾을 수 없음"으로 끝납니다. 여러 개가 맞으면 다른 것을 읽기 전에 되묻습니다. 계획 중간에 리소스를
바꿀 수 없습니다. 종류는 `rule-catalog/vocabulary/investigation-intents.yaml`에 있지만 이를 읽는 Rust 코드는
없습니다.

### 읽기

읽기는 모두 서버가 정합니다. 고정된 쿼리, 시간 한도, 크기 한도, 읽기 전용 ID를 씁니다. 모델은 명령, 쿼리, 구독 id,
주소를 쓰지 않습니다. Azure용 MCP 서버를 읽는 방법으로 추가할 수 있지만 허용 목록에 있는 읽기만 가능합니다.

### 실행 모드

| 모드 | 언제 | 동작 |
|------|------|------|
| 바로 실행 | 20초까지 | 답 하나 |
| 스트리밍 | 20~30초 | 단계를 보여줍니다. |
| 분리 | 더 오래 걸릴 때 | [백그라운드 작업](background-task-sessions-ko.md)으로 실행하고 끝나면 알립니다. |

한도는 시작 값이며 측정한 값이 아닙니다.

### 신원, 권한 확인 및 감사

읽는 쪽은 구성된 범위에 읽기 권한이 있는 자체 ID를 씁니다. 실행기의 ID는 절대 갖지 않습니다. 감사 기록에는 사람,
질문의 종류, 범위, 시각, 결과를 남기고 Azure의 원본 응답은 남기지 않습니다.

### 실패 동작

- **권한이 없을 때:** 그렇게 알립니다. 다른 ID로 시도하지 않습니다.
- **Azure가 요청을 제한할 때:** 시간 한도 안에서 Azure가 알려준 만큼 기다립니다.
- **근거 일부가 없을 때:** 아는 것을 답하고 없는 것을 밝힙니다.
- **프로그램이 멈췄을 때:** 조사를 알 수 없음으로 표시합니다. 스스로 다시 시작하지 않습니다.

## 제거된 버전이 남긴 것

- Terraform이 아직 `operator.read-investigation.requests` 토픽을 만들고
  `FDAI_READ_INVESTIGATION_REQUEST_TOPIC`을 설정합니다. 이를 읽는 Rust 서비스는 없습니다.
- 조사용 데이터베이스 테이블은 이전 마이그레이션이 만들었습니다. 이를 쓰는 Rust 서비스는 없습니다.

## 남은 작업

- [ ] 저장된 사실 외에 질문 하나를 위한 실시간 읽기가 필요한지 정합니다.
- [ ] 필요하다면 지금 아무도 모으지 않는 머신의 종료 로그부터 시작합니다.
- [ ] 필요 없다면 토픽, 설정, 종류 목록을 없앱니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/azure-read-investigations.md) |
| Operator 도구 및 채팅 계층 | [Operator Console](operator-console-ko.md) |
| Detached 조사 수명 주기 | [영속 Background 작업 Sessions](background-task-sessions-ko.md) |
| Isolated 도구 attenuation | [범위가 제한된 작업 Workers](../agents/bounded-task-workers-ko.md) |
| Azure 인벤토리 경계 | [Cloud 프로바이더 Neutrality](../architecture/csp-neutrality-ko.md) |
| 워크로드 신원 separation 및 실제 운영 release 근거 | [Security and 신원](../architecture/security-and-identity-ko.md), [운영 및 검증](../operations/operating-and-verification-ko.md#azure-read-investigation-release-근거) |
