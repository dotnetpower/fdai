---
translation_of: browser-evidence.md
translation_source_sha: 82c9e94961d1d17abd48d94224e37330e8ba1ef0
translation_revised: 2026-09-16
---
# 브라우저 근거 수집

브라우저 근거 수집은 승인된 대시보드나 레거시 웹 화면에 적절한 API가 없을 때 근거 공백을
채웁니다. Shadow 모드에서 범위가 제한된 읽기 전용 근거만 수집하며 일반 브라우저 제어, 승인
또는 실행 화면을 만들지 않습니다.

> **현재 구현 경계:** 프로바이더 중립적인 계약, URL 및 DNS 정책, 민감정보 제거, 메모리 내
> 보관, 선택적 Playwright 전달 어댑터, 타입이 지정된 도구 및 작업 흐름 화면, shadow 비교,
> Reader 범위 payload-free Operator 메타데이터 경로와 해당 Console 검사 패널이 있습니다.
> 버전이 지정된 조사 작업 공간은 페이로드 접근 범위를 넓히지 않고 범위가 제한된 필터,
> 변경을 고려한 페이지 이동, 안전한 보류 집계 및 정확한 보관 감사 이동 기능을 추가합니다.
> 격리 브라우저 이미지와 관리되는 실제 운영 대시보드 근거는 아직 남아 있습니다.

## 설계 개요

서버는 정확한 출처 정책을 선택하고 자격 증명이 없는 `BrowserCaptureRequest`만 받습니다.
전달 어댑터는 일시적인 브라우저 맥락 하나를 만들고 선언된 근거를 캡처한 뒤 민감한
내용을 마스킹하여 코어 서비스에 전달합니다. Core 서비스는 정제된 바이트를 해시하고 저장하며
추가 전용 보관 감사 기록을 연결하고 추출한 모든 내용을 신뢰되지 않은 것으로 표시합니다.

![설계 개요. 주요 단계는 Typed capture request, Origin and DNS policy, Ephemeral Playwright context, Visual and text redaction, Deterministic hashes, Content-addressed artifact, Append-only custody audit, Human and API comparison, Read-only inspection입니다.](../../diagrams/generated/fdai-roadmap-interfaces-browser-evidence-01.ko.svg)

## 계약 및 담당

| 책임 | 담당 | 계약 |
|------|------|------|
| Policy, canonicalization, 민감정보 제거, hashing, shadow 비교 | `core/browser_evidence/` | Pure and 프로바이더 중립적인 |
| 공개 수집 파사드 | `shared/providers/browser_evidence.py` | 비동기 `capture(...)`; 브라우저 handle 없음 |
| 브라우저 런타임 | `delivery/browser/` | 선택적 비동기 Playwright 어댑터 |
| 영속 산출물 메타데이터 및 페이로드 | 구현되지 않음. 현재 구체 저장소는 메모리 내 구현 | `BrowserEvidenceArtifactStore` 프로토콜 |
| 런타임 연결 | `composition/wire_browser_evidence.py` | 명시적 실패 시 차단 DI 경계 |
| 점검 | Operator API 및 Console 근거 도메인 | Reader 범위 메타데이터 경로와 검사 전용 패널 |

프로바이더는 `capture(policy, request)` 작업 하나만 노출합니다. `click`, `fill`, `press`, `select`,
clipboard, 페이지, 맥락, 스크립트 evaluation, 업로드 또는 download API를 노출하지 않습니다. Bragi는
타입이 지정된 운영자 요청을 evidence-only 콘솔 도구로 번역할 수 있지만 브라우저 handle을 받지 않으며
브라우저 내용을 사용해 액션을 승인하거나 실행할 수 없습니다.

## 서버 소유 출처 정책

각 정책은 변경 불가한 `policy_id`와 버전을 가집니다. 요청은 정확한 쌍을 참조하며 다음
값을 제공할 수 없습니다.

- **대상 권한**: 정확한 HTTPS 체계, IDNA-normalized 호스트, 포트 443, 경로 접두사 및
  허용 목록에 있는 조회 키입니다.
- **Authentication**: 불투명한 `auth_profile_ref`입니다. 자격 증명은 전달 런타임에 남으며
  요청, 산출물, 오류 또는 감사 기록에 들어가지 않습니다.
- **Redirects**: 최대 횟수와 정확한 trusted 내부 대상입니다. 대상 체계, 호스트,
  포트 및 경로가 모두 일치하지 않으면 cross-origin 탐색이 차단됩니다.
- **한계치**: 응답 바이트, screenshot 바이트, 텍스트 character, 스냅샷 character, 선택자, redirect,
  시간 초과 및 보존 일입니다.
- **민감정보 제거**: Sensitive-region 선택자, 텍스트 pattern 및 시크릿 canary 표시입니다.

Policy 등록은 HTTP, non-default 포트, 잘못된 IDNA 이름, 시크릿 형태의 auth 참조, 중복 버전
및 잘못된 한도를 거부합니다. URL user information과 조각은 항상 차단됩니다.

## 네트워크 및 interaction 안전

모든 top-level 탐색, redirect 및 연결은 canonicalize한 뒤 DNS를 다시 해석합니다.
모든 답은 globally routable이어야 하고 처음 pin한 주소 집합과 일치해야 합니다. DNS 오류, 빈
또는 잘못된 답변, mixed trust 및 주소 변경은 검토를 위해 수집을 보류합니다. 이를 통해
비공개, loopback, link-local, multicast, reserved, unspecified 및 메타데이터 주소를 차단합니다.

브라우저 요청 경로는 `GET`과 `HEAD`만 허용합니다. `POST`, `PUT`, `PATCH`, `DELETE`, 양식 제출
및 mutating fetch 또는 XHR 호출을 중단합니다. 파일 URL, 확장, popup, download, 파일 chooser,
clipboard 접근 및 cross-origin 요청은 차단됩니다. 하나의 subrequest라도 차단되면 전체 수집이
무효가 되며 부분 성공은 보관되지 않습니다.

## 격리 런타임

전달 어댑터는 `BrowserRuntimeIsolation` 증적을 기록합니다. 다음 조건이 모두 참일 때만 수집을
받아들입니다.

- **신원**: Thor 또는 실행기 워크로드 신원이 없습니다.
- **파일 시스템**: 호스트 파일 시스템 mount를 사용할 수 없습니다.
- **환경**: 브라우저 launch 전에 프로세스 환경을 정리합니다.
- **네트워크**: 배포 경계가 egress를 정책 대상으로 제한합니다.
- **프로파일**: 브라우저 프로파일과 맥락은 일시적인이며 download가 비활성화됩니다.

명시적 선택 Playwright 구현은 `browser-evidence` 의존성 extra에 잠금됩니다. 격리 워커에서
`uv sync --extra browser-evidence`로 설치한 뒤 해당 워커 이미지에 Chromium을 provision합니다.
Core 및 Operator API 이미지에는 이 extra를 포함하지 않습니다. 구현은 비동기 Python, isolated 맥락과
페이지 하나, fixed 뷰포트와 장치 규모, 차단된 서비스 워커와 확장, 요청
interception, 위치 지정자 wait, 위치 지정자 텍스트, ARIA 스냅샷, screenshot 마스킹 및
popup/download/file-chooser 핸들러를 사용합니다. Playwright가 없거나 호환되지
않거나 시간 초과 또는 비정상 종료가 발생하면 결과는 `unavailable`입니다. 서비스는 성공을 만들지 않습니다.

## 마스킹 및 변경 불가 산출물

민감한 screenshot 지역은 screenshot 바이트가 어댑터를 떠나기 전에 마스킹됩니다. Visible 텍스트와 ARIA
스냅샷은 hashing 또는 저장소 전에 built-in 시크릿 pattern, 정책 pattern, 시크릿 canary 및
결정론적 character 한도를 통과합니다. 필수 screenshot 마스킹이 없으면 수집이 무효입니다.

`BrowserEvidenceArtifact`는 정책 id/버전, 정본 출처/최종 URL, 수집 시간, 선택자,
screenshot/텍스트/스냅샷 해시, 민감정보 제거 매니페스트, 브라우저 버전, 보관 감사 참조, 내용
다이제스트, prompt-injection 발견 사항, 격리 근거 및 만료를 저장합니다. 산출물 id는
`sha256:<content_digest>`입니다. Storage는 쓰기와 재생 때 페이로드 해시를 검증하고 같은 산출물 id에
다른 내용을 넣는 것을 거부합니다.

추출한 내용은 항상 `untrusted=true` 및 `can_authorize_action=false`입니다. Prompt-injection 발견 사항은
근거 메타데이터로 유지됩니다. Instruction, 승인, 정책, grounding 또는 실행 권한이 될 수
없습니다.

## Operator 및 작업 흐름 화면

`BrowserEvidenceConsoleTool`은 타입이 지정된 정책 id/버전, 출처 URL 및 고정된 선택자만 받습니다. 페이지나
interaction 기본 요소 대신 산출물 증적을 반환합니다. `WorkflowStepKind.EVIDENCE`는 별도의
`WorkflowEvidenceDispatcher`를 사용합니다. `ActionType`을 해석하지 않고 액션 디스패처, risk 게이트
또는 실행기를 호출하지 않습니다. 사용 불가 또는 abstained 근거는 작업 흐름 단계를 실패 시 차단으로
종료합니다.

Console 근거 화면은 검사 전용입니다. 출처 호스트, 정책, 수집과 만료, 민감정보 제거 개수,
prompt-injection 검사 상태, 격리 허용, 이름이 지정된 다이제스트 범위, 브라우저 런타임, 변경
불가한 산출물 식별자, legal hold 메타데이터 및 보관 참조를 표시합니다. Command Deck
스냅샷에는 화면에 이미 표시된 메타데이터와 개수만 포함합니다. API는 screenshot, 표시 텍스트,
접근성 스냅샷, 선택자, 민감정보 제거 항목, prompt-injection 텍스트 및 격리 증적 페이로드를
제외하며 화면은 수집, 승격, 승인 또는 실행 컨트롤을 제공하지 않습니다.

### 검사 작업 공간 계약

`GET /browser-evidence`는 배포 호환성을 위해 기존의 버전이 없는 범위 제한 메타데이터 묶음을
유지합니다. `GET /browser-evidence/snapshot`은 `2.0.0` 작업 공간 계약을 제공합니다. 따라서
캐시된 이전 Console 자산은 v1을 계속 읽을 수 있고, 새 Console은 v2를 요구하며 해당 경로가
없으면 타입이 지정된 사용 불가 상태를 표시합니다.

하나의 v2 응답은 PostgreSQL 문장 하나의 관찰 결과입니다. `observed_at`,
`source_observed_at`, `loaded_count`, `matching_admitted_count`, `snapshot_admitted_count`,
`snapshot_withheld_count`, 식별정보가 없는 고정된 보류 사유 및 페이지 연속 정보를 보고합니다.
커서 페이지는 정규화된 필터와 정렬 계약에 연결되지만 `consistency=drift_aware`를 선언합니다.
정리 작업이 만료 행을 삭제할 수 있고 단조 증가 legal hold가 응답 후 바뀔 수 있기 때문입니다.
API는 이러한 페이지를 교차 요청에 걸친 정확한 스냅샷이라고 부르지 않습니다.

Operator 이행은 읽기 전용 데이터베이스 view 두 개를 노출합니다.

- **허용된 메타데이터**: security-barrier view는 필드가 유효하고 범위가 제한되며 출력 가능한
  ASCII 기계 식별자를 사용하고 점으로 구분된 각 구간이 63자 이하인 정본 호스트를 가지며
  `untrusted=true`이고 정확한 검증 격리 형태를 가진 기록에 대해서만 스칼라 메타데이터와
  정본 호스트를 반환합니다.
- **스냅샷 전체 보류 정보**: 단일 행 집계는 서로 겹치지 않는
  `isolation_unverified`, `trust_invalid`, `invalid_metadata` 개수를 반환합니다. 산출물,
  호스트, 정책, 보관, 시간 또는 페이로드 필드를 노출하지 않으며 호출자가 제공하는 필터를
  받지 않습니다.

필터는 정확하고 범위가 제한됩니다. 산출물 SHA, 소문자 IDNA 호스트와 요청/최종/양쪽 범위,
정책 id와 선택적 버전, 포함되는 수집 시작 시각, 제외되는 수집 종료 시각, 보존 상태, 발견
사항 유무 및 보관 참조를 사용합니다. 기본 주의 우선 정렬은 보안 발견 사항,
`expired_pending_purge`, 만료 임박 및 보존 중인 기록을 일반 보존 기록보다 먼저 배치합니다.
최신순도 사용할 수 있습니다. 보존 우선순위는 먼저 legal hold, 문장 관찰 시각과 같거나 이른
`expires_at`이면 만료, 7일 안에 만료되면 만료 임박, 그 외에는 보존입니다. 정리 작업이 산출물
행 전체를 삭제하므로 화면 용어는 `expired_pending_purge`이며, Console은 만료된 과거
메타데이터가 정리 후에도 남는다고 주장하지 않습니다.

보관 링크는 정확한 보관 UUID, `actor`, `browser_evidence.capture` 작업, 내용 다이제스트,
신뢰되지 않은 상태 및 작업 권한 없음 표시가 하나의 감사 행과 일치할 때만 정확합니다.
모호하거나 없거나 잘못됐거나 JavaScript에서 안전하지 않은 감사 `sequence`는 사용할 수 없음으로
표시합니다. 추적 이동은 이 정확한 감사 일치가 비어 있지 않은 상관관계 id도 제공할 때만
나타납니다.

## Shadow 측정 및 승격

`BrowserEvidenceShadowComparator`는 브라우저 다이제스트와 사용 가능한 human 및 API 참조를 비교하고
fidelity, 충돌, 사용 불가 개수, abstention 및 정책 escape를 기록합니다. 충돌하거나 사용 불가인
참조가 있으면 abstain합니다. 비교기는 항상 `promotion_eligible=false`를 보고하며 승격
권한은 통제된 기능 레지스트리에 남습니다.

향후 승격 검토 전에 정확한 정책과 브라우저 이미지는 다음을 입증하는 것이 좋습니다.

- 고정된 시나리오 집합과 선언된 최소 샘플 구간의 measured fidelity입니다.
- SSRF, redirect, DNS rebinding, interaction, 자격 증명 및 민감정보 제거 정책 escape가 0건입니다.
- 시간 초과, 비정상 종료, 사용 불가, 보존, 보관 재생 및 incident-response 훈련 성공입니다.
- 검토된 restricted-egress 근거와 실행기 자격 증명이 없다는 확인입니다.

## 운영 및 인시던트 응답

Operator는 검증되지 않은 격리 증적, 시크릿 canary 발견 사항, DNS 변경, 정책 denial,
popup/download/file-chooser 이벤트 또는 해시 mismatch를 security 이벤트로 다루는 것이 좋습니다. 브라우저
워커를 중지하고 보관 기록과 런타임 로그를 보존하며 영향받은 auth 프로파일을 철회하고 산출물을
격리 구역한 뒤 egress 및 DNS 텔레메트리를 검사하고 기능을 shadow 모드로 유지합니다. 수집을
통과시키기 위해 정책을 넓혀 재시도하지 않습니다.

보존은 정책이 소유합니다. 저장소 계약에는 범위가 제한된 만료 정리가 포함되고 메모리 내 구현이
이 수명 주기를 실행합니다. PostgreSQL 어댑터는 추가 전용 보관 감사를 보존하면서 row lock으로
범위가 제한된 만료 행을 점유하고 삭제합니다. 검사 작업 공간은 정리가 대기 중일 때만 만료 행을
표시할 수 있으며 삭제 후에는 변경을 고려하는 후속 페이지에서 해당 행이 사라집니다. Legal hold는
저장소에서 단조 증가하며 Console 컨트롤이 아니라 배포의 통제된 보존 프로세스에 속합니다.

## 검증

Focused core 및 전달 테스트는 SSRF 및 메타데이터 주소, DNS rebinding, redirect, Unicode hostname,
파일 URL, popup/download/업로드 이벤트, 변경 메서드, cross-origin 요청, 공개 API 최소화, 시크릿 및
visual/텍스트 민감정보 제거, 주입 검사, 선언된 응답, 집계 응답 및 스크린샷 한계, 인증 상태 전달,
시간 초과/비정상 종료 처리, 해시, 보관, 재생, human/API 충돌, 사용 불가 판단 보류, 실행기 자격 증명
부재 및 작업 흐름 권한 분리를 다룹니다. Focused 영속성 테스트는 내구성 있는 디코딩, 재생, legal hold
및 동시 정리를 다룹니다. Operator 검사는 v1 호환성, v2 필터와 커서 검증, 데이터베이스 view의
최소 권한, 보류 집계, 보존 분류, 개수 정합성 및 정확한 감사 연결을 다룹니다. Console 검사는
엄격한 디코딩, 주-세부 상호 작용, 데이터 상태, 지역화, 키보드 사용, 반응형 레이아웃,
동작 감소, 강제 색상 및 넘침을 다룹니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 근거 | 참고 |
|------|------|------|------|
| 계약, 정책, 민감정보 제거, 저장 규칙 및 shadow 비교 | implemented | `services/core-control-plane/src/fdai/core/browser_evidence/`; `services/core-control-plane/src/fdai/shared/providers/browser_evidence.py`; `services/core-control-plane/tests/core/browser_evidence/` | Focused core 테스트는 범위가 제한된 정책, 근거 전용 권한, 민감정보 제거, 메모리 내 보관, 재생 및 shadow 판단 보류를 다룹니다. |
| Playwright 전달 정책 및 바이트 한계 | implemented | `services/core-control-plane/src/fdai/delivery/browser/`; `services/core-control-plane/tests/delivery/browser/`; focused 전달 및 통합 검사(`46 passed`) | 어댑터는 정책이 소유한 응답 및 스크린샷 한계를 driver에 전달하고, 수집 전에 초과되거나 잘못된 선언 응답을 차단하며, 반환 전에 초과된 스크린샷과 집계 응답 자료를 차단합니다. URL 또는 DNS 정책 실패는 사용 불가로 정규화합니다. |
| Restricted-egress 브라우저 이미지 근거 | not-started | [검증](#검증) | Focused 가짜 구현은 브라우저 binary 없이 전달 적용을 입증합니다. 관리되는 real-browser 이미지 증적은 보존되지 않았습니다. |
| 영속성 및 제거 기본 기능 | implemented | `alembic/versions/20260721_0050_browser_evidence.py`; `alembic/versions/20260814_0083_browser_evidence_legal_hold.py`; `services/core-control-plane/src/fdai/delivery/persistence/postgres_browser_evidence.py`; focused codec 및 live PostgreSQL 테스트(`9 passed`, skip 없음) | Exact payload replay, conflict 거부, 엄격한 durable JSONB decoding, 단조 증가 legal hold, 재시작 읽기 및 winner-only 동시 정리가 구현됐습니다. |
| 1회 보존 작업 진입점 | in-progress | `services/core-control-plane/src/fdai/delivery/browser_evidence_cleanup_cli.py`; `services/core-control-plane/tests/delivery/test_browser_evidence_cleanup_cli.py`; focused 검사(`7 passed`) | Python 실행기가 제거되어 현재 이 제거 작업을 실행하는 패키지 진입점이 없습니다. 근거 칸은 이전 구현의 기록입니다. |
| Azure 보존 일정 | in-progress | `infra/modules/compute/container-apps/browser_evidence_cleanup_job.tf`; `tests/integration/infra/test_browser_evidence_cleanup_job.py`; focused Terraform 계약 검사(`4 passed`) 및 `terraform validate` | 루트 Terraform 스택에는 이 Job의 실행기가 없으므로 `browser_evidence_cleanup_cron_expression`은 빈 값만 허용합니다. Job 설계는 `FDAI_DATABASE_URL`을 Key Vault state-store DSN에서, `FDAI_BROWSER_EVIDENCE_CLEANUP_LIMIT`을 검증된 1..500 입력에서 연결하며 실행기 신원이 아닌 인벤토리 신원, 병렬 실행 수 1 및 플랫폼 재시도 없음을 사용합니다. Protected 적용 및 실행 증적과 이식 가능한 CronJob 렌더링은 남아 있습니다. |
| Operator API 메타데이터 검사 | implemented | `services/operator-service/src/fdai_operator_service/browser_evidence_projection.py`; `service-migrations/branches/operator-service/versions/20260815_operator_browser_evidence_read.py`; focused Operator 검사(`51 passed`) | `GET /browser-evidence`는 Reader 범위의 GET-only 경로입니다. Operator 역할은 기본 테이블 권한이 없으며 파생 개수와 검증된 격리 상태만 포함하는 security-barrier 메타데이터 view만 조회할 수 있습니다. Projection은 스크린샷, 표시 텍스트, ARIA snapshot, selector, 민감정보 제거, 발견 사항 또는 격리 페이로드를 읽거나 반환하지 않습니다. |
| Console 메타데이터 검사 | implemented | `console/src/routes/browser-evidence.tsx`; `console/src/routes/browser-evidence.test.ts`; 집중 Console 컨텍스트 및 경로 검사 58개 통과 | 등록된 패널은 정확한 payload-free 메타데이터 묶음만 받아들이고 수집되거나 구조화된 페이로드와 컨트롤을 차단하며 변경 컨트롤 없이 지역화된 상태를 렌더링하고 표시된 메타데이터만 Command Deck에 게시합니다. |
| 승격 근거 | not-started | [Shadow 측정 및 승격](#shadow-측정-및-승격) | 비교기는 항상 `promotion_eligible=false`를 보고하며 관리되는 실제 fidelity 또는 보안 훈련 구간은 보존되지 않았습니다. |

### 구현 이력

| 날짜 | 상태 | 변경 | 근거 | 남은 작업 |
|------|------|------|------|-----------|
| 2026-08-27 | implemented | 페이로드나 숨은 식별자를 노출하지 않고 브라우저 근거 화면 식별자, 표시 요약 개수, 정제된 메타데이터 행을 Command Deck에 게시했습니다. | `current change`, `console/src/routes/browser-evidence.tsx`, `console/src/routes/browser-evidence.test.ts`, 집중 Console 검사 58개 통과, 고정 응답 데스크톱 브라우저 검사 | 이행된 Operator 역할에 대한 인증된 배포 읽기 근거를 보존합니다. |
| 2026-08-14 | in-progress | 구현 ledger를 도입하고 PostgreSQL 영속성 및 검사 화면에 대한 오래된 주장을 수정했으며 이전 출처 이력은 재구성하지 않았습니다. | `current change`; 구현 범위 표에 나열된 현재 source 및 focused core 검사입니다. | 영속 보관 및 읽기 화면을 구현한 뒤 승격 검토 전에 격리된 실제 근거를 보존해야 합니다. |
| 2026-08-14 | implemented | 기존 산출물 스키마에 PostgreSQL browser-evidence custody와 단조 증가 legal hold를 추가하고 범위가 제한된 winner-only 만료 정리 및 읽기 시 hash 검증을 구현했습니다. | `current change`; migration `0050` 및 `0083`; PostgreSQL 어댑터; codec 및 지원되는 로컬 PostgreSQL 테스트 `2 passed`, skip 없음. | Cleanup 작업을 binding하고 read-only Operator 및 Console 검사를 구현하며 격리된 실제 근거를 보존합니다. |
| 2026-08-14 | implemented | Artifact materialization 전에 malformed JSONB 배열, 객체, redaction surface, 문자열 member 및 강제 변환된 boolean을 거부하도록 durable row decoding을 강화했습니다. | `current change`; PostgreSQL 어댑터와 focused codec 및 지원되는 로컬 PostgreSQL 테스트 `9 passed`, skip 없음. | Cleanup 작업 binding, read-only 검사 및 격리된 live 근거는 남아 있습니다. |
| 2026-08-15 | implemented | 정책이 소유한 응답 및 스크린샷 바이트 한계를 Playwright driver에 전달하고 read-only 메서드, redirect 및 DNS 차단, 인증 상태 전달, 브라우저 부작용 이벤트 및 초과되거나 잘못된 자료에 대한 focused 전달 적용을 추가했습니다. | `current change`; `services/core-control-plane/src/fdai/delivery/browser/`; `services/core-control-plane/tests/delivery/browser/`; Ruff, strict mypy 및 focused와 통합 브라우저 검사 `46 passed`. | Restricted-egress 브라우저 이미지를 빌드하고 실행한 뒤 관리되는 real-browser 증적을 보존합니다. |
| 2026-08-15 | implemented | 기존 winner-only PostgreSQL 제거 기능을 감싸는 패키지된 1회 보존 진입점을 추가하고 범위가 제한된 구성, 한 번의 시도, 개수 전용 출력 및 민감정보가 제거된 프로세스 실패를 구현했습니다. | `current change`; `services/core-control-plane/src/fdai/delivery/browser_evidence_cleanup_cli.py`; focused 검사 `7 passed`; Ruff 및 strict mypy 통과. | 진입점을 Container Apps Job 또는 이식 가능한 CronJob으로 예약하고 관리되는 실행 증적을 보존합니다. |
| 2026-08-15 | implemented | 실행기 신원이나 즉시 플랫폼 재시도 없이 범위가 제한된 보존 진입점을 예약하는 명시적 선택 Azure Container Apps Job을 추가했습니다. | `current change`; `infra/modules/compute/container-apps/browser_evidence_cleanup_job.tf`; focused Terraform 계약 검사 `4 passed`; `terraform validate`. | Protected 적용 및 성공과 실패 실행 증적을 보존하고 이식 가능한 CronJob 렌더링을 추가합니다. |
| 2026-08-15 | implemented | Security-barrier PostgreSQL view, 취소된 기본 테이블 권한 및 엄격한 payload-free decoding이 뒷받침하는 Reader 범위 GET-only Operator 메타데이터 경로를 추가했습니다. | `current change`; `services/operator-service/src/fdai_operator_service/browser_evidence_projection.py`; Operator migration; focused 경로 및 projection 검사 `51 passed`; strict mypy 통과. | Console 메타데이터 decoder와 패널을 추가한 뒤 인증된 배포 읽기 근거를 보존합니다. |
| 2026-08-15 | implemented | 등록된 Console 브라우저 근거 패널을 정확한 payload-free Operator 묶음에 맞추고 컨트롤, 페이로드, 한계, 신뢰, 격리, 보존, 해시 및 timestamp를 엄격하게 검증했습니다. | `current change`; `console/src/routes/browser-evidence.tsx`; focused decoder, panel 및 router 검사 `26 passed`; Console typecheck 및 catalog parity 통과. | 이행된 Operator 역할과 정확한 Console 패널에 대한 인증된 배포 읽기 근거를 보존합니다. |

### 남은 작업

- [x] 해시 충돌, 재생, 범위가 제한된 만료, legal hold 및 동시 정리 테스트가 있는 PostgreSQL `BrowserEvidenceArtifactStore`와 이행을 구현합니다.
- [x] 범위가 제한된 제거를 한 번 수행하고 산출물 또는 데이터베이스 식별자를 출력하지 않는 패키지된 1회 보존 진입점을 추가합니다(`7 passed`).
- [x] 실행기 신원이 아닌 신원, 병렬 실행 수 1 및 즉시 플랫폼 재시도 없이 보존 진입점을 명시적 선택 Azure Container Apps Job으로 예약합니다(`4 passed`; `terraform validate`).
- [ ] 관리되는 Azure 적용 및 성공과 실패 실행 증적을 보존하고 이식 가능한 CronJob 렌더링을 추가합니다.
- [x] 데이터베이스 역할이 security-barrier 메타데이터 view만 조회할 수 있고 수집 또는 구조화된 페이로드 column은 조회할 수 없는 Reader 범위 GET-only Operator API 메타데이터 경로를 등록합니다(`51 passed`).
- [x] 수집, 승격, 승인 또는 실행 컨트롤 없이 Console 메타데이터 decoder와 검사 패널을 payload-free API에 맞춥니다(`26 passed`).
- [ ] 이행된 Operator 역할과 정확한 Console 패널에 대한 인증된 배포 읽기 근거를 보존합니다.
- [x] Read-only 메서드 제한, redirect 및 DNS 차단, 인증 상태 전달, 브라우저 부작용 이벤트, 정책이 소유한 응답 및 스크린샷 한계에 대한 focused Playwright 전달 테스트를 추가합니다(통합 브라우저 검사와 함께 `46 passed`).
- [ ] SSRF, redirect, DNS rebinding, 변경, 자격 증명, 민감정보 제거, 시간 초과, 비정상 종료 및 보관 재생 훈련을 다루는 restricted-egress 이미지 증적을 보존합니다.
- [ ] 승격 검토를 요청하기 전에 정책 escape가 0건인 고정된 실제 fidelity 구간을 보존합니다.

Real-browser release 근거는 대상 restricted-egress 이미지 안에서 선택적 Playwright 어댑터를 synthetic
허용 목록에 있는 HTTPS 고정본에 대해 추가 실행하는 것이 좋습니다. 단위 테스트는 브라우저 binary 없이 어댑터
적용을 입증하기 위해 가짜 driver를 사용합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 모듈 및 DI 경계 | [프로젝트 구조](../architecture/project-structure-ko.md) |
| 신원, egress 및 신뢰할 수 없는 내용 | [보안 및 ID](../architecture/security-and-identity-ko.md) |
| Operator 도구 권한 | [Operator 콘솔](operator-console-ko.md) |
| 로컬 및 deployed 런타임 동등성 | [런타임 동등성](../deployment/dev-and-deploy-parity-ko.md) |
| 작업 흐름 단계 권한 | [프로세스 자동화](../decisioning/process-automation-ko.md) |
