---
title: Ontology Value Realization
translation_of: ontology-value-realization.md
translation_source_sha: 20064dfc5ab9ce4cd368b2a47f9502b4229b61d0
translation_revised: 2026-11-09
---
# 온톨로지 가치 실현

이 문서는 리소스, 관계, 원인에 대해 FDAI가 아는 것이 측정된 이득으로 이어진다는 점을 보여주는 방법과 아직 부족한 것을
설명합니다.

> **현재 상태(2026-12-27 확인):** VR0~VR4 단계는 Python으로 만들어졌고 Python과 함께 제거되었습니다. Rust 버전에는
> 가치 주장, 워크플로 엔진, 온톨로지 함수를 읽는 게이트, 결정 대기열이 없습니다. 모듈 이름과 이전 구현은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/ontology-value-realization-ko.md)에 있습니다.
>
> **권한 경계:** 온톨로지의 결과는 작업을 막을 수 있지만 허용할 수는 없습니다.

## 설계 개요

FDAI는 이미 리소스와 관계와 이력을 알고, 자기가 한 작업의 효과를 확인합니다. 여기서 "몇 분을 줄였다", "얼마를
아꼈다"로 가려면 작업한 프로그램이 아닌 쪽에서 측정한 두 기간을 비교해야 합니다. 이 문서는 그 비교의 규칙을 담습니다.

## 평가

| 영역 | Rust 버전 | 부족한 것 |
|------|-----------|-----------|
| 온톨로지 | Core가 카탈로그의 유형을 읽고 확인해 릴리스로 저장합니다. 리소스와 연결에는 시각이 있습니다. | - |
| 판단 함수 | `decision.blast_radius`, `decision.change_risk`, `decision.cost_of_delay` 세 가지가 선언되어 있습니다. | 계산하는 코드가 없습니다. |
| 변경이 미치는 범위 | Core가 연결을 읽어 변경이 닿을 수 있는 리소스를 찾습니다(`crates/adapters/fdai-adapter-postgres/src/impact_graph_pg.rs`). | - |
| 원인 | Core가 측정값의 흐름을 비교해 가능한 원인을 저장합니다(`services_rs/core-control-plane/src/temporal_causal_worker.rs`). | 선언된 인과 메커니즘은 쓰지 않습니다. |
| 워크플로 | 카탈로그에 파일 17개가 있고 그중 둘이 `ontology-function:` 게이트를 적습니다. | 워크플로를 실행하는 것이 없습니다. |
| 작업 | Forseti가 판단하고, `crates/core/fdai-agents/src/change.rs`에 코드가 있는 작업 유형을 Thor가 실행합니다. | 나머지 작업 유형은 제안으로 남습니다. |
| 효과 | 작업마다 별도의 읽기로 효과를 확인합니다. | - |
| 가치 | Azure Cost Management 비용과 변경의 비용을 저장합니다. | 두 기간의 비교가 없습니다. |

이런 비교가 생기기 전에는 FDAI가 사업 가치를 주장하지 않아야 합니다.

## 결정

1. **매출이 아니라 단위입니다.** 주장은 시간, 한 통화로 된 금액, 건수 가운데 하나입니다.
2. **조건이 같아야 합니다.** 두 기간에 같은 사례 묶음을 쓰고, 두 번째 기간은 끝난 뒤에 측정합니다.
3. **조심스러운 숫자를 씁니다.** 가운데 값이 아니라 95% 범위에서 불리한 쪽 끝을 보고합니다.
4. **독립된 근거만 인정합니다.** 실행기가 스스로 한 말은 세지 않습니다. 정책을 어긴 작업이 하나라도 있으면 주장을
   취소합니다.
5. **시험 데이터는 가치를 증명하지 않습니다.** 코드가 동작한다는 것만 보여줍니다.
6. **한 번에 한 프로세스씩 합니다.** 근거가 생길 때까지 기본값은 아무것도 바꾸지 않는 것입니다.

## 단계

Rust 버전에서는 모든 단계가 남아 있습니다.

| 단계 | 목표 |
|------|------|
| VR0 | 가치 주장을 기록하고 측정한 두 기간으로 확정합니다. |
| VR1 | 선언된 판단 함수를 계산하고 작업을 막는 데 씁니다. |
| VR2 | 조정에 쓰지 않은 사례로 찾은 원인이 얼마나 맞았는지 측정합니다. |
| VR3 | 복원력, 변경 안전, 비용마다 주장을 하나씩 확정합니다. |
| VR4 | 열린 결정을 기다리는 비용 순서로 운영자에게 보여줍니다. |

## 활용 사례 온보딩 절차

VR0이 생긴 뒤에 따를 순서입니다.

1. **데이터 연결:** 인벤토리, 서비스, 변경, 복구 계획
2. **주장 정하기:** 무엇이 어떤 단위로 좋아져야 하는지, 기간과 최소 사례 수
3. **이전 기간 측정**
4. **아무것도 바꾸지 않고 실행**해 FDAI가 했을 일을 검토
5. **프로세스 하나를 켜고** 이후 기간을 측정해 주장을 확정

## 성공 지표

| 지표 | 지금의 Rust | 목표 |
|------|-------------|------|
| 판단 함수를 쓰는 워크플로 | 0 | 2개 이상 |
| 계산되는 판단 함수 | 0 | 3개 |
| 따로 둔 사례에서 맞힌 원인 | 측정하지 않음 | 범위와 함께 보고 |
| 확정된 가치 주장 | 0 | 영역마다 하나 |
| 정책을 어긴 작업 | 여기서 측정하지 않음 | 0 |

## 비목표

- 매출, 고객, 제품 분석
- 가치나 성숙도를 하나로 합친 점수
- 온톨로지 결과나 가치 주장에서 나오는 작업 권한
- 이 저장소에 두는 고객 데이터나 고객의 가격

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구현 현황과 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/ontology-value-realization.md) |
| 결과 projection과 비목표 | [outcome-assurance-ko.md](outcome-assurance-ko.md) |
| 온톨로지 계층과 권한 | [operating-ontology-ko.md](operating-ontology-ko.md) |
| 워크플로우 전달 Wave | [customer-workflow-automation-plan-ko.md](../decisioning/customer-workflow-automation-plan-ko.md) |
| 워크플로우와 제어 루프 | [workflow-control-loop-integration-ko.md](../decisioning/workflow-control-loop-integration-ko.md) |
| 비즈니스 시나리오 | [aks-commerce-business-scenario-ko.md](../operations/aks-commerce-business-scenario-ko.md) |
