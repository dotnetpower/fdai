---
title: 모델 기능 수명 주기
translation_of: model-capability-lifecycle.md
translation_source_sha: dcb18ef153e6ffb425ceeb8faf4427c617c0fee2
translation_revised: 2026-11-30
---
# 모델 기능 수명 주기

이 문서는 설치 환경이 언어 모델을 찾고, 만들고, 시험하고, 바꾸는 방법을 다룹니다. 모델이 무엇을 정할 수 있는지는
[LLM 전략](llm-strategy-ko.md)에, 채팅 모델의 선택은
[Narrator 라우팅 및 지연 시간](../interfaces/narrator-routing-and-latency-ko.md)에 있습니다.

> **현재 상태(2026-12-27 확인):** Rust 버전에서는 Owner가 Console의 **Settings**에서 모델을 관리합니다. 설치할 때 모델을
> 고르던 프로그램, 서명한 엔드포인트 목록, 매주 교체를 제안하던 작업은 Python이었고 없어졌습니다. 그 설계는
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/model-capability-lifecycle-ko.md)에 있습니다.

## Heterogeneous 엔드포인트 및 게이트웨이 계약

FDAI는 관리 ID로 Azure OpenAI 배포를 직접 호출합니다. 서명해 등록한 자체 호스팅 모델, 별도 경로로 쓰는 예약 용량(PTU),
어떤 모델이 답했는지 증명하는 게이트웨이는 **구현되지 않았습니다.** 그런 게이트웨이의 Terraform 파일은
`infra/modules/llm/apim-ai-gateway`에 남아 있습니다.

## 모델 프로비저닝과 라이프사이클

### 배포된 모델 검색

인벤토리는 모델 배포를 `llm-model-deployment` 리소스 종류로 압니다. Console은 지역의 모델 카탈로그, 남은 할당량, 계정의
배포도 Azure에 묻습니다(`crates/adapters/fdai-adapter-cloud/src/model_provisioning.rs`).

모델이 보인다고 해서 쓰거나 바꿀 권한이 생기지는 않습니다.

### 기능 선호 레지스트리

`rule-catalog/llm-registry.yaml`에는 일마다 선호하는 모델 계열이 버전 없이 있습니다. 저장소에 있는 권장 사항이며 이를
읽는 Rust 서비스는 없습니다.

### 부트스트랩 Provisioner

설치 프로그램이 스스로 모델을 고르지는 않습니다.
[배포자-스코프 LLM 프로비저닝](../deployment/dev-and-deploy-parity-ko.md#배포자-스코프-llm-프로비저닝)을 참고하세요.
Console에서는 다음 순서로 진행합니다.

1. Console이 지역에서 제공하는 모델을 보여줍니다. Azure가 곧 종료하는 모델은 뺍니다.
2. 배포마다 남은 할당량의 절반을 제안합니다.
3. Owner가 작업을 시작합니다. 확인과 기록은
   [Console에서 배포](llm-strategy-ko.md#console에서-배포)에서 설명합니다.
4. Azure가 `Succeeded`를 알리고 모델이 짧은 시험 질문에 답하면 작업이 끝난 것으로 봅니다. 시험에는 설치 환경의 데이터가
   들어가지 않습니다.

### 프로비저닝 완결성 게이트

**구현되지 않았습니다.** 시작할 때 원하는 모델과 있는 모델을 비교하지 않습니다. 두 번째 모델이 없으면 새로운 사례는 사람에게
갑니다([Mixed-Model 계열 전략](llm-strategy-ko.md#mixed-model-계열-전략)).

### 런타임 해석

배포는 설정이나 `resolved-models.json` 파일에서 옵니다. 없는 모델을 부르면 호출이 실패하며, FDAI가 몰래 다른 것으로
시작하지 않습니다. `model_compat.rs`가 거부된 요청에서 모델이 받아들이는 설정을 배우므로, 새 배포 이름 때문에 코드를 바꿀
필요가 없습니다.

### 에스컬레이션 단계 구조 정책

**구현되지 않았습니다.** [LLM 전략](llm-strategy-ko.md#에스컬레이션-단계-구조-정책)을 참고하세요.

### Narrator 라우팅 및 지연 시간

[Narrator 라우팅 및 지연 시간](../interfaces/narrator-routing-and-latency-ko.md)을 참고하세요.

### T2 기본 라우팅 및 통제된 복구

`model_routing_policy.rs`는 충분히 빠르면 첫 번째 동작 모델을 계속 씁니다. 오류나 느린 답이 이어지면 다음 모델을 쓰고
나중에 돌아옵니다. 어떤 모델이 답하는지만 바뀌며 허용되는 일은 바뀌지 않습니다. Owner는 **Settings**에서 T2 모델 두 개를
저장할 수 있습니다. 작업 유형 `ops.switch-t2-proposer-route`는 여기에 연결되어 있지 않습니다.

### 조정기 작업

**구현되지 않았습니다.** 새 모델이나 종료되는 모델을 지켜보거나 pull request를 여는 작업은 없습니다. 누군가 모델 카탈로그를
열면 Console이 종료를 보여줍니다. 쓰는 모델의 종료일은 직접 확인하세요.

### Mixed-Model 계열 전략

T2의 투표에는 서로 다른 모델 두 개가 필요합니다. 코드는 게시자가 아니라 모델 이름을 비교하므로 같은 게시자의 두 모델도
서로 다른 것으로 봅니다.

### 포크 vs 상류 분리

계정, 지역, 배포의 이름은 설치 환경의 설정이며 저장소에 넣지 않습니다.

## 관련 문서

| 알아볼 내용 | 읽을 문서 |
|-------------|-----------|
| 티어 경계 및 품질 게이트 | [LLM 전략](llm-strategy-ko.md) |
| 표현 전용 모델 선택 | [서술기 라우팅 및 지연 시간](../interfaces/narrator-routing-and-latency-ko.md) |
| 배포 프로비저닝 제약 | [개발 및 배포 동등성](../deployment/dev-and-deploy-parity-ko.md) |
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/architecture/model-capability-lifecycle.md) |
