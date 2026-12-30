---
title: 위험 분류 (자동 실행 vs 사람 승인 vs 차단)
translation_of: risk-classification.md
translation_source_sha: 9a419350e2d61207c65fcf443ac2f0f42f428adb
translation_revised: 2026-12-26
---

# 위험 분류 (자동 실행 vs 사람 승인 vs 차단)

위험 테이블 `rule-catalog/risk-classification.yaml`은 제안된 변경마다 `auto`, `hil`(사람이 결정), `deny` 중 무엇인지
정합니다. 이 문서는 이 테이블의 형식, 처음 규칙, 소유자, 바꾸는 방법을 설명합니다.

> 아래의 모든 값(비용 한도, 태그 키, 리소스 그룹 이름)은 이 저장소의 **기본값**입니다. 포크에서 바꿀 수
> 있습니다([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

> **현재 상태(2026-12-27 확인):** 일부만 구현되어 있습니다. Forseti는 판정할 때마다
> `crates/core/fdai-agents/src/risk.rs`로 이 테이블을 읽습니다. 처음 일치한 규칙은 변경을 거부하거나, 사람에게 묻거나,
> 더 많은 사람을 요구할 수 있습니다. 판정을 느슨하게 만들지는 않으며, 실제 변경은 여전히 모두 사람이 승인합니다.
> 테이블에 오류가 있으면 테이블은 아무것도 정하지 않고 두 사람이 결정합니다. 판정에는 일치한 규칙, 테이블 버전, 사실
> 값이 저장됩니다.
>
> **구현되지 않은 것:** 6축 상한이 있는 통합 게이트, 커밋마다 테이블을 검사하는 기능, 프로덕션에서 혼자 실행해도 되는
> 변경 목록, 전권 개발 프로필입니다. 그 설계는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/decisioning/risk-classification-ko.md)에 있습니다.
>
> 테이블의 사실 세 가지는 Forseti에서 일치하지 않습니다. `graph_stale`과 `policy_violation`은 나중 단계에서 처리합니다.
> 리소스 그래프가 오래되면 Thor가 변경을 미루고, 어댑터가 거절한 변경은 시작되지 않습니다. 모델의 제안은 항상 사람이
> 결정하므로 `verifier_confidence`도 일치하지 않습니다.

## 테이블이 사는 곳

- **파일**: `rule-catalog/risk-classification.yaml`. Core 프로그램에 함께 컴파일되므로 바꾸려면 새 릴리스가 필요합니다.
  `.github/CODEOWNERS`는 이 파일의 담당으로 GitHub 팀 `fdai-owners`를 지정합니다. GitHub가 실제로 검토자 두 명을 요구하는지는
  저장소의 브랜치 보호 설정에 달려 있습니다
  ([user-rbac-and-identity-ko.md § 5.1](../interfaces/user-rbac-and-identity-ko.md#51-목표-codeowners-단일-승인자-그룹-경로-기반-리뷰어-카운트)).
- **정책 소유자**: Owner 그룹(`owner_group: aw-owners`)입니다. 이 테이블이 모든 작업을 좌우하기 때문입니다.
- **순서**: 처음 일치한 규칙이 이깁니다. 규칙은 가장 엄격한 `deny`에서 `auto` 순서로 두며, 어떤 규칙에도 맞지 않는 변경은
  **`default: hil`**로 떨어집니다.

## Execution-Model 6-axis 상한 과의 관계

**구현되지 않았습니다.** [execution-model-ko.md](execution-model-ko.md)의 설계는 이 테이블 위에 티어, 작업 유형, 영향 범위,
역할, 환경에 따른 제한을 더합니다. 이 제한은 결과를 더 엄격하게만 만들 수 있습니다. 지금 Forseti는 테이블과 함께 다른 검사도
합니다. 예를 들어 FDAI가 리소스를 충분히 볼 수 있는지, 이전 변경 뒤에 어떤 결과가 있었는지, 그 규칙이 보통 얼마나 확실한지를
봅니다. 이 검사는 테이블의 답을 뒤집을 수 없습니다. 예외가 하나 있습니다. 아무것도 바꾸지 않는 shadow 모드에서는, 사람들이
항상 승인한 규칙에 대해서는 더 묻지 않습니다.

사람이 미리 주는 승인인 상시 권한도 구현되지 않았습니다
([에스컬레이션과 상시 권한](escalation-and-standing-authority-ko.md)). 응답이 없으면 아무것도 바뀌지 않습니다.

### 전권 개발 프로필

**구현되지 않았습니다.** 설계에서는 Owner 한 명이 전용 테스트 구독 하나 안에서 모든 것을 승인할 수 있었습니다. 이런 프로필이나
변수 `FDAI_FULL_AUTHORITY_DEVELOPMENT_PROFILE_JSON`을 읽는 프로그램은 없습니다. 운영자가 한 명인
설치 환경을 위한 더 좁은 계획은 [운영자 거버넌스 프로필](operator-governance-profiles-ko.md)에 있습니다.

## 분류 차원

테이블은 변경에 대한 사실을 묻습니다. 알려지지 않은 사실을 묻는 규칙이 하나라도 있으면 테이블 전체를 쓸 수 없습니다.

| 사실 | 형식 | Rust에서 값이 오는 곳 |
|------|------|------------------------|
| `destructive` | bool | 작업 유형이 삭제(delete, drop, purge)나 분리(detach)를 함 |
| `irreversible` | bool | 작업 유형의 `irreversible`. 적혀 있지 않으면 `true`로 봄 |
| `reversible` | bool | 되돌릴 수 없는 작업이 아니고, FDAI가 쓸 수 있는 되돌리기 방법이 있음 |
| `blast_radius` | `resource`, `resource_group`, `subscription` | 작업 유형에 고정된 값. 그래프로 계산하도록 선언했으면 알 수 없는 값으로 남음 |
| `environment` | `prod` 또는 `non-prod` | [환경 감지](#환경-감지환경-detection) 참고 |
| `data_plane_touched` | bool | 작업 유형이 `DataPlaneMutating`을 선언함 |
| `cost_impact_monthly` | 월 USD | 변경 뒤 리소스 비용이 늘어나는 금액. 비용을 올리지 않는 작업 유형이면 0, 그 밖에는 알 수 없음 |
| `allowlist_prod_auto` | bool | 항상 `false`. 사람이 허용할 수 있는 곳이 아직 없음 |
| `graph_stale`, `policy_violation`, `verifier_confidence` | | Forseti에서는 알 수 없음. 위의 상태 설명 참고 |

알 수 없는 사실은 어떤 규칙과도 일치하지 않습니다. `auto`에 필요한 사실을 모르면 변경은 `default: hil`로 떨어집니다.

## 초기 규칙 테이블 (상류 기본)

```yaml
# rule-catalog/risk-classification.yaml (상류 기본; 포크는 임계값 튜닝 가능)
version: 1.0.0
owner_group: aw-owners
rules:
  # ── DENY (절대 실행 안 함) ──
  - id: deny-policy-violation
    if: { policy_violation: true }
    decision: deny
    reason: "policy-as-code verifier rejected the action"
  - id: deny-subscription-blast
    if: { blast_radius: subscription }
    decision: deny
    reason: "no autonomous change spans a full subscription"
  - id: deny-graph-stale
    if: { graph_stale: true }
    decision: deny
    reason: "inventory graph is stale; refuse to act on a possibly-ghost resource"

  # ── HIL (사람 승인 필요) ──
  - id: hil-restart
    if: { restart: true }
    decision: hil
    quorum: 1
    reason: "a restart cannot be undone, but it changes no data and no setting, so one approver decides"
  - id: hil-irreversible
    if: { irreversible: true }
    decision: hil
    reason: "any other irreversible mutation requires an approver quorum >= 2"
    quorum: 2
  - id: hil-destructive
    if: { destructive: true }
    decision: hil
    reason: "delete/drop/purge/detach always requires an approver"
  - id: hil-prod
    if: { environment: prod, allowlist_prod_auto: false }
    decision: hil
    reason: "prod defaults to HIL unless the rule is on the prod-auto allowlist"
  - id: hil-data-plane
    if: { data_plane_touched: true }
    decision: hil
    reason: "data-plane mutations always require an approver"
  - id: hil-cost
    if: { cost_impact_monthly: '>= 100' }
    decision: hil
    reason: "cost impact above the auto threshold"
  - id: hil-resource-group-blast
    if: { blast_radius: resource_group }
    decision: hil
    reason: "RG-wide changes require an approver"
  - id: hil-low-confidence
    if: { verifier_confidence: '< 0.85' }
    decision: hil
    reason: "T2 quality-gate confidence below auto threshold"

  # ── AUTO (승인 없이 실행) ──
  - id: auto-low-risk
    if:
      all:
        - reversible: true
        - blast_radius: resource
        - cost_impact_monthly: '< 100'
        - data_plane_touched: false
    decision: auto
    reason: "reversible, resource-scoped, low cost, control-plane only"

  # ── FAIL-CLOSE ──
  - id: default-hil
    default: hil
    reason: "no matching rule - fail toward safety"
```

**규칙 순서 (MUST)**: `deny` 규칙이 먼저, 다음 `hil`, 다음 `auto`, 다음 `default: hil`
순으로, 마지막에는 나머지 모든 경우를 처리하는 항목을 둡니다. 처음 일치한 규칙을 적용하므로
적용 가능한 규칙 중 가장 엄격한 규칙이 우선합니다. 테이블을 불러올 때 이 순서를
검사합니다. 앞의 더 넓은 규칙에 가려진 규칙은 찾아내지 않습니다.

## 환경 감지(환경 Detection)

FDAI에는 프로덕션을 판단하는 방법이 하나만 있습니다. Forseti는 **리소스 그룹**의 태그를 읽습니다.

- 키는 `fdai:env`입니다. 없거나 비어 있으면 `environment`, 그다음 `Environment`를 봅니다.
- `non-prod`, `nonprod`, `dev`, `test`, `staging`, `qa`는 `non-prod`입니다. 대소문자는 구분하지 않습니다.
- **그 밖의 값, 태그가 없는 경우, 그룹에 속하지 않은 리소스는 모두 `prod`입니다.** 모르는 환경은 가장 위험한 환경으로 봅니다.

리소스 그룹마다 태그를 붙여 주십시오. 태그가 없는 그룹을 막는 Azure Policy가 있으면 도움이 되지만, FDAI가 만들어 주지는
않습니다.

## 다음 환경으로 전환( 핸드오프 대상)

설계에서는 단계를 `dev < test < staging < qa < prod` 순서로 두고, 대상이 프로덕션이면 인계를 더 엄격하게 봅니다.
**구현되지 않았습니다.** Forseti의 인계 검토는 대상 단계를 읽지 않습니다
([operational-readiness-ko.md](../operations/operational-readiness-ko.md)). 환경과 관계없이 심각한 발견 사항은 모두 인계를 막는
문제로 봅니다.

## 비용 영향 임계값

- 비용을 **월 100달러** 이상 늘리는 변경은 사람이 결정합니다.
- 이 값은 작은 변경을 염두에 두고 조심스럽게 정한 처음 값입니다. 테이블에 있으며 pull request로 바꿉니다.
- 비용을 추정할 수 없으면 알 수 없는 사실이 되며, 이때도 사람이 결정합니다.

## Prod-Auto 허용 목록

**구현되지 않았습니다.** 테이블에 조건은 있지만 사실 값이 항상 `false`이므로 프로덕션의 모든 변경은 사람이 결정합니다. 설계의
후보는 빠진 태그 추가, 쓰지 않는 공용 IP 주소 해제, 모든 원본을 허용하는 네트워크 규칙 제거였습니다.

## 변경 프로세스

테이블은 pull request로 바꿉니다.

- 바꿀 때마다 새 `version`과 이유를 적습니다. 두 사람이 검토해야 합니다.
- 테이블을 **느슨하게** 만드는 변경(`auto` 확대, 비용 한도 인상, `deny` 제거)은 검토자 중에 Owner가 있어야 합니다. 더
  엄격하게 만드는 변경은 보통의 검토로 충분합니다.
- 판정에 테이블 버전이 남으므로, 나중에 어떤 테이블이 결정했는지 알 수 있습니다.

이것은 사람이 지키는 규칙입니다. GitHub는 브랜치 보호에 설정된 것만 강제합니다.

### 커밋 게이트가 증명하는 것

**구현되지 않았습니다.** 커밋마다 이전 테이블과 새 테이블을 비교하던 Python 검사는 없어졌습니다. Rust는 Core가 테이블을 불러올
때만 검사합니다. 버전이 있는지, 규칙 ID가 겹치지 않는지, 규칙마다 이유가 있는지, 아는 사실만 묻는지, 승인 인원이 올바른지,
결정의 순서가 맞는지, 마지막에 `auto`가 아닌 기본값이 하나 있는지를 봅니다. 검사에 실패한 테이블은 아무것도 정하지 않습니다.
버전이 올라갔는지, 테이블이 느슨해졌는지는 아무도 검사하지 않습니다.

## 감사

Forseti의 판정에는 일치한 규칙, 그 결정, 필요한 사람 수, 테이블 버전, 알고 있던 모든 사실이 저장됩니다. 여기에 없는 사실은 알 수
없었던 것입니다. 테이블과 판정한 코드의 다이제스트도 저장됩니다. 그래서 나중에 사람이 결정을 다시 따라가 볼 수 있습니다.
이전 판정을 다시 실행하는 프로그램은 없습니다.

## 열림 Decisions

- 업무 시간 같은 시간대도 고려해야 합니까? shadow 결과에서 필요가 보이면 정합니다.
- 포크가 기본값을 느슨하게 바꿔도 됩니까? 권장 사항은 엄격하게 만드는 것은 자유롭게, 느슨하게 만드는 것은 Owner가 정하는
  것입니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/decisioning/risk-classification.md) |
