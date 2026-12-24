---
title: 에이전트 판테온
translation_of: agent-pantheon.md
translation_source_sha: 5b0cf0163bf1054adc4e40082733aca73eeb0ae3
translation_revised: 2026-11-30
---
# 에이전트 판테온

FDAI의 고정된 15개 명명 에이전트 조직이 cloud-operations 런타임을 소유합니다. 에이전트는 소유자가 검증되고 envelope와 권한 행사 payload가 스키마로 검증되는 이벤트로 관측, 판단, 계획, 승인, 실행, 검증, 복구, 감사, 학습합니다. 운영 온톨로지는 타입이 지정된 meaning과 범위가 제한된 맥락을 제공하며 행위자, 권한 또는 실행기가 아닙니다. 판테온은 업스트림에서 정의되고 포크는 에이전트를 추가하거나 이름을 바꾸지 않습니다.

> **범위:** 판테온은 고객-무관이다. 아래에 언급된 모든 에이전트 이름, 객체 타입, 액션 은 범용 이다. 고객별 바인딩은 포크 에서 관리 ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
>
> **구현 초점:** Azure 가 유일한 구현 타깃이다; 판테온은 [app-shape.instructions.md](../../../.github/instructions/app-shape.instructions.md) 에 이미 선언된 Kafka wire (Event Hubs `:9093`) 를 사용한다 ([구현 Focus](../../../.github/copilot-instructions.md#implementation-focus-must)).

이 문서의 소비자:

- 이벤트 기반 코어는 §4 와 §6 의 에이전트 / 토픽 소유권 테이블을 읽고 스키마로 검증한 pub/sub 를 wire 한다.
- 오퍼레이터 콘솔 ([operator-console.md](../interfaces/operator-console-ko.md)) 은 §6.3 과 §6.5 를 읽고 자연어 질문을 per-user 맥락 로 기본 에이전트 에 라우팅한다.
- 룰-카탈로그와 실행기 ([action-ontology.md](../decisioning/action-ontology-ko.md), [execution-model.md](../decisioning/execution-model-ko.md)) 는 §7 을 읽고 각 ActionType 을 initiator / 판정자 / 승인자 / 실행기 / auditor 에 바인딩한다.
- 포크는 §10 을 읽고 어느 경계 이 열려 있고 (토픽 구독, 구성 재정의) 어느 것이 잠겨 있는지 (에이전트 추가 금지, 이름 변경 금지) 확인한다.
Heimdall의 관측 복구는 변경되지 않은 모든 대상을 전역 스냅샷에 반복 복사하지 않고
대상별 기록과 순서가 있는 활성 멤버 매니페스트를 저장합니다. 정확히 같은 반복 기록은
다른 작성자가 변경했는지 확인한 뒤 이미 확인된 영속 상태를 재사용합니다. 기존 스냅샷
복구도 지원합니다. 이 저장 최적화는 AgentSpec, 토픽 소유권, 권한, 승인, 이벤트 식별자,
탐지 임계값이나 필수 감사 동작을 바꾸지 않습니다.

매니페스트는 활성 주체별 정규 다이제스트를 연결합니다. 새 체크포인트는 내용 주소 기반의
불변 주체와 노드 버전 및 별도의 범위가 제한된 버킷 매니페스트를 먼저 저장한 뒤 루트 포인터를
원자적으로 교체합니다. 쓰기가 중단되면 변경 가능한 위치의 최신 값들을 섞지 않고 마지막으로
확인된 체크포인트를 복원합니다. 참조하는 모든 버전의 해시, 구성 항목, 순번, 신원과 바이트
한도를 계속 검증하며, 버전이 없거나 바뀌었으면 복구 조치가 필요하다고 알립니다.
이전 체크포인트도 엄격하게 검증합니다. 명시적 오프라인 복구 플래너는 쓰기 순서로 중단을
확인할 수 있는 완전한 기존 리프와 분기 그래프만 수락합니다. 모든 주체 참조를 검증한 뒤
입력을 바꾸지 않고 불변 인덱스 레코드를 생성합니다. 계획을 적용하려면 작성자 중지, 원본 보존,
정확한 소스 변경 방지와 2단계 감사가 필요합니다. 일반 재시작은 손상된 상태를 자동으로
고치거나 무시하지 않습니다.
불변 노드와 주체의 독립적인 조회는 동시에 최대 8개 저장소 호출로 처리합니다. 모든 무결성
검증을 완료한 뒤에만 복원된 에이전트가 이벤트를 소비합니다.
대기 중인 리소스/수집 회차 식별자는 PostgreSQL이 허용하지 않는
NUL 문자 대신 JSON으로 안전하게 표현한 쌍을 사용합니다. 이 방식은 여러 키를
하나의 트랜잭션으로 쓰거나 미참조 주체 기록을 자동 삭제하는 정책은 아닙니다.
루트와 버킷의 직렬화된 쓰기 바이트가 줄어도, 보존하는 불변 버전과 매니페스트 때문에 할당된 저장 공간은 늘어날 수 있습니다. 정리 절차는 별도로 검증해야 합니다.

활성 참조는 64개의 고정 해시 버킷과 영속적인 삽입 순번을 사용합니다.
큰 리프는 16진 분기 하위 페이지(`bucket_node_format=radix16-v1`)로 나누며,
리프, 분기, 큰 값의 조각 쓰기를 JSON 5,000바이트 미만으로 제한합니다.
기존 페이지 없는 v2 버킷도 읽을 수 있습니다. 페이지 노드로 전환하기 전에 이전 쓰기
프로세스를 중지하세요. 코드만 되돌려서는 충분하지 않습니다. 주체를 갱신하거나
제외할 때 뒤따르는 페이지 전체를 이동하지 않고 해당 버킷 경로를 바꿉니다. 루트에는 모든
주체의 다이제스트 대신 버킷의 결합 해시와 다음 순번을 둡니다. 복구는 주체, 버킷,
루트의 결합 해시를 검증한 뒤 원래 활성 순서를 복원합니다. 기존 평면 매니페스트도
읽을 수 있습니다. 저장이 확인된 항목은 변경되지 않은 메타데이터를 재사용합니다.
체크포인트마다 캐시 전체를 깊은 복사하지 않고 변경할 가변 데이터만 격리하며,
루트 쓰기가 성공한 뒤에만 확인된 캐시를 교체합니다.
메모리 안의 활성 참조 집합 비교는 여전히 O(N)이므로 작은 루트만으로
전체 저장 경로의 비용이 상수라고 주장하지 않습니다.

Saga의 PostgreSQL 복구 체크포인트는 감사 기록 512개를 매번 다시 쓰는 대신 버전이
있는 작은 헤드를 저장합니다. 기존 체크포인트/감사의 원자적 CAS가 여전히 확정 경계입니다.
선택적 `StateStoreAuditChainWindowReader`는 불변 원장의 정해진 최근 구간을 읽어
검증된 복구 이력을 구성합니다. 최신 메모리 복사본이 있으면 추가할 때마다 이 구간을
다시 읽지 않습니다. 이전 저장소는 기존 저널 형식을 유지합니다.

작은 헤드만으로 과거 이력을 입증하지 않습니다. 원장 기록의 누락, 불완전한 범위,
불일치나 손상이 있으면 복구를 보류합니다. 캐시된 헤드로 대신 진행하거나 감사를
표본 추출하지 않습니다. 전환 전 모든 쓰기 프로세스에 작은 헤드 판독 기능이 필요합니다.
이 비평에서 다루는 문제는 체인 검증 완화가 아닌 쓰기 증폭입니다. 재시작, 독립 복제본,
두 상태의 원자적 CAS, 본문/해시 무결성은 기존과 같은 동작을 유지합니다.

작은 헤드로 인코딩할 때도 최근 메타데이터 구간 전체에 대한 기존 512 KiB 예산을
유지합니다. 불변 감사 JSON 옆에 Saga 헤더를 자동 생성하여 복구 시 임의 크기의
과거 본문 대신 크기가 제한된 헤더를 읽습니다. 이 헤더가 없는 스키마는 버전 2를
계속 쓰며 버전 3 헤드에는 헤더 저장 구조가 필요합니다. 헤더/해시 복구와 기존의
물리 감사 체인 전체 검증은 구분합니다. 비평에는 작은 이벤트의 처리량뿐 아니라
큰 본문과 과도한 메타데이터도 포함합니다. 이 추가 이행에는 잠금·실행 제한 시간이
있습니다. 제한 안에 이행할 수 없는 큰 설치는 통제를 완화하지 않고 별도로 검토된
작업 시간이 필요합니다.

## 1. 설계 원칙

판테온은 기존 FDAI 컨트롤 루프를 이름이 있는 조직 역할로 구성합니다. [architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)의 안전 경계는 바꾸지 않고 역할을 이해하고 감사하기 쉽게 만듭니다.

- **결정론 우선, LLM 사용 가능.** 모든 에이전트는 자체 연결로 LLM을 호출할 수 있지만 주요 실행 경로는 거의 모두 T0(규칙/테이블 조회) 또는 T1(유사도)을 사용합니다.
  LLM은 기본값이 아닌 기능이며 명시한 좁은 용도로만 사용합니다 (§8).
- **에이전트 주도, 온톨로지 제약.** 모든 상태 전이는 에이전트가 소유합니다. 온톨로지는 대상 신원, 관계, 근거 최신성, 허용 작업, 예상 효과를 검증하지만 그래프 결과는 판단, 승인, 실행 또는 권한 상승을 수행하지 않습니다.
- **Closed-loop 연산.** 수락된 신호는 observe, understand, decide, 계획, authorize, execute, verify, recover, learn 전 과정에서 accountable 소유자를 가집니다. 브로커 acceptance나 API 성공은 운영 결과가 아니며 독립적인 관측이 루프를 종료합니다.
  운영 귀속은 실행 권한을 부여하지 않습니다. 감사 및 활동 레코드는 기계적인 `actor`를 보존하고, 책임지는 Pantheon 역할을 `owner_agent`에 기록하며, 인증된 이벤트 버스 게시자에만 `producer_principal`을 사용합니다. 투영 계층은 이 신원을 표시할 수 있지만 서비스 이름에서 소유권, 작성 주체 또는 권한을 추론할 수 없으며, 귀속 변경은 ActionRun 식별자나 멱등성을 바꾸지 않습니다.
- **에스컬레이션 전에 자율적으로 해결.** 근거가 부족하면 사람 검토 전에 범위가 제한된 재수집, 대체 출처 확인, 결정론적 재평가, 더 작은 안전한 계획, no-op 또는 롤백을 수행합니다.
  관찰 우선 기본값은 관측, 인벤토리, 텔레메트리, 재생, 학습, 예측 및 자문 감사를 실행합니다. Var, Thor, Vidar, Saga의 고정 역할은 유지하지만 승인, 롤백 또는 권한 있는 실행기 바인딩을 제공하지 않습니다. Var는 `governed-execution` 추가 기능과 별도 권한이 준비된 뒤에만 사람 검토를 요청합니다.
- **두 포트 모델.** 모든 에이전트는 권한이 있는 기계 트래픽용 타입 지정 pub/sub와 운영자 및 범위가 제한된 동료 숙의용 읽기 전용 대화 표현 포트를 제공합니다 (§6).
- **단일 게시자, 여러 구독자.** 각 객체 타입은 정확히 하나의 소유 에이전트만 게시하며 누구나 구독할 수 있습니다 (§6.1).
- **비용 최적화 유입은 단일 소유권을 보존합니다.** 선택적 패키지는 Huginn 소유 Event 유입
  지점을 통해 권한 없는 후보를 보낼 수 있지만 에이전트 principal을 지정할 수 없습니다. Njord는
  활성화와 계보를 검증하고 재시도 상태를 보존하며 Forseti 및 선택적 Odin 처리 전에
  `object.cost-anomaly`를 게시하는 유일한 소유자로 유지됩니다.
- **판단자는 실행기가 아님.** Forseti가 판단하고 Var가 권한이 있으며 만료되지 않은 승인을 전달합니다. Thor는 권한 상한, Saga 증적, 안정적인 멱등성 예약, 소유자 경계가 적용된 분산 리소스 점유를 다시 확인한 뒤 실행하며 재시작 모호성은 `execution_unknown`으로 유지합니다.
  배포가 단독 운영자 프로덕션 승인 프로필을 선택하면 Forseti, Var, Thor는 같은 고정 프로필 개정을
  ActionRun 및 승인 티켓과 함께 전달합니다. 이 개정은 Core가 Mimir의 활성 승인 정책 관리
  포인터에서 선택하고, 아직 활성 승인 개정이 없을 때만 부트스트랩 환경 폴백에서 선택한
  다이제스트 검증 프로필입니다. Var는 원래 정족수와 유효 정족수 1을 모두 기록하고, Thor는
  실행기일 뿐 승인자가 될 수 없습니다. 진행 중인 ActionRun과 승인 티켓은 Mimir가 더 새 개정을
  활성화한 뒤에도 고정된 개정을 유지합니다. 이 변경은 에이전트, 토픽 또는 역할 권한을 추가하지
  않습니다.
  정책 개정 활성화도 같은 고정 역할을 사용합니다. Mimir는 완화되는 다중 운영자 개정에 대해 타입
  지정 `object.policy-activation-request` 이벤트를 게시하고, Var는 정족수 승인을 기록하며, Mimir는
  그 타입 지정 승인 이벤트를 받은 뒤에만 활성화 포인터를 옮깁니다. Mimir는 활성화된 개정과
  다이제스트에 대한 append-only 활성화 이력 행도 씁니다. Var와 HIL 재생은 저장된 승인 프로필
  개정이 정족수를 줄이기 전에 이 행을 요구합니다.
  Core는 선택된 제품 프로필에 `policy-administration`이 있을 때만 Mimir의 정책 관리 포트를
  조립합니다. 그렇지 않으면 Mimir는 Operator 정책 개정 요청을 구독하지 않습니다.
- **판테온은 업스트림에서 고정.** 15개 에이전트, 조직도, 역할 배정은 고정됩니다. 포크는 설정 가능한 경계 (§10)만 변경하며 에이전트를 추가, 제거하거나 이름을 바꾸지 않습니다.
- **저장소 구조가 경계를 보존.** 이름이 있는 에이전트는 [`services/core-control-plane/src/fdai/agents/`](https://github.com/dotnetpower/fdai/tree/92f450e5a9aa276093335c798f5a5079013e84ec/services/core-control-plane/src/fdai/agents)에, 공통 런타임은 비공개 `_framework`에 둡니다. 외부 호출자는 `fdai.agents`만 가져오며 구조 테스트가 이 경계를 강제합니다. 런타임 조립은 소유 에이전트 모듈이 명시적으로 공개한 콜백 타입을 사용하며 타입 공개는 토픽, 관측, 승인 또는 실행 권한을 부여하지 않습니다. Heimdall의 작업 관측 중계와 Thor의 영속 `ActionRun` codec, verdict 검증, 감사로 통제된 실행 단계, 재생 및 게시 lifecycle, 효과 종결, 읽기 전용 대화 변환은 용도별 비공개 도우미에 둡니다. Thor는 이 도우미의 유일한 privileged 호출자이자 유일한 `ActionRun` 게시자로 유지됩니다. 도우미는 `AgentSpec`, topic, 판단, 승인, 감사, 복구 또는 실행 권한을 소유하지 않습니다. 영속 재생은 정확한 kinetic proposal이 없는 prospective lineage를 거부합니다.
  Bragi의 post-turn review publisher는 typed `object.post-turn-review` 묶음만 계속 소유합니다. Norns는 비활성 초안을 평가하고 라우팅하는 learner로 남습니다.
런타임 조립과 시나리오 재생은 `fdai.agents`에서 `ActionSemanticsCatalog`를 가져와
카탈로그에 근거한 복구 가능 여부를 연결합니다. 타입 공개는 권한을 부여하지 않으며
카탈로그가 없을 때의 보수적인 승인 정족수를 유지합니다. 동결된 재생 입력과 다이제스트 고정값은 변경하지 않습니다.
## 2. 조직도

Thor(운영)와 Forseti(판단)가 Odin에게 보고합니다. 거버넌스 담당 4명은 독립적인 점선 보고 체계를 가집니다.
영역 전문가와 관측 에이전트는 Forseti 아래에서 실행이 아닌 판단에 근거를 제공합니다.

![2. 조직도. 주요 단계는 Odin / (Master Planner), Thor / (Responder), Forseti / (Judge), Mimir / (Rule Steward), Muninn / (Memory), Saga / (Auditor), Norns / (Learner), Vidar / (Recovery), Bragi / (Narrator), Var / (Approver), Huginn / (Event Collector), Heimdall / (Observer)입니다.](../../diagrams/generated/fdai-roadmap-agents-agent-pantheon-01.ko.svg)

## 3. 런타임 관계도

조직도는 보고 체계를, 이 관계도는 데이터 흐름을 나타냅니다. 관측과 전문가 근거는 Forseti로 전달되며, 작업 판정은 `governed-execution`을 명시적으로 선택한 경우에만 Var, Vidar 또는 실행 처리를 위해 Thor로 전달됩니다. 관찰 우선 기본값은 판정을 자문 상태로 유지하고 변경 권한을 부여하지 않습니다. Thor는 문서 수집, 정확한 변경분 문서 의도, 배정 검토, 관찰 전용 아키텍처 검토 판정을 실행하지 않습니다. Odin은 이를 작업 포트폴리오에서 제외하고 Saga는 감사 근거를 보존합니다. 규칙 불일치 또는 이상 작업 후보 부재를 나타내는 작업 없는 shadow 사람 검토 판정은 Odin과 Saga가 처리할 수 있도록 Verdict 스트림에 남지만 Thor는 이를 무시합니다. 따라서 `ActionRun`이나 리소스 클레임을 만들지 않습니다.
Var와 Saga는 문서 HIL의 안정적인 멱등성을 보존하며 Saga는 단계 및 최종 감사를 영속화합니다.
클라우드 참조 패키지도 유효한 서명과 별개로 Var의 독립적인 권한 검증이 필요합니다.
명시적인 요청자 정책 경로에서 Var는 별도로 구성된 읽기 전용 문서 수집원으로 이전에
검토한 정확한 사람 권한을 확인합니다. Saga는 별도 근거를 기록하고 Muninn은 색인 소유권을
유지합니다. 에이전트, 토픽 소유자, 자기 승인 예외, Thor 작업을 추가하지 않습니다.
[클라우드 리소스 지식](../interfaces/cloud-resource-knowledge-lifecycle-ko.md)을 참조하세요.
워크플로 요청은 양의 시도 번호를 포함한 범위가 제한된 `workflow_action` 계보를 Huginn, Forseti, Thor를 거쳐 보존합니다. Thor는 Verdict가 제공한 작업 식별자만 보존하고 상관관계에서 만들어 내지 않으며 권한이 없는 `_framework` 도우미로 범위가 제한된 ActionRun 계보를 검증합니다.
전달 계층의 생성기는 하나의 완전한 운영 계획에 대한 선택적인 인자 결속 실행 제안을 저장합니다. Forseti는 주입된 원본으로 이를 해석하고 엄격한 검증 뒤 같은 Verdict-to-ActionRun 경로를 유지합니다. 계보와 제안은 귀속 및 근거만 제공하며 정족수, 모드, 판단, 승인, 실행 권한을 바꾸지 않습니다. Norns는 Mimir에 제안하고 Odin은 판단 전에 충돌을 조정합니다.
Var 승인, Vidar 복구, Saga 인계, Norns 학습, Bragi의 인계 에스컬레이션과 턴 이후 검토 게시도 [에이전트 판테온 구현 계획](agent-pantheon-implementation-ko.md#영속-권한과-재생)에 따라 영속 멱등성과 재시작 상태를 보존합니다.

Thor의 비공개 디스패치 도우미는 기존 영속 저장소에 첫 디스패치 진입 메타데이터를 기록합니다.
연결된 리소스 락과 점유 검증을 거친 뒤 실행기 입출력 전에 기록하며, 같은 ActionRun 상태를
두 번 저장하거나 Saga 감사를 대체하지 않습니다. Shadow 실행은 관측을 쓰지 않습니다.
기록 실패, 식별자 변경 또는 권한 상실 시 실행기 입출력을 차단합니다. 불변 관측만으로 효과
검증이나 완전한 작업 이력이 확보되지는 않습니다. AgentSpec, 토픽과 수명 주기 소유권은
유지합니다. [예측 수집원 경계](../rules-and-detection/prediction-learning-and-case-history-ko.md#예측-근거-수용)를 참조하세요.
실행기 입출력 전에 관측 기록이나 진입 검증이 실패하면 ActionRun을 실행 차단 상태로 게시합니다.
Vidar가 보상 작업을 수행하는 실행 실패로 게시하지 않습니다. 실제 실행기 실패의 복구 경로는
유지하며 취소와 디스패치 여부가 불명확한 경우도 기존 방식으로 처리합니다.
공통 ActionRun 캐시는 중첩된 불리언, 정수, 부동소수점, 양의 0 및 음의 0을 정확한 타입으로
비교합니다. 식별자에 포함되는 실행 데이터나 반환된 캐시 값이 바뀌면 변환 결과를 다시
만들며, 정규 식별자 바이트나 캐시 재사용 경로의 해시 및 깊은 복사 호출 수는 바꾸지 않습니다.

등록된 `AnomalyActionSource`는 정확한 Heimdall 신호를 조회해 Forseti에 최신의 비활성 작업
후보를 제공합니다. 입력된 작업 인자와 사람 요청자 주장은 신뢰하지 않고 교체합니다.
조회가 없거나 만료, 충돌, 실패한 경우 다른 규칙으로 대체하지 않고 작업이 비어 있는 shadow
결정을 만듭니다. 결정은 근거 참조를 보존하고 사람 승인을 요구합니다. 등록만으로 패키지
활성화, 위험 검사 면제, 승격 또는 실행 권한을 얻지는 않습니다.
Forseti는 등록된 작업 결정을 게시하기 전에 원본의 선택적 `AnomalyActionPreparer`를 호출해
원래 Action을 보존합니다. 준비가 없거나 실패하면 결정을 shadow로 낮춥니다. 준비가 성공하면
원래 Action ID를 제공하며 모드를 낮추거나 정족수를 늘릴 수만 있습니다. 읽기 전용 영속 승인
조회기는 Var를 호출하거나 결정을 만들지 않고, 정확한 ActionRun에 연결된 Var 기록과 현재
독립된 사람의 승인 자격을 확인합니다.

Var의 승인 대기 데이터는 비공개 `var_decisions`에서 영속 결정 레코드와 함께 관리합니다.
공개 `PendingHilTicket`과 `PendingShadowReview`는 Var에서 계속 가져올 수 있으며 필드,
기본값, 변경 가능성은 그대로입니다. 승인 정책이나 게시 소유권은 이동하지 않습니다.

온톨로지 인스턴스 인덱싱은 기존 토픽에서 별도 `ontology_context_index` 이벤트 계열을
사용합니다. Muninn은 `ContextIndex` 준비와 포인터 전이를 소유하고, Heimdall은 독립 검증을
위해 `object.context-index`를 구독합니다. Saga도 이 토픽을 구독해 의도와 최종 결과를 감사한
뒤 봉인 증적을 게시합니다. 런타임은 각 단계, 발행 소유자, 토픽, 내용 신원을 검증하고 이
이벤트를 일반 판단과 학습에서 제외합니다. 기계적 처리기나 영속 Saga 감사가 없으면 처리를
차단합니다. 이 전달 연결은 인덱스, 패키지, 승격 또는 실행 권한을 부여하지 않습니다. 기계적
처리기는 인가된 원본 및 벡터 준비, 독립적인 현재 원본 검증, 감사된 포인터 허용, 최종 봉인,
현재 그래프 후보 조회를 연결합니다. 불변 단계 결과로 임베딩을 다시 호출하지 않고 소유자별
범위가 제한된 게시 복구를 수행합니다. 무효화, 보존 세대로의 롤백, 퇴역도 같은 독립 검증과
Saga 봉인 전이를 사용합니다. 세대별 데이터 정리는 퇴역 경계를 적용한 뒤 수행하며 감사와
명령 이력을 보존합니다. 운영 bootstrap과 통제된 품질 검증은 별도 작업으로 남습니다.

- **배정 검토:** [배정 명령](../interfaces/human-agent-assignment-implementation-plan-ko.md#명령-이벤트-작업)은 기존 토픽에서 Huginn 유입, Forseti 검증, 독립 Var 검토, Saga 봉인, Muninn 사례 반영을 거칩니다. Operator 조회 결과는 권한이 아닙니다. 이전 IAM 알림은 shadow 전용이며 새 제거 검토와 독립 IAM 제거 근거가 있어야 검토 전용 이전 임무 PR을 만듭니다. Forseti의 증적 처리는 비공개 배정 믹스인에 유지합니다.
- **인시던트 지침:** Core가 `operator_guidance`를 영속 적용한 뒤 요청은 `incident_correlation: none`과 `execution_authority: false`를 유지한 `incident.operator_guidance.v1` 이벤트로 Huginn을 통해 다시 유입됩니다. Saga는 선언된 `object.event` 구독에서 이 이벤트 유형만 받아 담당 감사 기록을 추가합니다. Forseti는 같은 정규화 이벤트를 인식하지만 판단하지 않으므로 지침은 Verdict, HIL 요청 또는 ActionRun을 만들 수 없습니다.
- **멤버십 실행:** 별도로 타입이 지정된 경로는 Var가 원래 사람 승인 슬롯을 만들기 전에 전체 원래 Action과 정확한 사례, 역할 맵, 승격 원본을 보존합니다. Muninn 준비는 CAS `r -> r+1`이며 승인된 `expected_revision=r`을 수정하지 않습니다. Core는 변경 신원을 만들지 않습니다. Thor는 격리된 전용 신원, 정확한 현재 원본/허용 목록 확인, 7개 안전장치, 연산과 무관한 멤버십 잠금을 통해 전달합니다. 현재 비상 정지/상태와 principal별 ActionType 승인 정책을 다시 확인합니다. 시도 전에 영속 의도를 기록하고 응답 뒤 확인 기록을 남기며 결과를 모르는 시도는 자동 재시도하지 않습니다.
- **효과와 복구:** 독립 Heimdall 관측, Forseti 판단, Saga 봉인, 공유 잠금 해제 종결이 Muninn의 효과 기록보다 먼저입니다. Vidar는 새로 별도 승인받는 역방향 작업을 제안하고 마무리합니다. Thor는 원래 직접 수행한 변경의 근거, 현재 수요, 같은 대상 세대가 있을 때만 전달합니다. 사례는 degraded 상태로 남아 별도 대체가 가능하며 이전 승인이나 역할 권한을 복사하지 않습니다. 새 ActionType은 계속 shadow가 기본이고 로컬 권한 전환은 허용하지 않습니다.
- **지식:** Huginn -> Forseti -> Saga -> Muninn StateSnapshot -> Saga -> Norns -> Mimir -> Saga 담당 경로를 유지합니다. 현재 Core 목표/검토자/원본 허용/검색 연결은 독립 원본 확인과 소유자별 CAS에 사용됩니다. Norns는 합의/게시 게이트를 유지하면서 비공개 Rule/온톨로지 후보를 컴파일합니다. Mimir는 내용보다 원본을 먼저 확인하고 모델 없이 재컴파일하며 되돌릴 수 없는 사용 종료와 정확한 현재 `legal_hold: false` 조건의 내용 제거를 담당합니다. 알 수 없는 정책이나 장애에서는 삭제하지 않습니다. 명시적인 다이제스트 충돌은 Odin에게 전달하며 패키지, 검토, 스케줄러 출처 이름, 병합은 IAM, 카탈로그, 그래프, 실행 권한을 부여하지 않습니다.
- **영속 권한과 재생:** 구현된 담당 계약은 실제 T0/T1/T2 권한, 정확한 T2 대상/규칙/인용 결속, 서로 다른 정본 교차 검사 모델 신원을 보존합니다. Var는 감사된 불변 principal 결정 CAS와 최종 발신함 복구를 유지합니다. Vidar는 다시 생성된 전달 메타데이터를 제외한 하나의 효과 관련 필드 허용 목록을 실행기 입력과 다이제스트에 함께 사용하고 소유자 토큰 임대, 개정 경계, 검증된 최종 증적을 유지합니다. 유효한 점유는 재시도 가능한 실패로 남고 검증된 임대 만료는 `execution_unknown`이 되며, 성공에는 Thor의 점유 해제 전에 범위가 제한된 비어 있지 않은 `rollback_ref`가 필요합니다.
  Saga는 변경 -> 감사 -> 필수 게시 -> 완료 단계를 유지합니다. Norns는 대기 작업 -> 영속 지문 횟수 -> 후보 게시 또는 결정론적 보류를 유지하며 대기 항목만 제한된 범위에서 복구하고 막힌 선두 항목을 처리한 뒤 다음 후보를 이어서 복구합니다. Enforce에는 명시적인 `thor_state_store`, `vidar_state_store`, `var_state_store`가 필요하며 담당 저장소 연결이 없으면 프로세스 로컬 권한으로 대체할 수 없습니다. Saga의 체크포인트 및 이슈 작업 신원에 관한 Low 심각도 한계 2개는 별도 구현 계획에서 미해결로 유지합니다.
- **소스 완료와 전달 경계:** 인수인계 소스는 구현되었으며 실행 경로 강화 20회(EX-01부터 EX-20), [최종 통합 소스 검토 12회(FI-01부터 FI-12)](../../internals/handover-lifecycle-hardening-20260914.md#final-integrated-critique-after-remaining-source-implementation), [추가 병합 전용 검토 10회(MI-01부터 MI-10)](../../internals/handover-lifecycle-hardening-20260914.md#final-merge-specific-integrated-critique)가 기록되어 있습니다. 이들은 서로 다른 이전 체크포인트이며 두 번째 병합의 새 근거가 아닙니다. 미해결로 확인된 Medium/High 문제가 없다는 결론도 검토한 소스에만 적용됩니다. 두 번째 로컬 main 병합은 성공했고 [PR #1014](https://github.com/dotnetpower/fdai/pull/1014)에 `c8edd2769`로 게시되었지만 [CI 실행 34921323157의 1차 시도](https://github.com/dotnetpower/fdai/actions/runs/34921323157/attempts/1)는 실패했습니다. Huginn의 로컬 수정은 타입이 지정된 알림 두 개의 변수 이름을 분리하여 mypy 오류를 해결하며 역할이나 토픽은 바꾸지 않습니다. 집중 소스 수정은 로컬에서 구현되었고 전달 복구는 [#946](https://github.com/dotnetpower/fdai/issues/946)에서 진행 중이며 최신 게시 헤드는 여전히 `c8edd2769`입니다. [구현 원장](../../roadmap-implementation/agents/agent-pantheon.md)은 검토 후 번역 갱신, 정본 생성, 수정본 훅/PR 갱신, 정확한 헤드의 보호된 CI/병합, UI/보조 기술/실제 운영/배포/승격 근거를 별도의 미완료 요건으로 유지합니다.

![3. 런타임 관계도. 주요 단계는 Huginn, Heimdall, Forseti, Mimir, Muninn, Njord, Freyr, Loki, Thor, Vidar, Var, Saga입니다.](../../diagrams/generated/fdai-roadmap-agents-agent-pantheon-02.ko.svg)

### 3.1 다목적 중재 (multi-objective 중재)

**헌법 적격성을 먼저 확인합니다.** Forseti는 중재 요청을 소유하고 Odin은 헌법 제약을
통과한 soft-objective tradeoff만 순위합니다. 정규화, precedence, weighted 채점, 사람 승인
margin, 계획 수립 증적 및 temporal 정책은
[Operational 계획 수립](../decisioning/operational-planning-ko.md#다목적-중재)이 소유합니다. 충돌은 표현이 아니라 목표에 관한 사실입니다. 영역 전문가가 자신의 결정적 실행이 산출한 ActionType과 예상되는 부호 있는 목표 효과, 그리고 두 값을 읽어 온 계보를 함께 첨부하면, Forseti는 두 영역이 동일한 통제 목표에서 서로 반대 부호의 효용을 가질 때만 중재를 제기하며, 기여한 각 재생의 표준 계보는 의사결정 사례와 종결 판정까지 이어집니다.
Forseti가 중재를 제기한 뒤에는 같은 이벤트에 일반 판단을 추가로 실행하지 않습니다. 중재
결정 또는 범위가 제한된 소유자 부재 종결만 해당 이벤트의 종결 판정이 됩니다.
초기 세 버티컬에서는 Loki, Heimdall, Njord가 `object.resilience-score`, `object.drift`,
`object.cost-anomaly` 토픽에서 서로 다른 후보 아이덴티티를 유지합니다. Forseti는 같은
리소스와 기준 시점에 대해 소유자가 인증된 버티컬별 후보를 하나씩 결합합니다. Odin은 각
후보의 `win`, `defer`, `hil` 처리 결과를 포함한 결정을 하나만 게시하고 Saga가 이를
감사하며, 승리한 판정을 `ActionRun`으로 전환할 수 있는 에이전트는 Thor뿐입니다.
`ArbitrationRequest` 페이로드는 기여한 영역마다 `source_correlations`, `domain_observed_at`,
`domain_source_freshness`를 보존합니다. Forseti는 freshness 구간을 벗어난 오래된 신호를
계산하되 중재 요청에는 결합하지 않으므로 Odin은 현재 영역별 근거만 순위합니다.
후보의 상관관계, 멱등성, 리소스 및 ActionType 식별자는 유입 경계에서 범위가 제한되고 비어
있지 않으며 앞뒤 공백을 허용하지 않습니다. 공유 관측 기준 시점에는 시간대가 포함되어야 합니다.
Huginn이 소유하는 정규화된 `specialist.resilience_score` Event에는 0부터 1까지의 유한 score와
완전한 예상 효과 및 근거 참조도 포함돼야 합니다. Loki는 Forseti가 사용하는 것과 동일한 후보
계약을 적용하고 검증이 끝난 뒤에만 게시하며, 범위가 제한된 읽기 전용 score 변환 결과를 유지합니다.
기준 시점은 Huginn이 검증한 `occurred_at`을 사용하고 값이 없을 때만 trusted `ingested_at`으로
대체하며 raw timestamp attribute는 대신 사용할 수 없습니다. 형식이 잘못됐거나 위조된 Event는
score를 생성하지 않습니다. ActionType은 A0 후보로 유지되며
Loki에 판단, 승인 또는 실행 권한을 부여하지 않습니다.

### 3.2 발견 루프 학습기 (Norns)

Norns는 inert `RuleCandidate` 제안의 sole 쓰기 담당으로 유지됩니다. Three-perspective 합의, balanced 집단 한도, pending 큐, Mimir 검토 및 카탈로그 activation 경계는
[Operational Learning 온톨로지](../rules-and-detection/operational-learning-ontology-ko.md#norns-consensus-및-catalog-boundary)가 소유합니다. 비공개 `norns_deployment_learning.py` 보조 로직은 범위가 제한된 scenario-gap 및 preflight-blocker 집계 상태만 보유합니다. 모든 후보 생성과 publish는 계속 Norns가 합의 및 rate-limit 경계를 통해 수행합니다. Caller-supplied recurring preflight 수동 차단 요인은 scope-deduplicate된 inert `preflight-toggle-gap` 후보가 되며 토글을 만들거나 배포 권한을 변경하지 않습니다. 재현된 Rule 수집 실패는 Huginn-owned 이벤트로 들어옵니다. Heimdall은 exact 실패를 독립적으로 validate하고 `object.retrieval-validation`을 publish하며, Saga는 해당 근거를 감사하고 Muninn은 `object.context-index`로 materialize합니다. Norns는 raw 텍스트, 검증되지 않은 실패, 수집 외 원인 및 exact Rule 버전이 없는 대상을 strict하게 거부합니다. 남은 challenger를 영속하게 기록한 뒤 동일한 합의 및 `object.rule-candidate` 경로를 사용합니다. 적응형 인과 조사에서는 Muninn이 `object.context-index`로 범위가 제한된 전송 안전 활성 및 도전 선택기 비교를 제공하며, Norns가 생산자와 균형 잡힌 개선 및 대조 근거를 검증하고 실행 중인 선택기를 바꾸지 않는 비활성 shadow 전용 `revision`을 같은 Mimir 대기열로 보냅니다. 영속 싱크가 없으면 이벤트를 폐기하지 않고 backpressure합니다. 운영 런타임은 이 최종 게시 경계에 기본적으로 닫힌 상한도 주입합니다. 닫힌 게이트는 범위가 제한된 대기 큐와 합의 근거를 보존하고, 열린 게이트도 카탈로그, 승격, 승인 또는 실행 권한을 부여하지 않으며 Mimir와 검토된 catalog-as-code pull request를 다음 경계로 유지합니다.

Norns는 원본과 예산을 기다린 뒤, 대기 후보 사이, Pattern의 수락 응답 이후에 연결된 발견 게시
상한을 다시 확인하고 연결된 후보를 전송합니다. 활성화 근거가 만료되거나 Settings가 철회되면
캐시된 게이트를 다시 열지 않습니다. 보류된 전송은 범위가 제한된 대기열을 보존하고 예약 예산을
반환하며, 수락 응답을 받은 Pattern의 기록은 멱등성을 유지합니다. 브로커가 이미 수락한
메시지를 취소하거나 에이전트 권한을 바꾸지는 않습니다.

운영 사례 집단은 고정된 release, 완전하고 최신이며 충돌과 중복이 없는 사례의
[검토 계약](../rules-and-detection/operational-learning-ontology-ko.md)을 따르며 Mimir가 독립적으로 다시 확인합니다.
Muninn은 접근 범위, 용도, 메커니즘, `ActionType`, release, 시나리오, 출처로 집단을 분리하고
삭제와 쓰기를 함께 보호하는 원자적 비교 후 갱신으로 스냅샷을 고정하며 사례 본문의 프로세스 로컬 캐시는 두지 않습니다.
같은 원본 삭제 작업은 가능한 두 legacy cohort 파티션을 파생하고 일치하는 사례 본문을 제거하며
범위가 제한된 본문 없는 차단 표식을 남깁니다. readback을 검증하고 재시작 후 재생을 차단하며
법적 보존이 항상 우선합니다. 과거 suffix 행도 원본 차단 표식에 결속됩니다. 결속된 프로덕션
Norns는 컴파일 전에 모든 집단 사례를 현재 사례 이력과 다시 확인하므로 일반 브로커 재전달과
명시적 DLQ redrive가 삭제된 Pattern이나 후보를 다시 만들 수 없습니다. 대기 중인 운영 후보를
발행하기 전에도 같은 허용 검사를 반복하고 원본 삭제가 시작되면 연결된 Pattern 묶음을 함께
폐기합니다. 물리적 브로커 보존과 고정 런타임 복구 근거는 별도 작업으로 남습니다.
현재 사례 허용 로직은 비공개 `_framework/norns_case_history.py` 보조 모듈에 유지합니다.
`Norns`는 평면 Pantheon 구성원으로 남으며 `AgentSpec`, 소유권, 토픽은 바뀌지 않습니다.
Norns는 확인 처리 전에 속도 제한된 각 운영 후보와 정확한 Pattern 묶음을 기록합니다. 시작
시점에는 범위가 제한된 배치를 복원하고 현재 사례를 다시 확인한 뒤 안정적인 Pattern-후보
순서로 게시를 재개합니다. 게시, 원본 무효화, 합의 보류 뒤에는 다이제스트 계보만 남기며
공유 저장소의 초과 항목은 시작을 차단하지 않고 대기 상태를 유지합니다.
Muninn은 본문과 묶음 버전을 검증하고 현재 범위별 사례와 산출물로 다시 계산해 Saga 스냅샷을 남깁니다. 조회는 변조와 삭제를 차단합니다.
Mimir는 게시 전에 정확한 운영 검토 대기 항목을 기존 영속 `StateStore`에 기록합니다.
시작 시점에는 현재 사례를 다시 컴파일하고 확인한 뒤 멱등 재시도를 수행하며, 게시 성공 또는
원본 무효화 뒤에는 대기 페이로드를 다이제스트 전용 계보로 바꿉니다.
새 브로커 입력은 현재 원본 허용 검사보다 먼저 컴파일하므로 잘못된 후보 근거가 결정적 거부
사유를 유지합니다. 재시작 복구는 현재 원본을 먼저 확인하므로 후보가 더 이상 컴파일되지
않더라도 원본 삭제 시 보존된 참조를 정리합니다.
승격이나 실행 권한은 늘어나지 않습니다. 승격에는 승인된 재현이 필요하며 런타임에 연결된 테스트 맥락 조회기는 Forseti의 상한을 낮출 수만 있습니다.

Shadow dwell은 루프의 마지막 비활성 장벽입니다. Norns는 shadow 모드 감사 결과를 대상별 dwell 관측으로 보존하며(shadow 결과는 여전히 실제 rollback 비율 학습기에 섞이지 않습니다) 산출된 자기 검증 근거를 게시하는 후보에 첨부합니다. Mimir는 그 이벤트 근거에서 판정을 다시 유도하고, 근거가 없거나 일관되지 않거나 대상이 다르거나 임계 미달인 후보의 승격을 거부합니다. 정책 위반 탈출 0건 기준은 설정 항목이 아닙니다. 이는 두 에이전트 어느 쪽에도 권한을 부여하지 않으며, 카탈로그는 여전히 머지된 catalog-as-code PR로만 바뀐니다. [자율 규칙 발견](../rules-and-detection/rule-catalog-autonomous-discovery-ko.md#shadow-dwell-근거상류-구현)을 참고하세요.

Saga는 이제 종료된 각 shadow 감사 항목에 안정적인 관측 ID와 정책 위반 탈출 표시를
기록합니다. Var는 해당 레코드를 별도 사람 검토자의 대기열에 넣고 기존
`object.approval` 토픽으로 결과를 게시합니다. Saga는 검토된 감사 항목을 다시 게시하고,
Norns는 ID로 보존된 표본의 검토 상태를 갱신합니다. 재생과 반복 검토는 표본 수를 늘리지
않으며, 검토 경로는 최초 정책 위반 탈출 사실을 변경할 수 없습니다.
## 4. 에이전트 카탈로그
> **머신 판독용 원본 (single 정본)**: `PANTHEON_SPECS`
> ([`services/core-control-plane/src/fdai/agents/_framework/pantheon.py`](https://github.com/dotnetpower/fdai/blob/92f450e5a9aa276093335c798f5a5079013e84ec/services/core-control-plane/src/fdai/agents/_framework/pantheon.py)).
> 아래 표는 그 `AgentSpec` 항목들을 사람이 읽기 좋게 재구성한 것이다.
> 표와 코드가 다르면 **코드가 이긴다**.
> [`services/core-control-plane/tests/agents/test_pantheon_doc_parity.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_pantheon_doc_parity.py)
> 는 영어/한국어 문서의 15개 이름, 카탈로그 계층, 소유권, 주요 동작, LLM 플래그,
> 수명 주기 상태, 토픽 구독을 `PANTHEON_SPECS`와
> exact 비교하여 CI에서 표류를 감지합니다.
> 소유 객체 타입은 canonical machine token이므로 두 언어 표에서 번역하지 않습니다.

계층: `1` = 도메인 전문가, `2` = 파이프라인 (sensing / judgment /
operations / 인터페이스), `3` = 거버넌스 staff.

| 이름 | 역할 | 계층 | 소유 객체 types | 주요 동작 | Hot-path LLM? |
|------|------|-------|-------------------|-------------------|---------------|
| Odin | Master 플래너 | 3 | ArbitrationDecision | arbitrate_domain_conflict | no |
| Thor | 응답자 | 2 | ActionRun | 통제된 작업마다 하나의 `ActionRun`을 전달하고 수명 주기 상태를 기록합니다. ActionType을 직접 소유하지 않습니다 - §7.1 참조 | no |
| Forseti | Judge | 2 | Verdict, SecurityEvent, ArbitrationRequest, ProspectiveLineage | 판정과 정확한 실행 전 prospective lineage를 생성합니다. 근거가 있는 RCA는 별도 bus topic이 아니라 core causal-hypothesis projection으로 유지됩니다. 실행기 역할은 없습니다. | yes (T2 abstain 시만) |
| Huginn | Event Collector / 실시간 Resource 발견 | 2 | Event, Change | ingest_event, normalize_change; 서명된 operator-request 증적을 검증하고 off-path에서 비활성 schema-cluster 근거를 게시합니다 | no |
| Heimdall | Observer | 2 | Anomaly, Drift, Forecast, ForecastOutcome, RetrievalValidation, EvidenceConflict, RecoveryEffectObservation | detect_anomaly, detect_drift, 예측, close_forecast_outcome, publish_evidence_conflict_revision, observe_terminal_action_effect, relay_recovery_effect_observation, validate_retrieval_failure, validate_rule_generation, notify_admin_privilege_violation | no |
| Vidar | 복구 | 2 | Rollback | perform_rollback; DR failover 계약을 수락하거나 보류하고 rollback rehearsal 증적을 기록합니다 | no |
| Var | Approver | 2 | Approval | approve_action, reject_action; 서명된 전역 kill-switch 명령을 검증하고 공유 자율성 상한을 낮춥니다 | no |
| Bragi | Narrator | 2 | Conversation, Turn, UserPreference, HandoffEscalation, PostTurnReview | translate_intent; shadow 전용 intent-training 근거를 기록하며 활성화에는 별도 검토가 필요합니다 | yes (translator 만) |
| Saga | Auditor | 3 | AuditEntry, Issue | append_audit (누락 추적 정규화), escalate_to_github_issue; issue auto-close는 Mimir 승격 근거와 깨끗한 24시간 재발 없음 구간을 기다립니다 | no |
| Mimir | Rule 담당자 | 3 | Rule, Policy, PolicyActivationRequest, RuleGenerationBuildRequest, RuleGenerationBuildResult | promote_rule, revoke_rule, build_rule_generation; rule source를 polling하고 회귀 기반 승격 및 deprecation 근거를 기록합니다 | no |
| Muninn | Memory | 3 | StateSnapshot, ContextIndex | index_state, snapshot_state, seal_case_history | no |
| Norns | Learner | 3 | RuleCandidate, Pattern | propose_rule_candidate, analyze_case_history; 이슈를 변경하지 않고 비활성 quiet-window close_issue 적격성을 냅니다 | yes (off-path 배치 만) |
| Njord | 비용 | 1 | CostAnomaly | propose_cost_action을 수행하고 별도 `Budget` graph lifecycle을 유지합니다. | no |
| Freyr | 용량 | 1 | CapacityForecast, CapacityGraduationRecommendation | 범위가 제한된 표본으로 용량을 예측하고 Forseti를 통해 shadow/HIL scale proposal을 냅니다 | no |
| Loki | Chaos | 1 | ChaosExperiment, ResilienceScore | always-HIL chaos 제안 또는 보이는 hold를 예약하고 비활성 adversarial scenario 후보를 off-path에서 생성합니다 | no |

Heimdall은 결정론적 예측 에피소드 평가와 종결의 책임자이며 비공개 `heimdall_forecast.py`와 `heimdall_alert_window.py`가 계산과 범위가 제한된 에피소드/경고 구간 기록을 소유합니다.
Heimdall은 주입된 변환기를 통해 비활성 검토 패키지를 검토 필수 drift로 게시하며, 이때 shadow 상한을 적용하고 권한은 부여하지 않습니다. 대상은 provider schema drift와 코드 보안 검토(`heimdall_code_security.py`, [코드 보안 점검 결과](../operations/code-security-findings-ko.md#에이전트-소유권과-권한) 참조)입니다. Forseti는 이 drift를 사람 승인 결정으로 판정하며, 두 경로 모두 토픽이나 객체 유형을 추가하지 않습니다.
Heimdall은 소스 코드 보안 취약점 관찰을 책임지는 에이전트입니다. 스캐너, 로컬 폴더 스캔, Console 스캔 요청 작업자는 Heimdall에 엄격한 검토 패키지를 넘기는 기계적 작업자이며, 에이전트, 토픽, 객체 유형을 추가하지 않습니다. Heimdall의 `read_drift_status` 대화 도구는 기록된 검토를 상태 저장소에서 다시 읽으므로, 코드 보안 질문에는 저장소별 최신 검토로 답하고 경로, 코드, 스캐너 메시지는 포함하지 않습니다.
반복 이벤트의 권위 있는 이상 징후를 게시한 뒤 선택적 `incident_candidate_hook`이 정규화된 리소스, 이벤트 타입, 상관관계, 최대 심각도, 사유 코드, 모든 급증 근거 키를 조립 소유 `IncidentLifecycleWorkflow`로 보냅니다.
임계값 이상 징후를 게시하기 전에는 주입된 읽기 전용 `operational_evidence_hook`으로 보류 전용 Kubernetes 용량 점검 결과 같은 공급자 근거를 범위 안에서 첨부할 수 있지만 판단, 승인, 실행은 하지 않습니다. 공급자 실패는 구조화된 사용 불가 근거가 되며 이상 징후를 억제하지 않습니다.
비율 제한 구간의 상관관계 에피소드 하나는 최대 심각도의 이상 징후 하나를 만듭니다. 전체/리소스별 상한은 다른 리소스의 기록 제거를 방지합니다. 정기 하트비트, 정상 탐색, 임계값 이내 관측은 점검 결과나 Incident를 만들지 않습니다.
분산 추적 불연속에서는 Huginn이 범위가 제한된 감지기, 토폴로지, 홉, 추적 조각, 근거 참조, 구간 필드만 정규화합니다. Heimdall은 등록된 연속성 사유를 수락하고 이상 징후에 근거를 보존하며 Incident 후보에는 일반 반복 사유가 아닌 관측된 사유를 사용합니다.
작업처럼 보이는 입력을 포함한 알 수 없는 필드는 버립니다. 이 인계는 ActionType을 선택하거나 판단, 승인, 실행 권한을 부여하지 않습니다. Heimdall은 Incident를 쓰거나 새 객체 타입을 게시하지 않습니다.
명시적 `incident_correlation=correlate`, 상관관계, 근거, 활성 자동 열기, 충분한 심각도를 갖춘 후보만 워크플로로 전달하고 나머지는 이상 징후로 유지합니다. 워크플로는 `IncidentRegistry`가 감사된 기록을 쓰기 전에 근거를 다시 확인합니다.
훅 실패는 동작 횟수를 늘리고 재시도할 제한 구간을 보존하며 수락과 정책상 보류는 별도로 계수합니다. 운영 조립은 레지스트리를 복원하고 활성화된 훅을 연결하며 Operator는 Heimdall을 가장하지 않습니다.

Huginn은 실시간 리소스 발견과 정규화된 `Change` 기록을 소유합니다. Azure 생성/갱신/삭제 신호는 정본 Event Hubs Kafka 유입에서 정규화, 중복 제거, 상관관계 처리를 거쳐 `Event`가 됩니다. 영속 중복 제거는 최대 64개의 결정론적 shard로 분할한 정확한 용량의 원장을 사용합니다. 시작 시 lease, 재시도 payload 또는 event bus의 at-least-once 수락/checkpoint 경계를 바꾸지 않고 개정 번호 CAS를 통해 기존 단일 행 원장을 이행하고 압축합니다. 일반 claim 생성과 게시는 권한이 없는 전달 checkpoint이므로 각 이벤트를 감사 체인에 중복 기록하지 않으며, lease 복구와 기존 원장 이행은 계속 감사합니다. 권위 있는 이벤트 시각을 가진 IaC 계획, 릴리스 요청, 공급자 활동은 `object.change`도 만들며 Muninn이 결정 맥락용 불변 내용 기반 개정을 보존합니다.

원본 요청의 식별값에서는 Huginn이 덮어쓰는 최상위 `ingested_at` 수신 시각만 제외합니다.
원본 이벤트 시각, 중첩된 페이로드의 타임스탬프, 범위, 내용, 권한 필드는 같은 프로세스에서도
계속 충돌 검사에 포함합니다. 대기 중인 요청을 재시도할 때는 처음 정규화한 수신 시각을
보존합니다. 이전 다이제스트는 원본 요청이 정확히 일치한 뒤에만 감사 기록을 포함한
리비전 CAS로 갱신하며, 내용이 바뀐 이전 요청은 계속 보류합니다.

Huginn 유지보수는 이미 검증해 저장한 인벤토리 전달 대기 요청을 한 번에 최대 8건씩
별도로 재전달합니다. 임대 권한을 다시 확보하고 저장된 정규화 페이로드, 다이제스트,
원래 시각, 토픽별 게시 표식을 사용하며 원본 입력을 재구성하지 않습니다. Huginn 소유권과
`incident_correlation: none`을 유지하는 인벤토리 관측 유형만 대상입니다. 변환기나 버스가
연결되지 않으면 복구를 보류하며, 운영자 요청, 승인, 실행 메시지는 제외합니다. 실제 타입
이벤트를 게시한 후에만 완료하고, 중단 후 재시도해도 중복 효과를 만들지 않습니다.
원인이 된 `object.event`에 같은 정규화 Change 근거를 담아 토픽 간 도착 순서에 의존하지 않습니다. Forseti는 일반 규칙 판단 전에 계획된 변경의 영향을 제한된 범위에서 분석하고 Verdict 및 DecisionCase 근거에 보존합니다. 평가가 없거나 오래되었거나 실패했거나 검토가 필요하면 사람 승인을 요구합니다.
관측된 변경은 맥락일 뿐이며 런타임은 그래프 최신성으로 계획된 변경을 자동 허용할 권한을 제공하지 않습니다. 최신성에는 명시적인 문자열 출처, 시각, 정수 최대 유효 기간이 필요하며 불리언 기간을 포함한 잘못된 값은 실패 시 차단하여 사람 승인으로 낮춥니다.
일반 Verdict와 중재 DecisionCase는 같은 타입 지정 최신성 근거를 사용하므로 중재는 맥락 상한이 제거한 권한을 복구할 수 없습니다. 이 변환 결과는 작업 권한을 부여하지 않습니다.
Azure 파싱, 개별 보강, 영속 인벤토리 변환은 주입된 전달 책임으로 유지하며 Huginn은 Azure SDK를 가져오거나 인벤토리 데이터베이스를 쓰지 않습니다. 정기 인벤토리 동기화는 완전한 ARG/ARM 스냅샷으로 누락 신호를 복구합니다. 오래되거나 저하된 인벤토리는 사용 불가이며 Heimdall은 점검 결과만 게시하고 리소스를 확보하거나 조정을 시작하지 않습니다.
Huginn 상태는 discovery projection 결속 여부를 보고하고, 배포가 관측값을 제공할 때까지 전달 소유 cursor, backpressure 및 source-health 신호를 `not_observed`로 표시합니다. 관측값이 없는 상태를 정상 근거로 보고하지 않습니다.

15개 에이전트는 조립을 통해 SRE, ARB, FinOps를 담당합니다. 에이전트가 아닌 관찰 소비자는 소유 토픽의 재생/상태 근거를 보존할 수 있지만 판테온에 참여하거나 소유 객체를 게시하거나 판단, 승인, 실행하지 않습니다 (§6, §6.4, §7.6).
Forseti의 관찰 모드 ARB 실패 기록은 맥락/근거 수집 실패에도 전체 Change 다이제스트를 보존합니다. Core 런타임은 완전한 컨텍스트/근거 출처 쌍이 주입되었을 때만 루프를 제공하고, 배포 StateStore에 멱등성과 변환 경계를 유지하며, 중단된 변환은 재시작 후 명시적인 보류로 낮춥니다. 보류는 재생 가능하며 알 수 없는 의존성에서 승인이나 실행 권한을 얻지 않습니다.

### 4.1 Per-agent 작업 인벤토리

모든 에이전트는 **R**ecurring(예약 실행), **E**vent(타입 지정 포트 메시지), **M**eta(자체 상태와 개선), **X**-agent([명명된 워크플로](agent-workflows-ko.md))의 네 작업 범주를 수행합니다.

| 에이전트 | R (recurring) | E (이벤트) | M (meta) | X-agent |
|-------|---------------|-----------|----------|---------|
| Odin | 주간 portfolio 리뷰, priority-policy 튜닝 | Forseti 신호 에 arbitrate_domain_conflict | portfolio 결과 점수 self-audit | 7 (에이전트 상태), 2 (Predictive 규모) tie-break |
| Thor | execution-path 상태 검사, retry-strategy 캐시 예열 | 판정 전달, 롤백 트리거, rate-limit 강제 | 고위험 및 의무 전용 경로에서 executor I/O 전에 pre-flight simulation 증적을 기록합니다 | 1 (Cost-aware 교정), 2 (Predictive 규모), 11 (준비 상태), 12 (Scheduled Python) |
| Forseti | rule-cache 리프레시, 판정 coherence self-test, 최신 승격 인벤토리 세대를 활성 규칙 집합으로 평가하는 범위가 제한된 섀도 baseline 평가 ([설계](../rules-and-detection/framework-rule-evidence-ko.md#baseline-트리거)) | 이벤트 판단 (T0/T1/T2), domain_conflict 발행, SecurityEvent 발행 | novelty 표류 감지; 보존된 judgment what-if replay가 비활성 불일치 근거와 범위가 제한된 cost annotation을 기록합니다 | 1, 2, 5 (Security 에스컬레이션), 8 (Judgment coherence), 11, 12 |
| Huginn | 출처 상태 검사, 발견 커서/backpressure 검사, dedup 구간 유지 | 서명된 operator request를 포함해 Event 및 정규화된 변경 정규화 + dedup + correlate + publish | adaptive schema learning이 off-path 비활성 schema-cluster 근거를 게시합니다 | 모든 워크플로우에 피드 |
| Heimdall | anomaly 기준선 업데이트, 예측 리프레시, 발견 최신성/커버리지 탐색, T2 제안자 상태 증적 reduction, external-actor 리스트 리프레시, agent-health 탐색 | anomaly detect, 표류 detect, 최종 제안자 exhaustion correlate, 발견 성능 저하 correlate, SecurityEvent correlate, notify_admin | multi-signal 다신호 상관 | 1, 2, 3 (DR 훈련), 5, 7 (에이전트 상태), 9 (Rollback 예행 연습) |
| Vidar | rollback-path 검증, DR 준비 상태 점수, recovery-time SLI | perform_rollback; recovery-time 결과와 함께 DR failover 계약을 수락하거나 보류합니다 | 주입된 dry-run-only port로 shadow rollback rehearsal 증적을 기록합니다 | 3, 9 |
| Var | 승인 SLA 모니터, 승인자 가용성 tracking | HIL 카드 제시, 정족수 강제, 시간 초과 / 에스컬레이션 | 승인 출처 이력 기록 | 4 (재정의 -> 발견), 5, 11, 12 |
| Bragi | 만료 세션 정리, UserPreference 인덱스 리프레시 | NL 라우팅, multi-agent 집계, NL 렌더링 | 감사 근거와 검토된 활성화 경계를 갖춘 shadow 전용 intent-training 루프 | 7, 10 (Retrospective what-if), 12 |
| Saga | audit-chain 무결성 self-check, Mimir 승격 근거로 gated되는 issue-close 검사, 지문 인덱스 compaction | 덧붙이기 AuditEntry, escalate_to_github_issue, 재생 for reconstruction | 감사 체인 tamper 감지 | 모든 워크플로우 (감사) |
| Mimir | 주입된 읽기 전용 port를 통한 rule-source polling, regression suite, deprecation cycle | 룰 promote / 철회, cache-invalidation broadcast | freshness-score, stale-rule 감지, issue-close 승격 근거 | 4, 6 (인계 -> 기능), 8, 11 |
| Muninn | 스냅샷 교대, RAG 인덱스 재구축, 캐시 제거, case-history 보존 | Forseti 를 위한 맥락 fetch, 변경할 수 없는 변경 개정 번호 저장, Bragi 를 위한 상태 조회, 보존 틱 적용 | trending-query pre-warm, 온톨로지 교차 검증 | 판단을 touch 하는 모든 워크플로우 지원 |
| Norns | 시간당 배치 감사 분석, 스트리밍 pattern 추출 | pattern 신호, RuleCandidate publish, `object.rule-candidate`의 비활성 quiet-window close_issue 적격성 | 모델 성능 표류 감지 | 4, 6, 8 (Judgment coherence), 10 |
| Njord | 비용 인제스트 (daily), 예산 모니터, 비용 forecasting | 범위가 제한된 비용 샘플 -> anomaly, 시작할 때 수락된 보존 완료 USD 기준선을 복원하되 과거 finding은 다시 게시하지 않음, 예산 breach 경보, cost-advisor 조회 | RI / SP 최적화 제안 | 1, 2 |
| Freyr | 주입된 읽기 전용 sampler를 통한 반복 사용률 표본 추출과 용량 예측 및 sizing 분석 | 범위가 제한된 사용률 샘플 -> 예측, 용량 advisor 조회; 통제된 advisory-to-verdict 경로가 shadow/HIL 제안을 냅니다 | 다차원 용량 (CPU + IOPS + net + mem) | 2, 3 |
| Loki | 결정론적 반복 chaos 예약과 resilience-score refresh | 범위가 제한된 예약 트리거 -> always-HIL 실험 제안 또는 보이는 hold, 범위가 제한된 정규화 score Event -> 검증된 cross-vertical 후보, blast-radius 계산 | off-path adversarial scenario generation은 범위가 제한되고 회귀로 검증되며 감사되고 비활성이며 기본 바인딩이 없습니다 | 3, 9 |

Bragi의 비활성 학습은 수정 대상 표본만으로 후보를 만듭니다. 독립 검증 표본의 입력 해시는
학습 입력과 겹칠 수 없으며, 표본마다 원본 기준값을 보존한 평가 하나를 요구합니다. Mimir는
승격 이후 완료된 회귀만 이슈 종료 근거로 전달하며, 미래 시각과 승격 전 실행을 거절합니다.
이 검사는 누락된 근거 생산자를 연결하거나 활성화 또는 이슈 종료 권한을 부여하지 않습니다.

Bragi 학습의 실행, 게시, 단계 식별자는 동의 참조, 후보 근거 계보, 평가 결과와 검토된 승격
입력을 포함한 전체 내용 스냅샷에 결속됩니다. 같은 내용을 재생하면 같은 식별자를 사용합니다.
내용이 바뀌면 기존 보존 구간 안에서 감사된 단계를 별도로 기록하며, 런타임 라우팅을 바꾸지
않습니다.
평가기에는 원본과 분리한 사본을 전달합니다. 기준 또는 후보 리비전이 바뀌면 저장과 게시 전에
거절하며, 평가기가 보관한 참조로 반환된 후보를 바꿀 수도 없습니다.

표준 런타임 조립은 `FDAI_BRAGI_INTENT_TRAINING_EVIDENCE_PATH`와
`FDAI_BRAGI_INTENT_TRAINING_EVIDENCE_SHA256`으로 검토된 비활성 학습 배치 하나를 연결할 수
있습니다. 범위가 제한된 일반 파일은 `FDAI_SOURCE_REVISION`과 일치해야 하며, 동의를 확인한
해시 전용 표본, 외부에서 만든 완전한 평가 결과, 서로 다른 평가자·검토자 principal 해시와
검토된 승격 입력 하나를 포함합니다. 설정하면 시작 과정에서 Bragi의 기존 학습 경로를 한 번
호출하고 보존되는 `shadow_ready` 근거만 게시합니다. 설정이 없으면 미연결 상태를 유지합니다.
일부 설정만 있거나 오래됨, 내용 변경, 독립성 위반, 불완전함, JSON 타입 치환이 있으면 시작에
실패합니다. 이 어댑터는 모델을 실행하거나 의미 정확성을 입증하거나 런타임 라우팅을 바꾸거나
후보를 활성화하지 않으며 Bragi의 변환 전용 역할도 넓히지 않습니다.

표준 런타임 조립은 Mimir의 승격, 회귀, 폐기 포트를 배포 환경에서 검토한 하나의 불변 근거
파일에 연결할 수 있습니다. `FDAI_MIMIR_MAINTENANCE_EVIDENCE_PATH`는 크기가 제한된 일반
파일의 절대 경로를 지정하고, `FDAI_MIMIR_MAINTENANCE_EVIDENCE_SHA256`은 정확한 바이트를
고정하며, 원본 리비전은 `FDAI_SOURCE_REVISION`과 같아야 합니다. 닫힌 형식의 매니페스트는
각 승격을 완료된 회귀 하나와 연결하고 스냅샷 전체에 검토 참조 하나를 적용합니다. 설정이
없으면 미연결 상태를 유지합니다. 일부 설정만 있거나 오래됨, 내용 변경, 크기 초과, 중복 키,
JSON 타입 치환이 있으면 시작에 실패합니다. 이 어댑터는 검토된 결과를 읽을 뿐입니다. 독립
검토나 회귀 검사를 수행하거나 Rule을 승격·폐기하지 않으며 이슈 종료 권한도 부여하지 않습니다.

Loki의 비활성 생성기와 고정 회귀 표본도 검토된 하나의 불변 파일에 연결할 수 있습니다.
`FDAI_LOKI_SCENARIO_EVIDENCE_PATH`와 `FDAI_LOKI_SCENARIO_EVIDENCE_SHA256`은 크기가
제한된 일반 파일을 고정하며, 파일의 원본 리비전은 `FDAI_SOURCE_REVISION`과 같아야 합니다.
닫힌 스냅샷은 일정, 시나리오, 근거, 커버리지 식별자의 중복을 거절하고 활성 카탈로그에 있는
ActionType만 허용합니다. 생성은 정확한 검토 설계 참조를 전달한 명시적 비활성 호출에서만
실행됩니다. 이 연결은 실행을 예약하거나 승인을 요청하거나 Chaos를 실행하거나 복구를 검증하지
않으며 Loki의 자문 역할도 바꾸지 않습니다.

Saga는 보존된 감사 발신함의 내용을 게시 전에 정규 JSON 해시로 비교합니다. 같은 키로 정수를
불리언이나 실수로 바꾸는 경우를 포함해 중첩된 JSON 타입을 바꾸면 게시하지 않고 거절하며,
보존된 기록도 변경하지 않습니다. 대기, 게시 권한 확보, 게시 완료 상태에서 내용이 같은 재생은
계속 허용합니다. 이 무결성 수정이 전체 복제본 감사 체인의 수락이나 원격 GitHub App 작업
식별자의 검증을 대신하지는 않습니다.
보존 정리는 게시 완료 기록에만 원자적으로 적용하며 최근 완료 식별자 1,024개를 유지합니다.
새 게시가 완료되어도 오래된 대기 또는 게시 권한 확보 상태의 감사 기록은 삭제하지 않습니다.

Saga 내부 감사 체인은 기존 검증 완료 head 키에 닫힌 형식과 내용 해시를 가진 스키마 v2 기록을
저장합니다. 항목을 추가할 때마다 복제본이 공유하는 리비전을 검증하고, StateStore의 감사 포함
CAS로 다음 head와 감사 행을 함께 확정합니다. 인스턴스 내부에 저장한 head는 신뢰하지 않습니다.
로컬 대기열은 별도의 30초 대기 기한 아래 대기 중인 추가 요청을 최대 256개까지 받습니다.
이후 실제 작업의 재시도는 최대 여덟 번과 2초 기한으로 제한합니다. 기한 안에 시작한 원자적
감사 포함 CAS는 transaction 정리 중 취소하지 않고 확정 또는 rollback 중 하나로 명확히 끝냅니다.
실패하거나 취소되면 확정되지 않은 항목을 로컬 복사본에 공개하지 않습니다. 공유 기록은 검증된
앞부분의 기준 해시와 함께, 해시만 담은
최근 항목 최대 512개를 512KiB 안에 보존합니다. 로컬 상관관계 조회는 이 보존 구간만 다루며,
앞부분이 로컬 조회 범위를 벗어나면 전체 이력 검증을 제공할 수 없다고 명시합니다.

일시적인 추가 처리량 제한이 발생하면 Saga는 브로커 수신 확인 전에 인증된 원본 메시지를
지속성 있는 복구 수신함에 보존합니다. 시작 및 유지 작업은 오래된 대기 메시지나 임차 기간이
만료된 메시지를 제한된 묶음으로 복구합니다. 리비전으로 보호한 120초 임차 권한과 주기당
30초 예산을 적용합니다. 복구 완료 기록만 정리하며, 대기 입력은 삭제하지 않습니다.
체인 무결성 오류는 여전히 차단하며, 감사 추가가 성공하기 전에는 감사 봉인을 발행하지 않습니다.
문서 원본 조정은 동일한 봉인 결정을 다시 전달할 수 있지만, 워커 효과 점유와 사람 승인
게이트는 모두 유지합니다.
[문서 복구](../interfaces/document-ingestion-agent-ownership-ko.md#처리량-제한과-게이트-상태-복구)를
참조하세요. 이 로컬 동작은 배포 환경의 정상 상태 처리량을 입증하지 않습니다.

이전 형식에서 이행하려면 먼저 모든 구버전 Saga writer를 중지해야 합니다. 이미 실행 중인
구버전 writer가 저장한 head를 새 reader만으로 차단할 수는 없습니다. 선택적 StateStore 감사
reader는 체인 자체의 감사 기록이 최대 512개라는 점을 오래된 순서로 확인하고(모든 구성요소가 같은 감사 테이블에 쓰므로 체인 전용 읽기를 제공하는 reader는 한도 전에 데이터베이스에서 거르며, 다른 구성요소의 행은 한도에 포함되지 않습니다. 그래서 새 런타임은 관련 없는 감사 행이 얼마나 많아도 체인을 시작하고, 이 읽기가 없는 reader는 더 엄격한 전체 행 한도를 유지합니다),
Saga 순번의 연속성, 페이로드 해시와 기존 체크포인트를 검증해야 합니다. reader가 없거나 이력이
잘렸거나 분기됐거나 체크포인트가 맞지 않으면 원본 감사 기록을 바꾸지 않고 보류합니다. 더 긴
이력은 head를 임의로 만들지 않고 별도로 검토한 이행 절차가 필요합니다. 이행 후 새 복제본은
확정된 리비전을 공유하지만, 로컬 검사가 혼합 버전의 순차 배포나 실제 배포 환경의 이행 수락을
입증하지는 않습니다.

명시적인 [감사 복구 절차](../../runbooks/pantheon-audit-recovery-ko.md)는 전체 30초 기한 안에
Saga 레코드 최대 50,000건과 원본 JSON 64 MiB를 검증합니다. 기존 체크포인트가 유일한 체인과
그 후속 기록을 선택하며, 독립된 시작점에서 만들어진 다른 이력도 감사 로그에 남깁니다.
손상, 선행 기록 누락, 선택한 체인의 분기, 계획 변경이 있으면 복구를 차단합니다. 적용할
계획의 다이제스트를 고정하고 평소와 같은 순서로 체크포인트와 공통 감사 추가 잠금을 획득한
뒤, v2 체크포인트와 수행 주체를 명시한 변환 증적을 원자적으로 저장합니다. 근거를 초기화하거나
권한을 수반하는 메시지를 재처리하지 않습니다.

표준 Core는 기본적으로 StateStore 이슈 어댑터를 유지합니다. 명시적으로
`FDAI_SAGA_GITHUB_ISSUES_ENABLED`를 선택하면 정확한 단일 저장소 readback과 최소 권한인
`issues: write`, `metadata: read` 투영을 확인한 뒤 Saga에 GitHub App 어댑터를 연결할 수
있습니다. 이 어댑터는 기존의 전역 작업-지문·내용 결속을 보존하고, StateStore 공유 점유로
지문별 작업을 직렬화하며, 해시만 포함한 숨은 원격 표식을 쓰고 GitHub이 부여한 이슈·댓글
식별자를 독립적으로 다시 읽습니다. 원격 효과 뒤 readback이 실패하면 표식으로 재시도하므로
두 번째 이슈를 만들 수 없습니다. 정적 토큰, 불완전한 App 자격 증명, 바뀐 작업 내용, 모호한
세대 또는 일치하지 않는 저장소 범위는 안전하게 차단합니다. Saga는 계속 Issue와 감사의
소유자이며, 어댑터는 병합, 승격, 승인 또는 실행 권한을 부여하지 않습니다. 실제 GitHub App
설치, 네트워크, 복제본 재시작과 원격 수락 근거는 배포 환경이 제공해야 합니다.

Forseti의 what-if 비교는 규칙 없음으로 보류한 경우를 포함해 당시 기록된 ActionType과 판정
테이블 해시를 보존합니다. 현재 규칙으로 원래 작업을 채우거나 출처 해시를 바꾸지 않습니다.
기존 Forseti StateStore가 연결되면 닫힌 형식과 내용 해시를 가진 최대 512개 CAS 창으로
제한된 v1 비교 입력을 재시작과 복제본 사이에 보존합니다. 저장소 실패나 손상은 원래 판정을
바꾸지 않고 비교를 보류합니다. 비교 전달도 기존 StateStore를 사용하며 첫 결과를 요청,
대체 테이블 해시와 표본 상한에 고정합니다. 닫힌 최대 512건·512KiB 구간 안에서 완료 요청의
재시작·복제본 중복을 억제합니다. 완료 기록만 정리할 수 있으며 미완료 결과는 시작과 유지
작업에서 복구합니다. 브로커 수락과 확정 사이에 종료되면 기존 최소 한 번 전달 계약에 따라
같은 bytes와 키를 재전달할 수 있습니다. 전체 맥락 재생과 배포 프로바이더 수락은 별도입니다.

표준 초기화는 `FDAI_FORSETI_REPLAY_EVIDENCE_PATH`와
`FDAI_FORSETI_REPLAY_EVIDENCE_SHA256`으로 배포 검토를 마친 과거 보관 기록 하나를 추가로
연결할 수 있습니다. 범위가 제한된 일반 파일은 `FDAI_SOURCE_REVISION`과 일치해야 하며, 완전한
유한 시간 구간 하나, 정확한 검토 참조와 근거 매니페스트, 오래된 항목부터 정렬된 비교 입력 최대
4,096개를 선언해야 합니다. 명시적 what-if 요청은 정확한 보관 기록 참조를 선택합니다. 해당
보관 기록을 사용할 수 없거나 참조가 다르면 최근 512개 구간으로 대체하지 않고 보류합니다.
게시되는 비활성 Verdict는 보관 기록 해시, 리비전, 검토, 시간 범위와 근거 참조를 고정합니다.
이 읽기 전용 연결은 과거 근거를 만들거나, 배포가 완전한 보관 기록을 제공했다고 인증하거나,
Forseti의 판단자 역할을 바꾸거나, 데이터베이스·브로커 수락을 입증하지 않습니다.

Thor는 명시된 대상 선언이 비어 있으면 다른 리소스로 대신 실행하지 않고 보류합니다.
단일 선언 대상은 `resource_id`와 정확히 일치할 때만 기존 단일 작업 경로를 사용합니다.
리소스가 없거나 충돌하면 실행기를 호출하지 않고 보류합니다.

### 4.2 Per-agent KPI (성공과 성능 저하 신호)

표준 시작 구성은 Loki의 기존 반복 제안 포트에 사용할 명시적 `FDAI_LOKI_SCHEDULE_JSON`
선언을 받습니다. 로더는 시간대가 있는 기준 시각과 제공된 근거 참조를 보존하고, 불완전하거나
알 수 없는 필드와 미등록 또는 비-Chaos 작업을 거절하며 합성 일정을 만들지 않습니다.
선언은 승인, 검증된 복구, 승격 또는 Chaos 실행 권한을 부여하지 않습니다. 기존의 항상 사람
승인을 요구하는 경계와 shadow 경계는 바뀌지 않습니다.

모든 에이전트는 상태 스냅샷마다 [측정 파이프라인](../architecture/goals-and-metrics-ko.md)에 이 지표를 보고하여 shadow -> enforce 승격을 결정론적으로 평가하도록 합니다.
결과 근거가 부족하면 `value: null`과 명시적 근거 상태를 사용하며 승격 게이트는 이를 0이 아닌 실패로 처리합니다.

| 에이전트 | 성공 KPI | 성능 저하 KPI (조기 경고) |
|-------|----------|----------------------------|
| Odin | cross-vertical 충돌 해결 시간, portfolio 목표 달성 | tie-break 재발률 |
| Thor | 실행 성공률, 실행 지연 p99 | 롤백 트리거 율, race 실패 |
| Forseti | post-hoc 재정의 대비 판정 정확도, T2 에스컬레이션 비율 (목표 < 10%) | mixed-model 불일치율, grounding 누락률 |
| Huginn | 이벤트 처리 지연 p99, 발견 전달 지연 p99, dedup 정확도 | 스키마 매칭 실패율, 발견 커서 lag |
| Heimdall | anomaly 정밀도 + 재현율, 예측 MAPE, 발견 커버리지 감지, T2 제안자 복구 감지 | false-positive 비율, missed critical, stale 인벤토리 감지 지연, 제안자 exhaustion-to-HIL 지연 |
| Vidar | 롤백 성공률, MTTR | rollback-path 검증 실패 |
| Var | HIL SLA 준수율, 정족수 준수 | 만료율, 반복 에스컬레이션 |
| Bragi | 라우팅 정확도 (post-audit), 세션 만족도 | 인계 비율 (목표 < 5%) |
| Saga | 감사 체인 무결성, 재생 성공 | audit-gap 감지 |
| Mimir | 룰 최신성 점수, 승격 통과 비율 | shadow-fail 율, stale-rule 비율 |
| Muninn | 맥락 fetch p99, 캐시 적중 비율 | cache-miss 재계산 시간 |
| Norns | 룰 후보 채택률, pattern 유효성 | false-pattern 비율 |
| Njord | 비용 예측 MAPE, saving 실현 | budget-breach 미검출 |
| Freyr | 용량 예측 오차, over / under 프로비저닝 | 규모 race, 제한 이벤트 |
| Loki | 실험 blast-radius 준수, 복원력 향상 델타 | unplanned side-effect, 실험 실패 |

**시스템 수준 KPI** (Odin portfolio 리포트):

- **자율성 ratio** - auto vs HIL vs 거부 분포 (목표: auto 상승, 거부
  감소).
- **인계 conversion 비율** - issue -> RuleCandidate -> promoted.
- **Cross-vertical 액션 ratio** - single vs multi-vertical 액션.
- **발견 velocity** - 새 룰 / 기능 승격 속도 (weekly).

### 4.3 Per-agent 성능 저하 정책

에이전트 자체가 실패하거나 저하될 때 선언된 안전 동작. Anti-pattern §11 은
이것들을 nothing 으로 collapse 하는 것을 금지.
시작할 때 Huginn은 보관된 게시 및 최종 중복 제거 키를 한 번의 범위가 제한된 정렬과
삽입 순서를 보존하는 이동으로 기존 순서대로 복원합니다. 복구는 계속 멱등적이며, 최소값을
반복 선택하거나 목록에서 반복 제거하여 이벤트 루프를 차단하지 않습니다.

| 실패한 에이전트 | 영향 | 안전 성능 저하 |
|---------------|------|-----------------|
| **Saga** | 감사 불가 | **HARD FAIL**: 새 변경 허용 안 됨; 전체 시스템 shadow 로 강등 |
| **Vidar** | 롤백 불가 | Thor 가 새 auto 실행 거부; 모든 새 액션 shadow 로 강등 |
| **Forseti** | 판단 정지 | Huginn / Heimdall 은 계속 publish (Kafka retain); 판정 대체 경로 없음 (판사 없이 판단 불가); 운영자 경보 |
| **Odin** | cross-vertical 중재 누락 | Forseti가 Odin의 출시된 성능 저하 정책을 적용하고 자신이 제기한 중재를 ActionType도 개시자도 승리 영역도 조치 권한도 없는 종결 HIL 판정으로 닫으므로, 소유자 없는 중재가 열린 채로 남지 않고 두 번째 arbiter도 세우지 않습니다. Forseti가 중재 요청을 게시할 수 없으면 대체 판정은 원래 요청을 담아 Saga가 감사할 수 있게 하며, Thor는 `arbitration_owner_unavailable`을 비작업으로 처리합니다. |
| **Thor** | 실행 정지 | 판정 큐잉; 판정 TTL 만료 시 stale 폐기 (republish 시 재판단) |
| **Huginn** | 인제스트 정지 | Kafka 보존 이 이벤트 보존; Huginn 복구 시 체크포인트 부터 재개 (멱등적) |
| **Heimdall** | 감지/효과 관측 정지 | 읽기, 거부, shadow judgment는 계속; Heimdall 관측이 필요한 새 상태 변경은 차단되고 기존 결과는 pending, RBAC 거부는 감사 |
| **Var** | HIL 차단 | HIL 큐 보존; 시간 초과 자동 확장; admin 경보; 승인 없이 이미 A1/A2 조건을 충족한인 액션만 계속하며 HIL과 A3-E는 실행 불가 |
| **Bragi** | 대화 차단 | 운영자 는 콘솔 읽기 전용 화면 + 직접 감사 조회 로 대체 경로 |
| **Mimir** | 룰 업데이트 정지 | 캐시된 룰 계속; Forseti 가 stale-rule 경고; 새 룰 업데이트 지연 |
| **Muninn** | 맥락 불가 | 읽기, 거부, shadow judgment는 계속; context-dependent 상태 변경은 알 수 없음으로 차단하고 "맥락 사용 불가" 감사 |
| **Norns** | 학습 정지 | 즉시 영향 없음 (off-path); 장기 미가동 시 발견 velocity 저하 경고 |
| **Njord / Freyr / Loki** | 도메인 자문 누락 | Forseti 가 해당 도메인 액션 을 HIL 로 강등 |

공통 규칙:

- **느린 프로바이더와 실행기 대기는 범위가 제한됩니다**. 멈춘 감사 기록기, 아키텍처 검토기,
  롤백 실행기, 전문 에이전트 프로바이더 또는 핸들러 후크는 브리지 취소만 안전 경로로 삼지
  않고 `execution_unknown`, 보류 또는 사람 승인 (HIL) 검토 같은 가시적인 실패 시 안전한
  결과로 끝납니다. Thor는 해당 리소스의 느린 실행 뒤에서 기다리지 않고 영속 리소스 점유를
  기준으로 같은 리소스 경합을 즉시 보고합니다.
- **Saga와 Vidar는 변경의 필수 의존성**입니다. 최종 소비자/상태 실패는 재시작 전까지 sticky shadow를 강제합니다. Noncritical 최종 소비자는 해당 에이전트만 degrade하고 형제는 계속 실행하며 상태는 false 하트비트 대신 exact 에이전트/토픽 상태를 기록합니다. Unified 동시성 테스트는 15개 소비자 신원과 same-topic non-stealing 동시 확산을 pin합니다.
- **판단자 / 실행자 / 감사자 triad 중 하나라도 누락** 시 새 변경 을
  shadow 로 강등.
- **Noncritical sensing 성능 저하**은 읽기, 거부, 큐 및 shadow 경로만 보존할 수 있습니다.
  Vidar는 변경 필수 의존성이고 Var는 HIL 및 A3-E 충족 여부를 별도로 통제합니다.
- **Var를 사용할 수 없으면 승인을 가시적으로 보류합니다.** HIL은 Var가 처리할 수 있을 때만
  라우팅합니다. Var를 사용할 수 없으면 종결 보류 상태는 `hil_held_approver_unavailable`이며,
  조치 없는 no-rule HIL 판정은 승인할 수 없는 티켓을 만들지 않고 실행하지 않는 triage 결과로
  닫힙니다.
- 모든 성능 저하는 Odin의 portfolio 리포트에 표시합니다(워크플로우 7). 독립적으로 관측되지
  않은 성능 저하 메커니즘은 정상이나 실패가 아니라 `not_observed`로 보고합니다.

### 4.4 작업 계층 분류 (per-task LLM 정책)

예측이나 적응 작업에 항상 LLM이 필요한 것은 아닙니다. 아래 §4.1 작업별 계층은 임의의 T2 승격을 방지합니다.

| 작업 | 올바른 계층 | 이유 |
|------|-------------|------|
| Heimdall 예측 | T1 (ARIMA / smoothing) | 통계로 충분, 재현 가능 |
| Norns 스트리밍 pattern | T1 (clustering) | 실제 운영 신호 은 결정론적 순위 필요 |
| Norns 배치 요약 | T2 (off-path only) | 주간 리포트에 LLM OK, hot-path 절대 안 됨 |
| Bragi 의미 변환 | 범위가 제한된 T1 구조화 판단, 선택적 T2 재시도 후 인계 | 스키마 검증과 정확한 capability projection이 authoritative함 |
| Mimir 룰 초안 | T2 (off-path, human-reviewed) | novel 룰 은 LLM OK; sign-off 는 사람 |
| Forseti 판정 coherence | T0 (SQL) + T1 (임베딩) | 과거 판정 는 구조화된 감사 로그 |
| Var assisted 결정 | T0 (링크 유사 사례) + T2 (요약, off-path) | 카드는 요약 carry; 사람이 결정 |
| Huginn 스키마 학습 | T1 (배치 clustering) + T2 for 승격 | 실시간 정규화는 T0 유지 |
| Loki adversarial | T1/T2 off-path only | 범위가 제한된 off-path 설계, 회귀, 감사 계약을 구현했으며 기본 binding은 없습니다. 실행은 결정론적이고 HIL-gated 상태를 유지합니다 |

명시된 LLM 호출 경계는 Bragi 변환, Forseti T2 판단 보류, Norns의 응답 경로 밖 배치입니다. 다른 주요 실행 경로에 LLM 호출을 추가하면 이 정책을 위반합니다.

## 5. 온톨로지 통합

`Agent`는 `/ontology/graph`의 일급 온톨로지 타입이므로 조직도와 데이터 소유권을 다른 타입과 함께 조회할 수 있습니다.

```yaml
object_type: Agent
properties:
  name: string                     # "Odin", "Thor", ...
  layer: enum                      # domain | pipeline | governance
  reports_to: Agent?               # 조직도 edge
  owns: [ObjectType]               # 버스 single-writer; publishes가 여기서 파생
  executes: [ActionType]           # action-ontology.md 참조
  initiates: [ActionType]          # propose 가능 (§7.1)
  subscribes: [Topic]              # typed-port 구독
  publishes: [Topic]               # typed-port 발행
  question_domains: [string]       # NL query 카테고리 (§6.3)
  owns_code_paths: [glob]          # self-introspection 용 RAG 범위 (§8)
  llm_bindings: [ModelId]          # 이 에이전트가 호출 가능한 모델
  rate_limits:
    proposals_per_minute: int
    proposals_per_hour: int
```

`object_type`은 그래프 인스턴스를 생성/종료할 정확히 하나의 `Agent`를 `owner`로 지정하는 선택적 `lifecycle` 블록을 선언할 수 있습니다. 이 의미 쓰기 레지스트리는 `object.<type>` 게시자를 정하는 §4의 이벤트 버스 `owns` 레지스트리와 별개입니다.
타입은 한쪽, 양쪽 또는 어느 쪽에도 속하지 않을 수 있으며 `lifecycle`이 없으면 두 번째 쓰기 권한도 추가되지 않습니다. 현재 목록과 해석 규칙은 [운영 온톨로지 - 에이전트 소유권](../architecture/operating-ontology-ko.md#에이전트-소유권)을 참조하세요.

## 6. 통신 계약

판테온은 Event Hubs `:9093`의 Kafka 또는 프로세스 내 로컬 어댑터인 기존 `EventBus` wire를 사용합니다. Heimdall은 한 준비 상태 검사의 여섯 차원이 모두 도착한 뒤 Drift를 게시하며 Muninn은 엄격히 더 새로운 스냅샷만 수락합니다. [알림 과다 수신 관리](../operations/alert-noise-governance-ko.md)는 Huginn에서 중복 제거 전에 요청을 인증합니다. 인스턴스별 framework mixin은 Heimdall/Forseti의 `object.event`/`object.drift`와 Thor의 `object.action-run` 콜백을 보존하며 역할, 토픽, 독립 증명 및 권한 경계를 바꾸지 않습니다.
Huginn은 자체 표준 시간대 UTC 시계로 수집 시각을 기록하며 이 경계에 생산자 시각을 신뢰하지 않습니다. 반복 Event 에피소드에서는 비어 있지 않은 각 Event `idempotency_key`를 한 번만 계산하고 신뢰하는 수집 시각보다 늦지 않은 유효한 출처 Event 시각이 있으면 이를 사용합니다. 따라서 at-least-once 전달, 지연된 재생 또는 미래 시각으로 Heimdall 임계값을 조작할 수 없습니다. 중복 Event는 횟수를 늘리지 않으면서 완료되지 않은 게시나 수명 주기 인계를 다시 시도할 수 있습니다. 각 anomaly 게시는 에피소드와 심각도별로 범위가 제한된 키 하나를 사용하므로 downstream 재시도도 멱등성을 유지합니다. 수락된 에피소드는 조용한 반복 구간이 지난 뒤에만 같은 심각도의 후보를 다시 만들며, 다음 에피소드에는 별도의 불투명 신원을 부여하므로 종료된 Incident가 재발을 흡수하지 않습니다.
최선 노력 `AgentHandlerObserver`는 전달, judgment, 실행을 변경하지 않고 핸들러 수명 주기를 보고합니다. 로컬 조립은 SSE로, deployed 조립은 shared 단계 토픽으로 게시해 Operator API가 중계합니다. 관측 대상은 등록된 15개 에이전트뿐이며, 같은 브리지로 구독하는 내부 프레임워크 principal은 에이전트 활동을 투영하지 않고 전달도 영향을 받지 않습니다. `recovery-effect-observer`가 그런 principal 중 하나로, 버전이 지정된 `workflow.recovery.effect_observed.v1` 관측을 Workflow 복구 수집 지점으로 전달하는 전용 소비자 그룹입니다. 이 주체는 어떤 객체 타입도 소유하지 않고 아무것도 발행하지 않습니다. 외부 관측은 스스로 도달하지 못합니다. Huginn이 원시 신호를 `object.event`로 정규화하면, 최종 효과 관측자인 Heimdall이 Huginn이 생산했음을 입증하고 선언된 필드만 범위를 제한해 자신이 소유한 `object.recovery-effect-observation` 토픽으로 중계하며, 이 소비자 그룹은 그 토픽만 읽습니다. 이 중계는 유일한 특권 실행기가 결코 발행할 수 없는 관측자 소유 경로에 근거를 붙잡아 두고, 수집 지점은 영구 저장 전에 버스가 찍은 `producer_principal`을 다시 인증합니다. Heimdall의 중계는 출처와 형태만 입증하며, 효과를 검증하지 않고 어떤 권한도 부여하지 않습니다.
### 6.1 타입이 지정된 포트

객체 타입마다 `object.<type>` 토픽 하나를 사용합니다. 모든 메시지는 `correlation_id`, `idempotency_key`, `producer_principal`을 carry하며 Thor는 `correlation_id:state`로 retry-safe 전이를 유지합니다.
버스는 인증된 `producer_principal`과 정수 `envelope_schema_version`을 기록하고 페이로드의 `schema_version`은 보존합니다. 변경은 비어 있지 않은 `correlation_id`, `resource_id`, `idempotency_key`가 필요합니다. 이 인증된 버스 경로 밖에서 기록하는 운영 감사 행은 기계 실행자 `actor`를 보존하고 책임 Pantheon 구성원을 `owner_agent`로 별도 기록하며 `producer_principal`을 만들어내지 않습니다. Saga의 영속 감사 체인 복사본은 `actor: Saga`를 기록하고, 감사 대상 페이로드나 다이제스트를 바꾸지 않은 채 인증된 원본 발행자를 `principal`에 보존합니다.
Saga는 공유 리비전을 사용해 공급자 기반 감사 항목 추가를 직렬화하고 head와 감사 행을 원자적으로 확정합니다. 범위가 제한된 로컬 복사본은 확정 뒤에만 공개하므로 최종 상태 관측이 영속 감사 근거보다 앞설 수 없습니다.

#### 범위가 제한된 no-op 결정 집계

Saga는 인증된 Forseti `object.verdict` 중 `reason: no_rule_match`,
`risk_verdict: hil`, 빈 `action_type`, `resolved_autonomy_ceiling: shadow_only`를 만족하고,
비어 있지 않은 문자열 `resource_id`와 `correlation_id`가 있으며 `action_id`가 없는 기록만
집계할 수 있습니다. 대상 digest는 `resource_id`의 정확한 UTF-8 바이트에 적용한 SHA-256입니다.
Source digest는 감사 체인의 엄격한 정본 JSON SHA-256을 사용하며, 이때 `resource_id`,
`correlation_id`, `idempotency_key`를 제거합니다. 그룹 digest는 같은 정본 JSON SHA-256을
적용한 `_digest({"schema_version":"1.0.0","subject_digest":subject_digest,"source_digest":source_digest})`입니다.
판정 내용이나 대상이 다르면 별도 그룹으로 집계합니다. 정규화 버전을 고정하므로 원본
`correlation_id`가 달라도 집계 ID는 동일하게 유지됩니다.

영속 대기 원장 한 행에는 스키마 버전과 revision, 최대 64개의 집계 기록을 저장합니다.
각 기록은 `group_digest`를 키로 하며 `subject_digest`, `source_digest`, `count`, Saga가 UTC로
받은 `first_seen_at` 및 `last_seen_at`을 포함합니다. Saga의 시계가 뒤로 조정되면
`last_seen_at`은 지금까지 관측한 시각 중 가장 늦은 값을 유지하며, 해당 전달도
`count`에 포함됩니다.
`count`는 고유한 원본 판정 수가 아니라
재전달을 포함해 Saga가 인증한 메시지 전달 횟수입니다. Saga는 처리 전에 `idempotency_key`
중복을 제거하지 않으므로 같은 키로 재전달된 메시지도 별도 전달로 셉니다. 이는 현재 메시지별
감사 기록 동작과 일치합니다.
각 전달은 compare-and-set으로 원장을 갱신합니다. 재시작하면 영속 count를 읽으며 이미
임시 저장한 전달을 다시 계산하지 않습니다. 이 원장은 체인 항목이 아닌 임시 저장 기록입니다.
집계 경로를 사용하려면 일반 상태 CAS와 함께 선택적 `StateStorePairAuditWriter` 기능도
필요합니다. 이 기능이 없는 어댑터는 각 메시지를 개별 감사 항목으로 계속 추가합니다.

감사 기능이 영속적이고 집계 원장 snapshot을 읽을 수 있으며, 대기 집계 그룹과 감사 inbox,
감사 outbox 수가 모두 0일 때만 health의 `audit_completeness.status`가 `complete`입니다.
그 외에는 `incomplete`로 표시합니다. `pending_verdict_aggregates`는 대기 그룹 수입니다.
`pending_verdict_aggregate_revision`은 마지막으로 성공적으로 읽거나 커밋한
snapshot의 revision입니다. `pending_verdict_aggregate_readable`은 health 확인에서 원장을
성공적으로 읽었는지 나타냅니다. 읽기에 실패하거나 아직 성공한 snapshot이 없으면
`incomplete`를 보고합니다.
이전의 `complete` snapshot이 최신 읽기 실패를 가리지 않습니다. 이 상태는 Saga 인스턴스별
snapshot이지 실시간 전역 상태를 뜻하지 않습니다. 체인 검증 KPI는 봉인된 체인 구간만
설명합니다.

Saga는 대기 집계가 있는 대상에 다른 기록을 추가하기 전에 해당 대상의 집계를 최대 64개
봉인합니다. 이전 집계가 남아 있거나 봉인에 실패하면 기록 순서를 바꾸어 추가하지 않고 기존
감사 inbox에 메시지를 보류합니다. 새 그룹이 64개 한도에 도달하면 Saga는
`first_seen_at`, `group_digest` 순으로 가장 오래된 그룹부터 봉인합니다. 이 봉인에 실패하면
새 판정을 같은 inbox에 보류합니다. 각 유지 관리 틱은 체인을 검증하기 전에 대기 그룹을
최대 64개 봉인합니다. 남은 그룹이 있으면 완전성은 `incomplete`로 유지되며 봉인 시간은
보장하지 않습니다. 임시 저장 또는 봉인에 실패하면 기존 감사 inbox를 사용하므로 영속
상태가 확정되기 전에 메시지를 감사 완료로 처리하지 않습니다. 이 완전성 신호는 액션 권한을
부여하거나 바꾸지 않습니다. Saga는 감사 기록과 대기 원장의 revision도 함께 확인합니다.
동시에 집계 판정이 추가되면 기록을 다시 시도하기 전에 새 그룹을 먼저 봉인합니다.

봉인한 payload에는 `schema_version: 1.0.0`, `aggregate_type: forseti.no_rule_match`,
`subject_digest`, `source_digest`,
`count`, `first_seen_at`, `last_seen_at`이 포함되며 원시 리소스 ID나 correlation ID는
포함되지 않습니다. 봉인은 pending 원장과 감사 체크포인트의 revision을 원자적으로 확인하고,
원장 행은 유지하면서 해당 그룹 하나를 제거하며 체크포인트를 전진시키고 payload를 감사
항목으로 추가합니다. 상태 쌍과 감사 항목은 함께 커밋됩니다. revision이 충돌하면 두 상태
행을 모두 변경하지 않고 감사 항목도 추가하지 않습니다. 동시에 봉인하는 경우 한 실행만
커밋할 수 있습니다. 나머지는 두 상태 행을 다시 읽으며 중복 항목을 추가하지 않습니다.
재시작하면 봉인되지 않은 그룹을 이어서 처리합니다.

집계 조건에 맞지 않는 판정과 타입이 지정된 다른 모든 기록은 개별 감사 항목으로 유지합니다.
상태 변경과 액션 수명 주기 기록도 집계하지 않습니다. 집계는 반복된 no-op 결정을 정확한
횟수와 관측 구간을 가진 하나의 재생 단위로 표현하며 액션을 실행할 수 없습니다. 집계 항목의
`correlation_id`는 합성 값인 `aggregate:<group_digest>:<chain_seq>`입니다. 재생 과정은 원래 correlation ID나
개별 전달을 복원하지 않으며, 집계 페이로드에는 원시 리소스 ID나 correlation ID를 보존하지
않습니다. correlation ID 인덱스는 합성 ID만 보관하므로 `entries_for_correlation`과
`replay_for_correlation`은 원본 correlation ID로 이 항목을 찾지 못합니다. 따라서 Saga의 읽기
전용 correlation 조회에는 집계된 no-op verdict가 나타나지 않을 수 있습니다. 이 개별 전달 단위
조회 손실은 의도적으로 명시한 제한이며, 조건에 맞는 액션 없는 no-op verdict에만 적용됩니다.
액션, 상태 전이 및 다른 감사 기록의 correlation 조회는 기존대로 유지합니다. 체인 검증은
봉인된 aggregate payload의 digest와 체인 연결을 검사합니다. 대기 중인 집계는 검증된 구간
밖에 명시적으로 남습니다.
Owned-topic 생산자 검사는 끌 수 없고 알 수 없는 `object.*` 구독은 등록에 실패합니다. Ordered 변경 소비자는 poison 기록을 보관한 뒤 중지해 후속 변경의 추월을 막습니다.
Dead-letter 쓰기는 제한된 재시도 대기 후 소비자를 재시작합니다. 오퍼레이터 redrive도 소유자, 묶음, 스키마를 다시 검사하고 실패하면 원본 페이로드만 다시 보관합니다.
권한을 수반하는 모든 소비자는 동작하기 전에 입력 토픽의 레지스트리 소유자를 다시 인증합니다.
브리지가 이미 소유권을 검사했더라도 producer가 없거나 소유자가 아니면 상태를 바꾸기 전에
차단하고 거부된 전달로 계산합니다. live 브리지와 redrive 경로는 같은 소유자, 묶음, payload
검증을 적용하며, 런타임 조립은 기본적으로 권한 payload 검증기를 연결하므로 잘못된
`object.verdict`, `object.approval`, `object.action-run`, `object.rollback`, `object.issue`,
`object.audit-entry`, `object.rule`, `object.policy`, `object.policy-activation-request` 기록이
핸들러에 도달하지 않습니다. 브리지는 검증된 각 wire `correlation_id`를 해당 전달의 텔레메트리
범위에만 연결합니다. 인벤토리 관측 Event는 구조화된 리소스 페이로드를 Huginn이 수락하기 전에
버전이 지정되고 범위가 제한된 전송 검증기를 통과합니다. 거부 진단에는 안전한 사유 코드, 필드,
페이로드 다이제스트만 남습니다.
소비자 모드, multi-handler 소비자 그룹, 종료 처리는
[이벤트 버스 불변식](agent-pantheon-implementation-ko.md#이벤트-버스-불변식)을 따르며, 시작 복구와
Loki 제안 근거 검사는 같은 구현 계획의 런타임 메커니즘입니다.

| 토픽 | 발행기 | 기본 subscribers |
|-------|-----------|---------------------|
| object.event | Huginn | Heimdall(감지 및 효과 근거), Forseti(판정 입력), Saga(인시던트 안내 감사), Muninn(보존 틱과 운영 사례), Var/Mimir(테스트 맥락 명령), Njord/Freyr/Loki(범위가 제한된 전문가 신호), Vidar(독립적으로 수용한 타입 읽기 회수) |
| object.change | Huginn | Muninn (변경할 수 없는 변경 개정 번호), Forseti (계획된 변경 영향과 관찰 모드 ARB 결합) |
| object.anomaly, object.forecast | Heimdall | Forseti |
| object.drift | Heimdall | Forseti; Muninn은 감지 준비도 표류만 읽음 |
| object.forecast-outcome | Heimdall | Saga, Muninn |
| object.retrieval-validation | Heimdall | Saga, Muninn, Mimir는 정확한 Rule 세대 근거만 읽음 |
| object.rule-generation-build-request | Mimir | Mimir(자체의 범위가 제한된 빌드 작업기) |
| object.rule-generation-build-result | Mimir | Heimdall(범위가 제한된 빌드 결과 검증) |
| object.security-event | Forseti | Heimdall (상관관계), Saga |
| object.verdict | Forseti | Thor(액션 디스패치), Saga, Odin(포트폴리오 결과), Bragi(진행 상황 표시) |
| object.arbitration-request | Forseti | Odin |
| object.arbitration-decision | Odin | Forseti, Saga |
| object.action-run | Thor | Heimdall(최종 효과 관측), Vidar, Var, Saga, Loki(안전한 제안 예약 종결 전용), Bragi(진행 상황 표시) |
| object.approval | Var | Thor(액션 승인만), Saga, Mimir(테스트 맥락 검토), Norns(학습 검토) |
| object.rollback | Vidar | Thor (ActionRun 변환 결과), Saga, Forseti (보류된 의도 복구) |
| object.audit-entry | Saga | Norns, Muninn (문서 인덱스 게이트), Var (문서 HIL), Vidar (감사된 의도 복구) |
| object.issue | Saga | Saga(이슈 발행 감사), Norns, Mimir(열린 기능 공백 인덱스) |
| object.rule-candidate | Norns | Mimir |
| object.pattern | Norns | Muninn (비활성 기록 보존 및 조회 시 현재 사례 검증) |
| object.rule | Mimir | Forseti(Rule 캐시 갱신), Saga(Rule 감사) |
| object.policy | Mimir | Saga(Policy 감사) |
| object.policy-activation-request | Mimir | Var(정책 활성화 정족수 전용) |
| operator.kill-switch.requests | Operator API | Var(서명된 Owner 또는 BreakGlass 안전 명령 전용, 조건부 비객체 구독) |
| object.context-index | Muninn | Norns(봉인된 case-history intake), Heimdall(온톨로지 인덱스 검증), Saga(인덱스 감사), Forseti(보류된 의도 검토) |
| object.state-snapshot | Muninn | Saga (스냅샷 감사) |
| object.conversation | Bragi | Muninn(다이제스트만 담은 세션 인덱스) |
| object.turn | Bragi | Muninn(다이제스트만 담은 턴 변환 결과) |
| object.post-turn-review | Bragi | Norns(동의가 확인된 off-path 검토만) |
| object.user-preference | Bragi | Muninn(다이제스트만 담은 선호 변환 결과) |
| object.handoff-escalation | Bragi | Saga(이슈 인계) |
| object.cost-anomaly | Njord | Forseti, Freyr(용량 졸업 판단용 비용 근거) |
| object.resilience-score | Loki | Forseti |
| object.capacity-forecast | Freyr | Forseti |
| object.capacity-graduation-recommendation | Freyr | Forseti |
| object.evidence-conflict | Heimdall | Muninn, Saga |
| object.recovery-effect-observation | Heimdall | `recovery-effect-observer`(독립적인 복구 사후 효과 관측 수신구), Thor(정확히 검증된 ActionRun 종결) |
| object.prospective-lineage | Forseti | Muninn, Saga |
| object.chaos-experiment | Loki | Heimdall |
Partitioning:

- 변경 토픽 (`object.action-run`, `object.rollback`) 은 `resource_id`
  로 파티션 되어 같은 리소스에 대한 동시 쓰기 가 serialize.
- Judgment 와 감사 토픽 은 `correlation_id` 로 파티션 되어 단일
  인시던트 가 한 소비자 에 머묾.
### 6.2 Conversational 포트

Bragi를 포함한 15개 에이전트 모두 정본 이름 또는 도메인 라우팅으로 도달할 수 있습니다.
질문은 2,000자로 제한하고 세션마다 단조 증가 턴 100개를 보존합니다. Bragi는 모델 기반 의미
단계 전에 문자 수, 요청자 명단, 상관관계 한계를 확인합니다. 알 수 없는 A2A 요청자 또는 대상
이름은 거부하고, 중첩 A2A 라운드는 허용하지 않으며, 포트 간에는 상관관계 추적만 전달합니다.
기본 응답과 기여자 응답은 검증된 동일 운영자 로케일, 범위가 제한된 시간 초과 및 같은
소유자·크기·민감도 정규화를 사용합니다.

각 `AgentSpec`은 고유하고 변경할 수 없으며 versioned된 `ConversationCharter`를 요구합니다. Charter는 role-specific prohibition이 있는 범위가 제한된 서버가 소유한 system instruction, reporting/소유권/토픽/액션 연결/모델 정책/hard-dependency/제안 예산을 정확히 생성한 역할 계약, 해당 에이전트 결정의 mechanics를 명시하는 역할 directive, 영어/한국어 조회 예시, 용도 및 owned-fact 범위가 있는 읽기 도구를 가집니다. 의미 동등성 테스트는 15개 역할 경계를 모두 pin합니다. 런타임은 호출자 정책을 덮어쓰고 각 도구를 고유한 사실 범위로 변환 결과하며 instruction을 노출하지 않고 버전과 별도의 프롬프트 및 full-charter SHA-256 다이제스트를 귀속합니다. 답변은 owned 상태에 근거하며 타입이 지정된 정책이 권위를 유지합니다. 결정론적 공용 표현 도우미는 각 에이전트의 정규화된 자체 사실과 정확한 근거 참조만 받아 기존 상태 용어를 보존하며 소유권이나 권한을 부여하지 않습니다. Charter 프롬프트는 프롬프트 전체가 아니라 조립의 바닥면입니다. 모든 턴은 그 기준선에 해당 턴이 선택한 situational 계층(peer 대 운영자 대상, 숙의 단계와 계층, 도구 범위, 운영자 로케일, 근거 공백, 명령 의도)를 더해 실제 프롬프트를 조립합니다. 조립은 가산적이고 결정론적하므로 situation은 charter를 조일 수는 있어도 느슨하게 만들 수 없고, 기록된 턴은 정확히 재생됩니다. Turn 맥락은 계층을 선택만 하고 프롬프트 텍스트를 공급하지 않으므로 위조된 맥락이 instruction을 주입할 수 없습니다. 응답은 계층 매니페스트, situation 키, 조립된 프롬프트 다이제스트를 전달하며 텍스트 자체는 전달하지 않습니다. [conversational-deliberation-ko.md](conversational-deliberation-ko.md)를 참조하세요.

Bragi는 범위가 제한된 턴마다 스키마로 검증된 의미 판단 하나를 얻습니다. `draft_only` 작업은 운영자를 시작 주체로 유지한 채 타입 지정 파이프라인에 다시 들어가며 채팅은 실행하지 않습니다.
읽기 도구는 모델 기반 의미 계획과 정확한 정본 도구 ID 소유권 검사를 사용합니다. 연결되지 않았거나 실패했거나 시간 초과된 모델 및 임베딩 호출은 사용 불가 또는 검토 필요 상태를 반환하고 구문 사전으로 대체하지 않습니다. 소유 상태의 범위를 좁힐 때는 질문 안에서 내부 `.`, `_`, `-`를 포함한 완전한 정본 식별자만 매칭하며 더 긴 식별자의 접두사는 허용하지 않습니다.
Forseti 읽기 도구 하나는 검토된 적응형 telemetry recipe id와 카탈로그 다이제스트를
노출합니다. KQL, 작업 영역, 테이블, 엔드포인트, lookback 또는 필터를 받지 않으며
`query_execution_authority: false`를 유지합니다. recipe 실행은 검증된 적응형 Process
게이트웨이 뒤의 타입 지정 Heimdall 관측으로 남고 Saga가 Process 근거를 보존합니다. 이 도구는
프로바이더를 조회하거나 대화에서 선택한 내용을 작업으로 바꿀 수 없습니다.
단 하나의 정확한 `question_domains` 식별자는 여러 기여자에게 요청을 보내지 않고 스키마로 검증된 의미 경로를 해당 소유자로 확정합니다. 여러 식별자 또는 접두사만 일치하는 식별자는 의미 채점에 남깁니다.
`PantheonRuntime.introspect`는 귀속되는 읽기 전용 peer 변환 결과와 digest-only Bragi Turn을 제공하며 제한된 표현 discussion은 [conversational-deliberation-ko.md](conversational-deliberation-ko.md)에 정의합니다.

`AgentConversationToolRegistry`는 모든 declared id를 단일 소유자에 연결하고 잘못된 호출을 거부하며 시간과
데이터를 제한합니다. 도구 결과는 `agent`, `evidence_refs`, declared 사실 키만 노출하며 undeclared `_ref` 예외가 없습니다. 모든 declared 사실 키는 소유 값이나 명시적 부재로 생성되므로 누락된 사실이 생략된 범위처럼 보이지 않습니다. Direct 및 tool-routed 결과는 영속 참조가 없으면 정규화된 사실 기반 내용 기반 주소를 가진 `agent-state` 참조를 사용하며 `agent-spec`을 런타임 점유로 표시하지 않습니다.
근거 참조와 턴 다이제스트는 정본 JSON을 사용합니다. JSON 값이 아닌 항목, NaN, Infinity, 프로세스별 문자열 표현은 해시하거나 표시하지 않고 보류합니다.
오류와 민감한 출력은 값 없이 보류하고, unbound 변환 결과는 unrelated 사실 대신 사용 불가를 명시합니다. Health는 가용성과 counter를 보고합니다. Conversational 포트만 사용하므로 액션은 실행기 또는 cloud SDK에 도달하지 않습니다. 완료된 각 Bragi turn은 프롬프트, 라우팅, 근거, 검증 및 T1/T2 다이제스트가 있는 콘텐츠 없는 진단 조각도 생성하며, 응답 경로 밖의 평가기는 캠페인 기대값과 독립적인 의미 검토를 연결한 뒤 점수를 생성합니다.

### 6.3 NL 조회 오케스트레이션

Bragi는 라우터이지 answerer가 아닙니다. 영어, 한국어, 혼합 언어 턴은 같은 구조화된 의미 판단
경계를 사용하며 토픽, 에이전트 신원, 실행 권한을 추가하지 않습니다. 의미는 원시 질문 텍스트에서
나오지 않습니다. 원시 텍스트는 구조화된 의미 판단이 검증하는 원본 구간만 제공합니다. 문자 수,
요청자, 상관관계 한계는 모델 호출 전에 확인하며, 의미 판단 또는 임베딩 시간 초과는 어휘 기반
대체 대신 사용 불가 또는 검토 필요 결과를 냅니다.

1. **현재 화면의 근거.** 화면이 사실/기록을 제공하는 데이터 질문은 Bragi T0에 유지하고 전문가 위임과 의미 기반 웹 분류는 끕니다. 요청 필드가 없으면 모델 기억으로 대체하지 않고 부재를 명시합니다.
2. **정본 용어집 조회.** `ActionType`이나 한국어 조사가 붙은 `ActionType이` 같은 공유 온톨로지/컨트롤 루프 용어의 정의는 에이전트 채점 전에 근거 있는 용어집으로 답합니다. 같은 어간만으로 위임하지 않습니다.
3. **구조화된 의미 판단.** 범위가 제한된 T1은 정본 의도, 대상, 요청 항목, 확신도, 모호성, 담화 모드, 작업 처리 방식을 반환합니다. Core는 원본 구간, 기능 신원, 확신도, 무권한 필드를 검증하고 정확한 `question_domains`, 소유 ObjectType, 에이전트 이름, 도구 ID만 변환합니다. 단 하나의 정확한 `question_domains` 식별자는 기여자에게 요청을 보내지 않고 해당 소유자로 바로 라우팅합니다. 에이전트 담당 채점에는 정본 기본·보조 의도와 정확한 소유 ObjectType 대상만 사용합니다. 요청 항목은 답변 형상 제약으로만 유지하며 질문 도메인 담당을 만들어낼 수 없습니다.
4. **범위가 제한된 T2 재시도.** 사용 불가, 잘못된 형식, 모호성, 낮은 확신도의 T1 출력은 설정된 T2로 한 번 재시도할 수 있습니다. 최종 실패는 명확화 질문 하나 또는 사용 불가를 반환하며 어휘 매칭을 사용하지 않습니다.
5. **인계.** 두 계층이 판단을 보류하거나 정확한 기능이 남지 않으면 `HandoffEscalation` (§6.4)을 게시하고 추측 대신 GitHub 이슈를 만듭니다.

명시적 숙의는 참여자 선택 뒤 범위가 제한된 T1 입장/비판 라운드 하나를 추가합니다. Bragi는 같은 신원의 고정된 핵심 사실만 비교하며 충돌이 없거나 비교할 수 없는 주장은 T1에서 끝냅니다. 검증된 구조적 충돌만 예산 내 T2 종합 한 번을 허용하고 종합기 가용성이나 산문 차이는 허용 근거가 아닙니다.
현재 턴의 스키마로 검증된 경로는 임베딩 기반 재해석 대신 기본 에이전트와 기여자를 재사용합니다. 숙의는 기여자에서 기본 에이전트와 중복 동료를 제외하고 빈 동료 집합을 보충하되 검증된 기본 에이전트나 담당, 판단, 승인, 실행 권한을 바꾸지 않습니다.
고정 T2 보증 전수 조사는 설치된 계약과 비교할 수 있도록 선언된 `t1_semantic` 선택 경로를 유지합니다. 모든 T2 종합은 계측 키와 별도로 정확한 모델 신원과 계열을 기록합니다.

여러 에이전트가 매칭될 때 승자 선택은 first-match 가 아니라 점수제:

```
score = domain_specificity + ownership_bonus
```

결정론적 동점 처리 순서는 총점 > 판테온 우선순위(거버넌스 > 파이프라인 > 도메인) > 정본 이름입니다. 승자는 `primary_agent`, 후순위는 `contributors`이며 모든 결정을 `Turn.score_breakdown`에 기록합니다.

#### 6.3.1 Shadow 답변 계획 수립

Command Deck은 같은 결정론적 점수로 표현 전용 `AnswerPlanningRound`의 읽기 전용 기여자를 최대 2명 선택할 수 있습니다. Bragi의 최종 다중 에이전트 집계 및 품질 게이트 토론과는 별개입니다.
단계 C에서는 타입 지정 기여를 측정하되 서술기 맥락이나 최종 답변에 주입하지 않습니다.

- **Bragi**는 최종 답변 계획을 소유하고 표시되는 서술기로 유지됩니다.
- **기여자**는 소유자, JSON, 크기, 민감도 검사를 거친 owned 사실과 근거 참조를 제공합니다.
  같은 신원의 상태/상태/판정/모드/상태/결과 충돌은 abstain 및 인계하며 기여자는 재귀, judgment, 승인, 실행을 하지 않습니다.
- **Norns**는 동기 참여하지 않으며 턴 이후 명시적으로 동의한 집계 메타데이터를 응답 경로 밖에서 분석할 수 있습니다.
- **Odin**은 정기 수집에서 제외하며 이후 단계 E에서도 실제 영역 간 충돌에만 참여하고 실행 권한은 없습니다.
- **Saga**는 감사, 이력, 이슈, 인계 질문만 담당하며 모든 답변의 검토자나 검증기가 아닙니다.
- **Forseti, Var, Thor**는 판단, 승인, 실행 경계를 유지하며 답변 방식이 권한을 바꾸지 않습니다.

한도는 기여자 2명, 라운드 1회, `1200 ms`, 예상 추가 토큰 `800`이며 중첩하지 않습니다. 기여자 실패는 기본 답변과 제한된 메타데이터만 남기고 지원 가능한 읽기 전용 답변을 HIL로 보내지 않습니다.
Command Deck은 공개 `PantheonRuntime` 대화 메서드를 사용합니다. 전달 어댑터는 런타임 에이전트 맵을 검사하거나 대화 핸들러를 직접 호출하지 않으며 Bragi가 모든 기여를 라우팅합니다.

### 6.4 인계 에스컬레이션 프로토콜

소유 데이터, T0, T1으로 답할 수 없는 에이전트는 T2로 추측하지 않고 Bragi에 판단 보류를 반환합니다. Bragi만 `HandoffEscalation`을 게시하며 Saga가 `escalate_to_github_issue`로 GitHub 이슈를 만듭니다.
EventBus가 없으면 Bragi는 `handoff_status: transport_unavailable`을 기록하고 해당 동작 횟수를 늘리며 생성되지 않은 에스컬레이션을 성공으로 보고하지 않습니다.
대화 품질 보증 census 인계도 같은 보고 체계 경계를 사용합니다. gap은 실행기를 권한 우회로로
삼지 않고 소유자 라인의 서로 다른 peer로 라우팅합니다. Var는 승인자로 유지되며 Thor를 대신해
말하지 않으므로, 진단 인계가 승인 신원과 실행 신원을 결합할 수 없습니다.
Saga는 체인에 추가하거나 인계를 구체화하기 전에 감사 대상 토픽의 소유자를 인증합니다. 인계 이슈
본문에는 허용 목록에 있고 크기가 제한된 맥락 필드만 포함합니다. 목록에 없는 값은 생략하거나
요약하여 secret, 원시 prompt, 고객 식별자가 이슈 추적기에 복사되지 않게 합니다.

중복 제거는 정본 실패 튜플의 SHA-256 `problem_fingerprint`를 사용합니다.

```
fingerprint = sha256(
    intent_category + resource_type + normalized_selector
  + failed_primary_agent + failure_reason_code
)
```

실패한 기본 에이전트는 턴에 선택된 에이전트이며 번역자인 Bragi가 아닙니다. Bragi는 전송이
수락된 뒤 인계를 요청됨으로 보고하고, Saga가 이슈를 만들거나 갱신하기 전에는 생성됨으로 보고하지
않습니다. Saga는 `fingerprint -> github_issue_number` 로컬 인덱스를 Muninn에 유지합니다.
타입이 지정된 이슈 어댑터를 사용할 수 없는 이전 방식 인계 fallback도 이슈를 만들거나 댓글을
남기기 전에 같은 문제 지문으로 중복 제거합니다.

- **최초 발생** 은 라벨 `fdai:fp:<hash>` 로 issue 생성.
- **반복 발생**은 같은 이슈에 새 `correlation_id`와 맥락으로 댓글을 남깁니다. 본문은 `first_seen`, `last_seen`, `occurrence_count`를 유지하고 댓글은 각 재발을 기록합니다.
- **자동 종료**는 해결된 `problem_fingerprint`, 승격 PR, `clean_regression_started_at`을
  포함한 승격 근거를 Mimir가 게시하기 전까지 비활성입니다. 그 근거가 있으면 Saga는
  `clean_regression_started_at` 이후 24시간 동안 지문 재발이 없었음을 지문 인덱스
  `last_seen`과 `occurrence_count`로 확인한 뒤에만 이슈를 닫을 수 있습니다. 그렇지 않으면
  Saga는 이슈를 열어 두고 차단된 적격성을 기록합니다. 수동 종료도 허용합니다. Saga 상태는
  Mimir 생산자가 생길 때까지 `issue_auto_close: awaiting_promotion_evidence_producer`를
  노출합니다.

지문 레이블은 해시만 담고 고객 식별자를 포함하지 않으며 상세 값은 포크의 이슈 추적기에 둡니다.

### 6.5 대화 상태와 사용자별 컨텍스트

Bragi는 `Conversation`, `Turn`, `UserPreference`, `PostTurnReview`를
소유합니다. 상태는 `user_id`로 파티션합니다.

- **세션.** `Conversation`은 첫 턴에 시작하고 Bragi에 주입된 시계에서 30분 유휴 후 끝납니다. 각 턴은 불변 `Turn`으로 덧붙이며 `object.turn`은 본문 참조, SHA-256 다이제스트, 라우팅 메타데이터, 상관관계 추적만 담고 원시 질문/답변은 담지 않습니다. 세션 식별자는 범위가 지정된 다이제스트로만 게시합니다.
- **다중 턴 맥락.** Bragi는 요청한 `user_id` 범위의 최근 N개 턴을 다이제스트 전용 `prior_turns_ref`로 의미 경계와 기본 에이전트에 전달합니다. 원시 이전 본문은 이 경계를 넘지 않습니다.
- **메모리 변환 결과.** Muninn은 `Conversation`, `Turn`, `UserPreference`를 다이제스트가 있는 본문 없는 변환 결과로만 소비합니다. 검색용 범위 지정 메타데이터를 보존하고 원시 대화 본문은 거부합니다.
- **RBAC.** Muninn은 하나의 정본 principal 범위 다이제스트를 비교하고 범위가 없거나 사용자 간 읽기에는 빈 결과를 반환합니다. Saga는 다른 사용자의 대화를 읽으려는 시도를 기록합니다.
- **학습기 경계.** Norns는 기본적으로 메타데이터만 받습니다 (`UserPreference.share_with_learner: false`). 원시 post-turn 본문은 일치하는 `share_with_learner` 동의가 있어야 패턴 추출에 사용할 수 있습니다. 배치 실행 이력 수집은 검토된 집계만 허용하며 원시 턴/실행 이력 본문은 받지 않습니다. 완료되고 동의가 확인된 대화는 `object.post-turn-review`를 사용하며 별도 `object.turn` 형태를 만들지 않습니다.
- **Post-turn 본문 동의.** Norns는 Bragi가 발급한 `body_consent` 표시와 민감도 통과가
  `object.post-turn-review`에 함께 있을 때만 원시 post-turn 운영자 및 assistant 본문과
  명시적 교정문을 수락합니다. Bragi는 체크포인트를 만들기 전에 동의 없는 교정문을 제거하고,
  Norns는 교정문을 포함한 전체 본문에 UTF-8 기준 64 KiB 한도를 적용합니다. 일치하는 동의
  기록이 없는 기존 outbox 레코드는 보류합니다. 동의와 민감도 통과 중 하나라도 없으면 Norns는
  원문을 기록하지 않습니다.
- **반복 질의 메타데이터.** Core의 타입 지정 실행 계획 완료 증적은 기존의 동의 확인
  Operator/Bragi 경로로 Norns에 전달됩니다. Norns가 서로 다른 principal의 CAS 집계와 비활성
  `console.recurrent_query` RuleCandidate 입력을 소유하며, 현재 발견 및 Mimir 게이트는 유지합니다.
- **보존.** 활성 대화는 30일, 저빈도 저장소는 추가 60일이며 총 90일 뒤 삭제합니다. 집계된 익명 지표는 Saga 감사 스트림에 남습니다.

## 7. 온톨로지 액션

모든 기반 변경이나 도구 호출은 [카탈로그에 등록된 ActionType](../decisioning/action-ontology-ko.md) 하나를 사용합니다. 타입 지정 게시(중재, 점검 결과, 후보, 감사 항목, 인계, 알림)는 단일 작성자 토픽 계약을 따르며 카탈로그 작업으로 가장하지 않습니다.

### 7.1 전역 액션 역할 연결

작업 수명 주기 역할은 `ActionType`마다 반복하는 필드가 아니라 전역 단일 작성자 연결입니다:

```yaml
judge: Forseti
approver: Var
executor: Thor
auditor: Saga
rollback_owner: Vidar
```

`PANTHEON_SPECS`, 토픽 소유권, 런타임 생성기 검사가 모든 작업의 역할을 강제합니다. ActionType은 역할을 다시 선언하지 못하며 알 수 없는 역할 필드는 스키마 검증에 실패합니다.
시작 주체의 적격성은 `trigger_kind`, 시나리오 제한과 AgentSpec 기능 또는 서버 소유 운영자 유입을 함께 평가합니다. 역할은 하나의 정본을 유지하며 ActionType은 연산, 안전성, 실행 경로 의미를 소유합니다.

### 7.2 수명 주기 상태 머신

아래의 각 `ActionRun` 전이는 상태 소유 에이전트만 게시하는 하나의 pub/sub 이벤트입니다.

```
proposed  (initiator agent)
  -> verdicted    (Forseti: auto | hil | deny)
    -> deny_dropped     (terminal; Saga 기록)
    -> hil_pending      (Var: approved | rejected | approval expires)
      -> rejected       (terminal; Saga 기록)
      -> approved
  -> executing          (Thor)
    -> execution_unknown (Thor: 모호한 dispatch 또는 재시작, 복구 필요)
    -> effect_pending   (Thor: executor 수락, Heimdall 효과 검증 대기)
      -> succeeded      (효과 검증과 audit 후 terminal)
    -> succeeded        (shadow 전용: executor 호출 없음, audit 후 terminal)
    -> failed
      -> rolled_back    (Vidar; audit 후 terminal)
      -> rollback_failed (Vidar/Thor: rollback 실패 audit 후 terminal)
      -> rollback_refused (Vidar: rollback 미시도, 영속 전제 조건 없음)
```

Executor가 명령을 수락하면 Thor는 `effect_pending`을 기록하며, 운영상 성공으로 인정하려면 정확한
Heimdall 복구 또는 효과 관측이 있어야 합니다. Shadow 실행은 executor를 호출하지 않으므로 독립 효과
검증 없이 shadow 성공으로 종결됩니다. 필요한 영속 rollback 전제 조건이 없어 rollback을 시도하지
않으면 Vidar는 `rollback_refused`를 게시합니다.

최종 `ActionRun` 게시는 Thor가 최종 이벤트를 게시한 뒤 Saga가 감사합니다. Enforce 모드 executor
I/O는 설정된 경우 Thor의 실행 전 Saga 감사 receipt도 요구합니다. Shadow 최종 성공은 변경하지
않으며 Saga의 게시 후 `object.audit-entry` 경로로 종결됩니다. 감사 재생은 판단 전용이며 Saga는
과거 결정을 재구성할 뿐 다시 실행하지 않습니다.
`approval_expires_at`은 `ActionRun`의 timestamp입니다. 만료는 별도 `expired` 상태가 아니라 만료
근거가 있는 rejected run으로 표현됩니다. `auto`는 verdict/risk 어휘이고 `ActionRun` 상태가
아닙니다. Multi-target rollup 및 target-attempt 세부 정보는 §7.4의 추가 배치 metadata이며 lifecycle
state를 추가하지 않습니다.
리소스 점유, 상관관계 재사용, 위험 어휘, 정족수, 상관관계 누락 사례는
[구현 계획](agent-pantheon-implementation-ko.md#파라미터-검증-멱등성-및-보호-장치)에 명시한 대로
보이는 비실행 차단 결과 또는 no-op이 됩니다.

### 7.3 파라미터 검증과 멱등성

세 개의 검증 지점, 모두 결정론적:

1. **제안 시.** 시작 주체가 `argument_schema` 준수를 확인하며 레지스트리는 잘못된 제안을 거부합니다.
2. **판정 시.** Forseti가 스키마와 정책을 다시 확인하고, 예행 실행 보호 장치가 상위 what-if 또는 예행 실행 증적을 인용하는지 표시하며, 실패하면 `deny` 또는 `hil`로 낮춥니다.
3. **실행 시.** Verdict, `ActionRun`, Approval, 감사에서 매개 변수를 바꾸지 않으며, wire로 전달된 고위험 또는 의무 전용 실행에서는 Thor가 감사 의도와 executor I/O 전에 신원이 정확한 최신 pre-flight simulation 증적을 기록하거나 재사용합니다.

구현된 수명 주기 안정 신원은 안정적인 게시 payload에서 파생되는 `action_run_identity()`입니다.
`idempotency_key`는 같은 작업 재게시를 위한 executor no-op 키로 남습니다. 같은 키로 다시
게시하면 실행기는 no-op 처리하고 중복을 감사합니다. 상관관계 재사용, 파라미터 한도, 보호 장치
전달 및 rule cache 최신성의 런타임 방식은
[구현 계획](agent-pantheon-implementation-ko.md#파라미터-검증-멱등성-및-보호-장치)에 명시합니다.

### 7.4 영향 범위 와 배치 시맨틱

명시적이고 범위가 제한된 target list가 있는 multi-target Verdict는 `target-set:<digest>`를
사용하는 rollup `ActionRun` 하나와 대상별 독립 `ActionRun` 하나씩을 만듭니다. 각 대상은
자체 resource lock, idempotency key, 보호 장치, pre-flight/audit/executor/effect 경로, Vidar
rollback을 유지합니다. Rollup은 타입이 지정된 count, 실패 및 rollback 대상 digest, 종료 규칙,
영속된 범위 제한 target list를 기록하며, 알 수 없거나 한도를 넘는 target set은 보이게
보류하고 시도를 만들지 않습니다.

### 7.5 Rollback 계약과 irreversibility

모든 ActionType은 되돌릴 수 없는 작업을 포함하여 유효한 `rollback_contract`를 선언합니다. 값은 `pr_revert`, `scripted`, `pitr`, `snapshot_restore`, `state_forward_only`입니다. 예:

| ActionType | rollback_contract | irreversible |
|------------|-------------------|--------------|
| `remediate.tag-add` | `pr_revert` | false |
| `remediate.rotate-secret` | `snapshot_restore` | false |
| `tool.run-chaos-experiment` | `scripted` | false |

`irreversible: true` 작업에는 일반적으로 HIL, 서로 다른 승인자 2명 이상, 자기 승인 금지가 필요하며 Forseti가 `quorum_required: 2`를 첨부하고 Var가 적용합니다. 명시적으로 주입한 전권 개발 프로필만 예외이며, 현재 인증된 Owner 한 명이 정확한 작업과 보호 장치를 확인한 뒤 개발 환경의 유효 정족수를 충족할 수 있습니다. Var는 다른 사람을 만들어 내지 않고 원래 정족수와 유효 정족수를 모두 기록하며, Thor와 Vidar는 실행 또는 롤백 전에 같은 프로필, 확인, 작업 신원, 별도 실행기, 만료, 영속 감사, 잠금, 멱등성 및 관찰자 결속을 다시 검증합니다. 에이전트 역할과 토픽은 바뀌지 않으며 프로필 범위 승격은 프로덕션 준비 상태를 입증하지 않습니다.
`ops.failover-primary`에서는 Thor가 pre-flight, 감사 의도 또는 executor I/O 전에 정확한
`dr_failover_contract`를 Vidar가 수락할 때까지 `approved` 상태에서 영속적으로 기다립니다.
계약 보류나 timeout은 실행을 보이게 거부하며 재시작 뒤에도 같은 대기를 재개합니다.
정족수 계산, 승인 재조회, 자율성 상한, 중재 판정 및 `execution_unknown` 종료의 런타임
방식은 [구현 계획](agent-pantheon-implementation-ko.md#롤백-정족수와-복구-결정)에 명시합니다.

### 7.6 타입이 지정된 전달로서의 인계

인계는 `governance.*` ActionType이 아니며 이 범주는 `pr_native`를 사용하는 검토된 catalog-as-code 변경 전용입니다. Bragi만 범위가 제한된 `object.handoff-escalation`을 게시하고 Saga는 이를 소비하여 지문 중복을 제거하며 `object.issue`를 생성하고 감사 근거를 덧붙입니다.
런타임은 [에이전트 판테온 구현 계획](agent-pantheon-implementation-ko.md#영속-권한과-재생)의 영속 계약에 따라 외부 이슈 변경, 완료 전 게시, Norns 학습 재생을 보존합니다.
실제 이슈 추적기는 주입된 전달 어댑터로 유지하여 로컬과 배포 런타임의 타입 지정 소유권 및 감사 경계를 보존합니다.

### 7.7 Conversational 포트 MUST-NOT-Bypass 규칙

Conversational 포트는 기본적으로 읽기 전용입니다. `allow_action_proposal`과
`materialize_handoff`는 신뢰된 운영자 진입점에서 명시적으로 선택해야 합니다. 이 opt-in이
있을 때만 포트가 액션을 시작할 수 있지만 스스로 실행할 수는 없습니다. 운영자가 Bragi에게
"vm-1 재시작해줘"라고 말하면 Bragi는 의도를 `initiator_principal`이 운영자(Bragi 아님)인
`ActionProposal`로 번역하여 타입이 지정된 파이프라인에 넘깁니다. Forseti, Var, Thor는 정상
단계를 실행합니다. Bragi는 운영자에게 진행 상황만 렌더링합니다. Bragi가 실행기를 직접
호출하도록 하는 구현은 수정이 필요합니다.

액션 재진입은 호출자가 액션 가능 역할을 제공하고 의미 경로가 ActionType에 필요한 대상을
연결한 경우에만 진행합니다. 누락된 역할이나 읽기 전용 역할은 제안 생성 전에 멈추며, 연결되지
않은 대상은 파이프라인에 들어가지 않고 명확화로 보류합니다. 제안 싱크는 수락, 중복 제거, 사용
불가 결과를 구분해 보고합니다. 정확한 제안 싱크, 운영자 RBAC, 서명된 operator-request 증적 검사, 원시 유입 한도 및
계보 전달은
[에이전트 판테온 구현 계획](agent-pantheon-implementation-ko.md#대화형-액션-재진입)을 따릅니다.

### 7.8 포크 재정의 경계

파일, Rego, 구성, 런타임 오버레이는 기존 ActionType의 자율성을 낮추거나 사전 조건/정지 조건 및 승격 게이트를 강화하거나 영향 범위를 줄일 수만 있습니다. 모든 오버레이는 권한을 낮추기만 하며 감사됩니다.
Shadow에서 enforce로 승격하려면 승격 게이트를 통과한 뒤 별도 통제된 ActionType과 검토된 PR을 사용합니다.

역할 연결(`executor`, `judge`, `approver`, `auditor`, `initiators`)과 롤백 계약은 고정됩니다. 새 ActionType은 오버레이가 아닌 `rule-catalog/action-types-custom/`에 둡니다. 권위 있는 우선순위와 채널은 [action-ontology.md § 7](../decisioning/action-ontology-ko.md#7-fork-override-seam)을 참조하세요.

### 7.9 에이전트 별 비율 한도

각 에이전트는 기본값 `20 proposals/minute`, `100 proposals/hour`인 `rate_limits`를 선언합니다. 런타임 적용은 범위가 제한된 큐를 사용하며 넘침이 발생하면 `rate_limit_exceeded` 감사 근거를 내보냅니다.
슬라이딩 윈도 및 백로그 방식은 [구현 계획](agent-pantheon-implementation-ko.md#비율-한도-상태-및-범위가-제한된-백로그)에 명시합니다. 포크는 이 수치를 설정할 수 있습니다.

## 8. 에이전트 별 LLM 정책

LLM 호출은 기본값이 아닌 기능입니다. 모든 에이전트가 자체 연결을 사용할 수 있지만 주요 실행 경로에서 사용하는 에이전트는 소수입니다.

| 에이전트 | Hot-path LLM? | Off-path LLM? | Conversational 포트 |
|-------|--------------|---------------|---------------------|
| Odin | no | no | yes (현지화되고 다이제스트로 검증된 introspection은 정책과 관측 상태를 구분하고 작업을 타입이 지정된 파이프라인에 유지하며 프롬프트를 비공개로 유지) |
| Thor | no | no | yes (현지화되고 다이제스트로 검증해 인용한 run 상태와 유일한 실행기 경계) |
| Forseti | yes (T2 abstain 시만) | no | yes (현지화되고 다이제스트로 검증해 인용한 judge 상태와 실행 금지 경계) |
| Huginn | no | no | yes (현지화되고 다이제스트로 검증해 인용한 유입 상태와 결정론적 LLM 금지 경계) |
| Heimdall | no | no | yes (현지화되고 다이제스트로 검증해 인용한 observer 상태와 결정론적 LLM 금지 경계) |
| Vidar | no | no | yes (현지화되고 다이제스트로 검증해 인용한 복구 상태와 hard-dependency fail-closed 경계) |
| Var | no | no | yes (현지화되고 다이제스트로 검증해 인용한 HIL 상태와 현재 사람, 기본 no-self-approval, 정확한 개발 프로필, 공개 계약 모델 경계) |
| Bragi | yes (번역 및 진단 표시 전용) | yes (intent-training evaluator, shadow 전용) | yes (현지화되고 다이제스트로 검증해 인용한 translator-only 라우팅 상태) |
| Saga | no | no | yes (현지화되고 다이제스트로 검증해 인용한 감사 상태와 추가 전용 hard-dependency 경계) |
| Mimir | no | no | yes (현지화되고 다이제스트로 검증해 인용한 rule 상태와 품질·shadow·검토 PR 경계) |
| Muninn | no | no | yes (현지화되고 다이제스트로 검증해 인용한 시간 인식 memory 상태와 신선도·권한 경계) |
| Norns | no | yes (배치 발견) | yes (현지화되고 다이제스트로 검증해 인용한 pattern 상태와 off-path·비활성 승격 경계) |
| Njord | no | no | yes (현지화되고 다이제스트로 검증해 인용한 scope-safe 자문 상태와 실행 금지 경계) |
| Freyr | no | no | yes (현지화되고 다이제스트로 검증해 인용한 resource-safe 자문 상태와 실행 금지 경계) |
| Loki | no | yes (adversarial generator, 기본 바인딩 없음) | yes (현지화되고 다이제스트로 검증해 인용한 target-safe chaos 상태와 HIL·복구 경계) |

모든 대화 포트는 불변 `AgentSpec`과 소유 사실로 결정론적인 자체 상태 설명을 표시할 수 있습니다.
운영자 대화 진입점은 검증된 로캘을 `PantheonRuntime`과 Bragi를 거쳐 각 턴의 프롬프트 상황에 전달하며, 로캘이 없거나 유효하지 않으면 영어로 대체합니다.
로캘은 표현에만 영향을 주며 에이전트 역할, 타입이 지정된 결정 또는 권한을 바꾸지 않습니다. 선택적 LLM 서술기는 `owns_code_paths` RAG로 같은 사실을 표현할 수 있지만 타입 지정 결정이나 실행 경로는 바꾸지 않습니다.

## 9. 보안 및 권한 초과 감시

상세 보안 감시 계약은
[판테온 지원 부록](README-ko.md#보안-및-권한-초과-감시)에서 관리합니다.

### 9.1 감지

[감지](README-ko.md#감지)를 참조하세요.

### 9.2 상관관계와 심각도

[상관관계와 심각도](README-ko.md#상관관계와-심각도)를 참조하세요.

### 9.3 알림 전달

[알림 전달](README-ko.md#알림-전달)을 참조하세요.

### 9.4 알림 중복 제거와 비율 한도

[알림 중복 제거와 비율 한도](README-ko.md#알림-중복-제거와-비율-한도)를 참조하세요.

### 9.5 정당한 에스컬레이션

[정당한 에스컬레이션](README-ko.md#정당한-에스컬레이션)을 참조하세요.

## 10. 포크 커스터마이제이션

허용된 경계와 잠긴 역할 바인딩은
[포크 커스터마이제이션](README-ko.md#포크-커스터마이제이션)에서 관리합니다.

## 11. Anti-patterns

금지된 우회 방식은 [Anti-patterns](README-ko.md#anti-patterns)에서 관리합니다.

## Next 단계

| 학습 주제 | 읽기 |
|----------|------|
| ActionType 스키마와 기존 액션 인벤토리 | [action-ontology.md](../decisioning/action-ontology-ko.md) |
| 통합 RiskGate, 실행기 경로, 감사 블록 | [execution-model.md](../decisioning/execution-model-ko.md) |
| Bragi 를 호스팅하는 conversational 표면 | [operator-console.md](../interfaces/operator-console-ko.md) |
| §9 가 참조하는 RBAC 역할 | [user-rbac-and-identity.md](../interfaces/user-rbac-and-identity-ko.md) |
| §9.3 이 참조하는 ChatOps 채널 라우팅 | [channels-and-notifications.md](../interfaces/channels-and-notifications-ko.md) |
| Rule 과 정책 가 Forseti 를 피드 하는 방식 | [rule-catalog-collection.md](../rules-and-detection/rule-catalog-collection-ko.md), [rule-governance.md](../rules-and-detection/rule-governance-ko.md) |
| 포크 경계와 DI 경계 | [downstream-fork-guide.md](../fork-and-sequencing/downstream-fork-guide-ko.md) |
| 구현 상태 및 남은 작업 | [구현 원장](../../roadmap-implementation/agents/agent-pantheon.md) |
