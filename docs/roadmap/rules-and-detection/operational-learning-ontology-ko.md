---
title: 운영 학습 온톨로지
translation_of: operational-learning-ontology.md
translation_source_sha: 9caca8aa1410bfc6c1425c67b30020ed6ec0ed51
translation_revised: 2026-11-30
---
# 운영 학습 온톨로지

이 설계는 벤치마크 처리와 실제 인시던트 결과를 FDAI가 재사용할 수 있는 운영 지식으로
전환합니다. 벤치마크 전용 지식 경로를 만들지 않고, 불변 증거에는 사례 이력을,
의미 구조에는 온톨로지를, 통제된 재사용에는 기존 룰 및 액션 카탈로그를 사용합니다.

> **권한 경계:** 벤치마크 통과는 근거이지 권한이 아닙니다. 기본 관찰 우선
> 프로필에서 학습 패턴과 예측은 모두 자문으로 남고 실제 적용 등록부는 enforce로
> 전환할 수 없습니다. `governed-execution` 추가 기능을 선택해도 그 선택만으로
> 활성 규칙 생성, `ActionType` 실제 적용 전환 또는 자율성 상향 권한이 생기지 않습니다.
> 따라서 #343은 자문 보정, 재생, 분포 변화, 코호트 및 보호 조건 근거만 유지하며 실제 적용 전환,
> 관리 효과 및 롤백은 선택적 `governed-execution` 범위로 남깁니다.
> 이 추가 기능이 없으면 예측, Freyr 용량 중재, 학습된 패턴의 T1 재사용도 작업을 제안하지
> 않습니다. Thor는 종결된 중재의 상관관계를 영속적으로 유지하므로 재시작 뒤에도 그
> 상관관계에서 나중에 관찰된 신호가 자동 실행되지 않으며, 그 관문은
> [학습 및 예측 결과 경계](../agents/agent-pantheon-implementation-ko.md#학습-및-예측-결과-경계)가
> 소유합니다.
>
> **의미 권위:** [FDAI 운영 온톨로지](../architecture/operating-ontology-ko.md)가 공유 서비스,
> 목표, 결정, 효과 모델을 소유합니다. 이 문서는 evidence-to-pattern learning을 소유합니다.
>
> **범위:** 벤치마크 이름, 고객 리소스 이름, 원시 로그, 모델 설명은 재사용 식별자가
> 되지 않습니다. 재사용 단위는 민감정보 제거되고 내용 기반 주소를 가진된 증거가 뒷받침하는
> 범용 실패 방식입니다.
>
> **상태(2026-12-27):** Rust의 루프는 더 단순하며, 아래에서 실패 지문, 코호트, 벤치마크 유입, 검증 환경을 말하는
> 부분은 Python 버전이거나 목표입니다. 현재는 Muninn이 각 사례를 닫고, Norns가 반복된 결과에서 변경을 제안하고,
> Mimir가 확인하고, 사람이 활성화합니다([`learning.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/learning.rs),
> [`learn.rs`](../../../crates/core/fdai-agents/src/learn.rs)).

## 한눈에 보는 설계

FDAI는 두 계층으로 학습합니다. **Operational 사례**는 관측, 결정, 시도, 검증, 롤백을
기록한 불변 레코드입니다. **실제 적용으로 전환된 운영 패턴**은 기존 카탈로그 관계인
`Rule -> remediates -> ActionType`이며, 집단 분석, 재생, shadow 비교, 일반 실제 적용 전환
게이트를 통과한 후에만 수락됩니다.

![한눈에 보는 설계. 주요 단계는 Benchmark or live incident, Saga audit evidence, Muninn operational case revision, Deterministic failure fingerprint, Norns cohort analysis, Inert RuleCandidate, Mimir replay and shadow gate, Rule catalog, ActionType catalog, T1 similarity reuse with current checks, Risk, approval, execution, and audit입니다.](../../diagrams/generated/fdai-roadmap-rules-and-detection-operational-learning-ontology-01.ko.svg)

활성 상태의 Evaluation 어댑터는 근거 소스일 뿐입니다. 운영 인시던트와 동일한 정본 사례
입력을 방출한 뒤, 해당 사례가 후보에 기여할지는 일반 agent-owned learning 경로가
결정합니다. 현재 evaluation 호스트 통합은 휴면 상태이므로 어떤 어댑터도 case-history 입력을
제공하지 않습니다. `eval/golden-dataset/` 아래 대화형 corpus는 회귀 입력이며 operational case나
학습 권한이 아닙니다.

O1 컴파일러는 각 증적 스키마가 선언한 정본 식별자, SHA-256 다이제스트, boolean,
범위가 제한된 개수만 받습니다. 알 수 없음 필드, 불일치하는 액션 또는 결과 사실, raw 리소스
신원, 벤치마크 이름, 프롬프트, 시크릿, free-form 페이로드 권한은 거부합니다.

## 지식 단위

### Operational 사례

Operational 사례는 `kind: incident` 또는 `kind: action`인 `CaseHistoryRevision`입니다.
첫 구현 wave에서는 새 온톨로지 객체가 필요하지 않습니다. 출처 기록에는 다음의
범위 제한 구조화 사실이 들어갑니다.

- **관측:** 정규화된 신호 코드, 리소스 타입, 토폴로지 역할, 근거 다이제스트,
  event-time 기준 시점.
- **진단:** 규칙 기반 발견 사항 참조, 근거에 기반한 RCA 인용, 실패 방식,
  모호함 또는 abstention 사유.
- **결정:** 선택된 `ActionType`, 거부된 대안, 검증기 결과, risk 결정,
  승인 참조.
- **실행:** 대상 다이제스트, precondition, 예행 실행 증적, 멱등성 키,
  affected 리소스, 최종 증적.
- **효과:** 예상/관찰된 postcondition, SLO 복구, recurrence 구간, 롤백 결과,
  가능한 경우 외부 검증.

성공한 처리와 실패한 처리를 모두 보존합니다. 안전한 거부, postcondition 실패, 성공한
롤백은 FDAI가 안전하지 않은 액션을 반복하지 않도록 하는 부정 근거입니다.
성공은 응답 증적이 검증된 적용과 `rollback_succeeded: false`를 명시적으로
기록할 때만 reusable로 계산합니다. Rollback 상태 누락은 insufficient 근거로 유지합니다.

`EligibleOperationalOutcome`은 결과가 이 학습 경로에 적격하다고 표시하는 유일한 구성
계약입니다. 하나의 불변 FDAI 수정본 및 시나리오 세트를 정확한 출처 아이덴티티 다이제스트,
이벤트 시각 기준 시점, Action 증적, 독립적으로 관측한 효과 증적, Saga 감사 증적, 완전성
표시, 합성 여부, 충돌 집합에 연결합니다. 불완전하거나 오래됐거나 충돌하거나 미래 시각이거나
합성 근거를 live로 표시한 결과는 사례 이벤트를 게시하기 전에 거부됩니다.

### 실패 지문

지문은 벤치마크 및 제안된 remedy와 독립적으로 실패 등급을 식별합니다.
다음 항목만 포함하는 정본 JSON의 SHA-256입니다.

```json
{
  "schema_version": "1.0.0",
  "resource_type": "kubernetes.service",
  "failure_mechanism": "selector_target_mismatch",
  "symptom_codes": ["endpoint_owner_mismatch", "request_route_failure"],
  "topology_roles": ["client", "service", "selected_workload"],
  "ownership_shape": ["service_selects_workload"]
}
```

Hashing 전에 배열을 정렬하고 중복을 제거합니다. Resource id, 이름 공간 이름, 벤치마크 id,
시각, free-form explanation, 액션 이름은 제외합니다. 따라서 동일한 방식과 그래프
형태를 가진 두 환경은 어느 환경도 노출하지 않고 하나의 집단에 합류할 수 있습니다.

### Rule 후보

Norns는 집단을 기존 `RuleCandidate` 객체로 컴파일합니다. 후보 근거에는 다음이
포함됩니다.

- 사례 id, 개정 번호, 매니페스트 다이제스트;
- 실패 지문과 지원 리소스 타입;
- 성공, no-op, 거절, 롤백, recurrence 개수;
- 제안된 신호 조건식과 causal 그래프 요구사항;
- 제안된 기존 또는 신규 `ActionType` 참조;
- 최대 100개 변경할 수 없는 사례, 사례당 64개 다이제스트 참조, 집계 256개 다이제스트 참조;
- 확신도 한계, 알려진 exclusion, 해결되지 않은 충돌.

각 후보에는 고정된 FDAI 수정본, 시나리오 세트 버전, 불변 사례별 검토 레코드도 포함됩니다.
Norns는 게시 전에 완전성, 최신성, 출처 분류, 충돌, 중복 수정본을 확인합니다. Mimir는 같은
레코드를 독립적으로 다시 해석하고 누락, 오래됨, 충돌, synthetic-live, 중복, 릴리스 불일치,
다이제스트 대체가 있는 후보를 비활성 검토 패키지로 컴파일하기 전에 거부합니다.

타입이 지정된 learning 핸들러는 Norns 인스턴스별로 serialize됩니다. Pending 제안 큐는 5,000개로
범위가 제한된되며 포화 시 먼저 배출을 재시도하고, 여전히 가득 차면 새 신호의 learner 상태를
바꾸지 않은 채 전송 계층을 backpressure합니다. 런타임 조립은 생성자 경계를 통해
규칙 기반 `OperatingPatternCompiler`를 교체할 수 있습니다.

성공한 벤치마크 사례 하나만으로는 실제 적용 전환 가능한 후보를 만들 수 없습니다. 초기 게이트는
최소 하나의 성공 처리, 하나의 부정 또는 컨트롤 사례, 항상 같은 결과의 재생, 정책 escape
0건을 요구합니다. 액션 실제 적용 전환에는 여전히 `ActionType`이 선언한 더 엄격한 샘플 및 관측
요건이 적용됩니다.

### 실제 적용으로 전환된 운영 패턴

실제 적용으로 전환된 패턴은 기존 카탈로그 객체와 링크를 사용합니다.

- `Rule -> triggered_by -> SignalType`은 관련 관측을 선택합니다.
- `Rule -> applies_to -> ResourceType`은 호환 대상을 제한합니다.
- `Rule -> remediates -> ActionType`은 통제된 응답을 지정합니다.
- `ActionType`은 precondition, stop 조건, 영향 범위, 롤백, 계층 상한,
  shadow 실제 적용 조건을 제공합니다.

별도 벤치마크 룰 형식이나 learned-action 실행기를 도입하지 않습니다. 구현이 이 링크로
필요한 조회를 표현할 수 없다면 먼저 실패하는 온톨로지 조회 테스트를 추가해야 합니다.
그때에만 범위가 명확한 `ObjectType` 또는 `LinkType` 확장을 제안할 수 있습니다.

후보 또는 초안 검토 패키지 게시는 권한을 부여하지 않습니다. 관찰 우선 배포는 enforce
레지스트리를 조립하지 않고 검토, 재생, 보정, 예측 결과 및 분포 변화 근거를 보존합니다. 별도로
인가된 `governed-execution` 추가 기능만 정확한 후보, 패키지, 항상 같은 결과의 재생 다이제스트,
FDAI 수정본, 시나리오 세트 및 O7 근거 다이제스트에 대한 독립 검토를 요청할 수 있습니다.
재시작 시 같은 귀속 정보를 다시 검증하며 중복은 no-op이고 롤백 또는 강등은 레지스트리를
shadow로 되돌립니다.

### Pattern은 두 층위가 아니라 하나입니다

정확한 재현 검토 준비는 후보, 패키지, 두 재현 결과, 불변 사례 리비전, 범위와 목적을 O7
대상에 결속합니다. 독립적인 묶음 인가와 검토 인가는 서로 다릅니다. 인가된 묶음을 현재
ActionType으로 독립 평가하고 제출된 증적의 모든 측정값이 일치하는지 확인합니다.
I/O가 끝난 뒤 현재의 권위 있는 메타데이터로 원본을 확인하고 증명의 만료를 원본 삭제
기한까지 제한합니다. 이전 측정/적용 기록의 읽기와 강등은 유지하며 인가 갱신이 불변 측정
대상을 바꾸지는 않습니다. 프로덕션 증적 제공자가 연결되지 않으면 사용할 수 없습니다.

기본값이 꺼진 기준 라이브러리 T1 적격성 비교는 실제 선택을 바꾸지 않고 baseline과 범위가 제한된
challenger만 기록합니다. 이는 저장된 적격 Pattern의 T1 편입, 새 실행기 또는 운영 복구
개선 증거가 아닙니다.

선택적 보관 패턴 출처는 기준 판단을 마친 뒤 별도의 실시간 조회 비교를 제공합니다.
기존 주체별 인가를 적용하는 `OperatingPatternQuery`, 현재 성공 사례 계보, 등록 조치
해석기와 독립적으로 제공된 최신 측정 통계를 사용합니다. Pattern의 양성/음성 건수로
성공 확률을 만들지 않습니다. 요청, 조치 인자/스키마, 통계, 현재 원본 또는 인가가 없으면
후보를 보류합니다. 성공 하나와 음성 하나인 군은 운영 입증이 아니라 초안으로 유지합니다.

이 출처는 기준 인덱스나 사례 본문/벡터 복사본을 쓰지 않습니다. 매 조회와 최종 군 확인은
현재 보관된 변환 결과를 사용하므로 원본이 삭제되거나 교체돼도 재시작 뒤 적격 상태의 영속
shadow 복사본이 남지 않습니다. 같은 T1 전체 기한과 요청 전체에 적용하는 차단 조건을
유지합니다. 호스트 DI와 비교 활성화를 명시해야 하며 기본 비활성 상태에서는 출처 I/O를
추가하지 않습니다. 기존 감사에는 한도가 있는 다이제스트/건수와 실행, 실제 적용 전환, 운영 입증이
false라는 값만 저장합니다. 저장형 인가를 사용한 집중 픽스처는 운영 검증이 아니라 배선을 확인합니다.

독립적인 출처를 순서대로 다시 읽는 것만으로는 전체 상태의 일관성이 보장되지 않습니다. 따라서 최종
적격성에는 `RetainedPatternFinalQualifier`가 `retained-pattern-final-qualification` 목적으로 발급한
전체 입력 묶음 `DecisionEvidenceAdmission`이 필요하며, 원본 버전, 통계, 읽기 권한, 조치/맥락, 현재
재사용 인가를 수락 시점까지 함께 검증합니다(`PostgresCoherentPatternFinalQualifier`가 격리된 검증
데이터베이스에서 이를 연결합니다). 일관성 인가가 없으면 비교를 보류합니다.

### 로컬 단일 소유 경계의 일관성 검증

`LocalPostgresPatternBackend`는 런타임 시작 연결이 아니라 격리된 LOCAL 검증 조립을
제공합니다. 소유자는 산출물, 사례 메타데이터/변환 결과, 측정값, 권한, 현재 정책/재사용
사실, 등록 조치와 독립적으로 보관된 읽기/재사용 인가를 같은 PostgreSQL `state_kv`에
보관합니다. 외부 프로덕션 원본의 복사본을 만드는 것은 아닙니다.

임대 검증기는 정확한 의존 행만 `FOR SHARE`로 잠그고 그 트랜잭션에서 입력 묶음을 다시
확인하며, 양성 비교 결과를 구성할 때까지 원본 소유자의 보호를 유지합니다. 정상적인 원본
UPDATE/DELETE는 임대가 해제될 때까지 대기합니다. 인가와 원본의 만료 시각이 수락을
제한하며 취소, 기한 초과, 임대 종료 실패와 종료된 임대 재사용은 결과를 보류합니다.
새 권한, 성공 관측값이나 최종 증명을 만들어 내지 않습니다.

이 backend는 명시적 LOCAL 실행 환경, 숫자로 된 loopback 주소와 격리된 검증 DB 포트를
요구합니다. 런타임 DB와 배포 대상을 차단하고 기존 테이블 및 원본 소유 보존 경계를 사용하므로
새 제품 스키마나 원장을 만들지 않습니다. 선택적 호스트 DI에서 후보를 비교하기 전에
독립 관측 사실과 유효한 읽기/재사용 인가를 제공해야 합니다. 이 로컬 backend는 외부 IdP,
Inventory, Blob 또는 프로덕션 일관성을 검증하지 않습니다.

### 원래 승인 판정과 평가의 한계

효과 정정은 관측값을 바꾸거나 알 수 없음으로 철회할 수 있지만 원래의 `decision`이나
`execution_mode`는 바꿀 수 없습니다. 전체 리비전 계보를 읽는 경로는 재구축, 현재 원본
검증과 동결 예측 평가 전에 이러한 대체를 차단합니다. 효과가 없는 워크플로의 종료 기록도
평가할 수 없는 효과 상태와 별개로 원래 승인 판정을 보존합니다. 허용이나 거절 자체는
관측된 복구나 기술적 실패가 아닙니다.

표준 [`control_loop.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/runtime/control_loop.py)는 기준 Pattern 라이브러리와 현재 재사용 검증기를 연결하지만,
보관 Pattern 출처나 외부 원본의 일관성 검증기는 연결하지 않습니다. Operator 인증 증적,
등록된 카탈로그 조치, 인벤토리 정보, 독립적으로 인가된 근거와 사례 산출물에는 기존 소유자가
있지만, 각 원본이 존재한다는 사실만으로 배포 환경의 전체 입력 묶음이 연결되지는 않습니다.
이 정보를 LOCAL 소유자에게 복사한 뒤 원본까지 보호한다고 설명하지 마세요.
[후속 원본 연결 지도와 하드닝 증적](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/internals/operational-learning-hardening-20261017.md#authorization-provenance-follow-up)은
확인한 연결과 미비점을 기록합니다.

순수 동결 예측 평가기는 스칼라 절대 오차, 예측 구간 포함률과 독립 사건 키에 따른 제외를 보고합니다.
[`qualification_evaluation.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/operational_learning/qualification_evaluation.py)는 `QualificationVenueSelection`과
`PredeclaredLearningEvaluationGates`를 SLO 및 안전 예산 리비전에 고정하고, baseline/challenger
코호트에서 재시도/재생과 공유 장애/공통 원인 그룹을 제거하며, `unknown` 결과를 보존한 채 동결
예측기/관측기 계보를 검증하고 복구, 재발, 롤백/부작용, 보류/적용 범위, 보정, 독립 표본 수, 95%
Wilson 신뢰 구간을 분리해 보고합니다. 실행하지 않은 후보에는 결과가 없으며 선택 확률과 overlap 근거가
없으면 `policy_effect_claimed`는 `False`로 유지됩니다. 다음 shadow 예측이 바뀌었다는 사실은 학습
결과의 소비를 보여 줄 뿐, 복구 성능의 개선을 입증하지는 않습니다.

`PANTHEON_SPECS`는 한때 Norns에 `PatternObservation`을 할당했고 카탈로그는 같은 기록을 `Pattern`이라
불렀습니다. 두 이름은 하나의 inert compiled cohort 기록을 가리켰을 뿐, 원시 관측과 검토된
일반화라는 서로 다른 층위가 아닙니다. 두 번째 층위가 필요로 할 검토를 수행하는 코드가 없기 때문입니다.
스펙, 토픽, 모든 표는 이제 `Pattern`을 사용합니다.

- [`OperatingPatternCompiler.compile()`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/operational_learning/patterns.rs)은
  기계적 조건만 적용합니다. 실패 fingerprint, 리소스 타입, 액션 타입이 하나로 같고, reusable과
  negative sealed 사례가 각각 최소 하나씩 있으며, 변경할 수 없는 사례 참조가 중복되지 않고, 근거
  범위가 제한되어야 합니다. 그 `OperatingPatternCandidate` 출력을 검토하거나 일반화하는 것은 없습니다.
- 검토는 이후 Mimir에서 `Rule`을 대상으로 일어납니다. Pattern 기록을 검토되었다고 부르는 것은 어느
  코드도 수행하지 않는 단계를 주장하는 것입니다.
- 접근 범위가 있는 후보는 Norns 발행 후에도 `case_scope`를 보존하며 카탈로그 다이제스트는
   접근 범위와 목적을 모두 포함합니다. Mimir는 후보 수용과 패키지 발행 전에 현재 출처 개정을
   확인합니다. 출처 누락, 정정, 다른 접근 범위로의 대체가 있으면 검토를 차단합니다.
- Norns는 동일한 합의와 발행 한도 검사를 거쳐 비활성 기록의 식별자를 `object.pattern`으로
   발행합니다. `to_rule_candidate_mapping()`은 계속 `object.rule-candidate`로 Mimir에 후보를
   전달합니다.
- Muninn은 `object.pattern`을 소비하고 접근 범위, 용도, 액션, release, 시나리오, 출처로 분리한
   영속 집단에서 패턴을 다시 계산합니다. 현재 봉인된 사례 산출물을 검증한 뒤 불변 패턴을
   저장합니다. 조회 시 사례 개정 번호와 산출물을 다시 확인하므로 산출물이 삭제되거나 후보가
   바뀌면 기록을 사용할 수 없습니다. Saga는 저장 스냅샷을 감사합니다. 이는 비활성 패턴의
   발행과 저장을 완성하지만 규칙 실제 적용 전환이나 새 온톨로지 관계를 추가하지 않습니다.

파생 기록은 원본 삭제와 쓰기를 함께 보호하는 사례 저장소를 사용합니다. Muninn의 보존 틱은
원본의 최종 삭제 표시 전에 복사된 사례 집단, 스냅샷, 패턴, 발행 표시의 본문을 제거합니다.
동시 쓰기는 CAS 경쟁 후 원본 적격성을 다시 검증합니다. 저장 한도와 이전 기록·브로커·후속
데이터 삭제의 남은 조건은 [완료 및 삭제 계약](prediction-learning-and-case-history-ko.md#완료를-위한-상세-설계)을 참고하세요.

삭제와 검토 기한은 읽는 에이전트의 시계로 판단합니다. 따라서 이 경로의 테스트는 Muninn, Norns,
Mimir, 카탈로그 컴파일러에 fixture 사례의 보존 기간과 검토 기간 안에 있는 하나의 고정 시계를 주므로,
어떤 테스트 결과도 테스트를 실행한 날짜에 좌우되지 않습니다.

그래서 `learned_as`(`ObservedOutcome -> Pattern`)에는 생산 가능한 엔드포인트 쌍이 없습니다. Cohort는
sealed 사례를 `case-history:<case_id>:<revision>:<manifest_digest>`로 인용할 뿐 `ObservedOutcome`
신원을 받지 않으므로 이 링크는 날조로만 만들 수 있습니다. 언젠가 선언되더라도 검토된 학습 투영으로
남으며, 학습 기록에서 활성 카탈로그 항목이나 임계값으로 가는 경로를 만들어서는 안 됩니다. 실제 적용 전환은
독립적으로 검토되는 registry의 권한으로 남습니다.

### Forecast와 Pattern을 선언한 이유

두 타입은 카탈로그가 선언하기 전부터 콘솔 band에 있었기 때문에, 가용성 필터가 아무 신호 없이 둘을
제외했습니다. 지금 둘을 선언하는 이유는 각각 고정된 소유 에이전트와 생산 방식을 이미 갖추었기
때문입니다. Heimdall은
[`forecast.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/detection/forecast.rs)에서
`Forecast`를 생산하고, Norns는 `OperatingPatternCompiler`에서 `Pattern`을 생산합니다. Band에서 두
이름을 지웠다면 과잉 주장을 바로잡는 대신 구현된 동작을 가렸을 것입니다. 두 선언은 링크 타입,
투영, 인스턴스 경로, 권한을 추가하지 않으며, 생산 가능한 엔드포인트 쌍이 없으므로
`predicts_breach_of`와 `learned_as`는 미선언으로 남습니다.

### 폐기된 관계 계획

이전 개정판이 [관계 계약](../architecture/operating-ontology-ko.md#관계-계약)의 계약 행으로 표기했던
관계 두 개는 선언하지 않고 폐기합니다. 관련 ObjectType은 의미 질의에 계속 사용할 수 있지만, FDAI는
이 링크를 만드는 활성 계획을 유지하지 않습니다.

| 관계 | 의도한 엔드포인트 | 폐기 결정 |
|------|-------------------|-----------|
| `predicts_breach_of` | Forecast -> 목표 | `ForecastFinding`에 목표 신원이 없고 `Objective`가 개념적 합집합이므로 폐기합니다. 작성자가 대상 엔드포인트를 날조해야만 링크를 만들 수 있습니다. |
| `learned_as` | ObservedOutcome -> Pattern | 코호트가 봉인된 사례 이력 개정만 인용하고 `ObservedOutcome` 신원을 받지 않으므로 폐기합니다. 작성자가 출발 엔드포인트를 날조해야만 링크를 만들 수 있습니다. |

두 이름은 활성 LinkType 카탈로그에 계속 포함하지 않습니다. 어느 계획이든 다시 도입하려면 권위 있는
엔드포인트 생산자, 정확한 release 정책, 답변할 운영 질문을 포함한 새 설계 검토가 필요합니다. 이는
현재 학습 런타임의 잔여 작업이 아닙니다.

## 에이전트 소유권

| 에이전트 | 책임 |
|-------|------|
| Huginn | 벤치마크와 운영 관측을 동일한 이벤트 vocabulary로 정규화합니다. |
| Heimdall | 범위 제한 근거를 수집하고 expected-versus-observed 효과를 닫습니다. |
| Saga | 결정, 시도, postcondition, 롤백 근거를 덧붙이기합니다. |
| Muninn | Access-scoped operational 사례 개정 번호를 봉인하고 메타데이터를 인덱싱합니다. |
| Norns | Balanced 집단을 구성하고 inert `RuleCandidate` 객체를 방출합니다. |
| Mimir | 후보를 재생하고 활성/challenger 행동을 shadow에서 비교하며 실제 적용 전환 또는 demotion을 통제합니다. |
| Forseti | 일반 quality/정책 게이트를 통해 현재 사례와 후보 응답을 판정합니다. |
| Var | Resolved 상한이 요구할 때 독립적인 사람 승인을 기록합니다. |
| Thor | 현재 실행 자격이 있는 promoted 액션만 실행합니다. |
| Vidar | 선언된 롤백을 적용하고 관측된 결과를 발행합니다. |

모든 협업은 타입이 지정된 event-bus 토픽을 사용합니다. 사례 구체화와 learning은 hot 경로
밖에 있습니다. Learner 지연이 detection, 완화, 롤백, 무관한 인시던트를 차단할 수
없습니다.
case-history 구체화기가 없으면 Muninn은 체인을 조용히 멈추지 않고 예측 학습 성능 저하
상태를 보고합니다. Muninn의 운영 보낼 편지함은 시작 시 대기 행을 복구한 뒤 새 구체화 작업을
수락하므로, 다시 시도 가능한 예측 결과는 case-history 입력이 재개될 때까지 계보를 유지합니다.

## 벤치마크 입력

Evaluation 결과는 다음을 모두 제공할 때만 case-history 입력 자격을 얻습니다.

1. 안정적인 시나리오 및 시도 신원 다이제스트;
2. 결정 전에 수집된 범위 제한 agent-visible 근거;
3. 근거에 기반한 diagnosis와 인용한 룰 또는 근거 참조;
4. Proposed 액션과 검증기/risk/승인 결정;
5. 예행 실행 또는 명시적인 no-mutation 증적;
6. 관찰된 postcondition과 외부 검증;
7. 변경 또는 convergence가 실패한 경우 롤백 근거.

어댑터는 이 필드를 일반 사례 출처 기록으로 매핑합니다. Hidden oracle 텍스트, 판정자 예상
답변, 벤치마크 구현 상세, raw 자격 증명은 거부됩니다. 벤치마크 점수는 외부
검증으로 저장되며 root-cause 라벨이나 실제 적용 결정이 되지 않습니다.

## 운영 대상 흡수

벤치마크 통과와 FDAI 기능은 별도 상태입니다. FDAI는 다음 상태를 명시적으로 기록합니다.

- **`benchmark_passed`:** 외부 diagnosis 및 완화 검사가 하나의 시도를 수락했습니다.
- **`operationalized`:** 일반 FDAI 에이전트가 벤치마크 패키지 가져오기나 evaluation 세션 없이
   근거를 수집하고 통제된 액션을 제안하거나 실행할 수 있습니다.
- **`azure_validated`:** 동일한 운영 경로가 적용 Azure 리소스를 대상으로 non-production
   훈련을 통과했으며 프로바이더 신원, postcondition, 롤백, 감사 증적을 포함합니다.

통과한 처리는 근거로 사례 이력에 들어갈 수 있지만 operationalize되기 전에는
재사용 처리, 후보 성공, FDAI 기능으로 계산되지 않습니다. Azure가 구현
프로바이더이므로 완료에는 `azure_validated`도 필요합니다. 각 operational 사례는 대상 프로파일,
정본 리소스 타입, 근거 기능 id, 액션 타입 id, 담당 에이전트, operational 프로바이더
참조, 증명 참조, 지원되지 않는 표면을 기록합니다.

| 대상 프로파일 | 필요한 운영 증명 |
|--------------|------------------|
| Kubernetes | 일반 Heimdall 및 ControlLoop 경로가 동일한 범위 제한 Kubernetes API 근거와 통제된 액션 어댑터를 사용합니다. Non-production AKS 훈련에서 전체 diagnosis, 승인, 예행 실행, 변경, postcondition, 롤백, 감사, restart-replay 경로를 증명합니다. |
| AKS-integrated Kubernetes | 위 Kubernetes 증명에 노드 풀, 규모 집합, networking, 신원, 부하 balancing, 저장소, control-plane 상태와 관련된 Azure management-plane 근거를 결합합니다. 적용 가능한 경우 Azure Resource Graph는 토폴로지, Activity Log는 변경 근거, Azure Monitor 또는 managed Prometheus는 텔레메트리를 제공합니다. |
| Azure 리소스 | 실패 지문이 정본 `ResourceType`을 사용하고, 주입된 `Inventory` 프로바이더가 토폴로지를 제공하며, Azure Monitor, Activity Log, 정책, 비용 또는 service-health 어댑터가 현재 근거를 제공합니다. 통제된 Azure 액션 프로바이더가 예행 실행, 실행, postcondition, 롤백 증적을 제공합니다. |

사용할 수 없는 Azure 어댑터는 지원되지 않는 표면으로 기록합니다. 암묵적인 성공이나 실제 운영
근거로 표시되는 synthetic 고정본이 될 수 없고 benchmark-only logic을 추가할 이유도 될 수
없습니다. Portable Kubernetes 행동은 코어에서 cloud-provider-neutral로 유지하고 AKS 및
기타 Azure 연결은 전달과 조립에 둡니다.

## 런타임 재사용

T1은 유사도 순위 전에 규칙 기반 필터로 이전 사례를 검색합니다.

1. Resource 타입, 실패 방식, 필수 토폴로지 역할을 일치시킵니다.
2. Stale 근거, censored 결과, 해결되지 않은 롤백, 정책 escape를 제외합니다.
3. 남은 사례 카드를 symptom 및 그래프 유사도로 정렬합니다.
4. 과거 raw 매개변수가 아니라 후보 `ActionType` 참조를 복원합니다.
5. 현재 근거를 다시 수집하고 모든 precondition, 대상 신원, 영향 범위,
   정책 결정을 재평가합니다.
6. 현재 그래프가 다르거나 근거가 부족하면 사람 검토로 보류합니다.

현재 재사용 검증 증적은 전체 이벤트, 정확한 매개변수, 액션 서명, 규칙, 불변 사례를
결합합니다. Azure 어댑터는 구성된 제공자에게 독립 검증 증적을 요청하며 Core는 조회가 끝난
후의 판단 시각으로 검사합니다. 관측의 과거 시각을 사용하지 않으며 만료 시각부터 재사용을
보류합니다. 임베딩, 검색, 검증을 합한 총 마감의 기본값은 5초입니다. 시간 초과는 검토 보류로
처리하고 호출자의 취소는 완료된 판정을 만들지 않은 채 전달합니다.

과거 성공은 검색 관련성만 높입니다. 검증기, risk 게이트, 사람 승인, 예행 실행, 리소스 잠금,
멱등성, postcondition, 롤백, 감사를 우회하지 않습니다.

## 제공 계획

| Wave | 변경 | 종료 기준 |
|------|------|-----------|
| O0 - 계약 고정본 | 구현됨: 정본 operational-case 및 failure-fingerprint 모델과 고정본입니다. | 이름이 다른 두 환경이 같은 지문을 만들고 방식 또는 토폴로지 변경은 다른 지문을 만듭니다. |
| O1 - 사례 변환 결과 | 구현됨: 변경할 수 없는 입력, 허용 목록 증적 compilation, 변환 결과, artifact-first 쓰기 담당 intake, 범용 메타데이터 영속성, 개정 번호 backfill입니다. | 정본 다이제스트, 민감정보 제거, 바이트 상한, 중복 전달, negative-outcome, StateStore, PostgreSQL, 이전 방식 예측 호환성 테스트가 통과합니다. 어댑터는 룰/액션 카탈로그를 쓰지 않습니다. |
| O2 - 집단 컴파일러 | 구현됨: Huginn이 strict operational-case 이벤트를 전달하고 Muninn이 범위가 제한된 지문 집단을 봉인 및 저장하며 Norns가 합의와 비율 한도를 거쳐 기존 inert `RuleCandidate` 대응을 발행합니다. | 이름이 다른 같은 지문 사례는 합류하고 다른 방식은 합류하지 않습니다. Success-only 및 raw `ResponseOutcome` 근거는 보류되며 balanced 근거는 변경할 수 없는 개정 번호 인용과 함께 한 번만 발행됩니다. |
| O3 - 카탈로그 compilation | 선택적인 보호된 AKS one-shot으로 구현했습니다. frozen case는 Huginn에 들어가고 Muninn이 봉인하며 Norns가 비활성 후보를 내보내고 Mimir가 내용 주소 방식 초안 검토 하나를 컴파일하고 게시하며 Saga가 이벤트 chain을 봉인합니다. 비공개 GitHub App 게시자는 정확한 열린 초안, label, head commit과 review document, base, merge 및 auto-merge 상태를 독립적으로 읽습니다. | 실패하거나 충돌하는 증적은 후보를 격리합니다. 동시 재시도는 한 번만 publish하고 해결되지 않은 용량은 제거 없이 backpressure하며 어떤 검토 패키지도 활성화, merge, 실제 적용 전환 또는 관리 리소스 변경 권한을 부여하지 않습니다. |
| O4 - T1 reuse | Core 및 영속성 구현됨: T1은 변경할 수 없는 operational-case 맥락을 저장하고 injected current-evidence 검증기를 받아 실패 지문, 리소스 타입, 토폴로지 역할, 그래프, 소유자, precondition, 신원, 영향 범위, 정책, 예행 실행, 멱등성, 롤백 상태를 다시 확인합니다. 서명은 정본 매개변수와 full 사례 맥락을 연결합니다. 구체적인 Kubernetes 및 Azure 수집기는 O5/O6 연결입니다. | 검증기 또는 근거 누락, stale 또는 변경된 맥락, 안전성 검사 실패는 변경 없이 항상 검토 보류됩니다. Azure는 evaluation 시계 기준 범위가 제한된 캐시 age를 평가하면서 이벤트 인제스트 직전 recent 캐시를 허용합니다. 이전 방식 인시던트 pattern은 기존 동작을 유지합니다. |
| O5 - AKS 전달 | 구현 및 non-production 실제 운영 검증 완료: 기존 Kubernetes 및 Azure 읽기 경계가 현재 reuse, temporal causality, Dynamic 요청에 근거를 제공합니다. One-pod invalid-image fault는 서버 예행 실행, isolated 이름 공간, 45초 관측 구간을 사용했습니다. | Kubernetes는 `ErrImagePull` 및 `ImagePullBackOff`를 보고했고 Azure Monitor는 pod `Pending`, Log Analytics는 pull 실패와 terminating 근거, Activity Log는 클러스터 수명 주기를 보존했습니다. 이름 공간 삭제로 롤백을 완료하고 one-node 클러스터는 `Stopped` / `Succeeded`로 돌아갔습니다. 운영은 사용 불가로 유지했습니다. |
| O6 - Azure 리소스 absorption | 구현됨: strict promoted-inventory 스냅샷과 구성된 Azure 메트릭이 Kubernetes 및 non-Kubernetes 리소스 타입에 범용 current-reuse, causal, Dynamic 근거 연결을 제공합니다. | 읽기 전용 non-production Container App 훈련에서 healthy 활성 개정 번호 1개, 복제본 1개, 재시작 0회, administrative 쓰기 없이 동일한 pre/게시 상태를 관측했습니다. 단위 근거는 벤치마크 가져오기 없이 정책/precondition/예행 실행 실패 시 차단, 온톨로지 변환 결과, 범위가 제한된 조회, 규칙 기반 재시작 재생을 증명합니다. |
| O7 - 실제 적용 전환 측정 | Core 구현됨: 변경할 수 없는 FDAI 개정 번호, ActionType 다이제스트, 시나리오 사례, 권위 있는 측정 단위, 최신 correction, 정확한 임계값 정책 다이제스트가 고정된 벤치마크와 live-shadow 집단을 결합합니다. Correction은 집단, 사례, 관측 시간, causal 계보를 바꿀 수 없습니다. Audited 멱등적 실행기는 separate Wilson 95% 집단 한계, 서로 다른 실제 운영 일, executed-action 롤백과 완전한 recurrence 구간, zero escape, 검증된 causal 증적, Dynamic 검토 비율을 측정합니다. Closed causal 증적은 confirmed 종결일 때만 조건을 충족합니다. 배포는 근거 출처와 증적/단위 검증기를 연결합니다. | Raw scalar 메트릭은 promote할 수 없습니다. 내용 주소 기반 실제 적용 판정 다이제스트는 근거와 정책 다이제스트를 합성하며, 검토, 증적 저장, 직접 실제 적용 요청, 영속 적용, 재시작 readback은 모두 이 ID를 결속합니다. 임계값을 바꾸려면 새로 검토된 증적이 필요합니다. 실패한 evaluation 감사는 이후 successful 증적을 막지 않고 repeated 증적은 original 실제 적용 전환 시간을 보존하며 저장된 적용은 재시작 후 다시 verify됩니다. 모든 액션별 게이트가 통과해야 별도 검토가 가능하며 현재 훈련은 필요한 action-specific 일과 확신도 샘플 크기가 없어 보류 상태입니다. |

O0부터 O4까지는 cloud-provider-neutral입니다. O5와 O6는 learned pattern이나 control-loop
권한 모델을 바꾸지 않고 Azure 근거 연결을 제공합니다.

배포된 O3 trigger는 근거 전용으로 유지됩니다. 검토된 비공개 GitHub App 프로필만
수락하고 static token과 메모리 transport 또는 audit를 거부하며, 실행 중인 Pantheon과
같은 타입 agent topic을 통해 frozen operational case를 게시합니다. Managed Host는
애플리케이션 및 inventory 종결 뒤에만 중지된 template을 시작하고 내용 주소 방식 실행 전
기록을 보존하며 durable Saga chain 검증과 독립 초안 PR 재확인이 모두 완료된 뒤에만 성공을
기록합니다. 생성 Rule ID는 `learned.operational.` namespace와 24자리 16진수 suffix를 유지해
정확한 `rule:<id>` label이 GitHub의 50자 상한에 들어가며 exact rule 또는 action label이
상한을 넘으면 fail-closed 처리합니다.

## 초기 구현 범위

O0부터 O2 배치는 Python에서 다음 기반을 구현했습니다. Rust에는 없습니다.

1. `OperationalCaseProjection`과 `FailureFingerprint`는 변경할 수 없는 순수 모델입니다.
2. 정본 식별자, 정렬 및 중복 제거된 그래프 서술자, 스키마 버전만 지문
   입력을 구성합니다.
3. Sealed 사례 개정 번호 신원과 근거 참조가 변경할 수 없는 learning 변환 결과를
   구성합니다.
4. 테스트는 environment-name 및 input-order independence와 방식/토폴로지 민감도를
   검증합니다.
5. Strict 증적 스키마는 범위가 제한된 standard 사실을 변경할 수 없는 `CaseSourceRecord`로 compile합니다.
6. `CaseHistoryMaterializer`는 duplicate-delivery 멱등성, 추가 전용 출처 continuity,
   보존, legal 보류, 부정 결과 보존과 함께 액션 및 인시던트 사례를 봉인합니다.
7. Huginn은 범위가 제한된 strict 입력을 `case_history.operational_case.v1`으로 전달할 수 있고 Muninn은
   알 수 없음 필드 또는 잘못된 생산자를 실패 시 차단으로 보류합니다.
8. Huginn과 Muninn은 실패 지문을 이벤트 및 맥락 상관관계 파티션으로 사용합니다.
   Muninn은 지문별 변경할 수 없는 사례를 최대 100개 저장하고 사례 신원, 개정 번호, 매니페스트
   다이제스트, 분류, 다이제스트 근거를 `object.context-index`로 publish합니다.
9. Norns는 하나의 지문과 ActionType, 검증된 성공, 부정/컨트롤 근거를 요구하고
   pattern 다이제스트로 deduplicate하며 합의와 제안 비율 한도를 거친 inert 대응만 발행합니다.
   Raw `ResponseOutcome` 텔레메트리는 후보를 만들 수 없습니다.

## Norns 합의 및 카탈로그 경계

Norns는 카탈로그 또는 임계값을 변경하지 않고 Saga-to-learning 루프를 닫습니다. 모든 출력은 publish
전에 세 가지 규칙 기반 내부 perspective를 요구하는 inert `RuleCandidate`입니다.

| Perspective | 범위가 제한된 검사 |
|-------------|---------------|
| Urd | Historical 근거가 근거에 기반한 상태입니다. |
| Verdandi | 현재 후보 계약과 Norns 소유권이 valid합니다. |
| Skuld | 제안이 자율성을 높이거나 적용에 진입하지 않습니다. |

이 perspective는 에이전트나 버스 principal이 아닙니다. Norns가 sole 쓰기 담당으로 유지됩니다. `3/3` agreement는
범위가 제한된 `norns_consensus` 하나를 발행하고 disagreement는 free-form reasoning 없이 집계 보류를
유지합니다. 규칙 기반 후보 출처에는 repeated 지문, rollback-rate adjustment, 재정의 또는
승인 거절, retirement 및 선택적 시나리오 공백이 포함됩니다.
독립적으로 재현되고 exact versioned 대상 Rule을 가진 의미 수집 공백도 포함됩니다. 해당
후보는 게시 전에 저장되며 실제 적용 전환 권한을 갖지 않습니다.

Trajectory intake는 검토된 집계만 받습니다. Muninn은 strict operational 사례를 봉인하고 범위가 제한된
failure-fingerprint 집단을 publish합니다. Norns는 구체화 전에 100개 초과 집단을 차단하고 하나의
지문, 하나의 ActionType, balanced 성공/부정 근거, 변경할 수 없는 개정 번호, 고정된 상관관계 및
멱등성 키를 요구합니다. 범위가 제한된 5,000-entry pending 큐에만 발행합니다. Mimir는 검토를
serialize하고 실패한 증적을 격리 구역하며 backpressure를 적용하고 멱등적 PR 게시 후
간결하게 정리합니다. 검토된 카탈로그 PR과 reload만 activation 경로이며 Saga는 Mimir-owned `object.rule` 이벤트의
검토 결과를 봉인합니다.

## 검증 매트릭스

| 항목 | 필요한 증명 |
|------|-------------|
| 일반화 | Synthetic 환경 간 동일 방식 및 그래프 형태가 하나의 지문을 만듭니다. |
| 비노출 | Customer id, 벤치마크 id, raw 로그, 프롬프트, 예상 답변이 지문 또는 사례 메타데이터에 들어갈 수 없습니다. |
| 완전성 | 모든 변경 시도가 precondition, 예행 실행, 최종 증적, postcondition, 롤백 상태를 기록합니다. |
| 부정 learning | 실패한, refused, rolled-back, recurrence 사례가 후보 충족 여부를 낮추거나 차단합니다. |
| 에이전트 소유권 | Muninn만 사례를 봉인하고 Norns가 후보를 제안하며 Mimir가 카탈로그 growth를 통제하고 Thor가 실행합니다. |
| 결정성 | 입력 순서는 정본 바이트 또는 지문을 바꾸지 않고 근거 변경은 변경합니다. |
| 안전성 | Historical reuse는 현재 검증기, 정책, risk, 승인, 잠금, 멱등성, 롤백 검사를 우회할 수 없습니다. |
| 벤치마크 동등성 | Evaluation 어댑터는 standard 사례 입력을 방출하며 후보 컴파일러나 learned 실행기를 포함하지 않습니다. |
| 배포 동등성 | 로컬 훈련과 AKS가 동일한 변환 결과, 지문, 후보, 액션 계약을 사용합니다. |
| AKS 동등성 | 모든 Kubernetes 처리가 non-production AKS에서 같은 종단 간 경로를 통과하며 integrated fault는 Kubernetes API와 Azure management-plane 근거를 모두 포함합니다. |
| Azure absorption | 모든 non-Kubernetes 처리가 정본 리소스 타입, Azure 근거 프로바이더, 담당 에이전트, 통제된 액션 프로바이더 또는 명시적인 no-mutation 결과, non-production 증명을 지정합니다. |
| 커버리지 honesty | 누락 프로바이더 커버리지는 명시적인 지원하지 않는 표면으로 남고 `operationalized` 또는 `azure_validated`를 충족할 수 없습니다. |

## O7 근거 배포 계약

O7 작업은 검토된 근거를 소비하며 live 관측을 수집하거나 만들어내지 않습니다. 배포는 digest만
포함한 JSON 파일을 고정된 런타임 이미지에 패키징하거나 보호된 읽기 전용 mount로 제공합니다.
구성된 근거 root는 컨테이너 내부의 절대 경로이고 manifest와 모든 batch 경로는 상대 경로로
root 안에 유지됩니다. Symlink, 일반 파일이 아닌 항목, 경로 이탈, 크기 상한 초과, digest 불일치,
알 수 없는 필드, 검증되지 않은 causal 또는 측정 단위 참조는 실패 시 차단됩니다.

Manifest는 `schema_version: 1.0.0`을 사용하며 정확히 다음 필드를 포함합니다.

- `batches`: ActionType별 `action_type_name`, 상대 `path`, 예상 정본 `content_digest` 항목입니다.
- `causal_receipt_digests`: 허용되는 causal receipt SHA-256 digest의 완전한 목록입니다.
- `unit_evidence_refs`: 정본 측정 단위 id와 정확한 근거 digest 집합의 매핑입니다.

각 batch는 전체 FDAI 개정 번호, 시나리오 집합 버전, ActionType 이름, 버전 및 digest, 봉인 시각,
범위가 제한된 record를 연결합니다. Record는 정본 시나리오 사례, cohort, 관측 시각, 실행 및
rollback 사실, 재발 구간 상태, causal receipt, Dynamic 검토 상태, 고유 근거 digest를 담습니다.
Correction은 같은 측정 단위의 `audit_sequence`만 높일 수 있고 cohort, 사례, 관측 시각 또는
causal 계보를 바꿀 수 없습니다.

Terraform은 `operational_promotion_measurement_enabled=true`일 때만 Container Apps 작업을
생성합니다. 배포는 전체 불변 `operational_promotion_measurement_revision`, 절대 경로인
`operational_promotion_evidence_root`, 상대 경로인 `operational_promotion_manifest`도 제공합니다.
작업은 기존 managed identity와 Key Vault 기반 StateStore DSN을 재사용합니다. 측정하고 증적을
저장할 뿐 카탈로그, 실제 적용 전환 registry 또는 실행기 권한은 갖지 않습니다.
## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/rules-and-detection/operational-learning-ontology.md) |
| 공유 서비스, 목표, 결정, 효과 의미 | [FDAI 운영 온톨로지](../architecture/operating-ontology-ko.md) |
| 변경할 수 없는 사례 개정 번호와 통제된 analysis | [Prediction learning and 사례 이력](prediction-learning-and-case-history-ko.md) |
| 액션 안전성 및 실제 적용 전환 필드 | [액션 온톨로지](../decisioning/action-ontology-ko.md) |
| 외부 실행 장치 권한 경계 | [벤치마크 어댑터](../interfaces/benchmark-adapters-ko.md) |
| Rule 후보 및 실제 적용 전환 거버넌스 | [Rule 거버넌스](rule-governance-ko.md) |
| 검토된 trajectory intake | [통제된 trajectory datasets](../interfaces/governed-trajectory-datasets-ko.md) |
