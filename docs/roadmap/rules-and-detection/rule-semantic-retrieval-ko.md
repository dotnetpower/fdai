---
translation_of: rule-semantic-retrieval.md
translation_source_sha: e3f934514103e5b55b302f474535801be6f87090
translation_revised: 2026-11-30
---
# Rule 의미 검색

이 문서는 FDAI가 검색, 생성 메타데이터 또는 벡터에 권한을 부여하지 않으면서 자연어 정책
질문을 제한된 Rule 후보로 변환하는 방법을 정의합니다. 활성 및 발견 코퍼스, 의미 표면
수명 주기, 인덱스 세대, 검색 증적, 평가 게이트 및 실패한 질의 피드백 루프를 다룹니다.

> **권한 경계:** Git catalog-as-code는 활성 Rule, Policy 및 실제 적용으로 전환된 의미 표면의 권한 있는
> 원본입니다. PostgreSQL 검색 행과 임베딩은 다시 만들 수 있는 읽기 변환 결과입니다.
> 검색 결과는 정책, 승인 또는 실행 권한을 부여하지 않습니다.
>
> **안전 경계:** Rule 발견과 정책 평가는 별개의 작업입니다. OPA는 기존 T0 경로를 통해
> 스키마에 맞고 현재 상태인 근거를 사용하는 정확한 활성 Rule만 평가합니다.
>
> **구현 근거:** [아래 원장](../../roadmap-implementation/rules-and-detection/rule-semantic-retrieval.md#implementation-status)은 제공되는 매니페스트, 평가 전용 자료를 사용한 검증,
> 엄격한 실제 적용 전환 표면 로딩, 코퍼스별로 격리된 인덱스, 증적 기반 Operator 변환 결과와
> 책임 담당이 정해진 빌드, 검증, 활성화 파이프라인을 기록합니다.
> Core는 의미 인덱스가 제공되고 카탈로그, 스키마, 온톨로지, 임베딩 식별자가 일치할 때만
> `catalog.search_rules`를 등록합니다. 상태가 없거나 오래되었거나 접근할 수 없으면 함수는
> 등록되지 않고 선택적 준비 상태 저하로 남으며, 정책이나 실행 권한을 부여하지 않습니다.
> 통제된 실제 운영 연결과 Reader 범위 변환 결과의 근거는 미완료로 유지합니다.
>
> Rego 매니페스트는 이제 소스 다이제스트와 함께 정확한 deny 판정 경로와 위치 정보를 제외한
> 정규화된 OPA AST 다이제스트를 포함합니다. T0 평가기는 같은 식별자를 사용하고 allow 및 deny
> 결과에 입력과 결과가 연결된 평가 증적을 생성합니다. 검색은 해당 평가 증적 없이는 여전히
> 판정을 주장할 수 없습니다.

## 검색 실행 경계

두 어댑터는 같은 이중 언어 어휘 점수 계산, 설정 가능한 유한 가중치와 최소 점수, 안정적인 식별자
동점 순서를 사용합니다. 인가된 정확한 식별자 조회에는 임베딩 호출이 필요하지 않습니다.
PostgreSQL은 후보를 반환하기 전에 활성 세대 식별자를 계속 검증합니다. 크기가 제한된 문서 캐시는
매번 순서가 있는 MVCC 행 버전과 트랜잭션 epoch를 확인합니다. 행이 바뀌면 이전 검증을 재사용하지
않고, 현재 트랜잭션에서 변경된 행은 캐시하지 않습니다. 로컬 어댑터 평가 36개 사례는 영어와 한국어
양성 질의 24개, 일치 없음 질의 8개, 임베딩을 사용할 수 없는 정확한 식별자 질의 4개를 포함합니다.
이는 검색 동작의 검증이며 실제 임베딩의 관련성, 언어 모델의 정확도, 실제 적용 전환 자격을 입증하지 않습니다.
기존 실제 적용 전환 고정본의 7개 사례는 별도의 작은 근거 집합으로 유지합니다.

평가기 자체가 빠진 필수 집단마다 이름이 포함된 실패 코드를 기록하고 `HOLD`를 발행합니다. 영어 사례 일부의 통과가 필수 한국어 근거를 대신할 수 없습니다. 기존 정책과 증적의 신원은 바뀌지 않으며, 이 검사는 충분한 표본 수나 실제 임베딩 품질을 입증하지 않습니다.

평가 정책 `1.1.0`은 2부터 10,000 사이의 `min_samples_per_metric`을 명시하도록 요구합니다. 평가기와 독립 검토기는 측정한 재현율, 역순위 및 일치 없음 지표 각각에 이 최소 표본 수를 적용합니다. 양성 사례가 많더라도 음성 사례 하나의 부족을 메울 수 없습니다. 기존 `1.0.0`의 정확한 다이제스트와 증적은 유지하지만 새 필드를 넣거나 새 정책 다이제스트의 적격성을 대신할 수 없습니다. 운영 정책을 자동으로 올리거나 과거 실제 적용 전환 산출물을 다시 쓰지 않으며, 설정한 최소 표본 수에도 독립 검토된 평가 데이터와 실제 임베딩 근거가 필요합니다.
## 설계 개요

FDAI는 Rule 순위를 정하기 전에 의미를 해석합니다. 정확한 카탈로그 ID와 검토된 온톨로지
링크로 후보 집합을 제한하고, lexical 및 vector 검색으로 다양한 자연어 표현을 수용합니다.

![설계 개요. 주요 단계는 Operator question, Interpretation candidate, Ontology concepts, Bounded graph expansion, Hybrid Rule retrieval, Catalog and generation verification, Operation class, Read-only answer, Existing T0 and OPA path, Governed ActionType proposal, Clarification or hold입니다.](../../diagrams/generated/fdai-roadmap-rules-and-detection-rule-semantic-retrieval-01.ko.svg)

이 흐름은 다음 세 가지 구분을 유지합니다.

- **의미와 순위:** 온톨로지 ID와 링크는 유효한 개념을 정의하고, 검색은 제한된 의미 안에서
  후보의 순위를 정합니다.
- **검색과 평가:** Rule을 찾는 것은 Rule을 평가하는 작업이 아닙니다. 정책 평가에는 정확한
  활성 Rule ID와 권한 있는 리소스 근거가 필요합니다.
- **후보와 권한:** lexical, 임베딩 및 모델 출력은 후보로 유지됩니다. 검토와 정확한
  카탈로그 근거가 의미 표면의 활성화 가능 여부를 결정합니다.

## 코퍼스 경계

인덱스는 운영 Rule과 수집된 발견 자료를 분리합니다.

| 코퍼스 | 내용 | 허용된 사용 | 허용되지 않는 사용 |
|--------|------|-------------|---------------------|
| `active` | Git의 검토된 Rule과 실제 적용으로 전환된 의미 표면 | Operator 검색, 설명, 정확한 T0 평가 라우팅 | 검색 점수를 정책 판정으로 취급 |
| `discovery` | 아직 실제 적용으로 전환되지 않은 수집, 정규화 또는 생성 후보 | 카탈로그 큐레이션, 갭 분석, shadow 검색 평가 | OPA 평가, 발견 사항, 액션 제안 또는 실행 |

질의는 기본적으로 `active`를 사용합니다. 후보 자료를 확인하려면 운영자가 발견 범위를
명시적으로 선택해야 합니다. 각 결과는 코퍼스를 포함하므로 표현에서 이 경계를 숨길
수 없습니다.

## 의미 아티팩트

다섯 개의 변경 불가능한 계약이 수명 주기를 전달합니다.

### RuleSemanticManifest

규칙 기반 매니페스트는 원본 아티팩트가 증명하는 내용을 기록합니다.

- 정확한 Rule ID와 버전
- 정책 및 콘텐츠 다이제스트
- 파서 및 파서 버전
- 원본 종류 및 재배포 등급
- 리소스, 신호, 속성, 정책 및 ActionType 참조
- 온톨로지 release 다이제스트
- 원본 파서가 증명할 수 있는 경우의 정규화된 조건식

누락된 의미는 알 수 없음으로 유지됩니다. 파서는 조건식, 개념 또는 관계를
추측하지 않습니다.

온톨로지 release 다이제스트는 release 파생 고정값 생성기도 측정하는 거버넌스 카탈로그
release입니다. 런타임의 운영 release는 이 카탈로그에 소스에서 파생된 역량 FunctionType을
더하며 런타임 계획을 식별할 뿐, Rule 의미 매니페스트, 실제 적용으로 전환된 표면, 검증 영수증 또는 그 검색
세대는 식별하지 않습니다. 시작할 때 같은 카탈로그 루트에서 거버넌스 release를 불러오고, 운영
release가 여기에 function 선언만 더한 것과 같을 때만 받아들입니다. 그렇지 않으면 Rule 생성은
연결되지 않은 상태로 남습니다.

### RuleSemanticSurface

의미 표면은 운영자가 한 매니페스트의 의미를 표현할 수 있는 방식을 제안합니다. 검토된
의도 ID, 온톨로지 개념 참조, 지역화된 별칭, 학습 paraphrase 및 hard 부정을 포함할
수 있습니다. 심각도, risk, applicability, 적용 또는 액션 권한은 설정할 수
없습니다.

각 표면은 매니페스트 다이제스트, 로케일, generator 및 프롬프트 증적, 근거 참조, 상태,
검증 증적과 내용 다이제스트를 기록합니다. 상태는 `candidate`, `validated`,
`promoted`, `retired`, `rejected`입니다. 새 표면은 `candidate`로 시작합니다.

검증 증적은 표면의 후보 형식 의미 대상을 연결합니다. 수명 주기 상태와 증적 참조는 각각
`candidate`와 없음으로 정규화됩니다. 따라서 실제 적용 전환은 평가된 내용을 변경하거나 다이제스트
순환을 만들 수 없습니다. 실제 적용으로 전환된 Git 아티팩트는 `state: promoted`와 정확한 검증 증적 참조를
포함하는 자체 다이제스트를 가집니다.

Git 카탈로그는 전체 검증 증적을 내용 다이제스트에서 파생된 경로에 저장합니다. Strict
loader는 해당 다이제스트를 다시 계산하고 모든 실제 적용으로 전환된 표면 참조를 확인하며, 같은 후보 형식
대상과 현재 평가 정책에 대한 통과한 검증 전용 결정을 검증합니다. 증적이 없거나, malformed,
변조되었거나, 보류되었거나, 권한을 포함하거나, 대상이 일치하지 않거나, 정책이 오래된 경우
표면 로딩을 차단합니다. 현재 세대 및 카탈로그 식별자는 정확한 실제 적용 검토와 세대 발행 검사로
유지하므로 과거 근거 로딩이 표면과 세대 사이의 순환을 만들지 않습니다.

검색 문서 식별자는 표면 수명 주기 아티팩트 다이제스트가 아니라 순서가 있는 후보 형식 의미
대상 다이제스트 집합을 사용합니다. 따라서 후보와 증적에 연결된 실제 적용 전환 형식은 동일한 정확한
검색 문서와 세대를 생성합니다. 실제 적용 전환은 증적이 평가한 세대를 무효화하지 않고 검토 메타데이터만
변경합니다.

### CatalogSearchGeneration

하나의 세대는 완전한 검색 가능 코퍼스를 고정합니다.

- 코퍼스 및 카탈로그 개정 번호
- 의미 스키마 및 거버넌스 카탈로그 온톨로지 release 다이제스트
- 임베딩 space ID, 모델 버전 및 dimension
- 정확한 행 개수, 계층형 정규 다이제스트 루트 및 최대 256개 행의 순서가 있는 청크
- 최대 256개 행의 호환 세대에만 쓰는 순서가 있는 인라인 문서 다이제스트
- 빌드 및 검증 증적
- 수명 주기 상태 및 activation 시간

코퍼스마다 하나의 세대만 활성화됩니다. 워커는 비활성 세대를 만들고 검증한
다음 활성 포인터를 원자적으로 변경합니다. 빌드가 실패하면 이전 세대는 변경되지
않습니다.
PostgreSQL activation은 말뭉치마다 하나의 transaction-scoped 잠금도 유지합니다. 각
발행기는 준비 전에 예상 이전 활성 세대 ID와 다이제스트를 캡처합니다. 활성화는 같은
transaction에서 포인터를 retire하거나 activate하기 전에 해당 식별자, 대상 다이제스트와
수명 주기 상태, 재실행 식별자 및 timestamp 시간 순서를 확인합니다. 오래되거나 일부만
제공된 예상 식별자는 활성 세대를 변경하지 않습니다.

Rollback은 보존된 이전 세대만 다시 활성화합니다. 호출자는 예상 활성 및 대상
세대 개정 번호와 다이제스트, 대상 검증 증적을 고정합니다. 두 세대는 같은
말뭉치에 속해야 합니다. 온톨로지 호환성 증적은 대상을 previous release로, 현재
활성 세대를 후보 release로 고정하며 정본 호환성 게이트를 통과한 exact
신원 또는 가산 N/N-1 전이를 허용합니다. 저장소는 같은 말뭉치 잠금 안에서 이 값을
확인하고 현재 세대 retire와 대상 reactivation을 하나의 atomic 전이로
수행합니다. 같은 롤백 시간을 가진 exact 재시도는 추가 상태 변경 없이 동일한
내용 기반 주소를 가진 증적을 반환합니다. Stale 개정 번호 또는 호환성 mismatch가 있으면
활성 세대는 변경되지 않습니다.

### CatalogRetrievalReceipt

각 검색은 조회 다이제스트, 연산 등급, 말뭉치, 카탈로그 및 세대 다이제스트, 제한된 필터,
결과 Rule 참조, 순위 컴포넌트, 잘림 및 degraded 상태를 기록합니다. 순위 점수는
근거 구성 요소이며 확률 또는 신뢰도 값이 아닙니다.

### SurfaceValidationReceipt

검증 증적은 후보 형식 표면 대상, 정확한 검색 세대와 카탈로그, 고정 데이터셋, 평가기,
메트릭 구성, 집단 결과, 실패 및 결정을 고정합니다. 검토 replay는 평가한 검색 ID 중 하나라도
예상 세대와 다르면 보류합니다. 검증은 후보를 검토 대상으로 승인하거나 보류할 수 있습니다.
자체적으로 표면을 실제 적용으로 전환할 수는 없습니다.

통과한 증적은 내용 기반 주소를 가진 JSON 아티팩트로 저장됩니다. 실제 적용으로 전환된 표면이 검색 변환
결과에 들어가기 전에 파일명, 스키마에 맞는 본문, 정규 내용 다이제스트, 대상 식별자, 정책
식별자, 결정, 실패 및 검증 전용 권한을 독립적으로 replay합니다.

## 빌드 및 의미 확장 수명 주기

빌드 파이프라인은 등록된 파서를 통해 각 원본을 처리합니다. 작성된 Rego는 OPA AST 파싱을
사용합니다. Azure Policy, kube-bench 및 기타 수집 형식은 하나의 공통 매니페스트 계약에 들어가기
전에 원본별 파서를 사용합니다.

```text
source revision
  -> verify provenance and redistribution
  -> parse deterministic semantics
  -> build RuleSemanticManifest
  -> propose RuleSemanticSurface
  -> validate held-out retrieval cohorts
  -> reviewed Git promotion
  -> build inactive index generation
  -> independent generation validation
  -> atomic activation
```

모델 의미 확장은 요청 및 API 시작 경로 밖에서 실행됩니다. 원본 텍스트는 신뢰하지 않는
데이터이며 모델 instruction으로 취급하지 않습니다. 알 수 없는 개념 ID는 온톨로지를 자동으로
확장하지 않고 inert 온톨로지 제안을 생성합니다.

### 소스 전용 release 갱신

검토된 온톨로지 변경으로 소스의 고정 참조가 맞지 않으면
[release 참조 생성기](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/catalog/refresh-release-derived-pins.py)를 사용합니다.
기본 동작은 검사이며, `--write`는 실제 메모리 내 어휘 검색과 정본 `evaluate_semantic_surface`로
기존 평가 전용 사례 7개를 다시 평가하고 현재 정책에서 `ELIGIBLE_FOR_REVIEW`를 받은 뒤에만
허용됩니다. 지표를 복사하지 않고 다시 계산합니다. 기존 profile 선언 집합을 정확한 active
release 참조에 다시 결속하되 고정 데이터셋, 학습 질의, 구성된 임계값, 직접 작성한 표면의
`promoted` 상태와 내용 기반 주소를 가진 이전 증적은 보존합니다.
쓰기 전에는 소스/정책 지문과 대상 파일의 원래 바이트가 여전히 일치해야 합니다. 끊어진 링크를
포함한 심볼릭 링크 대상과 변경 불가능한 증적의 덮어쓰기는 차단합니다. 활성화는 임시 평가
인덱스에만 한정하며, 배포 인덱스나 실제 적용 등록부는 변경하지 않습니다. 알림 ActionType 추가도 같은 재평가 기반 소스 갱신 경계를 사용합니다.

### 독립 세대 검증

빌더와 검증기는 메모리 내 `SemanticGenerationBuild`를 공유하지 않습니다. Mimir 소유의
기계적 빌더가 비활성 세대를 준비한 뒤 범위가 제한된 `RuleGenerationBuildResultEvent`만
발행합니다. Heimdall은 메타데이터와 정규 순서의 행을 포함하는 읽기 전용
`CatalogGenerationValidationSnapshot`을 통해 정확한 세대를 로드합니다. In-memory 및
PostgreSQL 어댑터는 스냅샷을 반환하기 전에 행 개수, 내용 해시, 순서 및 계층형 매니페스트를
다시 검증합니다.

Heimdall은 스냅샷에서 세대 식별자를 다시 계산하고 검증 전용 근거를 발행합니다. Heimdall은
증적을 연결하거나 포인터를 활성화하고, 표면을 실제 적용으로 전환하거나, 실행 권한을 부여할 수 없습니다.
Mimir는 이벤트 버스를 통해 독립적으로 생성된 근거를 받은 뒤에만 정확한 증적을 연결하고
활성화 명령을 발행할 수 있습니다.

### 라이선스 경계

`reference-only` 원본 텍스트, 파생 발췌문, 생성 paraphrase 및 임베딩은 재배포 대상이 될 수
없습니다. 해당 원본은 독립적으로 작성된 정규화 logic과 제한된 출처 이력 참조만 제공할 수
있습니다. 허용된 입력 계보를 증명할 수 없으면 의미 확장 게이트가 표면을 차단합니다.

## 질의 수명 주기

Rule 검색에는 서로 다른 계약을 사용하는 두 개의 읽기 표면이 있습니다.

### 카탈로그 참조 검색

`/rules` 참조 경로는 텍스트와 규칙 기반 필터를 받습니다. Exact, lexical, neighbor 및 의미
순위 근거를 반환할 수 있지만 모든 결과는 읽기 전용 후보로 유지됩니다. 의미 세대가
누락되거나 오래되었거나 사용할 수 없으면 경로는 현재 카탈로그의 lexical 검색을 사용하고
degraded 의미 상태를 보고합니다.

### 대화형 개념 검색

자연어 연산 계획 수립은 Rule 선언 자체가 아니라 `catalog.search_rules`와 같은
읽기 전용 온톨로지 함수를 대상으로 합니다. 함수는 타입이 지정된 의도, 개념, 리소스,
속성, category 및 말뭉치 필터를 받습니다. 검증된 의미 계획도
`execution_authority: false`를 유지합니다.

질의 경로는 다음 순서를 사용합니다.

1. 정확한 Rule ID와 검토된 lexical 용어를 확인합니다.
2. 의도와 온톨로지 개념 후보를 제안합니다.
3. 노드 및 깊이 제한 안에서 허용 목록의 타입이 지정된 링크만 확장합니다.
4. 결과 후보 집합 안에서 hybrid 순위를 실행합니다.
5. 활성 카탈로그, 세대 및 현재 온톨로지 release ID를 검증합니다.
6. 후보를 반환하거나, 명확화를 요청하거나, 근거가 부족하면 보류합니다.

평가 요청은 정확한 활성 Rule과 현재 리소스 근거를 사용해 기존 T0 경로로 다시 들어갑니다.
액션 요청은 ActionType에 연결된 제안이 되어 일반 judgment, 승인, 실행,
복구 및 감사 파이프라인을 따릅니다.

## 검색 평가

평가 데이터셋은 표면 빌드에 사용한 자료와 측정에 사용하는 held-out 질문을 분리합니다.
인덱스에 포함된 training 문구를 평가 집합에 복사하면 의미 일반화가 아니라 저장 기능만
검사하게 됩니다.

필수 집단은 다음과 같습니다.

- 정확한 Rule ID 및 정본 용어
- 독립적으로 작성된 영어 및 한국어 paraphrase
- 가까운 형제 Rule 및 모순된 hard 부정
- 명시적인 no-match 및 모호한 질문
- 오래된 카탈로그 및 오래된 세대 사례
- prompt-injection, control-character, confusable 및 oversized 입력
- 활성 및 발견 말뭉치 격리

메트릭에는 제한된 순위의 재현율, mean reciprocal 순위, 정규화된 discounted cumulative gain,
no-match 정밀도, 명확화 유틸리티, 집단 커버리지 및 지연 시간이 포함됩니다. 실제 적용 전환
임계값은 측정된 기준선 이후 선택하는 구성입니다. 전체 성공값으로 실패한 리소스,
언어, 심각도 또는 출처 집단을 숨길 수 없습니다.

정책 동작은 별도의 OPA 고정본을 사용합니다. 수집 벤치마크는 Rule 조건식의 정확성을
주장하지 않으며, OPA 고정본은 자연어 검색의 일반화를 주장하지 않습니다.

## 실패한 질의 피드백

운영 실패는 먼저 정해진 규칙대로 원인을 분류합니다. 지원되는 계층에는 stale 세대,
누락된 개념, 대응 공백, 순위 오류, 모호함, inactive Rule, 프로바이더 근거 및
표현이 포함됩니다. 재현된 검색 소유 실패만 의미 표면 후보를 만들 수 있습니다.

피드백에는 다음 제어가 적용됩니다.

- 원본 운영자 텍스트는 배포 로컬에 유지하고 민감정보 제거, 접근 범위 및 보존 한도를 적용합니다.
- 생성된 질문과 사용자 질문은 서로 다른 출처 메타데이터를 유지합니다.
- 후보 생성 전에 중복, 비율, principal 및 poisoning 컨트롤을 실행합니다.
- 사용자 수정은 근거이며 oracle이 아닙니다.
- 실제 적용 검토 전에 정확한 대상 Rule과 독립된 검증이 필요합니다.
- 후보는 challenger로 실행되며 보이는 순위를 변경할 수 없습니다.
- 회귀는 활성 세대를 변경하지 않고 challenger를 자동으로 철회합니다.

Online 요청은 활성 표면 또는 vector 행을 변경하지 않습니다.

## 에이전트 소유권

고정 pantheon은 indexer 에이전트를 추가하지 않고 기능을 소유합니다.

| 단계 | 책임 에이전트 | 계약 |
|------|---------------|------|
| 외부 카탈로그 개정 번호 수신 | Huginn | 원본 이벤트를 정규화하고 publish하며 카탈로그는 쓰지 않음 |
| 실패한 질의 후보 발견 | Norns | inert하고 중복 제거된 후보만 생성 |
| Rule, Policy 및 promoted 표면 수명 주기 | Mimir | 카탈로그 ID를 검증하고 통제된 결과를 publish |
| 수집 및 세대 관측 | Heimdall | 실제 적용 전환 권한 없이 독립된 evaluation 근거 생성 |
| 상관 감사 | Saga | 후보, 검증, activation, 성능 저하 및 retirement 근거 추가 |
| 자연어 표현 | Bragi | 번역, 후보 표시 및 명확화 요청만 수행하며 판단하거나 실행하지 않음 |

빌드 워커는 Mimir가 소유하는 기계적 기능입니다. 권한이 있는 전이는 타입이 지정된 이벤트를
통해 이동합니다. Operator API는 활성 변환 결과를 읽으며 표면을 실제 적용으로 전환하거나 세대를
활성화하지 않습니다.

## 실패 및 기능 저하

| 실패 | 안전한 동작 |
|------|-------------|
| 의미 인덱스 또는 embedder를 사용할 수 없음 | 현재 Git 기반 카탈로그를 lexical 검색하고 의미 unavailability를 보고 |
| 활성 세대 다이제스트가 카탈로그와 다름 | 의미 결과를 제외하고 stale 세대를 보고 |
| Inactive 세대 빌드 또는 검증 실패 | 이전 활성 세대를 유지하고 실패를 감사 |
| 활성 세대가 없음 | Exact 및 lexical 검색을 계속 제공 |
| 후보 모호함이 남음 | 평가 없이 명확화를 요청하거나 제한된 후보 목록을 반환 |
| Evaluation 근거가 누락되었거나 오래됨 | OPA를 실행하거나 발견 사항을 만들지 않고 보류 |
| Feedback 귀속을 결정할 수 없음 | 근거만 유지하고 의미 후보는 생성하지 않음 |

Operator-facing 성능 저하는 `generation-unavailable`, `generation-stale` 및
`provider-unavailable` 같은 고정된 머신 사유를 사용합니다. 프로바이더 메시지와 Python exception
이름은 API 경계를 통과하지 않습니다. 실패 전에 활성 세대가 관측되었으면 degraded
응답은 세대, 카탈로그, 의미 스키마, 온톨로지 release 및 말뭉치 신원을 유지합니다.
카탈로그 참조 `GET /rules`는 lexical 결과로 degrade합니다. 타입이 지정된
`POST /rules/search`는 개정 번호가 있는 Operator 변환 결과를 읽고 해당 변환 결과가 없으면
unavailable 응답을 반환합니다. 이 경로는 Core 함수 레지스트리 또는 의미 프로바이더를
직접 호출하지 않습니다.

## 제공 순서

| 배치 | 결과물 | 완료 조건 |
|------|--------|-----------|
| S0 | 설계 및 competency 질문 | 말뭉치, 권한, 저장소, 에이전트 및 실패 계약을 영어와 한국어로 검토 가능 |
| S1 | 변경 불가능한 계약 및 말뭉치 격리 | 잘못된 참조, 다이제스트, 상태, 출처 및 cross-corpus 연산이 안전하게 차단됨 |
| S2 | 규칙 기반 매니페스트 및 licensing 게이트 | Rego와 표현식 고정본이 재생 가능한 매니페스트를 생성하고 reference-only 위반은 차단됨 |
| S3 | 표면 후보 및 held-out 평가기 | Training과 evaluation 데이터가 겹칠 수 없고 모든 필수 집단이 증적을 생성 |
| S4 | 원자적 persistent 세대 | Search는 이전 또는 새로운 완전한 세대만 관측하고 롤백은 replay-stable 증적을 반환하며 어떤 전이도 혼합 말뭉치를 노출하지 않음 |
| S5 | Concept-first 타입이 지정된 조회 | Exact, lexical, 그래프 및 의미 단계가 후보 전용 권한과 명확화를 유지 |
| S6 | Challenger feedback | 재현된 수집 실패가 영속 inert 후보만 만들고 online active-index 변경이 없음 |
| S7 | 운영 변환 결과 및 observability | Operator API 시작이 임베딩을 만들지 않고 상태가 카탈로그 및 세대 ID를 공개 |

## 관련 문서

| 학습 내용 | 문서 |
|-----------|------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/rules-and-detection/rule-semantic-retrieval.md) |
| Rule 원본, 파싱 및 licensing | [Rule 카탈로그 수집](rule-catalog-collection-ko.md) |
| Rule 수명 주기 및 human 컨트롤 | [Rule 거버넌스](rule-governance-ko.md) |
| 타입이 지정된 온톨로지 및 time-consistent 맥락 | [FDAI Operating 온톨로지](../architecture/operating-ontology-ko.md) |
| 근거를 포함하는 의미 계획 | [FDAI 온톨로지 안전성 Infrastructure](../architecture/operating-ontology-platform-ko.md) |
| 전체 온톨로지 운영자 질문 커버리지 | [계층형 대화 계획](../interfaces/hierarchical-conversation-planning-ko.md) |
| 규칙 기반 및 모델 tiering | [LLM Strategy](../architecture/llm-strategy-ko.md) |
| Console 권한 경계 | [FDAI Console Conversations](../interfaces/operator-console-ko.md) |
