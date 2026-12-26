---
title: Phase 1 - 규칙 카탈로그와 T0 결정론적 엔진
translation_of: phase-1-rule-catalog-t0.md
translation_source_sha: f69311e3dc1d6dfadc102dcedb2995c6c5bd136f
translation_revised: 2026-11-30
---

# 단계 1 - 규칙 카탈로그와 T0 결정론적 엔진

> **Pure-Rust 워크스페이스 전환:** [ADR-0005](../architecture/decisions/0005-pure-rust-runtime-cutover-ko.md)에 따라 T0 결정론적 엔진과 규칙 카탈로그 파이프라인은 `rule-catalog/` 및 `policies/` 위에서 `crates/core/fdai-domain-core/`와 `services_rs/core-control-plane/`으로 실행합니다.

**목표**: LLM 없이 이벤트의 다수를 해결하는 결정론적 코어(T0) 를 세우고, 첫 자율 버티컬 -
변경 안전성 - 를 완전히 **shadow 모드**(판정자와 로그, 실행 없음) 로 딜리버리. 이 단계는
커버리지와 측정을 구축, 강제(적용) 아님; 강제 적용 승격은 범위 밖이며
[phase-2-quality-and-t1-ko.md](phase-2-quality-and-t1-ko.md) 소속.

이 단계는
[architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) 에
정의된 T0 티어와 규칙 카탈로그를,
[coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md)
의 안전과 코딩 규칙, [generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)
의 고객-비종속 범위 하에 구현. [phase-0-instrumentation-ko.md](phase-0-instrumentation-ko.md)
가 딜리버리하는 원격측정, 베이스라인, 아이덴티티/정책 언블록을 소비하고
[phase-2-quality-and-t1-ko.md](phase-2-quality-and-t1-ko.md) 로 공급.

## 범위

- **범위 내**: 규칙 카탈로그 스키마와 컬렉터, T0 결정론 엔진(policy-as-code + what-if + 표류),
  shadow-mode remediation-PR 생성, 변경 안전성을 위한 out-of-band 변경 감지.
- **범위 밖**: 어떤 enforce-mode 실행, auto-revert, T1/T2 티어, LLM quality 게이트, 지속적 규칙-
  업데이트 파이프라인 - 모두 단계 2로 연기.

## 산출물

- **규칙 카탈로그** (catalog-as-code) - 정규화된 CSP-중립 스키마 + 각 소스를 그 스키마로 매핑하는
  멀티-소스 컬렉터. 첫 authored 규칙들은 [`rule-catalog/catalog/`](../../../rule-catalog/catalog)
  아래 룰 id 하나당 YAML 하나로 배송되며, 각 규칙은 필수 `remediates` 필드로 정확히 하나의
  ActionType 을 exercise: `object-storage.public-access.deny`,
  `object-storage.owner-tag.required`, `secret-store.rotation-overdue`,
  `sql-database.tde-required`. VMSS 비용 규칙 `compute.vm-scale-set.over-provisioned`와 해당
  Rego 정책, 수정 템플릿, `remediate.right-size` 연결은 선택적 Cost Governance 확장이
  소유합니다. 비용 동작이 범위에 포함될 때 Phase 1 기본 재생은 해당 패키지를 명시적으로
  조립합니다. 패키지가 없거나 비활성화되면 비용 자산이 추가되지 않습니다. 로더
  [`services/core-control-plane/src/fdai/rule_catalog/schema/rule.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/rule.rs)
  가 부하 시점에 모든 규칙의 `remediates` / `alternatives` 를 ActionType 카탈로그와,
  `resource_type` 을 CSP-중립 어휘와 교차 검증, **그리고** `policies_root` 가 주어지면
  `policies/` 로 시작하는 모든 `check_logic.reference` 를 디스크에 실제로 존재하는 Rego 파일과
  교차 검증 (실패 시 차단).
- **Authored Rego 정책** - 위 4개 기본 규칙은 각각 자기 `check_logic.reference` Rego 본체와 함께
  [`policies/`](../../../policies) 하위(resource-type 계열별 폴더 하나)에 배송:
  `policies/object_storage/{public_access,owner_tag_required}.rego`,
  `policies/secret_store/rotation_overdue.rego`,
  `policies/sql_database/tde_required.rego`. 모든 모듈은
  `default deny := false` + `deny if { ... }` 엔트리포인트를 내보내기 하고,
  `input.parameters.<name>` 를 authored 기본값과 함께 읽어서 per-assignment 오버라이드
  ([rule-governance-ko.md](../rules-and-detection/rule-governance-ko.md)) 가 규칙 편집 없이 흐르도록 함.

첫 설계는 구현에서 같은 자산 묶음을 확장으로 이동한 뒤에도 과거 VMSS 시드를 기본 목록에
유지했습니다. 두 주장을 함께 유지하면 소유권이 중복되거나 선택적 버티컬이 숨겨진 Phase 1
전제 조건이 됩니다. 수정된 설계는 구현된 패키지 경계를 보존하고 비용 재생에서 패키지를
명시적으로 조립하도록 요구합니다.
- **정본 `resource_type` 어휘** - [`rule-catalog/vocabulary/resource-types.yaml`](../../../rule-catalog/vocabulary/resource-types.yaml)
  가 3개 버티컬 을 커버하는 초기 CSP-중립 식별자 집합을 열거; 로더 + JSON 스키마 는
  `services_rs/core-control-plane/src/rule_catalog/schema/`.
- **초기 ActionType 카탈로그** - [`rule-catalog/action-types/`](../../../rule-catalog/action-types)
  아래 5 개 shadow-mode `ActionType` 인스턴스: `remediate.disable-public-access`,
  `remediate.tag-add`, `remediate.right-size`, `remediate.rotate-secret`,
  `remediate.enable-tde`. 각각 `default_mode: shadow` + 측정 가능한 `promotion_gate` 선언;
  로더 가 부하 시점에 shadow-first 불변식을 강제하여 실수로 `default_mode: enforce` 가
  배송되는 것을 차단.
- **T0 결정론 엔진**: policy-as-code 게이트(OPA/Rego) + what-if(예행 실행) + 표류 감지, 모든
  이벤트에 대해 판정과 인용 규칙 id 발행.
  사전 권한 근거는 control loop에 주입된 clock을 사용하므로 고정 replay는 host wall clock이
  아니라 작업 생성 및 감사와 동일한 시간축에서 최신성을 평가합니다.
  [`services/core-control-plane/src/fdai/core/tiers/t0_deterministic/`](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/tiers/t0_deterministic)
  는 `resource_type` 으로 키잉된 `RuleIndex` (severity-desc 정렬), `T0Engine` 오케스트레이터,
  그리고 `PolicyEvaluator` DI 심을 배송. P1 에 평가기 두 개가 랜딩:
  실패 시 차단 `AbstainEvaluator` (OPA 미설치 환경 대응 대체 경로) 와
  [`OpaRegoEvaluator`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/tiers/t0_deterministic/opa_evaluator.rs)
  - 범위가 제한된 타임아웃 하에 `opa eval --stdin-input --format json` 을 subprocess 로 호출,
  `data.fdai.<derived-path>` 를 조회 해서 `deny` + `deny_reason` 을 해석하는 어댑터.
  바이너리 부재는 fail-fast, 타임아웃/비정상 종료/non-JSON 은 룰 단위 fail-close 라서
  깨진 정책 하나가 카탈로그 전체를 침묵시킬 수 없음. CI 는 checksum-pinned OPA 를 설치
  ([`.github/workflows/ci.yml`](../../../.github/workflows/ci.yml)).
- **Shadow remediation-PR** 경로 - GitOps 딜리버리 어댑터 통해(생성되지만 머지 안 됨).
  5개 Terraform patch 템플릿이
  [`rule-catalog/remediation/`](../../../rule-catalog/remediation) 아래 shipped 룰
  하나당 하나씩 배송; 로더 는 부하 시점에 모든 `remediation.template_ref` 가 디스크에
  존재하는지 교차 검증 (실패 시 차단, `check_logic.reference` 게이트 와 대칭). 실행기
  ([`services/core-control-plane/src/fdai/core/executor/`](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/executor))
  가 나갈 때 모든 안전성 불변식 를 강제:
  `ResourceLockManager` 로 per-resource 직렬화, `Action.idempotency_key` 로 프로세스 내
  dedup, blast-radius 상한 (`ExecutorConfig.max_affected_resources` /
  `max_rate_per_minute`), shadow-only 모드 불변식 (`enforce` 모드 액션 은 변경 없이
  거부), 그리고 모든 최종 경로 에 추가 전용 감사 항목 -
  `PUBLISHED` / `ALREADY_EXISTED` / `ABSTAINED_BLAST_RADIUS` /
  `ABSTAINED_RENDER_ERROR` / `REJECTED_MODE` / `REJECTED_INVARIANT`. 딜리버리 레이어는
  [`GitOpsPrAdapter`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/gitops_pr/adapter.rs) 를 배송 -
  CSP-중립
  [`RemediationPrPublisher`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/remediation_pr.rs)
  프로토콜 의 GitHub REST 구현: Bearer 인증, 쓰기 전 열림 PR 존재 탐색, shadow 가지
  생성 + Contents API 로 patch 커밋, PR 을 **초안** 로 열림 + `shadow` 라벨 +
  `rule:<id>` + `action:<type>`. 머지 안 함, `shadow` 라벨 제거 안 함; 그 경로는 단계 2
  승격 영역.
- **파이프라인 오케스트레이터** -
  [`ControlLoop`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/control_loop/orchestrator.rs) 이 P1 스테이지를 종단 간
  로 배선: [`EventIngest`](../../../crates/core/fdai-domain-core/src/)
  (`idempotency_key` 로 normalize + dedup) →
  [`TrustRouter`](../../../crates/core/fdai-domain-core/src/) (이벤트 의
  `resource_type` 이 룰 과 매칭되면 T0 로 경로, 아니면 abstain) → `T0Engine` →
  [`ActionBuilder`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/executor/action_builder.rs) (발견 사항 →
  `Action`, 안전성 invariants 는 ActionType 에서 파생) → `ShadowExecutor`. 모든 최종
  결과 (`DEDUPED` / `ABSTAINED_ROUTING` / `ABSTAINED_T0` / `EXECUTED` /
  `ABSTAINED_ACTION_BUILD`) 이 추가 전용 감사 기록 를 쓰기; 배송된 룰 + Rego +
  IaC 템플릿이
  [`services/core-control-plane/tests/pipeline/test_control_loop_e2e.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/pipeline/test_control_loop_e2e.py)
  에서 실제 OPA 로 e2e fire (opa 없으면 우아하게 건너뜀).
- **Out-of-band 변경 감지** - 콘솔/수동 변경, 명시적 false-positive 억제 전략과 함께.
- **인벤토리 어댑터 (Azure)** -
  [인벤토리 계약](../architecture/csp-neutrality-ko.md#5-인벤토리-계약---리소스-그래프) 의 Azure 구현:
  Azure Resource Graph 에 대한 **병렬화된 초기 full-scan** (`resource_type` 으로 샤딩, 바운드된
  동시성) + 이벤트 버스에서 소비하는 **Activity-Log 구동 delta**. `ontology_resource` +
  `ontology_link` (`contains`, `attached_to`, `depends_on`) 을 채워서 T0 가 CSP-중립 리소스
  id 를 인용하고 risk-gate 가 그래프 위에서 실제 영향 범위 를 계산할 수 있게 함. 프로토콜
  스캐폴드는 [`services/core-control-plane/src/fdai/shared/providers/inventory.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/inventory.rs)
  에 존재; Azure 어댑터
  [`services/core-control-plane/src/fdai/delivery/azure/inventory.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/azure/inventory.rs)
  는 bounded-concurrency 병렬 샤드 구조, `final=True` atomic-promote 펜스, 그리고
  idempotent-upsert dedup 사전 조건을 제공하고, 실제 Kusto-over-ARG REST 배선은
  [`services/core-control-plane/src/fdai/delivery/azure/arg_query.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/azure/arg_query.rs)
  의 `AzureArgQueryFactory` 가 담당 - CSP-중립 `resource_type` 을 vocabulary 의 `azure_arm_type`
  으로 해석, 주입된 `WorkloadIdentity` 로부터 받은 OIDC 토큰으로
  `POST /providers/Microsoft.ResourceGraph/resources` 호출, 범위가 제한된 페이지 상한 하에서
  `$skipToken` 페이지네이션 follow, 신뢰되지 않는 벤더 속성 를 return 전 truncate.
  Scheduled 수집기는 별도 읽기 전용 신원을 사용하고 direct paged ARM 목록으로
  대체 경로하며 PostgreSQL에 변경할 수 없는 후보를 단계합니다. 최종 fence와 전체 그래프
  검증이 완료된 뒤에만 활성 포인터를 교체합니다. `contains` / `attached_to` /
  `depends_on` 추출은 실제 운영 상태이며 운영 Operator API는 활성 last-known-good 세대만
  제공합니다.
- **픽스처와 회귀 스위트** - 초기 규칙 세트와 감지 경로 커버.
- **프로즌 시나리오 재생 실행 장치** -
  [`services/core-control-plane/tests/scenarios/test_v2026_07_replay.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/scenarios/test_v2026_07_replay.py)
  가 [`services/core-control-plane/tests/scenarios/v2026.07/`](https://github.com/dotnetpower/fdai/tree/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/scenarios/v2026.07) 아래의 모든
  시나리오를 실제 `ControlLoop.process(...)` 로 shipped 카탈로그 + Rego + IaC 템플릿과
  함께 파라미터화 재생 실행. 각 프로즌 시나리오는
  [`services/core-control-plane/tests/scenarios/enrichment/v2026.07/`](https://github.com/dotnetpower/fdai/tree/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/scenarios/enrichment/v2026.07)
  아래의 concrete-payload 오버레이와 페어(P1-replayable) 이거나, 코드 안에 사유
  기재된 `xfail` (T1/T2 또는 risk-gate 미배선). 가드 테스트가 사유 없이 조용히
  스킵되는 시나리오가 없도록 강제.

### 수집기 검토 경계

Phase 1은 소스 가져오기, 내용 기반 주소 스냅샷 보존, 파서 선택, 정규화, 검증, 영속 미러링,
비활성 수집 검토 패키지 게시를 소유합니다. 지원 파서는 `rule-yaml`, `rego`,
`azure-policy-json`, `kube-bench`입니다. `checkov-yaml`, `gatekeeper-templates` 같은 예약
파서 id는 명시적인 미지원 결과를 반환하며 원시 소스를 규칙으로 통과시키지 않습니다.

Phase 2는 shadow 평가, 회귀, Mimir가 통제하는 catalog-as-code 검토, 활성화, 마지막 정상 개정으로
롤백을 소유합니다. 수집 검토 패키지는 출처 이력과 `grants_authority=false`를 전달하며 이를
병합하거나 저장해도 런타임 카탈로그를 변경할 수 없습니다. 첫 설계에서는 수집기 출력을 Phase 1에서
직접 승격하는 방안을 검토했습니다. 이 방식은 관측과 카탈로그 권한을 결합하고 검토를 우회합니다.
수정된 설계는 검토 아티팩트를 비활성 상태로 유지하고 활성화를 별도 Phase 2 전환으로 만듭니다.

## 규칙 카탈로그

### 정규화 스키마

모든 규칙은 소스를 병합·중복제거·버전 관리할 수 있도록 공통 CSP-중립 스키마로 정규화. 필수
필드:

| 필드 | 타입 | 의미 |
|------|------|------|
| `id` | 안정 문자열 | 전역 유일, 소스 독립 규칙 아이덴티티(dedup 기반) |
| `version` | semver | 변경이 추적·역방향 가능; 룰 집합이 규칙 버전 고정 |
| `source` | enum | 원본 카탈로그(Sources 참조) + 고정된 source-priority 랭크 |
| `severity` | enum | `critical` > `high` > `medium` > `low` (우선순위 주도) |
| `category` | enum | 도메인 그룹(예: `security`, `reliability`, `cost`, `config-drift`) |
| `resource-type` | CSP-중립 문자열 | 벤더 특이 ARM 경로가 아닌 정규화된 대상 타입 |
| `check-logic` | 참조/expr | 결정론적 조건식 (OPA/Rego 모듈 참조 또는 표현식) |
| `remediation` | 참조 | IaC/PR 차이 생산하는 교정 템플릿 |
| `remediates` | ActionType id (M:1) | 온톨로지 전달: 매치 시 이 규칙이 제안하는 `ActionType`. 부하 시점에 [`rule-catalog/action-types/`](../../../rule-catalog/action-types) 와 교차 검증; 선택적 `alternatives[]` 는 T2 quality 게이트 만 swap 가능한 대안을 우선순위대로 나열 |
| `provenance` | 객체 | 소스 URL/커밋, imported-at 타임스탬프, 매핑 저자 |

`provenance` 는 감사가능성과 롤백을 위해 필수; `version` 은 나쁜 규칙 세트가 되돌려질 수 있도록
필수(Versioning 참조). 필드는 고객 식별 값을 운반하지 않음; 예시는
[generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md) 에
따라 자리 표시자만 사용.

### 소스

Azure WAF / AKS 기준선 / MCSB / Azure Policy / Advisor, CIS Benchmarks, OPA/Gatekeeper
라이브러리, IaC 스캐너(Checkov, tfsec, KICS, Trivy), kube-bench, 정적 분석기. 각 소스는 네이티브
포맷을 정규화 스키마로 매핑하고 `provenance` 를 기록하는 컬렉터를 가짐. `resource-type` 은
CSP-중립 어휘로 정규화되어 한 프로바이더용으로 작성된 규칙이 다른 곳의 등가 리소스에 대해 평가될
수 있음; 벤더 특이는 규칙이 아니라 프로바이더 어댑터 뒤에 유지.

각 소스가 어디 있는지, 어떻게 fetch되는지, 라이선스 제약, YAML 형상은
[rule-catalog-collection-ko.md](../rules-and-detection/rule-catalog-collection-ko.md) 에 상세.

### 중복제거, 충돌, 우선순위

여러 소스가 하나의 이벤트에 대해 겹치는 규칙을 발행하는 것은 흔함. 해결은 결정론적:

1. **`id` 로 중복제거** ; 여러 소스로부터의 동일 로직은 병합된 `provenance` 있는 하나의 규칙으로
   접힘.
2. **우선순위** - 서로 다른 규칙이 같은 이벤트에 매칭될 때: `severity` 순으로, 다음 `source`
   priority 랭크로; 남은 동점은 더 높은 `version` 으로.
3. **미해결 동점 또는 모순 교정** (한 규칙이 다른 규칙이 적용한 것을 되돌림) 은 auto-select
   대신 **abstain 후 HIL로 escalate** - 불확실할 때는 안전한 쪽을 선택.

충돌 결과는 경쟁 규칙 id와 함께 로그되어 우선순위 결정이 감사 가능.

### 버전 관리

카탈로그는 **catalog-as-code** 로 저장; 각 승격은 rule-set 버전을 고정, 나쁜 세트는 버전으로
되돌릴 수 있음. (*지속적* 수집 → shadow-eval → 회귀 → 승격 파이프라인은 단계 2; 단계 1은
버전된 수동 리뷰 카탈로그를 로드.)

## T0 엔진

엔진은 각 정규화·중복제거된 이벤트(게시 `event-ingest`) 를 평가하고 판정 + 인용 규칙 id 산출.
세 결정론 검사:

- **정책 평가** - 이벤트에 대해 `check-logic` (OPA/Rego) 과 체크리스트 실행; 매칭이 규칙 id
  있는 위반 산출.
- **What-if (예행 실행)** - 후보 교정의 예상 효과를 *적용 없이* 시뮬레이션, 위반을 해결하는지
  확인하고 영향 범위(스코프, 개수, 영향받은 리소스 속도) 계산.
- **표류 감지** - 관측된 리소스 상태를 선언된 IaC/desired 상태와 비교; 표류 델타(추가/제거/
  변경된 속성) 보고.

### 변경 안전성 권한 전 단계 순서

대역 외 변경 안전성 발견 사항의 경우 컨트롤 루프는 원래 T0 발견 사항을 보존한 뒤 다음 순서를
적용합니다. 형식화된 Action을 만들고, 현재 표류 및 what-if 근거를 결합하고, 같은 상관관계 id로
결합 근거를 기록하고, 실행 권한을 평가하고, 통합 risk-gate를 평가하고, 예행 실행 증적을 만든
뒤 모든 후속 안전장치가 허용할 때만 전달합니다. 독립적인 작업 후 관측은 별도 최종 단계로
유지되며 what-if 레코드로 충족할 수 없습니다.

첫 설계에서는 표류 검사를 T0와 병렬로 실행하고 누락 근거를 정보성 레코드로만 처리하는 방안을
검토했습니다. 이 방식은 해결되지 않은 대상이 권한 단계로 계속 진행할 수 있습니다. 수정된
설계는 발견 사항 형성을 독립적으로 유지하지만, 프로바이더가 없거나 실패했거나 근거가 오래됨,
충돌, 미래 시점, 합성, 아이덴티티 불일치, 불완전 상태이면 권한 및 risk-gate 전에 액션을
보류합니다. 유효한 what-if 근거는 관측된 영향 리소스 수를 기존 risk-gate에 제공합니다.
ActionType에 작성된 상한을 측정값처럼 Action에 복사하지 않습니다. 중복 이벤트는 기존 인제스트
멱등성 키와 재생 가능한 안정적 액션 아이덴티티를 유지합니다.

위반 시 엔진은 직접 실행 대신 **교정 PR** 발행; 감사, 롤백, 승인은 git에서 무료. 단계 1
에서 모든 판정은 **shadow only** - PR 머지 안 됨, 상태 변형 안 됨.

## 수정 PR (shadow 모드)

단계 1에서 아무것도 머지되지 않지만, 각 생성된 PR은
[coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md)
의 7개 안전조건을 이미 운반해야 함 - 단계 2가 승격할 때 아티팩트가 enforce-ready:

- **멱등** - 이벤트의 안정 멱등성 키에 keyed; 같은 이벤트에 재생성은 같은 차이, 절대 중복
  변경 아님.
- **롤백 경로** - PR이 이전 desired-state 개정 번호를 참조하여 변경이 단일 후속 PR로 되돌릴 수
  있음.
- **Blast-radius 제한** - what-if 계산 스코프/개수/속도가 PR에 기록되고 상한; 상한 초과 변경은
  HIL-only 표시.
- **감사 엔트리** - 모든 생성된 PR(no-op과 abstain 결과 포함) 이 추가 전용 감사 기록을 씀:
  이벤트 id, 티어(`T0`), 결정, 인용 규칙 id, 멱등성 키, 모드(`shadow`), 롤백 참조.

PR은 `shadow` 라벨되고 초안으로(또는 shadow 브랜치에 대해) 오픈되어 리뷰 가능하지만 정상 흐름으로
병합되지 않습니다.

## Out-of-Band 감지 (변경 안전성)

- **지원 신호**: Phase 1은 `signal_kind=azure.activity_log`인 정규화된 Azure Activity Log
  레코드만 받습니다. Resource Graph, Change Analysis, Deployment Stacks deny-assignment 이벤트,
  IaC 표류 피드는 각자의 권한, 완전성, 최신성 계약이 생길 때까지 지원되지 않는 감지기
  입력으로 유지됩니다. 선언된 미지원 종류는 감사된 `unsupported_signal` 결과를 만들며
  조용히 정상 또는 대역 외 상태로 처리되지 않습니다.
- **귀속**: 각 감지된 변경을 authorized(머지된 교정 PR / 알려진 파이프라인 principal에서
  발원) 또는 out-of-band(수동/콘솔) 로 분류, 행위자 아이덴티티와 상관관계 id 사용하여 파이프라인-
  주도 변경이 오플래그되지 않도록.
- **False-positive 컨트롤**: 궁극적으로 일관된 것과 조정 노이즈(전파 지연, provider-측 auto-heal,
  tag/system-metadata churn) 를 debounce/settling 윈도우로 억제, 변경이 out-of-band 로 선언되기
  전; 억제 사유 기록.
- **false 부정**: 신호 피드는 lag하거나 드롭 가능; 감지 완전성은 측정된 가드(Exit 기준 참조),
  가정 아님.
- **인벤토리 경계**: 인벤토리 최신성은 결정론적 발견 사항 형성을 억제하지 않습니다. Action
  생성 후 risk 판단 전에 평가합니다. 필수 인벤토리가 없거나 오래되면 권한을 HIL 또는
  차단으로 낮추므로 침묵이 발견 사항을 숨기거나 오래된 상태가 실행을 허용할 수 없습니다.

첫 설계는 출시된 완전성 계약 없이 여러 미래 신호 계열을 나열하고 판정 전 인벤토리 순서를
암시했습니다. 이 방식은 관측되지 않은 피드를 거짓 부재로 만들거나 유효한 결정론적 발견 사항을
억제할 수 있습니다. 수정된 설계는 감지를 구현된 Activity Log 계약으로 좁히고 인벤토리
최신성을 액션 권한 경계로 이동하여 자율성을 유지하거나 낮추기만 하도록 합니다.
- **응답 (shadow)**: 정책 위반 리소스의 out-of-band 변경은 *shadow* revert-or-reconcile PR과
  알림 생성; 판단·로그만. Auto-revert와 reconcile-to-IaC 실행은 단계 2 검증까지 게이팅 오프.

## 자율성 레벨

- 모든 것이 **shadow 모드** 로 출시: 엔진은 판단하고 로그; 강제 적용 경로 없음.
- 저위험 auto-merge/조정과 고위험 HIL 라우팅은 `risk-gate` 를 통해 배선되지만 단계 2 승격
  까지 게이팅 오프.
- 이 단계에 property-level 불변식 성립: **shadow 모드는 절대 상태 변형 안 함** - PR 머지 안
  됨, 리소스 변경 안 됨, 테스트에서 단언.

## 테스트 가능성

- **픽스처** 는 정규화 규칙 스키마와 `event-ingest` 이벤트 스키마 따름; 리포 범위 규칙에 따라
  시크릿과 고객 값이 없습니다. 고정된 키/식별자/경로는 ASCII/English를 유지하고
  natural-language 값은 한국어와 영어를 모두 허용합니다. Dedup과 우선순위를 실행하는 다중-소스 오버랩 픽스처, escalate해야 하는
  모순-remediation 픽스처 포함.
- **회귀 스위트** 커버: 정책 판정, what-if blast-radius 계산, 표류 델타, 충돌/우선순위 해결,
  out-of-band 귀속, false-positive 억제.
- **안전-코어 커버리지**: 결정론 엔진과 `risk-gate` 경로가 coding-conventions가 요구하는 높은
  커버리지 바 충족.
- **Property 테스트**: "shadow는 절대 변형 안 함", "교정은 멱등(재적용은 no-op)", "미해결
  규칙 충돌은 절대 auto-select 안 함".

## Exit 기준

각 기준은 서사가 아니라 단계 0 원격측정과 시나리오 세트에 대해 측정 가능:

- 변경 게이트가 고정 단계 0 시나리오 세트에 대해 **shadow** 에서 실행되고 모든 결정 로그됨
  (이벤트 id, 티어, 판정, 인용 규칙 id, 모드).
- 규칙 카탈로그가 정의된 초기 대상 세트(소스별 열거) 를 커버하고 버전 고정; dedup/우선순위가
  픽스처 충돌 케이스를 미해결 auto-select 0으로 해결.
- 교정 PR이 생성되고, 7개 안전조건을 모두 운반하며, 리뷰 가능; shadow에서 어떤 PR도
  병합되지 않습니다.
- Out-of-band 감지가 라벨된 픽스처 세트에 대한 **정밀도와 재현율** 을 보고, false-positive
  억제 비율 기록 - 단계 2가 회귀시키면 안 되는 감지 베이스라인 확립.
- 모든 종단 경로(위반, no-op, abstain, HIL-route) 가 감사 엔트리를 씀; 감사 완전성 단언.
- 어떤 T0 판정도 발사되기 전에 **인벤토리 그래프가 채워짐**: 병렬 full-scan 이 원자적으로
  완료되고 (부분 실패 시 실패 시 차단), 링크는 CSP-중립 어휘 하에 런딩, 검사 재실행은 멱등
  upsert 로 no-op. 검사 사이에는 Azure 리소스 변경이 Huginn을 통해 들어오고 ordered 영속
  오버레이가 리소스, 링크, tombstone delta를 적용합니다. Graph-dependent 액션은 RiskGate에서
  스냅샷과 오버레이 최신성을 읽고 최신성 또는 커버리지가 알 수 없음, degraded, stale이면 HIL로
  경로합니다.
## 의존성

- **단계 0** ([phase-0-instrumentation-ko.md](phase-0-instrumentation-ko.md)): 원격측정 백본
  (이벤트 스키마, 감사/상태/KPI 저장소), 고정 시나리오 세트와 참조 베이스라인, 해결된
  아이덴티티/인가 및 정책-예외 블로커 ([security-and-identity-ko.md](../architecture/security-and-identity-ko.md)).
  T0 shadow 결정은 단계 0 감사 저장소를 통해 로그; 그것 없이 exit 기준은 측정 불가.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/phases/phase-1-rule-catalog-t0.md) |
