---
title: Execution 모델
translation_of: execution-model.md
translation_source_sha: 2cb2bb117fa54328097fc20536934e4b5bc83711
translation_revised: 2027-01-02
---

# 실행 모델

FDAI 이 액션 실행 **여부** 와 **방법** 을 결정하는 방식. 이 문서는 통합 RiskGate, 권위적 [risk-classification.md](risk-classification-ko.md) first-match 표가 **6-axis** ActionType 상한 과 결합하는 방식, 4개의 실행기 경로 (PR-native / direct API / PR-manual / 도구 호출), live-blast 탐색 combinator, 그리고 실제 운영 변경이 만족해야 하는 안전성 불변식 를 권위적으로 정의한다.

> 결정-엔진 관계 (권위적): FDAI 은 **하나의** 결정을 가지며, 그것은 **두** 입력을 결합해 생성된다. [risk-classification.md](risk-classification-ko.md)
> first-match 표가 **권위적 기준선** - 발견 사항 feature vector
> (`policy_violation`, `destructive`, `irreversible`, `data_plane_touched`,
> `cost_impact_monthly`, `verifier_confidence`, `blast_radius`,
> `environment`) 를 소비해 `auto | hil | deny` 와 `quorum` 을 반환. 이
> 문서의 6-axis 상한 은 ActionType + 런타임 컨텍스트 (계층, ActionType 상한, static/실제 운영 영향, 역할, env) 를 소비해 전달 별 상한 을 반환. RiskGate 는 둘의 **최소** 을 반환; 어느 쪽도 상대보다 자율성
> 를 raise 못 함. 표는 매트릭스로 대체되지 않음 - 매트릭스는 그 위에
> 계층 된, 절대 raise 안 하는 추가 제약이다.

이 모델의 소비자:

- ControlLoop 과 오퍼레이터-콘솔 조정기 는 액션 전달 전에
  RiskGate 에 ask.
- 각 실행기 경로는 액션의 ActionType 이 선언한 안전성 묶음 를 구현
  ([action-ontology.md](action-ontology-ko.md)).
- 오퍼레이터 콘솔은 `resolved_ceiling` 을 표면 → 오퍼레이터가 시스템
  이 auto / HIL / 거부 를 결정한 이유를 정확히 볼 수 있음.

> 고객-무관: 아래의 모든 상한 기본값, 탐색 표현식, 역할 배정
> 는 자리 표시자. 포크 는
> [action-ontology.md § 7](action-ontology-ko.md#7-포크-재정의-경계)
> 에 문서화된 재정의 경계 으로 tune.
>
> **상태(2026-12-27):** Rust에 일부만 구현했습니다. Forseti는
> [`judge.rs`](../../../crates/core/fdai-agents/src/judge.rs)에서 작업 유형의 상한, 위험 표, 심각도,
> 롤백, 다툼이 있거나 빠진 근거로 각 변경을 판단합니다. 각 항목은 결정을 더 엄격하게만 만들 수
> 있습니다. 격리된 실행기([`provider.rs`](../../../services_rs/isolated-executor/src/provider.rs))는 Azure
> 리소스를 직접 변경합니다. Pull request 경로, 실시간 영향 탐색, MCP 서버 카탈로그, Jira 도구는 Rust
> 코드가 없습니다. `migrated/` 경로 링크와 `.py`로 끝나는 이름은 이전 커밋의 코드입니다.
## 1. 여기서 "execute" 의 의미

이 문서 이전까지, FDAI 이 하는 모든 것은 **shadow** 였음 - 판정자
하고 로그, mutate 절대 안 함. Execute 는 모든 게이트 통과 후 실행기 가
변경 표면 (git PR 병합, Azure ARM API, scripted 롤백 실행기)
를 실제로 호출하는 것. Shadow 모드 는 모든 신규 액션의 기본으로 여전히
유지; 실행 은 promoted 상태, per-action, measured 근거 로
gated, 매 전달 에서 re-check.

4개의 실행 경로 (§5)가 있으며 venue 수명 주기는 Thor 뒤에 유지됩니다([백엔드 설계](../interfaces/execution-backends-ko.md)).

- **PR-native** - 변경이 병합 정책 가 auto-accept 하는 git PR 로
  landing (또는 사람이 수용). 감사 + 롤백 은 git 으로부터.
- **Direct API** - 실행기 가 기반 API 를 직접 호출 (Azure ARM,
  kubectl, Redis). 감사는 감사 로그 에, 롤백 은 ActionType 의
  `rollback_contract` 에.
- **PR-manual** - 변경이 `hil` 라벨 을 carry 하는 PR 로 landing; auto-
  병합 없음, 승인자 가 수용 MUST. 자동화된 검증이 부족한 high-risk
  액션에 사용.
- **도구 호출** - 새 실행기 bypass 없이 `ToolExecutor` 계약을 통해 등록된
  capability-bounded 함수를 호출.

단일 ActionType이 경로를 선언하고 포크는 온톨로지 오버레이로 재정의합니다. 백엔드는 경로나 역할을
추가하지 않으며 risk, Var 승인, 잠금, Vidar 롤백, Saga 감사는 외부에 남고 프로파일은 낮출 수만 있습니다.

## 2. 6-axis 상한 + risk-classification 표

RiskGate 는 **6개 직교 상한 축** 와 권위적 risk-classification 표를
하나의 결정으로 collapse. 각 축 와 표는 독립적으로 자율성 를 낮춤;
최종 결정은 각 입력이 permit 하는 것의 **최소**. 여기서 어느 것도
자율성 를 raise 하지 않음 - 업그레이드 는 실제 적용 전환 파이프라인
([phase-2-quality-and-t1.md § 실제 적용 전환](../phases/phase-2-quality-and-t1-ko.md#실제-적용-전환-shadow--강제-적용))
을 통해, 전달 시간 의 RiskGate 가 아님.

```
authority = min(
  A_risk_table    # risk-classification.md first-match 표 (권위적 baseline; quorum 도 산출)
  A_tier          # T0 | T1 | T2
  A_ceiling       # ActionType.ceiling_by_tier[tier]
  A_static_blast  # ActionType.blast_radius (선언됨)
  A_live_blast    # live probe -> quiet | active | overloaded (Month 1+)
  A_role          # min_role vs principal role (RBAC)
  A_env           # prod -> ActionType.prod_downgrade 별 downgrade
)
```

각 입력은 다음 중 하나 반환:

- `enforce_auto` - HIL 없이 실행 허용.
- `enforce_hil` - 실행 허용하되 사람 승인 필수.
- `shadow_only` - 판정자 하고 로그; 변경 없음.
- `deny` - 진행 안 함; 결정은 hard stop.

최종 **`RiskDecision`**은 최소 상한, 위험 표의 `quorum`, `resolved_ceiling` 감사 내역을
유지합니다. 상한은 내구성 있는 `ActionRun`에 연결되며 Thor는 전달, 승인, 재시작, 실행기 I/O
시점에 다시 확인하고 사람 승인이 `shadow_only`를 높이지 못하게 합니다. 적용 모드에는 인증된
승인자를 허용된 ActionType ID에 매핑하는 `FDAI_PANTHEON_APPROVER_ACTIONS_JSON`도 필요하며,
누락되거나 잘못된 모든 항목은 차단됩니다.

### 2.0 축 A - Risk-classification 표 (권위적 기준선)

`A_risk_table` 은 [risk-classification.md](risk-classification-ko.md) 의
first-match 표를 발견 사항 feature vector 에 대해 평가한 결과. 이 축 는
다음 신호가 평가되는 **유일한** 곳 - 6개 상한 축 는 의도적으로
이들을 재도출하지 않음:

- `policy_violation` (검증기 판정) -> `deny`.
- `destructive` (`operation in {delete, drop, purge, detach}`) -> `hil`.
- `irreversible` (`ActionType.irreversible == true`) -> `quorum: 2` 인
  `hil`.
- `data_plane_touched` (`interfaces include DataPlaneMutating`) -> `hil`.
- `cost_impact_monthly >= $100` -> `hil` (비용 거버넌스 버티컬 게이트;
  이것이 `ops.scale-out` 과 모든 비용-증가 액션이 비용 임계값 를
  clear 하지 않고는 `auto` 갈 수 없는 이유 - §2.8 참조).
- `verifier_confidence < 0.85` (T2 quality-gate 신호) -> `hil`.
- `blast_radius` 와 `environment` 도 여기서 평가되며 그 두 신호의 권위적
  출처 (6-axis static/실제 운영 영향 와 env 축 는 오직 *추가로* 낮출 뿐,
  절대 모순되지 않음).

`A_risk_table` 은 표의 `decision` 을 4 수준 에 매핑해 반환 (`거부 ->
거부`, `hil -> enforce_hil`, `auto -> enforce_auto`) 하고 매치된 룰 id +
`catalog_version` 을 감사 항목 에 carry.

### 2.1 축 B - Tier

Trust 라우터 로부터.

| Tier | 기본 자세 |
|------|-----------------|
| T0 (규칙 기반) | `enforce_auto` 허용 - T0 판정은 policy-as-code 통과 |
| T1 (lightweight 유사도) | 업스트림 카탈로그 상한은 보수적이며 오버레이는 자율성을 낮출 수만 있습니다. 권한 상향은 별도 통제된 실제 적용 전환 경로를 사용하며 dispatch-time 재정의가 아닙니다. |
| T2 (frontier reasoning) | 카탈로그 로더가 T2를 `shadow_only`로 hard-cap합니다. Hard 상한 변경은 검토된 업스트림 정책 변경이며 포크 오버레이가 아닙니다. |

T2 제안기는 trust router가 반환한 후보 규칙 범위 안에서만 동작하므로, 일치하는 규칙이 없는
이벤트는 도달하지 않습니다. T1이 abstain하고, 그 잔여 사례에서 유일한 적응형 단계는 근거만 다루는
T2 근본 원인 분석입니다. 덕분에 모든 T2 제안이 카탈로그 규칙과 그 hard 상한에 묶입니다. 컨트롤 루프는
T2를 건너뛴 이유를 티어 없이 `t2_skip_reason`으로 기록합니다.

### 2.2 축 C - ActionType 상한

ActionType 의 `ceiling_by_tier` 로부터
([action-ontology.md § 2](action-ontology-ko.md#2-스키마)).

### 2.3 축 D - Static 영향 범위

ActionType 의 `blast_radius` 블록. 두 계산 모드:

- `static_enum` - `resource | resource_group | subscription` 중 하나
  ([risk-classification.md](risk-classification-ko.md) 와 공유하는
  CSP-neutral 버킷 vocabulary). 버킷 이 넓을수록 이 축 는 낮은 값
  반환:
  - `resource` -> 자체적으로 자율성 를 낮추지 않음.
  - `resource_group` -> `enforce_hil` 에 상한.
  - `subscription` -> `deny` (어떤 자율 변경도 전체 구독 에
    걸치지 않음; risk-classification 거부 룰과 일치).
- `graph_derived` - 전달 시간 에 인벤토리 그래프로부터 computed.
  `max_affected_resources` 초과 값은 다른 축 와 관계없이 `enforce_hil`
  에 상한.

### 2.4 축 E - 실제 운영 영향 탐색 (월 1+)

`ActionType.live_probe_ref` 가 탐색 를 이름. 탐색 는 세 수준 중
하나 반환 (§4). 대응:

| 탐색 결과 | 상한 에 대한 효과 |
|--------------|-------------------|
| `quiet` | 변경 없음 - static 상한 승리 |
| `active` | `enforce_hil` 에 상한 (사람 approve) |
| `overloaded` | `shadow_only` 에 상한 (defer; 지금은 너무 risky) |

`live_probe_ref` 가 unset 이면 축 는 "no opinion" 반환 - 자체적으로
자율성 를 낮추지 않음.

### 2.5 축 F - 역할 (RBAC)

`ActionType.ceiling_by_tier[tier].min_role` vs 호출 principal 의
resolved 역할 ([user-rbac-and-identity.md](../interfaces/user-rbac-and-identity-ko.md)
로부터):

- principal 이 통상 단계 구조 (`reader < contributor < approver < owner`)
  에서 `min_role` 이상 -> 축 가 계층 기본값 반환.
- principal 이 `min_role` 미달 -> 축 가 `deny` 반환.
- **BreakGlass 는 off-ladder 이며 최상위 rung 이 아님.** BreakGlass 는
  Owner 안에 중첩된 되지 *않은* 별도 Entra 그룹
  ([user-rbac-and-identity.md § 2](../interfaces/user-rbac-and-identity-ko.md#2-롤-모델-4티어--break-glass)).
  활성이고 time-box 된 BreakGlass 권한 부여 는 호출자 가 원래 under-
  privileged 여서 approve 못 했을 HIL 항목 을 *approve 할 자격* 을 얻게
  하지만, `enforce_auto` 를 절대 반환 안 함 - BreakGlass-eligible 호출자
  에 대해 축 는 `enforce_hil` 에 상한. BreakGlass 는 승인 자격을 raise
  하지, 자동화를 raise 하지 않는다.

룰-발화 액션의 경우 "principal" 은 실행기 신원 (시스템 MI); 그
역할 은 조립 시간 에 fixed
([`change.rs`](../../../crates/core/fdai-agents/src/change.rs)에 바꿀 수 있는 항목이 있습니다).

### 2.6 축 G - 환경 (prod downgrade)

`ActionType.prod_downgrade.detection_ref` 가 env-detector 를 이름. "prod"
의 정의를 둘로 만들지 않기 위해, detector 참조 는
[risk-classification.md § 환경 Detection](risk-classification-ko.md#환경-감지환경-detection)
에 정의된 **동일** env classifier (resource-group `environment` tag; 누락/
미인식 tag -> `prod`, fail-safe) 로 해석. Detector 가 대상 리소스에
대해 "prod" 반환 시, 축 는 `prod_downgrade.mode` (전형적으로
`enforce_hil` 또는 `shadow_only`) 에 상한.

`prod_downgrade` 블록 누락은 **`env_scope: non_prod` 를 선언하는 dev-only
ActionType 에 대해서만** 축 를 비활성화; 명시적 `env_scope` 없는
ActionType 은 risk-classification env 신호 (축 A) 를 inherit 하므로,
누락된 블록이 prod auto-execution 으로 silently fail 열림 될 수 없음.

### 2.6a Fail-safe 축 - System 상태 (성능 저하)

일곱 번째 축 인 `system_health` 는 **컨트롤 플레인 이 DEGRADED 일 때만**
존재함 - 하나 이상의 critical 의존성 (감사 저장소, 이벤트 버스,
기반) 의 circuit 차단기 가 trip 된 상태. 자율성 를 `shadow_only`
로 상한 하므로, 실패한 의존성 가 enforce-mode 변경 을 절대 driving
할 수 없음 (시스템 범위의 "fail toward 안전성",
[csp-neutrality.md](../architecture/csp-neutrality.md) 참고). 이 축 는
[`DegradationController.autonomy_permitted()`](../../../services_rs/core-control-plane/src/)
가 `evaluate_execution_authority` 의 `system_degraded` 입력을 통해 공급함;
시스템이 healthy 하면 축 는 생략되고 결정은 byte-identical 한 six-axis
결과와 동일함.

### 2.6b Fail-safe 축 - 비상 정지 (운영자 emergency stop)

여덟 번째 축 인 `kill_switch` 는 **운영자 가 global 비상 정지 를
engage 했을 때만** 존재함 - 모든 auto-execution 을 즉시 halt 하는 의도적
비상 조치 (RBAC `TRIGGER_KILL_SWITCH`). `system_health` 처럼 자율성 를
`shadow_only` 로 상한 하므로 halt 중에는 어떤 액션 도 mutate 하지 않음
(HIL 로 human 경로 는 유지). 이 축 는
[`KillSwitch.is_engaged()`](../../../services_rs/core-control-plane/src/)
가 `evaluate_execution_authority` 의 `kill_switch_engaged` 입력을 통해
공급함; 비상 정지 는 실행기 신원 없이 operable 함 (포크 가 그 상태를
상태 저장소 에 backing) -
[security-and-identity.md](../architecture/security-and-identity.md) 참고.
disengage 상태면 축 는 생략됨 (byte-identical 결과).

### 2.7 결합

각 입력은 위 4 수준 중 하나 반환; RiskGate 는 순서
`enforce_auto > enforce_hil > shadow_only > deny` 에서 **최소** 을
취함 (six 축 와 선택적 `system_health`, `kill_switch` fail-safe 축
전체 대상). 어느 입력 (risk-classification 표 포함) 의 `deny` 든 hard stop;
실행기 는 절대 호출 안 됨. `enforce_hil` 에 동반되는 `quorum` 은 표
필요한 승인 수 과 axis-선언 필요한 승인 수 의 최대값.

### 2.8 비용-증가 ops 액션

지출을 늘리는 `ops.*` 액션 (`ops.scale-out`, 더 큰 계층 로의
`ops.failover-primary`) 은 축 A (risk-classification 표) 가
`>= $100 -> hil` 게이트 를 적용할 수 있도록 ActionType 에
`cost_impact_monthly` 추정을 선언 MUST. 알 수 없음 이거나 임계값 초과
비용 추정을 가진 `ops.scale-out` 은 절대 `auto` 아님; 이는 `direct_api`
fast 경로 를 통해 우회될 수 있는 런타임 ops 에 대해 비용 거버넌스
버티컬 을 권위적으로 유지. 비용 거버넌스 버티컬
([verticals](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/verticals)) 이 추정 함수를 소유;
ActionType 은 그것을 참조만 함.

## 3. 통합 RiskGate

설계에는 RiskGate가 하나 있으며, **두** 트리거 표면(룰-발화와 오퍼레이터-요청,
[action-ontology.md § 4](action-ontology-ko.md#4-트리거-표면) 참조)의 단일 결정 지점입니다.

> 이전 버전에서 순수 combinator 는
> [`ceiling.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/risk_gate/ceiling.rs) (6축),
> [`risk_table.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/risk_gate/risk_table.rs)
> (축 A first-match 표 + `rule-catalog/risk-classification.yaml`),
> [`feature.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/risk_gate/feature.rs)
> (`FeatureVector` 추출기) 로 ship 되고,
> [`authority.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/risk_gate/authority.rs)
> `evaluate_execution_authority()` 가 종단 간 로 통합. 이 함수가 단일
> 파이프라인 `feature -> table (Axis A) -> 6축 min() -> ExecutionAuthorityDecision`.
> [`ControlLoop`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/control_loop/orchestrator.rs) 이 두 모드로
> 호출한다. risk 표 만 배선된 경우 실행 액션당 `risk_gate.shadow_authority`
> 감사 엔트리 1개를 기록 (권한 전용, 판정자+로그, 실행기 경로 무변경).
> risk 표 과 기존
> [`gate.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/risk_gate/gate.rs) `RiskGate` 가
> 모두 배선된 경우, 게이트 (런타임 액션 안전: exemption / precondition /
> 실제 적용 전환) 와 권한 (정책 상한) 를
> [`core/risk_gate/evaluator.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/risk_gate/evaluator.rs)
> `combine()` 이 단일 `UnifiedRiskDecision` 으로 결합하고 (canonical-level
> `min()`, 두 평가기 무변경), 루프가 그 위에서 **라우팅**한다: `deny` 나
> `hil` 결정은 실행기 를 건너뛰고 (전체 결과 `DENIED` / `HIL`, PR 미발행),
> `auto` 만 실행으로 진행. 라우팅된 각 액션은 `risk_gate.unified` 감사
> 엔트리 1개를 기록.

계약:

```python
class RiskGate(Protocol):
    def evaluate(
        self,
        *,
        action_type: OntologyActionType,
        action: Action,
        trigger_kind: TriggerKind,
        tier: TrustTier,
        principal: Principal,
        env: EnvClassification,
        risk_table_result: RiskTableResult,   # Axis A, 사전 계산 (§2.0)
        live_probe_result: ProbeResult | None, # Axis E, 사전 fetch (§4)
        promotion_state: ActionModeRecord,
    ) -> RiskDecision: ...

@dataclass(frozen=True)
class RiskDecision:
    decision: Literal["auto", "hil", "abstain", "deny"]
    mode: Literal["shadow", "enforce"]
    quorum: int                            # Axis A 로부터; 기본 1, irreversible 은 2
    matched_rule_id: str                   # risk-classification 룰 id (또는 "default")
    catalog_version: str                   # 결정 시점 risk-classification.yaml 버전
    execution_path: ExecutionPath          # ActionType 로부터 inherit, lower 강제 MAY
    resolved_ceiling: ResolvedCeiling      # audit-friendly breakdown (§8)
    hil_queue_id: str | None               # decision == "hil" 시 populated
```

- **RiskGate 는 pure, 동기 함수로 유지.** 모든 I/O (실제 운영 탐색,
  `graph_derived` 영향 의 인벤토리 그래프 walk) 는 `evaluate` **이전**에
  수행되어 `live_probe_result` / 사전-resolve 된 영향 로 전달됨. 이는
  항상 같은 결과 (§7) 을 보존하고, `evaluate` 를
  [coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md#safety)
  의 비동기 경계 목록 밖에 두며, 기존 동기
  [`RiskGate.evaluate`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/risk_gate/gate.rs) 와 일치.
  탐색 사전-fetch 는 이미 비동기 인 ControlLoop / 조정기 에서 수행.
- **호환성 경계.** 런타임 안전성 게이트는 타입이 지정된
  `RiskDecision(outcome: RiskDecisionOutcome, ...)`를 유지하고 권한 평가기는
  `ExecutionAuthorityDecision`을 생성합니다. [`evaluator.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/risk_gate/evaluator.py)가 둘을
  `UnifiedRiskDecision`으로 결합하며 호출자는 원본 데이터 클래스의 staged 필드 이행이
  아니라 이 combined 계약을 사용합니다.
- `promotion_state` 는 기존
  [`ActionPromotionRegistry`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/risk_gate/gate.rs)
  로부터 읽기 - shadow-mode ActionType 은 축 가 permit 하는 것과 관계
  없이 `mode` 를 `shadow` 로 clamp.
- `execution_path` 는 ActionType 기본이나 축 (전형적으로 역할 또는
  env 축) 가 downgrade 강제 시 (예: compliance-heavy 포크 가 prod 의
  모든 direct-API ActionType 에 `pr_manual` 강제).
- RiskGate 는 **전달 시도 당 한 번** 호출. 재시도 의 re-check 는
  fresh 전달 (fresh 감사 항목).

### 3.1 오퍼레이터-콘솔 검증기 와의 상호작용

콘솔의 조정기 는 매 write-class 도구 호출 에서 RiskGate 를 재실행
([operator-console.md § 7.2](../interfaces/operator-console-ko.md#72-chat-특화-3-invariant),
불변식 5). 콘솔은 이 경로를 절대 우회하지 않음; "trusted 서술기
shortcut" 없음.

### 3.2 `ActionPromotionRegistry` 와의 상호작용

실제 적용 전환 은 RiskGate 와 직교:

- `ActionPromotionRegistry.mode_of(action_type)` 는 ActionType 이
  enforce-eligible 인지 결정.
- RiskGate 는 그것을 upper 한계 로 취하고 6 축 와 결합. 실제 적용으로 전환된
  ActionType 이 여전히 축 에 의해 `hil` 로 게이트 MAY; 실제 적용 상태
  가 `auto` 를 강제하지 않음.

## 4. 실제 운영 영향 탐색

Static `blast_radius` 는 "이 ActionType 은 리소스 그룹 까지 영향 MAY" 말함;
실제 운영 탐색 는 "이 특정 리소스는 지난 5분 트래픽 0, 그러므로 실제 영향
없음" 말함. Static + 실제 운영 결합은 "실행 중인 NSG 룰 변경은 아무도
호출하지 않을 때 저-영향" 이라는 직관 뒤의 방식.

### 4.1 탐색 선언

탐색 는 [`rule-catalog/probes/`](../../../rule-catalog/probes) 아래 살음:

```yaml
schema_version: "1.0.0"
id: vm_traffic_last_5m
description: "지난 5분 VM 네트워크 throughput 기반 quiet/active/overloaded 반환."
adapter_ref: probe-adapters/azure-monitor       # DI seam id
adapter_payload:                                # adapter-특화; 코어 probe 스키마의
  kql: |                                        # 일부가 아니므로 코어가 CSP-neutral 유지
    AzureMetrics
    | where ResourceId == '{{ target_ref }}'
    | where MetricName == 'Network In Total'
    | where TimeGenerated > ago(5m)
    | summarize p = percentile(Total, 95)
interpretation:
  quiet:      p < 1000000            # <1 MB/5min
  active:     p < 100000000          # <100 MB/5min
  overloaded: p >= 100000000
timeout_seconds: 5
cache_ttl_seconds: 60
```

### 4.2 런타임 형태

RiskGate 는 탐색 를 **오직** 다음 시에만 호출:

- `ActionType.live_probe_ref` 가 집합.
- 다른 축 가 아직 `shadow_only` 또는 `deny` 로 강제하지 않음
  (탐색 비용 는 결정을 실제로 변경 가능할 때만 지불).
- 탐색 캐시가 대상 에 대해 fresh 답변 없음.

탐색 실패 처리 (fail toward 안전성). 탐색 는 *상한 을 낮추는* 축
이지 authorizer 가 아님. 단발 실패 (시간 초과, 어댑터 오류) 시 축 는
`active` 반환 - auto 대신 HIL 을 강제해 탐색 가 blind 인 동안 사람이
확인하게 하되, 오퍼레이터-개시 액션을 hard-stop 하진 않음. Rolling 구간 를
가로지르는 **반복** 실패 (기본 `cache_ttl_seconds * 5` 내 3회) 시 축 는
자신의 자세 를 `shadow_only` 로 에스컬레이트하고 `probe.degraded` 감사
항목 를 쓰기: 지속적으로 blind 한 탐색 는 그 ActionType 을 오퍼레이터가
inspect 할 때까지 실행 중단해야 함을 의미, 무한정 수작업 승인이 아님. 그래도
*전체* 루프 를 fail-close 하진 않음 - degraded 탐색 에 연결 된 ActionType 만.

**재생 는 기록된 결과를 사용, 재질의 안 함.** 디버깅/사개분석을 위해
감사 로그 를 재생 할 때 RiskGate 는 `live_probe_result` 를 기록된
`resolved_ceiling` (§8) 에서 읽기; 탐색 를 다시 호출 MUST NOT. 이는 재생 를
judge-only 이고 정해진 규칙대로 유지
([architecture.instructions.md § 멱등성, 정렬, and 재생](../../../.github/instructions/architecture.instructions.md#idempotency-ordering-and-replay)).

### 4.3 탐색 어댑터 경계

```python
class LiveBlastProbe(Protocol):
    async def measure(
        self,
        *,
        probe_id: str,
        target_ref: str,
        deadline_seconds: float,
    ) -> ProbeResult: ...
```

업스트림 Day-1 는 가짜 `NoOpBlastProbe` (returns "no opinion") ship;
Month-1 은 `AzureMonitorBlastProbe` 추가. 포크 는 프로토콜 을 구현하는
어떤 어댑터 든 연결 MAY.

## 5. 실행기 경로

4 경로가 모든 액션 cover. 셋은 substrate-mutation 단계 구조 를 이룬다
(`pr_native`, `direct_api`, `pr_manual`); ActionType 이 하나를 이름 하고
RiskGate 는 `pr_manual` 로 downgrade MAY (업그레이드 절대 안 함). 네 번째
`tool_call` 은 별도의 함수-호출 표면이다 (§5.6) - 기반 를 mutate 하지
않으므로 그 단계 구조 에 놓이지 않는다.

### 5.1 PR-native (`pr_native`)

- 실행기 가 [`GitOpsPrAdapter`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/gitops_pr/adapter.rs) 로 PR 빌드.
- `auto` 결정 시, PR 은 `hil` 라벨 을 carry 안 함 → 가지 의 auto-merge 정책이 수용.
- `hil` 결정 시, PR 은 `hil` 라벨 을 carry → 승인자 가 콘솔로 병합.
- 감사 + 롤백 은 git 에 lean: revert 커밋 이 롤백 경로.
- PR-native 실행기는 발행기를 호출하기 전에 내용 기반 주소를 가진 예행 실행과 감사 의도를
  영속화합니다. 권위 있는 증적 없는 예외는 최종 `publish_outcome_unknown`을 기록하고
  성공 캐시에 넣지 않은 채 다시 전달합니다. 재시도는 같은 멱등성 키를 사용하므로
  발행기는 새 PR 생성 전에 원격에서 수락된 PR이 있는지 조정해야 합니다.

Best for: 구성 변경, IaC patch, 카탈로그 업데이트, 거버넌스 변경.

### 5.2 Direct API (`direct_api`)

- 실행기 가 기반 API 를 직접 호출 . Rust 실행기는 Azure Resource Manager만 호출합니다.
- `auto` 결정 시, 호출 이 HIL 없이 진행되고 ActionType 의 `stop_conditions` 와 `preconditions` 가 호출 전후로 실행기 에 의해 강제 적용.
  어댑터는 모든 임계값, 구간, seconds, 개수 매개변수를 포함한 완전한 ordered stop-condition 튜플을 받으며 singular 문자열은 호환성 shorthand로만 유지.
- `hil` 결정 시, 실행기 가 HIL 항목 을 큐에 추가 (PR-manual 큐와 동일
  하지만 항목 에 `mutation_target=direct` 로); 승인자 가 콘솔로
  수용; 그 후 실행기 가 전달.
- Rollback 은 ActionType 의 `rollback_contract` 로부터 (`scripted`,
  `pitr`, `snapshot_restore`).
- **멱등성 불변식** - 매 direct-API 호출 은 액션의 안정된
  멱등성 키 사용 (기존 불변식
  [coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md));
  재시도 된 호출 이 double-apply MUST NOT.
- Shadow 관측은 영속 변경 원장을 채우지 않습니다. Process-local 캐시는
  멱등성 키와 모드를 함께 사용하므로, 이후 검토된 실제 적용 전환은 같은 액션을 강제 적용
  모드로 실행할 수 있습니다. 이전 방식 shadow 원장 행은 이 shadow-to-enforce 전환에서만
  무시되며 강제 적용 변경 증적은 계속 권위 있는하여 페이로드 충돌을 거부합니다.
- **업스트림 Azure 게이트웨이 연결** - 개발 operations 게이트웨이 URL과 Easy Auth 대상이
  모두 구성되면 headless 런타임은 enforce-capable `AzureGatewayDirectApiExecutor`를 연결합니다. Core는 `ops.start-vm`, `ops.deallocate-vm`, `ops.scale-out`, `ops.upsert-network-rule`, `ops.delete-network-rule`, `remediate.tag-add`를 지원하고 격리 실행기는 `ops.scale-out`을 제외합니다.
  모든 ActionType은 사람 승인이 필요한 T0 상한과 shadow-first를 유지하며 `config/action-type-runtime-support.json`은 ActionType마다 격리 실행기가 바꿀 수 있는 Azure 유형을 나열합니다. Core 시험이 이 목록을 `fdai_agents::change`에서 만들고, 둘이 다르면 실패합니다. 실행기는 그 밖의 액션 이름을 모두 거절합니다. `dispatch_not_attempted`는 무효과이고 `receipt_timeout`, `execution_unknown`, `awaiting_effect_evidence`는 실패나 성공이 아닌 대기 상태입니다. 현재 개정 증적은 축약 액션 이름이 아니라 버전을 포함한 정확한 `action_type_ref`에 결속됩니다.
  PR, direct-API, 도구, 원격, 작업 흐름, HIL 경로는 원래 상관관계와 제공된 Action ID 및 시도 번호를 보존합니다. Trace는 각 액션 시도를 분리하고 효과가 발생했을 수 있는 HIL 결과는 종료 전에 독립 조정으로 보냅니다. 실행 전 무효과 종료도 프로바이더를 호출하지 않은 채 작업 흐름의 영속 `not_attempted` 결과를 기록합니다. `remediate.tag-add@1.1.0`에서 gateway는 허용된 dev 그룹의 논리 Resource ID 하나를 받아 잠그고 이전 태그 맵을 저장한 뒤 태그 하나를 병합합니다. Reader identity 확인이 일치하지 않으면 snapshot을 복원합니다. 별도 reader 호출은 실행기 receipt가 아닌 Action과 예상 효과를 받습니다. 기존 7일, 50개 표본, 정확도 99%, 정책 위반 0건 gate와 governance 실제 적용 승인은 그대로 유지됩니다.
- **Azure에서 증명** - `crates/core/fdai-agents/src/azure_proofs.json`은 액션과 Azure 유형마다 실제 시험
  리소스에서 변경과 되돌리기를 확인했는지, 확인하지 못했다면 그 이유를 기록합니다. 평소에는 건너뛰는 시험
  `executor_gateway::tests::live_proof`가 태그를 붙인 시험 그룹에만 권한이 있는 ID로 실제 실행기를 실행하고,
  변경 전, 변경 후, 되돌린 후의 값을 따로 읽습니다. 이 기록은 사람을 위한 정보입니다. 권한을 넓히지 않으며
  실제 적용 전환 조건을 대신하지 않습니다. 규칙, 온톨로지, 승인 화면은 이 목록의 같은 문구를 보여 줍니다.
- **Azure가 포기한 장애 조치** - 응답을 받지 못한 장애 조치는 실행기가 다시 보내지 않습니다. Azure가 접수한
  작업이 실패했다고 알리면(예: 앞선 장애 조치 직후의 `ServerBusy`) 바뀐 것이 없으므로, 평소의 간격을 두고
  변경이나 되돌리기를 다시 보냅니다.
- **작업 영역으로 보내는 로그** - `remediate.enable-diagnostic-settings`는 `fdai-logs`라는 진단 설정 하나만
  만들고 다른 설정은 건드리지 않습니다. Azure는 로그 양만큼 요금을 받으므로 규칙이 요구하는 로그만 보내며, 승인
  요청에도 이 사실을 적습니다. SQL 데이터베이스는 같은 변경에서 설정을 만든 다음 감사를 켭니다. 규칙은 작업
  영역을 알 수 없으므로 Forseti가 이 설치에서 읽는 작업 영역 가운데 인벤토리에 있는 첫 번째를 넣습니다. 작업
  영역이 없으면 사람이 할 일로 남고, 작업 영역이 생기면 발견 항목을 다시 판단합니다. 되돌리면 설정을 지우고
  감사를 이전 상태로 돌립니다. 실행기에는 그 리소스와 작업 영역에 대한 Log Analytics
  Contributor 역할이 필요합니다.
- **더 작은 크기** - `remediate.right-size`는 컨테이너 앱의 CPU와 메모리를 절반으로 줄이거나, 확장 집합과 App
  Service 계획의 인스턴스를 하나 줄입니다. 컨테이너가 여러 개이거나 활성 리비전이 여러 개이거나 전용 서버를 쓰는
  앱은 어느 부분이 큰지 알 수 없으므로 그대로 둡니다.
- **데이터베이스의 복제본** - `remediate.enable-zone-redundancy`는 PostgreSQL에 다른 영역의 대기 서버를 켜거나,
  탄력적 풀에 속하지 않은 SQL 데이터베이스의 영역 이중화를 켭니다. SQL 데이터베이스에 대한
  `remediate.enable-backup-protection`은 백업을 다른 지역에도 두도록 요청합니다. Azure는 요청을 바로 받고 48시간
  안에 반영하므로, FDAI는 요청이 들어갔는지 확인하고 발견 항목은 Azure가 끝낼 때까지 열어 둡니다.
- **쓰지 않는 디스크** - `remediate.remove-orphan-resource`는 아무 데도 연결되지 않고, 다른 서비스가 관리하지
  않으며, 마지막으로 쓴 지 30일이 넘은 관리 디스크만 삭제합니다. 실행기가 먼저 즉시 스냅샷을 만들어 보관하고,
  되돌리면 그 스냅샷으로 같은 이름의 디스크를 다시 만듭니다.
- **보안 규칙** - `ops.upsert-network-rule`과 `ops.delete-network-rule`은 사람이 채팅에서 적은 규칙 하나를
  바꿉니다. 실행기는 인터넷에 원격 접속을 여는 규칙, 다른 규칙과 우선순위가 같은 규칙, 모의 실행 뒤에 바뀐 그룹을
  거절합니다. 되돌리면 모든 값이 돌아옵니다.
- **ID의 역할** - `remediate.right-size-role`은 관리 ID가 구독 전체에 가진 역할 하나를 회수합니다. Core는 과한
  역할이 정확히 하나일 때만 제안에 그 역할을 적습니다. 실행기는 자기 권한을 바꾸지 않으며, 다른 소유자가 없는
  구독을 만들지 않습니다.
- **영구 삭제 방지** - Azure가 허용하지 않으므로 `remediate.enable-purge-protection`은 되돌릴 수 없습니다. 승인
  요청에 이 사실을 적습니다.
- **저장소 계정의 TLS** - `remediate.set-tls-policy`에는 설정이 두 가지 있습니다. "HTTPS만 허용"은 되돌리면 이전
  값으로 돌아갑니다. 최소 TLS 버전은 올린 뒤에 되돌릴 수 없습니다. Azure Storage가 2026년 2월부터 TLS 1.0과 1.1을
  거절하기 때문입니다. Forseti는 이 변경에 `state_forward_only` 계약을 붙이고, 승인 요청에도 이 사실을 적습니다. NFS
  공유가 있는 계정은 공유가 끊기므로 실행기가 "HTTPS만 허용"을 거절합니다.
- **부족한 역할** - 권한이 없어 Azure가 변경을 거절하면 실행 기록에 필요한 권한과 가장 작은 기본 제공 역할을
  적습니다. 이 이유로 실패한 되돌리기 연습은 일주일이 아니라 한 시간 뒤에 다시 합니다. 이런 실행은 규칙에 대한
  학습에 쓰지 않습니다.
- **Azure가 포기한 작업** - `ProvisioningDisabled`나 할당량 초과처럼 다시 보내도 달라지지 않는 오류면 변경을 바로
  끝냅니다. 다른 실패는 제한 시간까지 다시 시도합니다.
- **AKS 앱의 이전 버전** - `ops.rollback-kubernetes-rollout`은 Deployment 하나를 사람이 고른 버전으로 되돌립니다.
  Kubernetes가 아직 보관하는 버전만 고를 수 있습니다. 이미지와 지문만 기록하고 설정값은 기록하지 않습니다.
  배포가 일시 중지되어 있거나, 버전이 사라졌거나, Flux나 Argo CD가 배포하는 앱이면 실행기가 거절합니다.
  그 도구가 다시 바꾸기 때문입니다. 실행을 취소하면 바꾸기 전 버전으로 돌아갑니다.
- **로그 보관 기간** - `remediate.set-retention-policy`는 Log Analytics 작업 영역의 대화형 보관 기간을 30일에서
  730일 사이로 바꿉니다. 규칙은 기간을 줄이기만 하고, 더 긴 기간은 사람만 정할 수 있습니다. 기간을 줄여도 Azure는
  30일을 기다린 뒤 데이터를 지우므로 그 안에 취소하면 잃는 데이터가 없습니다.
- **실행기가 없는 조치** - `crates/core/fdai-agents/src/action_outlook.json`은 나머지 ActionType마다 예정인지와
  먼저 필요한 것, 다른 화면에서 처리하는지, 사람이 직접 처리하는지, 더 이상 필요 없는지를 적습니다. 실행기도 항목도
  없는 ActionType이 있으면 시험이 실패합니다. 자동화 적용 심사 화면과 지원 목록이 같은 내용을 보여 줍니다. 이 항목은
  어떤 권한도 주지 않습니다.
- **Long-running 연산 잠금** - ARM `202`는 대상 Blob 임차 기간을 비공개 연산 기록에
  유지합니다. 실행기 상태 polling이 임차 기간을 renew하고 최종 상태를 ETag
  compare-and-swap으로 기록한 후 release합니다. 알 수 없는 상태 URL 조회 필드는 차단합니다.

Best for: 지연 시간 가 중요한 ops 액션 (재시작, 규모, 캐시 플러시).

### 5.3 PR-manual (`pr_manual`)

- PR-native 와 동일하지만 이 PR 에 대해 auto-merge 정책 비활성 (라벨
  `hil` + 명시적 `merge-not-eligible`).
- 축 와 관계없이 사람 검토 필수; 모든 축 에서 `enforce_auto` 라도
  여전히 manual-merge PR 로 landing.
- 매우 high-risk 액션 또는 자동화와 관계없이 모든 변경 이
  reviewable 차이 MUST 인 compliance-heavy 환경에 사용.

Best for: scripted 롤백 있는 irreversible 변경, 포크 가 자동화와
관계없이 두 번째 쌍 of eyes 를 원하는 거버넌스 변경.

### 5.4 전달 시 실행기 선택

```
requested_path = ActionType.execution_path
forced_path = RiskGate.resolved_ceiling.forced_execution_path  # 옵션 axis 출력
final_path = strictest(requested_path, forced_path)
                # 엄격 순서 (속도가 아닌 리뷰-엄격성 기준):
                #   pr_manual > pr_native > direct_api
```

여기서 "strictest" 는 가장 빠른이 아니라 **가장 사람-리뷰-gated** 를 의미:
`pr_manual` (필수 사람 병합) 이 `pr_native` (정책 auto-merge) 보다
엄격하고, 그것이 `direct_api` (차이 없음) 보다 엄격. 축 는 전달 를 이
사다리에서 **위로** (더 많은 리뷰 쪽으로) 만 이동 가능; 지연 시간 를 위해
아래로 절대 이동 못 함. 포크 는 env 축 를 통해 prod 의 모든 전달 를
`pr_manual` 로 강제 가능. 업스트림 은 절대 아래로부터 강제 안 함 (속도를
위해 `pr_manual` 을 `direct_api` 로 lift 안 함).

**`pr_manual` 도달 가능성 (2026-09-29 결정).** 업스트림은 `forced_execution_path`
seam은 제공하지만 좁히는 축 producer는 제공하지 않으며, 출시된 ActionType 중
`pr_manual`을 선언한 것도 없습니다. 따라서 업스트림 기본 구성에서는 이 경로에
도달할 수 없습니다. ActionType이 이 경로를 선언하거나, 포크가 프로덕션 전달을
수동 병합으로 강제하는 것과 같은 좁히는 축을 연결할 때만 도달할 수 있습니다.
어떤 환경에 수동 병합이 필요한지는 제품 기본값이 아니라 배포 정책이므로 업스트림은
기본 producer를 추가하지 않습니다. 경로 동등성 근거는 출시된 경로를 주장하는 대신
합성 좁히는 축으로 `pr_manual`을 실행합니다.

**대체 경로 멱등성.** `direct_api`는 side-effect 전 또는 권위 있는 no-effect 증적 후에만 고정된 멱등성 키로 `pr_manual` 대체 경로할 수 있습니다. 시간 초과, lost 응답 또는 accepted
비동기 요청은 연산 기록, 대상 잠금 및 pending 결과를 유지하며 권위 있는 상태를
조정합니다. 최종 증적 전에는 다른 변경 경로를 열지 않고 exhaustion은 자동화 보류로 escalate합니다.

### 5.5 사람 승인 왕복 (보류 and 재개)

RiskGate 가 `hil` 을 반환하면 실행기 는 실행되지 않고 컨트롤 루프 은
사람을 기다리며 블록 하지 않는다. `HilResumeCoordinator`
(`core/hil_resume`) 는 **보류 and return** 모델을 적용한다:

1. **보류** - 전체 `Action` (+ 룰 id, submitter, 상관관계 id) 을
   opaque `approval_id` 하에 `status=pending` 으로 `StateStore` 에
   직렬화;
2. **push** - `HilChannel` (Teams / Slack) 로 A1 승인 카드 전달;
   배달 실패는 액션을 parked + 복구 가능 상태로 남기며 실행하지 않음;
3. **감사** - `hil.requested` 엔트리 기록 후
   `ControlLoop.process(...)` 는 블록 없이 `hil` 반환.

이후 결정(ChatOps 콜백 또는 poll)이
`HilResumeCoordinator.resolve(approval_id, decision, approver_oid)` 를
구동한다:

- **APPROVE** - parked `Action` 을 복원(`model_validate`)해 동일한
  실행기 선택 (§5.4) 으로 재-dispatch; `hil.approved.executed`
  감사 엔트리 하나 기록.
- **거부** / **시간 초과** - 기록하되 실행 안 함 (실패 시 차단).
- **만료된 APPROVE** - 위임과 실행기 선택 전에 `expires_at`을
  확인한다. 만료 시각 이후의 승인은 atomic하게 `TIMEOUT`으로 해석하고
  `hil.timeout`을 기록하며 실행하지 않는다. 만료 기록은 읽기 담당 HIL 큐와
  `hil_pending` KPI 변환 결과에서 제외한다.
- **멱등적** - 첫 최종 결정이 보류를 해석하고, 중복은 no-op이며 상충 결정은
  거부되므로 승인이 double-apply될 수 없습니다.
- **승인 ID 점유** - parking은 ID와 requested 감사 기록을 원자적으로 점유합니다. 동일 재생은 채널 push 없이 기존 보류를 반환하고 다른 내용은 audited 충돌이 됩니다.
- **주체당 열린 요청 1건** - 생성된 승인 ID는 주체 인덱스 `hil_subject:<digest>`도 점유합니다. 다이제스트는 작업 유형, 대상, 작업, 매개변수, 규칙 ID와 버전, 제출자, 개발 및 운영자 정책 다이제스트를 포함하고 이벤트 ID, 작업 ID, 시각, 멱등성 키, 상관관계 ID는 포함하지 않습니다. 유효한 요청이 있는 동안 반복 제안은 제한된 관찰 요약(처음과 마지막 관찰 시각, 횟수, 최근 이벤트 ID 5개)만 갱신하며 새 보류, 알림, 감사 항목을 만들지 않습니다. 만료되거나 시간 초과된 요청, 또는 승인 뒤 조건이 다시 발생한 요청은 `previous_approval_id`를 기록한 다음 계보 revision으로 다시 열리고, 인덱스는 종료된 요청과 종료 사유를 함께 보존합니다. 반려된 주체는 내용이 같은 동안 닫혀 있으며 `hil.request.suppressed_after_rejection`으로 한 번만 감사됩니다. 다시 열면 `hil.subject.reopened` 감사 항목 하나를 기록하며 반려된 요청을 수정하지 않고 해당 반려에 한 번만 적용됩니다. 이 일을 하던 스크립트는 제거했습니다. 내용이 바뀌면 다른 주체입니다. 점유만 하고 보류가 기록되지 않은 경우는 60초 동안 유지한 뒤 넘겨받습니다. 호출자가 승인 ID를 직접 지정하면 이 규칙에서 제외됩니다. 이전 중복은 삭제하지 않고 `superseded_duplicate`로 연결합니다. 이를 연결하던 스크립트도 제거했습니다.
- **자기 승인 금지** - `approver_oid == submitter_oid`는 실행 전에 거부되며, 루프는
  system submitter 신원으로 보류하므로 실제 승인자는 항상 구별됩니다.

**Role-scoped 큐 + 위임 (시나리오 A).** parked HIL 항목은 개인별
인박스가 아니라 **큐**다: `Capability.APPROVE_RUNTIME_HIL` 을 가진 어떤
운영자 든 해석 할 수 있다. 보류 는 선택적 `assignee_oid` - 항목이
표면화된 대상 운영자, 기본값은 resolved on-call 기본 - 를 기록한다.
*다른* 권한 보유 운영자 가 승인하면 그것은 **delegated** 승인이다: 허용
(동일 권한)하되 별도로 기록하여, 감사 엔트리가 실제 `approver_oid` 와 원래
`assignee_oid` 를 모두 남긴다 (`delegation_mode` = `direct` / `delegated`
/ `role_scoped`). 이 게이트 는 조정기 와 Operator API 콜백 이 공유하는
하나의 순수 함수([`delegation.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/hil_resume/delegation.py))라서 규칙이 두 진입점
사이에서 벌어지지 않는다. 거부는 실패 시 차단 를 유지한다: 빈 /
self-approving / 기능 없는 승인자 는 실행되지 않는다
(`missing_capability` 는 403 을 반환하고 보류 는 권한 있는 운영자 가
해석 할 수 있도록 남는다). Operator API 콜백 은 push 채널이 주장한
HMAC 서명된 `actor_roles` 로부터 `approver_can_approve_hil` 를 도출한다;
`actor_roles` 가 없으면 채널을 신뢰(기본 허용)하되 no-self-approval 과
HMAC 게이트 는 여전히 적용된다.

이것으로 `hil` 판정 (§2) 와 승인된 액션의 실제 실행 사이가, 차단
wait 나 게이트 없는 auto-execute 없이 이어진다. Operator API HIL 콜백
(`POST /hil/{approval_id}/decision`) 이 해석 트리거 를 구동한다:
인바운드 결정은 조정기 를 먼저 거치고(보류 경로 - `APPROVE` 는
실행기 로 재-dispatch), 보류 가 없으면 `approve_hil` 로 올라온
console-pull 승인을 위해 레지스트리 경로로 fall through 한다. 조정기 는
transport-neutral 이다. ChatOps 채널이 설정되면(`FDAI_CHATOPS_WEBHOOK_URL`)
`__main__` 이 이것을 컨트롤 루프 에 wire 하여 `hil` 판정 가 액션을 보류
하고 A1 카드를 push 한다; 없으면 루프 은 판정 를 기록하고 영속화된
큐 로 fall back 한다. Operator API 서버는 동일한 조정기 를 콜백
경로 에 공급하여 인바운드 결정이 보류 를 해석 한다.

**Notify-on-decision.** 동일한 루프 은 모든 최종 결정
(`executed` / `hil` / `denied`) 마다 알림 라우터 를 통해 A2
operational-alert 도 발행 한다 - outbound-only, 정보성이며 승인 버튼을
절대 싣지 않음 (
[channels-and-notifications-ko.md § 3](../interfaces/channels-and-notifications-ko.md)
참조). 라우터 는 선택적 경계 이다: 없으면 루프 은 이전과 정확히 동일하게
동작한다.

### 5.6 도구 호출 (`tool_call`)

- 실행기 가 **등록된 함수** - PDF 리포트 생성, 알림 발송, 티켓 오픈 -
  를 [`ToolExecutor`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/tool.rs) 프로토콜
  ([`tool_call.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/executor/tool_call.py) 의 `ToolCallShadowExecutor`) 로 invoke.
  클라우드 기반 를 mutate 하지 않고 **아티팩트** 또는 side 효과 를
  생산한다. LLM 이 도구 을 호출하는 방식의 온톨로지-네이티브 대응물이다:
  `tool.*` ActionType 이 등록된 도구 하나를 이름 하고 실행기 가 여기서
  전달. 도구 레지스트리 는 MCP 어댑터의 자연스러운 첨부 지점 다 -
  프로토콜 을 구현한 `McpToolExecutor` 가 MCP 서버 도구 하나를 `tool.*`
  ActionType 하나에 매핑한다.
- MCP 서버는 `McpServerCatalog`를 통해 등록합니다. 서버 매니페스트는 엔드포인트 및
  ActionType-to-tool 허용 목록을 검증하고 비활성화된 상태로 install되며 읽기 전용 도구 목록
  발견이 모든 허용 목록에 있는 도구의 존재를 확인한 후에만 활성화할 수 있습니다. 공개
  엔드포인트는 HTTPS가 필요하고 HTTP는 loopback sidecar에만 허용됩니다. 페이로드 URL은 구성된
  서버 엔드포인트를 재정의하지 않습니다. Encoded 요청 및 응답 본문은 네트워크 전달
  또는 JSON 파싱 전에 서로 독립적인 hard 바이트 상한을 적용합니다. 두 활성화된 서버는 같은 ActionType을 소유할 수
  없습니다. 활성화된 카탈로그는 기존 `RoutingToolExecutor`에 경로를 project하며 새 실행
  경로를 만들지 않습니다.
- `core/` 는 프로토콜 만 안다; 포크 가 조립 루트 에서 실제 운영 어댑터
  (네이티브 Python 레지스트리, MCP 클라이언트, HTTP callout) 를 연결. 기본값
  연결 은 `RecordingToolExecutor` (실제 함수 실행 없음). 구성된
  `FDAI_JIRA_BASE_URL`은 PostgreSQL 멱등성 원장 및 distributed 리소스
  잠금과 함께 `JiraToolExecutor`를 연결합니다. ActionType 실제 적용 조건과
  `FDAI_JIRA_ENFORCE=1`이 모두 강제 적용을 허용하기 전까지 shadow를 유지합니다.
  강제 적용 creation은 규칙 기반 `fdai-idem-<sha256>` 라벨을 추가합니다. 게시 전에
  영속 pending 점유를 atomically 기록하고 Jira enhanced
  `/rest/api/3/search/jql` 엔드포인트에서 해당 라벨을 검색합니다.
  Create-before-ledger 비정상 종료 이후 재시도는 기존 issue를 조정하고
  `already_applied`를 반환할 수 있습니다. 이전 점유가 남았지만 Jira에서 issue가 아직
  보이지 않으면 중복 위험을 감수하지 않고 실패 시 차단합니다. 게시 전 검색
  실패와 definitive 생성 `4xx` 응답은 새로 획득한 점유를 release합니다.
  전송 계층 실패, `5xx` 응답, malformed successful 생성 응답은 side 효과가
  모호한하므로 점유를 격리 구역 상태로 유지합니다. 각 재시도는 Jira를 다시 검색하며,
  retryable 어댑터 실패는 감사하지만 코어 실행기 캐시에는 넣지 않습니다.
  `fdai-idem-` 라벨 이름 공간은 어댑터가 소유합니다. 요청이 해당 접두사로 제공한
  라벨은 제거하여 한 요청이 다른 키를 별칭하지 못하게 합니다. 감사 항목은
  액션의 실제 `shadow` 또는 `enforce` 모드를 기록합니다. 게시 전 취소는
  점유를 release하고 실패한 감사 항목을 기록한 뒤 다시 raise합니다. Core는 영속
  실행 결과를 기록한 뒤에만 in-memory dedupe 캐시를 채우므로 transient 영속
  쓰기 실패는 retryable 상태로 남습니다.
- `auto` 결정 시, HIL 없이 호출 진행하며 실행기가 ActionType 의 `preconditions` 와 `stop_conditions` 를 강제 적용.
  도구 어댑터는 첫 조건 이름만이 아니라 authored 매개변수를 모두 포함한 완전한 ordered stop-condition 튜플을 받음.
  범용 MCP 어댑터는 `time_box_exceeded_seconds`를 outer 전송 계층 기한으로 적용합니다.
  시간 초과는 롤백 미확인 상태의 `stopped`를 반환합니다. 다른 dynamic stop 조건을 가진
  강제 적용 요청은 한계 어댑터가 해당 평가기를 제공하지 않으면 네트워크 I/O 전에 거부됩니다.
  어댑터는 평가하지 않은 조건을 무시하지 않습니다.
- `hil` 결정 시, 실행기 가 액션을 보류 하고 `direct_api` 와 동일한 HIL
  왕복 (§5.5) 으로 승인 후 재개.
- Rollback 은 ActionType 의 `rollback_contract` 로부터 - 보통
  `state_forward_only` (생산된 아티팩트 삭제) 또는 `scripted`.
- **멱등성 불변식** - 매 도구 호출 은 액션의 안정된 멱등성
  키 를 사용; 재시도 호출 은 도구 을 재실행 MUST NOT (같은 키 의 두 번째
  호출 은 `already_applied` 반환).
- 7개 안전조건은 그대로 적용. `tool.*` ActionType 은 변경
  ActionType 과 똑같이 측정 가능한 `promotion_gate` 를 가진 shadow-first;
  실행기 는 시도당 정확히 하나의 감사 항목 를
  `action_kind=executor.tool_call.<outcome>` 와
  `execution_path=tool_call` 로 쓴다.
- `tool.open-incident-ticket`은 기본 제공 티켓 ActionType입니다. Shadow 증적은
  실제 티켓으로 링크되지 않습니다. 성공한 강제 적용 증적은 최종 실행기
  성공 전에 `link_ticket_receipt`를 통과하고 `incident.ticket`을 덧붙이기합니다.
  연결 실패는 retryable하며 성공으로 캐시되지 않습니다.

Best for: 문서 생성, 알림, 티켓팅, 그리고 워크플로 스텝이 PR 을 열거나
기반 를 건드리지 않고 `action_type_ref` 로 invoke 하려는 임의의 등록된
함수.

## 6. 7개 안전조건과 하나의 재생 확장

모든 executed 액션은 이미
[coding-conventions.instructions.md § 안전성](../../../.github/instructions/coding-conventions.instructions.md#safety)
의 7개 안전조건(stop-condition, 롤백, blast-radius 한도, 예행 실행, 리소스 잠금,
멱등성, 감사)을 carry. 이 문서는 재생 요구사항 하나를 추가:

- **매 전달 는 `resolved_ceiling` 을 쓰기.** 감사 항목 는
   결정을 생성한 완전한 6-axis breakdown (`risk_table` 축 포함) 을
   carry MUST -> 향후 오버레이 변경이 과거 결정의 재현성을 절대 break 안 함.

안전조건은 정확히 이전과 같이 적용 - chat-specific carve-out
없음, direct-API relaxation 없음.

### 6.1 오퍼레이터-콘솔 불변식 와의 상호작용

Chat-특화 불변식 ([operator-console.md § 7.2](../interfaces/operator-console-ko.md#72-chat-특화-3-invariant))
는 가산:

- **Chat safeguard 8 (검증기 re-check)** = "매 write-class 도구 호출
  에서 RiskGate 실행". 이 문서가 해당 RiskGate 의 정의; 콘솔은 그저
  호출.
- **Chat safeguard 9 (no 자기 승인)** = RiskGate 의 역할 축
  (축 F) 가 호출자 의 Entra `oid` 가 큐잉된 항목 의 요청자 와
  매치할 때 `approve_hil` refuse.
- **Chat safeguard 10 (BreakGlass time-boxed)** = 축 F 의 BreakGlass
  동작 (§2.5): BreakGlass 는 승인 을 위한 조건을 충족한 역할 을 raise
  하지만 HIL 을 절대 우회 안 함.

## 7. 항상 같은 결과 + 감사성

- 동일한 6-axis 입력이 주어지면 RiskGate 는 동일한 `RiskDecision`
  반환. 어떤 stochastic 구성요소 (moving 구간 를 조회 하는 탐색)
  든 탐색 의 `cache_ttl_seconds` 로 범위가 제한된 → TTL 내 재생 가
  identical 결정 yield.
- `resolved_ceiling` 블록은 결정의 완전한 self-explanation - 전달
  시점에 in 효과 였던 상한 이 기록 of truth 이므로 향후 오버레이
  변경이 과거 감사 항목 를 절대 invalidate 안 함.

## 8. `resolved_ceiling` 감사 블록

매 전달 는 쓰기:

```json
{
  "resolved_ceiling": {
    "tier": "T0",
    "action_type_id": "ops.restart-service",
    "axes": {
      "risk_table":     {"level": "enforce_hil",  "reason": "cost_impact_monthly >= 100", "matched_rule_id": "cost-threshold", "catalog_version": "1.0.0", "quorum": 1},
      "tier":           {"level": "enforce_auto", "reason": "shadow-promoted ActionType 의 T0 판정"},
      "ceiling":        {"level": "enforce_hil",  "reason": "ceiling_by_tier.t0.max_autonomy"},
      "static_blast":   {"level": "enforce_auto", "reason": "static_bucket=resource"},
      "live_blast":     {"level": "enforce_hil",  "reason": "probe=vm_traffic_last_5m returned active", "probe_result": "active"},
      "role":           {"level": "enforce_hil",  "reason": "principal=contributor >= min_role=contributor"},
      "env":            {"level": "enforce_auto", "reason": "not-prod"}
    },
    "winning_axis": "risk_table",
    "final_level":  "enforce_hil",
    "final_quorum": 1,
    "final_path":   "direct_api",
    "overlay_layers_applied": ["upstream", "rego"]
  }
}
```

`resolved_ceiling` 블록의 정확한 형태 (risk_table 축 와 필요한 승인 수 포함) 은
`ontology/resolved-ceiling` JSON 스키마로 validate 되는 고정된 versioned
계약이며, §3 의 `RiskDecision` 마이그레이션과 함께 Week-1 스키마-확장 PR
에서 landing. 서술기 와 감사 소비자 가 verbatim 으로 렌더링 하므로
스키마-체크 된 형태 이 필수; 계약 테스트 가 매 전달 가 `risk_table`
축 포함 schema-valid 블록 을 발행 함을 assert.

## 9. 롤아웃 기록

구현 원장이 기존 날짜 기반 롤아웃 설명을 대체합니다. 스키마, 통합 RiskGate 라우팅,
타입이 지정된 제안 및 모의 경로 검사는 구현되어 있습니다. 남은 롤아웃 게이트는 위에
기록한 실제 탐색 및 경로 간 운영 근거입니다.

## 10. Testability

- **6-axis + 표 매트릭스** - 전체 카테시안 곱
  (`risk_table` x 계층 x 상한 x static_blast x live_blast x 역할 x env)
  은 조합적으로 크므로, 모음 는 determinate 값에 대한
  **pairwise (all-pairs)** 생성 + 명시적 hand-picked corner 사례 (any-`deny`
  short-circuit, irreversible-quorum, prod downgrade, BreakGlass-eligible)
  를 사용; 각 생성 행 는 `min()` 의미 규칙 와 어느 입력도 자율성 를
  raise 하지 않음을 assert.
- **오버레이 우선순위 + resolved_ceiling** - 동일 축 에 모든 네 오버레이
  계층 가 활성 인 고정본; higher-precedence 계층 승리 및
  `overlay_layers_applied` 아래 이름 등장 assert.
- **Live-probe 가짜** - `NoOpBlastProbe` 가 `quiet / 활성 /
  overloaded` 각각 반환; RiskGate 출력이 예상대로 변경.
- **실행기 경로 선택** - table-driven: ActionType.기본값 vs
  forced_path; strict-order winner assert.
- **Direct-API 멱등성** - 동일 키로 전달을 두 번 호출해도 기반 어댑터는
  변경을 하나만 기록합니다.
- **멱등성 충돌** - 각 키는 액션 지문에 연결됩니다. 다른 액션,
  대상, 룰 또는 안전성 입력은 충돌이고 같은 키 요청은 리소스 잠금 전에 직렬화됩니다.
- **PR-native + PR-manual auto-merge 정책** - 어댑터 가 발행 하는
  라벨 집합 에 대한 계약 테스트; 라벨 매트릭스 assert.
- **RiskDecision 은 권한 를 업그레이드 할 수 없음** - 속성 테스트:
  ActionType 의 `promotion_state=shadow` → RiskDecision.모드 는 다른
  모든 축 와 관계없이 항상 `shadow`.

## 11. 실패 모드

- **탐색 시간 초과 / 오류** -> 단발 실패는 `active`, 반복 실패는
  `shadow_only` 반환 (§4.2); `probe.degraded` 로그; 전체 루프 를
  fail-close 하지 않음.
- **오버레이 로드 오류** (Rego 구문 오류, 누락된 파일 오버레이
  대상) -> **업스트림 이 아니라 더 안전한 값으로 fail.** 실패한
  오버레이 가 *tightening* 오버레이 (포크 가 자율성 다운그레이드) 였으면
  RiskGate 는 더 느슨한 업스트림 기본으로 되돌리는 대신 last-known 조인
  상한 을 유지 (실패 시 차단); 실패한 loosening 오버레이 는 단지 더 엄격한
  업스트림 값을 그대로 둠. 어느 쪽든 `overlay.load_failed` 감사 를 쓰기
  하고 `overlay_layers_applied` 를 mark 하여 오버레이 가 applied 인 척 절대
  안 함.
- **실행기 경로 도달 불가** (side-effect 시도 전 direct_api 어댑터 down) -> 저-긴급 액션은
  `pr_manual` 로 대체 경로 하고 `executor.path.degraded` 쓰기. **latency-
  critical ops 액션** (`ops.restart-service`, `ops.failover-primary`,
  ActionType 이 `urgency: high` 설정한 것) 은 `pr_manual` 대체 경로 이
  목적을 무효화하므로, 대신 on-call 승인자 가 콘솔에서 수 초 내
  수용 할 수 있는 **direct HIL 항목** (`mutation_target=direct`) 으로
  큐에 추가; 대체 경로 과 그 이유가 `resolved_ceiling` 에 등장. 대체 경로 은
  액션의 멱등성 키 (§5.4) 를 재사용해 어느 경로도 double-apply 안 함.
- **RiskGate 자체 사용 불가** (일어나면 안 됨 - 입력의 pure 함수)
  -> fail-close: 전달 없음, `deny` 감사, operational 레인 페이지.

## 12. 관련 문서

- [action-ontology.md](action-ontology-ko.md) - 이 문서가 소비하는
  ActionType 스키마 + 포크 가 매트릭스를 tune 하는 재정의 경계.
- [operator-console.md](../interfaces/operator-console-ko.md) - RiskGate 는 콘솔의
  채팅 불변식 가 매 write-class 도구 호출 에 요구하는 검증기.
- [phase-2-quality-and-t1.md](../phases/phase-2-quality-and-t1-ko.md) -
  ActionType 을 shadow 에서 강제 적용 로 flip 하는 실제 적용 전환 파이프라인.
- [risk-classification.md](risk-classification-ko.md) - 6-axis 상한 이
  `min()` 으로 결합하는 권위적 first-match auto / HIL / 거부 표 (축 A,
  §2.0); 매트릭스로 대체되지 않음.
- [security-and-identity.md](../architecture/security-and-identity-ko.md) - 7개 안전조건 + 실행기
  신원 계약.
- [architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) -
  trust 라우팅, 검증기 권한.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/decisioning/execution-model.md) |
