---
title: 거버넌스 기반 텔레메트리 관측성
translation_of: governed-telemetry-observability.md
translation_source_sha: 294154a3de695e2b2a6e9aad3a721e549475fa33
translation_revised: 2026-12-01
---
# 거버넌스 기반 텔레메트리 관측성

FDAI는 Azure 진단 설정(`diagnosticSettings`), 다중 Log Analytics Workspace, Application
Insights, 그리고 명시적으로 등록된 오픈소스 텔레메트리 백엔드를 단일 자격증명 보유 쿼리
게이트웨이를 통해 관측합니다. 모든 쿼리는 승인된 범위 경계(Envelope), 사전 개인정보 거버넌스,
규칙 기반 쿼리 가드, 영속 운영자 거절 원장의 제약을 받습니다.

> **권한 경계:** 발견(Discovery)은 의미를 기록할 뿐 절대 권한을 부여하지 않습니다
> ([온톨로지 구조 모델](ontology-structural-model-ko.md)). 발견된 태그, ConfigMap, 진단
> 목적지, 외부 URL은 미검증 힌트로만 저장되며, 승인된 테넌트, 구독, 리소스 그룹 경계를
> 우회하거나 베어러 토큰을 전달받지 않습니다.
>
> **구현 현황:** 전달 범위, 검증 근거, 잔여 웨이브는
> [구현 원장](../../roadmap-implementation/architecture/governed-telemetry-observability.md)에서
> 관리합니다.

## 설계 요약

Azure 리소스는 리소스별 `diagnosticSettings`(레거시 `AzureDiagnostics` 또는 리소스 전용
테이블), Workspace 기반 및 Classic Application Insights, 커스텀 `*_CL` 테이블을 기록하는
Data Collection Rules(DCR), 플랫폼 메트릭, Activity Log, 그리고 선택적 오픈소스 스택
(Prometheus, Grafana Loki, Tempo, Managed Grafana)으로 텔레메트리를 방출합니다. FDAI는 이를
Zero-I/O 도메인 정책 커널(`fdai-domain-core::telemetry_governance`)과 단일 런타임 게이트웨이
(`core-control-plane::telemetry_gateway`) 뒤로 통합합니다.

## 보안 및 개인정보 불변식

모든 관측 경로는 다음 6가지 비타협 경계를 강제합니다.

1. **발견은 절대 권한이 아님:** 자동 탐지된 리소스 그룹, `hidden-link` 태그, Container Apps
   환경 설정, AKS `omsagent` ID, 오픈소스 수집기(Shipper) 목적지는 미검증 힌트로 기록합니다.
   런타임 I/O는 힌트와 명시적 승인 경계(Envelope)의 교집합 및 고정 공식 호스트 허용 목록
   (`api.loganalytics.io`, `api.applicationinsights.io`, `management.azure.com`) 또는 명시적
   등록 및 핀닝된 OSS 엔드포인트만 허용합니다.
2. **긍정 화이트리스트 프로젝션 (L1):** 개인정보 보호에 `project-away` 블랙리스트나 단순
   해시를 사용하지 않습니다. L1 쿼리는 버전이 고정된 긍정 `project` 허용 목록만 방출하며
   `dynamic`/자유 텍스트 컬럼을 기본 제외하고, 가명화가 필요하면 게이트웨이에서 세션별 일회성
   키드 HMAC을 적용합니다.
3. **코호트 안전 집계 (L2):** 집계 전용 쿼리는 승인된 저카디널리티 차원으로만 그룹화를
   제한하고, 최소 코호트 억제(`k-anonymity`, `count < 5`), 거친 시간 버킷(`>= 5m`), 조사당
   쿼리 횟수 상한을 강제해 차분 추론을 차단합니다.
4. **미분류 소스 기본 차단 (L3) 및 격리된 Break-Glass (L4):** 미분류 커스텀 테이블과
   스트림은 기본 `L3`(`deny_governance_pii`)로 네트워크 호출 0건 및 라벨 값 열거 금지로
   잠깁니다. `L4` Break-Glass는 시간 제한 인간 승인이 필요하며 외부 LLM, 로컬 LLM, 채팅
   히스토리 저장, 캐싱, 파일 내보내기를 모두 금지합니다. 로그인한 Approver나 Owner 한 명이 세션을
   요청하면, 다른 한 명이 15분 안에 요청한 조건 그대로 엽니다. 세션은 요청한 사람만 쓸 수 있습니다.
   마찬가지로 자신이 제안한 레시피는 스스로 실제 적용으로 전환할 수 없습니다. 이 두 규칙을 끄는 설정은 없으므로,
   운영자가 한 명인 설치에서는 둘 다 할 수 없습니다.
5. **정직한 부분 결과 및 오류 의미 보존:** Azure Log Analytics는 `HTTP 200` 응답에서도 본문에
   `PartialError`나 절단 메타데이터를 포함할 수 있습니다. 게이트웨이는 본문 오류 필드를 필수
   파싱하여 `partial_result`, `diagnostic_warming_up`, `governance_restricted_pii`,
   `ampls_blocked`, `suppressed_by_operator_denial`을 정직하게 전파하며 0건을 정상으로
   오인하지 않습니다.
6. **가산적 RBAC 인식:** Azure RBAC은 가산적이므로 `NotActions`로 다른 역할의 권한을 취소할
   수 없습니다. 고개인정보 환경에서는 워크스페이스 쿼리 범위를 명시적 테이블 또는
   Resource-Centric 쿼리로 축소하고, Storage 아카이브 데이터 권한은 별도 Opt-in 신원으로
   격리합니다.

## 개인정보 거버넌스 등급 (L0-L4)

정책 규칙은 `config/telemetry-privacy-policy.yaml`에 정의되며 프로바이더 I/O 이전에 평가됩니다.

| 등급 | 정책 모드 | 사전 쿼리 강제 | LLM 컨텍스트 | 영수증 결과 |
|---|---|---|---|---|
| `L0` | `allow_full` | 범위 제한 읽기 전용 쿼리 및 수신 후 시크릿 마스킹 | 마스킹 후 허용 | `observed_ok` |
| `L1` | `positive_projection` | 긍정 허용 목록 `project` 컬럼만 조회, `dynamic` 제외, 세션 HMAC | 마스킹 후 허용 | `pii_columns_projected` |
| `L2` | `aggregate_only` | 승인된 저카디널리티 차원, `bin >= 5m`, `k-anonymity`(`count < 5` 마스킹) | 집계 수치만 허용 | `governance_aggregate_only` |
| `L3` | `deny_governance_pii` | 네트워크 호출 0건, 미분류 커스텀 테이블 및 스트림 기본값 | 금지 | `governance_restricted_pii` |
| `L4` | `hil_breakglass_only` | 시간 제한 Approver/DPO 승인, 격리된 운영자 마스킹 뷰 전용 | 금지(외부 및 로컬 모두) | `hil_privacy_exception_granted` |

## 쿼리 모드 및 규칙 기반 가드

쿼리 신뢰 모드는 FDAI의 `T0/T1/T2` 런타임 계층과 엄격히 분리합니다.

- **`QueryMode::ReviewedRecipe`:** 대상 리소스, 기준 시각, 시간창, 행/바이트 상한만 연결하는
  검토 완료 파라미터화 레시피입니다.
- **`QueryMode::SchemaAst`:** 캐시된 Zero-Row `/metadata` 및 ARM `/tables` 플랜 제약
  (`Analytics` 대 `Basic`/`Auxiliary`/`Archive`)에 맞춰 Rust가 컴파일하는 구조화 AST입니다.
- **`QueryMode::GuardedAdhoc` (Wave 3):** 읽기 전용 구문, 단일 스코프 격리(`workspace()`,
  `app()`, `resource()`, `adx()`, `arg()`, `cluster()` 차단), 플랜 호환성, 엄격한 비용/시간
  예산을 Zero-I/O 가드로 검증하는 제한적 애드혹 쿼리입니다.

반환된 모든 페이로드는 `InputTrustOrigin::UntrustedLogPayload`로 태깅되고 규칙 기반 PII/시크릿
마스커를 통과하며, 비식별화할 수 없는 민감 데이터가 감지되면 HIL로 라우팅됩니다.

## 리소스 그룹(RG) 한정 최소권한 및 거절 원장

보안 정책상 특정 리소스 그룹(`authorized_rg_envelope`)에만 `FDAI Reader`가 부여된 경우:

- 백그라운드 탐색은 승인된 RG 경계 안에서만 수행하며, 범위 밖 VNet, LAW, DCR, App Insights
  참조는 깨진 링크가 아닌 `external_scope_stub (out_of_rg_boundary)`로 모델링합니다.
- 크로스-RG 또는 크로스-구독 Log Analytics 목적지는 Resource-Centric 쿼리
  (`/v1/resources{armId}/query`)를 1순위로 시도하며, 워크스페이스 권한이 필수인 경우
  `cross_rg_workspace_permission_required`를 기록합니다.
- Activity Log 조회는 허가된 RG 필터로 축소하고 ARG `resourcechanges`로 폴백합니다.

승인 피로를 방지하기 위해 `telemetry_permission_decision_ledger`는 주체, 테넌트, 스코프,
정렬된 액션, 백엔드, 데이터 분류, `policy_revision`, `role_assignment_etag`로 계산한
규칙 기반 `permission_fingerprint`를 키로 사용합니다.

- **운영자 거절 유형:** `deny_permanent`(기본값), `deny_until_ttl`, `deny_with_downgrade`
  (예: Resource-Centric 또는 `L2`로 자동 강등), `deny_once`.
- **일시 오류 분리:** `401` 인증 실패, `429` 스로틀링, `5xx`, 타임아웃은 거절 원장에 절대
  기록하지 않아 일시 장애로 인한 영구 맹목화를 방지합니다.
- **재평가 조건:** 거절된 항목은 운영자가 명시적으로 철회하거나, 외부 RBAC 부여가 사전 점검에서
  감지되거나, 정책/역할 리비전이 변경되기 전까지 프로브와 재요청을 중단합니다.

## 3-Wave 전달 로드맵

| Wave | 범위 | 종료 게이트 |
|---|---|---|
| **Wave 1 (Vertical Slice)** | Zero-I/O `telemetry_governance` 커널, `config/telemetry-privacy-policy.yaml`, IAM Reader 메타데이터 액션, PostgreSQL 거절/스키마/영수증 마이그레이션, `telemetry_gateway` 단일 게이트웨이, `azure_log_observer` 다중 LAW + App Insights 핵심 테이블 + `PartialError` 파싱, `azure_inventory_observer` `diagnosticSettings` + `hidden-link`, OPA `diagnostic_settings` 투영, Bragi 스냅샷/거절/영수증 그라운딩 | 누출(L1/L2/L3), SSRF, `PartialError`, `401/429` 분리, 비재요청 테스트 통과 |
| **Wave 2 (엔터프라이즈 동적 운영)** | Event Grid + ARG `resourcechanges` + Activity Log 3중 델타 및 주기 정합/Tombstone, 90분 warming-up, `AzureDiagnostics` <-> `Dedicated` `union`, AMPLS `Private Only` 분리, Classic App Insights, Basic/Aux/Archive 플랜 라우팅, 콘솔 거버넌스 UI | 동적 생성, 모드 전환, RG 한정 폴백, AMPLS 분류 테스트 통과 |
| **Wave 3 (OSS 및 거버넌스 진화)** | 명시적 등록/핀닝된 Prometheus(PromQL), `grafana_loki`(LogQL), Managed Grafana Proxy, Tempo, `QueryMode::GuardedAdhoc`, L4 격리 Break-Glass 세션, Event-Bus + 권위 실제 적용 등록부 기반 커스텀 테이블 레시피 실제 적용 전환 | 멀티 언어 가드, L4 격리, Shadow-to-Promotion 거버넌스 테스트 통과 |

## 관련 문서

| 자세히 볼 주제 | 문서 |
|---|---|
| 구현 현황 및 검증 근거 | [거버넌스 기반 텔레메트리 관측성 구현 원장](../../roadmap-implementation/architecture/governed-telemetry-observability.md) |
| 3단계 Azure IAM 역할 | [Azure IAM 권한 그룹](azure-iam-permission-groups-ko.md) |
| 온톨로지 근거 경계 | [온톨로지 구조 모델](ontology-structural-model-ko.md) |
| CSP 중립 텔레메트리 포트 | [CSP 중립성](csp-neutrality-ko.md) |
| 데이터 보호 및 PII HIL 규칙 | [보안과 신원](security-and-identity-ko.md) |
