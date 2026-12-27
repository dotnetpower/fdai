---
translation_of: ontology-query-randomized-assurance.md
translation_source_sha: a17d3827c874f48bdfab947e715a67d76b30d050
translation_revised: 2026-11-30
---
# 온톨로지 쿼리 무작위 보증

2026년 8월에 실행한 시험 세 번의 결과를 보관합니다. 실행마다 온톨로지에 대한 무작위 질문 100개를 영어와 한국어로
반씩 물었습니다.

> **현재 상태(2026-12-27 확인):** 이 결과는 지금은 없는 Python 버전의 것입니다. 현재 Rust 채팅에 대해서는 아무것도
> 말해 주지 않습니다. 이 시험을 다시 실행할 수 있는 Rust 프로그램이 없고, 그 뒤로 다시 실행한 적도 없습니다. 검토 30회를
> 포함한 전체 보고서는 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/ontology-query-randomized-assurance-ko.md)에 있습니다.

## 기록된 결과

| 실행 | 측정한 것 | 결과 |
|------|-----------|------|
| [2026-08-11](../../baselines/ontology-query-randomized-assurance-2026-08-11.json) | 모델이 화면 텍스트로 답하던 첫 채팅 | 질문 100개 모두에서 요청한 작업을 이해했습니다. 충분한 답변은 100개 중 20개였습니다 |
| [2026-08-18](../../baselines/ontology-query-randomized-assurance-2026-08-18.json) | 검증된 조회를 쓰는 채팅 | 당시의 기준을 통과했습니다 |
| [2026-08-20](../../baselines/ontology-query-randomized-assurance-2026-08-20.json) | 릴리스 후보의 같은 채팅 | 고정 질문 22개 중 22개, 무작위 질문 100개 중 100개가 통과했습니다 |

마지막 실행에서는 질문 73개가 완전한 근거가 있는 답변을 받았습니다. 나머지 27개는 액션 초안, 오퍼레이터에게 되묻는
질문, 근거 부족으로 인한 보류, "지원하지 않음"으로 끝났습니다.

파일에는 다이제스트와 개수만 있습니다. 오퍼레이터의 질문, 토큰, 실제 식별자는 없습니다.

## 시험에서 배운 것

- **이해와 답변은 다릅니다.** 첫 실행은 모든 질문을 이해했지만 100개 중 80개에서 실패했습니다. 모델이 데이터에 접근할 수
  없었기 때문입니다. 표현 규칙을 늘렸다면 이 문제를 가리기만 했을 것입니다.
- **두 가지를 따로 채점합니다.** 질문을 이해했는지, 답변에 레코드 근거가 있는지입니다.
- **모든 질문을 셉니다.** 오지 않은 답변은 빠진 항목이 아니라 실패입니다.
- **무작위 표본에는 기록된 시드가 필요합니다.** 시드가 없으면 아무도 다시 실행할 수 없습니다.

## 새 실행에 필요한 것

1. 로그인한 오퍼레이터처럼 `POST /api/v1/chat/stream`으로 질문하는 Rust 프로그램.
2. 현재 릴리스를 위한 새 질문. [`eval/golden-dataset`](../../../eval/golden-dataset/README.md)의 파일이 출발점이 될 수
   있습니다.
3. 기대한 의미와 레코드에 대한 비교. 두 번째 모델만으로는 충분하지 않습니다.
4. 설치 환경에 대한 근거 없는 말이나 사람을 거치지 않은 변경이 하나라도 나오면 멈추는 규칙.
5. 릴리스, 시드, 모델, 실패한 모든 질문이 담긴 결과 파일.

더 넓은 계획은 [지속형 의미 보증](continuous-semantic-assurance-ko.md)을 참고해 주십시오.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 구조적 쿼리 범위 및 작업 패키지 | [온톨로지 쿼리 범위 구현 계획](ontology-query-coverage-implementation-plan-ko.md) |
| 전체 턴 의미 계획 | [계층적 대화 계획](hierarchical-conversation-planning-ko.md) |
| Operator 및 Core 런타임 분리 | [Operator Console 런타임 모델](operator-console-runtime-model-ko.md) |
| 대화 품질 거버넌스 | [대화 보증](../decisioning/conversation-assurance-ko.md) |
