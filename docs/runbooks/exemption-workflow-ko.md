---
translation_of: exemption-workflow.md
translation_source_sha: af9330865ad369819286c63addab9d79222f9802
translation_revised: 2026-12-24
title: 예외 워크플로
owner: aw-owners (Owner-tier)
sla: "PR 생성 후 1영업일 이내 승인 결정"
---

# 예외 워크플로

특정 리소스에서 특정 규칙의 적용을 한시적으로 유예할 때 이 절차를 사용합니다. 거버넌스를 바꿀 권한이
있는 사람이 콘솔에서 예외를 승인하면 Core가 적용하고, 모든 변경은 감사 기록에 남습니다.

> **아직 없는 것:** 콘솔에는 이 기능의 화면이 없고 아래 API만 있습니다. `rule-catalog/exemptions/`의
> 파일을 읽는 프로그램과 이를 검사하는 CI 작업이 없으며, 예외가 끝나기 전에 알려 주지 않습니다.

## 언제 예외를 쓰나

예외는 특정 범위의 특정 규칙에 대한 **강제 적용**을 억제합니다.
다음 조건을 모두 충족할 때 사용합니다.

- 규칙은 일반적으로 올바르지만 **이 범위**에는 맞지 않습니다.
- 대상은 리소스 그룹 또는 그보다 좁은 범위로 한정됩니다.
- **예외를 제거할 계획**이 있습니다. 예외는 수정이 아니라 유예입니다.
- 규칙을 적용하지 않을 때의 영향을 이해하고 있으며 영향 범위가 제한되어 있습니다.

규칙 자체가 일반적으로 잘못되었다면 rule-catalog 파이프라인을 통해 **규칙을 폐기**하세요.
자동 실행과 사람 승인을 구분하는 기준이 문제라면 규칙 자체가 아니라 **`risk-classification`을 조정**하세요.

## 역할

- **요청자:** 누구나 예외를 요청하고 이유를 설명할 수 있습니다(예: 이슈).
- **승인자:** 콘솔에 요청을 보낸, 로그인한 사람이 승인자입니다. 요청에 적힌 이름은 무시합니다.
  FDAI는 누가 요청했는지 알 수 없으므로 자신의 요청을 스스로 승인하면 안 됩니다.
- **감사:** 승인과 취소마다 실행한 사람을 감사 기록에 남깁니다.

## 예외 승인

로그인한 상태에서 콘솔에 `POST /api/v1/governance/exemptions`를 보냅니다.

```json
{
  "exemption_id": "ex-example-01",
  "subscription_id": "00000000-0000-0000-0000-000000000000",
  "rule_id": "<rule id>",
  "target_node_id": "<exact resource>",
  "expires_at_ms": 1800000000000,
  "rationale": "Why the rule doesn't fit here, and how the exemption ends"
}
```

다음 경우 콘솔이 요청을 거부합니다.

- 구독이나 리소스가 와일드카드입니다.
- 필수 안전 규칙이거나 예외를 허용하지 않는 규칙입니다.
- 이유가 8자보다 짧습니다.
- 종료 시각이 이미 지났거나 90일보다 멉니다.

Core는 저장된 예외를 30초마다 읽고 자신의 시계로 다시 확인합니다. 읽을 수 없는 기록은 적용하지
않습니다. `GET /api/v1/governance/exemptions`는 모든 예외와 상태를 보여 줍니다.

## 종료

예외는 `expires_at_ms`에 스스로 끝나고 규칙이 다시 적용됩니다. 더 오래 필요하면 새 이유로 새 예외를
승인하세요.

## 취소

`DELETE /api/v1/governance/exemptions/<exemption id>`를 보냅니다. 기록은 `revoked` 상태로 남고
규칙이 다시 적용됩니다.

## 에스컬레이션

예외가 거부됐지만 환경이 실질적으로 위험한 상태이면 `aw-break-glass`로 에스컬레이션합니다.
Conditional Access가 적용되는 단기 권한이고 감사 기록을 남기며, 통제 절차를 우회하는 수단이 아닙니다.

## 참조

| 아티팩트 | 경로 |
|----------|------|
| 설계: 사람의 재정의 | [architecture.instructions.md](../../.github/instructions/architecture.instructions.md#human-override) |
| 예외 파일 스키마(지금은 읽는 프로그램이 없음) | [exemption.schema.json](../../services_rs/core-control-plane/assets/fdai/rule_catalog/schema/exemption.schema.json) |

