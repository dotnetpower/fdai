---
title: 구현 호환성 기록 (2026-07-06 Standard Set)
translation_of: implementation-plan.md
translation_source_sha: f06d6319b693d60e1919dcd79539a02cd66e7dac
translation_revised: 2026-12-24
---

# 구현 호환성 기록 (2026-07-06 Standard Set)

이 문서는 2026-07-06 제안의 식별자 R1~R7과 M1.2를 설명합니다. 오래된 문서가 아직 이 이름을 인용하기 때문입니다.
계획은 아니며 현재 동작은 연결된 문서에서 다룹니다.

> **현재 상태(2026-12-27 확인):** 아래 표에서 제안을 Rust 코드와 비교합니다. Python 클래스 이름은
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/fork-and-sequencing/implementation-plan-ko.md)에 있습니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 근거 | 참고 |
|------|------|------|------|
| 제안 R1, R2, R3, R4, R6, R7 | not-applicable | [현재 구현 비교](#현재-구현-reconciliation) | 적힌 그대로 채택된 적이 없습니다. |
| M1.2 시작 프로브 | not-applicable | [`rule-catalog/probes/`](../../../rule-catalog/probes/) | 파일 네 개가 있습니다. 읽는 Rust 코드도 확인하는 테스트도 없습니다. |

### 구현 이력

| 날짜 | 상태 | 변경 | 근거 | 남은 작업 |
|------|------|------|------|-----------|
| 2026-08-19 | implemented | 이전 provenance를 재구성하지 않고 구현 원장을 도입했으며, 채택되지 않은 standard-set 제안을 과거 호환성 식별자로 분류하고 테스트되는 M1.2 probe 집합을 보존했습니다. | `current change`; 위에 나열한 현재 owner 문서와 focused 카탈로그 일치 테스트입니다. | 이 과거 기록이 소유하는 구현은 없습니다. 활성 작업은 연결된 owner 문서에 남아 있습니다. |
| 2026-12-27 | not-applicable | 식별자를 Rust 코드와 비교했습니다. 프로브의 일치 테스트는 Python이었으며 없어졌습니다. | `current change`; 소스를 읽어 확인했으며 테스트는 실행하지 않았습니다. | 프로브 파일 네 개가 아직 필요한지 정합니다. |

### 남은 작업

- [ ] 프로브 파일 네 개가 아직 필요한지 정합니다.

## 현재 구현 reconciliation

| 결정 | Rust 버전 | 참고 문서 |
|------|-----------|-----------|
| R1 | 채택되지 않음. 표 하나가 결정합니다. 처음 맞는 규칙을 따르며, 아무도 모르는 사실은 어느 규칙에도 맞지 않습니다. 환경은 사실 가운데 하나입니다. | [위험 분류](../decisioning/risk-classification-ko.md) |
| R2 | 채택되지 않음. 채팅에는 무언가를 쓰는 도구가 없으며 양식을 준비합니다. | [Operator Console](../interfaces/operator-console-ko.md) |
| R3 | 설계로 채택되지 않음. Azure OpenAI 모델용 어댑터 하나가 `crates/adapters/fdai-adapter-cloud/src/lib.rs`에 있습니다. | [프롬프트 구성](../decisioning/prompt-composition-ko.md) |
| R4 | 구현되지 않음 | [Assurance Twin](../operations/assurance-twin-ko.md), [Deployment Preflight](../deployment/deployment-preflight-ko.md) |
| R6 | 채택되지 않음. `operator_memory` 테이블은 감사 로그와 별개이며 Console은 읽기만 합니다. | [프롬프트 구성](../decisioning/prompt-composition-ko.md#operator-기억-파이프라인) |
| R7 | 채택되지 않음. 카탈로그는 `direct_api`, `pr_native`, `tool_call`을 씁니다. 카탈로그 검사는 `pr_manual`도 받아들이지만 이를 쓰는 작업 유형은 없습니다. | [실행 모델](../decisioning/execution-model-ko.md) |

## 과거 standard set 식별자

### 2.1 R1 - Axis D와 G를 Axis A에서 파생

변경이 미치는 범위와 환경을 주된 축 하나에서 계산하려는 제안이었습니다.

### 2.2 R2 - ConsoleTool에서 ActionType 카탈로그 projection

모든 작업 유형마다 채팅에 쓰기 도구를 두려는 제안이었습니다.

### 2.3 R3 - 통합 LlmBinding

모델의 모든 역할에 같은 모양의 어댑터를 쓰려는 제안이었습니다.

### 2.4 R4 - 공유 projection primitive

Assurance Twin과 Deployment Preflight가 변경을 시험하는 방법을 하나로 합치려는 제안이었습니다.

### 2.5 R6 - Audit materialized view로서의 operator memory

운영자가 FDAI에 가르친 내용을 감사 로그에서 계산하려는 제안이었습니다.

### 2.6 R7 - 플래그로 표현하는 manual merge

별도 경로 `pr_manual` 대신 `pr_native`에 플래그를 두려는 제안이었습니다.

## 과거 Wave M1 호환성

### M1.2 Starter probes

카탈로그에는 정확히 다음 네 가지 프로브가 있습니다.

- `vm_traffic_last_5m`
- `storage_access_log`
- `lb_backend_health`
- `blast_radius_classifier`

## 관련 문서

| 학습 주제 | 읽기 |
|-----------|------|
| 현재 권한 계산 | [실행 모델](../decisioning/execution-model-ko.md)과 [위험 분류](../decisioning/risk-classification-ko.md) |
| 현재 운영자 도구 경계 | [Operator Console](../interfaces/operator-console-ko.md) |
| 현재 모델 구성 | [Prompt Composition](../decisioning/prompt-composition-ko.md) |
| 현재 변환 결과를 사용하는 구성 요소 | [Assurance Twin](../operations/assurance-twin-ko.md)과 [Deployment Preflight](../deployment/deployment-preflight-ko.md) |
| 현재 액션 스키마와 실행 경로 | [Action Ontology](../decisioning/action-ontology-ko.md) |
