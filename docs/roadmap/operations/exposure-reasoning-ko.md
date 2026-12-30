---
title: 노출 추론
translation_of: exposure-reasoning.md
translation_source_sha: 17392dc5b680851e10754f43cdd26d5909147fdf
translation_revised: 2026-12-25
---

# 노출 추론

이 문서는 CVE가 없는, 안전하지 않을 수 있는 엔드포인트 구성을 FDAI가 어떻게 추론할지 설계합니다.
타입이 지정된 리소스 사실, ID 통제, 제품 가입 허용, API 인증, 백엔드 증거를 결합한 다음, 각 결론의
전제와 반증을 기록합니다.

> **상태: 설계만 있습니다. 이 문서의 어떤 항목도 구현되지 않았습니다.** 이 저장소에는 수집기,
> 평가기, 메커니즘 카탈로그, probe, 모델 adapter, 명령이 없습니다. 이전의 로컬 Python prototype은
> 병합되지 않았고, 제품은 현재 Rust입니다. 아래의 모든 구성 요소는 계획이며 다음 단계는 P0입니다.
> [구현 원장](../../roadmap-implementation/operations/exposure-reasoning.md)을 참고하세요.

> **범위:** 이 설계는 shadow 전용입니다. 실행, 승인, 규칙 실제 적용 전환 권한을 부여하지 않으며 어떤 것도
> 자동으로 실제 적용으로 전환하거나 배포하지 않습니다.
> [AI 자동화 공격형 노출 방어](ai-offensive-exposure-defense-ko.md)는 공격 속도와 로그인 공격의
> 경제성을 모델링해 탐지와 차단에 대응시키는 문서이고, 이 문서는 증거로 확인한 하나의 구성 경로가
> 검토된 보안 불변식을 위반하는지를 묻습니다.

## 설계 한눈에 보기

계획한 평가는 방향이 있는 경로를 따릅니다.

```text
Secured ObjectSet from the ontology instance store
  endpoint --portal_exposes_api_product--> product --api_product_includes_api--> API --routes_to--> backend
  typed facts + source/time/completeness metadata
  -> bounded T0 predicates and path-specific refutations
  -> holds | refuted | unknown
  -> inert report signals and review candidates
```

- **T0(정해진 규칙):** 생성한 Rego가 아니라 범위가 제한된 타입 지정 predicate interpreter를
  사용합니다. 따라서 후보 표현식은 실행할 수 없고 독립적으로 테스트할 수 있습니다.
- **T1(구조 유사도):** 검토된 메커니즘을 제안합니다.
- **T2(근거가 있는 모델 추론):** 비활성 predicate를 제안합니다. 규칙 기반 verifier만 후보를 이후
  검토 대상으로 받아들일 수 있습니다.

이 설계는 모델링한 불변식의 위반을 탐지하며, 알려지지 않은 모든 취약점을 탐지하지 않습니다.
구성상의 노출, 입증된 도달 가능성, 악용은 서로 다른 주장입니다.

예시: 관측 사실이 공개 portal, 암호 provider, 구독을 자동 승인하는 게시된 제품을 보여 줌 ->
T0가 해당 경로에서 반증을 찾지 못함 -> `holds` -> 검토용 비활성 report signal -> 조치 없음.

## 구현 계획

시작한 단계는 없습니다. 각 종료 조건은 앞으로 입증할 항목이며 이미 얻은 결과가 아닙니다.

| 단계 | 계획한 구성 요소 | 종료 조건 |
|------|------------------|-----------|
| P0 | 동결한 E1-E6 competency case와 API Management 경로 corpus | 기존 `Resource` 객체로 질문에 답하거나, 실패한 case가 새 선언의 필요성을 입증합니다. |
| P1 | 구성된 엔드포인트 추출과 범위가 제한된 API Management 하위 리소스 읽기 | Custom domain, 사용할 수 없는 source, pagination 범위, ETag drift를 테스트합니다. |
| P2 | 데이터로 정의한 메커니즘 5개와 범위가 제한된 T0 경로 평가 | 성립, 반증, unknown, stale, 충돌, 부분, 순환, budget case가 통과합니다. |
| P3 | 명시적으로 opt-in하는 DNS 고정 및 감사 적용 HTTPS HEAD 관측 | Mock transport가 HEAD, Host/SNI, 자격 증명 없음, 거부, 취소를 확인합니다. |
| P4 | T1 구조 후보 순위화 | 제안은 finding을 만들지 않고 안전을 선언하지 않습니다. |
| P5 | 두 모델의 residual 제안 lane과 최소화한 Azure adapter | Digest, 인용, 불일치, 비활성 경로, 재시도 없는 provider 테스트가 통과합니다. |

이 단계를 완료해도 live 검증이나 활성화가 되지는 않습니다. 둘은 별도로 남습니다.

## P0 corpus

P0는 선언이나 평가기를 작성하기 전에 질문과 기대 답을 동결합니다.

### Competency 질문

| Id | 질문 |
|----|------|
| E1 | 선택한 Resource에는 어떤 구성된 진입점이 속합니까? |
| E2 | 어떤 선언된 UI 설정이 관측한 API 동작과 모순됩니까? |
| E3 | 어떤 endpoint/product/API/backend 경로가 자격 증명 획득을 허용합니까? |
| E4 | 어떤 필수 사실 또는 관계가 unknown, 부분, 충돌, stale 상태입니까? |
| E5 | 어떤 검토된 메커니즘의 구조 fingerprint가 일치합니까? |
| E6 | 어떤 전제, 반증, 증거 참조가 이 결론을 설명합니까? |

### API Management 경로 사실

경로 case는 `endpoint -> product -> API -> backend` 경로에서 `INV-CRED` 메커니즘을 평가합니다.

| 경로 node | 사실 | 양성 case의 값 | 경로를 반증하는 값 |
|-----------|------|----------------|--------------------|
| endpoint | `public_access` | `true` | `false` |
| endpoint | `basic_enabled` | `true` | `false` |
| product | `published` | `true` | `false` |
| product | `subscription_required` | `true` | `false` |
| product | `approval_required` | `false` | `true` |
| API | `caller_auth_required` | `false` | `true` |
| backend | `caller_auth_required` | `false` | `true` |

### API Management 경로 case

| Case | 기대 결과 | 주어진 조건 |
|------|-----------|-------------|
| 양성 | `holds` | Snapshot과 경로가 완전하고, 모든 관계를 현재 inventory generation에 대해 독립적으로 검증했으며, 모든 사실을 양성 case 값으로 관측했습니다. |
| 반증 | `refuted` | Snapshot과 경로가 완전하고, 하나 이상의 사실을 반증하는 값으로 관측했습니다. |
| Unknown | `unknown` | Snapshot 또는 경로가 불완전하거나, 관측한 값 중 경로를 반증하는 것이 없으면서 필수 사실이나 관계가 누락, 부분, 충돌, stale 상태입니다. |

Corpus는 다음 경계도 포함해야 합니다.

- **백엔드 자격 증명:** Gateway에서 backend로 가는 managed identity나 service credential은 원래
  caller를 인증하지 않으므로 경로를 반증하지 않습니다.
- **일반 인증:** 일반적인 `strong_auth` 사실은 자격 증명 획득 경로를 반증할 수 없습니다. Policy
  text만으로는 상속된 유효 인증을 입증하지 못합니다.
- **승인 구성:** 값이 없거나 형식이 잘못되면 `unknown`이며, "허용적이지 않음"으로 보지 않습니다.
- **도달 가능성:** Gateway public-network flag는 portal이 비공개임을 입증하지 않습니다.
- **Lane:** Desired policy, 실행 의도, 파생 주장은 관측 사실을 대신할 수 없습니다.
- **경로 범위:** `refuted`는 해당 메커니즘과 경로에만 적용됩니다. 전체가 안전하다는 뜻이 아닙니다.

## Capability 조합 추론

P0-P5 다음의 질문은 "행위자가 증거로 확인한 capability를 조합해 승인된 constraint를 위반하는
effect를 만들 수 있는가?"입니다. 탐색 공간은 리소스, 정책, ID, 시간에 걸쳐 열려 있습니다. 유한한
scenario catalog는 이를 모두 열거하거나 알려지지 않은 약점이 없음을 증명할 수 없습니다. 따라서
이 설계는 이름 있는 case의 일치에만 의존하지 않고 검토된 의미를 조합하며, 규칙 기반 검증은 그대로
유지합니다.

### Semantic kernel

| 개념 | 필요한 의미 |
|------|-------------|
| 초기 capability | 행위자가 어떤 대상과 범위에서 실제로 제어하거나 수행할 수 있는 것입니다. 가정한 초기 침해는 명시적 assumption으로 남습니다. |
| 조건부 전이 | 추가 capability나 effect를 얻는 데 필요한 capability, 리소스 상태, 통제의 결합입니다. 리소스 의존성만으로는 권한 위임이 아닙니다. |
| 신뢰 경계 | 각 hop에서 허용하는 issuer, subject, audience, tenant, environment, management/data-plane 조건입니다. |
| 시간 | 겹치는 유효 구간, 호환되는 source generation, 폐기 의미, 문서화된 전파 지연입니다. |
| Constraint | Desired lane의 버전이 지정된 승인 요구사항이며, 관측한 구성에서 추론한 기대가 아닙니다. |
| Proof | 전제, source receipt, 도출 단계, 범위가 지정된 반증, 누락 관측, 모델/release identity입니다. |

기존 canonical type과 evidence lane은 의미가 맞을 때만 사용합니다. `Principal`에는 목적에 묶인
필드가 있고, `AccessGrant`는 적용된 governed grant를 나타내며 모든 provider role assignment를
나타내지 않습니다. 사고 전 가설은 Incident, 거부된 action의 `SecurityEvent`, incident에 묶인
`CausalHypothesis`를 만들어 내지 않습니다. 새 선언은 실패한 competency case가 정당화해야 합니다.
분석은 비공개 proof 구조와 검토된 query contract를 사용하며, 두 번째 권한 graph를 만들지 않습니다.

### 범위가 제한된 추론

증거로 확인한 행위자 capability에서 앞으로, 보호 대상 effect에서 뒤로 탐색합니다. Type, scope,
policy, time이 호환되는 전이만 연결합니다. Source별 평가기는 각자의 allow, deny, condition,
inheritance, token 의미를 유지하며, 한 서비스의 authorization 규칙이 다른 서비스의 규칙을 대신할
수 없습니다. 가능한 capability는 그것이 사용됐다는 증거가 아닙니다.

예를 들어 개발 입력의 제어, 해당 artifact의 production workload 실제 적용 전환, 그 workload의 보호 데이터
접근은 일치하는 scenario id 없이도 의도하지 않은 경로로 조합될 수 있습니다. 각 전이에는 행위자
제어, 승인 경계, 실제 identity 사용, 유효 permission의 증거가 여전히 필요합니다. 공유 identity나
topology만으로는 경로를 입증하지 못합니다.

- **닫힌 의미:** 검토된 의미는 범위가 제한된 typed intermediate representation으로 compile됩니다.
  등록되지 않은 link, 임의 code, 자유 변수, 지원하지 않는 negation은 거부합니다. 서비스 의미가
  없으면 전이를 지어내지 않고 model gap을 만듭니다. 모델 간 합의는 독립 검증도, 확장을 활성화할
  권한도 아닙니다.
- **Proof:** 각 결론은 근거 도출을 방향성 비순환 graph로 기록합니다. 누락, 부분, stale, 충돌 증거는
  사유와 함께 `unknown`으로 남습니다. 반증은 증거가 있는 경로만 차단합니다.
- **분리된 주장:** Capability, reachability, 재현한 동작, 관측한 impact, 검증한 mitigation은 구분해
  둡니다. 결과는 query scope, cutoff, source generation, logic 및 ontology release, assumption, 탐색
  경계, `execution_authority=false`를 고정합니다.
- **반증 coverage:** 존재 rule을 반증하려면 관측된 관계 row만이 아니라 범위 안의 typed entity
  domain 전체를 확인해야 합니다. 대상 binding이 빠졌거나 literal 존재 조건이 unbounded이면 반증을
  확정할 수 없습니다. 구체적으로 지원되는 witness 하나는 `holds`에 충분합니다.
- **한계:** State, transition, depth, time, observation에는 상한이 있습니다. 동등 state를 합칠 때
  결정에 관련된 capability, policy, time 차이를 보존합니다. 허위 경로를 만들 수 있는 abstraction은
  지원되는 finding을 내기 전에 구체 반례 확인이 필요합니다.
- **충실한 보존:** Proof는 실제 증거, 전제, 유효 구간, source generation, assumption을 유지합니다.
  서로 다른 차단 경로는 각자의 rule 및 전제 identity를 보존하며, proof 재사용이 다른 반증의 증거를
  만들어 낼 수 없습니다.
- **Budget 한계:** Pruning과 조기 중단은 탐색 경계에 기록합니다. 완전하게 admission된 증거와 지원되는
  monotone root는 무관한 탐색 한계가 있어도 `holds`를 유지할 수 있습니다. 불완전하거나 지원되지 않는
  입력은 그렇지 않으며, budget에 걸린 반증은 `unknown`으로 남습니다.
- **안전 주장 금지:** "경로를 찾지 못함"은 탐색한 model에 지원되는 경로가 없다는 뜻일 뿐, 환경이
  안전하다는 뜻이 아닙니다. 전제가 바뀌면 proof를 무효화하고 주기적으로 reconcile합니다.

### Competency 중심 전달 계획

시작한 step은 없습니다.

| Step | 계획한 산출물 | 종료 조건 |
|------|---------------|-----------|
| S1 | Capability 및 transition contract | Case가 결합 permission, delegation 대 topology, issuer/audience/tenant 경계, 겹치는 시간, 폐기, 충돌 증거를 다루며 각각 성립, 반증, unknown 결과가 있습니다. 새 선언은 입증된 model gap에만 대응합니다. |
| S2 | Typed composition 및 proof engine | 이전에 보지 못한 조합이 case-id 조회 없이 재생 가능한 proof나 범위가 지정된 반증을 만듭니다. 지원하지 않는 의미, 허위 abstract path, 순환, 소진한 budget은 finding이나 안전 주장이 될 수 없습니다. |
| S3 | Source binding 및 incremental invalidation | 각 전제가 승인된 source generation에 묶입니다. 변경되거나 폐기된 증거는 종속 proof를 무효화하며, 누락 event reconciliation이 전체 재계산과 일치합니다. |
| S4 | 독립 novelty 및 counterexample 평가 | 보류한 관계 조합, 원인 family, 시간 경계에서 동결한 독립 기대치 대비 proof validity, precision과 recall, held 및 truncated 비율, sample 크기, cost를 게시합니다. |
| S5 | 범위가 지정된 운영 qualification | 증거만 확인하는 검사가 하나의 program, release, revision, scope, approval에 대해 외부에서 admission한 재현, 독립 effect, mitigation readback, 정상 동작, shadow, promotion 및 recall receipt를 요구합니다. 합성 증거는 lab 전용입니다. |

S1에는 최소 corpus 크기가 필요하지 않습니다. Case는 서비스별 quota를 채우지 않고 경쟁하는 해석을
구분하도록 고르며, resource 이름을 바꿔 하나의 보류 원인을 학습과 평가에 나누지 않습니다. 평가 전에
risk 기반 threshold를 동결하고, 실패, negative control, 관측 gap을 분리해 관리하며, scenario row
수를 추론 coverage로 세지 않습니다.

### Capability 평가 contract

- **정확한 release:** Capability program은 타입 지정 predicate와 range-restricted conjunctive rule을
  정확한 ontology 및 logic release에 묶습니다. 파생 predicate는 관측 증거로 공급할 수 없고, literal
  값은 자연어 분류가 아니라 정확한 일치를 사용합니다.
- **Source 소유 사실:** 단항 사실은 source scope와 generation을 가집니다. 이항 사실은 독립적으로
  검증한 canonical link에서만 나옵니다. ARM role이나 network 의존성은 유효 access를 뜻하지 않습니다.
- **시간:** Proof는 원래의 freshness 기한이나 더 이른 명시적 만료에 끝납니다. 구간을 좁혀도
  freshness가 다시 시작되지 않으며, 만료 경계는 배타적입니다.
- **Admission:** 평가는 admission된 object set과 grounded goal만 읽습니다. 주입된 program이 없으면
  결과는 명시적으로 사용할 수 없음이며, 기본값이나 안전 주장이 아닙니다.
- **Provenance 한도:** Source metadata는 evidence reference 최대 32개와 UTF-8 4096 byte,
  enriched evidence는 128개와 16384 byte를 허용합니다. 한도를 넘는 입력은 자르지 않고 거부합니다.
- **Cache:** Key는 program, snapshot, goal, cutoff, budget을 포함합니다. 보존량에는 상한이 있고(직렬화
  기준 기본 4 MiB), source, evidence, scope가 바뀌면 영향받는 entry를 무효화합니다.
- **평가:** 기대 결과는 독립적으로 admission하고 동결합니다. Unknown 기대에 대한 확정 답을 포함해,
  틀린 확정 답에는 별도 threshold를 둡니다. 이름만 바꾼 동일 입력은 독립 sample이 아닙니다.
- **검증:** 모든 외부 verifier는 실제 Boolean을 반환합니다. 만료, 미승인, 재사용, 불일치,
  비독립 receipt는 거부하고, provider 실패는 명시적으로 남깁니다.
- **권한:** 운영 증거가 완전해도 `execution_authority=false`입니다. 승인한 사람과 executor는 서로
  다른 identity로 유지합니다.

알려진 case는 회귀 증거로 남기며, 실행 가능한 진실이나 구현 전에 작성해야 하는 quota가 아닙니다.
새 서비스 의미는 verifier가 사용하기 전에 source 검토와 독립 관측이 필요합니다. 유한한 model,
proof search, benchmark 점수, 모델 합의는 완전성, zero-day 발견, live 악용 가능성을 입증하지
않습니다.

## 온톨로지와 증거 계약

이 설계는 독립적으로 식별한 관측 facet에 `Resource` 객체를, API에서 backend로의 전달에 선언된
`routes_to` LinkType을 재사용합니다. Portal 게시와 제품 구성원 관계는 소유권도 network forwarding도
아니므로, 방향이 있는 LinkType `portal_exposes_api_product`와 `api_product_includes_api` 두 개를
추가할 계획입니다. 둘 다 다대다입니다. P0 case가 필요성을 보여 주지 않으면 ObjectType은 추가하지
않습니다.

- **추론한 edge 금지:** 역방향 link를 추론하지 않으며, 누락된 관계를 이름 일치, URL 일치, 미리 조립한
  경로로 대체하지 않습니다. 진단은 provider topology를 다시 쓰지 않습니다.
- **검증한 link:** 허용하는 각 edge에는 현재 inventory generation에 묶인, 독립적으로 검증한 관측
  metadata가 필요합니다. Source 관측은 스스로를 검증하지 않습니다.
- **명시적 gap:** 누락되거나 stale인 annotation은 gap으로 남습니다. Desired나 execution lane의
  role은 관측한 role이 아닙니다.
- **사실 metadata:** 사실에는 lane, authority, source revision, effective 및 recorded time, cutoff,
  freshness 상한, completeness, synthetic 여부, conflict, evidence reference가 있습니다. 강제 변환한
  boolean과 호환되지 않는 lane authority는 거부합니다. Provider가 보고한 UI 설정은 관측 사실이며,
  승인된 desired policy가 아닙니다.

### 런타임 연결

진단은 ontology instance store가 발급한 object set을 읽는, 읽기 전용의 source 파생 function으로
계획합니다. Planning model은 호출하지 않습니다. Heimdall과 Bragi는 관측과 표시를 위해 호출할 수
있으며, 둘 다 실행 권한을 받지 않습니다. 이름 있는 principal은 graph를 읽기 전에 principal scope
digest와 authentication reference가 필요합니다. 대체되었거나 발급되지 않은 데이터는 거부하고,
stale receipt, 부분 또는 가려진 scope, 사용할 수 없는 관계는 보류합니다. 수집만으로는 store에 쓰지
않고 link 검증을 만들어 내지 않습니다.

## 제한된 추론

계획한 메커니즘 카탈로그는 명시적인 node kind와 검토한 fact key에 대한 Boolean predicate를
담습니다. Script, 임의 property 접근, tool call, 실행 표현식은 없습니다.

| 메커니즘 | 전제 | 반증 범위 |
|----------|------|-----------|
| `INV-INTENT` | 가입 UI가 비활성이고 가입 API가 활성임을 독립적으로 관측 | 등록 동작에만 적용합니다. 제품 승인은 이를 반증하지 않습니다. |
| `INV-CRED` | 구성된 public access, Basic provider, 자동 승인을 사용하는 게시된 구독 필수 제품 | 해당 product/API/backend 경로입니다. Caller 인증은 `caller_auth_required`로 관측해야 합니다. |
| `INV-ORIGIN` | 공개 진입점, 상태 변경 동작, 명시적으로 관측한 tenant binding 누락 | 해당 origin binding 위반에만 적용합니다. |
| `INV-MGMT` | 약한 인증을 명시적으로 관측한 공개 management 또는 SCM 진입점 | 해당 management 인증 경계에만 적용합니다. |
| `INV-DEFAULT` | 공개 portal과 허용적인 기본 제공 product 구성 | 해당 product 구성에만 적용합니다. |

`holds`가 되려면 모든 전제가 true이고 모든 반증이 false여야 합니다. 누락된 증거는 `unknown`입니다.
관측한 false 전제나 true 반증은 해당 메커니즘과 경로를 `refuted`로 만듭니다. 탐색은 방문 경로 상태
128개와 깊이 8로 제한합니다. 순환, 깊이 제한, 모델링하지 않은 엔드포인트, 소진한 budget은 조용히
자르지 않고 보고합니다. 각 결론은 경로 edge와 전제 및 반증 사실을 인용합니다.

### 영향은 확실성과 분리

| 지원되는 결과 | 잠재 영향 |
|---------------|-----------|
| 민감하거나 알 수 없는 backend data class를 가진 credential 경로 | `critical-potential` |
| 독립적으로 public-only로 분류한 데이터를 가진 credential 경로 | `medium-potential` |
| 약하게 인증하는 공개 management plane | `high-potential` |
| 그 밖의 지원되는 불변식 위반 | `medium-potential` |
| 반증된 메커니즘 또는 경로 | `not-demonstrated`, 전체 안전의 증거가 아님 |
| 해결되지 않은 증거 | `unknown` |

알 수 없는 data class는 잠재 영향을 높일 수 있지만 증거 등급은 높이지 않습니다.
`configuration-inferred`는 악용이나 독립적으로 확인한 취약점을 뜻하지 않습니다.

## Azure 수집

계획한 엔드포인트 추출은 API Management, Web App, Storage account, Cosmos DB, AKS, Cognitive
Services를 대상으로 검토한 필드만 읽습니다. 지원하지 않는 type과 잘못된 address는 coverage gap으로
남습니다. Address는 listener가 인터넷에서 도달 가능하다는 증거가 아닙니다.

계획한 API Management 수집기는 한 subscription에서 composition이 제공한 정확한 리소스만 읽습니다.
ETag 재확인 fence를 둔 service property, 가입 UI 설정, identity provider, product, API definition,
범위가 제한된 product-API membership이 대상입니다.

- **읽기 전용:** 모든 요청은 byte, page, time 상한이 있는 1회 시도 GET입니다. Pagination은 management
  host나 요청한 collection을 바꿀 수 없습니다.
- **Secret 없음:** Subscription key, named value secret, `listSecrets` operation을 요청하지 않습니다.
  정규화한 사실만 보존합니다. Backend address는 불투명 identity가 되며 접속하지 않습니다.
- **엄격한 identity:** 하위 id, name, type, ancestry는 요청한 collection과 일치해야 합니다. 중복과
  변경된 pagination version은 명시적으로 실패합니다.
- **Generation:** Source generation은 scope, node, relationship, gap을 포함하므로 membership이나
  backend가 바뀌면 무효가 됩니다. Audience가 잘못되었거나 만료된 token은 읽기 전에 거부합니다.

수집이 생겨도 남는 한계는 다음과 같습니다.

- Gateway public-network flag는 portal, SCM, management plane이 비공개임을 입증하지 않습니다.
- Basic provider는 가입이 성공했음을 증명하지 않습니다. 가입 API 동작은 unknown으로 남습니다.
- Main resource의 ETag fence는 모든 하위 collection의 원자적 snapshot을 증명하지 않습니다.
- SKU label만으로는 안전성도 취약 가능성도 확정할 수 없습니다.

## 승인된 리스너 관측

계획한 probe는 기본적으로 비활성입니다. 정확한 snapshot digest와 endpoint identity에 묶인, 귀속된
미만료 grant만 받고, probe instance당 서로 다른 시도를 최대 16회 허용하며, 중복을 막기 위해 dispatch
전에 시도를 예약합니다. Root path에 대한 HTTPS HEAD 요청만 보냅니다.

- 승인한 hostname만 resolve하고, non-global, 혼합, 과도, 변경되는 DNS 응답은 거부합니다.
- Host와 TLS server name 검증을 유지하면서 선택한 address에 연결합니다.
- 환경 proxy, credential, cookie, redirect, body 보존을 비활성화합니다.
- Resolution 시간, request 시간, response header를 제한합니다.
- Dispatch 전에 의도를, 이후에 거부나 취소를 포함한 최종 결과를 감사합니다.

응답은 listener가 답했다는 사실만 증명합니다. 경로를 격상하거나 통제를 우회할 수 있음을 증명하지
못합니다. 알 수 없는 server 동작을 무해하다고 가정할 수 없으므로, 상태를 변경하는 probe 요청과
확인된 finding으로의 자동 격상은 설계에서 제외합니다.

## T1 및 T2 후보

T1은 알려진 subject 및 fact key의 구조 중첩을 검토한 메커니즘과 비교해 순위를 매깁니다. Provider
name과 어휘 유사도는 무시하며, 제안은 finding이 아닙니다.

T2는 기본적으로 비활성이며 T0가 해결하지 못한 경우에만 실행합니다. 서로 다른 모델 family 두 개와
검토한 prompt가 필요합니다. 호출은 순차적이고 deadline이 있으며 자동으로 재시도하지 않습니다. Node
kind와 plane, Boolean 사실, hash한 node identity, 불투명 인용만 보내고 resource id와 hostname은
보내지 않습니다. 크기를 넘거나 잘린 답, tool 시도, 지원하지 않는 인용, snapshot drift, 모델 불일치는
거부하며, 규칙 기반 interpreter가 동결한 증거에 대해 predicate를 확인합니다.

허용된 결과는 비활성 후보이며, 실제 적용으로 전환된 규칙이나 확인된 결함이 아닙니다. 검토와 권위 있는 실제 적용 전환
registry는 별도로 남습니다.

## 통합과 담당 체계

Huginn이 수집, Heimdall이 관측, Forseti가 검토, Norns가 학습, Mimir가 규칙 관리, Saga가 감사를 맡을
예정입니다. 구성 요소는 권한이 없는 기계적 helper입니다. 새 agent, agent 간 직접 호출, 대체 권한
channel은 없습니다. Finding과 coverage gap은 report signal로 운영자에게 전달할 예정입니다. Live 검증,
live model 사용, 상태를 변경하는 테스트는 별도 승인과 해당 safeguard가 필요합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 전달 상태와 남은 작업 | [구현 원장](../../roadmap-implementation/operations/exposure-reasoning.md) |
| 공격 속도와 로그인 공격 방어 | [AI 자동화 공격형 노출 방어](ai-offensive-exposure-defense-ko.md) |
| Canonical object와 state lane | [Operating Ontology](../architecture/operating-ontology-ko.md) |
| 선언 경계 | [Operating Ontology Metamodel](../architecture/operating-ontology-metamodel-ko.md) |
| 지원과 반증 | [Operational Hypothesis Loop](../rules-and-detection/operational-hypothesis-loop-ko.md) |
| Report projection | [Reporting subsystem](../interfaces/reporting-subsystem-ko.md) |
