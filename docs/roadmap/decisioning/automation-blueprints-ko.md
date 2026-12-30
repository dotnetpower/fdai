---
translation_of: automation-blueprints.md
translation_source_sha: d91ad6ba54d82052fce9a0df647e01a3b7cd890a
translation_revised: 2026-10-19
---
# Reviewable 자동화 Blueprints

자동화 청사진은 반복해서 성공한 운영자 작업을 inert 예약 suggestion으로 바꿉니다.
후보는 evidence-backed, 비활성화된, shadow-only, reviewable 상태이며 authorized 운영자가
수용하고 명시적으로 materialize하기 전에는 scheduled 작업을 만들 수 없습니다.

> **범위:** 버전 1은 스케줄러 작업만 제안합니다. 예약 auto-activation, broad 범위 추론,
> scheduled 실행 또는 검토 대화의 재귀 예약 suggestion은 지원하지 않습니다.

## Design at a glance

규칙 기반 aggregator는 completed-turn 근거를 정규화된 의도, principal, 리소스 범위,
예약 등급으로 그룹합니다. Recurrence 임계값을 충족하고 권한 필드가 동일하며 모든
결과가 성공하고 같은 키의 스케줄러 이력에 해결되지 않은 실패가 없어야 합니다.

후보는 출처 텍스트 대신 근거 지문을 저장하고 좁은 범위, 예약 표현식과 IANA 시간대,
정규화되고 크기가 제한된 이벤트 페이로드, 이벤트 타입, 전달 의도, 도구,
default-deny 격리, 예상 비용, 확신도, 제안자, 만료를 보존합니다. 선택적 off-path
drafting은 범위가 제한된 표시 텍스트만 변경할 수 있습니다.
## 근거 and recurrence

`AutomationBlueprintEvidence`는 신원, 예약 표현식과 시간대, 정규 이벤트 페이로드,
이벤트 타입, 리소스 범위, 전달, 도구, 격리, 결과, 비용, 발생 시각, 출처를 기록합니다.
`operator_turn` 근거만 집계합니다. `scheduled_run`과 `blueprint_review`는 집계하지 않으며
예약 실행 실패는 같은 키를 차단합니다.

기본값 임계값은 unique 지문 3개입니다. Mixed 범위는 별도 그룹입니다. 후보 ID는
dedup 키와 고정된 근거 집합을 연결하므로 순서와 무관하고 거절/만료 후 실제 new 근거가
생기면 후속 후보를 만들 수 있습니다.

## Inert 계약

모든 후보는 `state=draft`, `enabled=false`, `shadow_only=true`, 변경 도구 없음, narrowest
관찰된 범위, default-deny 격리, 30-day 만료로 시작합니다. Policy는 만료를 1 시간부터
90 days로 제한합니다. 컨트롤 character, unsafe ID, 중복 도구, 부정 비용, naive 시각,
권한 표류는 집계 전에 실패합니다.
잘못된 IANA 시간대, 객체가 아니거나 정규화할 수 없는 JSON, 16384자를 넘는 페이로드,
시스템이 소유하는 청사진, 전달 또는 shadow 필드를 페이로드에서 설정하려는 시도도
안전한 쪽으로 실패합니다.

## 검토 and 구체화

```text
draft -> accepted -> materialized
  |          |
  +-> rejected
  +-> expired <-+
```

검토에는 authorized principal, 사유, 제안자와 다른 검토자가 필요합니다. Operator accept, reject,
materialize 경로는 server-recorded reviewer role을 가진 no-authority 제안만 저장하고, Core
automation-blueprint binding이 durable 후보를 바꾸기 전에 이를 다시 authorize합니다. 거부와
만료는 최종입니다. Same-evidence 재제출은 최종 기록을 반환하고 새 후보에는 strict 지문
superset이 필요합니다.

구체화는 reviewing principal로 `CreateScheduledTaskCommand`를 호출하며 스케줄러 저장소를
직접 쓰지 않습니다. 고정된 작업 ID가 재시도 멱등성을 제공하고 conflicting 내용은 실패합니다.
명령은 검토한 시간대와 페이로드를 그대로 받습니다. 시스템 소유 묶음 필드는 페이로드
검증 뒤에 추가되며 후보가 덮어쓸 수 없습니다. 감사 이벤트는 페이로드를 복사하지 않고
예약 표현식, 시간대, 페이로드 SHA-256을 보존합니다. 결과 작업은 기존 trust/risk
경로로 shadow-only 이벤트를 보냅니다.

생성 재시도는 변경되는 `last_run` 진행 상태나 예약 종류의 명시적 및 암묵적 표현이 아니라
선언된 의도를 비교합니다. 진행 상태를 초기화하지 않고 보관된 레코드를 반환합니다. 작업 생성 주체,
일시 중지 상태, 주기, 대상, cron, 시간대나 격리가 달라지면 계속 충돌로 처리합니다.
두 업스트림 저장소는 원자적 ID 충돌을 `ValueError` 하위 타입인
`ScheduleAlreadyExistsError`로 구분하며, 동시 삽입 후에는 이 충돌만 재조회해 확인합니다.
다른 백엔드 오류는 그대로 전달하고 자동 생성 ID가 충돌해도 다른 생성 결과를 재사용하지 않습니다.

명령은 저장 전에 공통 정본 JSON 정규화기로 페이로드를 복사해 호출자 입력과 분리합니다.
지원되지 않는 값이나 유한하지 않은 숫자는 저장하지 않으며, 명시적으로 비어 있는 작업 ID를
임의 ID로 바꾸지 않습니다. 재시도에는 공통 JSON 값 동등성 검사를 사용합니다. 동등한 숫자
저장 표현과 키 순서는 허용하지만 불리언과 숫자는 구분합니다. 이 동작은 일일 안정화 작업을
등록하거나 검토, 역할, 모드 또는 실행 권한을 바꾸지 않습니다.

공통 예약 모델은 유한한 양수 간격만 허용합니다. 불리언, 유한하지 않은 값,
스케줄러의 숫자 시계로 표현할 수 없는 정수는 저장 전에 차단합니다. 호환 생성 및 수정
도구는 기존 60초 하한을 유지하고, 기존 작업을 교체하지 않은 채 구조화된 오류를 반환합니다.
유효한 숫자 문자열의 기존 변환은 유지합니다. 잘못된 기존 정의는 권한 있는 주체가 수정하거나
취소해야 하며, 검증기가 대체 간격을 만들어 넣지 않습니다.

구성 검토 캠페인도 같은 경로를 사용합니다. Exact cited 실행 세 개는 실행별 지문과
zero 변경 도구를 가진 비활성화된, shadow-only 후보를 제출합니다. 별도 Approver 또는 Owner가
수용한 뒤에만 reviewing principal이 strict weekly 작업을 materialize할 수 있습니다. 표류 근거는
스케줄러 저장소를 직접 쓰지 않습니다. 구체화한 작업은 승인된 캠페인 ID, 기준선 버전과
다이제스트, 범위, 실행 ID, cron 표현식, IANA 시간대를 보존합니다.

## 텍스트 drafting

`AutomationBlueprintTextDrafter`는 2000-character 예산에서 `name`과 `prompt`만 반환합니다. 타입이 지정된
출력은 컨트롤 character와 빈/oversized 텍스트를 거부합니다. 범위, 도구, 예약, 격리,
전달, 자율성, risk는 규칙 기반 필드로 유지됩니다.

## 내구성, 만료, and 보존

이행 `20260720_0043`은 active-dedup 부분 unique 인덱스가 있는
`automation_blueprint_candidate`를 생성합니다. PostgreSQL은 권한 필드, 지문, 상태,
검토 사유, 작업 ID, realized 사용량 개수를 저장합니다. Operator 서비스 이행
`operator_automation_blueprint_intent_20261019`는 검토한 예약 시간대와 정규 이벤트
페이로드를 추가하고 객체 및 크기 제한을 적용합니다. 기존 후보는 `UTC`와 빈 페이로드를
유지합니다. 일회성 tick binding은 명시적인
blueprint-evidence payload가 있을 때만 durable semantic result projection에서 completed
operator-turn 근거를 읽으므로 deployment-owned 입력이 없으면 suggestion을 만들어내지 않고
fail closed합니다. 상태 변경은 compare-and-swap입니다. 배포는
`automation_blueprint_cron_expression`으로 켜는 선택형 Container Apps 작업으로 tick을
실행하도록 설계되어 있지만, 루트 Terraform 스택에는 현재 이 작업의 실행기가 없으므로 이 변수는
빈 값만 허용합니다. 작업 설계는 스케줄러 ID와 상태 저장소 DSN 비밀을
재사용하며 실행 권한 없이 실행마다 한 번의 처리만 수행합니다.

만료는 상태를 바꾸고 근거를 삭제하지 않습니다. 최종 행은 감사와 suppression을 위해
남고 출처 대화가 아니라 해시와 범위가 제한된 메타데이터만 포함합니다. 출처 턴은 별도
대화 보존을 따르며 배포는 집계 메트릭 보존 후 최종 행을 보관할 수 있습니다.

## 검토 surfaces and metrics

`GET /automation-blueprints`는 근거, 비용, 범위, 도구, 격리, 확신도, 만료, 상태를
읽기 전용 카드로 반환하며 검토/materialize 컨트롤이 없습니다. 별도 ChatOps 경로 factory가 injected
principal authorizer 뒤에서 수용/거부 및 materialize를 제공합니다.

메트릭은 proposed, accepted, rejected, 만료된, materialized, 후보 정밀도, acceptance 비율,
거절 사유, actual realized 사용량을 보고합니다. 사용량은 materialized 후보의 scheduled
occurrence가 관찰된 뒤에만 증가합니다.

## 실패 행동

- Below-threshold, mixed-scope, unstable, 해결되지 않은, authority-drift 그룹은 아무것도 만들지 않습니다.
- Scheduled 실행과 검토 대화는 suggestion으로 recurse하지 않습니다.
- 승인되지 않은 또는 self-review는 상태 변경 전에 실패합니다.
- 후보는 accepted 검토와 명시적 구체화 전에 작업을 만들지 않습니다.
- 중복 구체화는 기존 후보와 작업을 반환합니다.

## 검증

커버리지는 recurrence, dedup, 범위, 결과 stability, 스케줄러 veto, 재귀, 주입,
suppression/new 근거, 권한 확인, no-self-review, 만료, 텍스트 한계치, 멱등적 구체화,
정확한 시간대 및 페이로드 고정, 예약 필드 차단, PostgreSQL codec/CAS, 검토 API,
콘솔 디코딩, metrics를 포함합니다.

## 관련 문서

| To learn about | 읽기 |
|----------------|------|
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/decisioning/automation-blueprints.md) |
| 스케줄러 실행과 격리 | [프로세스 자동화](process-automation-ko.md) |
| Console 및 ChatOps 경계 | [Operator Console](../interfaces/operator-console-ko.md) |
| Post-turn 제안 충족 여부 | [Post-turn Improvement 검토](post-turn-improvement-review-ko.md) |
