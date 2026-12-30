---
translation_of: ontology-query-coverage-implementation-plan.md
translation_source_sha: 25a210b30195538f6e82dbbd8e32eb88124e6e46
translation_revised: 2026-11-09
---
# 온톨로지 조회 커버리지 구현 계획

이 계획은 일상적인 말로 한 질문이 온톨로지, 즉 리소스와 관계와 변경의 형식이 정해진 기록에 닿는 방법을 다룹니다. 정해진
단어가 질문의 뜻을 결정하지 않게 하는 것이 목표입니다.

> **현재 상태(2026-12-27 확인):** 이 계획으로 만든 Python 프로그램은 2026-12-08에 제거되었습니다. 의미 문제 프레임,
> 조회 계획과 검증 코드, 조회 목록, 의미 색인, 타입 인스턴스 선택이 여기에 속합니다. Rust 채팅은 같은 문제를 더 작은
> 방식으로 풉니다. 모델이 정해진 원본 목록에서 고르고, 코드가 고정된 쿼리로 읽습니다. 검토와 측정 결과를 포함한 전체
> Python 계획은 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/ontology-query-coverage-implementation-plan-ko.md)에 있습니다.
>
> **권한 경계:** 모델이 읽은 질문의 뜻은 제안입니다. 무엇을 읽을지만 고르며 무언가를 바꿀 권한을 주지 않습니다.

## 설계 개요

![설계 개요. 주요 단계는 Operator turn, SemanticProblemFrame candidate, Active ontology release, Principal-scoped query manifest, Deterministic verifier, Verified OntologyQueryPlan, Bounded task DAG, Authoritative evidence and receipts, Verified answer or explicit limitation입니다.](../../diagrams/generated/fdai-roadmap-interfaces-ontology-query-coverage-implementation-plan-01.ko.svg)

그림은 제거된 설계를 보여줍니다. Rust 채팅은 다음과 같이 동작합니다.

1. 모델이 질문, 짧은 설명이 있는 원본 17개, 리소스 유형과 리소스 그룹과 메트릭의 전체 목록을 받습니다.
2. 모델이 읽기를 최대 네 개 제안합니다. 읽기마다 원본, 이름이나 유형, 기간, 묶는 방법을 적습니다.
3. 코드는 목록에 없는 값을 버리고 어떤 조건을 버렸는지 알립니다
   (`crates/core/fdai-domain-core/src/conversation_grounding/evidence_plan.rs`).
4. 고정된 읽기 쿼리를 PostgreSQL에서 실행합니다(`console_rs/src/repos/chat/evidence_lookup/`).
5. 답을 읽은 기록과 비교합니다.

## 검증된 기준선 및 공백

| 영역 | 지금의 Rust | 부족한 것 |
|------|-------------|-----------|
| 질문의 뜻 | 모델이 만든 계획 하나. 계획이 없으면 정해진 단어 규칙으로 기록을 고릅니다. | 단어 규칙은 이 계획이 없애려던 것입니다. |
| 카탈로그 | Core가 객체, 연결, 함수, 작업 유형을 읽고 확인해 다이제스트가 있는 릴리스로 저장합니다(`services_rs/core-control-plane/src/ontology_catalog_sync.rs`). | 질문이 특정 릴리스에 묶이지 않습니다. |
| 사람별 조회 목록 | 구현되지 않음. 채팅을 쓰는 사람은 모두 같은 원본을 씁니다. | 역할과 목적에 따른 목록 |
| 관계 | Azure와 Kubernetes의 연결. 장애가 미치는 곳과 두 리소스가 연결된 방법을 보여줄 수 있습니다. | 여러 종류의 연결을 거치는 그 밖의 경로 |
| 결과 합치기 | 목록, 건수, 묶음, 시간에 따른 비용이나 메트릭 | 집합 연산과 서로 이어지는 여러 단계 |
| 관계의 이력 | Core가 연결을 본 때와 끝난 때를 저장합니다. | 채팅에서 이전 시점의 연결을 물을 수 없습니다. |
| 메트릭 | 모델이 기록된 메트릭 가운데 고릅니다. | 메트릭마다 검토한 뜻 |
| 뜻으로 찾기 | 리소스에 대해서는 구현되지 않음 | - |
| 커버리지 확인 | 구현되지 않음 | 선언된 모든 유형에 대한 시험 |

## 소유권 및 서비스 경계

| 맡은 일 | Rust에서 맡는 곳 |
|---------|------------------|
| 질문을 받고 기록 읽기 | Console |
| 읽기 제안, 답 쓰기와 확인 | Operator 서비스 |
| 카탈로그, 인벤토리, 연결, 메트릭, 변경 수집 | Core |
| 무언가를 바꾸기 | 질문으로는 절대 하지 않음 |

## 목표 계약

다음 계약은 설계이며 Rust 코드가 없습니다.

### 의미 problem 프레임

무엇을 묻는지 형식에 맞게 적은 것입니다. 질문의 종류, 대상, 재는 값, 기간, 답의 형태, 아직 분명하지 않은 것을
담습니다. 쿼리 글이나 실제 리소스에 대한 주장은 담지 않습니다.

### 온톨로지 조회 계획

허용된 단계로 이루어진 작은 그래프입니다. 객체 고르기, 검토한 연결 따라가기, 집합 합치기, 묶기, 기간 비교가 있습니다.
단계마다 한도를 적습니다. 계획에는 쿼리 글도 변경도 넣을 수 없습니다.

### 복합 읽기 전용 인스턴스 경로

실제 리소스 사이의 경로에 대해 답하려면 경로의 연결마다 근거가 필요합니다. 선언된 연결 유형은 가능한 관계를 보여줄 뿐,
실제 연결이 있다는 증거가 아닙니다.

## 작업 패키지

| ID | 목표 | Rust의 상태 |
|----|------|-------------|
| OQ-00, OQ-01 | 기준선과 공용 계약 | 구현되지 않음 |
| OQ-02 | 정확한 릴리스에서 만든 조회 목록 | 일부. 릴리스를 저장하지만 질문에 쓰지 않음 |
| OQ-03 | 확인된 계획과 실행 코드 | 고정된 읽기로 대신함 |
| OQ-04, OQ-05 | 모델의 제안, 여러 목표, 근거 기록 | 일부. 읽기를 네 개까지 담는 계획 하나 |
| OQ-06 | 뜻으로 찾기 | 구현되지 않음 |
| OQ-07 | Azure 토폴로지 | 구현됨. 피어링, 경로, 프라이빗 엔드포인트, 포함 관계, 의존성 |
| OQ-08 | 관계의 이력 | 일부. 저장하지만 질문에서 쓸 수 없음 |
| OQ-09 | 메트릭과 원인 | 일부. Core가 메트릭의 시간 흐름을 비교하며 결과는 원인이 아니라 단서임 |
| OQ-10 | 단어 규칙 제거 | 끝나지 않음. 계획이 없을 때 여전히 씀 |
| OQ-11 | 커버리지 게이트 | 구현되지 않음 |
| OQ-12 | [추론 컴파일러](ontology-reasoning-compiler-ko.md) | 해당 문서 참고 |

## 병렬 레인 및 병합 지점

계속하기로 정했을 때만 패키지의 순서가 중요합니다. 계약이 먼저이고, 조회 목록과 계획이 다음이며, 단어 규칙 제거가
마지막입니다.

## Competency 시나리오

두 질문은 완전한 해결책이 해야 할 일을 보여줍니다.

### 지난주 이후 요청 양 증가

재는 값을 찾고, 길이가 같은 두 기간을 비교하고, 해당 서비스와 주변의 변경을 찾고, 가능한 원인의 순서를 정합니다.
"요청"이 여러 값을 뜻할 수 있으면 되묻습니다.

### 네트워크 변경 이후 저장소 쓰기 중단

스토리지 계정에서 시작해 여기에 쓰는 대상을 찾고, 변경 전후의 네트워크 경로를 비교하고, 이름 확인, 방화벽, 자격 증명
같은 다른 원인도 확인합니다. 지금 연결이 없다고 해서 이전에도 경로가 없었다고 볼 수는 없습니다.

## 이행, 롤아웃 및 롤백

- 새 동작은 먼저 기존 동작 옆에서 실행하며 답을 바꾸지 않습니다.
- 끄면 단어로 추측하지 않고 답할 수 없다고 정직하게 알립니다.
- 이전 방식은 비교 측정을 마친 뒤에만 없앱니다.

## 검증 및 measure

| 측정 항목 | 목표 |
|-----------|------|
| 근거가 되는 기록이 없는 주장 | 0 |
| 질문으로 실행된 변경 | 0 |
| 잘못된 리소스나 오래된 버전의 기록 | 0 |
| 답, 되묻기, 분명한 거부 중 하나로 끝난 질문 | 100% |
| 물을 수 있거나 물을 수 없는 이유를 밝힌 선언 유형 | 100% |
| 올바른 답 | 언어와 주제별로 측정 |

이 목표를 함께 재는 Rust 게이트는 없습니다. 첫 번째 목표는 답마다 주장 확인이 다룹니다.

### 범위가 제한된 검색 진단

**Rust 버전에는 구현되지 않았습니다.** 뜻으로 찾기의 진단은 Python이었습니다. 무엇을 기록했는지는
[온톨로지 검색 진단](../../runbooks/ontology-retrieval-diagnostics-ko.md)에서 설명합니다.

### 런타임 타입 인스턴스 선택

**Rust 버전에는 구현되지 않았습니다.** 질문을 독립적으로 두 번 읽어 같은 리소스를 골랐을 때만 그 선택을 인정한다는
생각이었습니다. shadow로만 실행했고 답을 바꾼 적은 없습니다. Rust에는 `FDAI_ONTOLOGY_TYPED_SELECTION_SHADOW`
설정을 읽는 코드가 없습니다. 절차와 한계를 포함한 기록은
[Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/ontology-query-coverage-implementation-plan-ko.md)에 있습니다.

이후 버전에서도 지킬 규칙은 다음과 같습니다.

- 모델의 선택은 실제 소속의 증거가 아닙니다. 데이터베이스가 권한을 새로 확인하며 리소스마다 확인합니다.
- 결과가 비었다고 해서 아무것도 없다는 증거는 아닙니다.
- 모델이 다루기에 너무 큰 범위는 말없이 자르지 않고 거부합니다.
- shadow에서 실제 답으로 옮기려면 측정한 근거와 사람의 승인이 필요합니다.

## 판단 함수와 인과 메커니즘

카탈로그는 인과 메커니즘(`rule-catalog/vocabulary/causal-mechanisms.yaml`)과 함수 유형을 선언합니다. 선언했다고
함수를 호출할 수 있는 것은 아닙니다. Rust에서 이를 호출하는 질문은 없습니다.

## 남은 작업

- [ ] 고정된 읽기를 늘릴지, 일반적인 조회 계획을 Rust로 다시 만들지 정합니다.
- [ ] 이전 시점에 리소스가 어떻게 연결되어 있었는지 물을 수 있게 합니다.
- [ ] 단어 규칙이 아직 얼마나 자주 기록을 고르는지 잰 다음 없앱니다.
- [ ] 역할에 따라 원본을 제한합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/interfaces/ontology-query-coverage-implementation-plan.md) |
| 무작위 Console 근거와 현재 릴리스 차단 항목 | [온톨로지 쿼리 무작위 보증](ontology-query-randomized-assurance-ko.md) |
| 목표 질문 계획 수립 및 커버리지 계약 | [계층형 대화 계획](hierarchical-conversation-planning-ko.md) |
| Exact release, ObjectSet 및 타입이 지정된 함수 | [FDAI 온톨로지 안전성 Infrastructure](../architecture/operating-ontology-platform-ko.md) |
| Operating 객체, 관계, 신원 및 시간 | [FDAI 운영 온톨로지](../architecture/operating-ontology-ko.md) |
| Rule-specific 의미 세대 | [Rule 의미 검색](../rules-and-detection/rule-semantic-retrieval-ko.md) |
| Causal 가설 근거 및 종결 | [인과 인시던트 그래프](../rules-and-detection/causal-incident-graph-ko.md) |
| Console 및 서술기 권한 | [FDAI Console 대화](operator-console-ko.md) |
| 질문 논리 형식과 규칙 기반 추론 컴파일 | [온톨로지 추론 컴파일러](ontology-reasoning-compiler-ko.md) |
