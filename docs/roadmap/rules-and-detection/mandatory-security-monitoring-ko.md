---
title: 필수 35개 보안 관제 기준
translation_of: mandatory-security-monitoring.md
translation_source_sha: 855628724203d0a7e3eb21ff821171fe5cb27e10
translation_revised: 2026-12-23
---
# 필수 35개 보안 관제 기준

이 문서는 실시간 Activity Log 알람, 주기 실행 및 드리프트 쿼리, 확장 ID/네트워크/비용/Defender
for Cloud 통제를 아우르는 FDAI 필수 35개 Azure 보안 관제 기준을 정의합니다. 모든 통제는
결정론적 우선(T0)으로 동작하며 고객 비종속 원칙을 유지하고, 상태 변경 작업은 사람 승인 또는
명시적 상시 권한(A3-E)을 검증하는 FDAI RiskGate를 통해서만 실행됩니다.

> **적용 범위:** 구현 대상은 Azure입니다. 모든 허용 목록(CI/CD 서비스 주체, 승인 구독/리전,
> AOAI 모델 및 용량 상한, 아웃바운드 허용 도메인, Teams/SMS 수신자)은 외부 설정 또는 Terraform
> 변수로 주입하며 저장소에 커밋하지 않습니다.

## 설계 한눈에 보기

Azure 네이티브 Activity Log Alert는 무예외 고위험 작업에 대해 2분 이내 푸시 알림을 제공하고,
Log Analytics Scheduled Query Rules와 FDAI Pure-Rust
`subscription_security_shield::mandatory_monitoring` 엔진은 문맥 및 상태 조건(허용 호출자,
KST 심야 `00:00-06:00`, 10분 슬라이딩 반복, 최초 관측 IP, 직전 RBAC 역할 할당 상관, 14일
동시간대 동적 기준선)을 결정론적으로 평가합니다. 35개 항목은 단일 기준(SSOT) 카탈로그인
[`rule-catalog/subscription-security/mandatory-35-controls.json`](../../../rule-catalog/subscription-security/mandatory-35-controls.json)과
1:1로 매핑됩니다.

```mermaid
flowchart LR
    AL["Azure Activity Log (21개 이벤트)"] --> ALA["Activity Log Alerts (IaC / Policy DINE)"]
    LA["Log Analytics + Metrics + ARG"] --> SQR["Scheduled Queries v2 + 동적 메트릭 알람"]
    ALA -->|"무예외 상(6건)"| AG_CRIT["Action Group: Teams + SMS + Webhook"]
    ALA -->|"문맥 필터 상/중"| OBS["FDAI Core Control Plane 옵저버"]
    SQR --> OBS
    OBS --> ENG["Pure-Rust 필수 35개 탐지 엔진 (T0)"]
    ENG --> GATE["Finding -> RiskGate (Shadow / 사람 승인 / A3-E)"]
    GATE --> AG_CRIT
    GATE --> RUN["EX-06 통제형 고비용 차단 런북"]
```

## 관제 항목군 (필수 35개 통제)

### 1부: 구독별 Activity Log 알람 (`fdai.mon.al-01` .. `al-21`)

[`infra/modules/security/mandatory-activity-log-alerts/`](../../../infra/modules/security/mandatory-activity-log-alerts/main.tf)를
통해 구독 단위로 일괄 배포하며,
[`infra/modules/governance/azure-policy/main.tf`](../../../infra/modules/governance/azure-policy/main.tf)의
구독 Activity Log `DeployIfNotExists` 정책 이니셔티브로 중앙 수집을 강제합니다.

- **무예외 상(Teams + SMS + FDAI Webhook 즉시 직발송):** `#7` VM `runCommand/action`,
  `#12` `elevateAccess/action`, `#14` `diagnosticSettings/delete`, `#15`
  `policyAssignments/delete`, `#17` Defender `pricings/write`(`Free` 전환), `#18` App Service
  `basicPublishingCredentialsPolicies/write`(`allow=true` 전환).
- **문맥 필터 상(FDAI 필터링 후 SMS 발송, 직발송 토글 제공):** `#1` `publishxml`, `#2`
  `listpublishingcredentials`, `#4` Function `host/listkeys`, `#6` `roleAssignments/write`(소유자/기여자
  또는 KST 주간 허용 호출자 외), `#8` AOAI/Cognitive 생성(미승인 구독/리전), `#10` NSG/SQL
  방화벽 인터넷 개방 규칙 및 Public IP 생성, `#19` AOAI `listKeys`/`regenerateKey`, `#20` 미승인
  AOAI 모델/용량 배포.
- **중(Teams + FDAI Webhook):** `#3` `config/list`, `#5` `sites/start`(Stopped 앱 또는 00:00-06:00
  KST), `#9` 신규 App Service/`restore-*` 슬롯, `#11` `runCommands/write`, `#13`
  `roleDefinitions/write`, `#16` `locks/delete`, `#21` Storage `listKeys`.

### 2부: 주기 실행 및 쿼리 (`fdai.mon.pq-01` .. `pq-03`)

[`infra/modules/observability/mandatory-scheduled-queries/main.tf`](../../../infra/modules/observability/mandatory-scheduled-queries/main.tf)와
읽기 전용(`execution_authority = false`) 옵저버
[`services_rs/core-control-plane/src/mandatory_monitoring_observer/`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/mod.rs)로
구현됩니다.

- **PQ-01 (Stopped 앱 트래픽 및 심야 3배 급증):** Stopped 상태 App Service 및 배포/스테이징
  슬롯에서 HTTP 요청이 1건 이상 발생하면 즉시 경보하고, `00:00-06:00 KST` 구간의 `BytesSent`,
  `CpuTime`, `AppConnections`가 최근 14일 동시간대 평균의 `3.0배` 이상이면 경보합니다. 14일
  기준선 미만 구간은 `abstained`로 기록합니다.
- **PQ-02 (구성 및 네트워크 드리프트):** 연속된 Azure Resource Graph(ARG) 스냅샷을 비교해
  `restore-*` 또는 미승인 슬롯, `Microsoft.Web/serverFarms` 신규 위임 서브넷, SCM/FTP Basic
  Auth `false -> true` 전환, NSG/SQL 방화벽 인터넷 개방 규칙(SQL `0.0.0.0-255.255.255.255` 포함),
  신규 Public IP를 탐지합니다. Activity Log 호출자가 승인된 CI/CD 서비스 주체가 아니면 우선순위를
  상(High)으로 상향합니다.
- **PQ-03 (비-CI 배포, 주간 설정 이탈, 선택적 Kudu 프로브):** 비-CI zip/Kudu/VFS 배포를 탐지하고,
  매주 `WEBSITE_RUN_FROM_PACKAGE != 1` 또는 SCM Basic Auth 활성 앱을 목록화합니다. 선택 항목
  (`enable_kudu_artifact_probe = false` 기본값) 활성화 시 HTTPS `.scm.azurewebsites.net` + Entra
  Bearer 토큰 전용(Basic Auth 금지, 파일 본문 미수집)으로 신규 `.py`/`.ps1`/`.sh` 파일, 정규식
  `^i[0-9a-z]{5}\b` 파일명, 미승인 WebJobs, `python`/`bash`/`powershell` 실행 프로세스, Stopped 앱
  신규 trace를 점검합니다.

### 3부: ID, 네트워크, 비용, Defender 통제 (`fdai.mon.ex-01` .. `ex-11`)

- **ID (`ex-01`, `ex-02`, `ex-07`, `ex-08`):** Entra 로그인 이상(다지역/다수 IP, 실패 후 성공,
  불가능한 이동), MFA 없는 단일 인증 성공 예외, 서비스 주체 자격 증명/소유자/앱 동의 변경,
  14일 기준선 외 신규 IP 서비스 주체 로그인(기준선 수집 중 `abstained`).
- **시크릿 및 AI (`ex-03`, `ex-09`, `ex-10`):** 10분 내 반복 또는 60분 내 `roleAssignments/write`
  직후 `listKeys` 상관 조회, Key Vault 새 호출자 및 대량 비밀 조회, AOAI 동적 토큰/요청 급증 및
  HTTP 401/429 급증과 신규 IP 접속.
- **인터넷 방향 통신 가시성 (`ex-04`):** Azure Firewall 로그(FQDN 허용 목록 대조)와 VNet Flow
  Logs / Traffic Analytics(대용량 외부 전송)를 주력으로 하고, App Service `vnetRouteAllEnabled`
  드리프트 감사, DNS Analytics, NAT Gateway 메트릭을 보조 수단으로 연계합니다.
- **고위험 실시간 알림 (`ex-05`):**
  [`infra/modules/observability/monitoring/main.tf`](../../../infra/modules/observability/monitoring/main.tf)의
  전용 `security_critical` Action Group을 통해 Teams Webhook + SMS + FDAI Ingress Webhook으로
  실시간 발송합니다.
- **단시간 고비용 알람 및 통제형 차단 (`ex-06`):**
  [`infra/modules/observability/cost-spike-containment-runbook/`](../../../infra/modules/observability/cost-spike-containment-runbook/main.tf)의
  5분 주기 사용량 메트릭 알람 및 예산 알람을 FDAI RiskGate 평가기
  ([`cost_containment_runbook.rs`](../../../crates/core/fdai-domain-core/src/subscription_security_shield/mandatory_monitoring/cost_containment_runbook.rs))와
  연동합니다. 알람이 파괴적 변경을 직접 실행하지 않으며, 사람 승인 또는 상시 A3-E 권한, 승인자와
  실행 주체 분리, 7대 안전장치(중지 조건, 검증된 롤백, 영향 반경 상한 `<= 5`, Dry-run 통과,
  논리 대상 잠금, 멱등성 키, 2단계 감사)를 모두 충족할 때만 런북을 실행합니다.
- **Defender for Cloud 플랜 (`ex-11`):**
  [`infra/modules/security/defender-for-cloud/main.tf`](../../../infra/modules/security/defender-for-cloud/main.tf)에서
  `Arm`, `StorageAccounts`, `KeyVaults`와 함께 비용 확인 토글(`enable_defender_appservices_plan`,
  `enable_defender_ai_plan`)을 통해 `AppServices` 및 `AI` 플랜을 관리합니다.

예시: `AOAI ProcessedPromptTokens > 500k/15m -> EX-06 메트릭 알람 -> FDAI RiskGate(A3-E + 7대 안전장치 + 실행 주체 분리 검증) -> DryRun=false Automation Runbook -> 독립 사후 검증 및 2단계 감사`.

## 관련 문서

| 자세히 볼 주제 | 문서 |
|---|---|
| 핵심 탐지 루프 및 Finding 계약 | [observability-and-detection-ko.md](observability-and-detection-ko.md) |
| 준실시간 Azure 수집 경로 | [near-real-time-detection-paths-ko.md](near-real-time-detection-paths-ko.md) |
| 규칙 거버넌스 및 예외 등급 | [rule-governance-ko.md](rule-governance-ko.md) |
| FDAI 헌법 및 7대 안전장치 | [fdai-constitution-ko.md](../architecture/fdai-constitution-ko.md) |
