// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
        title_ko: "웹앱과 함수 앱에 HTTPS와 TLS 1.2 적용, 암호화 없는 FTP 끄기",
        title_en: "Require HTTPS and TLS 1.2 on web and function apps and turn off plain FTP",
        description_ko: "HTTPS가 아닌 접속, 오래된 TLS, 암호화하지 않는 FTP를 허용하면 로그인 정보가 새거나 통신을 가로채일 수 있습니다.",
        benefits_ko: "앱과 주고받는 데이터가 모두 암호화되고, 암호화하지 않는 배포 경로가 닫힙니다.",
        remediation_ko: "HTTPS만 허용하고, 최소 TLS 버전을 1.2로, FTP를 '사용 안 함'이나 'FTPS만'으로 바꾸세요.",
        learn_more_url: "https://learn.microsoft.com/azure/app-service/configure-ssl-bindings",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.enforce-tls-https",
        action_label_ko: "웹앱 HTTPS와 TLS 적용",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:07 / MCSB DP-3",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["이 설정에는 추가 비용이 없습니다."],
        reliability_tradeoff_ko: "TLS 1.0이나 1.1로 접속하는 오래된 프로그램이 있는지 먼저 확인하세요.",
        odin_verdict_ko: "오래된 프로그램이 없으면 바로 적용하는 것이 좋습니다.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "App Service · Function App",
    },
    RuleMeta {
        id: "adv.sec.disk-snapshot-public-access",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "디스크와 스냅샷의 공용 네트워크 접근 끄기",
        title_en: "Turn off public network access to disks and snapshots",
        description_ko: "공용 네트워크 접근이 열린 디스크와 스냅샷은 다운로드 주소(SAS URL)가 새면 내용 전체가 외부로 나갈 수 있습니다.",
        benefits_ko: "디스크 내용을 인터넷으로 빼내지 못하고 내부 네트워크에서만 접근합니다.",
        remediation_ko: "디스크와 스냅샷의 네트워크 접근을 '모두 거부'나 '프라이빗만'으로, 공용 네트워크 접근을 '사용 안 함'으로, 데이터 접근 인증을 Entra ID로 바꾸세요.",
        learn_more_url: "https://learn.microsoft.com/azure/virtual-machines/disks-enable-private-links-for-import-export-portal",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-public-access",
        action_label_ko: "디스크와 스냅샷 공용 접근 끄기",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:06 / MCSB NS-2",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["이 설정에는 추가 비용이 없습니다."],
        reliability_tradeoff_ko: "디스크를 내보내는 작업이 있으면 프라이빗 링크로 접근할 길을 먼저 만드세요.",
        odin_verdict_ko: "디스크와 스냅샷이 많을수록 주소가 새기 쉬우니 먼저 적용하세요.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "관리 디스크 · 스냅샷",
    },
    RuleMeta {
        id: "adv.sec.database-network-tls-auth",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "데이터베이스의 공용 접근 차단과 TLS 1.2, Entra 로그인 적용",
        title_en: "Block public access to databases and require TLS 1.2 and Entra sign-in",
        description_ko: "공용 네트워크가 열려 있거나, 오래된 TLS나 비밀번호 로그인만 쓰는 데이터베이스는 데이터가 새거나 비밀번호 대입 공격을 받기 쉽습니다.",
        benefits_ko: "데이터베이스를 내부 네트워크에서만 접근하고 Entra ID 계정으로 로그인합니다.",
        remediation_ko: "공용 네트워크 접근을 끄고, 최소 TLS 버전을 1.2로 올리고, Entra ID 로그인만 허용하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/azure-sql/database/security-overview",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-public-access",
        action_label_ko: "데이터베이스 공용 접근 차단",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:06 / MCSB DP-3 · NS-2",
        cost_implication_tier: "low_cost_impact",
        cost_factors: &["프라이빗 엔드포인트를 연결하면 시간당 적은 요금이 나옵니다."],
        reliability_tradeoff_ko: "앱이 내부 주소(프라이빗 DNS)로 접속되는지 확인한 뒤 공용 접근을 끄세요.",
        odin_verdict_ko: "중요한 데이터가 있는 곳부터 적용하세요.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "데이터베이스 (SQL · PG · MySQL · Cosmos · Arc SQL)",
    },
    RuleMeta {
        id: "adv.sec.apim-gateway-hardening",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "API Management를 내부 네트워크에 두고 최신 TLS 쓰기",
        title_en: "Keep API Management in a private network and use current TLS",
        description_ko: "인터넷에 그대로 열린 API Management는 내부 API를 찾아내려는 스캔과 인증 우회 시도를 받습니다.",
        benefits_ko: "API로 들어오는 길을 통제하고 내부 서비스가 직접 노출되지 않습니다.",
        remediation_ko: "공용 네트워크 접근을 끄거나 가상 네트워크에 넣고, TLS 1.2 이상만 허용하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/api-management/api-management-security-controls",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.restrict-network-access",
        action_label_ko: "API Management 접근 제한",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:06 / MCSB NS-2",
        cost_implication_tier: "low_cost_impact",
        cost_factors: &["가상 네트워크 연결은 지원하는 요금 등급이 필요합니다."],
        reliability_tradeoff_ko: "외부 고객이 쓰는 API라면 앞에 Application Gateway와 WAF를 두고 옮기세요.",
        odin_verdict_ko: "관리용 접속과 API 접속을 나누는 것이 좋습니다.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "API Management",
    },
    RuleMeta {
        id: "adv.sec.containerapp-ingress-hardening",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "Container Apps의 외부 공개와 암호화 없는 HTTP 막기",
        title_en: "Close external access and plain HTTP of Container Apps",
        description_ko: "내부에서만 쓰는 앱이 외부에 공개되거나 암호화하지 않은 HTTP를 받으면 허가 없이 접근하거나 통신을 엿볼 수 있습니다.",
        benefits_ko: "앱을 내부 네트워크에서만 접근하고 통신이 암호화됩니다.",
        remediation_ko: "암호화하지 않은 HTTP를 끄고, 내부용 앱은 내부 전용 환경에서 실행하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/container-apps/security-baseline",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.restrict-network-access",
        action_label_ko: "Container Apps 외부 공개 제한",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:06 / MCSB NS-2",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["이 설정에는 추가 비용이 없습니다."],
        reliability_tradeoff_ko: "외부에 공개해야 하는 앱은 Front Door나 Application Gateway의 WAF를 거치게 하세요.",
        odin_verdict_ko: "암호화하지 않은 HTTP부터 바로 끄는 것이 좋습니다.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "Container Apps · 환경",
    },
    RuleMeta {
        id: "adv.sec.waf-prevention-mode",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "WAF를 기록만 하는 모드에서 차단 모드로 바꾸기",
        title_en: "Switch WAF policies from detection to prevention",
        description_ko: "WAF가 꺼져 있거나 기록만 하는 모드이면 SQL 삽입, 스크립트 삽입, 봇 공격을 막지 못합니다.",
        benefits_ko: "웹 공격을 들어오는 즉시 차단합니다.",
        remediation_ko: "WAF 정책을 켜고 차단(Prevention) 모드로 바꾸세요.",
        learn_more_url: "https://learn.microsoft.com/azure/web-application-firewall/ag/ag-overview",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.enforce-waf-prevention",
        action_label_ko: "WAF 차단 모드로 바꾸기",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:06 / MCSB NS-6",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["모드를 바꿔도 추가 비용이 없습니다."],
        reliability_tradeoff_ko: "바꾸기 전에 최근 7일의 WAF 로그에서 정상 요청이 걸리지 않는지 확인하세요.",
        odin_verdict_ko: "운영 중인 웹 서비스는 차단 모드가 기본입니다.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "WAF 정책 (App Gateway · Front Door)",
    },
    RuleMeta {
        id: "adv.sec.messaging-local-auth-tls",
        pillar: "security",
        subcategory: "ai_and_identity_governance",
        title_ko: "Service Bus, Event Hubs, Event Grid의 공유 키 로그인과 공용 접근 끄기",
        title_en: "Turn off shared keys and public access of Service Bus, Event Hubs and Event Grid",
        description_ko: "공유 키 로그인이나 공용 네트워크를 허용하면, 키가 샜을 때 누구나 메시지를 넣거나 읽을 수 있습니다.",
        benefits_ko: "관리 ID로만 로그인하고 내부 네트워크에서만 접근합니다.",
        remediation_ko: "공유 키 로그인과 공용 네트워크 접근을 끄고, 최소 TLS 버전을 1.2로 올리세요.",
        learn_more_url: "https://learn.microsoft.com/azure/service-bus-messaging/service-bus-security-controls",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-local-auth",
        action_label_ko: "메시징 공유 키와 공용 접근 끄기",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:05 / MCSB IM-1 · NS-2",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["공유 키를 꺼도 추가 비용이 없습니다."],
        reliability_tradeoff_ko: "메시지를 보내고 받는 앱에 Entra ID 역할이 있는지 먼저 확인하세요.",
        odin_verdict_ko: "앱에 역할을 준 뒤 바로 적용하세요.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "Service Bus · Event Hub · Event Grid",
    },
    RuleMeta {
        id: "adv.sec.cache-tls-public-access",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "Redis의 암호화 없는 포트와 공용 접근 막기",
        title_en: "Close the plain port and public access of Redis",
        description_ko: "암호화하지 않는 포트나 공용 접근이 열린 Redis는 로그인 토큰과 캐시 내용이 그대로 보일 수 있습니다.",
        benefits_ko: "캐시와 주고받는 데이터가 암호화되고 내부 네트워크에서만 접근합니다.",
        remediation_ko: "암호화하지 않는 포트와 공용 네트워크 접근을 끄고, 최소 TLS 버전을 1.2로 올리세요.",
        learn_more_url: "https://learn.microsoft.com/azure/azure-cache-for-redis/cache-security-controls",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.enforce-tls-https",
        action_label_ko: "Redis 암호화와 접근 제한",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:07 / MCSB DP-3",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["이 설정에는 추가 비용이 없습니다."],
        reliability_tradeoff_ko: "앱의 연결 주소를 암호화 포트(6380)로 바꾼 뒤 적용하세요.",
        odin_verdict_ko: "암호화하지 않는 포트부터 끄는 것이 좋습니다.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "Redis 캐시",
    },
    RuleMeta {
        id: "adv.sec.backup-vault-immutability",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "백업을 지우거나 바꾸지 못하게 잠그고 일시 삭제 켜기",
        title_en: "Lock backups against change and turn on soft delete",
        description_ko: "잠금이나 일시 삭제가 꺼진 백업은 랜섬웨어나 권한을 빼앗은 공격자가 영구히 지울 수 있습니다.",
        benefits_ko: "공격을 받아도 백업으로 복구할 수 있습니다.",
        remediation_ko: "백업 볼트의 변경 불가 설정을 잠그고, 일시 삭제를 항상 켜고, 공용 네트워크 접근을 끄세요.",
        learn_more_url: "https://learn.microsoft.com/azure/backup/backup-azure-immutable-vault-concept",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.enable-backup-immutability",
        action_label_ko: "백업 잠금과 일시 삭제 켜기",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:07 / MCSB BR-2",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["잠금 기능 자체에는 추가 비용이 없습니다."],
        reliability_tradeoff_ko: "한 번 잠그면 되돌릴 수 없습니다. 보존 기간이 맞는지 먼저 확인하세요.",
        odin_verdict_ko: "운영 백업에는 꼭 적용하세요.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "Recovery Services · Backup Vault",
    },
    RuleMeta {
        id: "adv.sec.multicloud-s3-public-access",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "연결된 AWS S3 버킷의 공개 접근 막기",
        title_en: "Block public access to connected AWS S3 buckets",
        description_ko: "공개 접근을 막지 않았거나 누구에게나 허용한 S3 버킷은 데이터가 한꺼번에 새는 길이 됩니다.",
        benefits_ko: "연결된 AWS 저장소가 인터넷에 공개되지 않습니다.",
        remediation_ko: "버킷의 공개 접근 차단 항목을 모두 켜고, 버킷 정책에서 누구나 허용(*)을 빼세요.",
        learn_more_url: "https://learn.microsoft.com/azure/defender-for-cloud/quickstart-onboard-aws",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-public-access",
        action_label_ko: "S3 공개 접근 막기",
        automation_mode: "hil_guided_fix",
        risk_tier: "A2",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:06 / MCSB DP-2",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["버킷 정책을 바꿔도 추가 비용이 없습니다."],
        reliability_tradeoff_ko: "웹사이트로 쓰는 버킷은 CDN을 거치게 바꾼 뒤 막으세요.",
        odin_verdict_ko: "공개된 버킷이 있으면 가장 먼저 막으세요.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "연계 S3 버킷 · 정책",
    },
    RuleMeta {
        id: "adv.sec.custom-role-wildcard",
        pillar: "security",
        subcategory: "ai_and_identity_governance",
        title_ko: "직접 만든 역할에서 모든 작업 허용(*) 빼기",
        title_en: "Remove the allow-everything action (*) from custom roles",
        description_ko: "모든 작업(*)이나 권한 관리 작업을 허용하는 사용자 지정 역할은 필요한 것보다 큰 권한을 주고, 스스로 권한을 더 얻는 길이 됩니다.",
        benefits_ko: "계정 하나가 뚫려도 피해 범위가 줄어듭니다.",
        remediation_ko: "역할에 실제로 필요한 작업만 하나씩 적어 다시 만드세요.",
        learn_more_url: "https://learn.microsoft.com/azure/role-based-access-control/custom-roles",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.tighten-custom-rbac-role",
        action_label_ko: "사용자 지정 역할 권한 줄이기",
        automation_mode: "fix_pr",
        risk_tier: "A3",
        downtime_class: "zero_downtime",
        waf_ref: "WAF SE:05 / MCSB PA-7",
        cost_implication_tier: "no_cost_impact",
        cost_factors: &["역할을 줄여도 추가 비용이 없습니다."],
        reliability_tradeoff_ko: "역할을 받은 계정이 최근 30일 동안 실제로 한 작업을 활동 로그에서 확인한 뒤 줄이세요.",
        odin_verdict_ko: "모든 작업이나 권한 관리를 허용하는 역할부터 확인하세요.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "RBAC 역할 정의",
    },
    RuleMeta {
        id: "adv.sec.data-governance-hardening",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "코드 서명, Purview, AI Search, 자동화, IoT의 공용 접근과 키 로그인 막기",
        title_en: "Close public access and key sign-in of Code Signing, Purview, AI Search, Automation and IoT",
        description_ko: "코드 서명, 데이터 목록(Purview), 검색, 자동화 서비스가 공용 네트워크에 열려 있으면 한 곳이 뚫렸을 때 다른 곳까지 이어질 수 있습니다.",
        benefits_ko: "내부 네트워크에서만 접근하고 키 없이 로그인합니다.",
        remediation_ko: "공용 네트워크 접근을 끄고, 지원하는 서비스는 키 로그인도 끈 뒤 프라이빗 엔드포인트를 연결하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/security/benchmarks/overview",
        impact: "high",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-public-access",
        action_label_ko: "공용 접근과 키 로그인 막기",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:06 / MCSB NS-2 · IM-1",
        cost_implication_tier: "low_cost_impact",
        cost_factors: &["프라이빗 엔드포인트를 연결하면 적은 요금이 나옵니다."],
        reliability_tradeoff_ko: "배포 자동화와 데이터 연동이 내부 네트워크로 되는지 확인한 뒤 막으세요.",
        odin_verdict_ko: "같은 종류의 서비스를 한꺼번에 맞추는 것이 좋습니다.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "코드 서명 · Purview · AI Search · 자동화 · IoT",
    },
    RuleMeta {
        id: "adv.sec.network-perimeter-hardening",
        pillar: "security",
        subcategory: "network_and_encryption",
        title_ko: "App Gateway, 방화벽, CDN, VPN Gateway의 보안 정책과 TLS 강화",
        title_en: "Tighten security policies and TLS of App Gateway, firewalls, CDN and VPN Gateway",
        description_ko: "WAF가 꺼져 있거나 오래된 TLS를 쓰는 게이트웨이, 위협 차단을 켜지 않은 방화벽, HTTPS를 강제하지 않는 CDN은 외부 침입이 처음 들어오는 곳이 됩니다.",
        benefits_ko: "알려진 위협을 자동으로 막고 모든 경계에 같은 기준을 적용합니다.",
        remediation_ko: "App Gateway는 WAF 차단 모드와 TLS 1.2 이상, 방화벽은 위협 인텔리전스 '거부', CDN은 HTTPS 강제, VPN Gateway는 IKEv2와 최신 암호화를 쓰도록 바꾸세요.",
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
        cost_factors: &["지금 있는 방화벽과 게이트웨이의 설정만 바꾸므로 추가 비용이 없습니다."],
        reliability_tradeoff_ko: "차단으로 바꾸기 전에 로그에서 정상 통신이 걸리지 않는지 확인하세요.",
        odin_verdict_ko: "로그를 확인한 뒤 바로 적용하세요.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
        target_resource_label_ko: "App Gateway · Firewall · CDN · VPN Gateway",
    },
    RuleMeta {
        id: "adv.sec.app-config-and-paas-isolation",
        pillar: "security",
        subcategory: "data_protection",
        title_ko: "App Configuration과 웹, SignalR, IoT 서비스의 공용 접근과 키 로그인 막기",
        title_en: "Close public access and key sign-in of App Configuration, static web, SignalR and IoT services",
        description_ko: "App Configuration이나 SignalR, IoT 서비스에 공용 접근이나 키 로그인이 열려 있으면 설정이 새고 다른 서비스로 침입이 번질 수 있습니다.",
        benefits_ko: "키 없이 Entra ID로 로그인하고 내부 네트워크에서만 접근합니다.",
        remediation_ko: "공용 네트워크 접근을 끄고, 지원하는 서비스는 키 로그인도 끈 뒤 프라이빗 엔드포인트로 접근하세요.",
        learn_more_url: "https://learn.microsoft.com/azure/azure-app-configuration/concept-private-endpoint",
        impact: "medium",
        owner_agent: "Forseti",
        action_type_ref: "remediate.disable-public-access",
        action_label_ko: "앱 설정과 웹 서비스 접근 제한",
        automation_mode: "fix_pr",
        risk_tier: "A2",
        downtime_class: "low_risk_network_cutover",
        waf_ref: "WAF SE:06 / MCSB NS-2 · IM-1",
        cost_implication_tier: "low_cost_impact",
        cost_factors: &["프라이빗 엔드포인트를 연결하면 적은 요금이 나옵니다."],
        reliability_tradeoff_ko: "앱의 관리 ID에 권한이 있는지 확인한 뒤 키를 끄세요.",
        odin_verdict_ko: "놓치기 쉬운 서비스라 한꺼번에 맞추는 것이 좋습니다.",
        retirement_date: None,
        retirement_days_left: None,
        replacement_target: None,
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
) -> Option<(bool, Option<f64>, Value)> {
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
                None,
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
                None,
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
                None,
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
                None,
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
                None,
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
                None,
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
                None,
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
                None,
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
                None,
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
                None,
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
                return Some((false, None, json!({ "roleType": role_type })));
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
                None,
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
                None,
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
                None,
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
                None,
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
        let (violated, _, _) =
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
        let (violated, _, _) = eval_extended_security_rule(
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
        let (violated, _, _) =
            eval_extended_security_rule("adv.sec.multicloud-s3-public-access", &partial_pab)
                .expect("s3 bucket evaluated");
        assert!(violated, "Incomplete PublicAccessBlock must be flagged");
    }

    #[test]
    fn containerapp_env_missing_vnet_and_custom_role_data_actions_detected() {
        let public_cae = mk_res("compute.container-app-environment", "cae-public", json!({}));
        let (violated, _, _) =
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
        let (violated, _, _) =
            eval_extended_security_rule("adv.sec.custom-role-wildcard", &data_wildcard_role)
                .expect("custom role evaluated");
        assert!(violated, "CustomRole with wildcard dataActions must be detected");
    }
}
