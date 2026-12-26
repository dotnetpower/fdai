---
title: Operator Console - Incident Roster and Fix History
translation_of: operator-console-incident-roster.md
translation_source_sha: 185b33ffc30c74aa0ff53b92b577d1f687266afa
translation_revised: 2026-12-26
---

# Operator Console - 인시던트 명단 and Fix 이력

> [operator-console-ko.md](operator-console-ko.md) 섹션 13.5에서 분리한 focused 소유자 문서입니다.

### 13.5 인시던트 목록 및 교정 이력

얇은 SPA는 일급 **실시간 > 인시던트** 패널을 제공합니다. 이 패널은
인시던트 대응을 위한 목록 중심 진입점입니다. 운영자는 상관관계 id를 미리
알지 못해도 활성 또는 해결된 인시던트를 찾고, 하나를 선택하여 교정 이력을
확인할 수 있습니다. 기존 감사 및 추적 패널은 각각 레코드 수준과 엔드투엔드
상세 분석 표면으로 유지됩니다.

제한된 의미 맥락은 최신 턴부터 거슬러 올라가며 예산을 배정한 뒤 시간순으로 복원합니다.
이전의 긴 답변 때문에 서버가 결속한 최신 Incident 식별자나 운영자의 최신 정정이 사라지지
않습니다. 맥락은 읽기 또는 실행 권한을 부여하지 않습니다.

API 계약은 다음과 같습니다.

| 경로 | 목적 |
|-------|------|
| `GET /incidents?status=active|resolved|all&limit=<n>&cursor=<opaque>` | 최근 활동 순으로 인시던트 요약을 반환합니다. |
| `POST /incidents/{correlation_id}/interventions` | 관리 리소스 실행 권한 없이 인증된 정확한 상태의 Incident 개입 요청 하나를 대기열에 넣습니다. |
| `GET /audit?correlation_id=<id>&limit=<n>&cursor=<opaque>` | 선택한 인시던트의 추가 전용 이력을 반환합니다. |
| `GET /audit/{correlation_id}/trace` | 순서가 지정된 연관 감사 활동과 기록된 파이프라인 단계를 재구성합니다. |
| `POST /chat/stream` | 레코드를 생성하지 않고 자연어에서 타입이 지정된 인시던트 초안을 만들며, Console은 이를 근거 없는 답변이나 실패가 아니라 검토용 초안으로 표시합니다. |
| `POST /chat/action/confirm` | 타입이 지정된 인시던트 생성 요청을 다시 검증하고 영속 대기열에 넣습니다. |

목록과 모든 인시던트 건수는 규칙 위반으로 열린 인시던트를 제외하되, 운영자가 작업한 기록은 포함합니다.
링크나 식별자 검색으로는 제외된 기록도 열 수 있습니다. Console의 `POST
/api/v1/operations/alerts/decision`은 열린 알림에 대한 사람의 판단을 기록합니다. `promote`는 알림을
인시던트로, `expected`는 정상 작업으로 확인 처리합니다. Core는 다음 점검에서 승격된 알림을 읽어 감사 체인에
인시던트 하나를 엽니다. 이미 열린 인시던트가 있는 알림에는 새 인시던트를 만들지 않습니다. 두 판단 모두 검증된 운영자, 사유, 열린 알림이 필요하며 관리 대상 리소스를 변경하지 않습니다.

목록 조회는 읽기 전용으로 유지됩니다. 인증된 상세 패널에서는 범위가 제한된 개입 요청을
제출할 수 있지만 관리 리소스에 대한 실행은 할 수 없습니다. 서버는 정본 `incident.open`
기록에 `resource:` 상관관계 키가 정확히 하나 있을 때만 비가역 `target_ref`를 제공합니다.
이 규칙은 열린 행이 표시 이력 범위를 벗어난 뒤에도 적용됩니다. 리소스 키가 없거나,
형식이 잘못되었거나, 너무 길거나, 여러 대상을 가리키면 개입 기능을 사용할 수 없습니다.
Operator API는 요청을 영속적으로 수락하기 전에 정확한 수명 주기 상태를 다시 확인합니다.
Core는 요청을 적용하기 전에 정본 Incident에서 같은 대상 다이제스트를 독립적으로 다시
계산합니다.
Operator 수명 주기는 재시도 가능한 개입 보낼 편지함 작업자를 소유하며, 해당 작업자가 중지되면 준비 상태를 false로 유지합니다.
허용 목록에 등록된 논리 요청 토픽은 물리 전송 계층을 통해 다중화되며 Core 런타임 토픽 집합에 등록됩니다.
Core는 등록된 논리 토픽을 그 기본 다중화 전송으로만 읽고 쓰며, 격리된 보조 전송은 이 토픽을 전달하지 않습니다.
교차 서비스 테스트는 Operator가 다중화하는 모든 토픽이 이 집합에 등록되어 있는지 확인하며, 전용 Job이 자체 전송으로 게시하는 토픽만 예외로 둡니다.
Core는 정본 Incident 레지스트리로 consumer를 감독하며, 게재 또는 적용이 대기 중이면 HTTP 수락을 최종 상태로 보지 않습니다.
HTTP `202` 이후 Console은 일치하는 `incident.intervention-applied` 기록이 나타날 때까지
선택한 감사 이력을 제한된 횟수로 다시 조회합니다. 기록을 확인하면 페이지를 새로 고치지
않고 목록과 타임라인을 갱신하며, 대기열 등록 상태와 적용 상태를 구분합니다.
`operator_guidance`의 경우 Core는 영속 적용을 완료한 뒤에만
`incident.operator_guidance.v1` 이벤트를 Huginn을 통해 다시 유입합니다. 이 이벤트는
`incident_correlation: none`과 `execution_authority: false`를 유지합니다. Saga는
`object.event`에서 이 이벤트 유형만 받아 담당 감사 기록을 남기고, Forseti는 이를
판단 대상에서 제외하므로 지침이 ActionRun이나 HIL 요청을 만들 수 없습니다. 에이전트
유입이 Core 적용 뒤에 실패하더라도 요청에서 파생한 안정적인 멱등성 키로 안전하게
재전달할 수 있습니다.

인시던트 생성은 의미 기반 초안과 타입이 지정된 확인 경로를 사용하며 목록 패널에 생성
버튼을 추가하지 않습니다. 이 요청은 관리 리소스 ActionType이 아니라 컨트롤 플레인
레코드 작업이므로 shadow에서 적용 모드로 승격할 필요가 없고 Thor를 호출하지 않습니다.
인식된 인시던트 열기 요청은 다음 순서로 처리됩니다.

1. 의미 기반 판정은 심각도 하나와 대상 하나를 가진 완전한 `incident_create` 의도를
   요구한 뒤 10분 만료 시각이 있는 권한 없는 초안을 반환합니다. 이 시점에는
   인시던트가 없습니다.
2. 확인 요청은 `action_type`, 인자, `session_id`, 초안 멱등성 키만 보냅니다.
   Operator는 principal이 소유한 원본 변환 결과를 다시 읽고 만료되거나 변경된 초안을
   차단합니다.
3. Operator는 영속 수락 후 HTTP `202`를 반환하고 전용 논리 토픽에 버전이 지정된
   `IncidentCreationRequest`를 게시합니다. Core는 요청을 검증하고 감사되는 인시던트
   하나를 생성하거나 재사용합니다. HTTP 응답이 아니라 `/incidents` 변환 결과가
   완료를 입증합니다.

대기 중인 제안의 `session_id`와 멱등성 키는 200자로 제한됩니다. 너무 긴 값은 자르지
않고 차단하므로 서로 다른 식별자가 같은 확인으로 합쳐지지 않습니다. 운영 환경에서는
제안을 PostgreSQL에 저장하고 원자적으로 소비하므로 확인 요청이 다른 복제본에 도착해도
처리할 수 있습니다. 저장된 초안에는 원본 운영자 문장이 아니라 의미 기반 입력
다이제스트가 포함됩니다.
Core는 대상과 변경 불가능한 원본 요청을 함께 사용해 인시던트 신원을 만듭니다. 같은 확인
요청이 재전달되면 동일한 인시던트를 재사용하지만, 같은 리소스에 대해 나중에 확인한 요청은
별도의 인시던트 에피소드를 생성할 수 있습니다.

Rust 인시던트 목록은 PostgreSQL에서 조회 결과를 가져오지 못하면 빈 목록 대신 HTTP `503`과
`not-measured`를 반환합니다. Console이 인시던트 생성 요청을 Operator에 직접 전달하는 경우,
유효한 인시던트 ID가 포함된 명시적 생성 응답이나 저장된 기존 요청을 확인하는 응답만 성공으로
처리합니다. 연결 오류, HTTP `202`, 불완전한 성공 응답으로는 생성 여부를 확인할 수 없습니다.
Console은 이러한 응답을 받은 뒤 별도의 데이터베이스 쓰기로 재시도하지 않습니다.

Console이 데이터베이스에 직접 쓰는 경로에서 `idempotency_key`가 없으면, 요청이 같은
밀리초에 도착해도 각각 새 인시던트 생성으로 처리합니다. 변경하지 않은 요청을 재시도할 때
인시던트를 추가로 만들지 않으려면, 같은 인증된 운영자 계정으로 동일한 키를 보내세요.

누락된 값은 `incident_details_required`, 취소는
`incident_creation_cancelled`를 반환합니다. 관련 없는 액션 명령은 기존
Bragi-to-Huginn 타입이 지정된 제안 경로를 계속 사용합니다. 허용 목록에 포함된 에이전트는
member-event 근거와 사유를 제공해 같은 built-in 작업 흐름을 사용하지만,
운영자를 impersonate하거나 인시던트 레지스트리를 우회하지 않습니다.

동일한 인증된 경로는 exact 수명 주기 명령 grammar만 받으며 free-form 상태
산문을 추측하지 않습니다.

- `transition incident <uuid> to <state>` 또는
  `incident <uuid> 상태 <state>으로 변경`
- `assign incident <uuid> to <oid>` 또는
  `incident <uuid> 담당자 <oid> 지정`

둘 다 nonblank 대화 `session_id`, 기여자 기능, 레지스트리의 저장된
expected-state 검사가 필요합니다. Illegal 간선, 알 수 없음 id, cross-replica 충돌은
정본 인시던트를 변경하지 않고 `incident_lifecycle_rejected`를 반환합니다.

`correlation_id`는 근거를 연결하는 조사 키이며 그 자체로 인시던트 수명 주기
기록이 존재한다는 증거가 아닙니다. Incident 명단, 주의 스트림, 결과 cohort에는 정본
`incident.open` 감사 항목이 존재하는 상관관계만 포함합니다. Incident 수명 주기에 들어오지
않은 운영 상관관계는 범위가 제한된 각 근거 reader를 통해 Audit, Trace, RCA에서 계속 볼 수 있으며
temporal Incident 변환 결과 행을 사용하지 않습니다. Temporal 변환 결과는 정본
Incident ID, 표시 번호, 열린 시각, 최신 수명 주기 상태, 선택적 ticket ID를 표시용 이력
100건과 별도로 영속하므로 오래된 열기 항목이 이력 범위 밖으로 밀려나도 실제 Incident의
identity가 사라지지 않습니다.

Rust 정본 인시던트 소비자는 브로커 스트림, 토픽, 파티션별 체크포인트를 PostgreSQL에 저장합니다.
처음 시작할 때는 기존과 같이 스트림의 현재 끝에서 시작합니다. 재시작하면 저장된 위치를 사용하며,
Saga가 정본 이벤트를 기록했거나 현재 조회 모델에서 같은 인시던트가 이미 열렸음을 확인한 경우에만
다음 위치로 이동합니다. PostgreSQL을 사용할 수 없거나 체크포인트가 Kafka의 보존 범위를 벗어나면
이벤트를 건너뛰지 않습니다. 체크포인트는 권한을 부여하지 않으며 다른 이벤트의 소비 방식도
바꾸지 않습니다.

변환 결과는 최상위 상관관계가 없는 행의 `event_id`가 이미 알려진 상관관계와 같거나
명시적인 Incident 수명 주기 링크가 정확히 하나의 상관관계로 확인될 때만 해당 행을 연결할
수 있습니다. 모호한 행은 연결하지 않으며 읽기 모델은 리소스 이름으로 연관 관계를 만들지
않습니다. 보류 중인 HIL 항목은 서버가 소유한 보류 기록에서 룰 심각도와 범주를 복원할 수
있지만 추가 전용 감사 행은 다시 쓰지 않습니다. 정본 수명 주기 상태를 권위 있게 사용하며,
교정이 거부, abstain 또는 실패했다는 사실만으로 기반 Incident가 해결되었다고 표시하지
않습니다.
로컬 Operator API 감사 고정본은 명시적인 샘플 출처 이력을 가지며 감사, 추적,
에이전트 활동에서 계속 볼 수 있습니다. Operational 인시던트 명단에서는 제외되므로
정상 또는 within-threshold 모니터링 샘플이 열린 인시던트처럼 보이지 않습니다.

각 인시던트 요약은 기록된 `producer_principal`, 정본 액션 소유자, 단계
소유권에서 서버 측으로 도출한 `involved_agents`를 포함합니다. 에이전트 표면은
이 영속 인시던트 스냅샷을 먼저 hydrate한 다음 더 새로운 `/agents/stream` 단계
delta를 적용합니다. 따라서 새 탭도 Incidents와 일치하면서 실제 운영 단계 전이를
유지합니다.

요약 제목도 서버가 소유합니다. 변환 결과는 먼저 명시적으로 기록된 `title`,
`summary` 또는 룰 ID를 사용합니다. 이 필드가 없으면 기록된 `signal:` 및
`resource:` 상관관계 키에서 길이가 제한된 대상을 만듭니다. Azure 리소스 ID는
리소스 타입과 마지막 리소스 이름만 제공하므로 전체 경로를 노출하지 않고도 목록에
`storage-example: Resource inventory changed` 같은 대상을 표시할 수
있습니다. 상관관계 키도 기록되지 않았다면 각 항목과 그 감사 봉투 `payload`를 차례로
읽어 기록된 운영 대상과 사유로 `recorded_subject`를 구성하므로, 관리된 abstain은
`checkout: No response rule matches`처럼 읽힙니다. 기록된 대상
근거가 전혀 없는 인시던트만 이벤트 ID로 대체되며 브라우저는 대체 제목을 만들어내지
않습니다.

기계에서 파생한 제목에는 같은 기록 필드에서 만든 선택적 `title_presentation`
메타데이터도 포함됩니다. 폐쇄형 템플릿 종류, 짧은 대상, 대상 종류, 정규 신호 또는 사유,
영문 대체 레이블 및 정리된 기술 참조를 사용하므로 Console은 원시 제목을 해석하거나
기록되지 않은 원인을 주장하지 않고 현재 언어로 운영자가 이해할 수 있는 제목을
렌더링할 수 있습니다. 기록된 제목과 요약은 그대로 유지합니다. 목록은 기술 참조와
인시던트 번호를 보조 식별자로 유지하고, 상세 화면은 운영자가 이해할 수 있는 제목을
접근 가능한 제목으로 사용합니다.

목록이 그 식별자 대체를 표시할 때는 Audit, Trace, RCA, dossier 링크가 해석하는 것과
같은 식별자인 `correlation_id`를 표시합니다. 서버가 소유한 `incident_id`는 목록이
아니라 상세 근거 목록에 남으므로, 운영자가 목록에서 복사한 식별자는 항상 해석됩니다.

#### Azure SRE Agent 선택적 차용

FDAI는 Azure SRE Agent 문서에 나타난 운영자 중심 강점을 차용하되 실행 모델은 차용하지 않습니다.

| 확인한 방식 | FDAI 차용 방식 | 유지하는 경계 |
|-------------|----------------|---------------|
| [풍부한 Incident 카드](https://learn.microsoft.com/azure/sre-agent/incident-platforms#rich-incident-cards) | 운영자가 읽을 수 있는 제목, 설명, 원본 플랫폼과 ID, 심각도, 원본 상태와 시각, 대응 계획 참조, 서버 소유 신뢰 marker가 있는 원본 상세 링크를 표시합니다. `title_source`를 추가하고 식별자 fallback을 대상 제목처럼 표시하는 대신 `제목 사용 불가`로 표시합니다. | 정본 수명 주기 상태를 원본 플랫폼 상태와 분리하고 모든 표시 필드를 기록된 근거로 유지합니다. |
| [조사 thread 및 세션 insight](https://learn.microsoft.com/azure/sre-agent/review-agent-insights) | 근거 참조, 명시적 공백, 평가, 비활성 학습 후보와 함께 범위가 제한된 `initial`, `progress`, `issue`, `success`, `resolved` milestone을 투영합니다. | 대화 transcript는 근거가 아닙니다. 자체 평가가 아니라 독립적 효과 검증이 복구를 종결하거나 학습을 승격합니다. |
| [대응 계획](https://learn.microsoft.com/azure/sre-agent/response-plan) | 활성화 전에 과거 일치 항목을 미리 보고, 계획 개정을 고정하고, 활성 상태를 노출하며, 명시적 cooldown 및 중복 제거 키에 따라 반복 경보를 병합합니다. | 계획은 조사만 라우팅합니다. 형식화된 `ActionType`, 위험, 승인, 실행자, 롤백, 감사 게이트가 모든 상태 변경을 계속 결정합니다. |
| [Incident 가치 추적](https://learn.microsoft.com/azure/sre-agent/track-incident-value) | 정확한 구간, 분모, Incident drill-down과 함께 에이전트 완화, 에이전트 지원, 사람 완화, 대기, 완화 시간 cohort를 측정합니다. | 권위 있는 종결 상태와 독립적으로 검증된 결과 근거가 없으면 집계 결과도 성공을 주장하지 않습니다. |

> FDAI는 Azure SRE Agent 실행 모드의 임의 Azure CLI 쓰기, 기본 자율 대응 계획 또는 permission-as-authority 동작을 차용하지 않습니다. 7가지 보호 장치와 분리된 판단자, 승인자, 실행자, 관찰자, 감사자 역할이 계속 권위 있습니다.

누락된 상관관계는 누락 상태로 유지합니다. 변환 결과는 빈 값과 과거의 `None` 또는
`null` 문자열 sentinel을 결측으로 처리하므로 관련 없는 audit-only 행이 synthetic 인시던트를
구성하지 않습니다. 정본 수명 주기에 비어 있지 않은 Incident ID와 `incident.open`이 기록된 뒤에만
상관관계 그룹을 temporal Incident 저장소에 포함합니다. 플랫폼 유지 관리를 포함한 일반 감사
트래픽은 Incident 변환 결과 행을 만들거나 명단 및 결과 분모에 들어가지 않고 Audit, Trace, RCA,
Agent 활동에서 계속 볼 수 있습니다.

cohort 패널은 자신의 상한을 공개합니다. 변환 결과는 500건 측정 상한 이전에 스냅샷이 일치시킨
인시던트 수인 `matched_total`을 보고하므로 패널은 `일치 1557건 중 500건`과 측정하지 않은 일치
인시던트 수를 함께 알릴 수 있습니다. 호출자가 관측할 수 없으면 `matched_total`은 null이며, 그때
패널은 나머지를 추정하지 않고 측정된 수만 보고합니다. 관측 구간은 선택한 측정 구간이 아니라 그
제한된 표본의 활동 구간으로 표기합니다. 독립적으로 검증된 결과가 없는 완화 시간 중앙값은 빈 값이
아니라 그 사유와 함께 사용 불가로 렌더링됩니다.

목록은 요약만 반환하며 모든 감사 행을 포함하지 않습니다. 커서가 각 서버
페이지의 범위를 제한합니다. 항목을 선택하면 별도의 필터링된 GET으로 이력을
가져옵니다. 모든 경로는 읽기 담당 게이트를 적용하고 변경 동사에 `405`를
반환합니다. 패널은 감사 및 추적 링크를 제공하지만 execute, approve, 롤백
버튼은 제공하지 않습니다. 이러한 작업은 교정 PR 및 ChatOps에 유지됩니다.

인시던트 생성, 각 합법적 상태 변경, 요청된 명단 요약은 A2 운영 알림 대상입니다.
재전송된 열림과 같은 상태 전이는 두 번 알리지 않습니다. 수명 주기 메시지는
인시던트 id, 심각도, 정규화된 상태를 포함하지만 자유 형식 사유 텍스트와 리소스
상관관계 키는 제외합니다. 명단 알림은 20개 id로 제한되고 전체
`/incidents` 화면으로 연결됩니다. Event별 `audit_id`는 채널 멱등성이 이후
전이를 누락시키지 않도록 합니다. 영속 sent 체크포인트와 시작 재생은
비정상 종료로 놓친 알림을 재시도합니다. 전달 전에 복제본은 범위가 제한된 임차 기간이 있는 atomic
점유 토큰을 경쟁하며 하나만 전송합니다. 해당 토큰만 notice를 sent로 표시하거나
실패 후 release할 수 있습니다. 해결되지 않은 채널은 HIL 에스컬레이션 싱크로 대체 경로합니다.

인시던트 경보 구독은 [channels-and-notifications-ko.md](channels-and-notifications-ko.md)의
channel-as-audience 계약을 따릅니다. 설정된 A2 operations 채널 구성원이
열림, 전이, 명단, SLA-breach notice를 지속적으로 받는 대상을 결정합니다.
Console은 per-user direct-message 구독을 만들지 않습니다. 배정과 외부
티켓 연결은 인증된 write-direction 채팅/도구 연산으로 유지되고 감사
이력에 표시됩니다. 읽기 전용 명단은 연결된 `ticket_id`를 표시합니다.

인시던트 현재 상황 변환은 A2 운영 알림 전달과 A1 사람 승인 전달을 분리합니다. 가장 최근의 실패한
`notification.route` 또는 `notification.escalation` 기록은 알림 전달 실패의 근거가 될 수 있습니다.
기록된 `hil.request.dispatch_unavailable` 또는 `hil.request.dispatch_failed`는 보류된 승인 요청이 승인
채널로 전달되지 않았다는 사실만 나타내며 A2 operations 채널을 사용할 수 없다는 뜻이 아닙니다.
Console은 사람 입력 필요 상태를 유지하고 승인 화면 및 설정 > 통합으로 연결하며, 감사 이벤트를 현재
어댑터 상태가 아닌 과거 전달 근거로 취급합니다. 위생 처리된 현재 통합 준비 상태는 런타임 설정 변환이
계속 소유합니다.

목록은 선택적이고 범위가 제한된 `q`, 정본 `vertical` 및 `severity` 필터를 허용하며 감사 경로는 `mode`,
`tier`, `action`, `outcome`, `vertical`, 범위가 제한된 `window=<n>d` 필터를 커서
페이지 나누기 전에 서버에서 적용합니다. 따라서 분석 deep 링크는 브라우저 첫 페이지만
필터하지 않고 전체 filtered 결과 집합을 검색합니다. `severity`는 `critical`, `high`,
`medium`, `low`, `unknown`을 허용하며, 변환 결과가 `sev1`~`sev4`를 이 정본 값으로 묶고
브라우저에서는 절대 필터하지 않습니다. 콘솔은 두 필터를 전체 선택 항목과 해제 동작이 있는
select 컨트롤로 제공하므로 deep 링크로 들어온 필터를 URL을 편집하지 않고 제거할 수 있습니다.
검색은 정규화된 질의를 공백 기준 literal token으로 나누고, 표시 대상이 될 수 있는 범위가 제한된
기록 근거에서 모든 token이 나타나야 일치시킵니다. 대상 필드는 상관관계 및 이벤트 식별자, 제목,
요약, 룰 참조, 상관관계 키, 리소스 ID 또는 타입, 사유, 단계 및 감사 봉투 payload의 해당 필드입니다.
SQL wildcard 의미를 적용하거나 임의 payload 필드를 검색하지 않습니다. 검색, 상태, 버티컬, 심각도는
커서 identity와 같은 snapshot 결과 cohort에 포함되므로 필터 하나만 바꿔도 stale 커서가 무효화되고
페이지와 측정 모집단을 섞지 않습니다.

개요 감사 KPI는 in-memory와 Postgres 읽기 모델 모두에서 가장 최근 감사 행
500개를 집계합니다. `GET /kpi`는 이 변경할 수 없는 샘플을 inclusive `from_seq`와
`through_seq` 경계, `row_count`, `limit`를 포함하는 `audit_sample`로 반환합니다.
개요에서 감사로 이동하는 모든 링크는 이 경계를 전달하며 `GET /audit`는
dimension 필터와 커서 페이지 나누기 전에 `from_seq`와 `through_seq`를 적용합니다.
따라서 더 최신 행이 추가된 후에도 운영자는 표시된 개수 또는 ratio를 만든 동일한
추가 전용 샘플을 열거할 수 있습니다. `hil_pending`은 별도의 현재 큐 변환 결과로
유지되며 감사 샘플에 포함되지 않습니다. Tier 키와 계층 필터는 lowercase 정본
값 (`t0`, `t1`, `t2`)를 사용합니다.

SPA는 인시던트 목록을 선택 버튼의 의미 목록으로 렌더링합니다. 선택된 버튼은
`aria-pressed`를 노출하며 모든 버튼은 `aria-controls`로 인시던트 상세 지역을
가리킵니다. 알 수 없는 top-level URL은
정본 `/overview`로 replace되므로 같은 화면이 typo 경로 아래 여러 대화
캐시를 만들지 않습니다.

명시된 child-view 및 개체 식별자는 실패 시 차단으로 처리합니다. URL이 알 수 없는
작업 흐름, ObjectType, LinkType, ActionType, 에이전트, 감사 항목, 아키텍처 화면 또는
리소스, 인시던트 상관관계, 승격 사유, IAM 탭, 실제 운영 이벤트를 지정하면 콘솔은
요청 값을 보존하고 유효한 복구 링크가 있는 사용 불가 또는 waiting 상태를 렌더링합니다.
첫 행, 기본값 작업 흐름, 기본값 화면 또는 다른 개체의 근거로 대체하지 않습니다.
명시적 식별자가 없는 URL에서만 문서화된 기본값을 선택할 수 있습니다.
ActionType 디렉터리 필터는 정본 URL 상태 (`q`, `category`, `trigger`,
`execution`)이며 운영자가 액션을 선택해도 유지됩니다. 따라서 새로 고침, 뒤로 가기,
공유 링크가 같은 목록을 재현합니다.
Blast-radius 조회 초안은 시뮬레이션을 실행하지 않고 `target`, `depth`, `links`를 URL에
기록합니다. `links=none`은 운영자가 유효한 탐색 집합을 선택할 때까지 명시적으로
비어 있는 선택을 보존합니다.
Opaque 개체 식별자는 정본 URL 교체와 중첩 drilldown에서도 byte-for-byte로
유지됩니다. 특히 프로세스 ID는 인코딩만 하고 lowercase 또는 slug 변환하지 않으며,
작업 흐름 단계 링크는 카탈로그 소유권 그룹을 보존합니다. 수동 RCA와 추적 조회는 제출한
상관관계 ID를 먼저 정본 URL에 기록합니다. 입력을 수정하면 이전 응답을 무효화해
다른 식별자 아래 잘못된 근거가 나타나지 않게 합니다.

Write-direction 양식은 변경되지 않은 하나의 운영자 의도에 하나의 멱등성 키를
유지합니다. 따라서 전송 계층 실패 또는 응답 유실 후 재시도는 같은 키를 사용하고,
대상, 매개변수, justification을 바꾸면 키를 교체하며 확인된 성공 후에는 폐기합니다.
Daily briefing 구독 생성은 이 키에서 principal 범위로 한정된 고정된 구독 신원을
파생하고 동일한 재시도에는 기존 기록을 반환합니다. 접근 요청, IAM 역할 요청,
통제된 Python 실행도 같은 규칙을 사용합니다. 문서 배치 업로드는 완료할 때까지 수집,
용도, 저장소 모드, consent, 선택된 파일을 잠그고 경로 unmount 후 새 요청을 발행하지 않습니다.

정본 출처 변경과 derivative 온톨로지 변환 결과는 서로 다른 성공 경계를 가집니다.
Committed 작업 흐름 정의 또는 연결은 즉시 온톨로지 변환 결과가 실패해도 source-store
결과를 반환합니다. PostgreSQL 출처 트랜잭션은 해당 변환 결과 복구 기록을 큐에 추가하므로,
재시도가 committed 생성을 충돌로, committed 삭제를 not found로 잘못 보고하지 않습니다.

에이전트 런타임 상태에도 관찰된 근거가 필요합니다. 에이전트 상태 프레임 또는 영속 인시던트
변환 결과가 작업을 귀속하기 전에는 에이전트, 에이전트 활동, Pantheon이 `unobserved`로 표시합니다.
고정 runtime-binding 지도는 소비자 상태를 증명하지 않습니다. Headless Pantheon은 실제 상태에서
파생한 `agent.runtime-state` 하트비트를 발행하고, Operator API는 실제 운영이며 오류가 아닌 에이전트만 `idle`
또는 `watching`으로 표시합니다. 예약 상태는 스케줄러 변환 결과 전까지 사용 불가입니다.

Capabilities 경로는 `source=static-catalog`, `execution_eligibility=false`인 inert 카탈로그
변환 결과이며 side-effect 등급, 필수 역할, 기본값 모드를 설명합니다. Skills 경로도 `GET /skills`에서 installed 스킬과 통제된 번들 메타데이터, 구성원 순서, 호환성, 충족 여부, 참조, 범위가 제한된 진단만 변환 결과하고 수명 주기 컨트롤을 노출하지 않습니다.
Bragi는 같은 Reader-gated 공개를 사용합니다. 내용 읽기는 trust와 예산을 다시 확인하며
실행 결정은 조립, RBAC, 검증, risk 게이트에 남습니다.
승인된 출처 근거는 `/api/v1/skill-sources` 아래 GET 경로로 제공하지만 현재 SPA Skills
경로는 `/skills`만 읽고 해당 경로를 아직 사용하지 않습니다. 향후 읽기 전용 출처 화면은 browse,
검색, 격리 구역 inspect, 비활성화된 갱신 후보 확인만 수행할 수 있습니다. 후보 승인과
출처 철회는 Approver 및 Owner 자동화를 위한 별도 인증된 게시 경로입니다.
Skills 패널은 수명 주기 컨트롤을 제공하지 않습니다.
[skill-source-management-ko.md](skill-source-management-ko.md)를 참조하세요.

Operational 읽기 표면은 static 점유 대신 페이로드의 출처 이력을 렌더링합니다.
스케줄러 Runs는 원장 `source`와 `durable` 플래그를, LLM 비용은
`latest_occurred_at`을, Settings Models는 생성된 스냅샷 파일 이름과 `as_of`를
표시합니다. 누락된 필드는 사용 불가로 렌더링하거나 계약 decode를 실패시킵니다.
브라우저는 경로 이름, 환경 모드, 구성된 기본값에서 내구성, 최신성,
프로바이더 상태를 추론하지 않습니다.

정확한 개체 조회는 페이지 한도 전에 서버에서 필터링합니다. 따라서 인시던트 상관관계 링크,
감사 항목 링크, Approval 검색은 첫 명단 페이지 밖에서도 false absence 없이 해석됩니다.
Count-only 역할에는 Approval 검색을 적용하지 않아 filtered 합계로 숨겨진 큐 내용을
추론할 수 없게 합니다. Exact Incident 결과는 analytical snapshot이 현재 roster snapshot과
일치할 때만 visible roster에 합칩니다. Concurrent snapshot 변경은 서로 다른 근거 revision을
섞지 않고 사용 불가 상태로 유지합니다. 독립 출처는 격리합니다. 선택적 principal 작업 흐름 변환 결과가
built-in 작업 흐름 카탈로그를 숨기지 않으며, 사용하지 않는 analytics 출처가 다른 허브를 오류
화면으로 교체하지 않습니다. 보고 렌더링과 PDF 실패는 선택된 연산에만 남고 카탈로그나
variable editor를 제거하지 않으며, 경로 변경 후 도착한 download는 폐기합니다.

진단은 프로세스 생존과 인증된 KPI 읽기 경로를 구분합니다. `/healthz` 성공만으로
운영 데이터가 healthy하다고 주장하지 않습니다. 마찬가지로 last-observed 에이전트 프레임은 이력으로
유지하지만 Engaged, Watching, Idle은 에이전트 스트림이 열림일 때만 현재 개수입니다. 인증된 실제 운영 및
에이전트 스트림이 열림일 때만 현재 개수입니다. 캔버스 visualization은 동등한 keyboard 및 screen-reader
리소스 선택자를 제공하고 composite 탭 위젯은 roving 선택과 함께 DOM focus를 이동합니다.


Time-bound 및 집계 근거는 경로가 열린 동안에도 보수적으로 유지됩니다. Approval과
Operator Memory 행은 reload 없이 기록된 TTL 경계를 넘으면 상태가 전환됩니다.
아키텍처는 서버의 스냅샷 최신성 판정을 유지하면서 스냅샷 age를 계속 증가시킵니다.
누락된 계층 측정은 measured zero가 아니라 사용 불가입니다. 범위 충족 여부는
`included` 항목만 집계합니다. Multi-datasource 보고는 모든 출처가 근거 시간을 제공할 때만
집계 시간을 알 수 있고, 그 경우 가장 오래된 출처 시간을 사용합니다. Mixed-currency LLM
비용 그룹은 비가산으로 표시하며 단일 통화 합계로 렌더링하지 않습니다.
범위는 기록된 각 구독 아래에 명시적 모니터링 및 액션 항목을 그룹하며
inherited 권한을 계산하지 않고 각 수준을 아키텍처로 연결합니다.

프로세스 목록도 `source`, nullable `synthetic`, nullable `durable`로 같은 규칙을
따릅니다. 로컬 seeded 런타임은 `synthetic-dev/true/false`, 운영은
`postgres/false/true`를 보고합니다. 프로세스 상태, 저널, dynamic 화면은 서버가 소유한으로
유지되지만 현재 렌더링이 underlying 스냅샷의 생성 또는 저장 방식을 지우지 않습니다.

선택한 인시던트 상세는 요약과 근거 계층을 분리합니다. 교정 타임라인보다 먼저 경보 수명 주기,
에이전트 작업 상태, pending user 입력, 서버가 소유한 인시던트 및 티켓 ID, 처리 결과, 판정,
버티컬, 모드, 시각, 이력 개수를 표시합니다. 간결한 response-routing 섹션은 기록된
심각도, involved 에이전트, 통제된 human-ownership 대응, 자율성 모드 순서로 표시합니다. 누락된
값은 사용 불가로 렌더링하며 브라우저가 영향, 사람, 소유권, 복구를 추론하지 않습니다.
상세는 이력 > Reports의 상관관계 범위 **인시던트 RCA Dossier**로 연결됩니다.

조치 이력은 각 감사 행을 사람이 읽을 수 있는 이벤트로 표시합니다. 먼저 기록된
`summary`, `detail`, `reason` 텍스트를 사용하고, 그다음 기록된 계층 판정을 사용하며, 값이 없으면
알려진 수명 주기, 알림, 사람 승인, 감사 이벤트 종류에 대한 결정론적 템플릿을 사용합니다. 계층
판정은 `rca`, `t1`, `t2`의 `<tier>_outcome`, `<tier>_reason`, `<tier>_cause` 필드를 직접 읽으므로
abstain된 가설은 action kind를 되풀이하지 않고 `근본 원인 분석가 abstained을(를) 기록했습니다:
T2 reasoner abstained.`처럼 읽힙니다. 알려진 약어는 정규화 과정에서 보존되며, 카탈로그 항목이
없는 서버 값은 카탈로그 키가 아니라 정규화된 토큰으로 렌더링됩니다. 담당 에이전트는 기록된
`producer_principal`, Pantheon 행위자 또는 정본 stage-owner 대응에서 가져옵니다.
에이전트가 아닌 런타임은 에이전트로 귀속하지 않고 담당 서비스로 표시합니다. 각 행은
정확한 머신 `action_kind`를 보조 텍스트로 유지하고 기록된 핵심 사실을 최대 5개까지
표시합니다. Incidents에서는 raw 항목 JSON을 생략하며 상관관계 범위 감사 링크가 전체
레코드 화면으로 유지됩니다.

현재 상황 블록은 통제된 대응이 abstain, deny 또는 실패한 가장 최근 기록 사유를 함께 표시합니다.
해당 사유는 판정이나 action kind가 그 중단을 기록한 항목에서 가져옵니다. 콘솔은 그 차단 사유를
인용할 뿐이며 사유 코드를 조치 지시로 번역하지 않고, 중단된 항목이 사유를 기록하지 않았다면 차단
사유 줄을 렌더링하지 않습니다. 담당 에이전트는 변환 결과가 에이전트를 하나 이상 기록했을 때만
링크로 렌더링하므로 대체 표시가 이동 대상이 되지 않습니다.

개요는 자율성 측정이 없거나 malformed여도 모든 필수 분석 섹션을
계속 표시합니다. 섹션을 제거하거나 0으로 추정하지 않고 명시적 사용 불가
상태를 렌더링합니다. 근거가 있으면 성공 표면은 해결 이벤트당 비용,
mixed-model disagreement, 검증기 실패, shadow divergence, 측정 구간,
샘플 크기, 확신도, named 출처를 포함합니다. **이력 > 리포트**는 선언형
reporting 카탈로그와 서버가 소유한 위젯 근거를 렌더링합니다.
Synthetic 측정은 분석 형태를 설명할 수 있지만 operational 상태를 결정하거나,
attention 개수를 늘리거나, failed-guard drilldown을 만들 수 없습니다. 개요와
컨트롤 Assurance는 synthetic 가드를 operational 자세에서 알 수 없음으로 처리하면서
출처, 구간, 샘플 크기, 확신도, 출처 시각을 계속 표시합니다. 이벤트가
0건인 영역은 해결률을 0%로 추정하지 않고 사용 불가로 렌더링합니다. 개요는 필수
감사 KPI와 독립적인 선택적 비용, 승격, 자율성 변환 결과를 동시에 불러오며,
문서화된 사용 불가 상태만 해당 선택적 변환 결과를 degrade합니다. 분석 탭과
비교 링크는 현재 조회를 보존합니다. 실패 가드와 T2 leading indicator는 정본
`guard`, `indicator` 필터를 추가하며 알 수 없는 필터 값은 다른 행을 선택하지 않고
사용 불가로 렌더링합니다.

계약 규칙 (`console/src/routes/view-contract.test.ts` 가 강제):

- **스냅샷을 publish하는 모든 경로는 `purpose` 와 `glossary` 를 반드시
  선언**하며, 공유 카탈로그 `console/src/deck/glossary.ts` 에서 조합해 한
  용어가 모든 화면에서 동일한 의미를 갖게 함. 이를 빠뜨린 채 스냅샷을
  publish하는 경로는 빌드를 실패시킴 - under-described 화면이 조용히
  들어올 수 없음.
- **인과 필드는 `records` 에 유지**. `detail`, `summary`, `reason`, `tier`,
  `outcome` 을 투영에서 버리지 않으므로, "왜 시작됐는가" 는 기록된 감사
  서사(그리고 순서대로의 hand-off 체인)를 인용해 답함.
- 서술기는 **screen-agnostic** 체인(causal -> glossary / value-chip ->
  경로 enhancer -> 범용 기록 검색)으로 질문을 해석; 새 화면은
  코드 추가가 아니라 어휘 선언만으로 설명 가능해짐. 오프라인 결정론
  answerer(`console/src/deck/answerer.ts`)와 서버 서술기(`chat.py`)가
  동일한 `purpose`/`glossary` 에 grounding.
- CLI REPL과 실제 운영 cockpit은 동일한 self-describing 스냅샷을 `POST /chat`을
  통해 서버 서술기에 전달합니다. CLI에는 모델 클라이언트, 의도 라우터,
  cloud 자격 증명 흐름 또는 console-tool 구현이 없습니다.

#### 13.5.1 RCA 뷰 (근본 원인 분석)

읽기 전용 SPA는 일급 **이력 > RCA** 패널을 노출합니다. 인시던트
`correlation_id`(보통 인시던트 목록에서 딥링크, `#/rca?correlation=<id>`)가
주어지면, 컨트롤 루프가 이미 감사 원장에 추가한 티어별 근거 근본 원인
가설과 연결된 대응 계획을 렌더링합니다. 인시던트 목록(13.5)과 짝을 이루는
"왜 발생했고, 계획은 무엇이었나" 표면입니다.

API 계약은 단일 GET 경로입니다:

| 경로 | 목적 |
|-------|------|
| `GET /rca?correlation=<id>` | 단일 상관관계 id에 대한 인시던트별 RCA 뷰를 반환. |

상관관계에 감사 행이 없으면 경로는 `404`를 반환합니다. 알 수 없음 상관관계를
정상 빈 RCA dossier로 바꾸지 않습니다. 그렇게 하면 누락된 근거를 완료된
분석처럼 표시하게 되기 때문입니다.

이 투영은 기존 감사 데이터를 조합하며 새로운 진실 원천을 도입하지 않습니다.
컨트롤 루프는 각 가설을 shadow `rca.hypothesis` 감사 항목으로 기록합니다(참조:
[observability-and-detection.md](../rules-and-detection/observability-and-detection.md)
섹션 4). 패널은 상관관계된 감사 행을 읽어 다음을 투영합니다:

- **근본 원인 가설**, 최신순, 각각 `RcaTier`(`t0` 직접 / `t1` 상관 /
  `t2` 추론), 신뢰도, 원인 텍스트, 이유, shadow-vs-enforce 모드,
  그리고 근거 `citations`(`rule` / `event` / `telemetry` / `incident` /
  `change` / `scenario` / `knowledge`) 포함.
- **근거 상태.** 근거 없는 / 기권한 가설(`outcome == "abstained"`,
  `grounded == false`)은 신뢰할 수 있는 원인이 아니라 "근거 부족 -> HIL"로
  명시적으로 표시됩니다.
- 동일한 상관관계 감사 스트림에서 조합한 **대응 계획**: 판정
  (`auto` / `hil` / `deny` / `abstain`), 전달된 작업 종류, 그 모드,
  롤백 참조.
- **구조화된 T1 인과 체인.** T1 가설은 루트/실패 이벤트 ID, 모호성,
  순서가 있는 홉을 포함하는 `causal_chain`을 전달할 수 있습니다. 각 홉은
  원인/효과 이벤트 및 리소스 참조, 선행 시간(초), 관계, 신뢰도를 보존합니다.
  malformed 또는 누락된 체인 데이터는 브라우저에서 부분 재구성하지 않고
  사용할 수 없음으로 렌더링합니다.

리포트 카탈로그는 `incident-rca-dossier`를 포함합니다. 필수
`correlation_id` 변수가 가설, 인용, causal 홉, 대응, 시간 순서 위젯을 단일
인시던트로 한정합니다. 선택적 PDF delivery는 독립 Operator Service가 소유하고 redacted된 서버 소유
report 묶음만 배치하며 기록되지 않은 섹션을 사용 불가로 유지하고 새 RCA를 수행하지 않습니다.
`pdf-report` extra가 없으면 이 format은 제공되지 않습니다.

RCA 가설은 "왜"를 답할 뿐 "실행"하지 않습니다: 실행 자격은 여전히 리스크
게이트 + 검증기에 있습니다. 경로는 읽기 담당 게이트가 적용되고, 변경 동사에는
`405`를 반환하며, 감사 / 추적로의 링크는 제공하지만 실행 / 승인 / 롤백
버튼은 없습니다. 투영은 순수 함수
(`services_rs/operator-service/src/`)이며
`services_rs/operator-service/tests/`로 커버됩니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 근거 | 참고 |
|------|------|------|------|
| Incident 수명 주기, roster 변환 결과 및 Console 보기 | implemented | `services/core-control-plane/src/fdai/core/incident/`; `services/core-control-plane/tests/core/incident/`; `console/src/routes/incidents.tsx`; focused Console incident 테스트 | Incident 상태, 상관관계, 수명 주기, roster, attention, 범위가 제한된 presentation 및 분리된 A1 승인 전달과 A2 알림 전달 상태에 focused 검사가 있습니다. |
| Console 인시던트 생성 | implemented | `fdai_service_contracts.incident_creation`, `semantic_incident_creation.py`, `incident_creation_confirmation.py`, `incident_creation_consumer.py`, 집중 교차 서비스 테스트 | 검증된 초안을 principal 소유 원본과 다시 비교하고 영속 대기열에 넣은 뒤 Core 인시던트 수명 주기가 소비합니다. 이 경로에는 관리 리소스 실행 또는 승격 의존성이 없습니다. |
| 서버 기반 roster 검색 | implemented | `fdai_service_contracts.operator.IncidentQuery`; `fdai_operator_service.postgres_sql.INCIDENT_PAGE_SQL`; `console/src/api-operations-client.ts`; `console/src/routes/incidents.tsx`; focused Operator 및 Console 테스트 | 페이지 나누기 전에 범위가 제한된 기록 대상 근거를 검색하고, 측정은 같은 snapshot과 필터를 사용하며, 커서는 정규화된 검색어를 상태, 버티컬, 심각도와 함께 묶습니다. |
| Projection-first PostgreSQL roster 읽기 | implemented | `operator_incident_projection`, `INCIDENT_PAGE_SQL`, Core 및 Operator service migration, 집중 Operator 및 migration 검사 | 감사 trigger가 최근 행 최대 100개와 영속 정본 Incident identity를 포함하는 temporal correlation version을 유지합니다. 읽기는 `incident.open`이 있는 version만 포함하고 정확한 as-of version을 고른 뒤 필터와 `LIMIT`을 적용해 선택한 history만 펼칩니다. |
| 운영자가 읽을 수 있는 identity 및 단계별 조사 | implemented | `incident_projection.py`; `projection_logic.py`; `postgres.py`; `incidents.tsx`; `incidents.detail-sections.tsx`; `incidents.milestones.ts`; focused Operator 테스트(`31 passed`), Console 테스트(`66 passed`), typecheck, strict mypy, Ruff, Pylance 및 catalog parity | 제목 출처, 신뢰된 원본 context, 계획 미리 보기, 범위가 제한된 근거 milestone, 독립적으로 검증된 결과 cohort를 실행 권한 없이 구현했습니다. |
| 개입 갱신 및 담당 에이전트 인계 | validated | `console/src/routes/incidents.tsx`; `console/src/routes/incidents.intervention.tsx`; `fdai_core_service/incident_intervention_consumer.py`; `fdai/agents/saga.py`; `docs/baselines/incident-intervention-assurance-2026-09-15.json`; 집중 Console E2E 및 Core 에이전트 라우팅 테스트 | 일치하는 적용 감사 기록을 확인하기 전까지 HTTP 수락을 대기열 등록 상태로 유지합니다. 적용된 지침은 Huginn을 통해 다시 유입되어 Saga 감사에 도달하며 ActionRun이나 실행 권한을 만들 수 없습니다. |
| RCA 계약, 변환 결과 및 읽기 전용 경로 | implemented | `services/core-control-plane/src/fdai/core/rca/`; `services/core-control-plane/tests/core/rca/`; `services/operator-service/src/fdai_operator_service/rca_projection.py`; `services/operator-service/tests/test_operator_service_composition.py`; `console/src/routes/rca.test.ts` | 경로는 알 수 없는 상관관계를 구분하고 기록된 가설과 대응 근거를 변환하며 액션 권한을 노출하지 않습니다. |
| RCA 보고 카탈로그 및 데이터 원본 | implemented | `rule-catalog/reports/incident-rca-dossier.yaml`; `services/core-control-plane/src/fdai/core/reporting/datasources/audit_rca.py`; reporting 테스트 | 선언형 dossier와 범위가 제한된 감사 변환 결과가 있습니다. |
| RCA PDF format 및 다운로드 컨트롤 | implemented | `fdai_operator_service/reporting/pdf_format.py`; Operator report 경로; Console Reports 컨트롤; focused PDF 및 경로 테스트 | Opt-in 어댑터는 기존 redacted report 묶음만 렌더링하고 package extra가 없으면 제공되지 않습니다. |
| 관리되는 인증된 런타임 근거 | validated | `docs/baselines/incident-rca-report-assurance-2026-08-15.json`; Console Incident, RCA, Reports 보기; Operator 읽기 경로 | 인증된 Browser Entra가 실행 권한 없이 감사 레코드와 milestone 8개, 인용된 hypothesis 2개, report 묶음, 38809-byte PDF 및 no-RCA 사용 불가 동작을 하나의 검증된 source와 workspace 다이제스트에 연결합니다. |
### 구현 이력

| 날짜 | 상태 | 변경 | 근거 | 남은 작업 |
|------|------|------|------|-----------|
| 2026-09-28 | implemented | 비정규 projection이 계속 커지던 원인 하나를 막았습니다. Kafka 시작 probe가 관리되는 수집 topic을 함께 쓰면 거부된 probe마다 correlation이 `unknown`인 감사 행이 추가되었고, canonical 이전 trigger는 이런 행마다 16 KB 시간 버전을 새로 만들었습니다. 이제 구성 단계에서 해당 probe topic을 거부하며, dev 런타임은 probe를 운영 topic으로 옮겼습니다. | `current change`, `runtime/readiness.py`, `tests/runtime/test_readiness.py`, [#1557](https://github.com/dotnetpower/fdai/issues/1557) 런타임 재조회 | 비정규 correlation이 버전을 만들지 않도록 canonical projection 마이그레이션을 배포합니다. |
| 2026-08-14 | in-progress | 구현 ledger를 도입하고 RCA PDF 주장을 대상 상태로 수정했으며 이전 출처 이력은 재구성하지 않았습니다. | `current change`; 구현 범위 표에 나열된 현재 incident, RCA, reporting, Operator 및 Console 근거입니다. | 선택적 PDF delivery를 구현하고 관리되는 roster-to-RCA 런타임 근거를 보존해야 합니다. |
| 2026-08-14 | in-progress | 현재 Microsoft Learn Azure SRE Agent 지침과 비교하여 풍부한 Incident identity, 단계별 조사, 대응 계획 미리 보기, 근거 기반 결과 분석 방식만 수락했습니다. | `current change`; [선택적 차용 계약](#azure-sre-agent-선택적-차용) 및 구현 범위 표의 현재 Operator/Console 경로입니다. | FDAI 실행 권한을 넓히지 않고 범위가 제한된 운영자 중심 공백 네 가지를 구현하고 검증해야 합니다. |
| 2026-08-14 | implemented | FDAI 권한 경계를 유지하면서 서버 소유 제목 출처, 신뢰된 원본 및 고정 계획 context, 범위가 제한된 감사 milestone, 정확한 drill-down이 있는 같은 스냅샷 결과 cohort를 추가했습니다. | `current change`; `incident_projection.py`, `incidents.detail-sections.tsx` 및 작업 소유 Operator, service-contract, Console, catalog, focused 테스트 경로입니다. Operator `31 passed`, Console `66 passed`, typecheck, strict mypy, Ruff, Pylance 및 catalog parity를 통과했으며 비평 15회 후 Low finding만 남았습니다. | 관리되는 런타임 근거를 별도로 보존해야 합니다. |
| 2026-08-14 | implemented | 다른 분석 또는 실행 경로를 만들지 않고 기존 Incident RCA dossier에 선택적 PDF delivery를 추가했습니다. | `current change`; service-local PDF encoder, package extra, GET-only 경로, Console 컨트롤, 페이지 나누기, escape, source 다이제스트, 사용 불가 섹션, 분석 부재 및 no-network 회귀 검사입니다. | 하나의 exact-revision 인증된 roster-to-RCA-to-report 증적을 보존해야 합니다. |
| 2026-08-14 | implemented | 인증된 Browser assurance에서 발견한 서버 소유 최신순 hypothesis projection에 Console RCA decoder를 맞췄습니다. | `current change`; `api-operations.ts`, `api.test.ts` 및 focused decoder 테스트 13개입니다. | 인증된 roster-to-RCA-to-report 증적을 다시 실행해 보존해야 합니다. |
| 2026-08-15 | validated | 사용 불가 source, plan 및 no-RCA 동작을 보존한 인증된 Incident roster-to-RCA-to-report/PDF 증적을 보존했습니다. | `current change`; `docs/baselines/incident-rca-report-assurance-2026-08-15.json`; source `014974045e70e35c26e489fa238345cf70bc3ca3`에 중앙 검증 receipt가 있습니다. | 범위가 제한된 Incident SRE hardening 및 RCA PDF delivery 구획에 남은 작업이 없습니다. |
| 2026-08-15 | in-progress | 감사 봉투 `payload`를 포함해 기록된 운영 대상과 사유에서 `recorded_subject` 제목을 도출하고, 목록 식별자 fallback이 모든 인시던트 링크가 해석하는 correlation ID를 표시하도록 했습니다. | `current change`; `incident_projection.py`, `incidents.tsx`, `types.ts`, `api-operations.ts` 및 각 focused 테스트입니다. Operator `33 passed`, Console `29 passed`, Ruff, Ruff format 및 strict mypy를 통과했습니다. 로컬 corpus의 상관관계 그룹 1,562개에 변환을 재생한 결과 `identifier_fallback`이 1,007개(64.5%)에서 5개(0.32%)로 줄었고, 남은 5개는 운영과 무관한 `read:sha256:*` 읽기입니다. | 운영과 무관한 상관관계 그룹을 제외하고, 기록된 RCA 및 T1 필드에서 milestone과 다음 단계 문구를 도출하며, cohort 구간과 절단 공개를 바로잡고, 목록 검색과 필터 컨트롤을 추가하고, 약어를 보존하며, 인시던트를 여는 감사 항목에 제목을 기록해야 합니다. |
| 2026-08-15 | in-progress | RCA와 계층 평가를 기록된 outcome, reason, cause로 서술하고, 단계별 다음 단계 옆에 가장 최근 기록된 차단 사유를 드러내며, 약어를 보존하고, 대체 표시를 담당 에이전트 링크로 만들지 않으며, 매핑되지 않은 카탈로그 키를 렌더링하지 않도록 했습니다. | `current change`; `incidents.timeline.ts`, `incidents.overview.ts`, `incidents.tsx`, `incident-clarity.css`, 메시지 카탈로그 2개 및 각 focused 테스트입니다. Console `37 passed`, catalog usage `3 passed`, typecheck 및 번역 신선도를 통과했습니다. | 운영과 무관한 상관관계 그룹을 제외하고, cohort 구간과 절단 공개를 바로잡고, 목록 검색과 필터 컨트롤을 추가하며, 인시던트를 여는 감사 항목에 제목을 기록해야 합니다. |
| 2026-08-15 | in-progress | 모든 행이 플랫폼 유지 관리인 상관관계 그룹을 제외하고, `matched_total` 측정 공개를 추가하고, 관측 구간 표기를 바로잡았으며, 측정할 수 없는 완화 시간이 그 사유를 밝히도록 했습니다. | `current change`; `postgres_sql.py`, `postgres.py`, `incident_projection.py`, `api-operations.ts`, `types.ts`, `incidents.detail-sections.tsx`, 메시지 카탈로그 2개 및 각 focused 테스트입니다. Operator `286 passed, 1 skipped`, Console `53 passed`, typecheck, Ruff, Ruff format 및 strict mypy를 통과했습니다. 갱신된 page SQL을 로컬 corpus에 실행한 결과 그룹 1,562개 중 1,557개를 선택하고 유지 관리 그룹 5개를 정확히 제외했습니다. | 목록 검색과 필터 컨트롤을 추가하고, 인시던트를 여는 감사 항목에 제목을 기록해야 합니다. |
| 2026-08-15 | in-progress | 커서에 연결된 서버측 `severity` 필터를 추가하고 버티컬과 심각도를 해제 가능한 목록 컨트롤로 노출했습니다. | `current change`; `operator.py`, `routes.py`, `postgres_sql.py`, `postgres.py`, `api-operations-client.ts`, `incidents.tsx`, `incident-clarity.css`, 메시지 카탈로그 2개 및 focused 테스트입니다. Operator와 contracts `383 passed, 1 skipped`, Console `55 passed`입니다. 로컬 corpus에 필터를 실행한 결과 그룹 1,557개 중 low 380개, critical 19개, unknown 1,004개를 반환했습니다. | 인시던트를 여는 감사 항목에 제목을 기록해야 합니다. 자유 텍스트 목록 검색은 구체화된 대상이 서버측 필터를 사실에 맞게 만들기 전까지 사용 불가로 둘니다. |
| 2026-08-15 | implemented | 남은 `identifier_fallback`이 그룹 1,562개 중 5개이고 기록된 인시던트가 모두 `correlation_subject`로 해석됨을 측정한 뒤 인시던트 대상 및 결과 분석 구획을 마무리했습니다. | `current change`; 로컬 corpus 최종 재생 결과는 `recorded_subject` 1,001개, `rule_id` 551개, `correlation_subject` 5개, `identifier_fallback` 5개입니다. fallback 5개는 이미 목록에서 제외된 운영 무관 `read:sha256:*` 읽기입니다. | 자유 텍스트 목록 검색은 구체화된 대상이 생길 때까지 의도적으로 사용 불가로 남습니다. |
| 2026-08-17 | implemented | 기록된 Incident 수명주기 상태를 roster 계약이 허용하는 세 가지 상태로 매핑하고 그 출처를 `incident_lifecycle`로 표기해, `triaging`이나 `mitigated` Incident 때문에 Console이 페이지 전체를 거부하지 않도록 했습니다. | `current change`; `incident_projection.py`; 5개 상태 focused projection 테스트; Operator `358 passed, 1 skipped`; 매핑을 되돌리면 모든 정본 상태에서 해당 테스트가 실패합니다. | 인증된 로컬 Console에서 복구된 roster 렌더링을 확인합니다. |
| 2026-08-17 | validated | 인증된 로컬 Console에서 Incidents가 다시 로드되는 것을 확인했습니다. `triaging`이나 `mitigated` 상태가 유발하던 페이지 전체 거부 대신, 매칭된 1,573건 중 500건에 대한 결과 코호트가 렌더링됩니다. | `current change`; 커밋 `61e826092`를 실행하는 로컬 Operator API를 대상으로 한 `/incidents`의 인증된 Browser Entra 세션; 기록된 코퍼스에는 이전에 페이지를 실패시키던 `triaging`과 `mitigated` 수명주기 상태가 포함되어 있습니다. | roster 수명주기 상태 계약에 남은 작업은 없습니다. |
| 2026-08-17 | implemented | 표시 대상을 구성하는 범위가 제한된 기록 근거에 서버 기반 Incident roster 검색을 추가하고 페이지 나누기와 같은 snapshot 분석에 정확한 필터 identity를 유지했습니다. | `current change`; 공유 query 계약, Operator 경로와 PostgreSQL 변환 결과, Console client와 경로, 메시지 catalog, focused Operator 및 Console 테스트입니다. | 이슈 #120의 구현 작업은 남지 않았으며 인증된 browser assurance는 더 넓은 Console campaign에서 계속 다룹니다. |
| 2026-08-19 | implemented | 전체 이력을 group하던 Incident 조회를 audit-triggered temporal projection으로 교체했습니다. Page 조회는 audit snapshot을 고정하고 correlation별 version 하나를 선택해 상태, 검색, 버티컬, 심각도 필터와 요청 page bound를 적용한 다음 선택한 version의 범위가 제한된 history만 펼칩니다. | `current change`, [이슈 #169](https://github.com/dotnetpower/fdai/issues/169), local PostgreSQL proof에서 concurrent `resolved` update 뒤에도 두 번째 page는 snapshot 당시 `open`을 유지하고 current page는 `resolved`를 보고함, Operator PostgreSQL 및 service-migration suite 117개 통과 | 보호된 workflow로 두 service migration을 적용하고 deployed `GET /incidents` latency 검사를 보존합니다. |
| 2026-08-20 | implemented | 모든 과거 감사 행을 재생하는 대신 고유 상관관계마다 migration snapshot version 하나를 만들어 초기 변환 결과 설정 비용을 제한했습니다. 이후 감사 insert는 계속 trigger를 통해 temporal version을 닫고 추가합니다. | `current change`; `20260819_core_incident_projection.py`; focused service-migration 회귀 검사; 보호된 run `32353562581`이 Terraform apply 전에 제한되지 않은 과거 이력 재생을 드러냈습니다. | 수정된 Core migration을 보호된 workflow로 적용하고 deployed `GET /incidents` latency 검사를 보존합니다. |
| 2026-08-20 | implemented | 남아 있던 상관관계별 초기화 과정을 하나의 set-based snapshot 집계로 교체했습니다. Event 및 incident anchor, 정규화된 상관관계, 수명 주기 상태, 검색 근거, 플랫폼 제외 및 최신 이력 100개를 이제 하나의 group 문장에서 도출하며 이후 insert는 같은 temporal trigger 경로를 유지합니다. | `current change`; `20260819_core_incident_projection.py`; focused migration 계약; 일회용 PostgreSQL에서 상관관계 10,000개에 속한 감사 행 50,000개를 1.207초에 적용하고 이후 temporal transition을 보존함; 보호된 run `32357855293`이 전체 감사 반복 scan이 여전히 20분 migration deadline을 초과함을 입증했습니다. | Set-based Core migration을 보호된 workflow로 적용하고 deployed `GET /incidents` latency 검사를 보존합니다. |
| 2026-08-25 | implemented | 정본 `incident.open` 근거가 있는 상관관계만 Incident 명단, 주의 스트림, 결과 분모에 포함하고 audit-only 운영 상관관계는 Audit, Trace, RCA에 유지했습니다. 영속 identity와 수명 주기 필드는 더 이상 표시용 이력 100건 범위에 의존하지 않습니다. | `current change`; 정본 Core projection migration, Operator query와 summary 변환 결과, 집중 단위 테스트 및 일회용 PostgreSQL 통합 테스트. | Operator reader를 rollout하기 전에 Core migration을 적용한 다음 인증된 로컬 명단 관찰을 보존합니다. |
| 2026-08-25 | implemented | 인시던트 현재 상황 변환에서 기록된 A1 승인 요청 전달 실패를 A2 운영 알림 라우팅과 분리했습니다. Console은 필요한 사람 입력을 유지하고 승인 전달 불가 상태를 정확히 명명하며 보류된 승인 대기열과 위생 처리된 통합 준비 상태로 연결합니다. | `current change`; [이슈 #274](https://github.com/dotnetpower/fdai/issues/274); `incidents.overview.ts`, `incidents.tsx`, 두 Console 카탈로그 및 집중 인시던트 테스트. | 외부 승인 카드 전달이 필요하면 배포 소유 A1 채널 비밀을 구성합니다. 비밀이 없으면 A2 알림 실패가 아니라 명시적인 통합 사용 불가 상태로 유지합니다. |
| 2026-09-15 | implemented | 적용된 운영자 의견이 새로 고침 없이 나타나도록 수락 이후 제한된 재조회를 추가하고, 적용된 `operator_guidance`를 Huginn에서 Saga의 담당 감사 경로로 보내되 ActionRun은 만들지 않도록 했습니다. | `current change`; 인시던트 Console 경로, 개입 대화 상자, 영문/국문 카탈로그, 서비스 계약, Core 소비자 및 런타임 바인딩, Saga/Forseti 라우팅과 집중 테스트입니다. Console 타입 검사, 단위 테스트 29개, 데스크톱 E2E 테스트 8개, 집중 Core 개입 및 에이전트 라우팅 테스트 10개, strict mypy 및 Ruff를 통과했습니다. | 새 지침 요청 하나가 적용 감사 행과 Saga 에이전트 감사 행을 모두 만드는 로컬 실시간 근거를 보존해야 합니다. |
| 2026-09-15 | validated | 새로 시작한 로컬 전송 계층으로 기존 적용 지침 요청 하나를 재전달하고, ActionRun 없이 Core 적용과 Saga 담당 감사를 연결하는 내용 비포함 근거를 보존했습니다. | `current change`; `docs/baselines/incident-intervention-assurance-2026-09-15.json`; 관리형 로컬 스택 준비 상태 11/11, 일치하는 적용 감사 1건, Saga `object.event` 감사 1건, 일치하는 ActionRun 0건을 확인했습니다. | 개입 이후 갱신과 담당 지침 라우팅에 남은 작업은 없습니다. |
| 2026-09-16 | implemented | 독립 Operator 경로 이행 뒤 확인 요청이 HTTP `404`로 끝나던 Console 의미 기반 인시던트 생성 흐름을 복구했습니다. 새 경로는 만료되는 원본 초안을 다시 검증하고 전용 버전 요청 토픽을 사용하며 Thor를 거치지 않고 기존 Core 수명 주기에서 인시던트를 생성합니다. | [이슈 #1125](https://github.com/dotnetpower/fdai/issues/1125), `current change`, 집중 계약, 의미 기반 계획 및 변환 결과, Operator 경로 및 보낼 편지함, Core 소비자, Console 확인 검사. | 확인 요청부터 생성된 `incident.open` 변환 결과까지 인증된 표준 포트 관측을 보존해야 합니다. |

### 남은 작업

- [x] 기록된 제목, 요약, 룰, signal, 정리된 resource 대상을 우선하고 식별자 fallback을 사용 불가로 표시하는 범위가 제한된 `title_source` 계약과 focused projection, decoder, render 테스트를 추가합니다.
- [x] 감사 봉투 `payload`를 읽어 기록된 운영 대상과 사유로 범위가 제한된 `recorded_subject`를 도출하고, 목록 식별자 fallback으로 correlation ID를 표시합니다.
- [x] 운영과 무관한 상관관계 그룹(`background-task.*`, `iam.executor-grant-*`, `read:sha256:*`)을 목록과 cohort 분모에서 제외합니다.
- [x] 인시던트를 여는 감사 항목에 별도 `title`을 기록할 필요가 없음을 확인했습니다. `open_audit_entry`가 이미 `correlation_keys`를 기록하며 로컬 corpus의 모든 `incident.open` 그룹이 `correlation_subject`로 해석되므로, title 필드 추가는 공백을 메우는 것이 아니라 기존 대상을 중복하게 됩니다.
- [x] 해당 필드가 있을 때는 일반 템플릿 대신 기록된 RCA 및 T1 필드에서 milestone과 권장 다음 단계 문구를 도출합니다.
- [x] cohort 관측 구간을 사실대로 표기하고 상한과 제외된 나머지를 공개하며, 사용할 수 없는 time-to-mitigate 측정을 사유와 함께 사용 불가로 렌더링합니다.
- [x] 서버 기반 roster 검색과 심각도/vertical 필터 컨트롤을 추가하고 설정된 필터를 UI에서 해제할 수 있게 합니다. 검색은 표시 대상을 구성할 수 있는 범위가 제한된 기록 필드만 페이지 나누기 전에 같은 snapshot과 cursor identity로 평가합니다.
- [x] 대상 정규화에서 약어를 보존하고, 카탈로그 항목이 없는 동적 i18n 키가 원본 키 문자열로 렌더링되지 않게 합니다.
- [x] 정본 수명 주기 상태를 대체하지 않고 원본 플랫폼 identity, 설명, 상태, 시각, 원본 링크, 고정된 대응 계획 개정, 과거 일치 미리 보기, cooldown 및 중복 제거 근거를 투영합니다.
- [x] 정확한 근거 참조, 사용 불가 공백, 평가 receipt, 비활성 학습 후보가 있는 순서가 지정된 조사 milestone을 렌더링하고 transcript 텍스트가 근거를 만들거나 복구를 종결하거나 학습을 승격할 수 없음을 입증합니다.
- [x] 정확한 출처, 구간, 분모, 종결 상태 규칙, 독립적 결과 검증, Incident drill-down과 함께 에이전트 완화, 지원, 사람 완화, 대기, 완화 시간 cohort를 게시합니다.
- [x] Incident, 상관관계, 가설, 인용, 대응 계획, 감사 행 및 사용 불가 동작을 하나의 source 개정에 묶는 인증된 roster-to-RCA 증적 하나를 보존합니다.
- [x] 기존 보고 묶음만 렌더링하고 extra를 사용할 수 없을 때 등록되지 않는 선택적 PDF `FormatEncoder`와 GET-only 다운로드 경로를 구현하고 focused 테스트를 추가합니다.
- [x] 고정 참조 페이지 수를 문서화하지 않고 PDF 페이지 나누기, escape, source 다이제스트, 사용 불가 섹션, 새 분석 부재 및 no-network 회귀 검사를 추가합니다.
- [x] 인증된 로컬 Console에서 복구된 Incident roster 렌더링을 확인합니다.
- [x] 정본 `incident.open` 수명 주기만 Incident 명단과 결과 분모에 포함하고 Incident가 아닌 상관관계는 Audit, Trace, RCA에 유지합니다.
- [x] `operator_guidance` 의견이 새로 고침 없이 나타나고 ActionRun 없이 Saga 감사 행을 만드는 로컬 근거를 보존합니다. `docs/baselines/incident-intervention-assurance-2026-09-15.json`은 내용이 포함되지 않은 요청 및 상관관계 참조를 적용 감사와 Saga 감사 관측에 연결합니다.
- [x] ActionType을 활성화하거나 Thor를 호출하지 않고 principal에 연결된 만료 초안,
  HTTP `202` 영속 수락, 전용 버전 요청, Core 인시던트 수명 주기를 통해 의미 기반
  인시던트 생성을 복구했습니다([이슈 #1125](https://github.com/dotnetpower/fdai/issues/1125)).
