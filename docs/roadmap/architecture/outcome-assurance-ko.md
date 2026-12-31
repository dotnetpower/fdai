---
title: Outcome Assurance
translation_of: outcome-assurance.md
translation_source_sha: 994b6b25734bb810bec6571a16d8563bc3b499d1
translation_revised: 2026-12-31
---
# 결과 Assurance

결과 Assurance는 FDAI 자체에 대한 세 가지 질문에 답하는 읽기 전용 화면입니다. FDAI가 준비되었는지, 한 일이 서비스의
목표에 도움이 되었는지, 규칙을 지켰는지 알려줍니다.

> **현재 상태(2026-12-27 확인):** Rust 버전에는 이 화면이 구현되지 않았고, 요청하는 곳도 없습니다. 필요한 사실 가운데 일부는 다음 절처럼 이미
> 있습니다. Python 계산 코드와 원장은 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/outcome-assurance-ko.md)에 있습니다.
>
> **범위:** 클라우드 운영만 다룹니다. 인력 관리, 교육, CRM, 회사 포트폴리오는 다루지 않습니다.

## 한눈에 보는 설계

1. **운영 준비:** FDAI가 이 서비스를 관찰하고, 결정하고, 되돌리고, 기록하고, 측정할 수 있는가?
2. **목표와의 연결:** 작업이 어떤 목표를 지켰고, 측정한 결과가 그 목표를 움직였는가?
3. **통제:** 작업이 정책, 승인, 되돌리기, 실제 적용 전환 규칙 안에 있었는가?

![한눈에 보는 설계. 주요 단계는 BusinessService and Workload, Operational Objective, DecisionCase and ExpectedEffect, ActionRun, ObservedOutcome, Measured outcome, Readiness evidence, Outcome Assurance projection, Guard and promotion evidence, Read-only console입니다.](../../diagrams/generated/fdai-roadmap-architecture-outcome-assurance-01.ko.svg)

그림은 설계를 보여줍니다.

## 지금 있는 것

| 사실 | Rust 코드 |
|------|-----------|
| 서비스 목표와 오류 예산 사용량 | `services_rs/core-control-plane/src/agent_runtime/agents/objectives.rs` |
| 응답 시간과 허용한 가장 느린 응답 시간의 비교 | `services_rs/core-control-plane/src/agent_runtime/agents/response_times.rs` |
| 인시던트가 이어진 시간과 허용한 복구 시간의 비교 | `services_rs/core-control-plane/src/agent_runtime/agents/recovery_times.rs` |
| 가장 최근 백업의 나이와 허용한 나이의 비교 | `services_rs/core-control-plane/src/agent_runtime/agents/recovery_points.rs` |
| 에이전트가 리소스를 충분히 보는지, 평소처럼 일하는지 | `services_rs/core-control-plane/src/agent_runtime/agents/readiness.rs` |
| 작업 유형이 지금까지 보여준 것 | `crates/core/fdai-agents/src/promotion.rs` |
| 작업 효과의 독립 확인 | `services_rs/core-control-plane/src/agent_runtime/agents/heimdall.rs` |
| 에이전트가 한 일의 주간 검토 | `services_rs/core-control-plane/src/agent_runtime/agents/review.rs` |

서비스 하나와 기간 하나에 대해 이 사실을 합치는 코드는 없습니다.

## 변환 결과 계약

범위 하나, 기간 하나, 그리고 복원력, 변경 안전, 비용 거버넌스 가운데 한 영역에 대해 계산합니다. 참조와 숫자만 담으며
사실의 원본이 되지 않습니다.

### 근거 상태

| 질문 | 상태 | 규칙 |
|------|------|------|
| 준비 | `unknown`, `blocked`, `observed`, `ready` | `ready`에는 필요한 모든 확인의 최신 근거가 필요합니다. |
| 목표와의 연결 | `unattributed`, `partial`, `attributed` | 끝난 모든 이벤트를 기준으로 셉니다. |
| 결과 | `not_connected`, `insufficient_sample`, `measured`, `regressed` | 측정이 먼저입니다. |
| 통제 | `unknown`, `blocked`, `attention`, `healthy` | 정책을 어긴 작업이 하나라도 있으면 `blocked`입니다. |

네 가지 상태를 따로 보여줍니다. 평균을 내면 막힌 것이 가려집니다. 오래된 근거는 `unknown`이 됩니다.

### 목표 귀속

다음 연결이 모두 기록된 이벤트만 목표에 대한 것으로 셉니다.

```text
이벤트 -> 결정 -> 목표 -> 작업 -> 실행 -> 관찰한 결과 -> 측정
```

연결이 빠진 이벤트는 "연결되지 않음"으로 전체 수에 남습니다. 작업 유형의 이름으로 목표를 정하지 않습니다.

## Operator API와 콘솔

계획한 경로는 범위, 영역, 기간을 받는 `GET /kpi/outcome-assurance`이며 읽기만 합니다. Console에는 Overview, Operating
outcomes, Control assurance 화면이 이미 있습니다. 숫자마다 원래 기록으로 가는 링크가 있어야 하며, 숫자가 없으면 어떤
원본이 빠졌는지 알려야 합니다.

## 측정 및 결정 규칙

- 두 기간에 같은 사례 묶음을 씁니다.
- 숫자마다 단위, 사례 수, 범위, 시각이 있습니다.
- 결과가 좋아도 어긴 규칙을 덮을 수 없습니다.
- 정책을 어긴 작업은 항상 0이어야 합니다.
- 예시 데이터는 측정한 값으로 세지 않습니다.
- 이 화면은 순위를 매기지 않고 결정을 바꾸지 않습니다.

워크플로가 이득을 냈다는 주장은 역시 구현되지 않은
[온톨로지 가치 실현](ontology-value-realization-ko.md)을 따릅니다.

## 제공 순서

| 단계 | 내용 |
|------|------|
| OA0 | 위의 계약 |
| OA1 | 서비스 하나에 대해 이미 있는 사실 합치기 |
| OA2 | 읽기 경로와 Console의 링크 |
| OA3 | 변경 안전 시험 하나: 전후의 소요 시간과 사람이 한 일 |
| OA4 | 각자의 근거가 생긴 뒤 복원력과 비용 거버넌스 |

Rust 버전에서는 모든 단계가 남아 있습니다. 이벤트의 95% 이상이 목표에 연결되고, 두 기간이 같은 사례를 쓰고, 실패하거나
되돌린 변경의 비율이 이전보다 높지 않으면 시험이 끝납니다.

## 비목표

- 직원의 능력, 교육, 생산성
- 고객 만족, 매출, 제품 사용
- 새 에이전트나 두 번째 결정 방법
- 모든 것을 합친 점수 하나

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/outcome-assurance.md) |
| KPI 권한과 기준선 규칙 | [goals-and-metrics-ko.md](goals-and-metrics-ko.md) |
| 기존 목표와 결과 모델 | [operating-ontology-ko.md](operating-ontology-ko.md) |
| 액션 안전성과 실제 적용 전환 계약 | [action-ontology-ko.md](../decisioning/action-ontology-ko.md) |
| Dev-to-ops 준비 상태 근거 | [operational-readiness-ko.md](../operations/operational-readiness-ko.md) |
| 읽기 전용 콘솔 경계 | [operator-console-ko.md](../interfaces/operator-console-ko.md) |
