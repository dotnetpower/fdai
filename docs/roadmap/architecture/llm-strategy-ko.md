---
title: LLM 전략(LLM Strategy)
translation_of: llm-strategy.md
translation_source_sha: 739a23113f8c204251a96fea87fb95be3811cc6b
translation_revised: 2026-11-30
---
# LLM 전략(LLM Strategy)

이 문서는 FDAI가 언제 언어 모델을 쓰는지, 모델이 무엇을 정할 수 있는지, 비용을 어떻게 제한하는지 다룹니다.

> **현재 상태(2026-12-27 확인):** Rust 버전은 이 설계보다 모델을 훨씬 적게 부릅니다. 규칙은 모델 없이 결정하고, 비슷한
> 사례는 단어를 비교해 찾으며, 모델은 채팅과 논의에서만 묻습니다. 검증기가 있는 품질 게이트, 임베딩, 결과 캐시,
> `resolved-models.json`을 쓰는 프로그램은 Python 버전의 것입니다. 그 설계는
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/llm-strategy-ko.md)에 있습니다.

## 모델 티어

| 티어 | 하는 일 | Rust 버전 |
|------|---------|-----------|
| **T0** | 규칙이 결정 | OPA 정책과 위험 표. 모델 없음 |
| **T1** | 비슷한 사례를 알고 있음 | 끝난 사례의 신호 이름 비교(`crates/core/fdai-agents/src/similar.rs`). 모델과 임베딩 없음 |
| **T2** | 새로운 사례 | 논의에서 서로 다른 모델 두 개에 묻기(`pantheon_deliberation/part6_unsolved_signals.rs`) |

계획한 비율(T0 70~80%, T1 15~20%, T2 5~10%)은 목표이며 아직 측정하지 않았습니다.

### 티어 경계

규칙이 작업을 정하지 못할 때만 T1에 묻고, T1이 찾지 못할 때만 T2에 묻습니다. T1에는 성공한 비슷한 사례가 두 개 이상
필요하고 실패한 사례가 없어야 합니다.

## T1 - 경량 티어

T1에는 모델이 없습니다. 비슷한 사례에서 찾은 작업도 다른 제안처럼 Forseti에게 가며, 작업 유형이 `t1`에 정한 한도를
따릅니다.

## T2 - 추론 티어 (Quality 게이트 필수)

- **두 모델:** 같은 질문을 받고 서로의 답은 보지 못합니다. 카탈로그에 있는 같은 작업을 골라야 합니다. 모델이 하나뿐이거나
  답이 다르면 사람이 결정합니다.
- **권한 없음:** 같은 답도 제안일 뿐입니다. Forseti가 판단하고 작업 유형이 `t2`의 한도를 정합니다. 기본으로 제공하는
  작업 유형은 모두 기록만 합니다(`shadow_only`).
- **두 번째 모델:** Core가 연결된 Azure OpenAI 계정에서 다른 채팅 모델을 찾습니다
  (`crates/adapters/fdai-adapter-cloud/src/deployed_models.rs`).

별도 검증기, 인용 확인, 계산한 신뢰도는 구현되지 않았습니다.

### 결과 시맨틱

투표는 같은 작업, 서로 다른 답, 부족한 답 가운데 하나로 끝납니다. 같은 작업만 Forseti에게 갑니다. 답을 얻지 못한 질문은
열린 채로 남고 다음 논의가 다시 시도합니다.

### 루브릭 게이트 (환각 필터)

**구현되지 않았습니다.** [환각 루브릭 게이트](../decisioning/hallucination-rubric-gate-ko.md)를 참고하세요.

## 프롬프트 인젝션 방어

이름, 태그, 로그, 도구의 답은 데이터입니다. 논의에서는 이런 글을 표시 사이에 넣고 짧게 줄이며 지시문을 뺍니다. 시크릿이
들어 있거나 무언가를 바꿨다고 주장하는 답은 거부합니다(`sanitize_llm_turn_output`). 틀린 답이라도 변경을 시작할 수는
없습니다. 결정은 규칙, 승인, Executor가 합니다.

## 데이터 프라이버시와 잔류지

FDAI는 설치 환경의 Azure OpenAI 계정에만 글을 보내며, 저장한 키 없이 관리 ID를 씁니다. 채팅과 리소스에서 나온 글이 요청에
들어갈 수 있습니다. 규정에 맞는 지역과 계정을 고르세요. 로컬 모델이나 이벤트 종류에 따른 선택은 구현되지 않았습니다.

## 프로바이더 추상화

모든 호출은 `crates/adapters/fdai-adapter-cloud/src/lib.rs`의 `KeylessAzureAdapter`를 거칩니다.
`model_compat.rs`는 모델이 받아들이는 설정을 배우고, `model_routing_policy.rs`는 속도와 오류를 보고 동작하는 모델 가운데
하나를 고릅니다.

### Heterogeneous 엔드포인트 및 게이트웨이 계약

서명해 등록한 자체 호스팅 모델, 어떤 모델이 답했는지 증명하는 게이트웨이, 별도 경로로 쓰는 예약 용량(PTU)은
**구현되지 않았습니다.** `infra/modules/llm/apim-ai-gateway`에 게이트웨이용 Terraform이 있지만 이를 확인하는 Rust 코드는
없습니다.

## 모델 프로비저닝과 라이프사이클

### 기능 연결 정책

`rule-catalog/llm-registry.yaml`에는 일마다 선호하는 모델 계열이 있습니다. 이 파일을 읽는 Rust 서비스는 없습니다.
실행 중인 설치 환경에서는 운영자가 **Settings**에서 고른 것을 씁니다.

### 부트스트랩 Provisioner

설치할 때 모델을 고르던 프로그램은 Python이었고 없어졌습니다. 이제 설치 프로그램이나 Owner가 배포를 지정하거나 만듭니다.
[배포자-스코프 LLM 프로비저닝](../deployment/dev-and-deploy-parity-ko.md#배포자-스코프-llm-프로비저닝)을 참고하세요.

### Console에서 배포

Owner는 Console의 **Settings**에서 모델 배포를 만들 수도 있습니다. 이때 Console이 Azure를 직접 호출합니다. 이 경로는 Thor와
[격리 실행기](../agents/agent-pantheon-ko.md)를 **거치지 않으며**, Owner 한 명으로 충분합니다. 다음 규칙을 적용합니다.

- 승인자는 로그인한 Owner입니다. 요청에 다른 사람 이름을 적을 수 없고, 공용 제어 토큰은 받지 않습니다.
- 시작하기 전에 Console이 긴급 정지와 읽기 전용 런타임 정책을 확인하고, 승인자와 함께 작업을 저장합니다. 하나라도 실패하면
  아무것도 시작하지 않습니다.
- Console은 배포마다 다시 확인하고, 호출 전과 후에 기록을 저장합니다(`model-deployment-change:v1:`로 시작하는 `state_kv` 키).
  상태가 `started`인 기록은 결과를 아무도 모른다는 뜻입니다.

이 경로에는 자동 되돌리기가 없습니다.

### 프로비저닝 완결성 게이트

**구현되지 않았습니다.** 배포한 뒤 Console은 Azure가 성공을 알릴 때까지 기다리고 모델에 짧은 답을 요청합니다. 서로 다른 모델이
두 개 있는지는 논의에 필요할 때만 확인합니다.

### 런타임 해석

코드에 고정된 모델 이름은 없습니다. 어댑터는 설정에서, 또는 `resolved-models.json` 파일이 있으면 그 파일에서 배포를
가져옵니다.

### 에스컬레이션 단계 구조 정책

**구현되지 않았습니다.** 저렴한 모델에서 더 강한 모델로 올라가는 단계는 Python에서 시험만 했습니다.

### Narrator 라우팅 및 지연 시간

채팅 모델을 고르는 방법은
[Narrator 라우팅 및 지연 시간](../interfaces/narrator-routing-and-latency-ko.md)에 있습니다.

### T2 기본 라우팅 및 통제된 복구

모델이 실패하거나 너무 느리면 라우터가 다음 모델을 씁니다. 논의의 두 표는 언제나 서로 다른 모델에서 옵니다. 별도 승인으로
경로를 바꾸는 기능은 구현되지 않았습니다.

### 조정기 작업

[모델 기능 수명 주기](model-capability-lifecycle-ko.md#조정기-작업)를 참고하세요. 구현되지 않았습니다.

### Mixed-Model 계열 전략

T2에는 연결된 계정에 서로 다른 모델 두 개가 필요합니다. 하나뿐이면 새로운 사례는 모두 사람에게 갑니다. 오류가 아니라 안전한
상태입니다.

### 포크 vs 상류 분리

저장소에는 배포, 지역, 계정의 이름이 없습니다. 이들은 설치 환경의 설정입니다.

## Rule-to-Decision 조회 파이프라인

1. Core가 OPA로 활성 규칙을 인벤토리에 대해 평가합니다. 맞는 것은 제안할 작업이 있는 발견 사항이 됩니다.
2. 규칙이 없으면 T1이 비슷한 사례를, 그다음 T2가 다음 논의에서 봅니다.
3. Forseti가 작업 유형, 위험 표, 환경, 배운 내용을 합쳐 거부, 사람에게 묻기, 시작 가운데 하나로 정합니다.

### 온톨로지 기반

리소스, 연결, 신호, 작업의 종류는 `rule-catalog/vocabulary/`의 파일입니다. Core가 시작할 때 읽어 PostgreSQL에 씁니다.
리소스 사이에서 가장 많이 쓰는 연결은 다음과 같습니다.

| 연결 | 뜻 |
|------|----|
| `contains` | 리소스가 다른 리소스 안에 있습니다. 예: 네트워크 안의 서브넷 |
| `attached_to` | 리소스가 다른 리소스에 속합니다. 예: 가상 머신의 디스크 |
| `depends_on` | 리소스가 동작하려면 다른 리소스가 필요합니다. |
| `peered_with`, `routes_to` | 네트워크 연결 |

연결은 변경이 리소스 몇 개에 영향을 주는지 보여줍니다. 전체 모델은
[FDAI 운영 온톨로지](operating-ontology-ko.md)에 있습니다.

### 구체적인 Rule 의미 규칙

규칙에는 적용할 리소스 종류와 이를 확인하는 정책이 있습니다. 필요한 데이터가 없으면 결과가 없으며, "문제없음"이 되지
않습니다.

### 온톨로지 아티팩트로서의 규칙

규칙은 `rule-catalog/`의 YAML 파일입니다. 필드는
[규칙 카탈로그 수집](../rules-and-detection/rule-catalog-collection-ko.md)에서 설명합니다.

### 파이프라인 스테이지와 ActionType (구분되는 개념)

스테이지는 결정의 한 단계이며 기록만 합니다. 작업 유형은 카탈로그에 정의된 변경의 종류입니다. 변경으로 이어질 수 있는 것은
작업 유형뿐입니다.

### ActionType 계약

작업 유형마다 `rule-catalog/action-types/`에 파일이 있고 다음 부분으로 되어 있습니다.

| 필드 | 뜻 |
|------|----|
| `operation`, `interfaces` | 어떤 종류의 변경인지 |
| `rollback_contract`, `irreversible` | 되돌리는 방법과 완전히 되돌릴 수 있는지 |
| `default_mode`, `promotion_gate` | `shadow`로 시작하며, 리소스를 바꾸기 전에 무엇을 보여야 하는지 |
| `preconditions`, `stop_conditions` | 시작하면 안 되는 때와 멈춰야 하는 때 |
| `blast_radius` | 영향을 줄 수 있는 리소스 수 |
| `ceiling_by_tier` | 규칙, 비슷한 사례, 모델이 각각 할 수 있는 최대 범위 |

Core와 격리된 Executor가 같은 파일을 읽으므로 호출하는 쪽이 한도를 약하게 할 수 없습니다.

#### 연산 동사

`create`, `update`, `delete`, `disable`, `enable`, `tag`, `drop`, `purge`, `scale`, `restart`, `failover`, `rotate`,
`revert`, `attach`, `detach`, `quarantine`이 있습니다. 이름은 클라우드와 관계가 없습니다.

#### Interface

`ControlPlane`, `DataPlaneMutating`, `RequiresInventoryFresh` 같은 표시가 작업 유형을 설명합니다. 실제로 강제하는 한도는
위 표의 필드입니다.

### 계층 조회 파이프라인

여섯 층으로는 **구현되지 않았습니다.** 배운 작업, 임베딩, 저장한 T2 결과의 테이블은 있지만 아무것도 쓰지 않습니다.
[규칙 조회 온톨로지 저장소](rule-lookup-ontology-storage-ko.md)를 참고하세요.

### 서명 구성

**구현되지 않았습니다.** 상황의 해시로 다시 쓰는 결과가 없으므로 캐시에서 오래된 결과가 나올 일도 없습니다.

### 재사용 감사 (모든 레이어, 적중 포함)

판정에는 근거가 저장됩니다. 규칙이나 비슷한 사례, 티어, 사용한 사실이 들어 있습니다. Forseti는 이것으로 판단을 다시 할 수
있습니다.

### 포크 확장 (self-extending 온톨로지)

조직은 자기 종류, 규칙, 작업 유형을 파일로 추가합니다. 예를 들어 `rule-catalog/action-types-custom/`에 둡니다. 모르는
리소스 종류가 새 종류를 스스로 만들지는 않습니다.

### 온톨로지 저장 레이아웃

[rule-lookup-ontology-storage-ko.md](rule-lookup-ontology-storage-ko.md)를 참고하세요.

## 비용 컨트롤(비용 통제 수단)

세 층이 모델 호출을 제한합니다. 한도는 `config/llm-guardrails-policy.json`에 있습니다.

| 층 | 제한하는 것 | 코드 |
|----|-------------|------|
| 1 | 대화, 논의, 인시던트 하나의 호출 수, 토큰, 비용 | `crates/core/fdai-domain-core/src/llm_guardrails.rs` |
| 2 | 프로세스 하나의 모든 호출. 급한 일이 먼저이며 되풀이되는 답은 끊습니다. | `crates/adapters/fdai-adapter-cloud/src/llm_governor.rs` |
| 3 | PostgreSQL에 있는 설치 환경 전체 예산. 인시던트용 예비분과 정지 스위치가 있습니다. | `services_rs/core-control-plane/src/llm_budget_lease.rs` |

데이터베이스가 없으면 규칙은 계속 동작하고, T2는 사람에게 맡기며, 채팅에는 적은 양만 허용합니다. 예산을 늘리거나 정지
스위치를 푸는 것은 사람만 할 수 있습니다.

### L4 캐시 수명 주기 결정

**구현되지 않았습니다.** Python 버전에서는 캐시를 쓰는 쪽과 관리하는 쪽을 하나로 하고 오래된 부분은 통째로 없애기로
했습니다. 결과 캐시를 추가할 때만 의미가 있습니다.

## T1 개선(정제)

Norns는 끝난 사례에서 사람들이 변경을 거부하는지, 자주 실패하는지 배우고 Mimir가 제안마다 확인합니다. 활성화는 사람이 해야
합니다. 모델을 학습시키지는 않습니다.

## 품질 측정(Quality 측정)

작업 유형은 실제 적용으로 전환하기 전에 shadow 모드에서 결과를 보여야 합니다. 모델용 시험 묶음, 지어낸 답의 비율, 두 모델의 답이 다른
비율은 구현되지 않았습니다.

## 열림 Decisions

- [ ] 지금 T1이 놓치는 사례를 보고 임베딩이 필요한지 정합니다.
- [ ] 두 모델의 일치 외에 T2 제안을 확인할 것이 더 필요한지 정합니다.
- [ ] 읽는 곳이 없는 `rule-catalog/llm-registry.yaml`을 그대로 둘지 정합니다.
- [ ] 지역 밖으로 나가면 안 되는 글에 로컬 모델을 쓸지 정합니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/llm-strategy.md) |
