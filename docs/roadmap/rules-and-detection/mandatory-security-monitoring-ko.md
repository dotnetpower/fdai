---
title: 필수 35개 보안 관제 기준
translation_of: mandatory-security-monitoring.md
translation_source_sha: 33588b733501e0544176220ea689314f2ebe0d80
translation_revised: 2026-12-24
---
# 필수 35개 보안 관제 기준

이 문서는 실시간 Activity Log 알람, 주기 실행 및 드리프트 쿼리, 확장 ID/네트워크/비용/Defender
for Cloud 통제를 아우르는 FDAI 필수 35개 Azure 보안 관제 기준을 정의합니다. 모든 통제는
결정론적 우선(T0)으로 동작하며 고객 비종속 원칙을 유지하고, 상태 변경 작업은 사람 승인 또는
명시적 상시 권한(A3-E)을 검증하는 FDAI RiskGate를 통해서만 실행됩니다.

> **적용 범위:** 구현 대상은 Azure입니다. 모든 허용 목록(CI/CD 서비스 주체, 승인 구독/리전,
> AOAI 모델 및 용량 상한, 아웃바운드 허용 도메인/CIDR, Break-Glass 계정, Teams/SMS 수신자)은
> 외부 설정 또는 Terraform 변수로 주입하며 저장소에 커밋하지 않습니다.

## 설계 한눈에 보기

Azure 네이티브 Activity Log Alert는 무예외 고위험 작업(슬롯, VM 확장/VMSS/Arc, 탐지 회피 삭제
포함)에 대해 2분 이내 푸시 알림을 제공하고, Log Analytics Scheduled Query Rules와 FDAI Pure-Rust
`subscription_security_shield::mandatory_monitoring` 엔진은 문맥 및 상태 조건(허용 호출자,
KST 심야 `00:00-06:00`, 10분 슬라이딩 반복, `Failed`/`Denied` 반복 정찰, 최초 관측 IP,
1-hop 및 2-hop 직전 RBAC 역할 할당 상관, 14일 동시간대 15분 정규화 동적 기준선 및 무트래픽
절대 하한선, 텔레메트리 침묵 `abstained` 헬스체크, 과탐 방지 중복 제거)을 결정론적으로 평가합니다.
35개 항목은 단일 기준(SSOT) 카탈로그인
[`rule-catalog/subscription-security/mandatory-35-controls.json`](../../../rule-catalog/subscription-security/mandatory-35-controls.json)과
1:1로 매핑되며 루트 [`infra/main.tf`](../../../infra/main.tf)의 선택 토글
`enable_mandatory_35_monitoring`으로 연결됩니다.

```mermaid
flowchart LR
    AL["Azure Activity Log (21개 통제 / 56개 오퍼레이션)"] --> ALA["Activity Log Alerts (IaC / Policy DINE)"]
    LA["Log Analytics + Metrics + ARG"] --> SQR["Scheduled Queries v2 + 동적 메트릭 알람"]
    ALA -->|"무예외 상"| AG_CRIT["Action Group: Teams + SMS + Webhook"]
    ALA -->|"문맥 필터 상/중"| WH["FDAI Common Alert Schema Webhook + 보강기"]
    SQR --> OBS["FDAI Core Control Plane 옵저버 (3-Lane + PG 저장소)"]
    WH --> OBS
    OBS --> ENG["Pure-Rust 필수 35개 탐지 엔진 + 중복 제거 (T0)"]
    ENG --> GATE["Finding -> RiskGate (Shadow / 사람 승인 / A3-E)"]
    GATE --> AG_CRIT
    GATE --> RUN["EX-06 통제형 고비용 차단 런북"]
```

## 관제 항목군 (필수 35개 통제)

### 1부: 구독별 Activity Log 알람 (`fdai.mon.al-01` .. `al-21`)

[`infra/modules/security/mandatory-activity-log-alerts/`](../../../infra/modules/security/mandatory-activity-log-alerts/main.tf)를
통해 구독 단위로 일괄 배포하며,
[`infra/modules/governance/azure-policy/main.tf`](../../../infra/modules/governance/azure-policy/main.tf)의
구독 Activity Log 및 리소스별 진단 설정(App Service, App Service 슬롯, Key Vault, Cognitive Services/AOAI)
`DeployIfNotExists` 정책 이니셔티브와 `Audit`/`Deny` 전환 토글로 중앙 수집 및 예방 통제를 강제합니다.

- **무예외 상(Teams + SMS + FDAI Webhook 즉시 직발송):** `#7` VM `runCommand/action`, VM 확장
  (`extensions/write`), VMSS `runCommand/action`; `#12` `elevateAccess/action`; `#14` 모니터링 및
  진단 삭제(`diagnosticSettings/delete`, `activityLogAlerts/delete`,
  `scheduledQueryRules/delete`, `actionGroups/delete`); `#15` `policyAssignments/delete` 및
  `policyExemptions/write`; `#17` Defender `pricings/write`(`Free` 전환); `#18` App Service 및
  슬롯 `basicPublishingCredentialsPolicies/write`(`allow=true` 전환).
- **문맥 필터 상(FDAI Webhook 필터링 후 SMS 발송, 직발송 토글 제공):** `#1` `sites` 및
  `sites/slots` `publishxml`; `#2` `sites` 및 `sites/slots` `listpublishingcredentials`; `#4`
  Function 및 슬롯 `host/listkeys`/`host/default/listkeys`; `#6` `roleAssignments/write`(Owner,
  Contributor, User Access Administrator, RBAC Administrator, Key Vault Administrator, AOAI
  Contributor, Website Contributor, Storage Key Operator, 커스텀 특권 역할 또는 KST 주간 허용
  호출자 외); `#8` AOAI/Cognitive 생성(미승인 구독/리전); `#10` 인바운드 NSG 규칙 및 전체 NSG
  덮어쓰기(단수/복수 프리픽스, `/8` 이상 광역 CIDR), SQL/PostgreSQL/MySQL 광역 방화벽 규칙
  (예: `0.0.0.1-255.255.255.254`), 신규 Public IP 생성, PaaS `publicNetworkAccess=Enabled` 및
  `networkAcls.defaultAction=Allow`; `#14` 알람/진단 설정 `write` 변조(정상 CI/CD 반영 제외);
  `#19` AOAI `listKeys`/`regenerateKey`; `#20` 미승인 AOAI 모델/용량 배포.
- **중(Teams + FDAI Webhook):** `#3` `sites` 및 `sites/slots` `config/list`/`appsettings/list`
  (허용된 보안 옵저버의 기존 IP 주간 스캔은 자가 경보 제외); `#5` `sites` 및 `sites/slots`
  `start/action`(ARG 기반 Stopped 상태 보강 또는 `00:00-06:00 KST`); `#9` 신규 App Service/
  `restore-*` 슬롯; `#11` VM 및 Azure Arc `runCommands/write`; `#13` `roleDefinitions/write`;
  `#16` `locks/delete`; `#21` Storage `listKeys`, `listAccountSas`, `listServiceSas`,
  `regenerateKey`, `allowSharedKeyAccess=true`; 및 고위험 오퍼레이션 `Failed`/`Denied` 10분 내
  3회 이상 반복 정찰 시도.

### 2부: 주기 실행 및 쿼리 (`fdai.mon.pq-01` .. `pq-03`)

[`infra/modules/observability/mandatory-scheduled-queries/main.tf`](../../../infra/modules/observability/mandatory-scheduled-queries/main.tf)와
읽기 전용(`execution_authority = false`) 옵저버
[`services_rs/core-control-plane/src/mandatory_monitoring_observer/`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/mod.rs)로
구현되며, 3-Lane 스케줄러(`5분`/`15분`/`7일`), Azure Monitor Common Alert Schema Webhook 수신
(`/api/v1/mandatory-monitoring/webhook/azure-alert`), 텔레메트리 침묵 헬스 엔드포인트
(`/api/v1/mandatory-monitoring/health`), PostgreSQL 스냅샷/기준선 영속화를 포함합니다.

- **PQ-01 (Stopped 앱 트래픽/CPU 및 심야 3배/하한선 급증):** 90일 `AzureActivity` 중지 이력과
  ARG 장기 Stopped 앱 목록을 통합해 `AppServiceHTTPLogs`와 `AzureMetrics`(`Requests`, `CpuTime`)를
  함께 감시합니다. 심야 `00:00-06:00 KST` 구간은 15분 버킷(`bin(KstTime, 15m)`)으로 정규화해
  최근 14일 동시간대 15분 평균과 비교하며, 기준선 `0` 앱을 위한 절대 하한선(`10 MiB` BytesSent,
  `30초` CpuTime, `20` AppConnections)과 미세 트래픽 오탐 방지 하한선(`1 KiB`, `1초`, `5` 연결)을
  함께 적용합니다.
- **PQ-02 (구성 및 네트워크 드리프트):** 영속화된 연속 Azure Resource Graph(ARG) 스냅샷을 비교해
  `restore-*` 또는 미승인 슬롯, `Microsoft.Web/serverFarms` 신규 위임 서브넷, SCM/FTP Basic
  Auth `false -> true` 전환, 인바운드 NSG/SQL/PostgreSQL/MySQL 인터넷 개방 규칙, 신규 Public IP,
  PaaS `publicNetworkAccess=Enabled`를 탐지하고 비-CI 호출자는 우선순위를 상(High)으로 상향합니다.
- **PQ-03 (비-CI 배포, 주간 설정 이탈, 선택적 Kudu 프로브):** `AppServiceAuditLogs`
  (`OneDeploy`/`ZipDeploy`/`Kudu`/`FTP`/`WebDeploy`) 및 ARM 확장/소스제어 쓰기(`pq-03a`)로
  비-CI 배포를 탐지하고, ARG가 `appSettings`를 반환하지 않는 제약을 보완하기 위해 Read-Only ARM
  `POST .../config/appsettings/list`로 시크릿 본문을 즉시 폐기하면서 `WEBSITE_RUN_FROM_PACKAGE != 1`
  불리언 여부만 주 1회 목록화합니다. 선택 항목(`enable_kudu_artifact_probe = false` 기본값) 활성화
  시 Linux/Windows 경로를 구분해 HTTPS `.scm.azurewebsites.net` + Entra Bearer 전용으로 `.py`/`.ps1`/
  `.sh` 파일, `^i[0-9a-z]{5}\b` 파일명(정상 웹 단어 오탐 가드 및 대소문자 옵션 지원), 미승인
  WebJobs, 정확한 프로세스명 기반 `python`/`bash`/`sh`/`powershell`/`curl`/`wget`/`nc`/`ncat`/
  `socat` 프로세스, Stopped 앱 신규 trace를 점검합니다.

### 3부: ID, 네트워크, 비용, Defender 통제 (`fdai.mon.ex-01` .. `ex-11`)

- **ID (`ex-01`, `ex-02`, `ex-07`, `ex-08`):** `SigninLogs`, `AADNonInteractiveUserSignInLogs`
  (모바일 듀얼스택 오탐 방지 임계 상향), 활성 `AADUserRiskEvents`(`dismissed`/`remediated` 및
  정상 MFA 프롬프트 코드 제외)를 통합 평가하고, MFA 없는 단일 인증 성공 예외(정상 OS 브로커 앱
  제외), Break-Glass 비상 계정 로그인, 조건부 액세스(CA) 정책 변경/삭제를 탐지합니다. 서비스
  주체는 자격 증명, OIDC Federated Identity Credential, 소유자, 위임 권한 부여, 앱 역할 할당을
  정밀 추적(단순 메타데이터 수정 제외)하며 `AADServicePrincipalSignInLogs`와
  `AADManagedIdentitySignInLogs`의 14일 기준선 외 IP 및 워밍업 기간 외부 IPv4 SP 로그인을 감시합니다.
- **시크릿 및 AI (`ex-03`, `ex-09`, `ex-10`):** `listKeys`/SAS/regenerateKey 호출을 10분 내 반복,
  14일 기준선 신규 IP, 60분 내 1-hop(호출자) 및 2-hop(`target_principal_id`/`caller_object_id`)
  `roleAssignments/write`와 상관 분석합니다. Key Vault는 `SecretGet`/`SecretList`/`KeySign`/
  `KeyDecrypt`/`KeyGet`/`CertificateGet`/`SecretBackup`/`KeyBackup`과 서비스 호출자 허용 목록을
  지원하며, AOAI는 `ProcessedPromptTokens`, `GeneratedTokens`, `AzureOpenAIRequests` 동적 메트릭
  알람과 401/429 급증, 신규 IP(`0.0.0.0`/`::` 마스킹 제외), Private Endpoint 호출자 OID를 추적합니다.
- **인터넷 방향 통신 가시성 (`ex-04`):** `AZFWApplicationRule`, `AZFWDnsQuery`, 공백-파이프
  정규화(`parse_ipv4(DestIp)` + CIDR 허용 목록) `NTANetAnalytics`, NAT Gateway `ByteCount` 메트릭,
  App Service `vnetRouteAllEnabled` 감사를 결합합니다.
- **고위험 실시간 알림 (`ex-05`):**
  [`infra/modules/observability/monitoring/main.tf`](../../../infra/modules/observability/monitoring/main.tf)의
  전용 `security_critical` Action Group을 통해 Teams Webhook + SMS + FDAI Ingress Webhook으로
  실시간 발송합니다.
- **단시간 고비용 알람 및 통제형 차단 (`ex-06`):**
  [`infra/modules/observability/cost-spike-containment-runbook/`](../../../infra/modules/observability/cost-spike-containment-runbook/main.tf)의
  5분 주기 `ProcessedPromptTokens`, `GeneratedTokens`, App Service Plan `CpuPercentage`,
  Log Analytics 일일 과금 `Usage`, 구독 예산 알람(`budget_start_date` 미지정 시 배포 월 자동 기본값 및
  `ignore_changes` 적용)을 FDAI RiskGate 평가기
  ([`cost_containment_runbook.rs`](../../../crates/core/fdai-domain-core/src/subscription_security_shield/mandatory_monitoring/cost_containment_runbook.rs))와
  연동합니다. PowerShell 7.2 런북은 기본 내장 `Az.Accounts`의 `Invoke-AzRestMethod`만 사용하여 외부 모듈
  의존성 없이 동작하며, `scale_aoai_deployment_to_zero`에서 기존 AOAI 배포 속성(`raiPolicyName`,
  `versionUpgradeOption`, `dynamicThrottlingEnabled`)을 보존한 채 `MinSafeCapacity >= 1`(Azure ARM
  `Capacity = 0` 거부 준수)로 축소하고, `stop_app_service`, `disable_non_essential_workload`,
  `disable_aoai_public_access`, `scale_aoai_deployment_to_zero` 4개 액션과 삭제 금지 최소 권한 Custom RBAC
  (`not_actions = ["*/delete"]`), 분리된 Webhook/`DSCAndHybridWorker` Private Endpoint 및
  `privatelink.azure-automation.net` Private DNS를 지원합니다.
  알람이 파괴적 변경을 직접 실행하지 않으며 사람 승인 또는 A3-E 권한, 승인자/실행 주체 분리,
  7대 안전장치를 모두 충족할 때만 런북을 실행합니다.
- **Defender for Cloud 플랜 (`ex-11`):**
  [`infra/modules/security/defender-for-cloud/main.tf`](../../../infra/modules/security/defender-for-cloud/main.tf)에서
  `Arm`(`PerSubscription`), `StorageAccounts`(`DefenderForStorageV2`), `KeyVaults`와 비용 확인 토글
  (`enable_defender_appservices_plan`, `enable_defender_ai_plan`), High/Medium 경보 Continuous Export
  (`azurerm_security_center_automation`)를 관리합니다.

## 오탐(FP), 미탐(FN), 과탐(노이즈) 방지 통제

- **오탐(FP) 방지:** `pq-01b` 15분 버킷 정규화 및 최소 신호 하한선; NSG 인바운드 전용 필터;
  `pq-03` 주간 `appsettings/list` 스캔용 `allowed_observer_principals` 자가 경보 제외; `al-08`/
  `al-10` PIP/`al-14` write의 정상 CI/CD 반영 필터링; `NTANetAnalytics` `parse_ipv4` 검증;
  `ex-01`/`ex-02` 정상 OS 브로커 및 `dismissed` 위험 제외; `ex-07` 정밀 감사 오퍼레이션 한정;
  `ex-10` Private Link `0.0.0.0`/`::` 마스킹 처리.
- **미탐(FN) 방지:** `pq-01b` 무트래픽 기준선 `0` 절대 하한선; `pq-01a` Stopped 앱 CPU 및 ARG
  장기 중지 앱 보강; 정책 맵 대소문자 비구분 조회; App Service 슬롯 6종, 탐지 회피 5군, VM 확장/
  VMSS/Arc, Storage SAS/SharedKey, SQL 광역 IPv4 CIDR 범위 계산, NSG 복수 `sourceAddressPrefixes`
  및 `/8` CIDR 검사, 2-hop `target_principal_id` RBAC 상관, OIDC Federated Identity Credential,
  24시간 텔레메트리 침묵 `abstained` 워치독.
- **과탐(노이즈) 방지:** 모든 Scheduled Query Rule의 상태 기반 `auto_mitigation_enabled = true`,
  문맥 필터 상 이벤트의 전용 웹훅 필터 Action Group(`fdai_webhook_only`) 사전 필터링, 비종결 ARM
  상태(`Started`/`Accepted`) 중복 집계 제거, `dedup_window_ms`(기본 10분) 내 동일
  `(control_id, status, target_resource, actor)` 결정론적 병합 및 중복 건수 기록.

예시: `AOAI GeneratedTokens > 250k/15m -> EX-06 메트릭 알람 -> FDAI RiskGate(A3-E + DeploymentName + 7대 안전장치 + 실행 주체 분리 검증) -> DryRun=false Automation Runbook -> 독립 사후 검증 및 2단계 감사`.

## 정책 의존 비동작 가시화 및 운영 준비도(Readiness)

텔레메트리가 관측되지 않은 통제는 거짓 정상(`Compliant`)으로 표시되지 않고 `unobserved`로 기록됩니다.
Control Plane(`/api/v1/mandatory-monitoring/readiness`, `/api/v1/mandatory-monitoring/health`)과
Console BFF(`/api/v1/operations/mandatory-monitoring-readiness`, 운영 콘솔 `detection-readiness`
패널에 직접 표시)는 `false_healthy_blocked = true`와 함께 35개 통제별 `operational_state`
(`active`, `active_with_caveats`, `warming_up`, `needs_configuration`,
`degraded_telemetry_silence`, `disabled_by_policy`, `unobserved`), `overall_status`(`Blocker` 권고가
존재할 때 거짓 정상을 차단하는 `blocked_by_configuration` 포함), 한영 `policy_advisories` 및 35개 전 통제의
한영 Azure 선행 조건을 노출합니다. PostgreSQL 연동 시(잘못된 DSN은 `pg_persistence_error` / `degraded_persistence`로
명시) 옵저버가 `azure_log_observer`의 실시간 활성 테이블 건수 및 조회 오류(`state_kv`
`observation-campaign:source:logs`, 30분 스냅샷을 24시간 침묵으로 오판하지 않음)를 자동 동기화하며, 스케줄러
활성화 후 주기 번들이 아직 도착하지 않은 경우 `collector_feed_unobserved` 경고를 명시합니다. 주기 ARG 쿼리는
하위 `basicPublishingCredentialsPolicies` 리소스(`ARG_BASIC_AUTH_POLICIES_KQL`)를 직접 조회해 SCM/FTP
Basic Auth 상태를 정확히 반영하며, `/evaluate`는 주기 간 롤링 ARM 이력을 상관 분석하고 `al-05` Stopped 상태를
보강하며, 웹훅은 `Resolved` 알람을 최상단에서 차단하고 Defender(`Security` -> `ex-11`) 및 예산
(`Cost Management` -> `ex-06`) 알람을 누락 없이 라우팅합니다. 루트 Terraform 출력
`mandatory_35_monitoring_readiness_warnings`는 `terraform plan`/`apply` 시점에 미설정 항목을 즉시 경고하고,
`mandatory_monitoring_core_service_config` 출력이 모든 정책 허용 목록을 포함해 독립 HTTP `core-control-plane`
서비스 스택(`infra/services/core-control-plane`, Key Vault 기반 `FDAI_MANDATORY_WEBHOOK_TOKEN` 포함)과
연결됩니다. Azure Policy DINE은 App Service 배포 슬롯(`DineAppServiceSlotDiagnostics`)과 Function App
전용 정책(`DineFunctionAppDiagnostics`, 미지원 WebApp 카테고리 `BadRequest` 방지)을 포함한 6개 대상을 모두
포괄하며, 모든 DINE `existenceCondition`이 최소 1개 이상의 활성 로그 카테고리
(`Microsoft.Insights/diagnosticSettings/logs[*].enabled == true`)를 검증하여 메트릭 전용 진단 설정의
우회를 차단합니다. Scheduled Query Rules v2는 `skip_query_validation = true`, 빈 배열 `mv-apply` 행 소실
방지(`ex-03`, `ex-04`), 희소 `AzureDiagnostics` `guid`/문자열 컬럼의 `tostring(column_ifexists(...))` 안전
변환, `ex-08` 전용 `azure_internal_ip_cidrs` 분리, 기준선 쿼리의 `query_time_range_override = "P2D"`
(Azure Monitor 48시간 상한) 정렬, 그리고 테넌트 루트 권한 상승용 `al-12-elevate-access-audit`(`AuditLogs`)
이중 탐지를 적용합니다. Defender Continuous Export는 `High` OR `Medium` 분리 `rule_set`을 사용하며,
Azure Monitor Action Group 웹훅은 HTTPS `?code=`/`?token=` 또는 Entra `aad_auth`로 인증합니다.

| 정책 / 환경 조건 | 영향 통제 | 미충족 시 동작 영향 | 사용자 인지 및 조치 방법 |
|---|---|---|---|
| `FDAI_MANDATORY_MONITORING_ENABLED=false` 또는 `FDAI_MANDATORY_SCHEDULER_ENABLED=false` | 전체 35개 / 주기 레인 | 옵저버 또는 3-Lane 스케줄러 비활성화(수동 `/evaluate` 또는 웹훅만 동작) | `/readiness` 및 `/health`에 `disabled_by_policy` 또는 `background_scheduler_disabled_by_policy` 표시 |
| `FDAI_MANDATORY_POLICY_PATH` / `FDAI_MANDATORY_POLICY_JSON` 읽기/파싱 실패 | 전체 35개 | 빈 기본 정책으로 폴백 | `/readiness` 및 `/health`에 `policy_load_failed` 블로커와 원인 오류를 표시하고 35개 통제를 모두 `needs_policy_configuration`으로 승격 |
| `enable_kudu_artifact_probe=false`(Opt-in 기본값) 또는 Private SCM | `pq-03` (3) | 신규 `.py`/`.ps1`/`.sh`, `^i[0-9a-z]{5}\b`, WebJobs, 실행 프로세스, Stopped trace 미점검 | `kudu_artifact_probe_disabled_by_policy` 경고 상시 표시(활성화 시 `approved_webjobs` 미설정 안내 및 Entra Bearer SCM 경로 필요) |
| `Microsoft.Web/sites/config/list/action` RBAC 미부여 | `pq-03` (2) | 주간 `WEBSITE_RUN_FROM_PACKAGE != 1` 점검이 ARM `appsettings/list` 조회 불가 | `pq-03` 외부 선행 조건에 표시(최소 권한 부여 및 `allowed_observer_principals` 등록) |
| 허용 목록 비어 있음(`cicd_principals`, `allowed_key_callers`, `allowed_rbac_callers`, `approved_ai_*`, `allowed_egress_*`) | `al-01..21`, `pq-02`, `pq-03`, `ex-03`, `ex-04` | 정상 CI/CD 또는 운영자 작업에서 오탐 발생 | `/readiness`가 `needs_configuration`으로 표시, Terraform 출력이 누락 변수 경고 |
| Azure Monitor Log Alerts v2 `P2D`(48시간) 상한 또는 14일 기준선 비어 있음 | `al-04`, `al-19`, `pq-01`, `ex-03`, `ex-08`, `ex-09`, `ex-10` | 네이티브 Azure Monitor KQL 알람은 48시간 기준선(`P2D` 최대)으로 동작하며, 완전한 14일 기준선과 48시간 초과 정지 앱 추적은 FDAI PostgreSQL 옵저버 또는 Microsoft Sentinel(`P14D`) 필요 | `prereq_azure_monitor_log_alert_p2d_limit`, `baseline_warmup` 권고 및 `warming_up` 상태로 표시 |
| Entra ID P2 라이선스 또는 테넌트 수준 Entra 진단 설정 미연동 | `al-12`, `ex-01`, `ex-02`, `ex-07`, `ex-08` | `AADUserRiskEvents`, `SigninLogs`, `AuditLogs`(테넌트 루트 `elevateAccess` 포함), SP/MI 로그인 테이블 공백(구독 Policy 배포 불가) | 24시간 침묵 시 `degraded_telemetry_silence` 표시, `/readiness` 및 Terraform 출력에 테넌트 선행 조건 경고 |
| Entra 조건부 액세스(CA) MFA 정책 미적용 | `ex-02` | MFA 없는 로그인은 탐지되나 사전 차단은 미동작 | `ex-02` 외부 선행 조건에 명시 |
| 기존 리소스 Azure Policy DINE Remediation Task 미실행 (6개 정책) | `pq-01`, `pq-03`, `ex-09`, `ex-10` | DINE은 신규 리소스에만 자동 적용되므로 기존 리소스 로그 누락 | DINE MI에 `Monitoring Contributor` + `Log Analytics Contributor` 자동 부여 후 6개 정책(Activity Log, App Service, 슬롯, Function App, Key Vault, AOAI) Remediation 1회 실행 |
| Azure Firewall 진단 로그 / VNet Flow Logs(`NTANetAnalytics`) 미활성 | `ex-04` | 아웃바운드 통신 테이블 공백(`AZFW*`, 레거시 `AzureDiagnostics`, `NTANetAnalytics`) | 24시간 침묵 워치독 및 `prereq_network_egress_telemetry` 경고 표시 |
| Defender 비용 Opt-in 플랜(`AppServices`, `AI`) 또는 Continuous Export 비활성 | `ex-11`, `al-17` | Defender 기본 탐지 및 `SecurityAlert` KQL 알람(`ex-11-defender-high-medium-alerts`) 미동작 | Terraform `mandatory_35_monitoring_readiness_warnings` 및 `/readiness`에 표시 |
| `EX-06` Shadow/DryRun, `enable_mandatory_cost_runbook_rbac=false`, 폐쇄망 Automation PE/DNS, 또는 비용 데이터 지연 | `ex-06` | RiskGate 승인, 최소 권한 RBAC, 분리된 Webhook/`DSCAndHybridWorker` PE(`privatelink.azure-automation.net`) 또는 Hybrid Worker 구성 전까지 DryRun만 수행, 비용 데이터는 수 시간 지연 | Terraform 출력 및 `/readiness`에 표시, 즉각 탐지는 5분 사용량 메트릭 활용 |
| `mandatory_policy_enforcement_mode = "Audit"`(`"Deny"` 미전환) | `al-08`, `al-10`, `al-18`, `ex-04` | Azure Policy가 위반 기록만 남기고 리소스 생성을 차단하지 않음(`GuardWebAppVnetRouteAll`의 `"Deny"` 전환 시 VNet 미통합 사이트 생성도 차단됨) | Terraform 출력에 표시, 안정화 후 `"Deny"` 전환 |
| `FDAI_DATABASE_URL`/`FDAI_STATE_STORE_DSN` 미설정·잘못된 DSN 또는 양쪽 웹훅 인증 경로 모두 미설정 | `al-05`, `pq-01`, `pq-02`, `al-01..20` | 재시작 시 ARG 스냅샷/기준선 초기화, 잘못된 PG DSN 시 영속성 저하, `FDAI_MANDATORY_WEBHOOK_TOKEN`과 Entra `OperatorAuthenticator` JWT가 모두 미설정이면 웹훅이 HTTP `503`으로 거부됨 | 라이브 옵저버의 웹훅 인증 부재는 `/readiness` 및 Console UI에서 `Blocker`(`overall_status = blocked_by_configuration`)로 승격 표시, `mandatory_monitoring_core_service_config`를 `infra/services/core-control-plane`에 배선 |
| Azure 구독당 Activity Log Alert 하드 한도(최대 100개) | `al-01..21` | 기본 배포가 56개를 사용하므로 기존 Activity Log Alert가 45개 이상인 구독에서는 `terraform apply` 시 `QuotaExceeded` 오류 발생(증설 불가) | `/readiness`의 `prereq_activity_log_100_rule_quota` 및 Terraform `mandatory_35_monitoring_readiness_warnings`에 표시; 적용 전 기존 규칙 수 `< 45` 확인 |

## 다중 구독 일괄 배포 패턴

다중 구독 Landing Zone 환경에서는 `mandatory_monitoring_baseline` Azure Policy 이니셔티브를
Management Group 범위에 할당(`mandatory_policy_enforcement_mode = "Audit"`으로 시작해 안정화 후
`"Deny"` 전환)하고, 각 워크로드 구독에 `mandatory-activity-log-alerts`를 중앙 보안 Log Analytics
워크스페이스 및 FDAI Action Group에 연결해 배포한 뒤, Hub Control Plane 옵저버에 대상 구독을
등록합니다.

## 관련 문서

| 자세히 볼 주제 | 문서 |
|---|---|
| 핵심 탐지 루프 및 Finding 계약 | [observability-and-detection-ko.md](observability-and-detection-ko.md) |
| 준실시간 Azure 수집 경로 | [near-real-time-detection-paths-ko.md](near-real-time-detection-paths-ko.md) |
| 규칙 거버넌스 및 예외 등급 | [rule-governance-ko.md](rule-governance-ko.md) |
| FDAI 헌법 및 7대 안전장치 | [fdai-constitution-ko.md](../architecture/fdai-constitution-ko.md) |
