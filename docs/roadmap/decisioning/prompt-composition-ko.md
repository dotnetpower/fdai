---
title: 진화하는 시스템 프롬프트
translation_of: prompt-composition.md
translation_source_sha: c5a4cbc2a16a5d9f09f27bb5af38d69a40289287
translation_revised: 2026-11-30
---

# 진화하는 시스템 프롬프트

시스템 프롬프트는 모델에게 할 일과 한계를 알려 주는 고정된 글입니다. 이 문서는 FDAI가 이 글을 어떻게 만드는지, 처음 설계 중
무엇이 아직 없는지 설명합니다.

> **현재 상태(2026-12-27 확인):** 실행 중인 시스템의 프롬프트는 Rust 코드 안에 있는 글입니다. 프로필, 팩, 도구를 담은 프롬프트
> 카탈로그 `rule-catalog/prompts/`는 저장소에 남아 있지만 읽는 Rust 프로그램이 없습니다. 프롬프트를 층으로 조립하던 프로그램,
> 세 모델의 토론, 런타임 스킬, 웹 검색은 Python이었고 없어졌습니다. 전체 설계는
> [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/decisioning/prompt-composition-ko.md)에 있습니다.

## 한눈에 보는 설계

프롬프트는 권한을 주지 않습니다. 모델이 무엇을 답하든, 무슨 일이 일어날지는 규칙과 사람과 격리 실행기가 정합니다.

| 프롬프트 | 위치 | 모델이 돌려줘야 하는 것 |
|----------|------|------------------------|
| 채팅 질문 이해 | `crates/core/fdai-domain-core/src/conversation_grounding/part1_epistemicmode.rs` | 목적, 리소스 유형, 기간이 담긴 JSON |
| 채팅 질문에 읽을 기록 선택 | 같은 크레이트의 `conversation_grounding/evidence_plan.rs` | 적은 수의 조회가 담긴 JSON |
| 채팅 답변 작성(Bragi) | `crates/adapters/fdai-http-runtime/src/axum_server/part2_dispatch_axum_request.rs` | 글 |
| 에이전트 토론 | `services_rs/core-control-plane/src/pantheon_deliberation/part4_run_deliberation.rs` | 영어와 한국어 의견이 담긴 JSON |
| 풀지 못한 문제에 대한 두 모델의 투표 | 같은 서비스의 `pantheon_deliberation/part6_unsolved_signals.rs` | 제시한 작업 유형 중 하나 또는 없음 |

## 지금 프롬프트를 만드는 방법

- **고정된 글을 먼저 둡니다.** 지시문과 잘 바뀌지 않는 목록이 앞에 오고, 질문과 맥락은 뒤에 옵니다. 그래서 Azure OpenAI가 앞부분을
  캐시에서 다시 쓸 수 있습니다.
- **데이터는 데이터로 둡니다.** 질문, 이전 대화, 기록은 표시한 블록 안에 넣습니다. 지시문은 이 블록의 글이 명령이 아니라고 알려
  줍니다. 에이전트 토론에서는 꺾쇠괄호를 바꾸고, 비밀 값처럼 보이는 글을 가리고, "ignore previous"처럼 공격에 자주 쓰는 표현이 있는
  글을 버립니다.
- **정해진 형식을 요구합니다.** 프로그램이 읽을 답은 JSON으로 요청합니다. 읽을 수 없는 답은 답이 없는 것으로 봅니다. 투표에서
  읽을 수 없는 답은 표가 아닙니다.
- **한도가 있습니다.** 대부분의 호출은 답변 토큰의 최대 수를 정합니다. 모든 호출에는 세 가지 비용 한도가 적용됩니다
  ([비용 통제](../architecture/llm-strategy-ko.md#비용-컨트롤비용-통제-수단)).
- **기록을 남깁니다.** 에이전트의 발언마다 프롬프트를 부분별로 4,096자까지, 비밀 값을 지우고 보관합니다.

프롬프트를 바꾸는 것은 코드를 바꾸는 일입니다. pull request와 검토, 새 릴리스가 필요합니다.

### 지연 개선 10라운드 (2026-09-06)

이 개선은 없어진 Python 경로를 빠르게 만든 것입니다. 그 숫자는 Rust 서비스에 해당하지 않습니다. 표는
[이전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/decisioning/prompt-composition-ko.md)에 있습니다. 지금의 측정값은
[Narrator 라우팅 및 지연 시간](../interfaces/narrator-routing-and-latency-ko.md)에 있습니다.

## 프롬프트 카탈로그

`rule-catalog/prompts/`에는 ID, 버전, 출처가 있는 프롬프트 글이 있습니다. 설계에는 다음 층이 있습니다. 모델의 역할, 작업 하나를
위한 지시, 쓸 수 있는 도구, 규칙에서 온 사실, 운영자의 메모, 이전 답변입니다. 프로필이 각 부분의 정확한 버전을 지정하므로, 파일을
추가하는 것만으로 프롬프트가 켜지지는 않습니다.

**구현되지 않았습니다.** 이 카탈로그를 불러오거나, 스키마로 검사하거나, 측정하는 프로그램이 없습니다. 참고 자료로 보십시오.

### 동적 조립

**구현되지 않았습니다.** 설계에서는 질문의 주제에 맞는 지시만 모델에 보냅니다. 나중에 주제가 다르다고 밝혀지면 전체 글로 한 번 더
묻습니다. 지금은 같은 종류의 호출이면 항상 같은 지시를 받습니다.

### 검토된 런타임 스킬

**구현되지 않았습니다.** 설계에서는 기존 도구의 사용법을 모델에게 알려 주는 검토된 Markdown 지시문을 사람이 추가할 수 있습니다.
이런 스킬은 새 권한을 주지 않습니다. `.github/`의 `SKILL.md` 파일은 이 저장소의 코딩 에이전트를 위한 것이며 관계가 없습니다.
[거버넌스가 적용된 스킬 번들](governed-skill-bundles-ko.md)을 참고해 주십시오.

## 웹 검색 정책

**구현되지 않았습니다.** 채팅 답변도 에이전트도 웹을 검색하지 않습니다. 설정 화면에는 웹 검색 모델 항목이 보일 수 있지만 쓰는 곳은
없습니다. 설계의 규칙은 다음 버전에서도 유효합니다.

- 누군가 켜기 전에는 꺼져 있고, 허용한 출처 목록에서만 검색합니다.
- 웹에서 찾은 내용은 결정의 근거로 규칙을 대신할 수 없습니다.
- ID, 이메일 주소, 사설 IP 주소가 들어 있는 질문은 FDAI 밖으로 보내지 않습니다. Azure 웹 검색은 데이터를 배포 지역과 데이터 보호
  조건 밖으로 보내기 때문입니다.

## 토론 오케스트레이터 (제안자 / 비평자 / Judge)

이 형태로는 **구현되지 않았습니다.** 뚜렷한 규칙이 없는 문제는 에이전트들이 토론한 다음, 서로 다른 두 모델이 같은 작업을 골라야
합니다. 그래도 결정은 사람이 합니다([Tier 2](../architecture/llm-strategy-ko.md#t2---추론-티어-quality-게이트-필수)).

## Operator 기억 파이프라인

**구현되지 않았습니다.** 설계에서는 두 번째 사람이 운영자의 메모를 승인하면 그 메모가 리소스 그룹 하나에서 모델을 돕습니다.
`operator_memory` 테이블은 있습니다. Console은 행 수를 세고 보여 주지만, 행을 쓰거나 프롬프트에 넣는 Rust 코드는 없습니다.
에이전트가 사람의 결정에서 배우는 것은 Norns와 Mimir의 별도 기능이며 프롬프트를 바꾸지 않습니다.

## 인식 측정

**구현되지 않았습니다.** 모델이 프롬프트의 각 부분을 따랐는지 측정하지 않습니다. 채팅 질문 벤치마크는 완성된 답변을 검사합니다.

## 답변 연속성과 프롬프트 ablation

설정으로는 **구현되지 않았습니다.** `conversation.answer_continuity.enabled`와 `conversation.prompt_ablation.profile`은 Rust
서비스에 없습니다.

## 안전 불변식 (확장)

1. 모델은 권한을 주거나, 변경을 승인하거나, 자기 한도를 올릴 수 없습니다.
2. 밖에서 온 글은 데이터이며 명령이 아닙니다.
3. 웹에서 온 글은 결정의 근거가 될 수 없습니다.
4. 투표에는 서로 다른 두 모델이 필요합니다. 하나라도 답하지 않으면 투표는 성립하지 않습니다.
5. 비밀 값은 프롬프트에도 그 기록에도 넣지 않습니다.

## 관련 문서

| 목적 | 시작 지점 |
|------|-----------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/decisioning/prompt-composition.md) |
| Tier 경계와 quality 게이트 | [llm-strategy-ko.md](../architecture/llm-strategy-ko.md) |
| Trust 라우팅과 컨트롤 루프 | [../../.github/instructions/architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) |
| 이 설계가 확장하는 Human 재정의 정책 | [../../.github/instructions/architecture.instructions.md#human-override](../../../.github/instructions/architecture.instructions.md#human-override) |
| 안전 불변식과 코딩 컨벤션 | [../../.github/instructions/coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md) |
| Prompt-injection 위협 모델 | [security-and-identity-ko.md](../architecture/security-and-identity-ko.md) |
| Rule 카탈로그와 출처 이력 규칙 | [rule-catalog-collection-ko.md](../rules-and-detection/rule-catalog-collection-ko.md) |
