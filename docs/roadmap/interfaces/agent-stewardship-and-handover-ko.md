---
translation_of: agent-stewardship-and-handover.md
translation_source_sha: 51a44147983c169e75ba4b92b6a443382984aaa2
translation_revised: 2026-11-04
title: 에이전트 스튜어드십과 인수인계
---
# 에이전트 스튜어드십과 인수인계

기존에 운영 업무를 하던 사람들을 FDAI의 15-에이전트 판테온에 매핑하는 방법을 정의한다.
FDAI가 어떤 업무를 넘겨받을 때, 각 에이전트 뒤에 에스컬레이션, 리뷰, 지식 인수인계를
책임지는 사람이 반드시 지정되도록 하기 위함이다.

이것은 [user-rbac-and-identity.md](user-rbac-and-identity-ko.md)와는 **다른 축**이다.
RBAC은 "누가 FDAI를 조작할 수 있나"(읽기 담당 / 기여자 / Approver / Owner)에 답하고,
스튜어드십은 "FDAI 이전에 이 업무를 누가 소유했고, 이제 이 에이전트의 도메인을 누가
책임지나"에 답한다. 한 사람이 보통 두 모델 모두에 속하지만(Var의 담당자이면서 Approver인
사람처럼), 두 모델은 독립적으로 해석되고 검증된다.
사람 간 관리 관계는 [사람 보고선 및 승인 라우팅](human-report-lines-and-approval-routing-ko.md)에서
정의하는 세 번째 독립 축입니다. 담당자나 관리자는 어느 관계만으로도 승인 기능을 얻지 않습니다.

> Customer-agnostic: 아래의 모든 objectId, 그룹 id, 이름은 **자리 표시자**(all-zero UUID)다.
> 배포 구성이 실제 Entra 값을 제공합니다.
> ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

## 구현 상태

> **현재 상태(2026-12-27 확인):** Rust 버전은 에이전트별 담당자를 저장하고 보여줍니다. 아직 그 정보를
> 사용하지는 않습니다. 담당자에게 알림을 보내거나, 그룹을 풀거나, 떠난 사람을 찾거나, 지도를
> 검증하거나, 문서에서 초안을 만드는 코드가 없습니다. 3절부터 11절까지는 지금 지켜지는 규칙과 설계가
> 섞여 있으며, 구현되지 않은 부분은 각 절에 적었습니다.

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| 일반 지도 | implemented | `config/agent-stewardship.yaml` | 에이전트 15개 모두에 자리 표시자 id를 넣은 버전 1입니다. |
| Console용 변환 결과 | implemented | `services_rs/core-control-plane/src/catalog_materializer.rs`; `catalog_sync.rs` | Core가 시작할 때 지도와 `FDAI_MAINTAINERS`, `FDAI_STEWARD_<AGENT>` 설정을 읽어 데이터베이스에 저장합니다. 이때 아무 확인 없이 `is_clean: true`와 신원 상태 `verified`를 기록하므로, 이 두 값을 확인 결과로 보면 안 됩니다. |
| 인수인계 화면과 담당자 지정 | implemented | `console_rs/src/domains/agents/part1_pantheonagentmeta.rs`; `console_rs/src/repos/agents/part2_actor_summary.rs`; `console_rs/src/domains/settings/part3_settings_iam_azure_groups_ge.rs` | 운영자는 인수인계 화면이나 접근 설정에서 사람을 지정할 수 있습니다. 변경은 감사 기록과 함께 데이터베이스에 저장되고 지도 위에 덮어씁니다. 역할은 부여하지 않습니다. |
| 지도 검증과 버전 2 이행 | not-started | 없음 | 잘못된 지도를 거부하는 Rust 코드도, CI에서 실행되는 검사도 없습니다. |
| 에스컬레이션 순서, 사람별 채널, 그룹 확장 | not-started | 없음 | Rust 버전에는 구현되지 않았습니다. |
| 떠난 사람 확인 | not-started | 없음 | Rust 버전에는 구현되지 않았습니다. |
| 문서 기반 인수인계 | not-started | 없음 | Rust 버전에는 구현되지 않았습니다. `/ingestion/uploads/*`와 `/ingestion/webhooks/github/*` 경로는 등록되어 있지만 아무 일도 하지 않습니다. |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/agent-stewardship-and-handover.md)에 있습니다.

### 남은 작업

- [ ] Core가 지도를 읽을 때 검증하고, 고정된 값 대신 실제 발견 사항과 신원 상태를 저장합니다.
- [ ] 지도를 알림에 사용하거나, 담당자 지정이 기록일 뿐이라는 점을 Console에 표시합니다.
- [ ] 11절을 구현하기 전에 문서 기반 인수인계가 여전히 필요한지 결정합니다.

## 1. 설계 원칙

1. **오버레이일 뿐, 재지정이 아니다.** 스튜어드십은 사람을 에이전트에 매핑하되 오직 책임과
   통보 목적이다. 판테온의 어떤 `ActionType` 역할 바인딩도 바꾸면 안 된다. fork-locked 5개
   필드(`initiators`, `judge`, `executor`, `approver`, `auditor`)는
   [agent-pantheon.md](../agents/agent-pantheon.md)가 선언한 그대로 유지된다. 담당자라고 해서
   실행기 신원을 부여받지 않는다.
2. **에이전트당 여러 사람.** 한 역할을 여러 명이 맡을 수 있다. 모든 에이전트는 단일 소유자가
   아니라 담당자 **리스트**(개인 Entra OID 및/또는 Entra 그룹 objectId)에 매핑된다.
3. **관리자 하한선.** FDAI 자체에도 지정된 소유자가 필요하다. 관리자는 최소 **1명**
   (fail-fast), **2명** 권장(warn)이다. 관리자는 실제 운영 담당자가 없는 에이전트의 최종
   에스컬레이션 대상이다.
4. **사람 쪽으로 실패한다.** 미매핑 에이전트, stale 담당자 OID, 관리자 부재는 "조용히
   무소유"가 아니라 "관리자로 에스컬레이션"으로 degrade된다.
5. **Console은 지도 파일을 쓰지 않습니다.** 사람은 Console에서 담당자를 지정할 수 있으며, 이 지정은 파일
   위에 덮이는 감사된 데이터베이스 기록입니다. 파일 자체는 검토된 PR로만 바뀝니다
   ([app-shape.instructions.md](../../../.github/instructions/app-shape.instructions.md)).
6. **모든 변경은 통보하고 감사해야 합니다.** 지금은 Console 지정에 대한 감사만 이루어집니다. 영향받는
   사람에게 알리는 코드는 아직 없습니다.
7. **자율 운영은 담당 체계의 대안입니다.** `accept_autonomous`는 에이전트에 accountable 소유자가
  없을 때만 유효합니다. 둘을 함께 선언하면 서로 모순된 에스컬레이션 경로가 생기므로 구성이
  수락되지 않습니다.

## 2. 개념과 용어

코드, 구성, 문서에서 아래 용어를 그대로 재사용한다.

| 용어 | 의미 |
|------|------|
| **agent-steward** | 어떤 에이전트의 도메인을 책임지는 사람(또는 팀). FDAI 이전에 이 업무를 하던 사람으로, 이제 에이전트를 감독하고 그 에스컬레이션을 받는다. |
| **handover-map** | 15개 판테온 에이전트 전부를 담당자에 매핑한 전체. 온보딩 인수인계의 산출물이다. |
| **관리자** | FDAI 플랫폼 자체를 책임지는 사람. 최소 1명(hard), 권장 2명(warn). 미매핑 에이전트의 최종 에스컬레이션. |
| **responsibility (RACI-lite)** | 각 담당자 항목은 `accountable` 또는 `informed`로 태깅된다. 모든 에이전트는 `accept_autonomous`가 아닌 한 최소 하나의 `accountable` 담당자를 가져야 한다. |
| **임무** | Accountable 소유자 내부의 스키마 v2 순서입니다. `primary`, `backup`, `escalation`을 사용하며 informed 대상에는 임무가 없습니다. |
| **accept_autonomous** | 도메인 담당자 없이 완전 자율로 도는 에이전트임을 명시적으로 인정하는 것. 에스컬레이션은 관리자로 폴백한다. `reason`이 필요하다. |
| **escalation-chain** | 에이전트의 순서 있는 통보 경로: `accountable` 담당자 -> `informed` 담당자 -> 관리자, 홉별 시간 초과 적용. |
| **bus-factor** | 어떤 에이전트의 도메인을 아는 서로 다른 `accountable` 사람의 수. bus-factor 1은 추적되는 리스크(warn)다. |

### 전체 RACI가 아니라 RACI-lite

전체 RACI(Responsible / Accountable / Consulted / Informed)는 인수인계에 필요한 것보다 많고
불필요한 논쟁을 부른다. 이 모델은 태그 2개만 둔다:

- **accountable** - 에스컬레이션 hot 경로 위에 있음. 가장 먼저 페이징됨. 행동하거나 위임할 수
  있는 사람이어야 한다.
- **informed** - 인지 목적으로 통보됨(변경 통보, 사후). 첫 에스컬레이션 홉에는 없다.

"Responsible"은 에이전트 자체로 수렴하고(FDAI가 업무를 수행), "Consulted"는 `informed`로
수렴한다.

## 3. RBAC 및 notifications와의 관계

```text
                 who may operate FDAI            who owns the work
                 (user-rbac-and-identity)        (this doc)
 human  ------>  Role: Reader/Contributor/    +   Steward-of: {agents...}
                 Approver/Owner/BreakGlass         responsibility: accountable|informed
                        |                                   |
                        v                                   v
                 capability gate                    escalation + change-notify
                 (core/rbac)                         (core/stewardship -> core/notifications)
```

- **RBAC은 행동을 게이트한다**(이 사람이 애초에 HIL 요청을 승인할 수 있나?).
- **스튜어드십은 통보를 라우팅한다**(*이* 에이전트에 대해 어떤 사람이 먼저 페이징되나?).
- HIL 요청 승인을 위해 페이징된 담당자도 여전히 RBAC `Approver` 기능 체크와
  no-self-approval 체크를 통과한다. 담당자라는 사실만으로는 승인 권한이 부여되지 않는다.

## 4. 데이터 모델

### 4.1 구성 아티팩트

`config/agent-stewardship.yaml`에서 새 배포 지도는 버전 2를 사용합니다. Tracked 업스트림
호환성 지도는 배포가 실제로 서로 다른 백업을 공급할 때까지 버전 1을 유지합니다.

```yaml
stewardship:
  version: 2

  # FDAI platform owners. Min 1 (fail-fast), rec 2 (warn on 1).
  maintainers:
    - oid: "00000000-0000-0000-0000-000000000000"   # Entra user objectId
    - oid: "00000000-0000-0000-0000-000000000000"

  # Optional per-person notification channel binding (person OID -> channel-id
  # known to notifications-matrix.yaml). Missing entries fall back to the
  # agent's category route in the matrix.
  channels:
    "00000000-0000-0000-0000-000000000000": teams-hil-prd

  # Escalation timing (seconds per hop before advancing to the next tier).
  escalation:
    hop_timeout_seconds: 900        # accountable -> informed -> maintainer

  # All 15 pantheon agents MUST appear. A subject is a personal OID or an
  # Accountable entries declare duty: primary|backup|escalation.
  # Informed entries have no duty.
  agents:
    Odin:
      stewards:
        - { kind: user,  id: "00000000-0000-0000-0000-000000000000", responsibility: accountable, duty: primary }
        - { kind: user,  id: "00000000-0000-0000-0000-000000000001", responsibility: accountable, duty: backup }
        - { kind: group, id: "00000000-0000-0000-0000-000000000000", responsibility: informed }
    Thor:
      stewards:
        - { kind: user,  id: "00000000-0000-0000-0000-000000000000", responsibility: accountable, duty: primary }
        - { kind: user,  id: "00000000-0000-0000-0000-000000000001", responsibility: accountable, duty: escalation }
    Loki:
      accept_autonomous:
        reason: "Chaos proposals are always HIL; no standing domain owner."
      stewards: []
    # ... all 15: Odin, Thor, Forseti, Huginn, Heimdall, Vidar, Var, Bragi,
    #     Saga, Mimir, Muninn, Norns, Njord, Freyr, Loki
```

### 4.2 Env-var 오버라이드

배포 환경은 YAML을 고치지 않고 개별 항목을 바꿀 수 있습니다. Core는 변환 결과를 만들 때 다음 설정을
읽습니다.

| Env var | 효과 |
|---------|------|
| `FDAI_MAINTAINERS` | 쉼표로 구분한 객체 id이며 `maintainers` 목록을 대신합니다. |
| `FDAI_STEWARD_<AGENT>` | 쉼표로 구분한 `user:<oid>` 또는 `group:<oid>`이며 해당 에이전트의 항목을 대신합니다. 첫 번째가 주 담당자, 두 번째가 예비 담당자입니다. |

### 4.3 호환성과 마이그레이션

제공되는 지도는 버전 1입니다. Core는 항목을 그대로 복사하므로 버전 2 지도도 Console에 표시되지만, 담당
구분을 확인하는 코드는 없습니다. 이행 명령은 아직 구현되지 않은 설계입니다. 이 명령은 새 파일만 만들고
입력을 고치지 않으며, 책임자가 한 명뿐인 에이전트가 있으면 사람을 임의로 고르지 않고 멈춥니다.

### 4.4 에이전트 이름 정합성

`agents:` 아래의 키 15개는 에이전트 이름과 정확히 같아야 합니다. Core는 정해진 이름으로 지도를
조회하므로 철자가 틀린 키는 무시되고 해당 에이전트는 미배정으로 보입니다. 현재 이 파일과 에이전트
목록을 비교하는 테스트나 검사는 없습니다.

## 5. FDAI 유지관리자 규칙

> **Rust 버전에는 구현되지 않았습니다.** 이 절은 설계입니다. Core는 Console에 보여줄 유지관리자 수만 세며,
> 유지관리자가 없다고 시작을 거부하거나 이들에게 에스컬레이션하지는 않습니다.

- **하한선(fail-fast):** 관리자 0명은 시작 `ValueError`다. FDAI는 스튜어드십 레이어를
  무소유 상태로 부팅하지 않는다.
- **권장(warn):** 관리자가 정확히 1명이면 `stewardship_maintainer_single` 경고를 남기고
  콘솔 배너를 띄운다. 2명 이상은 clean.
- **승계:** 관리자 OID가 stale해지고(Entra에서 제거, 7.3 참조) 실제 운영 수가 1로 떨어지면 경고가
  **hard 배너**로 격상되어 Owner에게 후임 지정을 요청한다. 제어 루프를 막지는 않지만 clean 검증
  상태를 막는다.
- **최종 에스컬레이션:** 실제 운영 담당자가 0명으로 해석되는 에이전트는 에스컬레이션을 관리자
  집합으로 라우팅한다.

## 6. 런타임 효과: 통보와 에스컬레이션 (결정 B)

> **Rust 버전에는 구현되지 않았습니다.** 이 절은 설계입니다. 지도에서 수신자 목록을 만드는 Rust 코드가
> 없으므로 승인 요청이나 상태 저하는 지정된 담당자가 아니라
> [채널과 알림](channels-and-notifications-ko.md)의 채널로 전달됩니다.

스튜어드십은 [channels-and-notifications](channels-and-notifications-ko.md)에 연결되어, 에이전트의
도메인 담당자가 그 에이전트 이벤트에 대해 먼저 통보받도록 한다.

### 6.1 에스컬레이션 체인

사람이 필요한 에이전트 이벤트(HIL 요청, degraded 상태, 워크플로우 변경 요청)에 대해
`core/stewardship`은 순서 있는 수신자 리스트를 만든다:

1. 에이전트의 기본 accountable 담당자,
2. 그다음 백업 accountable 담당자,
3. 그다음 도메인 에스컬레이션 담당자,
4. 그다음 informed 담당자,
5. 그다음 관리자 집합.

계획은 각 person 계층의 `hop_timeout_seconds` 힌트를 포함합니다. 담당 체계는 recipient 정렬을
소유하지만 human non-response timer를 소유하지 않습니다. 채널 전달 실패는 notifications
매트릭스의 `on_all_fail: hil_escalate`를 사용합니다. 전달 성공 후 human 결정이 없을 때의
처리는 별도 [에스컬레이션 및 상시 권한](../decisioning/escalation-and-standing-authority-ko.md)
supervisor가 소유합니다. 주기적 shadow 틱은 recipient 단계 구조를 진행하지 않고 due 관측만
기록합니다.

### 6.2 사람 -> 채널 브릿지

notifications 매트릭스는 **channel-id**로 라우팅하지만 담당자는 **사람**이다. 브릿지는 순서대로
해석한다:

1. `agent-stewardship.yaml`의 명시적 `channels[<oid>]` 바인딩,
2. 없으면 `notifications-matrix.yaml`의 에이전트 카테고리 경로(그 사람은 도메인 채널로 도달됨).

`kind: group` 담당자는 항상 매트릭스 카테고리 경로로 해석된다(그룹은 단일 개인 채널이 없다).

### 6.3 그룹 책임 담당자

`kind: group` 담당자는 "이 Entra 그룹에 속한 누구든 담당자"를 뜻한다. 해석기는 주입된
`GroupMembershipProvider`(포크에서는 Graph 기반, 테스트에서는 static)를 통해 그룹 멤버로 확장한다.
확장은 최선 노력다: 프로바이더가 사용 불가면 그룹을 하나의 불투명한 `accountable` 단위로 취급해
도메인 채널로 라우팅하고 경고를 남긴다. 제어 루프는 Graph에서 절대 블록되지 않는다.
Operator 서비스는 별도 `StewardshipIdentityDirectory` 읽기 포트를 사용해 정확한 그룹을
표시합니다. 이 읽기 전용 화면에서 그룹을 확인할 수 있다는 이유만으로 사용자 할당의 정확한
사용자 조회가 그룹을 수락하지 않습니다.

## 7. 검증 게이트 (검증 표면)

> **Rust 버전에는 구현되지 않았습니다.** 이 절은 설계입니다. Core는 해석할 수 있는 지도라면 무엇이든 읽고,
> CI에서 실행되는 검사도 없습니다.

인수인계 정확성은 안전과 관련되므로 검증을 계층화한다.

### 7.1 로더 fail-fast (`load_stewardship_from_mapping`)

Hard 에러(`StewardshipValidationError` 발생, 레이어의 clean 부팅 차단):

- `1` 또는 `2`가 아닌 스키마 `version`,
- 관리자 1명 미만,
- 중복 real 관리자 OID 또는 중복 담당자 대상,
- `agents:` 블록이 15개 판테온 이름 중 하나라도 누락하거나 알 수 없는 에이전트를 지정,
- `accountable` 담당자도 없고 `accept_autonomous`도 없는 에이전트,
- `reason` 없는 `accept_autonomous`,
- 잘못된 대상(`kind`가 {user, 그룹}에 없거나 id가 UUID 형태가 아님),
- v2에서 valid 임무가 없는 accountable 대상, 임무가 있는 informed 대상, 또는 기본과
  서로 다른 백업/에스컬레이션 커버리지가 없는 non-autonomous 에이전트,
- UUID가 아닌 personal-channel 키, malformed 환경 토큰, forbidden pantheon 역할 필드,
- `FDAI_STEWARDSHIP_REQUIRE_BINDINGS=1`일 때 담당자나 관리자 id가 all-zero 자리 표시자로
  남아 있습니다. 담당 체계 지도를 연결하는 모든 deployed 환경은 이 플래그를 명시적으로
  설정해야 하며 포크 여부와 관계없습니다.

### 7.2 Non-blocking 발견 (warn, 커버리지 리포트에 노출)

- 관리자가 정확히 1명(`maintainer_single`),
- bus-factor(서로 다른 accountable 사람)가 1인 에이전트(`bus_factor_one`),
- 임무가 유도되는 v1 에이전트(`duty_derived`, 정보성),
- 유도된 백업이 없는 v1 에이전트(`backup_missing`),
- `N`개 초과 에이전트에 `accountable`인 사람(`over_assigned`, 기본 N=5, 설정 가능),
- `accept_autonomous`에 의존하는 에이전트(`autonomous_no_steward`, 정보성).

### 7.3 Stale-OID 감지

주입된 `IdentityDirectory`(포크에서는 Graph 기반, 테스트에서는 static)에게 각
관리자/담당자 OID가 여전히 활성 계정으로 해석되는지 확인한다. 없는 OID는 `stale_oid` 발견을
만들고 그 사람은 실제 운영 에스컬레이션에서 제거된다(다음 계층 / 관리자로 폴백). 이는 hot 경로
바깥(스케줄)에서 실행되며 제어 루프에서 절대 인라인으로 돌지 않습니다. 운영은
transition-only 발견 사항과 별도의 last-success 하트비트를 저장합니다. 읽기 전용 `/stewardship`
응답은 하트비트가 만료되지 않고 동일한 상태 개정 번호를 가리킬 때만 stale 발견 사항을
병합합니다.

### 7.4 CI 게이트

CI 검사는 다음을 확인하도록 설계했습니다.

- YAML을 해석할 수 있고 에이전트 이름 15개가 정확히 들어 있습니다.
- 파일에 ActionType 역할 필드(`executor`, `judge`, `approver`, `initiators`, `auditor`)가 없습니다. 이
  필드는 포크가 바꿀 수 없는 온톨로지에만 둡니다.
- 저장소의 파일에는 자리 표시자 id만 있고 실제 id는 배포 환경이 제공합니다.

## 8. 워크플로우 변경 통보와 감사

> **Rust 버전에는 구현되지 않았습니다.** 이 절은 설계입니다. 지도 변경에 대한 초안 PR을 열거나 GitHub
> 웹훅을 받거나 영향받는 담당자에게 알리는 Rust 코드가 없습니다.

"정의된 워크플로우"는 작업의 흐름을 정하는 거버넌스 파일입니다. `rule-catalog/workflows/*.yaml`,
`config/agent-stewardship.yaml`, `config/notifications-matrix.yaml`이 여기에 해당합니다. 이 파일을
바꾸려면 다음 순서를 따릅니다.

1. **초안 PR.** GitHub App이 변경을 작성합니다. CODEOWNERS, 자기 승인 금지, 정족수 규칙을 적용합니다.
2. **영향받는 사람에게 통보.** 영향받는 에이전트의 책임자와 참고 대상, 유지관리자에게 누가 무엇을
   바꾸려 하는지 알립니다.
3. **감사.** 행위자, 대상 파일, 변경 전후 요약, 상관관계 id, 시각, 결정을 추가 전용 기록으로 남깁니다.

에이전트를 책임지는 사람이 그 에이전트를 다스리는 워크플로우의 변경을 알게 되고, 변경은 기록으로
남습니다.

## 9. Console 에이전트 oversight 표면

Console의 **에이전트 > 인수인계** 화면(`/agents/handover`)은 에이전트 15개의 주 담당자와 예비 담당자,
유지관리자, 담당자 없이 동작하는 에이전트를 보여줍니다. 저장된 변환 결과를 읽고 Console에서 사람이
지정한 내용을 그 위에 덮어씁니다.

- `GET /api/v1/agents/handover`는 화면 데이터를 반환합니다. 먼저 Operator 서비스의 `/stewardship`에
  묻지만 그 경로가 없으므로 데이터베이스에서 읽은 결과로 답합니다.
- `POST /api/v1/agents/handover/stewards`는 에이전트 하나의 주 담당자와 예비 담당자를 감사 기록과 함께
  저장합니다. 데이터베이스 쓰기가 켜져 있어야 합니다.
- `POST /api/v1/settings/iam/assignments`는 접근 설정에서 같은 종류의 지정을 저장합니다. 두 화면이 같은
  담당을 지정하면 나중 변경이 적용됩니다.

모든 응답에는 `grants_execution_authority: false`가 들어 있습니다. 담당자 지정은 역할, 승인 권한, 실행
권한을 바꾸지 않습니다. 이 화면은 `config/agent-stewardship.yaml`을 쓰지 않으며 Git 자격 증명도 갖지
않습니다. 업로드한 파일을 검토용 초안 지도로 바꾸는 기능은 구현되지 않았습니다(11절).

## 10. 보안과 안전

- 담당 체계는 실행자 신원을 보유하거나 부여하지 않습니다.
- Console에서 지정한 담당자는 감사되는 데이터베이스 기록입니다. 승인이 아니며 검토된 파일을 바꾸지도
  않습니다.
- 전달 경로를 정할 때 쓸 수 있는 신원은 객체 id뿐입니다. 이름과 이메일은 참고 정보입니다.
- 고객을 식별할 수 있는 값은 이 저장소에 넣지 않으며 실제 id는 배포 환경이 제공합니다.

## 11. 담당자 인수인계 부트스트랩 (문서 수집)

> **Rust 버전에는 구현되지 않았습니다.** 이 절은 설계입니다. 문서 수집 서비스는 `/documents/ingest`로
> 받은 문서를 저장하지만, 거기서 담당자를 추출하는 코드는 없습니다.

지도를 직접 채우는 대신 기존 문서(RACI 표, 당직표, 조직도, 운영 절차서)를 올리면 검토할 **초안** 지도를
만드는 기능입니다([이슈 #23](https://github.com/dotnetpower/fdai/issues/23)). 초안이 저절로 적용되는 일은
없습니다.

1. **구조화된 추출.** 모델 없이는
   `Agent: <name>; responsibility: <value>; subject: <kind>; identity: <display name>` 형식만 인정합니다.
   자유로운 글에 나온 역할 단어나 이름으로 사람을 고르지 않습니다.
2. **모델 해석.** 그 밖의 글은 모델에 맡길 수 있지만, 독립된 두 번째 검토가 동의하고 각 제안이 사람을
   지목한 줄을 그대로 인용할 때만 인정합니다. 모델을 설정하지 않으면 아무것도 제안하지 않습니다.
3. **신원 확인.** 객체 id는 디렉터리 조회로만 정하며, 활성 계정 하나와 정확히 일치할 때만 인정합니다.
   일치하는 항목이 없거나 여럿이면 추측하지 않고 표시합니다.
4. **신뢰도 하한.** 하한보다 낮은 제안, 확인되지 않은 사람, 담당자가 없는 에이전트는 사람이 보도록
   따로 나열합니다.

결과는 사람이 검토하고 병합하는 초안 PR 하나가 됩니다. 전체 수명 주기는
[agent-stewardship-operations-ko.md](agent-stewardship-operations-ko.md)에 있습니다.

## 12. 범위 밖 (별도 추적)

- 비-Azure 신원 공급자(TBD,
  [FDAI 핵심 원칙](../../../.github/copilot-instructions.md#fdai-core-principles-must) 참조).
