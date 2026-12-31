---
title: 필수 보안 관제 기준
translation_of: mandatory-security-monitoring.md
translation_source_sha: 447074185085e035102434e9356bf3354972fed9
translation_revised: 2026-12-31
---
# 필수 보안 관제 기준

이 문서는 실시간 Activity Log 알람, 주기 실행 및 설정 점검 쿼리, 확장 ID/네트워크/비용/Defender
for Cloud 통제를 아우르는 FDAI 필수 Azure 보안 관제 기준(기본 35개 + 확장 15개 통제)을 정의합니다. 모든 통제는
규칙 우선(T0)으로 동작하며 고객 비종속 원칙을 유지하고, 상태 변경 작업은 사람 승인 또는
명시적 상시 권한(A3-E)을 검증하는 FDAI RiskGate를 통해서만 실행됩니다.

> **적용 범위:** 구현 대상은 Azure입니다. 모든 허용 목록(CI/CD 서비스 주체, 승인 구독/리전,
> AOAI 모델 및 용량 상한, 아웃바운드 허용 도메인/CIDR, Break-Glass 계정, Teams/SMS 수신자)은
> 콘솔에서 소유자가 정하거나 외부 설정 또는 Terraform 변수로 주입하며 저장소에 커밋하지 않습니다.

## 설계 한눈에 보기

Azure 네이티브 Activity Log Alert는 무예외 고위험 작업(슬롯, VM 확장/VMSS/Arc, 탐지 회피 삭제
포함)에 대해 2분 이내 푸시 알림을 제공하고, Log Analytics Scheduled Query Rules와 FDAI Pure-Rust
`subscription_security_shield::mandatory_monitoring` 엔진은 문맥 및 상태 조건(허용 호출자,
KST 심야 `00:00-06:00`, 10분 슬라이딩 반복, `Failed`/`Denied` 반복 정찰, 최초 관측 IP,
1-hop 및 2-hop 직전 RBAC 역할 할당 상관, 14일 동시간대 15분 정규화 동적 기준선 및 무트래픽
절대 하한선, 텔레메트리 침묵 `abstained` 헬스체크, 과탐 방지 중복 제거)을 정해진 규칙대로 평가합니다.
모든 항목은 단일 기준(SSOT) 카탈로그인
[`rule-catalog/subscription-security/mandatory-controls.json`](../../../rule-catalog/subscription-security/mandatory-controls.json)과
1:1로 매핑되며 루트 [`infra/main.tf`](../../../infra/main.tf)의 선택 토글
`enable_mandatory_35_monitoring`으로 연결됩니다.

![설계 한눈에 보기. 주요 단계는 Azure Activity Log (32개 통제 / 114개 오퍼레이션), Activity Log Alerts (IaC / Policy DINE), Log Analytics + Metrics + ARG, Scheduled Queries v2 + 동적 메트릭 알람, Action Group: Teams + SMS + Webhook, FDAI Common Alert Schema Webhook + 보강기, FDAI Core Control Plane 옵저버 (3-Lane + PG 저장소), Pure-Rust 필수 탐지 엔진 + 중복 제거 (T0), Finding -> RiskGate (Shadow / 사람 승인 / A3-E), EX-06 통제형 고비용 차단 런북입니다.](../../diagrams/generated/fdai-roadmap-rules-and-detection-mandatory-security-monitoring-01.ko.svg)

## 관제 항목군 (기본 35개 + 확장 15개 통제)

### 1부: 구독별 Activity Log 알람 (`fdai.mon.al-01` .. `al-21`)

[`infra/modules/security/mandatory-activity-log-alerts/`](../../../infra/modules/security/mandatory-activity-log-alerts/main.tf)를
통해 구독 단위로 일괄 배포하며,
[`infra/modules/governance/azure-policy/main.tf`](../../../infra/modules/governance/azure-policy/main.tf)의
구독 Activity Log 및 리소스별 진단 설정(App Service, App Service 슬롯, Key Vault, Cognitive Services/AOAI)
`DeployIfNotExists` 정책 이니셔티브와 `Audit`/`Deny` 전환 토글로 중앙 수집 및 예방 통제를 강제합니다.

- **무예외 상(Teams + SMS + FDAI Webhook 즉시 직발송):** `#7` VM 및 VMSS
  `runCommand/action`, VM·VMSS·Azure Arc 확장(`extensions/write`); `#12` `elevateAccess/action`; `#14` 모니터링 및
  진단 삭제(`diagnosticSettings/delete`, `activityLogAlerts/delete`,
  `scheduledQueryRules/delete`, `metricAlerts/delete`, `actionGroups/delete`, 알림 처리 규칙
  `actionRules/delete`); `#15` `policyAssignments/delete` 및
  `policyExemptions/write`; `#17` Defender `pricings/write`(`Free` 전환); `#18` App Service 및
  슬롯 `basicPublishingCredentialsPolicies/write`(`allow=true` 전환).
- **문맥 필터 상(FDAI Webhook 필터링 후 SMS 발송, 직발송 토글 제공):** `#1` `sites` 및
  `sites/slots` `publishxml`; `#2` `sites` 및 `sites/slots` `listpublishingcredentials`; `#4`
  Function 및 슬롯 `host/listkeys`/`host/default/listkeys`; `#6` `roleAssignments/write`(Owner,
  Contributor, User Access Administrator, RBAC Administrator, Key Vault Administrator, AOAI
  Contributor, Website Contributor, Storage Key Operator, 커스텀 특권 역할 또는 KST 주간 허용
  호출자 외); `#8` AOAI/Cognitive 생성(미승인 구독/리전); `#10` 인바운드 NSG 규칙 및 전체 NSG
  덮어쓰기(단수/복수 프리픽스, `/8` 이상 광역 CIDR), SQL/PostgreSQL/MySQL/Redis 광역 방화벽 규칙
  (예: `0.0.0.1-255.255.255.254`), 신규 Public IP 생성, PaaS `publicNetworkAccess=Enabled` 및
  `networkAcls.defaultAction=Allow`; `#14` 알람/진단 설정 `write` 변조(정상 CI/CD 반영 제외, 단
  켜진 상태로 알림을 막을 수 있는 알림 처리 규칙은 항상 알림); `#15` `policyAssignments/write`(`DoNotEnforce`
  등 `Default`가 아닌 모드는 상, CI/CD가 아닌 호출자가 `Default`를 유지하거나 모드 값이 없으면 중, CI/CD인데
  모드 값이 없으면 판단 보류);
  `#19` AOAI `listKeys`/`regenerateKey`; `#20` 미승인 AOAI 모델/용량 배포.
- **중(Teams + FDAI Webhook):** `#3` `sites` 및 `sites/slots`의 `config` 및 `appsettings`에 대한 `list`
  (허용된 보안 옵저버의 기존 IP 주간 스캔은 자가 경보 제외); `#5` `sites` 및 `sites/slots`
  `start/action`(ARG 기반 Stopped 상태 보강 또는 `00:00-06:00 KST`); `#9` 신규 App Service/
  `restore-*` 슬롯; `#11` VM, VMSS 인스턴스 및 Azure Arc `runCommands/write`; `#13` `roleDefinitions/write`;
  `#16` `locks/delete`; `#21` Storage `listKeys`, `listAccountSas`, `listServiceSas`,
  `regenerateKey`, `allowSharedKeyAccess=true`; 및 고위험 오퍼레이션 `Failed`/`Denied` 10분 내
  3회 이상 반복 정찰 시도.

### 2부: 주기 실행 및 쿼리 (`fdai.mon.pq-01` .. `pq-03`)

[`infra/modules/observability/mandatory-scheduled-queries/main.tf`](../../../infra/modules/observability/mandatory-scheduled-queries/main.tf)와
읽기 전용(`execution_authority = false`) 옵저버
[`services_rs/core-control-plane/src/mandatory_monitoring_observer/`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/mod.rs)로
구현되며, 3-Lane 스케줄러(`5분`/`15분`/`7일`)와 선택형 1시간 Kudu 레인, Azure Monitor Common Alert Schema Webhook 수신
(`/api/v1/mandatory-monitoring/webhook/azure-alert`), 텔레메트리 침묵 헬스 엔드포인트
(`/api/v1/mandatory-monitoring/health`), PostgreSQL 스냅샷/기준선 영속화를 포함합니다.

- **PQ-01 (Stopped 앱 트래픽/CPU 및 심야 3배/하한선 급증):** `AzureActivity` 중지 이력(네이티브 규칙은 48시간)과
  그 이전에 중지된 앱의 ARG 목록을 통합해 `AppServiceHTTPLogs`와 `AzureMetrics`(`Requests`, `CpuTime`)를
  함께 감시합니다. 심야 `00:00-06:00 KST` 구간은 15분 버킷(`bin(KstTime, 15m)`)으로 정규화해
  최근 14일 동시간대 15분 평균과 비교하며, 기준선 `0` 앱을 위한 절대 하한선(`10 MiB` BytesSent,
  `30초` CpuTime, `20` AppConnections)과 미세 트래픽 오탐 방지 하한선(`1 KiB`, `off_hours_cpu_time_min_signal_ms` 기준 `500 ms` CpuTime, `5` 연결)을
  함께 적용합니다.
- **PQ-02 (구성 및 네트워크 변경):** 영속화된 연속 Azure Resource Graph(ARG) 스냅샷을 비교해
  `restore-*` 또는 미승인 슬롯, `Microsoft.Web/serverFarms` 신규 위임 서브넷, SCM/FTP Basic
  Auth `false -> true` 전환, 인바운드 NSG/SQL/PostgreSQL/MySQL/Redis 인터넷 개방 규칙, 신규 Public IP,
  PaaS `publicNetworkAccess=Enabled`를 탐지합니다. 앞선 거부 규칙이 완전히 막는 NSG 허용 규칙은 그 거부 규칙이
  바뀌기 전까지 열린 것으로 보지 않습니다. ARG는 데이터베이스 방화벽 규칙을 제공하지 않으므로, 공용 접근을 허용하는
  서버마다 규칙을 직접 읽습니다. 규칙이 하나도 없는 Redis 캐시는 열린 것으로 봅니다. 응답하지 않은 서버는 마지막으로
  확인한 규칙을 유지하고, 처음 읽을 때 이미 모든 주소에 열려 있는 데이터베이스는 한 번 알립니다. 네이티브 KQL 라우팅은 호출자 기준으로 분리되어
  `PQ-02`(비-CI/CD 호출자)는 critical Action Group으로, `PQ-02b`(CI/CD 호출자)는 medium 그룹으로 보냅니다.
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
  - *기록 종류별 자료 출처.* 사용자가 직접 한 로그인, 앱이 사용자 대신 한 로그인, 서비스 주체, 관리 ID,
    디렉터리 변경, 위험 기록을 하나씩 따로 정합니다. 하루 안에 Log Analytics 테이블에 기록이 있던 종류는
    거기서 읽고, 나머지는 Microsoft Graph beta에서 읽습니다. 사용자가 직접 한 로그인은 beta가 안 되면
    v1.0으로 내려갑니다. v1.0에는 프로토콜과 MFA 요구 여부가 없으므로 비밀번호 대입 공격은 찾지만,
    `ex-01`과 `ex-02`는 "정상"이 아니라 "판단 보류"로 둡니다. 디렉터리 변경과 위험 기록은 v1.0에 모두 있습니다.
  - *읽는 방법.* 종류마다 읽은 위치를 따로 기억합니다. 새 기록과 한 시간의 겹침만 읽고, 중단 뒤에는 최근
    한 시간을 먼저 읽습니다. Graph 보고서는 10초에 5번만 허용하므로 요청 사이에 2.1초를 둡니다. 토큰 갱신과
    실패한 서비스 주체 로그인은 Graph에서 걸러 받습니다. 기록은 판정 뒤 버리며 저장하거나 온톨로지에
    넣지 않습니다.
  - *볼 수 없는 것은 표시합니다.* `identity_records_not_readable`, `identity_records_without_protocol`,
    `identity_records_from_graph`가 종류, 해당 관제, 해결 방법을 알립니다. 하루 안에 읽히던 종류가
    실패하면 해당 관제를 보류하고, 한 번도 읽히지 않은 종류는 "연결 안 됨"으로 둡니다.
  - *반복 경보 줄이기.* `ex-08`은 요청한 리소스 수와 상관없이 ID와 주소 하나에 한 번 알립니다. 처음 14일
    동안에도 같은 주소는 한 번만 알립니다. 주소가 다섯 개 이상인 페더레이션(OIDC) ID는 주소로 판정하지
    않습니다. 빌드 서버는 실행할 때마다 주소가 바뀌기 때문이며, 새 발급자는 `ex-07`이 알립니다. `ex-07`은
    키가 추가되지 않은 키 기록(Entra가 새 앱마다 남김)과 사용자나 그룹에 앱 사용을 허용한 기록을 제외합니다.
  - *온톨로지는 설명만 하고 판정하지 않습니다.* 계정 관제의 알림에는 온톨로지가 아는 그 계정의 Azure 역할을
    함께 적습니다. 구독 전체나 그보다 넓은 범위에서 권한을 줄 수 있는 역할이면 우선순위를 높음으로 올립니다.
    온톨로지 자료가 없거나 오래되어도 결과를 버리거나 낮추지 않습니다.
- **시크릿 및 AI (`ex-03`, `ex-09`, `ex-10`):** `listKeys`/SAS/regenerateKey 호출을 10분 내 반복,
  14일 기준선 신규 IP, 60분 내 1-hop(호출자) 및 2-hop(`target_principal_id`/`caller_object_id`)
  `roleAssignments/write`와 상관 분석합니다. Key Vault는 `SecretGet`/`SecretList`/`KeySign`/
  `KeyDecrypt`/`KeyGet`/`CertificateGet`/`SecretBackup`/`KeyBackup`과 서비스 호출자 허용 목록을
  지원하며, AOAI는 `ProcessedPromptTokens`, `GeneratedTokens`, `AzureOpenAIRequests` 동적 메트릭
  알람과 401/429 급증, 신규 IP(`0.0.0.0`/`::` 마스킹 제외), Private Endpoint 호출자 OID를 추적합니다.
  - *모든 AI 계정을 측정합니다.* `ex-10`은 Azure Resource Graph에서 찾은 모든 Azure OpenAI와 AI Services
    계정의 플랫폼 메트릭 `TotalTokens`와 `ModelRequests`를 읽으므로 진단 설정이 필요 없습니다. 처음에 15일치를
    읽어 지난날 같은 시간과 바로 비교합니다. 쓰지 않던 계정은 만들어진 때부터 0으로 셉니다.
  - *급증 하나에 알림 하나.* 두 시간 안에 이어지는 급증은 두 배로 늘 때만 다시 알립니다. 15분에 5만 토큰이나
    요청 50건이 안 되면 급증으로 보지 않습니다.
  - *요청 기록이 없으면* 새 호출자나 새 주소를 찾을 수 없습니다. 이때 관제는 `no_ai_request_logs` 이유로
    "판단 보류"에 두고, 급증과 거부된 호출은 그대로 알립니다.
- **인터넷 방향 통신 가시성 (`ex-04`):** `AZFWApplicationRule`, `AZFWDnsQuery`, 공백-파이프
  정규화(`parse_ipv4(DestIp)` + CIDR 허용 목록) `NTANetAnalytics`, NAT Gateway `ByteCount` 메트릭,
  App Service `vnetRouteAllEnabled` 감사를 결합합니다. 로그인, Azure Resource Manager, Microsoft 공용
  이미지 저장소, 로그 조회, 플랫폼 에이전트 주소는 고객이 데이터를 둘 수 없는 곳이므로 주소만으로는
  알리지 않습니다. Terraform은 이 설치가 쓰는 서비스의 전체 주소와 FDAI가 호출하는 Microsoft Graph도
  허용합니다. 그 밖의 스토리지, 앱, Key Vault, 레지스트리 주소는 `mandatory_allowed_egress_domains`에
  추가하지 않는 한 알리며, 전송량 한도를 넘는 통신은 주소와 상관없이 모두 알립니다. `windows.net`처럼
  여러 고객이 함께 쓰는 접미사는 다른 사람의 스토리지까지 허용하므로 추가하지 마세요.
  - *나가는 길마다 따로 판단합니다.* FDAI는 Azure Resource Graph에서 네트워크, 경로 테이블, 흐름 로그를
    읽어 각 네트워크가 바로 나가는지, Azure Firewall이나 다른 회사의 방화벽 또는 장비, 게이트웨이를 지나
    나가는지 보여 줍니다. 허용한 통신의 기록이 하루 안에 들어온 길만 감시 중으로 봅니다. 감시하지 못하는
    길이 하나라도 있으면 `ex-04`는 정상이 아니며, `/readiness`에 `egress_paths_unwatched`와
    `egress_paths`가 나옵니다.
  - *다른 회사의 방화벽*은 제품별 설정이 필요 없습니다. FDAI는 `CommonSecurityLog`(CEF)와 Palo Alto Cloud
    NGFW의 `fluentbit_CL` 테이블을 읽습니다. Palo Alto Networks, Fortinet, Check Point, Cisco, SonicWall,
    Barracuda, Forcepoint가 문서로 밝힌 표현과 심각도 기준을 알고 있으며, 그 밖의 제품도 allow, permit,
    deny처럼 흔한 표현을 쓰면 읽습니다. 허용한 통신은 Azure Firewall의 기록과 똑같이 판단합니다. 막지 않은
    위협은 High, 밖으로 나가다 막힌 위협은 Medium으로 알립니다. 인터넷에서 들어오다 막힌 위협은 알리지
    않습니다.
  - *판단할 수 없는 로그*는 감시 중으로 치지 않습니다. `/readiness`의 `egress_unread_logs`에 제품과 이유가
    나옵니다. 이유는 `syslog`(CEF로 보내지 않음), `no_traffic`(통신 기록이 없음), `unknown_action`(허용과
    차단을 뜻하는 표현을 모름)입니다. 해결할 때까지 `ex-04`는 정상이 아닙니다.
  - *경로 테이블에 없는 경로.* Virtual WAN은 허브 연결, 라우팅 의도, 허브 경로 테이블을 읽으므로 보안 허브의
    방화벽을 알아봅니다. VPN, ExpressRoute, Route Server 게이트웨이에 연결되어 있고 자체 기본 경로가 없는
    네트워크는 바로 나가거나 받은 경로로 나간다고 표시합니다. 받은 경로를 읽으려면 읽기 권한보다 큰 권한이
    필요하기 때문입니다.
  - *Microsoft 소유 주소*는 모든 고객이 함께 씁니다. 이 주소로 많은 데이터를 보내면 알리되, 같은 시간에 내
    스토리지 계정이 비슷한 양을 받았으면 알리지 않습니다. 다른 사람의 스토리지로 보낸 적은 양은 흐름 로그로
    구분할 수 없습니다.
  - *앱*(App Service, Functions, Container Apps, Container Instances)은 흐름 로그가 없으므로 방화벽 로그가
    필요합니다.
  - *Traffic Analytics를 켜지 않은 흐름 로그*는 스토리지 계정에서 바로 읽으므로 분석 요금이 들지 않습니다.
    FDAI에는 그 계정의 Storage Blob Data Reader 역할과 계정까지의 네트워크 경로가 필요합니다. 지난번 이후
    Azure가 덧붙인 부분만 읽고, 주소는 메모리에서 판단합니다. Microsoft 주소 목록은 Azure 서비스 태그에서
    받습니다. 이 목록이 없거나 계정을 읽지 못하면 `ex-04`는 정상이 아니며, 이유에 역할 문제인지 네트워크
    문제인지 나옵니다. Traffic Analytics는 알려진 악성 주소도 표시합니다. Microsoft 밖의 주소는 허용하지
    않은 것을 모두 알리므로 이 표시가 없어도 됩니다. Microsoft 주소 범위 안의 악성 주소는 많은 데이터를
    보냈을 때만 알립니다. 이 방식은 만든 기록으로 시험했으며, Azure의 실제 스토리지 계정으로는 아직
    확인하지 않았습니다.
  - *늘어나는 로그.* FDAI는 하루에 한 번 작업 영역에서 요금이 나오는 로그의 양을 지난주와 비교합니다. 두 배를
    넘고 하루 1GB 이상 늘면 콘솔에 많이 늘어난 테이블과 함께 알립니다. FDAI가 로그를 스스로 끄지는 않습니다.
  - *한계.* Cisco ASA가 허용한 통신 기록에는 전송량이 없으므로 대용량 전송은 흐름 로그로만 찾습니다. 두
    네트워크가 함께 쓰는 주소는 어느 쪽에도 넣지 않습니다.
  - *FDAI가 저장하는 것.* 원본 기록은 Log Analytics에 그대로 둡니다. FDAI 데이터베이스에는 나가는 길 목록,
    길마다 마지막 기록이 들어온 시각, 알림만 저장합니다.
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
  (`azurerm_security_center_automation`)를 관리합니다. 기본 플랜이 꺼져 있으면 위반입니다. 꺼진 플랜이
  `cost_review_defender_plans`에 있는 `AppServices`나 `AI`뿐이면 판단을 보류하며, 준수로 표시하지도 알림을
  보내지도 않습니다. Terraform은 비용 확인 토글을 켠 플랜을 이 목록에서 뺍니다.
- **반복 알림:** `ex-11` 플랜 상태와 `pq-03` 주간 설정 점검은 이벤트가 아니라 상태이므로, 바뀌지 않은 위반은
  UTC 기준 하루에 한 번만 발송합니다. 상태가 바뀌면 바로 발송합니다.
- **이어지는 작업:** 짧은 시간 단위로 세는 규칙은 오래 이어지는 작업을 매번 다시 찾습니다. 처음 찾으면 바로
  알리고, 그 뒤에 찾은 것은 같은 알림에 개수와 위치를 더합니다.
  - *대량 삭제(`ex-12`), 거부된 시도, 같은 리소스의 반복 조회.* 30분 동안 더 찾은 것이 없으면 작업이 끝난
    것으로 봅니다. 운영으로 표시된 리소스 그룹에 처음 닿거나, 알린 양의 4배이면서 20개 이상으로 늘면 다시
    알립니다. 이미 확인한 알림은 다른 리소스 그룹으로 번지면 다시 열립니다.
  - *따로 알리는 것:* 다른 계정, 이미 알려진 것과 다른 IP 주소, 다른 구독, 멈췄다가 새로 시작한 작업입니다.
    주소가 비어 있는 Activity Log 기록은 같은 작업으로 봅니다.
  - *함께 지우는 Azure 서비스.* 리소스 그룹을 지우면 프라이빗 엔드포인트 기록 같은 부속 리소스를 Azure 서비스가
    자기 계정으로 지웁니다. 같은 리소스 그룹에서 10분 안에 그 서비스의 삭제가 사람의 작업 ID로 기록되었으면
    그 사람의 삭제로 셉니다. 알림에는 서비스도 표시합니다. 두 사람의 삭제는 합치지 않습니다.
  - *운영*은 리소스 그룹의 `fdai:env`, `env`, `environment` 태그가 `prod`, `prd`, `production`인 경우입니다.
    태그가 없는 그룹은 짐작하지 않습니다.
  - *로그인, Key Vault 조회, AI 호출*이 한 시간 이상 쉬지 않고 이어지면 하루에 한 번 알리고, 횟수가 4배이면서
    20 이상으로 늘면 다시 알립니다. 한 사람이 한 구독에서 이어 간 공격 단계는 새 행동 없이 한 시간이 지날
    때까지 알림 하나로 봅니다.
- **오래 멈춘 뒤:** 두 시간 넘게 읽지 못했으면 주기마다 최근 한 시간의 Activity Log, 로그인 기록, Log Analytics
  테이블을 먼저 읽고 판단합니다. 놓친 기간은 같은 주기와 다음 주기에 오래된 것부터 최대 7일 전까지 읽습니다. 다시
  시작해도 읽던 곳에서 이어 갑니다.
  - *순서대로 읽은 것과 같은 결과.* 놓친 기간의 양 끝에 있는 이벤트는 그 기간을 다 읽을 때까지 기억합니다. 늦게 읽은
    이벤트 때문에 어떤 행동이 더 큰 행동의 일부로 밝혀지면 다시 판단합니다. 이미 알린 것은 다시 알리지 않습니다. 다만
    키를 조회하기 직전에 역할이 부여된 것처럼 더 심각한 위험이 드러나면 알립니다. 놓친 기간에 열린 설정을 나중에 같은
    값으로 한 번 더 저장했다면 두 변경을 모두 알릴 수 있습니다. 앞선 변경을 알기 전에 나중 변경을 판단했기 때문입니다.
  - *아직 "정상"이 아닙니다.* 놓친 기간이 남아 있으면 해당 통제는 "정상"이 아니라 "판단 보류"입니다.
  - *아직 오래된 것부터 읽는 것:* 흐름 로그 파일, AI와 앱의 메트릭, 구독보다 상위 범위의 로그입니다.
- **기록이 한꺼번에 몰릴 때:** 한 주기 안에 다 읽지 못할 수 있습니다. 이때는 가장 최근 기록을 바로 판단하고, 나머지는
  여러 주기에 걸쳐 순서대로 읽습니다. 다음 주기는 지난 주기가 읽은 곳에서 이어 갑니다.
  - *더 작은 구간.* 한 주기에 읽지 못한 구간은 절반으로 나누어 읽습니다.
  - *변경은 시작 기록을 기다립니다.* 무엇을 바꿨는지는 시작 기록에만 있습니다. 시작 기록을 아직 읽지 못한 변경은 그
    기록까지 읽은 뒤에 판단합니다.
  - *아직 "정상"이 아닙니다.* 다 읽을 때까지 해당 통제는 "판단 보류"입니다.
- **이전 버전이 알리지 못한 작업:** 이 결함을 고치기 전에는 Activity Log를 한 번에 25쪽 넘게 읽으면 일부 작업을 알림 없이
  판단한 것으로 표시할 수 있었습니다. 그래서 고친 버전이 처음 시작할 때 지난 기록을 한 번 다시 확인합니다.
  - *읽는 범위.* 최대 7일이며, 설치 전이나 관제를 시작하기 전은 읽지 않습니다. 이 버전이 처음 시작한
    시각까지 읽습니다. 이전 버전은 저장한 위치보다 뒤의 작업도 판단했기 때문입니다. 저장한 위치까지만 다시 확인한
    버전을 쓰던 곳에서는 한 번 더 확인합니다.
    평소 관제가 밀린 기록을 다 읽은 뒤에 시작하고, Azure가 허용하는 요청 가운데 일부를 평소 관제 몫으로 남깁니다.
  - *판단하는 범위.* 여섯 시간 안에 기록이 2,500건 이상 몰린 시간만 판단합니다. 한가한 구독에는 알림이 가지 않습니다.
  - *보내는 것.* 구독마다 알림 하나입니다. 종류별 건수와 심각한 순서로 최대 20건의 작업을 보여 줍니다. 이미 알린 작업과
    FDAI 설치나 업데이트가 한 작업은 뺍니다. 확실하지 않으면 이미 알린 것으로 봅니다.
  - *찾지 못하는 것.* Azure가 요청 내용 없이 기록한 변경과, 공격 단계 연속 실행처럼 여러 작업을 묶어 보는 판단입니다.
    구독보다 상위 범위의 로그는 다시 읽지 않습니다.
- **설정을 바꾼 사람:** Azure는 많은 변경을 요청 내용 없이 기록하므로 FDAI가 나중에 리소스를 읽습니다. 이때는
  여러 변경 가운데 마지막 결과만 보입니다.
  - 두 계정이 같은 설정을 잇달아 바꾸면 마지막 변경만 판단합니다. 앞선 변경은 판단을 보류하고, 그 계정을 알림에
    함께 표시합니다. 앞선 변경을 이미 알렸다면 같은 알림을 바로잡습니다.
  - Azure가 앞선 변경을 나중 변경보다 늦게 기록하기도 합니다. 나중 변경이 같은 값의 반복으로 보였다면 그때 다시
    판단합니다. 이런 변경은 24시간 동안 보관하며, 이미 보낸 알림은 반복하지 않습니다.
  - 네트워크 보안 그룹을 한 번 저장해 규칙 여러 개가 열리면 규칙 이름을 모두 적은 알림 하나로 알립니다.
- **한곳에서만 꺼진 보호:** `al-14`는 서버에서 보호·로그 수집 프로그램이 제거된 것도 알립니다. Defender가 요금제가
  꺼진 뒤 자기 프로그램을 지운 경우만 뺍니다. `al-17`은 스토리지 계정 하나가 Defender for Storage 요금제에서 빠져
  꺼진 것도 알립니다. Azure Cosmos DB 계정, Azure SQL, Azure Database for PostgreSQL·MySQL, Synapse 리소스
  하나에서 위협 탐지가 꺼진 것(`advancedThreatProtectionSettings`, `securityAlertPolicies`)도 알립니다.
  - Azure는 이 변경을 값 없이 기록하므로, 변경이 있을 때만 그 설정 하나를 읽습니다. 변경이 없으면 읽지 않고, 한
    번에 최대 60개까지 읽습니다.
  - 스토리지 계정의 옛 설정은 항상 꺼짐으로 나오므로 새 설정을 대신 읽습니다.
  - Microsoft Defender for Databases가 직접 바꾼 것은 요금제를 따른 결과이므로 뺍니다.
- **Azure가 직접 만드는 것:** Azure는 Application Insights를 만들 때 작업 그룹
  `Application Insights Smart Detection`을 추가합니다. Azure 자체 앱이 만들었고 켜져 있을 때만 `al-14`에서 뺍니다.
- **중지된 서버:** 리소스 목록이 중지를 먼저 알아챕니다. Azure Resource Health가 중지된 이유를 알려 주면 앞의 알림을
  끝내므로 중지 한 번에 열린 알림은 하나입니다.

### 확장 등급 (`al-22` .. `al-32`, `ex-12` .. `ex-15`)

기본 등급 35개는 ID와 의미를 그대로 유지합니다. 확장 등급은 데이터 반출, 복구, 신뢰 관계, 로그 무결성의
빈틈을 메우는 15개 통제를 더합니다. 두 등급은 같은 엔진으로 평가되고 `shadow`로 시작하며, 카탈로그의
`tier` 필드로 구분됩니다.

| 통제 | 탐지 대상 |
|---|---|
| `al-22` | 디스크·스냅샷·복원 지점 외부 반출 링크 |
| `al-23` | AKS 관리자 자격 증명 조회 또는 컨테이너 원격 명령 실행 |
| `al-24` | 백업 삭제 또는 백업 보호 약화 |
| `al-25` | Key Vault 접근 정책 변경, 삭제, 영구 삭제 |
| `al-26` | 관리 ID에 외부 연동 자격 증명 추가 |
| `al-27` | 외부 테넌트에 구독 관리 위임(Lighthouse) |
| `al-28` | Automation 런북, 웹훅, 배포 스크립트 변경 |
| `al-29` | 데이터 저장소, 메시징, 레지스트리, VPN, IoT 키 조회 |
| `al-30` | WAF·방화벽 정책 약화 또는 삭제, 인터넷으로 나가는 길에 있는 장비 삭제, 방화벽을 지나지 않게 된 서브넷 |
| `al-31` | 미승인 GPU·고비용 컴퓨팅 |
| `al-32` | 로그 저장소 삭제, 영구 삭제, 보존 기간 단축 |
| `ex-12` | 한 호출자가 10분 안에 대량 삭제 |
| `ex-13` | Entra 특권 디렉터리 역할 부여 |
| `ex-14` | 관리자에 의한 MFA 수단 또는 임시 액세스 패스 등록 |
| `ex-15` | 도메인 페더레이션 또는 테넌트 간 신뢰 변경 |

`al-10`은 `allowBlobPublicAccess = true`, Container Registry·Service Bus·Event Hubs의 공용 네트워크 액세스,
네트워크 보안 그룹 전체 쓰기에 포함된 개방 규칙도 탐지합니다. 요청 본문이 있어야 판단하는 규칙은 Azure가 본문을
남기지 않으면 판정을 보류합니다. `ex-13`~`ex-15`는 테넌트의 `AuditLogs`가 읽을 수 있는 워크스페이스에
있어야 합니다.

| Terraform 변수 | 기본값 | 사용 통제 |
|---|---|---|
| `mandatory_allowed_disk_export_callers` | `[]` | `al-22` |
| `mandatory_high_cost_vm_size_prefixes` | GPU, M, HPC 크기 | `al-31` |
| `mandatory_approved_high_cost_compute_callers` | `[]` | `al-31` |
| `mandatory_min_log_retention_days` | `30` | `al-32` |
| `mandatory_mass_delete_threshold_10m` | `20` | `ex-12` |

크기 목록이 비어 있거나 숫자가 `0`이면 기본값을 쓰므로, 빈 설정 때문에 통제가 꺼지지 않습니다.

### 콘솔에서 소유자가 바꾸는 설정

관제를 조정하는 데 Terraform이 꼭 필요하지는 않습니다. **거버넌스 > 운영 규칙 > 필수 관제 > 감시에 필요한
설정**에서 아래 값을 바꿉니다. Core가 30초마다 읽으므로 다시 시작하지 않아도 됩니다.

| 설정 | 정책 키 | 효과 |
|---|---|---|
| 허용할 외부 주소 | `allowed_egress_destinations`, `allowed_egress_cidrs` | 그 주소와 아래 주소의 통신을 `ex-04`가 알리지 않음 |
| 승인한 AI 모델, 배포 방식, 구독, 지역 | `approved_aoai_model_max_capacity`, `approved_aoai_skus`, `approved_ai_*` | `al-08`, `al-20` |
| 비상 계정 | `break_glass_accounts` | `ex-02`가 모든 로그인 시도를 긴급으로 알림 |
| 평소 쓰는 슬롯, WebJob, Key Vault를 읽는 계정 | `approved_slot_names`, `approved_webjobs`, Key Vault 호출자 기준선 | `al-09`, `pq-02`, `pq-03`, `ex-09` |
| 알리는 기준과 업무 시간 | `egress_high_volume_bytes`, `mass_delete_threshold_10m`, `kv_mass_read_threshold`, `min_log_retention_days`, `kst_business_hours_*`, `business_hours_weekdays_only` | `ex-04`, `ex-12`, `ex-09`, `al-32`, `al-06` |

- 최근 30일 알림에 나온 항목을 후보로 보여 줍니다. 한 번 보였다고 안전한 것은 아니므로 미리 골라 두지
  않습니다. 새로 나온 주소, 이름 없는 IP, 여러 회사가 함께 쓰는 플랫폼, 파일 전송 서비스에는 주의 문구를 붙입니다.
- 목록은 배포 정책에 더해집니다. 콘솔에서 저장한 숫자는 소유자가 처음 값으로 되돌릴 때까지 배포할 때 정한
  숫자를 대신합니다. 화면은 두 값과 실제로 쓰는 값을 함께 보여 줍니다.
- 소유자만 저장할 수 있습니다. 와일드카드, 플랫폼 전체, `/16`보다 넓은 공용 대역은 콘솔이 저장할 때와 Core가
  읽을 때 모두 거절합니다. 바꾼 내용은 감사 기록에 남습니다.
- 값은 PostgreSQL에 있으므로 FDAI를 업데이트해도 그대로 남습니다.
- 많은 데이터가 한꺼번에 나가면 허용한 주소라도 알립니다. Terraform이 만든 `ex-04`용 Azure 경보 규칙은 배포할
  때의 목록만 씁니다.

**구독 예산 알림**도 같은 화면에서 만듭니다. 콘솔 소유자이면서 구독의 Cost Management 기여자인 사람이 한 달
금액과 메일 주소를 적고, 바뀔 내용을 본 뒤 확인해야 적용됩니다.

- 브라우저가 그 사람의 Azure 로그인을 씁니다. FDAI는 이름이 `fdai-console-budget`인 예산만 만들고 바꾸고
  지웁니다. 다른 예산은 읽기만 합니다.
- 예상 비용이 50%, 80%, 100%에 이를 때와 실제 비용이 100%에 이를 때 Azure가 메일을 보냅니다. 예산에 작업
  그룹을 연결하지 않으므로 프로그램을 실행하거나 리소스를 멈추지 않습니다.
- 바꾼 사람과 전후 금액은 감사 기록에 남습니다. 이 화면의 로그 설정도 똑같이 남습니다. 메일 주소는 Azure에만
  둡니다.

**Defender 요금제와 예상 비용**도 같은 화면에 나옵니다. 콘솔 소유자이면서 구독의 소유자 또는 보안 관리자인
사람은 구독 하나에서 요금제 하나씩 켤 수 있습니다.

- 예상 비용, Azure가 알려 준 무료 기간, 가상 머신에 설치되는 에이전트 같은 영향을 본 뒤 확인해야 켜집니다.
  비용을 알 수 없으면 켜지 않습니다.
- Storage에 올린 파일의 악성 코드 검사는 요금이 따로 나오므로 켜지 않습니다. API 요금제는 크기를 골라야 하므로
  Azure Portal에서 켭니다.
- 여기서 켠 요금제만 여기서 끌 수 있습니다. 구독과 요금제마다 기록이 `state_kv`의
  `settings:logs:defender:<구독>:<요금제>` 한 줄로 남습니다. 나중에 다른 사람이 다시 켠 요금제는 그 사람 것으로
  봅니다. 요금제를 끄면 `al-17`이 알립니다.

- Core는 `ex-11` 판단에 쓰는 요금제 상태를 읽을 때 대상 리소스 수도 세고, 하루에 한 번 Azure 공개 가격표를
  읽습니다. 가격표를 물을 때는 서비스와 지역 이름만 보냅니다. 결과는 `state_kv`의 `runtime:defender-plans` 한
  줄에 두므로 Core가 멈춰도 콘솔은 마지막 결과와 읽은 시각을 보여 줍니다.
- 예상 비용은 지금 있는 리소스 수에 730시간과 정가(미국 달러)를 곱한 값입니다. 꺼진 가상 머신은 세지 않습니다.
  세금, 할인, 무료 기간과 일부 지역의 높은 정가는 반영하지 않습니다.
- 토큰이나 vCore처럼 쓰는 만큼 내는 요금제는 단가만 보여 주고 합계에서 뺍니다. 가격이나 수를 읽지 못하면 0이
  아니라 모른다고 표시합니다.

**위반을 보여 주기만 하는 Azure Policy**도 같은 화면에서 켭니다. 콘솔 소유자이면서 구독의 리소스 정책 기여자,
보안 관리자 또는 소유자인 사람이 켤 수 있습니다.

- Azure 기본 정책 9개를 고를 수 있습니다. 공개된 저장소와 공유 키, Key Vault 영구 삭제 방지, FTP와 SCM의 기본
  인증, 웹 앱의 HTTPS, AI 서비스의 키, Azure SQL과 PostgreSQL의 공개 접근입니다. 구독에 이름이 `fdai-audit-*`인
  할당이 하나씩 생깁니다.
- 효과는 항상 `Audit` 또는 `AuditIfNotExists`입니다. 배포를 막지 않고 리소스를 바꾸지 않습니다. 화면에는 `Deny`나
  자동 수정이 없습니다.
- 다른 할당이나 Microsoft 클라우드 보안 벤치마크가 이미 보는 정책은 다시 할당하지 않습니다. 구독마다 고른 정책이
  모두 할당되며, 중간에 실패하면 하나도 남기지 않습니다.
- 되돌리면 `fdai-audit-*` 할당만 지웁니다. 위반은 Azure가 리소스를 점검한 뒤 운영 규칙 화면에 나타나며 보통 30분쯤
  걸립니다. 새 할당을 `al-15`가 검토하라고 한 번 알릴 수 있습니다.
- 배포된 콘솔에서는 브라우저가 그 사람의 로그인으로 Azure에 직접 요청하므로 그 사람의 Azure 역할이 한계입니다.
  Azure CLI 로그인을 쓰는 콘솔은 요청마다 위의 정해진 목록에 있는지도 확인합니다.

**채팅**은 이 설정과 정상 작업 계정을 FDAI 저장소에서 읽기만 해서 답합니다. 등록한 값과 알림에서 보기만 한 값을
구분하고, 설치할 때 정한 값도 함께 알려 줍니다. Azure에서 직접 만든 예산은 저장소에 없으므로 기록된 예산이 없는데 예산만
물으면 Azure에서 읽습니다.

## 규칙 평가 방식

엔진은 근거가 없으면 승인하지 않는 방향(fail-closed)으로 동작하며, 조용히 `compliant`로 처리하지 않고
명시적으로 평가를 보류(abstain)합니다. `ArmActivityRecord`는 공용 `requestbody` 보강기가 파싱한 선택적
문맥 필드(`role_definition_id`, `allow_basic_auth`, `pricing_tier`, AOAI `deployment_model` /
`deployment_sku` / `deployment_capacity`, `location`, `site_state_before`, `is_new_resource`, 원본
`requestbody`를 복사하지 않는 정제된 `properties_json`)를 담습니다. 값이 없으면 비워 두므로 규칙이
추측하지 않습니다.

| 통제 | 동작 |
|---|---|
| `al-06` | `privileged && !(KST 업무 시간 중 허용 호출자)`이면 상(High)입니다. 특권 역할은 모든 리소스를 바꿀 수 있는 역할, 비밀·키·인증서를 바꿀 수 있는 역할(예: `Key Vault Secrets Officer`, `Storage Account Contributor`), 다른 주체의 권한이나 ID를 바꿀 수 있는 역할(예: `Key Vault Data Access Administrator`, `Managed Identity Contributor`), `extra_privileged_role_definitions`에 넣은 역할입니다. 사용자 지정 역할은 만들거나 바꿀 때 `al-13`이 알립니다. `allowed_rbac_callers`만 허용으로 인정하며, 파이프라인이 Owner를 부여하는 것 자체가 침해 패턴이므로 일반 CI/CD 서비스 주체는 허용 대상이 아닙니다. 업무 시간은 KST `09:00-18:00`이며 `business_hours_weekdays_only`(기본 `true`)이면 월요일부터 금요일까지만 인정합니다. 비허용 호출자의 비특권 역할 부여는 `al06_alert_non_privileged_unallowlisted`가 `true`(기본 `false`)일 때만 중(Medium)으로 알립니다. |
| `al-04`, `al-19` | 비허용 호출자, 신규 원본 IP, 10분 내 반복의 세 신호를 가중 점수로 합산합니다. 허용 호출자의 약한 신호 하나는 중(Medium), 비허용 호출자이거나 신호가 둘 이상이면 상(High)입니다. 근거에 `signal_score`를 기록합니다. |
| `al-09` | `restore-*`가 아니면서 비어 있지 않은 `approved_slot_names`에 없는 신규 슬롯은 비-CI/CD 호출자일 때 `restore-*` 슬롯과 동일하게 상향합니다(`is_unapproved_new_slot`). |
| `al-10` | 공용 액세스 쓰기는 Azure가 요청 본문을 기록했을 때만 `compliant`입니다. 본문이 없는 쓰기는 `Abstained`입니다. |
| `al-17`, `al-18`, `al-20` | 요청 값을 하나도 알 수 없으면 `Abstained`입니다. 위반도 `compliant`도 아닙니다. `al-20`은 아는 값 하나로도 승인되지 않은 배포임을 판단할 수 있습니다. |
| `al-*` 요청 세부 정보 | Azure는 작업을 시작하는 기록에만 요청 본문을 남깁니다. FDAI는 상관관계 ID, 작업, 리소스를 기준으로 본문을 마지막 기록에 연결합니다. AI 계정과 모델 배포 쓰기에는 본문이 전혀 없으므로 FDAI가 리소스에서 지역, 모델, 용량을 직접 읽고, 읽지 못하면 판단을 보류합니다. |
| 작업 시그니처 | 작업 이름만 아는 시그니처는 실제로 적용된 작업에만 경보를 만들고, 통제가 직접 판단하는 작업에는 만들지 않습니다. 한 구독의 Activity Log 직접 읽기가 멈추면 시그니처가 다시 경보를 만듭니다. |
| `al-recon` | 실패한 고위험 호출은 해당 작업을 맡은 통제로 기록합니다. 알 수 없는 작업은 `al-14`로 남깁니다. |
| `ex-02` | 비상용 계정의 로그인 실패도 탐지 결과로 만듭니다. |
| `ex-03` | `allowed_key_callers`, CI/CD, 옵저버 주체는 네이티브 규칙에서도 제외합니다. 역할 할당 직후의 키 조회는 항상 알립니다. |
| `ex-09` | `AzureDiagnostics`와 리소스별 테이블 `AZKVAuditLogs`를 함께 읽습니다. |
| `al-20` | fail-closed: 알려진 모델, `approved_aoai_model_max_capacity` 이내의 용량 값이 있어야 하며, `approved_aoai_skus`가 비어 있지 않으면 허용된 SKU여야 승인됩니다. 용량이나 SKU가 없으면 승인하지 않습니다. |
| `pq-01`, `ex-09`, `ex-10` | `baseline_min_days`(기본 14일) 이전에는 동적 기준선을 평가할 수 없습니다. `pq-01`의 심야 절대 하한선 초과는 그대로 알리고, 그 외에는 리소스당 하나의 `Abstained` 결과에 `abstain_reason=baseline_warmup`을 기록합니다. |
| `pq-03` | Kudu 프로브가 꺼진 상태에서 `pq-03`을 평가하면 하위 점검 `pq-03(3)`을 `abstain_reason=kudu_probe_disabled`와 함께 `Abstained`로 보고합니다. |
| `ex-06` | `budget_alert_percent_thresholds`(기본 `[50, 80, 100]`) 중 넘어선 가장 높은 단계를 선택합니다(`budget_tier_crossed`). `100` 단계는 상(High), 그보다 낮은 단계는 중(Medium)입니다. 통제형 런북에는 AOAI / Cognitive Services 계정 키를 재발급하는 `RotateKeys` 액션이 추가되었습니다. |
| DET-098, DET-135 | ARM 브리지는 파싱된 `pricingTier == Free`일 때만 Defender 하향 이벤트를(DET-098), `basicPublishingCredentialsPolicies/write`의 `allow == true`일 때만 Basic Auth 이벤트를(DET-135, SCM 또는 FTP) 생성합니다. |

예시: `화요일 10:00 KST에 CI/CD SP가 roleAssignments/write(Owner) 수행 -> allowed_rbac_callers에 없음 -> al-06 상(High)`.

## 섀도 및 활성 단계적 적용

모든 FDAI 계층 통제는 헌법의 섀도 우선 원칙에 따라 `shadow` 모드로 시작합니다. 엔진 정책은
`default_rollout_mode`(기본 `shadow`)와 통제별 `control_rollout_modes` 재정의(예:
`fdai.mon.al-04 -> active`)를 사용합니다. Terraform은 `mandatory_default_rollout_mode`와
`mandatory_control_rollout_modes`로 두 값을 `FDAI_MANDATORY_POLICY_JSON`에 주입합니다. 카탈로그는
통제별 시작 `rollout_mode`, `data_sources`, `notification_channel`을 기록합니다.

- **섀도:** 위반은 평가·기록되고 원래 우선순위(상 -> `critical`, 중 -> `high`)로 웹훅, Teams, SMS
  경로를 통해 발송되며, 오탐 검토 기간임을 나타내는 `[shadow]` 제목 접두어가 붙습니다. 섀도 모드는
  알림을 억제하지 않고 표시와 자동 실행 차단만 합니다. `/status`는 이를 `shadow_findings_recorded`로
  집계하고, 보고서는 `shadow_violation_count`를 노출하며, 준비도는 상태를 낮추지 않는 정보성 권장 사항
  `fdai_layer_rollout_shadow_mode`(분류 `rollout_shadow`)를 표시합니다.
- **활성:** 같은 우선순위와 채널로 `[shadow]` 표시 없이 발송합니다.
- **네이티브 경로:** Azure 네이티브 Activity Log Alert는 두 모드 모두에서 독립 알림 경로로 유지됩니다.

> **참고:** FDAI를 통해서만 라우팅되는 문맥 필터 상 항목(`al-01`, `al-04`, `al-06`,
> `al-08`, `al-10`, `al-14` write, `al-15` write, `al-19`, `al-20`, `mandatory_direct_sms_for_contextual_high =
> false`인 경우)은 두 모드 모두 FDAI 디스패처로 발송되므로, FDAI core control plane이 실행 중이고
> 외부 웹훅이 구성되어 있어야 합니다.

## 실시간 옵저버 레인

옵저버는 `MandatoryTelemetrySource` 트레이트로 실시간 입력을 수집해 `evaluate_cycle`을 호출합니다.
`LiveAzureTelemetrySource`는 기존 키리스 클라이언트를 재사용합니다: Azure Resource Graph(쿼터 헤더 및
제한된 429/503 재시도), Managed Identity 토큰 캐시와 호스트 허용 목록을 쓰는 Log Analytics 및 ARM,
Azure Monitor Metrics. Activity Log 요청 본문은 KQL 단계에서 허용된 스칼라 필드로 축소되므로 시크릿과
앱 설정 값은 프로세스에 들어오지 않습니다. `execution_authority`는 `false`로 유지됩니다.

| 레인 | 기본 주기(환경 변수, 허용 범위) | 데이터 원본 및 통제 |
|---|---|---|
| Fast | `5m` (`FDAI_MANDATORY_FAST_INTERVAL_SECS`, `60..3600`) | Activity Log 직접 읽기, 호출자 귀속과 제한된 SQL 방화벽 ARM 폴백을 포함한 ARG 스냅샷 비교(`pq-02`, `al-*`) |
| Baseline | `15m` (`FDAI_MANDATORY_BASELINE_INTERVAL_SECS`, `300..7200`) | 14일 기준선 대비 `pq-01` 및 `ex-*`용 Metrics와 Log Analytics |
| Weekly | `7d` (`FDAI_MANDATORY_WEEKLY_DRIFT_SECS`, `3600..30d`) | ARM `Microsoft.Web/sites/config/appsettings/list`(`WEBSITE_RUN_FROM_PACKAGE`) 및 Basic Auth 목록(`pq-03`) |
| Kudu (선택) | `3600` (`FDAI_MANDATORY_KUDU_INTERVAL_SECS`, `300..604800`) | 메타데이터 전용 Kudu 프로브(`pq-03(3)`); Terraform `mandatory_monitoring.kudu_interval_secs` |

- **구성:** 구독은 `azure_log_observer` 해석기(`FDAI_AZURE_SUBSCRIPTION_IDS`,
  `FDAI_AZURE_SUBSCRIPTION_ID`, `AZURE_SUBSCRIPTION_ID`, `FDAI_AZURE_READER_SUBSCRIPTION_ID`)를 사용합니다.
  워크스페이스는 `FDAI_MANDATORY_WORKSPACE_ID`, `FDAI_MONITOR_WORKSPACE_ID`,
  `FDAI_MONITOR_WORKSPACE_IDS`의 첫 유효 항목 순으로 결정합니다. `FDAI_MANDATORY_WORKSPACE_IDS`는 Log
  Analytics 조회 대상에 모든 고객 워크스페이스를 추가합니다([다중 워크스페이스 커버리지](#다중-워크스페이스-커버리지) 참고).
  `FDAI_MANDATORY_SCHEDULER_ENABLED`의 기본값은 `false`이므로 활성화해야 레인이 실행됩니다. 콘솔
  배포 스크립트는 관제와 스케줄러를 켜며, `--no-mandatory-monitoring` 또는 `FDAI_MANDATORY_MONITORING=0`으로
  끌 수 있습니다. 업데이트 스크립트는 이 설정을 표시만 하며, `--enable-mandatory-monitoring`을 지정할 때만
  바꿉니다. [배포 방식별 기본값](../../user-guide/azure-console-deployment-ko.md#배포-방식별-시작-재시작-및-필수-보안-관제)을
  참고하세요.
- **장애 격리:** 한 데이터 원본이 실패해도 다른 원본은 계속 수집합니다. 오류는 원본별로 기록되고 해당
  입력은 비어 있으므로 엔진은 관련 통제를 `compliant`가 아닌 `unobserved` 또는 `abstained`로
  보고합니다. 구독 목록이나 워크스페이스가 없으면 레인에 `needs_configuration`을 기록합니다.
- **영속성:** 14일 KST 동시간대 메트릭 기준선(이전 KST 일자만으로 계산)과 학습된 ID 기준선(`ex-08` SP
  IP, `al-04` / `al-19` 호출자 IP, `ex-09` Key Vault 호출자, `ex-10` AOAI IP 및 호출자)은 PostgreSQL에
  저장됩니다. 학습된 집합은 정책 시드와 병합되며 시드를 대체하지 않습니다. 65분 ARM 상관 링과 Kudu 기존
  수집 자료 집합도 저장되며(`mandatory_monitoring_state_blobs`), 겹치는 수집 구간은 중복 제거합니다.
  이 테이블은 데이터베이스 마이그레이션이 만듭니다. 옵저버는 DDL을 실행하지 않으며, 테이블이 없으면
  마이그레이션이 적용될 때까지 `pg_schema_missing`을 보고합니다.
- **Kudu 경계:** 요청은 Entra Bearer 토큰을 쓰는 GET 전용입니다(Basic 인증은 표현 자체가 불가능하며,
  대상 audience는 `FDAI_MANDATORY_KUDU_TOKEN_SCOPE`로 재정의). 레인은 `wwwroot` 폴더, WebJobs 폴더,
  `LogFiles/Application`, `/api/webjobs`, `/api/processes`에서 메타데이터(이름, 경로, 수정 시각, 크기)만
  읽습니다. 첫 스냅샷이 기준이 되므로 직전 스냅샷 이후 새로 생긴 수집 자료만 알립니다. SCM 호스트에
  연결할 수 없으면 `Abstained` 결과를 생성합니다. `FDAI_MANDATORY_KUDU_PROBE_ENABLED`는
  `enable_kudu_artifact_probe`를 재정의합니다.
- **웹훅 위생:** `schemaId`가 `azureMonitorCommonAlertSchema`가 아닌 페이로드는
  `suppressed_schema_invalid`로 차단합니다.
- **상태:** `live_observer_connected`는 어느 레인이든 주기의 두 배 이내에 성공했으면 참이며 준비도에
  반영됩니다. `/api/v1/mandatory-monitoring/status`는 `last_collect_error`, 레인별 `lane_status`(실행 횟수,
  마지막 성공, `source_errors`, `sources_ok`, `needs_configuration`, 위반/보류/섀도 건수), `collection`
  블록(구독, 워크스페이스, Kudu 주기, 레인별 상한), 그리고 `shadow_findings_recorded`,
  `duplicate_dispatch_suppressed`, `duplicate_arm_events_dropped`, `lane_collect_errors` 카운터를 추가로
  노출합니다.

## Activity Log 직접 읽기

Fast 레인은 모니터링하는 구독의 Activity Log를 ARM API로 직접 읽습니다. 따라서 로그를 워크스페이스로 보내는
진단 설정이 없어도 Activity Log 통제가 동작합니다. 워크스페이스의 행도 함께 쓰며, 두 경로로 들어온 같은
이벤트는 한 번만 평가합니다.

- **범위:** 환경 변수의 구독과 설정 > 관제 범위에 저장된 범위를 합칩니다. 리소스 그룹 범위
  (`FDAI_AZURE_RESOURCE_GROUP_SCOPES` 또는 저장된 값)는 절대 넓히지 않습니다.
- **권한:** 구독의 `Microsoft.Insights/eventtypes/management/read`이며 `Reader`와 `Monitoring Reader`에
  포함됩니다. 리소스 그룹 범위로 설치하면 구독 수준 오퍼레이션을 읽을 수 없으며 그 공백을 보고합니다.
- **조회 구간:** 매 실행마다 40분을 겹쳐 읽습니다. 재시작이나 실패 후에는 저장한 위치에서 최대 7일 전까지 이어 읽습니다.
- **결과:** 모든 구독을 끝까지 읽었는데 해당 이벤트가 없으면 `compliant`입니다. 실패했거나 잘렸거나 리소스
  그룹만 읽은 결과는 커버리지로 인정하지 않습니다.
- **끄기:** `FDAI_MANDATORY_ACTIVITY_LOG_DIRECT=false`(기본 켜짐).

`/status`와 `/readiness`는 결과를 `activity_log_direct`로 보고하고 `activity_log_direct_read`,
`activity_log_direct_read_partial`, `activity_log_direct_read_failed` 권장 사항을 표시합니다. 준비도는 통제별
최신 결과를 해당 레인 주기의 두 배 동안 보여 주며, 그보다 오래된 결과는 `unobserved`로 돌아갑니다.

## Event Hubs를 통한 Azure Monitor 경보 수신

기본 배포에서는 코어에 공개 주소가 없으므로 Action Group이 웹훅을 호출할 수 없습니다. 대신 경보를 Event
Hub로 보내고, 코어가 관리 ID로 Kafka 엔드포인트에서 읽습니다. 같은 이벤트는 주기 조회로도 탐지되며, 경보
수신은 지연 시간만 줄입니다.

1. `enable_mandatory_alert_eventhub_intake = true`(기본 `false`)로 설정합니다. Terraform이
   `mandatory-alerts` 허브, 시스템 할당 ID를 가진 별도 Action Group `<name>-fdai-eh`, 그 ID의
   `Azure Event Hubs Data Sender` 역할, 코어의 `Azure Event Hubs Data Receiver` 역할을 추가합니다. 기존
   알림 그룹은 지금 받는 경보를 그대로 받습니다.
2. 해당 Action Group을 테스트하고 설정 > 외부 연동 > Azure 경보 수신에서 도착을 확인합니다.
3. `mandatory_alert_eventhub_verified = true`(기본 `false`)로 설정합니다. 이후 문맥 필터 상 경보는 기본 이메일
   그룹으로 바로 가지 않고 FDAI가 먼저 걸러냅니다.

코어는 `FDAI_MANDATORY_ALERT_EVENTHUB_BOOTSTRAP`(9093 포트의 Event Hubs 호스트)과
`FDAI_MANDATORY_ALERT_EVENTHUB_TOPIC`(기본 `mandatory-alerts`)을 읽습니다. 오프셋은 처리 후 PostgreSQL에
저장하므로 재시작해도 경보를 잃지 않습니다. 상태는
`GET /api/v1/mandatory-monitoring/alert-intake`가 보고합니다. 로컬에서 실행하는 코어는 해당 없음으로 보고합니다.

> **참고:** Action Group의 관리 ID는 Azure 미리 보기 기능입니다. DINE 정책이 다른 구독에 만드는 알람 규칙은
> 수신 그룹을 사용하지 않습니다.

## 다중 워크스페이스 커버리지

구독이 50개 이상인 대규모 고객은 보통 Activity Log와 리소스 진단 로그를 이미 여러 중앙 Log Analytics
워크스페이스로 보내고 있습니다. FDAI는 이 워크스페이스를 있는 그대로 읽습니다. 진단 설정을 추가하지 않고
FDAI 워크스페이스로 데이터를 복사하지도 않으므로, 수집 비용과 보존 책임은 고객에게 남고 로그의 두 번째
사본도 생기지 않습니다.

**워크스페이스 등록.** 루트 Terraform 변수 `mandatory_log_analytics_workspaces`를 설정합니다.

```hcl
mandatory_log_analytics_workspaces = [
  { key = "hub-a", resource_id = "/subscriptions/<sub>/resourceGroups/<rg>/providers/Microsoft.OperationalInsights/workspaces/<name>", customer_id = "<workspace-guid>" },
]
```

| 변수 | 형식 / 기본값 | 의미 |
|---|---|---|
| `mandatory_log_analytics_workspaces` | `list(object({ key, resource_id, customer_id }))`, `[]` | 그대로 읽을 기존 워크스페이스입니다. 명시적 객체를 쓰므로 구독을 넘나드는 data source 조회가 필요 없습니다. `key`는 고유한 소문자 slug, `resource_id`는 ARM 워크스페이스 ID, `customer_id`는 워크스페이스 GUID이며 최대 64개입니다. `primary`는 예약어입니다. FDAI 워크스페이스는 항상 이 키로 맨 앞에 포함되며, 다시 나열하면 `check` 블록이 경고합니다. |
| `mandatory_la_workspace_group_size` | `number`, `10`(`1..50`) | Log Analytics 쿼리 하나에 묶는 워크스페이스 수입니다. |
| `mandatory_assign_workspace_reader` | `bool`, `false` | 코어 컨트롤 플레인 관리 ID에 추가 워크스페이스별 `Log Analytics Reader`를 부여합니다(워크스페이스 범위만). |

Terraform은 코어 런타임에 `FDAI_MANDATORY_WORKSPACE_IDS`(customer id CSV, primary가 맨 앞)와
`FDAI_MANDATORY_LA_GROUP_SIZE`를 전달합니다. 독립 `infra/services/core-control-plane` 스택은
`mandatory_monitoring.workspace_ids`와 `mandatory_monitoring.la_group_size`로 같은 값을 받습니다.
루트 출력 `mandatory_monitoring_core_service_config`에 이미 이 값이 들어 있습니다.

**권한.** 코어 컨트롤 플레인 관리 ID에는 나열한 모든 워크스페이스에 대한 `Log Analytics Reader`
(또는 `Microsoft.OperationalInsights/workspaces/query/*/read`를 가진 역할)가 필요합니다.
`mandatory_assign_workspace_reader = true`로 Terraform이 부여하게 하거나, 고객이 직접 부여하고 기본값
`false`를 유지합니다. 주간 커버리지 점검은 모니터링하는 모든 구독의 `Microsoft.Insights/diagnosticSettings`도
읽으므로 구독 범위의 `Reader` 또는 `Monitoring Reader`가 필요합니다. 현재 루트 스택은 코어 ID에 이런 역할을
부여하지 않습니다. 기존 구독 범위 `Reader`, `Monitoring Reader` 할당은 inventory, RCA reader,
evidence-verifier ID용입니다. 고객이 이 읽기 역할을 명시적으로 부여해야 하며, 부여 전까지 해당 구독은
`subscriptions_unreadable`로 보고됩니다.

**그룹화와 격리.** 옵저버는 Log Analytics API `workspaces` 매개변수로 워크스페이스를
`FDAI_MANDATORY_LA_GROUP_SIZE`개씩 묶어 조회합니다(Azure는 교차 리소스 쿼리 하나에 워크스페이스를 최대
100개까지 허용). 읽을 수 없는 워크스페이스는 격리됩니다. 읽을 수 있는 워크스페이스의 결과는 그대로 반환되고,
실패는 `workspace_query_failures`에 집계되며, 해당 워크스페이스가 담당하는 구독은 준수로 보고하지 않고
`activity_log_workspace_unreadable`로 판정을 보류합니다.

**커버리지 상태.** 주간 커버리지 점검은 ARM으로 구독별 Activity Log 진단 설정을 읽어 구독을 분류합니다.

| 상태 | 의미 | 효과 |
|---|---|---|
| covered | Activity Log가 나열된, 읽을 수 있는 워크스페이스로 전송됨 | 정상 평가 |
| covered_direct | 최근 Fast 레인이 ARM에서 구독 전체를 읽음 | 정상 평가 |
| unreadable | 진단 설정이나 대상 워크스페이스를 읽을 수 없음 | `activity_log_workspace_unreadable`로 보류 |
| unrouted | 나열된 워크스페이스를 대상으로 하는 Activity Log 진단 설정이 없음 | `activity_log_not_routed`로 보류 |

`/api/v1/mandatory-monitoring/status`는 `workspaces_configured`, `workspace_query_failures`,
`subscriptions_covered`, `subscriptions_unreadable`, `subscriptions_unrouted`, `la_result_truncated`를
보고합니다. 공백이 하나라도 있으면 `Warning` 준비도 권장 사항 `activity_log_coverage_gap`이 표시됩니다.

`covered`가 아닌 구독과 새 구독은 15분마다 기준선 레인에서 다시 확인하므로, 설정을 고치면 Core를 다시 시작하지
않아도 반영됩니다. `covered` 구독은 주간 점검에서 확인합니다. 다시 확인할 때는 남은 구독마다 설정을 한 번 읽고, 모두
`covered`이면 아무것도 읽지 않습니다. 이미 알린 공백이 일부 해결되면 새 알림을 보내지 않습니다.

**잘림 처리.** 10분 Activity Log 쿼리는 규칙이 사용하는 오퍼레이션만 미리 걸러 조회합니다. 그래도 결과가
잘리면(Query API 한도 500,000행 또는 약 100 MiB) 해당 주기는 `la_result_truncated`를 기록하고
`la_result_truncated`로 판정을 보류합니다. 부분 결과로 준수를 보고하는 일은 없습니다. 잘림이 반복되면
`FDAI_MANDATORY_LA_GROUP_SIZE`를 낮추세요.

**워크스페이스별 규칙 세트.** `mandatory-scheduled-queries` 모듈은 22개 Scheduled Query Rule을
워크스페이스마다 한 번씩 만듭니다. primary 규칙 세트는 기존 주소(`mandatory["<rule>"]`)와 이름
(`<prefix>-<rule>`)을 그대로 유지하므로 기존 배포에서 삭제 후 재생성이 계획되지 않습니다. 추가
워크스페이스는 `mandatory["<key>/<rule>"]` 주소, `<prefix>-<key>-<rule>` 이름, `[<key>]` 표시 이름 접미사,
`fdai_workspace_key` 태그를 씁니다. 교차 워크스페이스 규칙 하나로 합치는 방식은 세 가지 이유로 채택하지
않았습니다. 알람의 `workspace()` 참조는 명시적이어야 하고 규칙 생성 시 접근 권한이 검증됩니다. 워크스페이스
하나만 읽을 수 없어도 규칙 전체가 실패합니다. union이 큰 KQL을 64 KB 규칙 속성 한도와 20 MB 결과 한도 쪽으로
밀어 올립니다. 확인한 Azure 한도(2026-12 확인):

| 한도 | 값 | 출처 |
|---|---|---|
| 로그 검색 알람 규칙 | 구독당 활성 5,000개, 리소스당 활성 1,000개 | [Azure Monitor service limits](https://learn.microsoft.com/azure/azure-monitor/fundamentals/service-limits) |
| 로그 알람 규칙 크기 / 결과 | 속성 64 KB 이하, 쿼리 결과 20 MB 이하 | [Azure Monitor service limits](https://learn.microsoft.com/azure/azure-monitor/fundamentals/service-limits) |
| 교차 리소스 쿼리 | 쿼리당 워크스페이스 100개 이하, 알람에서는 매개변수화되지 않은 명시적 참조 | [Query across resources](https://learn.microsoft.com/azure/azure-monitor/logs/cross-workspace-query) |
| Activity Log 알람 규칙 | 구독당 100개(증설 불가) | [Azure Monitor service limits](https://learn.microsoft.com/azure/azure-monitor/fundamentals/service-limits) |

규칙은 FDAI 구독에 배포되므로 그 구독의 규칙 수는 22 × (1 + N)입니다. 추가 워크스페이스 64개인 최악의
경우에도 1,430개로 5,000개보다 훨씬 적습니다. Terraform 출력 `mandatory_35_monitoring_readiness_warnings`는
계산된 규칙 수를 출력합니다. 필수 관제가 활성화된 상태에서 primary 워크스페이스만 구성되어 있으면 `INFO`
줄도 출력합니다.

**50개 이상 구독의 규모 산정.** 구독이 아니라 중앙 워크스페이스를 한 번씩만 나열합니다. 구독 50~500개를
담당하는 고객 워크스페이스 10개와 primary를 합치면 규칙 22 × 11 = 242개와 쿼리 그룹 두 개가 필요합니다.
잘림이나 스로틀링이 나타나지 않으면 `mandatory_la_workspace_group_size`는 `10`으로 유지합니다(사용자당
Query API는 30초에 200건 허용). 주간 커버리지 결과로 Activity Log가 어떤 나열된 워크스페이스로도 전송되지
않는 구독을 찾고, 고객 자체 Landing Zone 정책에서 전송 설정을 바로잡습니다. FDAI는 이 설정을 만들지 않습니다.

## 침해 조사: 기록으로 알 수 있는 것과 없는 것

FDAI는 아래 기록을 이어 사건으로 정리합니다. 누가 비밀 값을 조회했는지, Azure가 왜 허용했는지, 그 뒤에 키가
쓰였는지, 조치 기록이 있는지를 봅니다. 판정은 확인된 침해, 의심, 시도, 확인 필요, 대응, 정상 추정으로 나누고
추정은 추정이라고 표시합니다. 데이터베이스에는 판정과 짧은 근거만 저장합니다. 원본 기록은 Azure에 두고
보고서를 만들 때 다시 읽습니다.

읽을 수 없는 기록은 답하지 못한 질문과 함께 표시하며, "이상 없음"으로 세지 않습니다.

| 기록 | 답할 수 있는 질문 | 켜야 하는 것 | 끝까지 알 수 없는 것 |
|---|---|---|---|
| 구독 활동 로그 | 누가 키를 조회하고, 디스크 접근을 발급하고, 명령을 실행하고, 역할을 주었는지와 Azure가 거부했는지. 키를 교체하거나 접근을 회수했는지 | 구독 읽기 권한 | 단순 조회(`GET`), 돌려받은 값, 사용한 프로그램, 클러스터 안에서 입력한 명령 |
| 관리 그룹 활동 로그 | 구독보다 위에서 바뀐 정책과 역할 | 관리 그룹 읽기 권한 | - |
| 테넌트 활동 로그 | 누가 자신의 권한을 테넌트 전체로 높였는지 | 루트 범위의 모니터링 읽기 권한 | - |
| Microsoft Entra 로그인 로그 | 계정이 탈취됐는지, 어느 네트워크와 통신사에서 왔는지 | Entra 로그를 Log Analytics로 보내는 진단 설정 | 탈취된 토큰을 누가 가졌는지 |
| Microsoft Entra 감사 로그 | 누가 앱 비밀을 추가하거나 지웠는지 | 같은 진단 설정 | - |
| AI 서비스 요청 로그 | 키 조회 뒤 어느 주소에서 호출했는지, 호출이 계속되는지 | 계정마다 `RequestResponse` 진단 설정 | 두 키 중 어느 키를 썼는지, 호출한 주소 전체(끝자리는 가려짐), 요청 내용 |
| 저장소 요청 로그 | 계정 키나 공유 액세스 서명으로 서명한 요청이 왔는지 | Blob, 파일, 큐, 테이블 진단 설정 | 디스크 접근 링크로 내려받은 기록 |
| Key Vault 로그 | 누가 자격 증명 모음의 비밀을 읽었는지 | 자격 증명 모음마다 `AuditEvent` | - |
| App Service 감사 로그 | 누가 게시하려고 로그인했거나 관리 사이트에 접근했는지 | 앱마다 `AppServiceAuditLogs` | 관리 사이트에서 입력한 명령 |
| 역할 할당과 역할 정의 | 왜 허용됐는지(직접, 그룹, 상속, 기간 한정 역할) | 구독 읽기 권한. 그룹 이름은 디렉터리 읽기 권한 필요 | 그 시각의 역할 그대로의 모습. FDAI는 지금의 역할과 변경 기록을 합쳐 판단하고 그렇게 밝힙니다 |

이 기록에서 비롯되는 한계는 다음과 같습니다.

- **서비스 내부 로그:** Microsoft 조사관은 고객이 읽을 수 없는 로그를 쓸 수 있습니다. 그 로그에만 남는 사용은
  FDAI가 확인할 수 없습니다.
- **VPN, IoT, 메시징, 레지스트리 키:** 활동 로그에는 키를 조회한 사실만 남습니다. FDAI가 읽는 기록에는 그 키를
  쓴 흔적이 없으므로 사용 여부는 모름으로 둡니다.
- **Key Vault 안의 조회:** 의심 주체가 읽은 기록만 최대 30일 전까지 사건에 넣습니다. 나머지는 `EX-09`가
  판단합니다. Key Vault 안의 권한은 확인하지 않으므로 왜 읽을 수 있었는지는 모른다고 표시합니다.
- **이름 없는 키 교체:** 어느 키를 교체했는지 Azure가 남기지 않으면 두 키가 모두 교체된 것으로 보지 않습니다.
- **기록 보관 기간:** 활동 로그는 90일 전까지 읽을 수 있습니다. 그보다 오래된 일은 더 길게 보관하는 작업
  영역으로 로그를 보낸 경우에만 보입니다.

조사에는 Core의 관리 ID에 다음 권한이 필요합니다. 질문마다 필요한 최소 권한만 적었습니다. FDAI가 테넌트 권한을
직접 바꾸지는 않습니다.

| 확인할 내용 | 최소 권한 | 설치할 때 부여 | 부여하는 사람 |
|---|---|---|---|
| 구독 활동 로그, 역할 할당, 역할 정의, 위에서 상속된 역할 | 구독의 Reader | 예 | 구독 소유자 |
| Log Analytics 표 | 작업 영역이나 구독의 Log Analytics Reader | 예(모니터링하는 구독) | 구독 소유자 |
| 관리 그룹 활동 로그 | 해당 관리 그룹의 Reader | 모니터링 범위가 관리 그룹일 때만 | 관리 그룹 소유자 |
| 테넌트 활동 로그 | 루트 범위(`/`)의 Monitoring Reader | 아니요 | 이 작업을 위해 권한을 높인 전역 관리자 |
| 사용자 계정을 차단했는지, 세션을 끊었는지 | Microsoft Graph `User.Read.All`(`User.ReadBasic.All`로는 이 값을 읽을 수 없음) | 아니요 | 권한 있는 역할 관리자 |
| 앱이나 관리 ID를 차단했는지 | Microsoft Graph `Application.Read.All` | 아니요 | 권한 있는 역할 관리자 |

Reader가 없으면 Azure는 역할 조회에 오류 대신 빈 목록을 돌려줍니다. 그래서 FDAI는 자신의 권한을 먼저 확인하고,
읽을 수 없으면 "역할 없음"이 아니라 역할을 읽을 수 없다고 표시합니다.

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
  `(control_id, status, target_resource, actor)` 규칙 기반 병합 및 중복 건수 기록. 어떤 통제에도
  속하지 않는 Azure Monitor 메트릭 경보는 규칙과 리소스마다 알림이 따로 있고, Azure가 `Resolved`를
  보내면 끝납니다. 쿼리 경보와 통제 알림은 열린 상태로 남습니다.
- **알림 유실 방지:** 모든 Scheduled Query Rule은 상태 기반 알림을 `FdaiActor`, `FdaiTarget`,
  `FdaiDetail` 열로 나누므로, 열려 있는 알림은 같은 조합의 반복만 막습니다. 디스패처는 행위자별로
  반복을 병합합니다. 웹훅 발송 한도를 넘거나, 채널 차단기가 열려 있거나, HTTP 429를 받은 High 또는
  Critical 알림은 내구성 있는 발송 대기열에 최대 24시간 보관됩니다. 데이터베이스에 연결할 수 없으면
  한도를 넘은 알림은 즉시 발송하고, 차단기가 열린 채널의 알림은 발송하지 않습니다.

예시: `AOAI GeneratedTokens > 250k/15m -> EX-06 메트릭 알람 -> FDAI RiskGate(A3-E + DeploymentName + 7대 안전장치 + 실행 주체 분리 검증) -> DryRun=false Automation Runbook -> 독립 사후 검증 및 2단계 감사`.

## 정책 의존 비동작 가시화 및 운영 준비도(Readiness)

텔레메트리가 관측되지 않은 통제는 거짓 정상(`Compliant`)으로 표시되지 않고 `unobserved`로 기록됩니다.
Control Plane(`/api/v1/mandatory-monitoring/readiness`, `/api/v1/mandatory-monitoring/health`)과
Console BFF(`/api/v1/operations/mandatory-monitoring-readiness`, 운영 콘솔 `detection-readiness`
패널에 요약을 표시하고, 정의는 거버넌스 > 운영 규칙에 있으며, 실시간이 아닌 보고서는 그렇게
표시)는 `false_healthy_blocked = true`와 함께 통제별 `operational_state`
(`active`, `active_with_caveats`, `warming_up`, `needs_configuration`,
`degraded_telemetry_silence`, `disabled_by_policy`, `unobserved`), `overall_status`(`Blocker` 권장 사항이
존재할 때 거짓 정상을 차단하는 `blocked_by_configuration` 포함), 한영 `policy_advisories` 및 모든 통제의
한영 Azure 선행 조건을 노출합니다. PostgreSQL 연동 시(잘못된 DSN은 `pg_persistence_error` / `degraded_persistence`로
명시) 옵저버가 `azure_log_observer`의 실시간 활성 테이블 건수 및 조회 오류(`state_kv`
`observation-campaign:source:logs`, 30분 스냅샷을 24시간 침묵으로 오판하지 않음)를 자동 동기화하며, 스케줄러
활성화 후 주기 번들이 아직 도착하지 않은 경우 `collector_feed_unobserved` 경고를 명시합니다. 관제 서비스가
시작된 뒤 네 점검이 모두 한 번 끝날 때까지는 최대 35분 동안 `first_check_running = true`를 보고하며, 콘솔과 채팅은
그동안 관측되지 않은 통제를 고장이 아니라 확인 중으로 표시합니다. 주기 ARG 쿼리는
하위 `basicPublishingCredentialsPolicies` 리소스(`ARG_BASIC_AUTH_POLICIES_KQL`)를 직접 조회해 SCM/FTP
Basic Auth 상태를 정확히 반영하며, `/evaluate`는 주기 간 롤링 ARM 이력을 상관 분석하고 `al-05` Stopped 상태를
보강하며, 웹훅은 `Resolved`로 알림을 만들지 않으며 Defender(`Security` -> `ex-11`) 및 예산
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
| `FDAI_MANDATORY_MONITORING_ENABLED=false` 또는 `FDAI_MANDATORY_SCHEDULER_ENABLED=false` | 전체 / 주기 레인 | 옵저버 또는 3-Lane 스케줄러 비활성화(수동 `/evaluate` 또는 웹훅만 동작) | `/readiness` 및 `/health`에 `disabled_by_policy` 또는 `background_scheduler_disabled_by_policy` 표시 |
| `FDAI_MANDATORY_POLICY_PATH` / `FDAI_MANDATORY_POLICY_JSON` 읽기/파싱 실패 | 전체 | 빈 기본 정책으로 폴백 | `/readiness` 및 `/health`에 `policy_load_failed` 블로커와 원인 오류를 표시하고 모든 통제를 `needs_policy_configuration`으로 전환 |
| `enable_kudu_artifact_probe=false`(Opt-in 기본값) 또는 Private SCM | `pq-03` (3) | 신규 `.py`/`.ps1`/`.sh`, `^i[0-9a-z]{5}\b`, WebJobs, 실행 프로세스, Stopped trace 미점검 | `kudu_artifact_probe_disabled_by_policy` 경고 상시 표시(활성화 시 `approved_webjobs` 미설정 안내 및 Entra Bearer SCM 경로 필요) |
| `Microsoft.Web/sites/config/list/action` RBAC 미부여 | `pq-03` (2) | 주간 `WEBSITE_RUN_FROM_PACKAGE != 1` 점검이 ARM `appsettings/list` 조회 불가 | `pq-03` 외부 선행 조건에 표시(최소 권한 부여 및 `allowed_observer_principals` 등록) |
| 허용 목록 비어 있음(`cicd_principals`, `allowed_key_callers`, `allowed_rbac_callers`, `approved_ai_*`, `allowed_egress_*`) | `al-01..32`, `pq-02`, `pq-03`, `ex-03`, `ex-04` | 정상 CI/CD 또는 운영자 작업에서 오탐 발생 | `/readiness`가 `needs_configuration`으로 표시, Terraform 출력이 누락 변수 경고 |
| Azure Monitor Log Alerts v2 `P2D`(48시간) 상한 또는 14일 기준선 비어 있음 | `al-04`, `al-19`, `pq-01`, `ex-03`, `ex-08`, `ex-09`, `ex-10` | 네이티브 Azure Monitor KQL 알람은 48시간 기준선(`P2D` 최대)으로 동작하며, 완전한 14일 기준선과 48시간 초과 정지 앱 추적은 FDAI PostgreSQL 옵저버 또는 Microsoft Sentinel(`P14D`) 필요 | `prereq_azure_monitor_log_alert_p2d_limit`, `baseline_warmup` 권장 사항 및 `warming_up` 상태로 표시 |
| Entra ID P2 라이선스 또는 테넌트 수준 Entra 진단 설정 미연동 | `al-12`, `ex-01`, `ex-02`, `ex-07`, `ex-08`, `ex-13..15` | `AADUserRiskEvents`, `SigninLogs`, `AuditLogs`(테넌트 루트 `elevateAccess` 포함), SP/MI 로그인 테이블 공백(구독 Policy 배포 불가) | 24시간 침묵 시 `degraded_telemetry_silence` 표시, `/readiness` 및 Terraform 출력에 테넌트 선행 조건 경고 |
| Entra 조건부 액세스(CA) MFA 정책 미적용 | `ex-02` | MFA 없는 로그인은 탐지되나 사전 차단은 미동작 | `ex-02` 외부 선행 조건에 명시 |
| 기존 리소스 Azure Policy DINE Remediation Task 미실행 (6개 정책) | `pq-01`, `pq-03`, `ex-09`, `ex-10` | DINE은 신규 리소스에만 자동 적용되므로 기존 리소스 로그 누락 | DINE MI에 `Monitoring Contributor` + `Log Analytics Contributor` 자동 부여 후 6개 정책(Activity Log, App Service, 슬롯, Function App, Key Vault, AOAI) Remediation 1회 실행 |
| Azure Firewall 진단 로그 / VNet Flow Logs(`NTANetAnalytics`) 미활성 | `ex-04` | 아웃바운드 통신 테이블 공백(`AZFW*`, 레거시 `AzureDiagnostics`, `NTANetAnalytics`) | 24시간 침묵 워치독 및 `prereq_network_egress_telemetry`, `egress_paths_unwatched` 경고 표시 |
| Defender 비용 Opt-in 플랜(`AppServices`, `AI`) 또는 Continuous Export 비활성 | `ex-11`, `al-17` | Defender 기본 탐지 및 `SecurityAlert` KQL 알람(`ex-11-defender-high-medium-alerts`) 미동작 | Terraform `mandatory_35_monitoring_readiness_warnings` 및 `/readiness`에 표시 |
| `EX-06` Shadow/DryRun, `enable_mandatory_cost_runbook_rbac=false`, 폐쇄망 Automation PE/DNS, 또는 비용 데이터 지연 | `ex-06` | RiskGate 승인, 최소 권한 RBAC, 분리된 Webhook/`DSCAndHybridWorker` PE(`privatelink.azure-automation.net`) 또는 Hybrid Worker 구성 전까지 DryRun만 수행, 비용 데이터는 수 시간 지연 | Terraform 출력 및 `/readiness`에 표시, 즉각 탐지는 5분 사용량 메트릭 활용 |
| `mandatory_policy_enforcement_mode = "Audit"`(`"Deny"` 미전환) | `al-08`, `al-10`, `al-18`, `ex-04` | Azure Policy가 위반 기록만 남기고 리소스 생성을 차단하지 않음(`GuardWebAppVnetRouteAll`의 `"Deny"` 전환 시 VNet 미통합 사이트 생성도 차단됨) | Terraform 출력에 표시, 안정화 후 `"Deny"` 전환 |
| `FDAI_DATABASE_URL`/`FDAI_STATE_STORE_DSN` 미설정·잘못된 DSN 또는 양쪽 웹훅 인증 경로 모두 미설정 | `al-05`, `pq-01`, `pq-02`, `al-01..20` | 재시작 시 ARG 스냅샷/기준선 초기화, 잘못된 PG DSN 시 영속성 저하, `FDAI_MANDATORY_WEBHOOK_TOKEN`과 Entra `OperatorAuthenticator` JWT가 모두 미설정이면 웹훅이 HTTP `503`으로 거부됨 | 라이브 옵저버의 웹훅 인증 부재는 `/readiness` 및 Console UI에서 `Blocker`(`overall_status = blocked_by_configuration`)로 전환 표시, `mandatory_monitoring_core_service_config`를 `infra/services/core-control-plane`에 배선 |
| 구독 Activity Log를 직접 읽을 수 없고, 읽을 수 있는 나열된 워크스페이스로도 전송되지 않음 | Activity Log 기반 전체 통제 | 해당 구독은 판정 보류(`activity_log_not_routed`, `activity_log_workspace_unreadable`), Log Analytics 결과가 잘리면 주기 전체 보류(`la_result_truncated`) | `/status` 커버리지 카운터와 `activity_log_coverage_gap` `Warning` 권장 사항으로 표시; 워크스페이스를 `mandatory_log_analytics_workspaces`에 등록하고 `Log Analytics Reader`와 구독 `Reader`/`Monitoring Reader`를 부여하거나 고객 Landing Zone에서 전송 설정 수정 |
| Azure 구독당 Activity Log Alert 하드 한도(최대 100개) | `al-01..32` | 기본 배포가 118개 오퍼레이션을 36개 규칙(비용 런북 모듈 활성화 시 EX-06 Autoscale 확장 알람 1개 추가)으로 묶으므로 다른 Activity Log Alert가 63개를 넘는 구독에서는 `terraform apply` 시 `QuotaExceeded` 오류 발생(증설 불가), DINE 정책도 범위 내 다른 모든 구독에 동일한 36개를 배포. 이전 58개 구성에서 전환할 때는 한때 최대 94개가 필요할 수 있으므로 다른 규칙이 6개를 넘으면 먼저 여유를 확보 | `/readiness`의 `prereq_activity_log_100_rule_quota` 및 Terraform `mandatory_35_monitoring_readiness_warnings`에 표시; 적용 전 다른 규칙이 63개 이하인지 확인 |

## IaC 라우팅, 가드레일, 비용 알람

| 영역 | Terraform 항목 | 동작 |
|---|---|---|
| Activity Log Alert DINE | `enable_mandatory_activity_log_alert_dine`(기본 `true`, `enable_monitoring` 필요), `mandatory_dine_alert_resource_group_name` | `DineMandatoryActivityLogAlerts`가 범위 내 모든 구독에 Activity Log 알람 세트를 배포합니다. 이전 버전이 만든 규칙은 삭제하지 않으므로 직접 정리해야 합니다(현재 규칙에는 `fdai_rules_digest` 태그가 있음). 규칙, `al-NN` 이름, 라우팅은 `mandatory-activity-log-alerts` 모듈의 `dine_baseline` 출력(다이제스트 태그 포함, Terraform 관리 알람은 준수로 인정)에서만 가져옵니다. 리소스 그룹(기본값은 이 배포의 리소스 그룹 이름)은 모든 대상 구독에 미리 존재해야 합니다. |
| NSG 인바운드 가드레일 | `mandatory_nsg_open_inbound_policy_effect`(`Audit` 기본, `Deny`, `Disabled`) | `*`, `Any`, `Internet`, `0.0.0.0/0`에서 들어오는 인바운드 Allow 규칙(하위 및 인라인 규칙)을 표시합니다. |
| Management Group 배포 | `mandatory_policy_management_group_id`(기본 `null`) | 이니셔티브를 Management Group 범위에 할당해 모든 하위 구독에 적용합니다. `null`이면 구독 단위 할당을 유지합니다. |
| Event Hub 내보내기 | `mandatory_activity_log_event_hub_authorization_rule_id`, `mandatory_activity_log_event_hub_name` | Log Analytics와 함께 쓰는 선택적 두 번째 Activity Log DINE 대상입니다. |
| 강제 거부 가드레일 | `mandatory_enforce_hard_deny_guardrails`(기본 `true`) | Public IP, Storage 공유 키, `publicNetworkAccess`, Key Vault 제거 보호 Deny 할당을 강제 상태로 유지합니다. `false`는 `DoNotEnforce`로의 명시적 해제이며 `INFO [al-10]` 경고를 표시합니다. |
| AL-17 / AL-18 라우팅 | `mandatory_native_unfiltered_al17_al18_to_critical`(기본 `true`) | 네이티브 알람은 `requestbody`를 필터링할 수 없으므로 `false`이면 medium 그룹으로 낮추고, 필터링된 KQL 규칙(`pricingTier == Free`, `allow == true`)은 계속 critical로 페이징합니다. |
| Scheduled Query | `mandatory-scheduled-queries`, `mandatory_log_analytics_workspaces` | 필터링된 `al-17` / `al-18` KQL, `StatusCode` 401/429 기반 `ex-10` 동적 `AzureOpenAIRequests` 알람, `PQ-02` / `PQ-02b` CI/비-CI 분리를 제공하며, 나열된 워크스페이스마다 22개 규칙 세트를 만듭니다([다중 워크스페이스 커버리지](#다중-워크스페이스-커버리지)). |
| Action Group | `security_medium_action_group_id` 출력; `mandatory_logic_app_receiver_resource_id`, `mandatory_logic_app_receiver_callback_url` | 중간 등급 알람은 범용 그룹 대신 전용 `security_medium` 그룹(Teams + FDAI 웹훅, SMS 없음)을 사용합니다. 선택적 Logic App 수신기는 critical 및 medium 그룹에 연결되며 두 값을 함께 설정해야 합니다. |
| 예산 | `mandatory_budget_forecast_thresholds`(기본 `[50, 80, 100]`), `budget_forecasted_alert_thresholds` | EX-06 구독 예산은 임계값별 Forecasted 알림과 고정 100% Actual 알림을 보냅니다(Azure 최대 5개). 리소스 그룹 예산은 기존 90% / 100% Actual 알림에 같은 예측 단계를 추가합니다. |
| EX-06 사용량 급증 | `mandatory_monitored_vm_ids`, `usage_spike_alert_sensitivity`, `enable_app_service_scale_out_alert` | AOAI `AzureOpenAIRequests` 동적 급증, 선택적 VM `Percentage CPU` 급증, Autoscale `Scaleup/Action` Activity Log 알람을 모두 FDAI RiskGate로 보냅니다. |

알람 규칙은 조건을 묶기 위해 `azapi` 공급자를 사용하므로 업그레이드 후 `terraform init`을 다시 실행하세요.

`tftest` 스위트는 정책 이니셔티브, Activity Log Alert 라우팅, Scheduled Query 라우팅, 보안 Action Group,
예산 및 사용량 알람, Defender 플랜을 검증합니다.

## 다중 구독 일괄 배포 패턴

다중 구독 Landing Zone 환경에서는 `mandatory_policy_management_group_id`를 설정해
`mandatory_monitoring_baseline` Azure Policy 이니셔티브를 Management Group 범위에 할당합니다
(`mandatory_policy_enforcement_mode = "Audit"`으로 시작해 안정화 후 `"Deny"` 전환). 그러면 Activity Log
Alert DINE 정책이 중앙 보안 Log Analytics 워크스페이스와 FDAI Action Group을 가리키는 알람
세트를 각 구독에 배포합니다. 알람 리소스 그룹을 미리 만들고 기존 구독에는 Remediation Task를 실행하세요.
대상 구독은 Hub Control Plane 옵저버에 등록합니다. 구독이 이미 기존 중앙 워크스페이스로 Activity Log를 보내고
있다면 진단 설정을 추가하지 말고 해당 워크스페이스를 `mandatory_log_analytics_workspaces`에 나열합니다
([다중 워크스페이스 커버리지](#다중-워크스페이스-커버리지)).

## 알려진 제약

- **실제 Azure에서 아직 검증하지 않은 경로:** Event Hub 전달과 확장 등급 KQL의 결과입니다. Azure는 이 기준의
  네이티브 알람 규칙과 예약 쿼리를 모두 받아들입니다. 나머지는 먼저 테스트 구독에서 확인하세요.
- **AL-02 호출자:** Azure는 게시 자격 증명 조회를 `Microsoft.Web/sites/ListPublishingCredentials`로
  기록하며 호출자와 IP 주소를 남기지 않습니다. 알람 규칙에는 이 이름을 쓸 수 없으므로 FDAI 폴링과 예약
  쿼리만 이 조회를 알립니다. 호출자를 승인 목록과 비교할 수 없어 FDAI는 모든 조회를 알립니다.
- **AL-03 설정 조회:** 실제 시험에서 Azure는 애플리케이션 설정의 직접 조회(`Microsoft.Web/sites/config/appsettings/list`)를
  Activity Log에 남기지 않았으므로 FDAI가 알릴 수 없습니다.
- **요청 본문:** 본문이 필요한 규칙은 Azure가 본문을 남기지 않은 쓰기를 판단할 수 없습니다. 리소스 유형별
  누락 빈도는 실제 Azure에서 측정하지 않았습니다.
- **PQ-02 네이티브 슬롯 점검:** 네이티브 규칙은 새 슬롯과 기존 슬롯 수정을 구분하지 못합니다. 승인 목록에 없는
  슬롯을 비-CI/CD 호출자가 쓰면 알립니다.
- **PQ-03 배포 로그:** `AppServiceAuditLogs`는 모든 게시 로그인을 기록하므로 옵저버는 프로토콜로 거르지
  않습니다.
- **AL-14 누락 범주:** 진단 설정에서 범주를 끄지 않고 아예 뺀 경우는 보고하지 않습니다.
- **EX-01 네이티브 규칙:** 네이티브 쿼리는 엔진보다 단순합니다. 전체 판단은 엔진이 합니다.
- **EX-04 DNS 임계값:** 네이티브 DNS 쿼리 임계값은 10으로 고정되어 있습니다.
- **PQ-02 피어링과 경로:** VNet 피어링과 라우팅 테이블 변경은 수집하지 않습니다.
- **EX-06 비용 급증:** 비용 단계 평가는 예산 알람 웹훅으로만 예산 비율을 받으며, 레인은 Cost
  Management를 조회하지 않습니다.
- **EX-04 `vnetRouteAllEnabled`:** App Service route-all 플래그는 아직 실시간 레인에서 수집하지 않습니다.
- **Kudu 목록 깊이:** Kudu 프로브는 점검 대상 폴더마다 최상위 항목만 읽으며 하위 폴더를 재귀
  탐색하지 않습니다.

## 관련 문서

| 자세히 볼 주제 | 문서 |
|---|---|
| 핵심 탐지 루프 및 Finding 계약 | [observability-and-detection-ko.md](observability-and-detection-ko.md) |
| 준실시간 Azure 수집 경로 | [near-real-time-detection-paths-ko.md](near-real-time-detection-paths-ko.md) |
| 규칙 거버넌스 및 예외 등급 | [rule-governance-ko.md](rule-governance-ko.md) |
| FDAI 헌법 및 7대 안전장치 | [fdai-constitution-ko.md](../architecture/fdai-constitution-ko.md) |
