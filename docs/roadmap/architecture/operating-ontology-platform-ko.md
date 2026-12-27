---
title: FDAI 온톨로지 안전 인프라
translation_of: operating-ontology-platform.md
translation_source_sha: bdf5b1754419b2bbf8a14d95b9740ad0bb79faf2
translation_revised: 2026-11-04
---
# FDAI 온톨로지 안전 인프라

이 문서는 [FDAI 운영 온톨로지](operating-ontology-ko.md) 아래의 기술 층을 다룹니다. 종류를 선언하고 확인하고 저장하는
방법과, 저장된 사실이 권한이 되지 않게 하는 규칙을 다룹니다.

> **현재 상태(2026-12-27 확인):** Rust 버전은 선언을 확인하고 다이제스트를 붙여 리소스와 함께 PostgreSQL에 저장합니다. 그
> 위의 층은 대부분 Python이었고 구현되지 않았습니다. 보안이 적용된 객체 집합, 호출할 수 있는 타입 함수, 변경 계획, 생성된
> SDK, 궤적, 워크벤치가 그렇습니다. 그 설계는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/operating-ontology-platform-ko.md)에 있습니다.

## 선언 워크벤치 제품 경계

별도 화면으로는 **구현되지 않았습니다.** Console은 종류와 연결을 그래프로(`/ontology/graph`), 실제 리소스를
목록으로(`/ontology/instances`) 보여줍니다. 종류는 pull request로 바꾸며 Console에서는 고칠 수 없습니다.

## 운영 역량 게이트

아래 질문은 워크벤치를 위한 시험이었습니다. 시험 목록과 검사 프로그램은 없어졌습니다.

| 질문 | 지금 답하는 곳 |
|------|----------------|
| 이 종류는 무엇이고 어떻게 연결되는가 | Console의 종류 그래프 |
| 어떤 종류가 여기에 의존하는가 | 답하는 곳 없음 |
| 변경이 어떤 리소스에 닿는가 | 영향 범위 화면과 변경 전 Thor의 확인 |
| 근거가 최신이고 완전한가 | 관찰 시각과 관찰기의 상태 |
| 이 종류에 맞는 작업은 무엇인가 | 작업 유형 카탈로그 |
| 두 릴리스 사이에 무엇이 바뀌었는가 | Git |

## Catalog-owned 인스턴스 변환 결과

Core는 시작할 때 다이제스트가 바뀌었으면 선언을 PostgreSQL에 씁니다(`ontology_catalog_sync.rs`,
`catalog_sync.rs`). 리소스 종류와 분류도 노드로 써서 규칙에서 적용 대상 리소스까지 따라갈 수 있게 합니다
(`catalog_types.rs`). 원본은 Git의 파일입니다. 쓰기에 실패하면 다시 실행해 고칩니다.

## Pod 텔레메트리 경로 런타임

**구현되지 않았습니다.** Kubernetes 객체와 `kubernetes_selects` 같은 연결은 저장하지만, 서비스에서 측정값까지 길을 따라가며
단계마다 판단하는 코드는 없습니다.

## 한눈에 보는 설계

세 가지를 나눕니다. 종류의 뜻, 관찰한 것, 해도 되는 일입니다. 저장된 연결이나 예측은 결정을 더 엄격하게 만들 수 있을 뿐,
변경을 승인하거나 시작하지 않습니다.

## 정확한 타입 신원

모든 선언은 함께 SHA-256 다이제스트가 있는 릴리스가 됩니다
(`crates/core/fdai-domain-core/src/ontology_catalog.rs`의 `build_ontology_release`). 저장된 연결에는 종류의 버전이
있습니다. 예전 기록이 새 릴리스에도 맞는지 확인하는 기능은 구현되지 않았습니다.

## 증명을 포함한 의미 interpretation

**구현되지 않았습니다.** 채팅의 질문을 검증된 계획으로 바꾸지 않습니다.
[온톨로지 질의 범위 구현 계획](../interfaces/ontology-query-coverage-implementation-plan-ko.md)을 참고하세요.

## 의미 인터페이스와 객체 집합

`Operable`, `Recoverable` 같은 인터페이스는 `rule-catalog/vocabulary/interface-types/`에 선언하고 카탈로그를 읽을 때
확인합니다. 인터페이스로 리소스를 고르는 코드는 없습니다. Console과 Core는 SQL로 리소스를 읽습니다.

## 의미 액션과 변경 계획

작업 유형은 [ActionType 계약](llm-strategy-ko.md#actiontype-계약)에서 설명합니다. 자체 다이제스트가 있는 별도 계획은
구현되지 않았습니다. 변경 전에 격리된 Executor가 승인된 요청과 리소스의 현재 상태를 직접 확인합니다.

## 타입이 지정된 온톨로지 함수

`rule-catalog/vocabulary/function-types/`에 함수를 선언하고 카탈로그 확인이 검증합니다. 선언에 따라 함수를 부르는 코드는
없습니다.

## Authority-aware writeback과 변환 결과

| 기록의 종류 | 쓰는 쪽 |
|-------------|---------|
| 규칙, 작업 유형, 어휘 | 검토한 pull request. Core가 PostgreSQL로 복사합니다. |
| 리소스와 연결 | 관찰기만 |
| 결정, 승인, 결과 | 에이전트가 PostgreSQL 이벤트 로그로 |
| 예측과 원인 | 원인을 찾는 작업자. 참고용입니다. |

Azure의 성공 응답은 효과를 증명하지 않습니다. Heimdall이 리소스를 다시 관찰하며, 이 관찰은 Heimdall만 쓸 수 있습니다
(`effect_observation_gateway.rs`). 관찰이 없으면 변경은 확인되지 않은 것으로 봅니다.

## Dynamic 상태와 그래프 효과

작은 시뮬레이터가 값의 복사본에서 가능한 작업을 비교합니다(`assurance_twin_core.rs`). 결과에는
`execution_authority = false`가 있습니다. 저장된 궤적, 전체 실행에 대한 불변 조건, 학습한 효과 모델은 구현되지 않았습니다.
[Assurance Twin](../operations/assurance-twin-ko.md)을 참고하세요.

## 조회, security, SDK 표면

Console은 화면을 보여주기 전에 사람의 역할을 확인합니다. 속성마다 적용하는 규칙과 생성된 Python·TypeScript SDK는
구현되지 않았습니다.

## 운영 상태 전이

리소스의 변경은 `inventory_observation_journal`에, 연결의 이력은 `ontology_topology_bitemporal`에 있습니다. 어떤 기간에
어떤 상태에서 어떤 상태로 바뀌었는지 답하는 함수는 구현되지 않았습니다.

## 제공 순서

더 만들기 전에 빠진 부분 가운데 쓰는 사람이 있는 것을 정합니다. 이전 설계의 순서는 정확한 버전, 객체 집합, 계획, 함수,
writeback, SDK, 궤적이었습니다.

## 검증 매트릭스

| 관심사 | 보여야 하는 것 |
|--------|----------------|
| 권한 | 저장된 사실이나 예측이 변경을 허용하지 못함 |
| 카탈로그 | 잘못된 선언이 있으면 카탈로그를 읽지 않음 |
| 재현 | 같은 파일에서 같은 다이제스트가 나옴 |
| 효과 | 나중의 관찰로만 변경을 확인함 |
| 없는 데이터 | 없는 연결이나 값을 "없음"으로 보지 않음 |

## 판단 함수

선언된 함수 `decision.blast_radius`, `decision.change_risk`, `decision.cost_of_delay`에는 **Rust 코드가 없습니다.** 이를
가리키는 워크플로 파일 두 개의 게이트도 워크플로 엔진이 없어 실행되지 않습니다. Forseti는 대신 위험 표를 씁니다
([위험 분류](../decisioning/risk-classification-ko.md)).

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/operating-ontology-platform.md) |
| 선언 종류 및 런타임 상태/맥락 경계 | [운영 온톨로지 메타모델](operating-ontology-metamodel-ko.md) |
| 기존 의미 및 권한 모델 | [FDAI 운영 온톨로지](operating-ontology-ko.md) |
| 기존 ActionType 안전성 계약 | [액션 온톨로지](../decisioning/action-ontology-ko.md) |
| 런타임 실행 권한 | [실행 모델](../decisioning/execution-model-ko.md) |
| 저장소 및 의존성 경계 | [프로젝트 구조](project-structure-ko.md) |
