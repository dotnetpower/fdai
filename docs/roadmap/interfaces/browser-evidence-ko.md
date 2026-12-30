---
translation_of: browser-evidence.md
translation_source_sha: 86c4533e59a87535f64a32d94d387e3914556561
translation_revised: 2026-09-16
---
# 브라우저 근거 수집

브라우저 근거 수집은 API가 없는 대시보드나 오래된 웹 페이지를 읽기 위한 설계입니다. 페이지의 제한된 모습을
읽기 전용으로 담습니다. 원격 브라우저가 아니며, 무엇을 승인하거나 바꿀 수 없습니다.

> **현재 상태(2026-12-27 확인):** 캡처는 Rust 버전에 구현되지 않았습니다. 브라우저를 열거나 캡처를
> 저장하거나 만료된 캡처를 지우는 서비스가 없습니다. 테이블, 데이터베이스 뷰, 조회 화면은 있습니다.
> 캡처를 쓰는 곳이 없으므로 Operator 서비스의 `GET /browser-evidence`는
> `browser_evidence_not_collected`와 함께 `404`를 반환합니다.

제거된 Python 구현은 [Rust 기준으로 고치기 전 버전](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/browser-evidence-ko.md)에서 볼 수 있습니다.

## 설계 개요

서버가 한 출처에 대한 정확한 정책을 고르고 자격 증명이 없는 요청만 받습니다. 격리된 워커가 임시 브라우저
컨텍스트를 열고, 선언된 부분을 캡처하고, 민감한 내용을 제거합니다. 정리된 바이트는 해시를 계산해 감사
기록과 함께 저장하며, 페이지에서 가져온 것은 모두 신뢰할 수 없는 것으로 표시합니다.

![설계 개요. 주요 단계는 Typed capture request, Origin and DNS policy, Ephemeral Playwright context, Visual and text redaction, Deterministic hashes, Content-addressed artifact, Append-only custody audit, Human and API comparison, Read-only inspection입니다.](../../diagrams/generated/fdai-roadmap-interfaces-browser-evidence-01.ko.svg)

## 계약 및 담당

| 책임 | 현재 상태 |
|------|-----------|
| 정책, 마스킹, 해시, 캡처 워커 | 구현되지 않음 |
| 캡처 메타데이터와 보관 기록 | 테이블만 있음: `migrations/alembic/0052_*`, `0085_*` |
| Operator 역할용 읽기 뷰 | `migrations/services/0128_*`, `0154_*` |
| 조회 경로 | `crates/adapters/fdai-http-runtime/src/live_infra/operator_reads.rs` |
| Console 화면 | `console_rs/src/repos/evidence/part3_browser_evidence.rs` |

캡처 서비스는 정책과 요청으로 캡처하는 작업 하나만 제공해야 합니다. 클릭, 입력, 클립보드, 스크립트,
업로드, 다운로드를 제공하지 않고 브라우저를 넘겨주지도 않습니다.

## 서버 소유 출처 정책

조회 화면을 설명하는 부분 전까지는 모두 설계입니다. 정책에는 고정된 id와 버전이 있습니다. 요청은 그 둘을
지정하며 다음 값은 직접 정할 수 없습니다.

- **대상:** 정확한 HTTPS 호스트, 포트 443, 경로 접두사, 허용된 쿼리 키
- **로그인:** 로그인 프로필 참조. 자격 증명은 워커에만 있습니다.
- **리디렉션:** 최대 횟수와 신뢰하는 정확한 대상
- **한계:** 응답, 스크린샷, 글의 크기, 선택자 수, 제한 시간, 보존 일수
- **마스킹:** 페이지 영역, 글 패턴, 절대 나타나면 안 되는 표식 비밀

HTTP, 다른 포트, URL에 든 사용자 정보와 조각은 항상 거부합니다.

## 네트워크 및 interaction 안전

이동, 리디렉션, 연결마다 이름을 다시 조회합니다. 모든 주소는 공용이고 처음과 같아야 하며, 사설, 루프백,
링크 로컬, 메타데이터 주소가 나오면 캡처를 멈춥니다. `GET`과 `HEAD`만 허용합니다. 양식, 다운로드, 팝업,
파일 선택, 클립보드, 다른 출처로의 요청은 막습니다. 요청 하나라도 막히면 캡처 전체가 무효이며, 일부만
캡처한 결과는 보관하지 않습니다.

## 격리 런타임

워커가 실행 신원이 없고, 호스트 파일 시스템이 없고, 환경이 깨끗하고, 정책의 대상으로만 나갈 수 있고, 임시
브라우저 프로필을 쓴다는 것을 증명해야 캡처를 인정합니다. 지금은 그런 워커 이미지가 없습니다. 브라우저가
없거나 시간을 초과하거나 중단되면 결과는 `unavailable`이며 성공으로 꾸미지 않습니다.

## 마스킹 및 변경 불가 산출물

민감한 영역은 스크린샷이 브라우저를 떠나기 전에 가립니다. 글은 비밀 패턴, 정책 패턴, 크기 제한을 거친 뒤에
해시를 계산하고 저장합니다. 가림이 빠지면 캡처는 무효입니다. 저장된 캡처는 정책, 출처, 시간, 해시, 마스킹,
브라우저 버전, 감사 기록, 만료를 밝힙니다. id가 내용의 해시이므로 다른 것으로 바꿀 수 없습니다. 페이지에
있는 글은 근거일 뿐 지시가 아닙니다.

## Operator 및 작업 흐름 화면

**있는 것.** Operator 경로는 `operator_browser_evidence_metadata` 뷰를 읽습니다. Console 화면
`/evidence/browser-evidence`는 테이블을 직접 읽어 주소, 정책, 해시, 캡처와 만료 시각, 법적 보존, 의심스러운
지시와 마스킹 건수 같은 메타데이터만 보여줍니다. 둘 다 스크린샷이나 페이지 글을 반환하지 않고 캡처를
시작할 수도 없습니다.

**구현되지 않은 것.** 내레이터용 도구와 근거를 모으는 작업 흐름 단계입니다.

### 검사 작업 공간 계약

`migrations/services/0154_*`의 데이터베이스 뷰는 페이지 나누기, 보류된 기록의 건수, 정확한 감사 기록 링크가
있는 더 자세한 작업 공간용입니다. 아직 이 뷰를 읽는 Rust 경로는 없습니다.

- 보류된 기록은 이유와 건수만 보여주고 주소나 정책은 보여주지 않습니다.
- 필터는 캡처 id, 호스트, 정책, 기간, 보존 상태, 감사 참조로 정확히 일치해야 합니다.
- 법적 보존이 먼저이고 만료, 7일 안에 만료, 보존 순서입니다. 만료된 기록은 삭제될 때까지만 삭제 대기로
  보여줍니다.
- 감사 링크는 정확히 하나가 일치할 때만 보여줍니다.

Console 화면에는 보존 상태, 발견 여부, 글 필터가 있습니다.

## Shadow 측정 및 실제 적용 전환

캡처를 사람이나 API가 알려 준 내용과 비교할 수 있습니다. 서로 다르거나 비교할 것이 없으면 답하지
않습니다. 비교만으로 실제 적용으로 전환하지 않습니다. 실제 적용 전환을 검토하기 전에 정책과 브라우저 이미지는 고정된 표본에서
측정한 정확도, 네트워크·로그인·마스킹 규칙 이탈 0건, 시간 초과·중단·보존 훈련 성공을 보여야 합니다.

## 운영 및 인시던트 응답

지금은 실행되는 것이 없으므로 운영할 것도 없습니다. Terraform의
`infra/modules/compute/container-apps/browser_evidence_cleanup_job.tf`에는 삭제된 Python 모듈을 시작하려는
정리 작업이 남아 있습니다. `browser_evidence_cleanup_cron_expression`은 빈 값만 받으므로 이 작업은 만들어지지
않습니다.

캡처가 구현되면 격리 증명 누락, 표식 비밀 발견, 주소 변경, 해시 불일치를 보안 사건으로 다룹니다. 워커를
멈추고, 기록을 보관하고, 로그인 프로필을 회수하며, 캡처를 통과시키려고 정책을 넓히지 않습니다.

## 검증

Console 화면과 Operator 경로의 테스트는 `console_rs/src/domains/evidence/tests.rs`와
`services_rs/core-control-plane/src/operator_requests_pg_tests.rs`에 있습니다. 캡처 워커에는 위의 규칙마다
테스트가 필요하고, 네트워크를 제한한 상태에서 실제 브라우저 이미지를 실행해 보아야 합니다.

## 구현 상태

### 구현 범위

| 영역 | 상태 | 현재 파일 | 참고 |
|------|------|-----------|------|
| 정책, 캡처, 마스킹, 비교 | not-started | 없음 | 구현되지 않았습니다. |
| 테이블과 읽기 뷰 | implemented | `migrations/alembic/0052_*`; `migrations/alembic/0085_*`; `migrations/services/0128_*`; `migrations/services/0154_*` | 캡처를 쓰는 곳이 없습니다. |
| 만료 정리 | not-started | `infra/modules/compute/container-apps/browser_evidence_cleanup_job.tf` | 이 작업은 켤 수 없습니다. |
| Operator 메타데이터 경로 | implemented | `crates/adapters/fdai-http-runtime/src/axum_server/part2b_dispatch_axum_routes.rs` | 캡처가 없는 동안 `404`를 반환합니다. |
| Console 화면 | implemented | `console_rs/src/repos/evidence/part3_browser_evidence.rs` | 메타데이터만 보여줍니다. |
| 실제 적용 근거 | not-started | 없음 | 구현되지 않았습니다. |

### 구현 이력

제거된 Python 구현을 포함한 날짜별 이력은
[구현 원장](../../roadmap-implementation/interfaces/browser-evidence.md)에 있습니다.

### 남은 작업

- [ ] 브라우저 캡처가 여전히 필요한지 결정합니다. 필요 없다면 테이블, 화면, Terraform 작업을 제거합니다.
- [ ] 필요하다면 위의 정책과 마스킹 규칙을 갖춘 캡처 워커를 구현합니다.
- [ ] 첫 캡처를 저장하기 전에 만료 정리를 추가합니다.

## 관련 문서

| 알아볼 내용 | 문서 |
|-------------|------|
| 모듈 및 DI 경계 | [프로젝트 구조](../architecture/project-structure-ko.md) |
| 신원, egress 및 신뢰할 수 없는 내용 | [보안 및 ID](../architecture/security-and-identity-ko.md) |
| Operator 도구 권한 | [Operator 콘솔](operator-console-ko.md) |
| 로컬 및 deployed 런타임 동등성 | [런타임 동등성](../deployment/dev-and-deploy-parity-ko.md) |
| 작업 흐름 단계 권한 | [프로세스 자동화](../decisioning/process-automation-ko.md) |
