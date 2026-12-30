---
title: 격리 시각 프로브, 로그인/VPN 화면 캡처 및 EASM 보고서 자동화
translation_of: easm-visual-probe-and-reporting.md
translation_source_sha: 8e28a192cdf878c09064bab493a5a050fb4ae8be
translation_revised: 2026-12-24
---

# 격리 시각 프로브, 로그인/VPN 화면 캡처 및 EASM 보고서 자동화

이 문서는 EASM 인벤토리 CSV 또는 실시간 피드를 입력받아 AI 자동화 공격 관점에서 로그인, VPN,
Default, 노출 자산을 선별하고, 무자격증명 격리 샌드박스에서 실제 화면을 캡처한 뒤 재현 가능한 HTML,
Typst 벡터 PDF, Excel 보고서를 자동 생성하는 FDAI 파이프라인을 정의합니다.

> **범위:** 시각 프로브는 명시적으로 인가된 스코프에 대해서만 비인증 읽기 전용 HTTP/TLS 검사와
> 브라우저 렌더링을 수행합니다. 크리덴셜 입력, 패스워드 스프레이, WAF/봇 통제 우회, 미인가 제3자
> 기업 스캔은 허용되지 않습니다.

> **상태:** 메모리 전용 일회성 CSV/XLSX/JSON 첨부 분석기(`chat_attachment_analyzer.rs`), 브라우저
> 증적 민감 키 제거 규칙(`SENSITIVE_BROWSER_KEYS`), Kata 무자격증명 스캐너 격리 패턴
> (`code_security_kata_sandbox.rs`), Typst 가상 에셋 벡터 PDF 렌더링(`pdf_engine.rs`), XLSX
> 내보내기는 구현되었습니다. EASM CSV 스키마 어댑터, 선별형 Headless Chromium 캡처 워커, 지각
> 해시(pHash) 중복 클러스터링, 통합 HTML/PDF EASM 보고서 생성기는 계획 단계입니다.
> [구현 원장](../../roadmap-implementation/operations/easm-visual-probe-and-reporting.md)을 참조하세요.

## 설계 개요

최근 보안 실무자는 EASM CSV 인벤토리와 HTML 보고서 양식을 범용 LLM 에이전트와 브라우저 도구에
전달해 로그인, VPN, Default 페이지를 확인하고 보고서를 작성합니다. 이 방식은 일회성 실사에는
빠르지만 컨텍스트 절단, 존재하지 않는 URL/CVE 환각, 매 실행마다 달라지는 레이아웃, 안전하지 않은
브라우저 외부 통신(SSRF) 문제가 발생합니다. FDAI는 이를 3단계 규칙 우선 파이프라인으로 대체해
T0(규칙 기반 판단)과 T1(경량 유사 사례 재사용)이 수집, 분류, 캡처, 렌더링을 담당하고, T2(근거 기반
LLM 추론)는 출처가 명확히 표시된 시각 가설 보조에만 참여하도록 설계합니다.

![설계 개요. 주요 단계는 인가된 EASM CSV / API 피드, 1단계 (T0/T1): Pure-Rust 파서 + 인가 게이트 + HTTP/TLS/DOM/파비콘 분류, 2단계 (격리 샌드박스): 선별형 Headless Chromium 캡처 + pHash 중복 제거, 3단계 (선택적 T2 + 렌더링): 시각 사전 점검 신호 + HTML / Typst PDF / XLSX 보고서, 폐루프 검증: 승인 기반 차단 조치 -> 차단 후 재캡처 효과 검증입니다.](../../diagrams/generated/fdai-roadmap-operations-easm-visual-probe-and-reporting-01.ko.svg)

예: 운영자가 `example.com`의 인가된 EASM 인벤토리 CSV를 업로드합니다. 1단계가 메모리에서 12,000행을
파싱해 소유권 스코프를 검증하고 Azure ARG와 대조한 뒤 고위험 로그인, VPN, Default, 스테이징
엔드포인트 48개를 선별합니다. 2단계는 무자격증명 샌드박스에서 48개 화면을 캡처해 지각 해시로
14개의 고유 템플릿으로 묶고, 3단계가 스크린샷과 SHA-256 증적 해시가 내장된 단일 HTML 보고서와
Typst 벡터 PDF를 생성합니다.

## 3단계 시각 프로브 및 보고서 자동화 파이프라인

### 1단계: 규칙 기반 수집, 인가 게이트 및 경량 사전 분류 (T0/T1 Pure-Rust)

- **스키마 수집:** FDAI의 메모리 전용 분석기(`console_rs/src/domains/chat/chat_attachment_analyzer.rs`,
  최대 160 MiB / 25만 행 지원)에 `EasmInventoryCsv` 프로파일(또는 2계층 API 수집)을 확장해 호스트,
  IP, 포트, 프로토콜, HTTP 상태코드, Title, 배너, SSL 메타데이터, 기술 스택, CVE 필드를 정규화합니다.
- **인가 스코프 게이트(필수 차단):** 모든 후보 URL은 액티브 네트워크 패킷을 보내기 전에 소유권
  검증(등록된 Azure 리소스 일치, DNS TXT 검증, 또는 서명된 운영자 스코프 매니페스트)을 통과해야
  합니다. 미검증 제3자 도메인은 차단하고 운영 이력에 기록합니다.
- **규칙 기반 표적 분류:** 브라우저를 띄우기 전에 경량 Pure-Rust HTTP/TLS/DOM/파비콘 프로브로 고
  ROI 표적을 선별합니다.
  - **로그인 페이지:** 경로 패턴(`/login`, `/signin`, `/sso`, `/owa`, `/admin`, `/auth`), IdP
    `302` 리다이렉트, `<input type="password">` 요소, OAuth/SAML/OIDC 메타데이터
  - **VPN 및 원격 게이트웨이:** 벤더별 경로, 쿠키, 헤더, 인증서 주체, 파비콘 MurmurHash 지문
    (FortiGate, GlobalProtect, Ivanti, Citrix, Cisco AnyConnect, RD Web)
  - **Default 및 방치 페이지:** 정확한 Title/본문 지문(IIS, Nginx, Apache, Tomcat, Spring Boot
    Whitelabel, `Index of /`, Swagger/Actuator/phpinfo)
  - **고 ROI 외곽 및 KEV 표적:** `dev`/`stg`/`test`/`qa`/`old` 호스트, 만료 임박 또는 취약 SSL,
    `console_rs/src/repos/governance/live_cve_feed.rs` 기반 실시간 `CISA KEV` / `MSRC SUG v2.0` 일치

### 2단계: 무자격증명 샌드박스 내 선별형 Headless Chromium 캡처

자원 비용, 스캔 부하, 공격 표면을 최소화하기 위해 1단계에서 선별된 고위험 대상(로그인, VPN, 관리자,
Default, 신규 변경 엔드포인트)만 2단계로 전달합니다.

- **렌더링 화면 캡처:** JavaScript/SPA 렌더링 완료 후 뷰포트 PNG, 리다이렉트 체인, 최종 URL, DOM
  폼 속성(자체 ID/PW 입력 대 SSO 버튼, CAPTCHA 유무, 자체 회원가입/비밀번호 찾기 링크), 보안 헤더
  (`HSTS`, `CSP`, `X-Frame-Options`, 쿠키 속성), WAF/CDN 응답 지표를 수집합니다.
- **지각 해시(pHash) 클러스터링:** 시각적으로 동일한 로그인, 차단, 오류 화면을 자동 그룹화해 수십
  장의 중복 이미지 대신 핵심 고유 진입점만 보고서에 배치합니다.
- **샌드박스 격리 불변조건:** Kata 스캐너 격리 패턴을 따릅니다. 이 패턴을 담은
  [`code_security_kata_sandbox.rs`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/code_security_kata_sandbox.rs)는
  저장소에서 삭제되었습니다.
  - **무자격증명:** Azure Managed Identity, 클라우드 토큰, DB 연결 문자열, 비밀정보를 일절 주입하지
    않습니다.
  - **엄격한 아웃바운드 방화벽:** 클라우드 IMDS(`169.254.169.254`), 루프백(`127.0.0.0/8`, `::1`),
    링크로컬(`169.254.0.0/16`), RFC1918 사설 대역(`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`),
    비-HTTP(S) 스킴(`file://`, `chrome://`, `javascript:`)을 전면 차단합니다.
  - **제한된 실행:** 도메인당 속도 제한(초당 1~2회), 탐색 타임아웃(10~15초), 메모리/CPU 상한, 배치별
    일회용 컨테이너 폐기로 Chromium 렌더러 취약점의 확산을 차단합니다.

### 3단계: 사실과 가설의 분리, 민감 자료 거버넌스 및 멀티 포맷 보고서

- **규칙 기반 사실과 T2 시각 가설 분리:**
  - T0/T1 실측 사실(HTTP 상태, TLS 만료, HSTS 누락, `<input type="password">`, KEV 일치)은
    규칙 기반 확인 결과로 기록합니다.
  - 선택적 T2 비전/LLM 검토는 시각 단서(노출된 버전 푸터, 구형 관리자 UI, 내부 시스템명이나 테스트
    안내문 노출)를 반드시 `사전 점검 신호`(`T2 가설`, 운영자 확인 필요)로 표기하며 확정 CVE로
    취급하지 않습니다.
- **민감 자료 거버넌스:** `console_rs/src/domains/evidence/part1_panel_ids.rs`의
  `SENSITIVE_BROWSER_KEYS` 제거 계약을 확장합니다. 원시 DOM, 쿠키, 세션 토큰은 즉시 제거하고,
  스크린샷은 암호화 저장, RBAC 접근 제어, 보존 기간(TTL) 만료, 내보내기 전 선택적 마스킹을
  적용합니다.
- **멀티 포맷 보고서 생성(LLM 레이아웃 환각 제거):**
  - **단일 파일 HTML 보고서:** 카테고리 필터(로그인, VPN, Default, KEV, Shadow IT), 임베드된
    스크린샷, 규칙 기반 집계 수치, SHA-256 증적 해시를 포함한 Pure-Rust 렌더링 보고서를 생성합니다.
  - **Typst 벡터 PDF 보고서:** `console_rs/src/pdf_engine.rs`의 `compile_typst_to_pdf`와 메모리
    `VirtualAsset` 이미지 임베드를 재사용해 말줄임표 없는 전체 텍스트 벡터 PDF를 컴파일합니다.
  - **Excel 원장(XLSX):** `console_rs/src/domains/evidence/part3_evidence_reports_export_xlsx.rs`의
    `fdai-xlsx-export`를 재사용해 수식 인젝션 중화가 적용된 조치 추적 시트를 제공합니다.

## 정직한 분석 경계: 읽기 전용 캡처로 확정할 수 있는 것과 없는 것

| 점검 질문 | 읽기 전용 캡처 가능 범위 | 필수 확인 및 경계 |
|---|---|---|
| 로그인, VPN, Default 페이지가 외부에서 열리는가? | **확정 가능(T0/T1):** 렌더링 DOM, HTTP 상태, 스크린샷 확인 | 속도 제한된 비인증 `GET` 요청만 사용 |
| TLS 만료, 구형 프로토콜, 보안 헤더 누락이 있는가? | **확정 가능(T0):** 핸드셰이크와 응답 헤더 직접 실측 | 규칙 기반 객관적 관측 |
| 발견된 로그인 폼에 MFA가 강제되는가? | **첫 화면만으로 확정 불가** (2단계에서 MFA가 동작할 수 있음) | `사전 점검 신호`로 표기 후 내부 Entra 조건부 액세스 정책과 대조 |
| WAF/봇 차단 또는 mTLS 포털이 취약한가? | **403/챌린지 내부 조회 불가**; 우회 시도 금지 | `access_controlled_by_waf_or_mtls` 상태로 명시 |
| 배너에 표시된 소프트웨어 버전이 실제 취약한가? | **OS 보안 백포트 때문에 의심 신호에 그침** | `사전 점검 신호`로 표기 후 클라우드/패키지 인벤토리로 확정 |
| 인증 이후 내부 기능이나 비밀번호 강도가 취약한가? | **범위 밖 (허용되지 않음)** | 크리덴셜 제출, 패스워드 스프레이, 악용 페이로드 전송 금지 |

## 정적 스냅샷에서 지속적 폐루프 검증으로의 전환

수동 HTML 보고서는 특정 시점의 정적 스냅샷에서 끝납니다. 시각 프로브를 FDAI 컨트롤 루프에
통합하면 운영 체계가 세 단계로 진화합니다.

1. **시각 및 공격표면 변화 감지:** 어제 없던 로그인/VPN/Default 엔드포인트가 새로 생기거나 감시 중인
   포털의 pHash가 갑자기 바뀌면 즉시 알립니다.
2. **내부 관점 상관 분석:** 외부 포털 스크린샷을 Entra 패스워드 스프레이 신호 및 Azure 리소스 소유권과
   하나의 콘솔 화면에서 연결합니다.
3. **조치 후 재캡처(효과 검증):** 운영자가 방치된 Default 서버나 스테이징 포털 차단을 승인
   (`remediate.disable-public-access` 또는 `ops.upsert-network-rule`)하면 FDAI가 URL을 다시
   프로브해 외부 접속 불가를 확인하고, 조치 전후 증적을 변경 불가 운영 이력에 첨부합니다.

## 관련 문서

| 자세히 알아볼 내용 | 문서 |
|---|---|
| 2계층 EASM 하이브리드 아키텍처와 인가 게이트 | [external-attack-surface-management-ko.md](external-attack-surface-management-ko.md) |
| 12대 EASM 탐지 항목 전체 분류 | [easm-detection-taxonomy-ko.md](easm-detection-taxonomy-ko.md) |
| AI 자동화 공격 위협, 공격자 ROI 및 방어 우선순위 | [ai-offensive-exposure-defense-ko.md](ai-offensive-exposure-defense-ko.md) |
| 구현 현황 및 남은 작업 원장 | [easm-visual-probe-and-reporting.md (원장)](../../roadmap-implementation/operations/easm-visual-probe-and-reporting.md) |
| 격리 Kata 스캐너 샌드박스 참조 모델 | [code-security-scanning-ko.md](code-security-scanning-ko.md) |
| 데이터 거버넌스, 프라이버시 분류 및 보존 통제 | [data-governance-ko.md](../architecture/data-governance-ko.md) |
