---
title: 사용자 RBAC와 Entra 아이덴티티
translation_of: user-rbac-and-identity.md
translation_source_sha: 0d573879e154fa775dd8194f63d6ee7e328a3881
translation_revised: 2026-12-24
---

# 사용자 RBAC와 Entra 아이덴티티

이 문서는 `enterprise-identity-governance` 추가 기능을 선택했을 때 **사람 사용자**가
Console, ChatOps 및 catalog-as-code 저장소에서 인증, 인가 및 감사되는 방법을 설명합니다.
헤드리스 관찰 우선 기본값은 Entra 앱, FDAI 역할 그룹, Graph 권한 또는 사람 승인 의존성을
만들지 않습니다. 비인간 신원은 [security-and-identity-ko.md](../architecture/security-and-identity-ko.md)와 [deploy-and-onboard-ko.md](../deployment/deploy-and-onboard-ko.md)에서 다룹니다. Reader 권한의 자체 상태 읽기는 변경하지 않은 전체 스냅숏과 별개로 모델 역할 등록 정보를 독립적으로 고정한 타입 지정 `model_provider_scope` 근거를 제공할 수 있습니다. 하위 어댑터 관측으로 전체 어댑터 상태를 Healthy로 만들지 않습니다. 프로바이더 관측은 사람의 역할, 승인, 정족수, 실행기 신원, 운영 수락을 부여하지 않습니다. 실제 wheel 및 독립 import 검사는 패키징만 입증합니다.

내장 비교 구간의 비율은 Reader가 읽는 프로세스 텔레메트리이지 정책 관리자 지정, 사전 권한,
승인 또는 승격 근거가 아닙니다. 결과를 알 수 없거나 가짜인 생산자 상태로 사람의 권한을
부여하거나 실행 보호 조건을 해제할 수 없습니다.

*사람* 측면의 P0 blocker "최종 아이덴티티 매핑 (외부 IdP ↔ Entra ↔ Managed Identity)"
([security-and-identity-ko.md#open-decisions](../architecture/security-and-identity-ko.md#열림-decisions))
을 해결; executor-측 매핑은 거기 선언된 대로 유지.

> RBAC는 사람이 어떤 작업을 할 수 있는지 정의합니다. 별도의 [담당 체계](agent-stewardship-and-handover-ko.md)는
> FDAI가 업무를 수행하는 동안 15개 에이전트 각각의 책임, 에스컬레이션 및 인수인계 담당자를 정합니다.
> 두 역할은 한 사람에게 겹칠 수 있지만 담당자라는 사실만으로 RBAC 기능을 부여하지 않습니다. 별도로 검토된 [사람 보고선](human-report-lines-and-approval-routing-ko.md)은 가장 가까운 관리자를 추천할 수 있지만 해당 사람은 현재 RBAC 및 ActionType 정책을 계속 충족해야 합니다. 인증된 설정 카탈로그 조회는 별도의 범위가 제한된 모델 구성 읽기 모듈을 사용하며, 배포된 모델을 발견했다고 해서 모델 선택, 프로비저닝, 담당자 할당 또는 실행 권한을 부여하지 않습니다.
> 로컬과 배포 환경의 대화 조립은 `iam_composition` 모듈을 통해 기존 담당 체계, 디렉터리 및 할당 인터페이스에서 선택적 읽기 전용 관계 어댑터를 연결하며 주입된 확인기를 보존합니다. 생성 시 읽기나 쓰기는 수행하지 않습니다. 증명은 인증된 사람, 고정된 대상 에이전트, 원본 리비전 및 최대 5분의 유효 기간에 결속합니다. Core는 신원과 시각을 다시 확인한 뒤 식별자가 없는 프롬프트 프로필을 사용합니다. 근거가 없거나 오래되었거나 모호하거나 일치하지 않으면 관계는 확인되지 않은 상태로 남으며 RBAC, 승인 또는 실행기 신원을 바꾸지 않습니다. 같은 모듈은 원래 `AssignmentNoticeBridge`와 `build_assignment_notice_bridge` 객체를 `HilDecisionOutboxBridge`와 함께 래퍼 없이 다시 내보냅니다. 배정과 HIL 전송의 가져오기 경로만 모으며 결정의 인증과 인가, Core 전용 배정 사례 쓰기, 실행기 신원은 바뀌지 않습니다.

> 고객-비종속: 아래 모든 그룹 이름, 앱 registration 이름, GUID는 **자리 표시자** ;
> 포크가 구성으로 실제 값 공급
> ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

## 구현 상태
### 구현 범위

| 영역 | 상태 | 근거 | 참고 |
|------|------|------|------|
| 검증된 대화 담당 관계 맥락 | implemented | `adaptive_relationship.py`, `dialogue_relationship.py`, 집중 SDK, Operator, Core 및 프롬프트 검사 | 로컬과 배포 환경의 기본 조립은 서버에서만 주체, 대상 및 만료 시각을 검증하는 같은 경로를 사용합니다. 관계는 고정 역할의 답변에 참고할 뿐 권한을 부여하지 않습니다. |
| 활동 관찰의 사람 및 workload identity 분리 | 구현됨 | `fdai_operator_service/activity_projection.py`, `test_activity_projection.py`, 이 문서의 인증된 관찰 계약 | 영속 현재 상태 활동은 hash된 correlation 참조만 전달하며 Reader bearer 게이트와 relay workload credential은 계속 분리되고 어떤 활동 행도 executor 권한을 얻지 않습니다. |
| Break-Glass 활성화 요청 경계 | 구현됨 | `services/operator-service/src/fdai_operator_service/families/iam/break_glass.py`; `capabilities.py`; `services/operator-service/tests/test_operator_break_glass_activation.py` | `POST /system/break-glass/activation`은 BreakGlass 전용 `activate-break-glass` 기능과 비어 있지 않은 인시던트 id 및 사유, 한도 안의 미래 오프셋 인식 만료 시각을 요구합니다. 감사 전용 projection만 기록하며 HIL 승인이나 executor identity를 부여하지 않습니다. 영속 활성화 저장소, TTL 적용, 사인인 알림은 배포 작업으로 남습니다. |
| 사람 승인 콜백 신원 | 구현됨 | `families/iam/hil_callback.py`, `hil_callback_authority.py`, `hil_decision_outbox.py`, `postgres_iam.py`, 집중 콜백, 영속성, Kafka, 워크플로 및 카나리 테스트 | Teams는 구성된 봇에 발급된 API 대상 OBO 토큰, 정확한 공급자-Entra 매핑, 별도로 구성된 그룹 연결 팀과 채널을 요구합니다. Slack은 별도의 브라우저 인계를 사용합니다. 콜백 결정은 제안 우선 영속화를 복구하고 영속 Operator 보낼 편지함을 통해 게시됩니다. BreakGlass는 사람 승인 권한을 부여하지 않습니다. |
| Slack 서명 행위자 인계 | 구현됨 | `families/iam/slack_handoff.py`, `slack_adapter.py`, `test_slack_hil_interactivity.py`, 집중 Operator/Console 검사 및 합성 데스크톱 검사 | 작업에 결합된 Slack 단추에는 승인 ID만 담습니다. 서명된 클릭으로 5분 동안 유효한 일회용 인계를 만듭니다. 결정에는 클릭 이후의 서명된 Entra API 토큰 `auth_time`, 현재 매핑과 승인 보류 문맥, 현재 역할 및 자기 승인 차단 검사가 필요합니다. 클레임이 없으면 차단합니다. 실제 Slack/Entra 및 PostgreSQL nonce 동시성 근거는 아직 없습니다. |
| 선택적 테넌트 로컬 Entra 부트스트랩 선언 | 구현됨 | `packages/deployment-cli/src/fdai_deployment_cli/entra_bootstrap.py`; `scripts/deployment/azure/genesis_entra.py`; 집중 부트스트랩 및 저장소 구성 테스트(`50 passed`) | 명시적 `enterprise-identity-governance` 추가 기능만 API, SPA, 승인 봇, 서비스 principal, 역할 그룹 5개, 역할, 범위 바인딩, 원시 `policy-admin` App Role, `auth_time` 선택적 액세스 토큰 클레임 요청을 만들고 읽어옵니다. 기본값은 이 단계를 건너뜁니다. #1541 병합 후 #335를 `not_planned`/대체됨으로 닫되 엔터프라이즈 기준을 완료했다고 주장하지 않습니다. |
| 로컬 Browser Entra 세션 복원력 | 구현됨 | `console/src/auth-session.ts`; `console/src/auth.ts`; `console/src/console-data-mode.ts`; 집중 Console 인증 및 데이터 모드 테스트와 typecheck | MSAL Browser v4는 loopback origin에서만 암호화된 `localStorage`를 사용하고 배포 origin에서는 `sessionStorage`를 유지합니다. Redirect가 반환한 계정을 MSAL active account로 설정하고, 다시 로드할 때는 배열 순서가 아니라 안정적인 account id로 같은 신원을 복원합니다. 캐시 계정이 하나면 이를 사용할 수 있지만 여러 계정이 있고 active account가 없으면 계정 선택기를 요구합니다. 로그아웃은 redirect 전에 active 선택을 지웁니다. 시작 시, 30분마다, 포커스, 표시 상태 또는 네트워크 복구 뒤에 하나로 병합된 새로 고침을 실행합니다. |
| 알림 통합 구성 및 진단 | 구현됨 | `teams_workflow_binding.py`; `teams_workflow_diagnostics.py`; `families/iam/{capabilities,settings,manifest}.py`; 집중 바인딩, 진단 및 IAM 기능군 테스트 | Owner는 Teams 엔드포인트를 저장하고 테스트할 수 있습니다. Contributor, Approver 및 Owner는 `no-store` 응답으로 시크릿이 없는 바인딩 버전과 시각 메타데이터만 받으며 엔드포인트 값은 브라우저로 반환되지 않습니다. 바인딩 저장소를 배포하지 않았으면 일반 메타데이터 조회는 HTTP 실패 대신 `visible: true`, `configured: false`, `storage_available: false`를 반환합니다. 시크릿 표시와 쓰기 경로는 계속 사용할 수 없습니다. Reader와 BreakGlass에는 `visible: false`만 반환합니다. Slack은 일회성 테스트로 유지합니다. 모든 Teams 저장, 테스트 및 메타데이터 조회 감사 기록에는 URL을 넣지 않습니다. |
| 사용자별 비용 거버넌스 접근 | 구현됨 | `CostAccessGrant`, `CostDisclosureCeiling`, 비용 거버넌스 Operator 경로 및 집중 테스트 | Reader는 시간 검사와 배포 공개 상한을 적용하기 전에 principal, 목적, scope가 일치하는 최신 grant를 선택합니다. 서버는 직렬화 전에 `hidden`, `aggregate`, `masked` 또는 `detailed` 공개 정책을 적용하며, 권한은 패키지를 활성화하거나 액션을 승격할 수 없습니다. |
| IAM 관리 진단 및 요청 변환 결과 | implemented | `entra_directory.py`; `families/iam/iam_routes.py`; `postgres_iam.py`; `console/src/routes/settings-iam*`; `console/tests/e2e/settings-{iam,overlay,production-controls}.spec.ts`; 집중 Operator, Console 및 Browser 테스트 | Console은 FDAI Owner와 테넌트 관리자를 구분하고, Owner 전용 Graph 조회가 끝나기 전에 검증된 기본 변환 결과를 표시하며, 승인이 멤버십을 변경했다고 주장하지 않고 영속 요청 및 검토 제안을 표시합니다. 성공한 명단 조회는 인증된 API 클라이언트 안에서만 하나로 병합해 30초 동안 캐시하며 역할, 기능, 실패 응답 또는 공유 HTTP 저장소는 캐시하지 않습니다. |
| 독립적으로 검토한 회수 의도 | implemented | [회수 의도](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/human_assignment/revocation_intent.rs); [기록된 실행 체크포인트](../../internals/handover-lifecycle-hardening-20260914.md#execution-source-critique-checkpoint) | 요청/결과 `1.1.0`이 원래 사례와 대체 사례의 리비전을 고정합니다. 새 제거 검토, 원래 사례의 CAS 보류, 독립 IAM 회수, 검토 전용 이전 임무 PR은 별도 결과입니다. Core에는 변경 대체 경로가 없으며 격리 경로에도 현재 승인, 안전장치, 독립 승격이 필요합니다. |
| Core와 Operator 인수인계 권한과 예산 | implemented | [수락](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/families/iam/handover_acceptance.rs); [세션 예산](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/families/iam/handover_session_budget.rs); [Core 연결](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/core_handover.rs); [기록된 Core 근거](../../internals/handover-lifecycle-hardening-20260914.md#core-source-and-retrieval-critique-checkpoint) | 영역 6개, 독립 검토, 개인 전체의 영속 제한, 현재 Core 목표/검토자/원본 허용/검색 연결을 구현했습니다. Reader 백업은 현재 관찰한 역할 그룹 소속과 정확한 문서 ACL이 일치해야 합니다. 비공개 메타데이터, 임무 이름, App Role만으로 부족한 그룹 근거를 채우지 않습니다. |
| 범위별 담당 검토와 H10 UI | implemented | [범위별 런타임](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/scoped_duties.rs); [Console 작업 영역](../../../console/src/routes/scoped-duty-workspace.tsx); [기록된 H10 UI 근거](../../internals/handover-lifecycle-hardening-20260914.md#h10-console-implementation-and-focused-critique-evidence): 단위 테스트 95개, Playwright 시나리오 6개 | Owner 전용 사용자/그룹/일정 임무, 정확한 범위, UTC 구간, 고정 대체 담당자, 검토, 병합 관측, 사례 대체를 연결했습니다. HTTP 202는 Core 처리 대기입니다. 데스크톱/모바일, 계정 초기화, 대비 근거는 실제 경로의 합성 근거이며 전체 WCAG/평가 기준이나 실제 운영 인증이 아닙니다. |
| 격리된 사용자 접근 전달과 역방향 작업 | implemented | [런타임 연결](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/human_access_runtime.rs); [격리 실행기](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/isolated-executor/src/migrated/human_access.rs); [기록된 실행 근거](../../internals/handover-lifecycle-hardening-20260914.md#execution-source-critique-checkpoint): 담당 검사 132개와 일부가 겹치는 별도 실제 SQL/고정 에이전트 검사 21개 | 원래 Action/자료/HIL, 변경하지 않은 승인 리비전, 정확한 준비, 현재 승인 정책/비상 정지/상태, 전용 신원, 7개 안전장치, 연산과 무관한 멤버십 잠금으로 Thor를 제한합니다. 독립 Heimdall 근거와 공유 종결이 효과보다 먼저입니다. Vidar의 새 승인 역방향 작업은 원래 변경 소유권, 현재 수요, 대상 세대를 보존하며 이전 승인이나 역할 권한을 복사하지 않습니다. |
| 제한된 원본 관찰과 준비도 조회 | implemented | [Core 원본 허용 확인기](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/persistence/postgres_handover_admission.rs); [준비도 모델](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/human_assignment/readiness.rs); 위에 기록된 실제 SQL 및 집중 근거 | 제한된 원본/ACL/검색 함수는 원시 문서 테이블 `SELECT` 권한을 주지 않습니다. 준비도의 `source_gaps`는 이제 비어 있지만 외부 차단 요인, 10분 만료, `shadow`, `operationally_ready=false`는 유지합니다. 실제 배포, 변경 권한, 전체 작업 검증을 뜻하지 않습니다. |

### 구현 이력

새 이력은 [영문 구현 이력](user-rbac-and-identity.md#implementation-history)에만 추가하며 아래 기존 번역 이력은 그대로 보존합니다.
| 날짜 | 상태 | 변경 | 근거 | 남은 작업 |
|------|------|------|------|-----------|
| 2026-10-20 | 구현됨 | 액세스 요청의 독립 검토는 유지하면서 추가 검토 메모를 선택 사항으로 바꿨습니다. Console은 제출 전에 자기 검토 컨트롤을 비활성화하고 다른 Owner가 요청을 결정해야 한다고 안내합니다. | `current change`, #2311, 집중 Console, Operator IAM 및 Core 액세스 요청 테스트. | 공급자 멤버십 적용과 독립적인 효과 검증은 브라우저 검토 경계 밖에 남습니다. |
| 2026-09-29 | implemented | Console 경로, Slack 및 Teams 콜백 서비스와 결정 트랜잭션에서 보류된 범주 전용 거부에 대해 개발 Owner의 증명된 자기 승인 외의 모든 승인을 거부하고, 다른 권한 있는 승인자의 반려는 허용했습니다. | `current change`; `families/iam/hil_callback_decision.py`, `families/iam/hil_development_approval.py`, `postgres_hil_decision.py`, `projection_logic.py`; `services/operator-service/tests/test_hil_development_owner_only.py` 통과. | [#1623](https://github.com/dotnetpower/fdai/issues/1623)에서 실제 Owner 실행 기록 하나를 보존합니다. |
| 2026-09-29 | implemented | Console 경로, Slack 및 Teams 콜백 서비스와 결정 트랜잭션에서 요청한 개발 Owner가 보류된 범주 전용 거부를 반려할 수 있게 했습니다. 반려는 권한을 부여하지 않으며 승인은 기존 규칙을 모두 유지합니다. | `current change`; `families/iam/hil_callback_decision.py`, `postgres_hil_decision.py`; `services/operator-service/tests/test_hil_development_owner_only.py` 통과. | [#1623](https://github.com/dotnetpower/fdai/issues/1623)에서 실제 Owner 실행 기록 하나를 보존합니다. |
| 2026-09-26 | 구현됨 | 브라우저에 행위자, 역할, 해시 또는 권한을 주지 않고 Slack A1 아웃바운드 단추를 서명된 서버 출처 브라우저 인계에 연결했습니다. | `current change`, `slack_adapter.py`, `test_slack_hil_interactivity.py` 및 집중 Operator/Console 검사. | #943을 위해 실제 Slack 클릭, 현재 매핑, 클릭 이후의 서명된 `auth_time`, PostgreSQL nonce 동시성 검사 및 작성자 확인을 보존합니다. |
| 2026-09-26 | 진행 중 | 서명된 Slack 상호작용과 일회용 행위자/작업 인계를 기존 결정 서비스에 추가했습니다. 브라우저 데이터는 행위자나 권한을 선택할 수 없습니다. | `current change`, `slack_handoff.py`, `hil-queue.tsx`, 집중 IAM 및 Console 검사. | API 토큰의 서명된 Entra `auth_time`을 구성하고 확인하며, 인증된 브라우저와 Slack 클릭 증적 및 채널 전달을 검증한 뒤 #943 기준 3을 완료합니다. |
| 2026-09-14 | implemented | 현재 역할 그룹에 근거한 Reader 검토, 엄격한 문서 허용, 정확한 Operator SQL 역할 검사, 최초/이전 검토의 재검증을 추가했습니다. 대상 잠금, 독립 실행기 연결, IAM 결과 수신은 미완료 소스 작업으로 분류를 바로잡았습니다. | `current change`; `test_handover_reviewer_groups.py`, `test_entra_directory.py` 및 수락 검사 35개 통과; 실제 SQL 수명 주기/검토자 검사 48개 통과 | 실제 그룹/ACL 근거는 별도로 보존합니다. H10, 대체 Core 연결, 의미 컴파일, 긴급도, 실행 소스 연결은 미완료이며 IAM 결과나 승격을 활성화하지 않았습니다. |
| 2026-09-06 | implemented | 선택적 대화 관계를 현재 담당 체계와 디렉터리 근거에 결속했습니다. 시스템 프롬프트에 주체 식별자를 노출하거나 사람과 실행기의 권한을 바꾸지 않습니다. | `current change`; 집중 Python 검사 653개에 포함된 담당 관계 및 프롬프트 검사 통과 | 별도로 승인된 실제 디렉터리 및 모델 근거를 보존합니다. |
| 2026-09-01 | implemented | ID 및 액세스 요청 계약을 복구하고, 명시적인 FDAI Owner 및 디렉터리 진단을 추가하고, 로컬 및 배포 자격 증명에 읽기 전용 Graph 디렉터리를 연결했으며, 오해를 일으키는 사용자 추가 문구를 실제 요청-검토-적용-검증 경계로 교체했습니다. | `current change`; `entra_directory.py`; `postgres_iam.py`; `settings-iam*.tsx`; 집중 Operator, Console, 카탈로그 및 Playwright 검사. | 자동 멤버십 변경을 주장하기 전에 배포된 Graph 읽기 증적을 보존하고 별도로 승격되는 할당-IAM 적용 워크플로를 완료합니다. |
| 2026-09-01 | 구현됨 | 암호화된 로컬 및 Key Vault 기반 Teams Workflows 엔드포인트 영속화와 Contributor, Approver 및 Owner용 감사된 `view-integration-secrets` 기능을 추가했습니다. Reader와 BreakGlass에는 바인딩 메타데이터를 제공하지 않습니다. | `current change`; `teams_workflow_binding.py`; `teams_workflow_diagnostics.py`; `families/iam/{capabilities,settings,manifest}.py`; 집중 Operator 테스트 53개 통과; Terraform 검증 통과. | Key Vault reveal 경로를 검증됨으로 주장하기 전에 배포 런타임 증적을 보존합니다. |
| 2026-08-28 | 구현됨 | Slack 진단 경로를 추가한 뒤 경로 팩터리와 일치하도록 고정된 IAM 기능군 매니페스트 순서를 수정해 경로 동등성 검사를 약화하지 않고 Operator API 시작을 복구했습니다. | `current change`; `families/iam/manifest.py`; 집중 IAM 기능군 매니페스트 테스트 통과 | 추가 경로 순서 작업은 남아 있지 않으며 배포된 공급자 증적은 별도로 유지합니다. |
| 2026-08-29 | 구현됨 | 목적과 범위로 제한되는 사용자별 비용 거버넌스 접근 및 서버 측 비승격 공개 정책을 추가했습니다. | `current change`; 서비스 계약, Operator 경로, 이행, 공개 정책 속성 및 조회 없음 테스트. | 접근 검토와 무단 공개가 없는 실제 캠페인 증적을 보존합니다. |
| 2026-08-28 | 구현됨 | 엄격한 엔드포인트 검증, 안전한 재시도 요청 id, 범위가 제한된 공급자 호출, 비밀 없는 영속 감사 메타데이터를 갖춘 Owner 범위 일회성 Teams Workflows 및 Slack 수신 웹후크 진단을 추가했습니다. | `current change`; `settings.py`; `teams_workflow_diagnostics.py`; `slack_webhook_diagnostics.py`; 집중 진단 테스트. | 운영 검증을 주장하기 전에 배포된 공급자 증적을 별도로 보존합니다. |
| 2026-08-13 | 구현됨 | 이전 출처 이력을 재구성하지 않고 구현 ledger를 도입했으며 영속 현재 상태 활동이 전달하는 범위 제한 identity를 기록했습니다. | 현재 출처와 `test_activity_projection.py`, 통과한 focused 영속성 및 projection 테스트 | 별도로 설계된 운영 Break-Glass 활성화 경계를 추가합니다. |
| 2026-08-15 | 구현됨 | BreakGlass 전용 기능, 인시던트 id, 사유, 한도 안의 미래 만료, 감사 전용 projection을 갖춘 `POST /system/break-glass/activation` 요청 경계를 추가했습니다. | `current change`; `services/operator-service/src/fdai_operator_service/families/iam/break_glass.py`; `pytest services/operator-service/tests` (308 passed, 1 skipped). | 배포에서 영속 활성화 저장소, TTL 적용, 사인인 알림을 연결합니다. |
| 2026-08-21 | 구현됨 | 배포 token 저장이나 API 검증을 바꾸지 않고 loopback 전용 영속 MSAL cache와 App 수명 주기가 소유하는 proactive refresh loop 하나를 추가했습니다. | `current change`; `console/src/auth-session.ts`; `console/src/auth.ts`; `console/src/app.tsx`; focused 인증 테스트 10개와 Console typecheck가 통과했습니다. 보존하지 않은 loopback Browser 검사에서 MSAL `sessionStorage` 항목 없이 두 번째 탭을 복구했고 startup refresh 한 번의 성공을 관찰했습니다. | runtime 검증을 주장하기 전에 webview 재생성 또는 야간 중단을 통과한 관리되는 Browser 증적을 보존합니다. |
| 2026-08-31 | 구현됨 | 콜백이 제공한 신원과 역할을 서버가 검증한 Teams 및 매핑된 Slack Entra 권한으로 교체했습니다. 콜백 문맥, 만료, 사유, 자기 승인 차단, 중복 처리, 첫 감사 시각 보존, 제안 우선 복구 및 영속 Kafka 게시가 이제 실패 시 차단됩니다. Teams 대상은 RBAC 그룹 id가 아니라 별도의 그룹 연결 팀과 채널에서 파생됩니다. | `current change`, 집중 Operator IAM, PostgreSQL, Kafka, 조립, 워크플로 승인 및 로컬 카나리 검사. | 토큰이나 테넌트 값을 저장하지 않는 통제된 배포 Teams OBO 및 브로커 수락 증적을 하나 보존합니다. |
| 2026-09-14 | implemented | IAM 실행을 활성화하지 않고 제한된 회수 의도, Operator 목표 수락/세션, 제한된 원본 읽기, Owner 전용 준비도 경계를 강화했습니다. | `current change`; 위 소스; 주 구현 세션에서 실제 SQL을 포함한 집중 작업 테스트 451개, Console 단위 테스트 41개, 너비 4개와 키보드 펼침, 200% 텍스트, 강제 색 모드를 다룬 격리 문서 화면 시나리오 통과를 보고했습니다. | 대체 Core의 현재 원본 허용/검토자 연결, Reader 백업 그룹 ACL 등 명시된 소스 공백은 열려 있습니다. 외부 공급자, 신원, GitHub App, IAM 결과, 잠금, 훈련, Teams, 문서, 배포, 코호트 근거는 별도 요건입니다. |

### 남은 작업
- [x] 운영 Break-Glass 활성화 endpoint가 존재하며 인시던트 id, 사유, 한도 안의 미래 만료 시각을 요구하고 활성화 감사 근거를 기록하면서 런타임 HIL 승인이나 executor identity를 부여하지 않습니다. `services/operator-service/tests/test_operator_break_glass_activation.py`가 이를 증명합니다.
- [ ] 배포에서 영속 활성화 저장소, TTL 적용, 사인인 알림을 연결하고 관리되는 활성화 영수증 하나를 보존합니다.
- [ ] cache된 인증 artifact를 노출하지 않고 webview 재생성 또는 야간 중단을 통과한 loopback Browser 증적 하나를 보존합니다. Conditional Access 또는 MFA challenge는 대화형 인증 경계로 유지됩니다.
- [x] 현재 Core 목표, 검토자 적격성, 원본 허용, 독립 검색을 연결했습니다. [Core 체크포인트](../../internals/handover-lifecycle-hardening-20260914.md#core-source-and-retrieval-critique-checkpoint)에 소스와 실제 SQL 근거가 기록되어 있습니다.
- [ ] [#458](https://github.com/dotnetpower/fdai/issues/458) 및 의존 항목의 통제된 Reader 백업 그룹 ACL, 현재 배포 신원, Graph/GitHub/Teams, 역방향 훈련, 문서 수명 주기, 독립 승격/코호트 근거를 보존합니다.
- [x] #946의 영문/한국어 검토, 정본 생성, 정상 훅과 [PR #1014](https://github.com/dotnetpower/fdai/pull/1014) 전달을 완료했습니다. 정확한 헤드의 CI `34925881557`과 병합 후 CI `34926168342`가 통과했습니다.
- [x] [#1017 UI 기록](../../internals/handover-ui-evidence-20260915.md)에 평가 기준 50개와 로컬 키보드, 긴 내용/펼침 상태, 오류/요청 대기, 개별 작업, 클라이언트/목표 격리 근거를 보존했습니다. 소스 전달은 #1014와 별도로 #1017에서 추적합니다.
- [ ] 전체 WCAG/UI 점수를 주장하기 전에 명시한 브라우저/스크린 리더 조합으로 실제 영문/한국어 안내를 보존합니다. 평가 결과는 `needs-human`이며 [운영 기준](human-agent-assignment-implementation-plan-ko.md#완료-정의)은 열린 상태입니다.

## 1. 상기하는 설계 원칙

세 안전 원칙이 이 설계를 관장; 아래 모든 선택이 이들을 보존:

1. **자기승인 없음** - 거버넌스 변경 요청자(PR 저자, HIL 트리거)는 승인자가 되어선 안 됨.
  CI + GitHub CODEOWNERS로 강제, 롤 분리로 아님.
2. **승인 ≠ 실행** - 사람은 작성, 검토, 승인하고 executor Managed Identity만 실행합니다.
3. **콘솔은 비특권 표면** - 범위가 제한된 요청을 제출할 수 있지만 executor identity를 받거나
   리소스를 변경하지 않습니다. 카탈로그 초안은 GitHub App PR을 사용합니다
   ([console-operations-ko.md](console-operations-ko.md)).

Operator Service는 token 검증과 server-owned App Role 해석 후에만 role을 serialize하며 browser payload는 이를 넓힐 수 없습니다. Core는 read 전에 principal-scoped purpose를 재검사하고 broker command identity는 executor 권한을 부여하지 않습니다.
계약은 일반 역할 4개와 고정된 토픽만 허용하고 준비 상태에는 구성된 모든 브리지 워커가 필요합니다. 트랜잭션 저장과 재생은 모든 조회 결과를 요청·신원·결과 다이제스트에 결속합니다. 배정 요청은 추가 전용 Operator 증적과 동일한 고정 에이전트 검토·감사 연결을 로컬과 배포 환경에서 사용합니다. Core 전용 사례 쓰기와 정확한 명령 증적은 화면의 승인이 배정·IAM 권한으로 바뀌는 것을 막습니다. 독립 Owner 검토에서 요청자와 대상자는 모두 제외합니다.

정확한 HIL 결정 재생은 결정과 정규화된 승인자 신원을 모두 보존해야 합니다. 다른 승인자가 같은
멱등성 키를 재사용하면 결정이 같아도 충돌로 처리합니다.

설정의 추가 조회와 컨트롤은 인증된 서버 변환 결과의 관리 기능을 사용합니다.
요청 참조는 디렉터리 관측이 아닙니다. 요청한 역할과 검증된 멤버십을 구분하며,
요청 승인만으로 역할 부여나 회수의 효과를 확인했다고 표시하지 않습니다.
사용자 목록이나 요청을 조회할 수 없으면 빈 목록으로 확정하지 않고 상태를 명시합니다.
모델 설정 저장 후 재조회도 GET과 같은 승인된 기능을 보존할 뿐 새 역할을 부여하지 않습니다.

## 2. 롤 모델 (4티어 + Break-Glass)

Azure RBAC(읽기 담당 / 기여자 / Owner) 모델. 일상 4개 롤 + 하나의 분리된 break-glass
그룹. 롤은 **의도적으로 coarse-grained** - 차별화는 더 많은 롤 추가가 아니라 CI 검사,
CODEOWNERS 경로, 앱 레벨 정당화에서 옴.

| # | 롤 | Entra 보안 그룹 | 유사 | 가능 |
|---|-----|----------------|------|------|
| 1 | **읽기 담당** | `fdai-readers` | Azure 읽기 담당 | 콘솔 조회: KPI 대시보드, 감사 로그, shadow 결과, HIL 큐 및 읽기 담당 권한으로 허용된 대화 도구 사용 |
| 2 | **기여자** | `fdai-contributors` | Azure 기여자 | 읽기 담당 + 초안 PR 작성 및 범위가 제한된 백그라운드 읽기 조사 시작 |
| 3 | **Approver** | `fdai-approvers` | (검토자) | 읽기 담당 + 거버넌스 PR 리뷰/승인 + 런타임 HIL 요청 승인 + enforce 승격 / exemption / 재정의 승인 (고위험은 quorum - §5 참조) |
| 4 | **Owner** | `fdai-owners` | Azure Owner | Approver + 비상 정지 트리거 + 런타임 설정, 환경 모델 바인딩 초안 및 Entra 그룹 멤버십 관리 + 인프라 IaC 적용 |
| - | **Break-Glass** | `fdai-break-glass` | (별도 비상 계정) | Console 조회, 비상 정지, 비상 접근 권한 부여 기능만 가집니다. 런타임 HIL 승인 기능은 없으며 Owner의 superset이 아닙니다. |

**티어 추가 없이 모델을 안전하게 유지하는 규칙**

- 사용자는 여러 그룹에 소속 가능(예: 기여자와 Approver 모두), 하지만 **자기승인 없음**
  CI 검사가 여전히 자신의 PR 승인을 블록. 검사는 그룹 멤버십이 아니라 PR 저자 trailer와
  리뷰어의 Entra OID를 비교.
- **Break-Glass는 Owner 안에 중첩되지 않음.** 별도 관리 그룹; Owner 계정도 `fdai-break-glass`
  에 없으면 break-glass 액션을 authorize하지 않음. 이는 Owner 계정이 손상되어도 영향 범위
  제한.
- **활성화 시 검증된 자격을 보존합니다.** 토큰 확인 과정은 기존 전역 비상 정지와 비상 접근
  기능을 위해 `BreakGlass` 역할을 보존합니다. 사람 승인 기능 매핑에서는 `BreakGlass`를
  제외하므로 콜백 경로가 비상 자격을 승인 권한으로 바꿀 수 없습니다.
- **현재 activation 경계.** `RoleResolver.activate_break_glass`는 인시던트 id와 future 만료를
  검증하는 pure activation 기본 요소입니다. `POST /system/break-glass/activation`이 그 앞의 요청
  경계로, BreakGlass 전용 `activate-break-glass` 기능과 인시던트 id, 사유, 한도 안의 미래 만료를
  요구하고 감사 전용 projection을 기록합니다. 호출 principal을 elevation하지 않으므로 토큰의
  BreakGlass 점유만으로는 여전히 HIL 승인 자격이 생기지 않습니다. persistent activation 저장소와
  TTL 적용 조립은 배포 작업으로 남습니다.
- **PIM은 선택**. 상류는 요구하지 않음. Entra ID P2 있는 포크는 just-in-time 활성화를 위해
  `fdai-approvers` / `fdai-owners` 위에 PIM을 얹을 수 있지만, 기본 모델은 P1에서 작동.

## 3. 페르소나 → 액션 매트릭스

| 액션 | 읽기 담당 | 기여자 | Approver | Owner | Break-Glass |
|------|:------:|:-----------:|:--------:|:-----:|:-----------:|
| 콘솔 조회 | ✓ | ✓ | ✓ | ✓ | ✓ |
| 대화형 읽기 전용 대화 시작 | ✓ | ✓ | ✓ | ✓ | |
| 범위가 제한된 백그라운드 읽기 조사 시작 | | ✓ | ✓ | ✓ | |
| 규칙 / 룰셋 초안 PR 작성 | | ✓ | ✓ | ✓ | |
| 할당 / exemption / 재정의 초안 PR 작성 | | ✓ | ✓ | ✓ | |
| 표준 거버넌스 PR 리뷰 + 승인 | | | ✓ | ✓ | |
| `audit → deny / remediate` 승격 승인 (quorum) | | | ✓ | ✓ | |
| Exemption 승인 (time-boxed) | | | ✓ | ✓ | |
| 재정의 승인 (수명이 긴 가능) | | | ✓ | ✓ | |
| 런타임 HIL 요청 승인 | | | ✓ | ✓ | |
| 런타임 HIL 요청 승인 (비상) | | | | | |
| 글로벌 비상 정지 트리거 | | | | ✓ | ✓ |
| 비상 스코프 접근 부여 | | | | | ✓ |
| 제한된 런타임 설정 관리 | | | | ✓ | |
| 환경 T1/T2 바인딩 초안 저장 또는 평가 | | | | ✓ | |
| 보호된 모델 바인딩 계획 요청 | | | | ✓ | |
| `fdai-*` 그룹 멤버십 관리 | | | | ✓ | |
| 인프라 IaC 적용 (deployer) | | | | ✓ | |
| 실행기 Managed Identity 보유 | (절대) - MI는 비-사람 |||||

대화형 `chat.stream` 턴은 읽기 담당 작업이며 범위가 제한된 백그라운드 읽기 조사와 다릅니다.
질문과 답변을 재생할 수 있도록 영속적으로 기록할 수 있지만 호출자의 기존 RBAC 하한에 맞는
도구만 호출할 수 있습니다. 변경 제안을 제출하거나 백그라운드 조사를 시작하거나 승인하거나
실행할 수 없으며 principal 역할을 높이지 않습니다. 그 밖의 모든 제안 및 POST 스트림 작업은
문서화된 역할 하한을 유지합니다.

운영 API는 새 인증, 서명된 요청 증적, Event Bus 게시가 연결된 경우에만
`POST /system/kill-switch`를 노출합니다. Owner 또는 외부에서 활성화된 BreakGlass 역할은 기능
검사를 통과하지만, 현재 운영 인증 조립에는 BreakGlass 활성화 경로가 없습니다. 따라서 일반
토큰 해석으로 비상 요청을 보낼 수 있는 역할은 Owner입니다. Reader, Contributor, Approver는
호출할 수 없습니다. 요청에는 `Idempotency-Key`, `engaged`, `reason`을 지정합니다. API는 형식이
지정된 요청을 게시한 뒤 HTTP `202`를 반환합니다. 이어서 Var가 서명된 요청을 검증하고 개정
번호가 있는 Core 상태와 감사 항목을 원자적으로 기록합니다. 이 엔드포인트는 콘솔 버튼이
아니며 실행기 신원을 사용하지 않습니다. `202` 응답만으로는 상태 변경을 확인할 수 없습니다.

결정론적 검증기 비율은 기존 Reader 역할의 `GET /operations/runtime-state` 변환을 공유합니다.
범위가 제한된 집계, 수집원 신원, 관측 시각만 제공하며 후보나 principal 내용을 노출하지
않습니다. 상태 수집으로 역할을 높이거나 승인 및 실행 권한을 부여할 수 없습니다.

`manage-model-bindings` 기능도 Owner 전용입니다. 리비전이 있는 정책 초안과 권한 없는 평가 또는
문서 OCR 공급자 정책을 포함한 보호된 계획 요청을 허용합니다. Terraform 적용, 공급자 변경,
모델 호출, 승인 또는 실행기 권한을 부여하지 않습니다. Reader, Contributor, Approver 및
BreakGlass 역할은 OCR 정책을 저장하거나 계획을 요청할 수 없습니다. BreakGlass는 Owner 상위
집합이 아니며 이 기능을 상속하지 않습니다.

코드 보안 검토와 조치 팩 화면(`GET /code-security/reviews`, `GET /code-security/packs`,
`/repositories`, `/scan-requests`)은 모든 읽기 역할에 읽기 전용입니다. 등록된 저장소의 스캔 요청
(`POST /code-security/scan-requests`)에는 Contributor 또는 Owner 역할이 필요하며, 스캔 작업자가 그
역할을 다시 확인하고 승인이나 실행 권한은 부여하지 않습니다. 저장소 등록, 사용, 사용 안 함(`POST /code-security/repositories` 또는 `repo-register` CLI)에는 Owner
역할이 필요하며, 작업자가 그 역할을 다시 확인합니다. 오탐 판정은 단일 운영자 프로필을 명시적으로 선택하지 않는 한 주장자와 다른
판정자가 필요하며, 승인 참조와 함께 기록됩니다.

## 4. Entra ID 아티팩트

### 4.1 목표 App Registration

세 registration, 각각 자체 오디언스와 권한 표면. 분할이 SPA-발행 토큰이 백엔드 관리 스코프를
운반하는 것을 방지.

> 보호된 테넌트 부트스트랩은 세 개의 일반 등록, 서비스 principal, 5개 역할 그룹 및 API 역할 할당을 만들며 테넌트 값, Conditional Access, Access Reviews, 공급자 동의, Teams 설치 및 실제 토큰 근거는 비공개 공급자 호스팅 배포 입력과 단계로 남습니다.

| App Registration | 타입 | 오디언스 | 노트 |
|------------------|------|---------|------|
| `fdai-console-spa` | SPA (PKCE, 시크릿 없음) | `fdai-api` 스코프 요청 | 콘솔 사인인만 |
| `fdai-api` | Web API | `api://<guid>` | 콘솔 + ChatOps 백엔드가 호출; **App Roles** (§4.4) 선언, 모든 요청의 `roles` 점유 검증 |
| `fdai-approval-bot` | Bot (Azure Bot 채널 registration) | `fdai-api` on-behalf-of Teams SSO | Adaptive 카드 HIL 승인 |

Redirect URI, tenantId, clientId는 **fork-provided** 이며 구성으로 주입.

### 4.2 보안 그룹 (slots)

상류가 slot 정의; 포크가 Entra `objectId` 값 공급. 시작 구성 검증이 필수 slot 누락 시
fail fast (deny-by-default).

```yaml
# shared/config schema (upstream slot definition)
rbac:
 entra:
 tenant_id: <fork-provided>
 groups:
  readers:  <objectId> # required
  contributors: <objectId> # required
  approvers:  <objectId> # required
  owners:  <objectId> # required
  break_glass: <objectId> # required (may be an empty group but must exist)
```

그룹 명명(`fdai-readers` 등)은 권장 관례이며 런타임은 objectId만 사용하므로 레거시 `aw-*` 그룹을 쓰는 기존 테넌트도 그대로 호환됩니다.

### 4.3 Conditional 접근

CA는 Entra ID P1에서 가능(P2 불필요). 그룹별 권장 정책:

| 대상 그룹 | 요건 |
|-----------|------|
| `fdai-approvers`, `fdai-owners` | **Phishing-resistant MFA** (FIDO2 / Windows Hello for Business / cert-based); 텍스트/phone OTP는 **거부** |
| `fdai-owners` | 추가로 **compliant device** 또는 hybrid Entra-joined 요구 |
| `fdai-break-glass` | Named-location 제한, 전용 하드웨어 토큰, 지속 사인인 알림 |
| 모든 `fdai-*` 그룹 | 레거시 인증 프로토콜 블록 |

### 4.4 App Roles (토큰 표면)

API는 **App Roles를 정본 토큰 표면으로 우선 사용**합니다. App Roles는 `fdai-api` 앱
registration에 선언되고 Enterprise Applications 뷰에서 `fdai-*` 그룹에 할당되며 접근 토큰의
`roles` 점유로 전달됩니다. 이행 compatibility를 위해 `roles`가 비어 있고 inline `groups`
점유가 사용 가능한 경우 `RoleResolver`는 구성된 objectId 대응을 대체 경로로 사용합니다.
Group-overage 토큰에는 이 대체 경로가 불가능하므로 FDAI App 역할이 반드시 필요합니다.

| App 역할 값 | 할당 대상 (Entra 보안 그룹) |
|-------------|--------------------------|
| `Reader` | `fdai-readers` |
| `Contributor` | `fdai-contributors` |
| `Approver` | `fdai-approvers` |
| `Owner` | `fdai-owners` |
| `BreakGlass` | `fdai-break-glass` |

App Roles를 정본 표면으로 쓰는 이유:

- **테넌트 간 이식 가능.** App 역할 값은 코드에 정의된 상수; 그룹 `objectId` 는 테넌트마다
  다름. 포크는 코드가 아니라 그룹 할당을 변경.
- **Groups-overage 실패 없음.** 200개가 넘는 그룹에 속한 사용자의 토큰은 기본으로
  `groups` 점유를 생략하지만 `roles` 점유는 영향을 받지 않습니다. Overage 토큰에 FDAI
  App 역할이 없으면 API는 principal을 조용히 미할당 처리하지 않고 구성 오류로 실패 시 차단합니다.
- **앱-스코프 최소권한.** App Roles는 `fdai-api` 에만 적용; 손상된 토큰의 영향
  radius를 넓히기 위해 다른 곳에서 재사용될 수 없음.

그룹 멤버십은 **관리 표면** 유지(Owners가 Entra Portal로 멤버 추가/제거); App Roles는 API가
보는 **토큰 표면**.

`policy-administration` 추가 기능이 사용하는 `policy-admin` App Role은 이 계층 밖에 있습니다.
일반 역할, 읽기 게이트, 승인자 또는 실행자로 매핑되지 않습니다. 정책 개정 요청 경로만 최신 인증과
함께 이 역할을 확인합니다. 이 경로는 형식화된 요청만 게시하며, 추가 기능을 선택하기 전까지는
비활성 상태입니다. 부트스트랩은 아직 이 App Role이나 `auth_time` 선택적 클레임을 정의하지
않습니다. 자세한 내용은 [운영자 거버넌스 프로필](../decisioning/operator-governance-profiles-ko.md)을
참고하세요.

## 5. 거버넌스 액션 강제 (CI + CODEOWNERS)

Coarse 롤은 PR과 API 레이어에서 **quorum + justification + 저자≠승인자** 검사로 안전하게
만들어짐. 런타임 승인이나 반려는 선택 사유만 받습니다. 검사는 자유 텍스트가 아니라 검증된 신원과
정확히 결속된 요청에 있기 때문입니다.

> **구현 상태**: 런타임 기능 검사, `RoleEnforcer.no_self_approval`, risk-gate quorum을
> 구현했습니다. CI는 이제 exact-head GitHub PR, commit, review, Check Run 사실을 구성된 trusted
> verifier App이 발급한 Entra principal bundle과 결합합니다. Trusted attestation이 없으면 실패
> 시 닫힙니다. 정족수 2와 제안자, 공동 작성자 및 커미터 분리는 강제 적용 승격, 예외,
> 재정의 및 A1 라우팅에 적용됩니다. 해당 App 배포, 초안 생성 시 사람 OID trailer 기록 및
> 완전한 `@fdai-approvers` CODEOWNERS 구성은 남아 있습니다.

### 5.1 목표 CODEOWNERS (단일 승인자 그룹, 경로-기반 리뷰어 카운트)

```
# CODEOWNERS
rule-catalog/rules/**    @fdai-approvers
rule-catalog/assignments/**  @fdai-approvers
rule-catalog/exemptions/**   @fdai-approvers
rule-catalog/overrides/**   @fdai-approvers
```

모든 거버넌스 PR은 최소 하나의 `@fdai-approvers` 리뷰어 필요. CI가 **diff 컨텐트** 에 기반해
그 요건을 올림:

| Diff 패턴 (CI 감지) | 필요 승인 (`@fdai-approvers`) |
|--------------------|---------------------------|
| 규칙 텍스트 또는 룰셋 변경 | **1** |
| 할당 파라미터 변경 (효과 승격 없음) | **1** |
| 할당 `effect` 승격 `audit → deny / remediate` | **2 (quorum)** |
| Exemption 생성 / 갱신 | **2 (quorum)** |
| 재정의 생성 / 수정 | **2 (quorum)** |
| A1 기본 / 대체 경로 변경 | **2 (quorum)** |

Quorum-2는 "elevated 승인자" 그룹 도입 없이 구체화된 shadow→enforce 승격 게이트
([architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)).

### 5.2 목표 CI 검사 (상류 제공, 포크 설정)

- **저자-아님-승인자**: PR 저자의 Entra OID trailer(§6)와 모든 리뷰어의 Entra OID 파싱;
  어떤 리뷰어의 OID가 저자 OID와 같으면 실패.
- **저자-롤-검사**: PR 저자의 토큰(초안 PR 생성 시 캡처)은 `Contributor` 또는 상위 롤
  (`Approver`, `Owner`)을 포함하는 `roles` 점유를 운반해야 함. 롤은 draft-생성 시점에 PR
  trailer에 스탬프되어 CI가 리뷰 시점에 Entra를 재쿼리하지 않음.
- **Justification-존재**: 고위험 diff(위 quorum-2 행)의 경우 PR description은 `N` 문자 이상의
  `Justification:` 블록을 포함해야 함(`N` 은 설정됨).
- **서명 커밋 / 서명 trailer**: 리뷰어 승인은 특정 PR head 커밋에 바인딩; 승인 후 force-push는
  무효화하고 리뷰 재요청.

### 5.3 앱 레벨 정당화 (런타임 사람 승인)

콜백은 `justification`을 필수로 하며 누락되거나 공백이면 `400`으로 차단합니다. 역할은 콜백
JSON이 아니라 검증된 API 토큰에서 파생합니다. Teams는 API 대상이 검증되고 구성된 승인 봇을
허가된 클라이언트로 갖는 토큰을 요구합니다. Slack은 브라우저 Entra 재인증과 비어 있지 않은
공급자 사용자-Entra OID 매핑을 요구합니다.
5개 Entra 그룹 id는 역할 배정에만 사용됩니다. Teams 콜백 대상은 별도로 구성된 그룹 연결
승인 대상의 `teams:<team-id>:<channel-id>`입니다. Teams 구성은 전부 구성하거나 전부 비워야
하며, Slack은 `slack:<workspace-id>`로 독립적으로 운영할 수 있습니다.

```jsonc
POST /hil/{approval_id}/decision
{"decision":"approve","justification":"verified rollback plan","channel":"teams","provider_actor_id":"<provider-user-id>","audience":"teams:<configured-team-id>:<configured-channel-id>","correlation_id":"<original-correlation-id>","idempotency_key":"<original-idempotency-key>","action_hash":"<original-action-hash>"}
```

## 6. 목표 아이덴티티 흐름: 콘솔 → 초안 PR → 감사

목표 흐름은 저장소 쓰기를 **GitHub App** 에 위임하여 콘솔의 비특권 경계를 보존하고 사용자의
Entra OID를 no-self-approval과 감사 상관관계 검사까지 전달합니다. 현재 `GitOpsPrAdapter`는 실행기가
생성한 교정 초안 PR을 게시하지만, 콘솔 draft-governance 엔드포인트, Entra OID trailer,
사람 OID와 GitHub 로그인 매핑 저장소는 구현되어 있지 않습니다.

![6. 목표 아이덴티티 흐름: 콘솔 → 초안 PR → 감사. 주요 단계는 Sign in (MSAL, PKCE), Draft change (JSON) + access_token, Validate token, extract roles claim, schema-check, CI-dryrun, createPR(branch, patch, meta{entra_oid, upn, role, ts, sig}), Signed commit (author=github-app, / trailer: Entra-Author-OID: ), append(actor=entra_oid, action=draft-pr-create, / pr_url, correlation_id)입니다.](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-01.ko.svg)

- SPA는 절대 GitHub PAT를 보유하지 않음. 카탈로그로의 쓰기 접근은 GitHub App에만 속함.
- 커밋의 git 작성자는 GitHub App; 사람 사용자의 Entra OID는 커밋 trailer
  (`Entra-Author-OID: <guid>`) 와 PR 본문에 동승. CI가 그 trailer를 파싱.
- 사용자의 Entra OID ↔ GitHub 로그인 매핑은 `shared/providers/` 인터페이스 뒤에 포크가 저장.
  매핑 부재 → API가 초안을 `403` 으로 거부.

## 7. ChatOps 사람 승인 흐름

> **현재 Rust 런타임(2026-12-27):** 사람은 FDAI Console에서만 승인합니다. Slack과 Teams는 결정을 기록하지
> 않습니다. Slack의 승인 버튼을 서명된 클릭으로 누르면 "콘솔에서 결정하세요"라는 답을 받고, 아래의 Teams와
> Slack 콜백 경로는 구현되어 있지 않습니다. 이 절의 나머지는 목표 설계입니다.

이것은 HIL 승인 홉의 아이덴티티 뷰. 그 뒤의 **채널 추상화** - 카테고리, 신뢰 티어, 벤더별
규칙, 대체 경로 정책 - 는 [channels-and-notifications-ko.md](channels-and-notifications-ko.md)
에 있음.

> **현재 경계**: Teams 대화 유입은 Bot Framework JWT와 동일 테넌트 주체 연결을
> 검증합니다. 그 다음 HMAC으로 묶인 콜백은 형식화된 결정을 기록하기 전에 API 대상 Teams
> SSO OBO 토큰, 구성된 봇 클라이언트, 매핑된 Entra 행위자, 구성된 팀-채널 대상 및 현재 App Roles를
> 검증합니다. Slack 단추는 승인 ID만 전하고 서명된 클릭은 일회용 브라우저
> 인계로 이어집니다. 현재 매핑과 클릭 이후의 서명된 Entra API 토큰 `auth_time`이
> 없으면 결정하지 않으며 기존 토큰의 조용한 갱신을 재인증으로 보지 않습니다.

![7. ChatOps 사람 승인 흐름. 주요 단계는 HIL request (action_hash, idempotency_key, ttl), Adaptive Card (Teams SSO), approve / reject + justification, POST /approvals (SSO on-behalf-of), Verify approver OID ∈ aw-approvers, / action_hash matches pending, / approver OID ≠ action originator OID, decision + audit entry (correlation_id), (approved) execute입니다.](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-02.ko.svg)

- 현재 콜백은 시각, URL `approval_id`, 본문을 HMAC에 바인딩합니다. 레지스트리 또는 parked
  조정기는 이 식별자를 pending 항목과 대조하고 원래 `correlation_id`, `idempotency_key` 및
  액션 해시를 검사한 뒤 안전하게 재시도할 수 있는 최종 결정을 강제합니다. 서명된 시각은
  안정적인 `decided_at`이며 정확한 재시도는 첫 준비/완료 감사 시각을 보존합니다. Operator는
  게시 전에 결정 보낼 편지함을 영속화하고 브로커가 수락한 뒤에만 전달 완료로 표시합니다.
  게시 실패는 재시도 가능한 `503`을 반환합니다.
- 자기 승인 차단은 서버가 인증한 Entra OID와 pending 항목의 제출자 OID를 비교하며, 사람 승인 기능 검사에서는 BreakGlass를 제외합니다. full-authority 개발 프로필만 동일한 사람을 요청자와 승인자로 허용합니다. 보류된 범주 전용 거부는 해당 Owner 본인의 승인 외에는 어떤 승인도 받지 않지만, 해당 Owner를 포함한 모든 권한 있는 승인자는 이를 반려할 수 있습니다. 허용, 감사 및 대체 규칙은 [위험 분류](../decisioning/risk-classification-ko.md#전권-개발-프로필)가 소유합니다.

## 8. 감사 상관관계

목표 거버넌스 흐름은 네 시스템에 같은 `correlation_id`를 남겨 단일 결정을 종단으로
재구성합니다. Operator 콜백은 이제 수락, 거절, 만료 및 잘못된 시도에 대해 원래 상관관계,
해시된 행위자 참조, 권한 근거 및 결과가 포함된 정제된 준비 및 완료 레코드를 기록합니다.
Entra 사인인, GitHub PR 및 Core 감사를 아우르는 보존된 운영 근거는 배포 작업으로 남습니다.

| 소스 | 기록 내용 |
|------|----------|
| Entra 사인인 로그 | 누가 사인인, MFA 방법, 디바이스, 위치 |
| `fdai-api` 액션 로그 | 어떤 API 호출, `justification`, `entra_oid`, `correlation_id` |
| GitHub PR 이벤트 | PR 저자 trailer, 리뷰어 승인, CI 검사 결과 |
| `core/audit` | 최종 결정, 티어, 실행기 / 승인자 아이덴티티, 멱등성 키 |

상관 ID는 흐름의 첫 사용자-개시 액션에서 `fdai-api` 가 생성하고 GitHub(PR 본문),
Adaptive 카드, 코어 감사 쓰기 담당으로 전파.

## 9. 포크 vs 상류 분리

아래 표는 목표 소유권 분리입니다. 현재 상류에는 역할과 기능, Entra 검증기와 해석기,
RBAC 그룹 슬롯, IAM 요청 및 디렉터리 계약, 콜백 권한 경로, 거버넌스 PR CI와 교정 PR
어댑터가 있습니다. App registration 매니페스트 템플릿과 사람 OID-GitHub 로그인 대응
프로바이더는 아직 없습니다.

| 항목 | 상류 (이 리포) | 포크 |
|------|--------------|------|
| App registration 매니페스트 템플릿 (스코프, redirect URI 스키마) | ✓ | tenantId, clientId 값 |
| 구성 스키마의 Entra 보안 그룹 **slot** | ✓ | 각 slot의 objectId 값 |
| Conditional 접근 정책 **요건** (문서화로) | ✓ | tenant-측 정책 생성 |
| CODEOWNERS 템플릿 | ✓ | GitHub 팀 이름 매핑 |
| `entra-oid ↔ github-login` 매핑 **인터페이스** (`shared/providers/`) | ✓ | 실제 매핑 데이터 |
| Justification 필드 + CI diff-risk 분류기 | ✓ | `N` (최소 길이) 튠, 경로 패턴 |
| Break-glass 알림 채널 | ✓ (인터페이스) | 실제 채널 바인딩 |

## 10. 사인인 흐름 참조

§6와 §7의 흐름 뒤 구체 프로토콜 세부사항. 모든 타이밍 값은 권장; 포크는 Conditional 접근으로
튠.

### 10.1 콘솔 (SPA) - OIDC + PKCE 있는 권한 확인 코드

- **라이브러리**: MSAL.js v4 (`@azure/msal-browser`). 암묵적 흐름 없음.
- **테넌트**: 포크당 single-tenant (`accountsInHomeTenantOnly`); 게스트 접근은 Entra B2B
  초대 통해(§10.5).
- **Redirect**: 콘솔은 anonymous 표면 없음. 로드 시 MSAL에 유효 세션이 없으면 즉시
  `/authorize` 로 리다이렉트.
- **토큰 저장**: 배포 origin은 access, id, refresh artifact를 `sessionStorage`에
  유지합니다. 표준 loopback origin은 탭 또는 VS Code webview를 재생성해도 account cache를
  복구할 수 있도록 MSAL v4의 암호화된 `localStorage`를 사용합니다. 암호화 키는 세션에
  묶이며, Entra의 Keep Me Signed In이 적용되지 않으면 browser를 닫은 뒤 다시 사인인해야 할
  수 있습니다. 다른 origin은 영속 정책을 선택할 수 없습니다. Redirect가 완료되며 선택된
  계정을 MSAL active account로 설정하고 안정적인 account id로 다시 로드한 뒤에도 유지합니다.
  캐시된 계정이 여러 개이고 active 선택이 없으면 캐시 순서를 사용하지 않고 계정 선택기를
  표시합니다.
- **세션 갱신**: 하나의 App 수명 주기 owner가 시작 시, 30분마다, focus, visibility 또는
  network 복구 뒤의 token 획득을 하나로 병합합니다. token API는 계속
  `acquireTokenSilent`를 사용합니다. Entra가 interaction 필요를 보고하면 Console은 현재
  account hint를 사용해 redirect 하나를 시작합니다. token persistence는 Conditional Access,
  MFA, revoke 또는 non-sliding SPA refresh-token lifetime을 우회하지 않습니다.
- **자동 토큰 시간 제한**: 콘솔은 기본적으로 `acquireTokenSilent`를 최대 10초 동안
  기다립니다. 토큰 획득이 멈추면 현재 패널을 계속 로드 상태로 두지 않고 재시도 작업이 있는
  인증 오류를 표시합니다. 포크의 아이덴티티 정책에 다른 제한 시간이 필요한 경우
  `VITE_AUTH_TOKEN_TIMEOUT_MS`를 양의 정수로 설정할 수 있습니다.
- **만료된 API 세션**: 구성된 읽기 또는 인제스트 API가 `401`을 반환하면 현재 데이터 표면을
  닫고 전체 화면 로그인 복구 화면으로 전환합니다. 일반 읽기, 인증된 브리지 소유 대화 상태, 대화, 작업 흐름, 명령,
  SSE 스트림에 동일하게 적용하며 `GET /live/stream`, `GET /agents/stream` 및 영속 `GET /agents/activity`도 같은 Reader bearer 게이트를 사용하고 공유 Kafka 중계는 별도의 서버 측 워크로드 자격 증명을 소유합니다. 영속 현재 상태 활동은 재생 identity용 hash correlation만 유지하고 operator 질문이나 리소스 identity는 저장하지 않습니다.
  신원 프로바이더 요청과 `403` 접근 결정은 이 전환을 시작하지 않습니다. 하나의 shared fetch 관찰기가 overlapping 소유자, 멱등적 정리 및 다른
  소유자가 global fetch 함수를 교체한 뒤의 재설치를 지원하며, 정리는 해당 replacement를
  덮어쓰지 않습니다.
- **사인아웃**: `/logout?post_logout_redirect_uri=...` 이 콘솔 세션과 테넌트의 Entra 세션
  모두 클리어.

> **로컬 개발**: 로컬 로그인 선택기에서 dev bypass를 제공할 때 콘솔은 먼저 토큰 없이
> 코어 읽기 엔드포인트를 호출합니다. 이 탐색이 성공한 경우에만 현재 세션의 bypass를
> 저장합니다. `401` 또는 `403`이면 선택기를 유지하고 운영자에게 Entra 로그인을 안내하므로,
> 인증을 강제하는 로컬 API에 깨진 anonymous 세션으로 진입하지 않습니다.

![10.1 콘솔 (SPA) - OIDC + PKCE 있는 권한 확인 코드. 주요 단계는 navigate https://console./, /authorize (client_id=spa, scope=api:///access + openid, / response_type=code, PKCE), sign-in prompt, credentials, Conditional Access evaluate / (approvers/owners → phishing-resistant MFA), MFA challenge (if triggered), FIDO2 / WHfB response, /callback?code=..., /token (code + PKCE verifier), id_token + access_token(aud=fdai-api client ID) + refresh_token, GET /me + Authorization: Bearer, verify signature (JWKS), aud, iss, exp; / extract oid, upn, roles입니다.](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-03.ko.svg)

### 10.2 API 토큰 검증

API는 다음처럼 모든 요청 검증(거부 by 기본값):

1. **서명** via Entra JWKS (`https://login.microsoftonline.com/<tenant>/discovery/v2.0/keys`).
2. **오디언스** 가 `fdai-api` 애플리케이션(클라이언트) ID와 같음. FDAI는 `fdai-api`를
   `requestedAccessTokenVersion: 2`로 등록하며, Entra v2 액세스 토큰의 `aud`에는 요청 범위에 쓰는
   `api://<fdai-api-guid>` App ID URI가 아니라 클라이언트 ID가 들어갑니다.
3. **발급자** 가 포크의 테넌트 발급자 URL과 같음.
4. **만료 안 됨** (`exp`) 과 **not-before 유효** (`nbf`).
5. **역할 해석** - `roles` App 역할을 먼저 사용합니다. 이 점유가 비어 있고 inline `groups`
  점유를 사용할 수 있으면 구성된 objectId 대응으로 대체 경로합니다. Group-overage 토큰에
  App 역할이 없으면 실패 시 차단합니다. 어떤 known 역할도 해석되지 않으면 protected 엔드포인트는
  `403`을 반환합니다. `fdai-readers`로 자동 프로비저닝하지 않습니다.
6. **안정 아이덴티티** 는 `oid` (Entra 사용자 objectId). `upn`/이메일은 정보성; 감사와
  자기승인 없음은 `oid` 사용.

1-4단계는 제네릭
[`EntraJwtVerifier`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/auth.rs) (PyJWT +
`PyJWKClient`)가 upstream에서 구현; 5-6단계는
[`RoleResolver`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/rbac/resolver.rs)가 구현. 이 검증기는
customer-agnostic - 포크는 값만 env로 공급:

| Env var | 필수 | 기본값 | 용도 |
|---------|:----:|--------|------|
| `FDAI_ENTRA_TENANT_ID` | yes | - | 포크의 단일 테넌트; 발급자 + JWKS URI 파생. |
| `FDAI_API_AUDIENCE` | yes | - | `fdai-api` 애플리케이션(클라이언트) ID. 토큰 `aud`가 이것과 같아야 하며, App ID URI나 범위 문자열이 아닙니다. |
| `FDAI_ENTRA_ISSUER` | no | `https://login.microsoftonline.com/<tenant>/v2.0` | v1-토큰 앱용 오버라이드 (`https://sts.windows.net/<tenant>/`). |
| `FDAI_ENTRA_JWKS_URI` | no | 테넌트의 `.../discovery/v2.0/keys` | 소버린 / 에어갭 클라우드용 오버라이드. |

JWKS는 지연 fetch 후 프로세스 내 캐시; 요청별 검증은 로컬 RSA 크립토라, 동기
`ClaimsVerifier` 계약이 이벤트 루프를 막지 않고 유지됨.

### 10.3 첫 사인인 (미할당 사용자)

유효한 Entra 자격증명 있지만 `fdai-*` 그룹 멤버십 없는 사용자는 콘솔에 도달할 수 있지만 어떤
기능도 얻어선 안 됨:

- Entra 인증 성공, `roles` 점유 비어 있음.
- API는 한 화면 메시지와 함께 `403` 반환: 그룹에 추가되려면 Owner에 연락.
- 역할이 필요한 엔드포인트는 `403`을 반환하고, role-optional `GET /iam/self`는 접근 필수
  화면에 필요한 self-service 변환 결과를 제공합니다. 전용 `sign-in-denied` 감사 이벤트는
  아직 구현되어 있지 않습니다.
- Settings > ID 및 액세스의 최초 변환 결과 조회에 실패하면 검증된 토큰과 현재 경로를
  유지합니다. 재시도는 권한이 확인된 읽기만 반복하며 어떤 기능도 부여하지 않습니다.

### 10.4 ChatOps (Teams) 사인인

Teams SSO OBO 승인에 대한 목표 계약은 다음과 같습니다:

- Adaptive 카드 "Approve"/"거부" 클릭은 Teams SSO 토큰과 함께 봇에 도달.
- 봇은 Teams 토큰을 `fdai-api` 오디언스 토큰으로 교환하는 **On-Behalf-Of (OBO)**
  플로우 실행.
- API 검증(§10.2)은 동일; `roles` 점유는 `Approver` 또는 `Owner` 를 포함해야 함. 할당 없는
  첫 Teams 사용자는 같은 `403` 메시지.

### 10.5 게스트 (Entra B2B) 사용자

외부 협업자는 **Entra B2B 초대** 로 온보딩, 포크 테넌트에 게스트 `oid` 생성. 권장 포크 정책:

- 게스트는 `fdai-readers` 에 추가될 수 있고 - justification과 함께 - `fdai-contributors`.
- 게스트를 `fdai-approvers`, `fdai-owners`, `fdai-break-glass`에 추가하지 않는 것이 좋습니다. 저장소는
  현재 이 사람 역할 정책을 검사하는 초기화 구성원 검사를 제공하지 않으므로 포크의 Entra
  관리 프로세스에서 강제해야 합니다.
- Conditional 접근 정책은 게스트와 멤버에 균일 적용.

### 10.6 프로그래매틱 접근 (로컬 dev, CI)

사람 사용자는 절대 PAT나 장기 시크릿을 보유하지 않음:

- **Azure-backed 로컬 콘솔**: `FDAI_OPERATOR_API_LOCAL_ENTRA=1`이 정본 interactive 개발
  모드입니다. 브라우저는 Entra로 로그인하고 API는 운영과 동일하게 JWT 서명, 발급자,
  대상, lifetime, App 역할을 검증합니다. 서버의 Azure CLI 세션은 Microsoft Graph, Azure
  Resource Graph 및 로컬 Azure OpenAI 서술 같은 Azure 어댑터에만 단기 토큰을 제공하며 브라우저
  principal을 대체하지 않습니다. Event Hubs 토큰 refresh는 변경 가능한 Azure CLI 기본값 계정이 아니라
  준비된 런타임 테넌트와 구독에 고정됩니다. App 역할이 없는 principal에는 접근 요청 페이지가 표시되고,
  bearer 토큰이 없으면 실패 시 차단합니다. Full-stack 준비 단계는 두 개의 고정 loopback 출처를
  구성된 SPA 등록에 안전하게 재시도할 수 있는 방식으로 동기화합니다. 테넌트가 다르거나 Graph
  권한이 부족하면 sign-in 후 redirect가 깨진 상태로 남지 않도록 시작을 중단합니다.
- **CLI principal 대안**: `console: start full stack (Azure CLI debug, Contributor)` 작업을 사용하거나 `start-console-web.sh`에 `--auth-mode azure-cli`를 전달합니다. 실행기는 현재 CLI
  사용자를 고정된 `Contributor` 상한으로 변환하고 브라우저 및 API 경계에 확인 값 쌍을 설정합니다.
  이 구현 플래그를 `console/.env.local`에 영속하지 마세요. 이 진단 모드는 `Approver` 또는
  `Owner`가 필요한 승인 상세를 열 수 없습니다. 명시적으로 요청한 읽기 전용 대화 assurance series는 추가 로그인 prompt 없이 이 활성 로그인을 재사용하며 다른 account를 선택하거나 Contributor 상한을 높일 수 없습니다.
- **Synthetic 고정본**: 익명 권한 부여, static 사용자, 시드 감사 기록 및 시나리오 재생은
  pytest의 `app(test_fixtures=True)`에서만 사용할 수 있습니다. Interactive 개발 데이터 원본이
  아닙니다.
- **직접 API 클라이언트**: 개발 테넌트의 전용 `fdai-api-dev` 오디언스로 범위가 지정된
  토큰을 요청합니다. 10.2절의 표준 서명, 오디언스, 발급자, 만료, App 역할 검사가 그대로
  적용됩니다.
- **CI**: 워크로드 신원 federation (OIDC), [deployment-ko.md](../deployment/deployment-ko.md) 에서
  이미 필수. GitHub Actions와 Azure DevOps 모두 지원.
- **PAT는 금지**. CI의 시크릿 검사가 우발적 커밋 블록
  ([coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md)).

### 10.7 Break-Glass 사인인

- Break-glass는 **전용 계정** (사람의 개인 계정 아님), 물리적 보관하의 하드웨어 FIDO2 키로
  저장.
- 모든 사인인에 대한 break-glass 알림과 상승된 감사 기록은 배포 운영 계약입니다. 운영 API는
  활성화 요청을 기록하는 `POST /system/break-glass/activation`을 제공하며, persistent activation
  저장소와 알림 조립은 배포 작업으로 남고 저장소가 구성되지 않으면 엔드포인트는 차단됩니다.
- `BreakGlass` 권한은 `RoleResolver.activate_break_glass`로 별도 활성화되어야 합니다.
  활성화된 `BreakGlass`만으로 비상 정지와 비상 접근 권한 부여 기능을 가질 수 있으며
  `Owner`와 `BreakGlass`를 동시에 요구하지 않습니다.
- Break-glass 자격증명 로테이션과 드릴 주기는
  [security-and-identity-ko.md](../architecture/security-and-identity-ko.md) 에 선언.

## 11. 콘솔 설정 및 액세스 요청

Settings 활동 bar 그룹은 콘솔의 클라우드 권한을 넓히지 않고 일곱 개의 안정적인 경로를
제공합니다.

| 경로 | 목적 |
|------|------|
| `/settings/general` | 브라우저 로컬 표시, 언어, 모션 및 답변 검증 환경 설정입니다. |
| `/settings/models` | 해결된 T1/T2 모델, 라이프사이클 및 지연 시간 근거, 로그인 사용자의 T1 서술기 선호, 런타임 상태를 변경하지 않는 distinct-publisher T2 카탈로그 초안 빌더입니다. Interactive 로컬은 테넌트 식별자, 엔드포인트 또는 자격 증명을 복사하지 않고 준비된 resolved-model 산출물에서 이 화면을 materialize합니다. |
| `/settings/runtime-policies` | 허용 목록된 런타임 정책의 정제된 환경, 영속 재정의 및 effective 값을 표시합니다. Interactive 로컬은 준비 상태를 추론하지 않고 검증된 준비 환경에서 진단과 구성된 통합 상태를 materialize합니다. 읽기 담당은 조회하고 Owner는 개정 번호 및 감사 검사를 통해 업데이트합니다. |
| `/settings/memory` | 프로바이더가 등록된 경우 영속 운영자 지침을 표시하고, 그렇지 않으면 명시적인 사용 불가 상태를 표시합니다. |
| `/settings/iam` | 로그인 principal, App 역할, 유효 기능, 참조된 사용자 및 공통 데스크톱과 터치 표현을 사용하는 액세스 요청입니다. |
| `/settings/integrations` | ID, 전달 및 운영자 채널 연결의 읽기 전용 상태입니다. |
| `/settings/diagnostics` | Operator API 엔드포인트 및 인증 세션 진단입니다. |

`/settings`는 `/settings/general`의 호환성 별칭으로 유지됩니다. Settings는 하단 탐색
그룹이므로 선택하면 이전 도메인 메뉴를 남기지 않고 다른 운영자 도메인과 같은 Explorer
패턴을 엽니다.

### 11.0 에디션 간 동일 적용

ID 및 액세스는 에디션별 기능이 아니라 공통 기반입니다. 모든 기본 에디션(`lite-observe-alert`,
`standard-sre`, `full-enterprise`)과 모든 역할 템플릿은 `settings-iam`을 포함하며 화면, 경로, 역할
규칙, 직무 분리, 감사가 모두 같습니다. 어떤 에디션도 이를 조회 전용이나 일부 기능으로 줄이지 않습니다.

| 질문 | 규칙 |
|------|------|
| Lite에 필요한 이유 | 로그인 게이트는 모든 에디션에서 역할이 없는 사용자의 Reader 요청을 받습니다. IAM이 없으면 Owner가 제품 안에서 그 요청을 검토할 수 없습니다. |
| Lite에서 계속 제외하는 것 | 통제된 실행, 런타임 HIL 대기열, 런타임 정책 관리와 해당 워크로드입니다. IAM은 FDAI의 역할, 담당자, 요청 기록을 바꿀 뿐 ActionType이나 실행기를 활성화하지 않습니다. |
| 사용자 지정 Stencil | 명시적으로 선택하면 `settings-iam`을 뺄 수 있습니다. 셀프서비스 Reader 요청은 계속 사용할 수 있으며, 액세스 검토는 해당 Console 밖에서 진행합니다. |
| 무료 Lite 안내 | `settings-iam`을 추가해도 Lite 허용 목록 안에 있으므로 Trial이나 워터마크가 생기지 않습니다. |

### 11.1 IAM 변환 결과

IAM 조회는 검증된 신원, 관찰된 역할, 제안을 구분합니다. 테넌트나 구독 관리 권한이 FDAI Owner를 뜻하지 않습니다.

| 경로 | 현재 권한과 근거 |
|------|------------------|
| `GET /iam` | 검증된 주체, 고정 역할 5개, 기능 합집합, Owner 권한, 디렉터리 가용성, 요청/변경 경계를 반환합니다. |
| `GET /iam/access-requests`와 Users 탭 | 요청 신원은 Owner 전용이며 Reader, Contributor, Approver는 `403`을 받습니다. 잠긴 탭도 표시하며 선택 시 즉시 접근 거부 화면을 엽니다. Users는 로그인한 주체와 표시 가능한 요청 대상을 결합합니다. |
| `GET /iam/self` | 역할이 있는 사용자는 요청 저장소와 독립적으로 검증된 App Roles에서 접근을 얻습니다. 미할당 사용자는 자신의 요청만 보며 해당 조회를 사용할 수 없으면 접근을 얻지 못합니다. |
| `GET /iam/directory/users?q=...` | Owner 검색으로 요청을 미리 채울 수 있습니다. API는 구성된 공급자를 기록하고 `get_by_subject_id`로 정확한 대상, 사용자 이름, 활성 상태를 다시 확인합니다. 클라이언트의 공급자 이름으로 백엔드를 선택하지 않습니다. |
| `GET /iam/directory/roster` | 엔터프라이즈 앱의 서비스 principal을 찾고 App Role ID를 매핑하며 하위 그룹 구성원을 확장하고 안정적인 주체 ID로 직접/그룹 역할을 합칩니다. People/Groups 필터는 권한을 부여하지 않으며 일반 역할 요청은 활성 사람만 대상으로 합니다. |
| `GET /iam/assignments` | 관찰된 디렉터리 역할, 검토된 맵, 사례, 인수인계 가용성을 결합합니다. 근거가 없으면 `null` 또는 `not_connected`로 유지하며 어떤 경로도 Graph 쓰기 모듈을 받지 않습니다. |

Console은 Owner 전용 명단과 요청 조회가 끝나기 전에 검증된 `GET /iam` 변환 결과를 표시합니다. 해당 조회에 의존하는 탭은 skeleton을 유지합니다. 인증된 API 클라이언트는 중복 명단 조회를 하나로 합치고 성공한 결과만 메모리에 30초 동안 보관합니다. 공유 HTTP나 브라우저 저장소에는 보관하지 않으며 역할 또는 기능 결정은 캐시하지 않습니다.
`HumanIdentityDirectory`는 공급자, 안정적인 주체 ID, 사용자 이름, 표시 이름, 사용자 유형,
활성 상태를 반환합니다. Entra가 구현된 어댑터이며 Microsoft Graph `/users`와 멤버십
조회에 `User.Read.All`, `GroupMember.Read.All`을 사용합니다. AWS IAM Identity Center와
Google Cloud Identity는 같은 공급자 중립 프로토콜의 향후 어댑터입니다. 로컬 Graph 조회는
서버의 Azure CLI 자격 증명을, 배포는 Operator Managed Identity를 사용합니다. 브라우저에
자격 증명을 주거나 합성 데이터로 대체하지 않고 실제 테넌트 역할과 멤버십을 찾으며 고정본은 pytest 전용입니다.

에이전트 감독의 매핑 검토(`/agent-oversight/mapping-reviews`)가 Owner 전용 작업 영역을 소유하며 ID 및 액세스는 이곳으로 연결합니다. `POST /iam/assignment-cases`는 정확한 사람의 역할/임무/목표/사유 의도와 CAS 제출/검토를 유지합니다.
H10의 별도 담당 체계 전용 경로 6개와 편집기는 이제 현재 사용자/그룹/일정 임무, 정확한 범위, UTC 구간, 고정 대체 담당자, 독립 검토, 병합 관측, 명시적 사례 대체를 지원합니다. 미래에만 유효한 선언은 초안이며 그룹이나 일정에 일괄 IAM 권한을 주지 않습니다.

새 `revocation`은 요청/결과 `1.1.0`에 원래 사례와 대체 사례 리비전을 고정하고 기존 부여 승인이 아닌 새 독립 제거 검토를 요구합니다. 생성/제출은 정확한 사람을 다시 확인하며 제거만 비활성 대상을 허용합니다. Core는 원래 사례를 CAS로 보류하고 `approved -> iam_applying -> iam_revoked -> ownership_pr_open -> revoked`를 따릅니다. 독립 IAM 제거가 검토 전용 이전 임무 PR보다 먼저이며 정확한 서명 병합은 재부여 없이 종료합니다. 브라우저 역할이나 요청 수락은 효과 근거가 아닙니다.

Core는 읽기 전용 플래너를 연결하고 변경 신원을 만들지 않습니다. Thor의 별도 타입 지정 실행 경로만 격리된 전용 Managed Identity와 정확한 일반 역할 그룹 4개를 사용합니다. BreakGlass, 임의 그룹, 동적 그룹, 역할 할당 가능 그룹은 차단합니다.
일치하는 부여 병합은 멱등 적용 의도를 유지하고 이전 IAM 알림은 shadow 전용입니다. 아래의 현재 원래 Action/HIL, 원본, 안전장치, 독립 효과, 새 역방향 승인 규칙이 필요합니다. 새 ActionType은 shadow가 기본이고 로컬 권한 전환은 허용하지 않으며 [#458](https://github.com/dotnetpower/fdai/issues/458)은 열린 상태입니다.

### 11.2 통제된 요청 흐름

기여자 이상 역할은 다음 필드로 `POST /iam/access-requests`를 제출할 수 있습니다.

| 필드 | 규칙 |
|------|------|
| `idempotency_key` | 필수입니다. 동일한 의도로 재사용하면 기존 요청을 반환하고 다른 의도로 재사용하면 `409`를 반환합니다. |
| `identity_provider` | 클라이언트의 정보용 값입니다. API가 구성된 어댑터 이름을 기록합니다. |
| `target_subject_id` | 해당 프로바이더의 안정적인 계정 대상입니다. 마이그레이션 중에는 기존 `target_oid` 입력도 허용됩니다. |
| `target_username` | 검토를 위한 사람이 읽을 수 있는 이름 또는 UPN입니다. 권한 부여는 이 값을 신뢰하지 않습니다. |
| `operation` | `grant`, `revoke` 또는 `set`입니다. `set`은 행별 역할 dropdown 변경을 표현합니다. |
| `role` | `Reader`, `Contributor`, `Approver` 또는 `Owner`입니다. 일반 `BreakGlass` 요청은 차단됩니다. |
| `justification` | 20-2000자입니다. 요청 제안과 이후 Core 감사 전환에 저장됩니다. |

검증된 토큰이 요청자와 기능을 제공합니다. Operator는 재시도가 안전한 영속 `pending`
제안을 저장하며 제출로 승인하거나 멤버십을 바꾸지 않습니다. 별도 검토 제안은 자기 검토를
차단하고 의도를 다시 쓰지 않은 채 반영됩니다. `request_id` 직접 조회로 페이지가 달라져도
이전 사례를 검토할 수 있습니다. Core 게시와 해시 체인 `iam.access-requested` /
`iam.access-reviewed` 감사는 별도 경계입니다. 추가 검토 메모는 선택 사항이지만 요청자,
검토자, 결정, 시각, 대상 및 원래 요청 사유는 계속 기록합니다. 필요한 ChatOps 또는
거버넌스 승인 후 Owner가
테넌트 신원 관리로 허용된 변경을 적용합니다. 이 수동 경로는 브라우저, Operator API,
일반 실행기 신원에 Graph 멤버십 자격 증명을 부여하지 않습니다.

### 11.3 역할이 없는 첫 로그인

FDAI App Role이 없는 사용자는 운영자 화면 대신 접근 필수 화면을 봅니다. 역할이 필요 없는
`GET /iam/self`는 검증된 계정, Reader 전용 본인 요청, 선택적 메시지, 대기 중 요청 ID/상태,
다시 확인, 로그아웃을 제공합니다. `POST /iam/access-requests/self`는 토큰에서 대상을
도출하며 브라우저 변경과 무관하게 해당 주체의 `grant Reader`만 허용합니다.

Owner는 ID 및 액세스에서 요청자, 공급자 주체, 역할, 감사 상관관계를 보고 선택적 검토
메모와 함께 `approve` 또는 `reject`를 기록할 수 있습니다. 자기 승인은 차단되며 컨트롤에서
다른 Owner가 검토해야 한다고 안내합니다. 별도 결정에 `iam.access-reviewed`
감사를 남기고 런타임 작업을 승인하지 않습니다. 그 권한은 ChatOps와 Approvals에 유지합니다.
`approved`여도 새 토큰에 역할을 담으려면 공급자 멤버십이 필요합니다. 승인과 할당 주체는
분리되며 향후 자동화도 이 변환 결과를 소비할 뿐 다시 쓰지 않습니다.

### 11.4 담당자 인수인계 권한과 준비도

현재 소스의 다음 경계는 RBAC, 담당 체계, 근거 검토, 실행을 서로 다른 권한으로 유지합니다.

| 경계 | 규칙 |
|------|------|
| 체크리스트와 이력 | 공통 체크리스트 `1.0.0`에 명시 영역 6개가 있습니다. 각 영역에는 허용된 근거 또는 사유가 있는 개별 면제가 필요합니다. 영역 없는 이전 문서는 완전성을 입증하지 않으며 요건이 부족한 이전 수락/검토 준비 기록은 이력을 다시 쓰지 않고 `blocked`로 표시합니다. |
| 검토 | 독립 Owner와 별도의 현재 백업이 고영향 기본 기준입니다. 최초 및 이전 검토자의 현재 역할, 임무, 문서 접근을 다시 확인합니다. Reader 백업은 현재 관찰한 역할 그룹 소속과 정확한 문서 ACL이 일치해야 합니다. 직접 App Role이나 임무 이름은 그룹 소속을 입증하지 않으며 누락되거나 불완전한 근거는 보류합니다. |
| 현재 원본 | Core와 Operator는 이제 현재 목표, `GoalEvidenceAdmission`, 검토자 적격성, 내용보다 원본을 먼저 확인하는 검색을 실제 소비자에 연결합니다. 정확한 대상, 목표/원본 리비전, 문서 버전/다이제스트, ACL, 컬렉션, 원래 조각 출처를 확인하며 요건이 없거나 오래되면 보류합니다. |
| 영속 예산 | 개인 전체에 활성 세션 하나, 서로 다른 턴 식별자 최대 3개, 연장되지 않는 5분, ISO 주당 실제 세션 최대 2개를 적용합니다. 정확한 재시도도 마감을 유지하면서 담당 체계, 신원, 업무 중 상태, 오래됨/수락됨 목표 보류를 다시 확인합니다. |
| 재사용 | 같은 사람/범위/현재 담당 체계 리비전의 근거는 원본 재확인 후 현재 에이전트 사이에서 재사용할 수 있습니다. 검토는 복사하지 않습니다. |
| SQL 경계 | 서비스 역할로 제한된 원본, 검토자 ACL, 검색 함수가 원시 문서/조각 `SELECT` 권한 없이 현재 업로더, 정확한 버전/다이제스트, 통제된 가용성, 인덱스, 보존 상태를 확인합니다. 로컬 SQL 근거는 배포 디렉터리나 코호트 인증이 아닙니다. |
| 원래 사용자 접근 승인 | Var가 기존 HIL 슬롯을 만들기 전에 전체 원래 Action과 사례/원본, 역할 맵, 승격 자료를 보존합니다. 현재 독립 Owner 정족수와 principal별 ActionType 정책이 필요합니다. 준비 CAS는 승인된 `expected_revision=r`, Action 바이트, 원래 승인 구간을 바꾸지 않고 `r -> r+1`로 전진합니다. |
| 격리 전달 | Thor만 격리된 전용 신원과 정확한 현재 원본/허용 목록을 사용합니다. 게시 전과 연산에 무관한 대상/그룹 멤버십 잠금 안에서 비상 정지/상태, 승인 정책, 승격, 7개 안전장치를 다시 확인합니다. 변경 전에 영속 의도를 하나 기록하고 응답 뒤 확인 기록을 남기며 결과를 모르는 시도는 자동 반복하지 않습니다. |
| 효과와 역방향 작업 | 독립 Heimdall 근거, Forseti 판단, Saga 봉인, 공유 잠금 해제 종결이 Core 효과 기록보다 먼저입니다. Vidar가 제안/마무리하고 Thor가 전달하는 새 독립 승인 역방향 작업에는 원래 직접 수행한 변경, 현재 수요, 같은 대상 세대가 필요합니다. 원래 있던 상태나 응답을 확인하지 못한 변경은 되돌리지 않습니다. 사례는 degraded/대체 가능 상태이며 이전 승인, 임무, 목표, 역할 권한을 복원하지 않습니다. |
| 준비도 근거 | 범위가 제한된 재조정이 표본/전체/잘못된 기록 개수, 부분 상태, 경고, 빈 `source_gaps`, 유지된 외부 차단 요인을 보고합니다. 평균 효과 증적 간격은 효과가 두 개 있는 사례만 사용하며 해당 사례가 없으면 `null`입니다. 소스 검토 완료의 근거는 빈 공백 목록이 아니라 별도의 최종 비판 검토 기록입니다. |
| 준비도 권한 | Owner 전용 `GET /handover/readiness`는 10분 후 만료됩니다. 미래 시각이거나 형식이 잘못된 보고서는 사용할 수 없습니다. 항상 `shadow` 및 `operationally_ready=false`이며 경고 전달, 공급자 점검, 복구 변경, 승격을 수행하지 않습니다. |

[구현 계획](human-agent-assignment-implementation-plan-ko.md#현재-변경의-근거와-남은-범위)과 [최종 기록](../../internals/handover-lifecycle-hardening-20260914.md#final-integrated-critique-after-remaining-source-implementation)은 소스 완료와 서로 다른 최종 통합 검토 12회, 미해결로 확인된 Medium/High 소스 문제가 없음을 문서화합니다. 번역 갱신, 정본 생성, 훅, 게시/CI, 전체 UI/보조 기술 및 실제 운영 근거는 별도의 열린 요건입니다. 로컬 결과는 운영 인증이나 권한 전환을 허용하지 않습니다.

## 12. 열림 Decisions

- [ ] API가 `entra_oid ↔ github_login` 매핑을 감사와 같은 PostgreSQL(단일 저장소)에 저장할지
   별도의 포크 소유 아이덴티티 저장소에 저장할지.
- [ ] Diff-risk 티어별 정확한 `Justification` 최소 길이(현재 config-only).
- [ ] Owner가 Break-Glass 멤버도 될 수 있는지(기본: **아니오**; 포크 부트스트랩에서 CI로 강제).
- [ ] `fdai-owners` 와 `fdai-break-glass` 멤버십 로테이션 주기(수동 접근 리뷰 vs P2 Entra 접근
   Reviews).
- [ ] 콘솔의 "초안 변경" UI가 P1(변경 안전성만)에 실릴지 P3(3개 버티컬 모두)에 실릴지
   - [rule-governance-ko.md](../rules-and-detection/rule-governance-ko.md#열림-decisions) 저작-UI 결정에 의존.
- [ ] 게스트 사용자가 `Contributor` 로 할당될 수 있는지 아니면 `Reader` 전용에만 머물러야
   하는지(§10.5 기본은 justification과 함께 기여자 허용).
- [ ] 콘솔 세션 최대 수명 값(Conditional 접근 설정); 기본 권장: idle 8시간, 절대 24시간.
