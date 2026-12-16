//! SRP submodule `part3_extended_security_rules` for enterprise multi-subscription security
//! posture coverage across Web Apps, Managed Disks/Snapshots, Databases, API Management,
//! Container Apps, WAF policies, Messaging, Redis Cache, Backup Vaults, Multi-Cloud S3,
//! Custom RBAC Role Definitions, and Platform Governance services.

use super::{LiveResource, RuleMeta};
use serde_json::{json, Value};

pub(super) const EXTENDED_SECURITY_RULES: &[RuleMeta] = &[
    RuleMeta {
        id: "adv.sec.webapp-https-tls",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "App Service · Function App HTTPS 전용, 최소 TLS 1.2 및 FTPS 차단 강화",
        title_en: "Enforce HTTPS-only, minimum TLS 1.2, and disable insecure FTP on App Service and Functions",
        description_ko: "HTTPS 전용 미설정, 구버전 TLS 허용 또는 평문 FTP 활성 상태의 웹앱·함수앱은 자격 증명 탈취 및 중간자 공격에 노출됩니다.",
        benefits_ko: "전송 구간 암호화 표준화 및 비인가 평문 배포 경로 차단",
        remediation_ko: "httpsOnly=true, siteConfig.minTlsVersion=1.2, siteConfig.ftpsState=Disabled 또는 FtpsOnly를 적용하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/app-service/configure-ssl-bindings",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.enforce-tls-https",
        action_label_ko: "웹앱 HTTPS·TLS 강화 PR",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:07 / MCSB DP-3",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["HTTPS 및 TLS 1.2 강제 설정 추가 비용 없음"],
        reliability_tradeoff_ko: "레거시 TLS 1.0/1.1 클라이언트 호출 여부 사전 확인 필요",
        odin_verdict_ko: "웹 경계 필수 암호화 통제; 구버전 클라이언트 부재 확인 후 즉시 적용",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "App Service · Function App",
    },
    RuleMeta {
        id: "adv.sec.disk-snapshot-public-access",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "관리 디스크 · 스냅샷 공용 네트워크 차단 및 Entra ID 데이터 접근 인증 강제",
        title_en: "Disable public network access and enforce Entra ID auth on Managed Disks and Snapshots",
        description_ko: "공용 네트워크 접근(networkAccessPolicy=AllowAll)이 열린 관리 디스크와 스냅샷은 SAS URL 유출 시 디스크 이미지 외부 반출 위험이 높습니다.",
        benefits_ko: "OS·데이터 디스크 이미지의 무단 인터넷 반출 차단 및 사설망 기반 접근 통제",
        remediation_ko: "networkAccessPolicy=DenyAll 또는 AllowPrivate, publicNetworkAccess=Disabled, dataAccessAuthMode=AzureActiveDirectory를 적용하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/virtual-machines/disks-enable-private-links-for-import-export-portal",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-public-access",
        action_label_ko: "디스크·스냅샷 공용 접근 차단",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:06 / MCSB NS-2",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["디스크 공용 접근 차단 설정 추가 비용 없음"],
        reliability_tradeoff_ko: "디스크 내보내기 작업 시 Disk Access 사설 링크 경로 확보 필요",
        odin_verdict_ko: "고빈도 디스크·스냅샷 자산의 SAS 유출 방지 핵심 통제",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "관리 디스크 · 스냅샷",
    },
    RuleMeta {
        id: "adv.sec.database-network-tls-auth",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "관리형·하이브리드 데이터베이스 공용 접근 차단, 최소 TLS 1.2 및 로컬 인증 제한",
        title_en: "Restrict public network access, enforce TLS 1.2, and harden auth across SQL, PostgreSQL, MySQL, Cosmos DB, and Arc SQL",
        description_ko: "공용 네트워크가 열려 있거나 구버전 TLS 또는 로컬 비밀번호 인증만 허용된 데이터베이스는 데이터 유출과 무차별 대입 공격 위험이 큽니다.",
        benefits_ko: "핵심 데이터 계층 사설망 격리 및 Entra ID 통합 인증 체계 확립",
        remediation_ko: "publicNetworkAccess=Disabled, minimalTlsVersion=1.2 이상 및 Entra ID 인증 전용 모드를 적용하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/azure-sql/database/security-overview",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-public-access",
        action_label_ko: "DB 공용 접근 차단·TLS 강화",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:06 / MCSB DP-3 · NS-2",
        cost_implication_tier: "low_cost_impact",
        cost_factors: &["Private Endpoint 연결 시 소액 시간당 과금"],
        reliability_tradeoff_ko: "애플리케이션 사설 DNS 해석 검증 후 공용 엔드포인트 비활성화 필요",
        odin_verdict_ko: "핵심 데이터 자산 최우선 격리 대상; 사설 엔드포인트 검증 후 즉시 적용",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "데이터베이스 (SQL · PG · MySQL · Cosmos · Arc SQL)",
    },
    RuleMeta {
        id: "adv.sec.apim-gateway-hardening",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "API Management 공용 노출 최소화 및 VNet 격리·최신 TLS 강제",
        title_en: "Harden API Management public exposure, VNet isolation, and TLS posture",
        description_ko: "VNet 격리 없이 공용 노출된 API Management 게이트웨이는 백엔드 API 스캔과 인증 우회 시도에 노출됩니다.",
        benefits_ko: "API 경계 제어 강화 및 내부 백엔드 서비스 직접 노출 차단",
        remediation_ko: "publicNetworkAccess=Disabled 또는 VNet Internal/External 통합과 TLS 1.2 이상을 강제하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/api-management/api-management-security-controls",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.restrict-network-access",
        action_label_ko: "APIM 네트워크·TLS 강화",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:06 / MCSB NS-2",
        cost_implication_tier: "low_cost_impact",
        cost_factors: &["VNet 통합은 지원 SKU 필요"],
        reliability_tradeoff_ko: "외부 소비자가 있는 경우 Application Gateway/WAF 전면 배치 후 전환",
        odin_verdict_ko: "API 관문 노출 점검; 공용 관리 평면과 데이터 평면 분리 권고",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "API Management",
    },
    RuleMeta {
        id: "adv.sec.containerapp-ingress-hardening",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "Container Apps · 환경 외부 인그레스 및 평문 HTTP 허용 차단",
        title_en: "Restrict external ingress and disallow insecure HTTP on Container Apps and Environments",
        description_ko: "내부 전용 워크로드가 외부 인그레스(external=true) 또는 평문 HTTP(allowInsecure=true)를 허용하면 무단 접근과 트래픽 도청 위험이 생깁니다.",
        benefits_ko: "컨테이너 워크로드 사설 인그레스 강제 및 TLS 종단 보안 확보",
        remediation_ko: "configuration.ingress.allowInsecure=false 및 내부 환경(vnetConfiguration.internal=true) 구성을 적용하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/container-apps/security-baseline",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.restrict-network-access",
        action_label_ko: "Container Apps 인그레스 강화",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:06 / MCSB NS-2",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["TLS 강제 설정 추가 비용 없음"],
        reliability_tradeoff_ko: "외부 공개 서비스는 Front Door/Application Gateway WAF 경유로 라우팅",
        odin_verdict_ko: "컨테이너 평문 트래픽 즉시 차단 및 내부 인그레스 기본값 적용",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "Container Apps · 환경",
    },
    RuleMeta {
        id: "adv.sec.waf-prevention-mode",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "WAF 정책 탐지(Detection) 전용 상태 점검 및 차단(Prevention) 모드 전환",
        title_en: "Ensure Application Gateway and Front Door WAF policies run in Prevention mode",
        description_ko: "WAF 정책이 비활성 상태이거나 Detection 모드에 머물러 있으면 SQLi·XSS·봇 공격을 실시간으로 차단하지 못합니다.",
        benefits_ko: "웹 경계 OWASP 핵심 공격 실시간 차단 및 노출 완화",
        remediation_ko: "policySettings.enabledState=Enabled 및 policySettings.mode=Prevention으로 전환하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/web-application-firewall/ag/ag-overview",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.enforce-waf-prevention",
        action_label_ko: "WAF Prevention 전환 PR",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:06 / MCSB NS-6",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["모드 전환에 따른 추가 과금 없음"],
        reliability_tradeoff_ko: "전환 전 7일간 WAF 로그 오탐(Exclusion) 검토 권장",
        odin_verdict_ko: "운영 웹 경계 WAF는 Prevention 모드 유지가 기본 보안 기준",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "WAF 정책 (App Gateway · Front Door)",
    },
    RuleMeta {
        id: "adv.sec.messaging-local-auth-tls",
        pillar: "security",
        subcategory: "ai_and_identity_governance",
        title_ko: "Service Bus · Event Hub · Event Grid 로컬 SAS 키 금지 및 공용 접근 차단",
        title_en: "Disable local SAS auth and restrict public network access on Service Bus, Event Hubs, and Event Grid",
        description_ko: "공유 액세스 키(disableLocalAuth=false)나 공용 네트워크 접근이 허용된 메시징 브로커는 키 유출 시 이벤트 주입·탈취 위험이 큽니다.",
        benefits_ko: "Managed Identity 기반 메시징 인증 표준화 및 사설망 격리",
        remediation_ko: "disableLocalAuth=true, publicNetworkAccess=Disabled, minimumTlsVersion=1.2를 적용하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/service-bus-messaging/service-bus-security-controls",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-local-auth",
        action_label_ko: "메시징 SAS 차단·사설화",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:05 / MCSB IM-1 · NS-2",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["로컬 인증 비활성화 추가 비용 없음"],
        reliability_tradeoff_ko: "생산자·소비자 워크로드의 Entra ID RBAC 역할 할당 사전 검증 필수",
        odin_verdict_ko: "이벤트 파이프라인 무결성 보호 핵심 통제",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "Service Bus · Event Hub · Event Grid",
    },
    RuleMeta {
        id: "adv.sec.cache-tls-public-access",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "Redis 캐시 비암호화 포트(6379) 차단, 최소 TLS 1.2 및 공용 접근 제한",
        title_en: "Disable non-SSL port, enforce TLS 1.2, and restrict public access on Redis Cache",
        description_ko: "비암호화 포트(enableNonSslPort=true) 또는 공용 접근이 열린 Redis 인스턴스는 세션 토큰 및 캐시 데이터 평문 노출 위험이 있습니다.",
        benefits_ko: "인메모리 세션·캐시 전송 암호화 및 사설망 격리",
        remediation_ko: "enableNonSslPort=false, minimumTlsVersion=1.2, publicNetworkAccess=Disabled를 적용하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/azure-cache-for-redis/cache-security-controls",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.enforce-tls-https",
        action_label_ko: "Redis TLS·공용 차단",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:07 / MCSB DP-3",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["비암호화 포트 차단 추가 비용 없음"],
        reliability_tradeoff_ko: "클라이언트 연결 문자열을 TLS 포트(6380)로 전환 후 적용",
        odin_verdict_ko: "평문 Redis 포트 즉시 비활성화 권고",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "Redis 캐시",
    },
    RuleMeta {
        id: "adv.sec.backup-vault-immutability",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "백업·복구 자격 증명 모음 불변성(Immutability) 잠금 및 일시 삭제 활성화",
        title_en: "Enable immutability lock and soft delete on Recovery Services and Backup Vaults",
        description_ko: "불변성 잠금 또는 일시 삭제가 꺼진 백업 볼트는 랜섬웨어·권한 탈취 시 백업 본체까지 영구 파기될 위험이 있습니다.",
        benefits_ko: "랜섬웨어 와이퍼 공격으로부터 복구 지점 무결성 보장",
        remediation_ko: "immutabilitySettings.state=Locked, softDeleteSettings.state=AlwaysOn 및 publicNetworkAccess=Disabled를 적용하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/backup/backup-azure-immutable-vault-concept",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.enable-backup-immutability",
        action_label_ko: "백업 볼트 불변성 강화",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:07 / MCSB BR-2",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["불변성 잠금 기능 자체 추가 비용 없음"],
        reliability_tradeoff_ko: "Locked 전환은 비가역적이므로 보존 기간 정책 검토 후 적용",
        odin_verdict_ko: "랜섬웨어 최후 방어선; 운영 백업 볼트 필수 통제",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "Recovery Services · Backup Vault",
    },
    RuleMeta {
        id: "adv.sec.multicloud-s3-public-access",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "연계 멀티클라우드 S3 버킷 퍼블릭 차단 및 와일드카드 버킷 정책 점검",
        title_en: "Block public access and remove wildcard principals on connected multi-cloud S3 buckets and policies",
        description_ko: "퍼블릭 접근 차단이 누락되거나 Principal:'*'를 허용하는 연계 S3 버킷은 즉각적인 대량 데이터 유출 경로가 됩니다.",
        benefits_ko: "하이브리드·멀티클라우드 객체 스토리지 노출 일괄 차단",
        remediation_ko: "publicAccessBlockConfiguration 전체 항목 활성화 및 버킷 정책의 와일드카드 Principal을 제거하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/defender-for-cloud/quickstart-onboard-aws",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-public-access",
        action_label_ko: "S3 퍼블릭 노출 차단 권고",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:06 / MCSB DP-2",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["버킷 정책 강화 추가 비용 없음"],
        reliability_tradeoff_ko: "정적 웹사이트 호스팅 버킷은 CDN OAC 경유로 전환 필요",
        odin_verdict_ko: "멀티클라우드 외부 노출 최우선 차단 항목",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "연계 S3 버킷 · 정책",
    },
    RuleMeta {
        id: "adv.sec.custom-role-wildcard",
        pillar: "security",
        subcategory: "ai_and_identity_governance",
        title_ko: "사용자 지정 RBAC 역할 정의의 와일드카드('*') 광범위 권한 제거",
        title_en: "Remove wildcard control-plane actions from custom RBAC role definitions",
        description_ko: "actions에 '*' 또는 'Microsoft.Authorization/*'가 포함된 사용자 지정 역할은 최소 권한 원칙을 위반하고 권한 상승 경로를 만듭니다.",
        benefits_ko: "구독·관리그룹 단위 권한 상승 폭탄 반경 최소화",
        remediation_ko: "필요한 리소스 공급자별 명시적 Action 목록으로 축소하고 최소 권한 모델로 재정의하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/role-based-access-control/custom-roles",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.tighten-custom-rbac-role",
        action_label_ko: "사용자 지정 RBAC 최소 권한 적용",
        automation_mode: "fix_pr",
        risk_tier: "A3",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:05 / MCSB PA-7",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["RBAC 역할 축소 추가 비용 없음"],
        reliability_tradeoff_ko: "할당된 주체의 최근 30일 Activity Log 호출 권한 대조 후 축소",
        odin_verdict_ko: "권한 상승 직결 통제; Owner/Authorization 와일드카드 즉시 검토",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "RBAC 역할 정의",
    },
    RuleMeta {
        id: "adv.sec.data-governance-hardening",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "코드 서명 · Purview · AI Search · 자동화 · IoT 리소스 공용 노출 및 로컬 인증 차단",
        title_en: "Restrict public access and local auth on Code Signing, Purview, AI Search, Automation, Data Factory, and IoT resources",
        description_ko: "공급망 코드 서명, 데이터 카탈로그(Purview), 검색 인덱스, 자동화 파이프라인이 공용 네트워크에 노출되면 연쇄 침해 위험이 높습니다.",
        benefits_ko: "공급망·자동화·검색·데이터 거버넌스 평면 사설망 격리 및 키리스 인증",
        remediation_ko: "publicNetworkAccess=Disabled 및 disableLocalAuth=true(지원 서비스)를 적용하고 Private Endpoint를 연결하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/security/benchmarks/overview",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-public-access",
        action_label_ko: "거버넌스·자동화 평면 격리",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:06 / MCSB NS-2 · IM-1",
        cost_implication_tier: "low_cost_impact",
        cost_factors: &["Private Endpoint 연결 시 소액 과금"],
        reliability_tradeoff_ko: "CI/CD·통합 런타임 사설망 경유 검증 후 공용 차단 적용",
        odin_verdict_ko: "고위험 플랫폼 서비스 사설망 일괄 표준화 권고",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "코드 서명 · Purview · AI Search · 자동화 · IoT",
    },
    RuleMeta {
        id: "adv.sec.network-perimeter-hardening",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "네트워크 경계(App Gateway · Firewall · CDN · VPN Gateway) 보안 정책 및 최신 TLS 강제",
        title_en: "Harden Application Gateway, Azure Firewall, CDN/Front Door, and VNet Gateway security posture",
        description_ko: "WAF 비활성 또는 구버전 TLS 정책을 사용하는 App Gateway, Threat Intel Alert/Deny 미설정 Firewall, HTTPS 미강제 CDN/VPN 경계는 외부 침입의 1차 진입 경로가 됩니다.",
        benefits_ko: "L4/L7 경계 방어 계층 표준화 및 위협 인텔리전스 자동 차단",
        remediation_ko: "App Gateway WAF Prevention 및 TLS 1.2+, Firewall ThreatIntelMode=Deny, CDN HTTPS 강제 및 VNet Gateway IKEv2/최신 암호화 정책을 적용하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/firewall/overview",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.enforce-tls-https",
        action_label_ko: "네트워크 경계 보안 강화",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:06 / MCSB NS-1 · NS-6",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["기존 방화벽·게이트웨이 보안 정책 전환 추가 비용 없음"],
        reliability_tradeoff_ko: "WAF/Firewall Deny 전환 전 오탐 로그 검토 권장",
        odin_verdict_ko: "엔터프라이즈 인바운드 경계 필수 통제; 사전 로그 검증 후 즉시 적용",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "App Gateway · Firewall · CDN · VPN Gateway",
    },
    RuleMeta {
        id: "adv.sec.app-config-and-paas-isolation",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "App Configuration 및 보조 PaaS(Static Web App · SignalR · IoT DPS · Digital Twins · Container Job) 사설망·인증 강화",
        title_en: "Restrict public access and local auth on App Configuration, Static Web Apps, SignalR, IoT DPS, Digital Twins, and Container Jobs",
        description_ko: "구성 저장소(App Configuration)와 실시간 메시징·IoT·스트림 처리 PaaS에 공용 접근이나 로컬 액세스 키 인증이 열려 있으면 설정 유출 및 횡적 이동 경로로 악용됩니다.",
        benefits_ko: "애플리케이션 구성·보조 PaaS 표면의 키리스 Entra ID 인증 및 사설망 격리",
        remediation_ko: "publicNetworkAccess=Disabled 및 disableLocalAuth=true(지원 서비스)를 적용하고 Private Endpoint 경유 접근으로 전환하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/azure-app-configuration/concept-private-endpoint",
        impact: "medium",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-public-access",
        action_label_ko: "App Config·보조 PaaS 격리",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:06 / MCSB NS-2 · IM-1",
        cost_implication_tier: "low_cost_impact",
        cost_factors: &["Private Endpoint 연결 시 소액 과금"],
        reliability_tradeoff_ko: "애플리케이션 관리 ID 권한 부여 확인 후 로컬 키 비활성화",
        odin_verdict_ko: "보조 PaaS 사각지대 해소를 위한 일괄 사설망 격리 권고",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        pricing_basis: None,
        target_resource_label_ko: "App Config · Static Web · SignalR · IoT DPS · Container Job",
    },
];

/// Returns `true` when `raw` represents a TLS protocol version below 1.2 (or missing/none).
/// Accepts `1.2`, `1.3`, `TLS1_2`, `TLS1_3`, `TLSv1_2`, `TLSv1_3`, `1_2`, `1_3` case-insensitively
/// so TLS 1.3 or alternate Azure ARM spellings never trigger false positives.
pub(super) fn is_weak_tls_version(raw: &str) -> bool {
    let norm = raw.trim().to_ascii_lowercase().replace(['-', '.'], "_");
    !matches!(
        norm.as_str(),
        "1_2" | "1_3" | "tls1_2" | "tls1_3" | "tlsv1_2" | "tlsv1_3" | "tls_1_2" | "tls_1_3"
    )
}

fn principal_has_wildcard(principal: &Value) -> bool {
    match principal {
        Value::String(s) => s.trim() == "*",
        Value::Array(arr) => arr.iter().any(|v| v.as_str().is_some_and(|s| s.trim() == "*")),
        Value::Object(map) => map.iter().any(|(k, v)| {
            let kl = k.to_ascii_lowercase();
            (kl == "aws" || kl == "canonicaluser" || kl == "federated" || kl == "*")
                && principal_has_wildcard(v)
        }),
        _ => false,
    }
}

fn policy_doc_has_allow_wildcard(doc: &Value) -> bool {
    let stmts = doc.get("Statement").or_else(|| doc.get("statement"));
    let check_stmt = |stmt: &Value| -> bool {
        let effect = stmt
            .get("Effect")
            .or_else(|| stmt.get("effect"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !effect.eq_ignore_ascii_case("Allow") {
            return false;
        }
        stmt.get("Principal")
            .or_else(|| stmt.get("principal"))
            .is_some_and(principal_has_wildcard)
    };
    match stmts {
        Some(Value::Array(arr)) => arr.iter().any(check_stmt),
        Some(obj @ Value::Object(_)) => check_stmt(obj),
        _ => false,
    }
}

/// Structurally parses an S3 bucket/policy resource property payload to detect ONLY
/// `Effect: "Allow"` statements with a wildcard principal (`"*"` or `{"AWS": "*"}`),
/// eliminating false positives on `Effect: "Deny"` HTTPS-enforcement policies and false negatives
/// on object-form `{"AWS": "*"}` principals.
fn has_s3_allow_wildcard_principal(props: &Value) -> bool {
    let candidates = [
        props.get("policy"),
        props.get("Policy"),
        props.get("policyDocument"),
        Some(props),
    ];
    for cand in candidates.into_iter().flatten() {
        match cand {
            Value::Object(_) => {
                if policy_doc_has_allow_wildcard(cand) {
                    return true;
                }
            }
            Value::String(s) => {
                if let Ok(parsed) = serde_json::from_str::<Value>(s) {
                    if policy_doc_has_allow_wildcard(&parsed) {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn is_dangerous_rbac_wildcard_action(raw: &str, is_data_action: bool) -> bool {
    let t = raw.trim().to_ascii_lowercase();
    if matches!(
        t.as_str(),
        "*" | "*/*" | "*/write" | "*/delete" | "microsoft.authorization/*" | "microsoft.keyvault/*"
    ) {
        return true;
    }
    if is_data_action {
        t == "microsoft.keyvault/vaults/*"
            || t == "microsoft.keyvault/vaults/secrets/*"
            || t == "microsoft.storage/storageaccounts/blobservices/containers/blobs/*"
            || t == "microsoft.storage/*"
    } else {
        false
    }
}

pub(super) fn eval_extended_security_rule(
    rule_id: &str,
    res: &LiveResource,
) -> Option<(bool, f64, f64, Value)> {
    let p = &res.props;
    match rule_id {
        "adv.sec.webapp-https-tls" => {
            if !matches!(
                res.resource_type.as_str(),
                "compute.web-app" | "compute.function" | "compute.app-slot"
            ) {
                return None;
            }
            let https_only = p.get("httpsOnly").and_then(Value::as_bool).unwrap_or(false);
            let min_tls = p
                .pointer("/siteConfig/minTlsVersion")
                .and_then(Value::as_str)
                .unwrap_or("1.0");
            let ftps = p
                .pointer("/siteConfig/ftpsState")
                .and_then(Value::as_str)
                .unwrap_or("AllAllowed");
            let weak_tls = is_weak_tls_version(min_tls);
            let insecure_ftp = ftps.eq_ignore_ascii_case("AllAllowed");
            Some((
                !https_only || weak_tls || insecure_ftp,
                0.0,
                0.0,
                json!({
                    "httpsOnly": https_only,
                    "minTlsVersion": min_tls,
                    "ftpsState": ftps
                }),
            ))
        }
        "adv.sec.disk-snapshot-public-access" => {
            if !matches!(res.resource_type.as_str(), "disk" | "disk-snapshot") {
                return None;
            }
            let net_policy = p
                .get("networkAccessPolicy")
                .and_then(Value::as_str)
                .unwrap_or("AllowAll");
            let pna = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let auth_mode = p
                .get("dataAccessAuthMode")
                .and_then(Value::as_str)
                .unwrap_or("None");
            let exposed = net_policy.eq_ignore_ascii_case("AllowAll")
                || !pna.eq_ignore_ascii_case("Disabled");
            let non_aad = !auth_mode.eq_ignore_ascii_case("AzureActiveDirectory");
            Some((
                exposed || non_aad,
                0.0,
                0.0,
                json!({
                    "networkAccessPolicy": net_policy,
                    "publicNetworkAccess": pna,
                    "dataAccessAuthMode": auth_mode
                }),
            ))
        }
        "adv.sec.database-network-tls-auth" => {
            if !matches!(
                res.resource_type.as_str(),
                "sql-server"
                    | "sql-managed-instance"
                    | "postgresql-server"
                    | "mysql-server"
                    | "nosql-database"
                    | "arc-sql-server"
                    | "data-explorer-cluster"
            ) {
                return None;
            }
            let pna = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let min_tls = p
                .get("minimalTlsVersion")
                .or_else(|| p.get("minimumTlsVersion"))
                .and_then(Value::as_str)
                .unwrap_or("1.2");
            let weak_tls = min_tls.contains("1.0")
                || min_tls.contains("1.1")
                || min_tls.eq_ignore_ascii_case("None");
            let pub_open = !pna.eq_ignore_ascii_case("Disabled");
            Some((
                pub_open || weak_tls,
                0.0,
                0.0,
                json!({
                    "publicNetworkAccess": pna,
                    "minimalTlsVersion": min_tls
                }),
            ))
        }
        "adv.sec.apim-gateway-hardening" => {
            if res.resource_type != "api-gateway" {
                return None;
            }
            let pna = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let vnet_type = p
                .get("virtualNetworkType")
                .and_then(Value::as_str)
                .unwrap_or("None");
            let unisolated =
                !pna.eq_ignore_ascii_case("Disabled") && vnet_type.eq_ignore_ascii_case("None");
            Some((
                unisolated,
                0.0,
                0.0,
                json!({
                    "publicNetworkAccess": pna,
                    "virtualNetworkType": vnet_type
                }),
            ))
        }
        "adv.sec.containerapp-ingress-hardening" => {
            if !matches!(
                res.resource_type.as_str(),
                "compute.container-app" | "compute.container-app-environment"
            ) {
                return None;
            }
            let allow_insecure = p
                .pointer("/configuration/ingress/allowInsecure")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let external = p
                .pointer("/configuration/ingress/external")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let env_internal = p
                .pointer("/vnetConfiguration/internal")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let violated = if res.resource_type == "compute.container-app-environment" {
                !env_internal
            } else {
                allow_insecure || external
            };
            Some((
                violated,
                0.0,
                0.0,
                json!({
                    "allowInsecure": allow_insecure,
                    "externalIngress": external,
                    "vnetInternal": env_internal
                }),
            ))
        }
        "adv.sec.waf-prevention-mode" => {
            if !matches!(
                res.resource_type.as_str(),
                "network.waf-policy" | "network.front-door-waf-policy"
            ) {
                return None;
            }
            let mode = p
                .pointer("/policySettings/mode")
                .and_then(Value::as_str)
                .unwrap_or("Detection");
            let enabled = p
                .pointer("/policySettings/enabledState")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let non_preventing = !mode.eq_ignore_ascii_case("Prevention")
                || !enabled.eq_ignore_ascii_case("Enabled");
            Some((
                non_preventing,
                0.0,
                0.0,
                json!({
                    "mode": mode,
                    "enabledState": enabled
                }),
            ))
        }
        "adv.sec.messaging-local-auth-tls" => {
            if !matches!(
                res.resource_type.as_str(),
                "service-bus-namespace"
                    | "event-hub"
                    | "event-grid-namespace"
                    | "event-grid-topic"
                    | "event-topic"
            ) {
                return None;
            }
            let disable_local = p
                .get("disableLocalAuth")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let pna = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let min_tls = p
                .get("minimumTlsVersion")
                .and_then(Value::as_str)
                .unwrap_or("1.2");
            let weak_tls = min_tls == "1.0" || min_tls == "1.1";
            Some((
                !disable_local || !pna.eq_ignore_ascii_case("Disabled") || weak_tls,
                0.0,
                0.0,
                json!({
                    "disableLocalAuth": disable_local,
                    "publicNetworkAccess": pna,
                    "minimumTlsVersion": min_tls
                }),
            ))
        }
        "adv.sec.cache-tls-public-access" => {
            if !matches!(res.resource_type.as_str(), "cache" | "redis-enterprise") {
                return None;
            }
            let non_ssl = p
                .get("enableNonSslPort")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let pna = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let min_tls = p
                .get("minimumTlsVersion")
                .and_then(Value::as_str)
                .unwrap_or("1.2");
            let weak_tls = min_tls == "1.0" || min_tls == "1.1";
            Some((
                non_ssl || !pna.eq_ignore_ascii_case("Disabled") || weak_tls,
                0.0,
                0.0,
                json!({
                    "enableNonSslPort": non_ssl,
                    "publicNetworkAccess": pna,
                    "minimumTlsVersion": min_tls
                }),
            ))
        }
        "adv.sec.backup-vault-immutability" => {
            if res.resource_type != "backup-vault" {
                return None;
            }
            let immut = p
                .pointer("/securitySettings/immutabilitySettings/state")
                .and_then(Value::as_str)
                .unwrap_or("Disabled");
            let soft_del = p
                .pointer("/securitySettings/softDeleteSettings/state")
                .and_then(Value::as_str)
                .unwrap_or("On");
            let pna = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let violated = !immut.eq_ignore_ascii_case("Locked")
                || soft_del.eq_ignore_ascii_case("Off")
                || !pna.eq_ignore_ascii_case("Disabled");
            Some((
                violated,
                0.0,
                0.0,
                json!({
                    "immutabilityState": immut,
                    "softDeleteState": soft_del,
                    "publicNetworkAccess": pna
                }),
            ))
        }
        "adv.sec.multicloud-s3-public-access" => {
            if !matches!(
                res.resource_type.as_str(),
                "multicloud.s3-bucket" | "multicloud.s3-bucket-policy"
            ) {
                return None;
            }
            let pab = p.get("publicAccessBlockConfiguration");
            let block_acls = pab
                .and_then(|v| v.get("blockPublicAcls"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let ignore_acls = pab
                .and_then(|v| v.get("ignorePublicAcls"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let block_policy = pab
                .and_then(|v| v.get("blockPublicPolicy"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let restrict_buckets = pab
                .and_then(|v| v.get("restrictPublicBuckets"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let all_pab_blocked = block_acls && ignore_acls && block_policy && restrict_buckets;
            let wildcard_principal = has_s3_allow_wildcard_principal(p);
            let violated = if res.resource_type == "multicloud.s3-bucket-policy" {
                wildcard_principal
            } else {
                !all_pab_blocked || wildcard_principal
            };
            Some((
                violated,
                0.0,
                0.0,
                json!({
                    "blockPublicAcls": block_acls,
                    "ignorePublicAcls": ignore_acls,
                    "blockPublicPolicy": block_policy,
                    "restrictPublicBuckets": restrict_buckets,
                    "wildcardPrincipal": wildcard_principal
                }),
            ))
        }
        "adv.sec.custom-role-wildcard" => {
            if res.resource_type != "authorization.role-definition" {
                return None;
            }
            let role_type = p.get("type").and_then(Value::as_str).unwrap_or("");
            if !role_type.eq_ignore_ascii_case("CustomRole") {
                return Some((false, 0.0, 0.0, json!({ "roleType": role_type })));
            }
            let has_wildcard = p
                .get("permissions")
                .and_then(Value::as_array)
                .is_some_and(|perms| {
                    perms.iter().any(|perm| {
                        let bad_action = perm
                            .get("actions")
                            .and_then(Value::as_array)
                            .is_some_and(|acts| {
                                acts.iter()
                                    .filter_map(Value::as_str)
                                    .any(|a| is_dangerous_rbac_wildcard_action(a, false))
                            });
                        let bad_data_action = perm
                            .get("dataActions")
                            .and_then(Value::as_array)
                            .is_some_and(|acts| {
                                acts.iter()
                                    .filter_map(Value::as_str)
                                    .any(|a| is_dangerous_rbac_wildcard_action(a, true))
                            });
                        bad_action || bad_data_action
                    })
                });
            Some((
                has_wildcard,
                0.0,
                0.0,
                json!({
                    "roleType": role_type,
                    "hasWildcardAction": has_wildcard
                }),
            ))
        }
        "adv.sec.data-governance-hardening" => {
            if !matches!(
                res.resource_type.as_str(),
                "code-signing-account"
                    | "data-governance-account"
                    | "fabric-capacity"
                    | "search-service"
                    | "workflow.logic-app"
                    | "automation-account"
                    | "iot-hub"
            ) {
                return None;
            }
            let pna = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let disable_local = p
                .get("disableLocalAuth")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            Some((
                !pna.eq_ignore_ascii_case("Disabled") || !disable_local,
                0.0,
                0.0,
                json!({
                    "publicNetworkAccess": pna,
                    "disableLocalAuth": disable_local
                }),
            ))
        }
        "adv.sec.network-perimeter-hardening" => {
            if !matches!(
                res.resource_type.as_str(),
                "network.application-gateway"
                    | "network.firewall"
                    | "network.firewall-policy"
                    | "network.cdn-profile"
                    | "network.virtual-network-gateway"
            ) {
                return None;
            }
            let violated = match res.resource_type.as_str() {
                "network.application-gateway" => {
                    let waf_enabled = p
                        .pointer("/webApplicationFirewallConfiguration/enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                        || p.pointer("/firewallPolicy/id").and_then(Value::as_str).is_some();
                    let min_tls = p
                        .pointer("/sslPolicy/minProtocolVersion")
                        .and_then(Value::as_str)
                        .unwrap_or("TLSv1_0");
                    !waf_enabled || min_tls.contains("1_0") || min_tls.contains("1_1")
                }
                "network.firewall" | "network.firewall-policy" => {
                    let ti = p
                        .get("threatIntelMode")
                        .and_then(Value::as_str)
                        .unwrap_or("Off");
                    !(ti.eq_ignore_ascii_case("Deny") || ti.eq_ignore_ascii_case("Alert"))
                }
                _ => {
                    let pna = p
                        .get("publicNetworkAccess")
                        .and_then(Value::as_str)
                        .unwrap_or("Enabled");
                    let min_tls = p
                        .get("minimumTlsVersion")
                        .and_then(Value::as_str)
                        .unwrap_or("1.2");
                    min_tls.contains("1.0")
                        || min_tls.contains("1.1")
                        || (res.resource_type == "network.virtual-network-gateway"
                            && p.get("enablePrivateIpAddress").and_then(Value::as_bool) == Some(false)
                            && !pna.eq_ignore_ascii_case("Disabled"))
                }
            };
            Some((
                violated,
                0.0,
                0.0,
                json!({
                    "resource_type": res.resource_type,
                    "threatIntelMode": p.get("threatIntelMode").and_then(Value::as_str).unwrap_or(""),
                    "wafPolicyLinked": p.pointer("/firewallPolicy/id").and_then(Value::as_str).is_some()
                }),
            ))
        }
        "adv.sec.app-config-and-paas-isolation" => {
            if !matches!(
                res.resource_type.as_str(),
                "application-configuration"
                    | "compute.container-app-job"
                    | "static-web-app"
                    | "realtime-messaging-service"
                    | "digital-twins-instance"
                    | "iot-dps"
                    | "communication-service"
                    | "stream-analytics-job"
            ) {
                return None;
            }
            let pna = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let disable_local = p
                .get("disableLocalAuth")
                .and_then(Value::as_bool)
                .unwrap_or(res.resource_type != "application-configuration");
            let violated = !pna.eq_ignore_ascii_case("Disabled") || !disable_local;
            Some((
                violated,
                0.0,
                0.0,
                json!({
                    "publicNetworkAccess": pna,
                    "disableLocalAuth": disable_local
                }),
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_res(resource_type: &str, name: &str, props: Value) -> LiveResource {
        LiveResource {
            resource_id: format!("/subscriptions/0000/resourceGroups/rg/providers/test/{name}"),
            resource_type: resource_type.to_string(),
            name: name.to_string(),
            resource_group: "rg".to_string(),
            location: "koreacentral".to_string(),
            last_seen: "2026-01-01T00:00:00Z".to_string(),
            doc: json!({}),
            props,
            tags: json!({}),
            sku_name: "Standard".to_string(),
            sku_tier: "Standard".to_string(),
            status: "healthy".to_string(),
            zones: Vec::new(),
        }
    }

    #[test]
    fn tls_version_check_accepts_tls_1_3_and_rejects_legacy() {
        assert!(!is_weak_tls_version("TLS1_2"));
        assert!(!is_weak_tls_version("TLS1_3"));
        assert!(!is_weak_tls_version("1.3"));
        assert!(!is_weak_tls_version("TLSv1_3"));
        assert!(is_weak_tls_version("TLS1_0"));
        assert!(is_weak_tls_version("TLS1_1"));
        assert!(is_weak_tls_version("1.0"));
        assert!(is_weak_tls_version("None"));
    }

    #[test]
    fn s3_policy_distinguishes_deny_https_enforcement_from_allow_object_wildcard() {
        // DenyInsecureTransport best-practice policy MUST NOT be flagged (FP elimination)
        let deny_policy = mk_res(
            "multicloud.s3-bucket-policy",
            "secure-bucket-policy",
            json!({
                "policy": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Sid": "DenyInsecureTransport",
                        "Effect": "Deny",
                        "Principal": "*",
                        "Action": "s3:*",
                        "Resource": "arn:aws:s3:::secure-bucket/*"
                    }]
                }
            }),
        );
        let (violated, _, _, _) =
            eval_extended_security_rule("adv.sec.multicloud-s3-public-access", &deny_policy)
                .expect("s3 policy evaluated");
        assert!(!violated, "Deny Principal:* must never trigger public access FP");

        // Object-form Principal: {"AWS": "*"} with Effect: Allow MUST be flagged (FN elimination)
        let allow_obj_wildcard = mk_res(
            "multicloud.s3-bucket-policy",
            "public-bucket-policy",
            json!({
                "policy": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "AWS": "*" },
                        "Action": "s3:GetObject"
                    }]
                }
            }),
        );
        let (violated, _, _, _) = eval_extended_security_rule(
            "adv.sec.multicloud-s3-public-access",
            &allow_obj_wildcard,
        )
        .expect("s3 policy evaluated");
        assert!(violated, "Allow Principal:{{\"AWS\":\"*\"}} must be detected");

        // Partial PublicAccessBlock (missing blockPublicPolicy) MUST be flagged (FN elimination)
        let partial_pab = mk_res(
            "multicloud.s3-bucket",
            "partial-pab-bucket",
            json!({
                "publicAccessBlockConfiguration": {
                    "blockPublicAcls": true,
                    "ignorePublicAcls": true,
                    "blockPublicPolicy": false,
                    "restrictPublicBuckets": true
                }
            }),
        );
        let (violated, _, _, _) =
            eval_extended_security_rule("adv.sec.multicloud-s3-public-access", &partial_pab)
                .expect("s3 bucket evaluated");
        assert!(violated, "Incomplete PublicAccessBlock must be flagged");
    }

    #[test]
    fn containerapp_env_missing_vnet_and_custom_role_data_actions_detected() {
        let public_cae = mk_res("compute.container-app-environment", "cae-public", json!({}));
        let (violated, _, _, _) =
            eval_extended_security_rule("adv.sec.containerapp-ingress-hardening", &public_cae)
                .expect("cae evaluated");
        assert!(
            violated,
            "Container App Environment without vnetConfiguration.internal=true must fail closed"
        );

        let data_wildcard_role = mk_res(
            "authorization.role-definition",
            "kv-all-secrets-role",
            json!({
                "type": "CustomRole",
                "permissions": [{
                    "actions": ["Microsoft.KeyVault/vaults/read"],
                    "dataActions": ["Microsoft.KeyVault/vaults/secrets/*"]
                }]
            }),
        );
        let (violated, _, _, _) =
            eval_extended_security_rule("adv.sec.custom-role-wildcard", &data_wildcard_role)
                .expect("custom role evaluated");
        assert!(violated, "CustomRole with wildcard dataActions must be detected");
    }
}
