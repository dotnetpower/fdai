---
translation_of: continuous-semantic-assurance.md
translation_source_sha: 6fe0a91697ec3baaada1fe717d14861f68e753ec
translation_revised: 2026-11-04
---
# 지속형 의미 보증

FDAI가 오퍼레이터의 질문을 영어와 한국어로 바르게 이해하는지 계속 확인하는 방법을 설명합니다.

> **현재 상태(2026-12-27 확인):** **구현되지 않았습니다.** 질문 모음을 실행하거나 그 파일을 읽는 Rust 프로그램, 테스트,
> CI 워크플로가 없습니다. Python 생성기, 라이브 실행기, 예약 캠페인은 제거되었습니다. 지금 있는 것은
> [`eval/golden-dataset`](../../../eval/golden-dataset/README.md)의 데이터와, 채팅이 이미 한 답변을 확인하는 기능
> 하나입니다. 증적 형식을 포함한 이전 설계는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/continuous-semantic-assurance-ko.md)에 있습니다.

## 설계 개요

전체 순환은 네 단계입니다. 현재 릴리스의 질문을 가져오고, 질문하고, 답변을 기대한 의미와 레코드에 비교하고, 실패를
원인이 된 부분에 넘깁니다. 지금 실행되는 단계는 없습니다.

## 보증 입력

| 입력 | 있는 것 | 읽는 곳 |
|------|---------|---------|
| 골든 데이터셋 | 기대 항목 35개. 항목마다 영어 질문 8개와 한국어 질문 8개, 합계 560개 | 없음 |
| [질문 은행](../../../eval/golden-dataset/question-bank) | 질문 600개와 후보 500개 | 없음 |
| [코퍼스 매니페스트](../../../eval/golden-dataset/corpus-manifest.json) | Python 빌더가 쓴 개수와 다이제스트 | 없음. 다시 만들 수 있는 프로그램도 없습니다 |
| 실제 채팅의 답변 | 채팅 기록에 저장됩니다 | Console의 `/api/v1/chat/benchmark` |

매니페스트의 개수는 예전 릴리스의 값입니다. 현재 릴리스를 측정한 값으로 쓰지 마십시오.

## 지금 답변을 확인하는 것

- **채팅 턴 중:** 고정된 코드가 답변의 주장을 조회한 레코드와 비교합니다. 실패한 답변은 한 번 고칩니다. 다시 실패하면
  채팅은 답변 대신 레코드를 보여 줍니다. [계층형 대화 계획](hierarchical-conversation-planning-ko.md)을 참고해
  주십시오.
- **그 뒤:** Console의 `/api/v1/chat/benchmark` 엔드포인트가 채팅이 이미 한 답변을 평가합니다. 새 질문을 하지는
  않습니다.

두 확인 모두 새 릴리스가 이전 릴리스만큼 질문을 잘 이해한다는 것을 보여 주지는 못합니다.

## 실행 프로필

다음 프로필은 목표입니다. 구현된 것은 없습니다.

| 프로필 | 시점 | 해야 할 일 |
|--------|------|------------|
| 변경 중심 | 질문 경로를 건드리는 변경이 있을 때 | 변경과 가까운 사례와, 나머지 영역마다 몇 개씩 실행 |
| 릴리스 | 릴리스 전 | 정확한 릴리스를 대상으로 두 언어의 전체 모음을 실행 |
| 예약 | 정기적으로 | 기록한 시드로 고른 표본을 실행하고, 예전 결과를 새 릴리스에 다시 쓰지 않음 |
| 인시던트 이후 | 틀린 답변을 찾았을 때 | 수정을 받아들이기 전에 그 질문을 모음에 추가 |

## 실행이 기록해야 할 것

- 릴리스, 질문 모음의 버전, 모델, 시드.
- 질문마다 이해한 의미, 읽은 레코드, 결과.
- 맞음, 틀림, 측정하지 못함의 세 가지 결과. 묻지 않은 질문은 절대 맞음으로 세지 않습니다.
- 비밀, 구독 ID, 고객의 전체 문장은 기록하지 않습니다.

## 실패 소유권

실패는 질문 문장 하나가 아니라 원인이 된 부분에 속합니다.

| 실패 | 담당 |
|------|------|
| 질문을 잘못 이해함 | 계획 프롬프트와 카탈로그 목록 |
| 의미는 맞았지만 레코드가 틀림 | 근거를 읽는 코드 |
| 레코드는 맞았지만 답변이 틀림 | 답변 프롬프트와 주장 검사 |
| 데이터가 없음 | 그 데이터의 수집기 |

## 관련 문서

| 알아볼 내용 | 참고 문서 |
|-------------|-----------|
| 질문 도출과 corpus 신원 | [지속형 질문 공간](continuous-question-space-ko.md) |
| 과거 무작위 기준선 | [온톨로지 쿼리 무작위 보증](ontology-query-randomized-assurance-ko.md) |
| 전체 turn 의미 계획 | [계층형 대화 계획](hierarchical-conversation-planning-ko.md) |
| 운영 그래프 역량 | [지속형 운영 인스턴스 그래프](../architecture/continuous-operational-instance-graph-ko.md) |
| 전달 상태와 남은 작업 | [Continuous Semantic Assurance implementation ledger](../../roadmap-implementation/interfaces/continuous-semantic-assurance.md) |
