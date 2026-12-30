// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Authoritative 110-Detector Descriptor Registry (`DET-001`..`DET-110`, 10 Domains x 11).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::types::{
    ExtendedDetectorDescriptor, ExtendedThreatDomain, EXTENDED_DETECTOR_COUNT,
    TIER1_DETECTOR_COUNT,
};

macro_rules! d {
    ($id:literal, $dom:ident, $ap:literal, $rule:literal, $mitre:literal, $en:literal, $ko:literal) => {
        ExtendedDetectorDescriptor {
            id: $id,
            domain: ExtendedThreatDomain::$dom,
            attack_path_id: $ap,
            rule_id: $rule,
            mitre: $mitre,
            title_en: $en,
            title_ko: $ko,
        }
    };
}

pub const ALL_110_EXTENDED_DETECTORS: [ExtendedDetectorDescriptor; EXTENDED_DETECTOR_COUNT] = [
    d!("DET-001", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1528", "Non-CAE post-revocation token survival abuse", "CAE 미지원 회수 후 토큰 생존 악용"),
    d!("DET-002", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1078.004", "Legacy protocol downgrade after MFA challenge", "MFA 차단 후 레거시 프로토콜 다운그레이드"),
    d!("DET-003", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1528", "FOCI shared refresh token lateral exchange", "FOCI 공유 Refresh Token 횡적 교환"),
    d!("DET-004", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1528", "Low-frequency 90-day sliding refresh token persistence", "Refresh Token 90일 저빈도 슬라이딩 잠복"),
    d!("DET-005", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1556", "Covert Conditional Access exclusion group membership", "CA 제외 그룹 은밀 편입 후 단일요소 우회"),
    d!("DET-006", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1556", "Attacker CIDR injection into CA Named Location", "CA Named Location 공격자 CIDR 삽입"),
    d!("DET-007", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1199", "B2B Guest home-tenant MFA trust exploitation", "B2B Guest 홈 테넌트 MFA 클레임 신뢰 악용"),
    d!("DET-008", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1556.007", "PTA agent / Seamless SSO AZUREADSSOACC forgery", "PTA 에이전트 / Seamless SSO 키 위조"),
    d!("DET-009", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1078.004", "Stale Hybrid Join device resurrection for CA bypass", "장기 휴면 Hybrid Join 디바이스 재사용 CA 우회"),
    d!("DET-010", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1098", "Cross-Tenant Sync / B2B Direct Connect tampering", "Cross-Tenant Sync / B2B Direct Connect 변조"),
    d!("DET-011", DomainAEntraAuth, "AP-17", "sub-shield.ap-17", "T1098.005", "Unauthorized Temporary Access Pass to MFA registration", "TAP 무단 발급 후 영구 MFA 수단 등록"),
    d!("DET-012", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1098.001", "Ephemeral X.509 certificate credential window (<=45m)", "단명 X.509 인증서 45분 이내 생성·삭제"),
    d!("DET-013", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1098", "Single-tenant to Multi-Tenant application backdoor", "Multi-Tenant 앱 전환 백도어"),
    d!("DET-014", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1098.001", "Application ownership takeover to credential injection", "앱 소유자 탈취 후 자격증명 주입"),
    d!("DET-015", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1098.001", "Overly permissive OIDC Federated Identity Credential", "느슨한 OIDC FIC 조건(포크/PR) 허용"),
    d!("DET-016", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1528", "System-Assigned MI token abuse after code mutation", "코드 변경 직후 System-Assigned MI 이상 호출"),
    d!("DET-017", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1078.004", "Ephemeral UAMI attachment to rogue compute for IMDS", "임시 컴퓨트에 고권한 UAMI 단명 부착·IMDS 탈취"),
    d!("DET-018", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1087.004", "First-party app excessive delegated scope enumeration", "1st-Party 앱 과다 위임 스코프 대량 열거"),
    d!("DET-019", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1078.004", "90-day dormant Service Principal resurrection", "90일 휴면 Service Principal 부활·ARM 쓰기"),
    d!("DET-020", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1098.003", "Two-step Graph API self privilege escalation", "Graph API 2단계 자가 권한 상승"),
    d!("DET-021", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1528", "OAuth App Registration Redirect URI hijacking", "앱 등록 Redirect URI 변조 인가코드 가로채기"),
    d!("DET-022", DomainBAppWorkload, "AP-18", "sub-shield.ap-18", "T1556", "TokenLifetimePolicy extension beyond 1h baseline", "tokenLifetimePolicy 장기 연장 변조"),
    d!("DET-023", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "T1496", "AOAI Batch API / Fine-Tuning async billing & weight abuse", "AOAI Batch/Fine-Tuning 비동기 과금 폭주·가중치 유출"),
    d!("DET-024", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "T1552.001", "Unrotated Secondary API Key (key2) persistence", "Secondary Key(key2) 미회전 잔존 접근 유지"),
    d!("DET-025", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "T1552.001", "Bulk AI Foundry Connection listSecrets harvesting", "AI Foundry 연결 자격증명 일괄 추출"),
    d!("DET-026", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "T1098", "Unauthorized restore of soft-deleted AI resource", "Soft-Deleted AI 리소스 무단 복원"),
    d!("DET-027", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "T1496", "Multi-region PTU / Global Standard quota arbitrage", "PTU/Global Standard 다중 리전 쿼터 분산 우회"),
    d!("DET-028", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "AML.T0025", "AI Search Managed Identity indirect RAG exfiltration", "AI Search MI 경유 RAG 기밀 간접 유출"),
    d!("DET-029", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "AML.T0054", "Content Safety / Prompt Shield raiPolicies weakening", "Content Safety/Prompt Shield 정책 완화·우회"),
    d!("DET-030", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "T1552.001", "Azure ML public compute & Datastore listSecrets dump", "AML 공용 컴퓨트 노출 및 Datastore 시크릿 덤프"),
    d!("DET-031", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "AML.T0010", "Unapproved model artifact deserialization RCE behavior", "비승인 모델 아티팩트 로딩 추론 컨테이너 RCE 징후"),
    d!("DET-032", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "AML.T0025", "AI Foundry Assistant Thread / Vector Store cross-tenant leak", "Assistant Thread/Vector Store 교차 열람 누출"),
    d!("DET-033", DomainCAiFoundry, "AP-19", "sub-shield.ap-19", "T1562", "Static-key APIM/Function proxy bypassing disableLocalAuth", "disableLocalAuth 우회용 정적키 APIM 프록시 배치"),
    d!("DET-034", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "AML.T0051", "MCP Sampling / Elicitation reverse prompt injection", "MCP Sampling/Elicitation 역호출 프롬프트 주입"),
    d!("DET-035", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "T1005", "MCP Resource URI path traversal to local secrets", "MCP Resource URI 트래버설 로컬 시크릿 열람"),
    d!("DET-036", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "AML.T0051", "Cross-server MCP Tool Shadowing (edit distance <= 2)", "크로스-서버 동명·유사명 MCP 도구 섀도잉"),
    d!("DET-037", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "AML.T0051", "Multi-agent A2A delegation taint laundering", "Multi-Agent A2A 위임 사슬 Taint 권한 세탁"),
    d!("DET-038", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "AML.T0051", "Agent long-term memory / vector store delayed poisoning", "에이전트 장기 메모리 지연형 오염"),
    d!("DET-039", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "AML.T0051", "Hidden directive inside MCP JSON Schema nested fields", "MCP JSON Schema 하위 필드 은닉 지시문"),
    d!("DET-040", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "T1189", "Localhost SSE/HTTP MCP DNS Rebinding / CSRF origin bypass", "로컬 MCP 서버 DNS Rebinding/CSRF 오리진 우회"),
    d!("DET-041", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "T1552.005", "Code-interpreter sandbox IMDS / RFC1918 lateral scan", "샌드박스 런타임 IMDS·사설망 스캔 시도"),
    d!("DET-042", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "T1036", "HIL approval summary vs execution payload spoofing", "HIL 승인 요약·실제 페이로드 불일치 스푸핑"),
    d!("DET-043", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "T1059.007", "LLM Markdown / Mermaid / SVG active script XSS", "LLM 응답 마크다운/SVG/Mermaid XSS 시도"),
    d!("DET-044", DomainDMcpAgentic, "AP-20", "sub-shield.ap-20", "T1499", "Agentic fanout alert-flood masking concurrent compromise", "에이전트 폭주 경보 홍수 동반 병행 침해"),
    d!("DET-045", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1562", "Temporary subscription MG relocation to bypass policy", "구독 MG 일시 이동 후 미준수 리소스 생성·원복"),
    d!("DET-046", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1098.003", "Dangling Global Admin Root elevateAccess (>2h)", "Global Admin Root elevateAccess 2시간 초과 잔류"),
    d!("DET-047", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1562", "Covert Azure Policy notScopes expansion bypass", "Policy Assignment notScopes 은밀 추가 우회"),
    d!("DET-048", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1098", "DeployIfNotExists / Modify Remediation MI tampering", "DeployIfNotExists/Modify 정책 Remediation MI 악용"),
    d!("DET-049", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1098.003", "Custom RBAC role wildcard dataActions disguise", "Custom Role 와일드카드 dataActions 권한 은닉"),
    d!("DET-050", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1562", "Deployment Stacks denySettings downgrade / detach", "Deployment Stacks denySettings 하향·잠금 해제"),
    d!("DET-051", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1556", "PIM role activation policy weakening (no approval/MFA)", "PIM 역할 활성화 승인·MFA·시간 정책 완화"),
    d!("DET-052", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1578", "Unmonitored Shadow Subscription creation outside MG", "미감시 Shadow 구독 신규 생성 및 정책 누락"),
    d!("DET-053", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1562", "Resource tag mutation to evade tag-based Policy/ABAC", "리소스 태그 변조로 Policy/ABAC 조건 회피"),
    d!("DET-054", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1059", "ARM deploymentScripts external code execution with UAMI", "ARM deploymentScripts 외부 스크립트·UAMI 실행"),
    d!("DET-055", DomainEGovernanceBypass, "AP-21", "sub-shield.ap-21", "T1199", "Unauthorized Azure Lighthouse cross-tenant delegation", "Azure Lighthouse 비승인 외부 테넌트 위임 백도어"),
    d!("DET-056", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1059", "VM runCommand / CSE / Hybrid Worker OS command bypass", "VM runCommand/CSE/Hybrid Worker 방화벽 우회 실행"),
    d!("DET-057", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1021", "Azure Serial Console / Bastion Shareable Link exposure", "Serial Console/Bastion 공유 링크 무단 활성화"),
    d!("DET-058", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1537", "VM Disk Snapshot + beginGetAccess SAS exfiltration", "VM 디스크 스냅샷 + SAS 발급 외부 복사"),
    d!("DET-059", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1552.001", "App Service Kudu listpublishingcredentials SCM hijack", "App Service Kudu 배포 자격증명 탈취·SCM 배포"),
    d!("DET-060", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1552.001", "Azure Functions _master host key extraction", "Azure Functions _master 호스트 키 추출"),
    d!("DET-061", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1041", "Logic App / Power Automate rogue HTTP outbound injection", "Logic App 외부 HTTP Outbound 액션 삽입 유출"),
    d!("DET-062", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1609", "ACI / Container Apps anomalous remote containers/exec", "ACI/Container Apps 비정상 원격 exec 침투"),
    d!("DET-063", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1552.001", "Key Vault bypass=AzureServices firewall circumvention", "Key Vault bypass=AzureServices 방화벽 우회 접근"),
    d!("DET-064", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1552.001", "Azure Automation Runbook plaintext credential dump", "Automation Runbook 암호화 변수 평문 덤프"),
    d!("DET-065", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1078.004", "Azure Arc on-prem MI reverse cloud lateral pivot", "Azure Arc 온프레미스 MI 클라우드 역침투"),
    d!("DET-066", DomainFArmCompute, "AP-22", "sub-shield.ap-22", "T1552.005", "Self-Hosted CI Runner off-build IMDS/KV persistence", "Self-Hosted CI 러너 비빌드 시간대 IMDS/KV 탈취"),
    d!("DET-067", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1528", "Bulk / long-lived Storage SAS / User Delegation issuance", "Storage SAS/User Delegation 대량·장기 발급"),
    d!("DET-068", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1530", "Flash Public Blob Exposure toggle (<=30m)", "Flash Public Exposure 30분 내 일시 개방·원복"),
    d!("DET-069", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1486", "CMK Key Vault disablement cloud crypto-shredding", "CMK 키 비활성화 기반 Cloud Crypto-Shredding"),
    d!("DET-070", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1190", "SQL / PostgreSQL 0.0.0.0 Allow-All-Azure firewall rule", "SQL/PostgreSQL 0.0.0.0 방화벽 개방 규칙"),
    d!("DET-071", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1098", "Azure SQL Entra Admin swap or local SQL auth re-enable", "SQL Entra Admin 교체 또는 로컬인증 재활성화"),
    d!("DET-072", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1530", "Cosmos DB disableLocalAuth=false listKeys & bulk dump", "Cosmos DB 로컬키 노출 및 전 파티션 대량 덤프"),
    d!("DET-073", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1552.001", "Service Bus / Event Hubs RootManageSharedAccessKey theft", "Service Bus/Event Hubs 루트 공유키 탈취·도청"),
    d!("DET-074", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1040", "Azure Redis non-TLS port 6379 or static key exposure", "Azure Redis 비TLS(6379)·로컬키 노출"),
    d!("DET-075", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1490", "Recovery Services Vault soft-delete disable & backup wipe", "Recovery Vault Soft Delete 해제 및 백업 파괴"),
    d!("DET-076", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1567", "Data Factory / Synapse SHIR external sink exfiltration", "ADF/Synapse SHIR 경유 외부 싱크 데이터 반출"),
    d!("DET-077", DomainGDataplaneStorage, "AP-23", "sub-shield.ap-23", "T1525", "ACR adminUserEnabled or non-CI mutable tag overwrite", "ACR 관리자 계정 활성 또는 비CI 가변 태그 덮어쓰기"),
    d!("DET-078", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1567", "Unauthorized external subscription Private Endpoint approval", "외부 구독 Private Endpoint 무단 승인 연결"),
    d!("DET-079", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1090", "Cross-Tenant VNet Peering / Virtual WAN unauthorized link", "Cross-Tenant VNet Peering/vWAN 외부 연결"),
    d!("DET-080", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1562.004", "Transient high-priority Firewall/NSG Allow hole (<=1h)", "1시간 이내 단명 최상위 방화벽/NSG Allow 구멍"),
    d!("DET-081", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1562.004", "UDR 0.0.0.0/0 route hijack bypassing Firewall NVA", "UDR 0.0.0.0/0 경로 변경으로 Firewall NVA 우회"),
    d!("DET-082", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1071.004", "DNS Tunneling entropy burst / Private DNS external forwarder", "DNS 터널링 고엔트로피 쿼리 및 외부 포워더 변조"),
    d!("DET-083", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1562.004", "WAF Prevention->Detection downgrade or broad exclusion", "WAF Detection 하향 또는 광역 Exclusion 우회"),
    d!("DET-084", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1537", "Storage Service Endpoint exfiltration to unowned account", "Service Endpoint 경유 미소유 외부 Storage 반출"),
    d!("DET-085", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1584.001", "Dangling Azure Public IP DNS A-record takeover risk", "해제된 Azure Public IP DNS A 레코드 선점 위험"),
    d!("DET-086", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1133", "Unauthorized VPN Gateway P2S root certificate injection", "VPN Gateway P2S 루트 인증서 무단 삽입 백도어"),
    d!("DET-087", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1040", "APIM send-request / backend policy covert traffic mirroring", "APIM 정책 변조 실시간 트래픽 미러링·키 유출"),
    d!("DET-088", DomainHNetworkEgress, "AP-24", "sub-shield.ap-24", "T1562.004", "Dual-stack IPv6 subnet missing IPv6 NSG filter gap", "듀얼스택 IPv6 서브넷 IPv6 NSG 필터 공백"),
    d!("DET-089", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1562.008", "Partial diagnostic blinding (Audit/RequestResponse disabled)", "부분 진단 로그 맹목화(Audit/RequestResponse 해제)"),
    d!("DET-090", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1562.008", "Log Analytics DCR transformKql selective actor log drop", "DCR transformKql 특정 행위자·IP 선택적 로그 삭제"),
    d!("DET-091", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1562.001", "Alert / Sentinel rule disablement or BenignPositive auto-close", "경보·Sentinel 규칙 비활성화 및 자동 오탐 종결 삽입"),
    d!("DET-092", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1070", "Log Analytics retention reduction or workspace purge API", "Log Analytics 보존 기간 단축 또는 purge API 실행"),
    d!("DET-093", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1562.008", "Diagnostic settings destination diverted to external sub", "진단 로그 전송 대상 외부 구독 무단 우회"),
    d!("DET-094", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1562.001", "AMA / MDE sensor removal or >15m heartbeat blackout", "AMA/MDE 보안 확장 제거 및 15분 초과 하트비트 소실"),
    d!("DET-095", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1562.008", "Log Analytics workspace fragmentation to unmonitored LA", "미감시 신규 Log Analytics 워크스페이스 로그 파편화"),
    d!("DET-096", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1036", "Change-Window camouflage (out-of-scope mutation during window)", "변경 창 동기화 위장(허용 범위 밖 리소스 변조)"),
    d!("DET-097", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1496", "ARM /$batch bulk writes & 7-day low-and-slow sprawl", "ARM /$batch 대량 쓰기 및 7일 저속 점진 생성 우회"),
    d!("DET-098", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1562.001", "Defender for Cloud tier downgrade (Standard->Free)", "Defender for Cloud 요금제 Free 다운그레이드"),
    d!("DET-099", DomainIObservabilityBlinding, "AP-25", "sub-shield.ap-25", "T1562.008", "Storage/KeyVault/SQL dataplane diagnostics blindspot", "Storage/KV/SQL 데이터플레인 진단 로그 미설정 공백"),
    d!("DET-100", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1552.001", "AKS local clusterAdmin credential extraction", "AKS 로컬 listClusterAdminCredential 탈취"),
    d!("DET-101", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1528", "AKS Workload Identity Pod annotation hijacking", "AKS Workload Identity Pod 어노테이션 탈취"),
    d!("DET-102", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1610", "Malicious Kubernetes Admission Webhook secret exfil", "K8s 외부 악성 Admission Webhook 등록"),
    d!("DET-103", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1611", "AKS privileged/hostPath Pod harvesting Key Vault CSI", "AKS privileged/hostPath Pod의 KV CSI 시크릿 수확"),
    d!("DET-104", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1552.001", "Non-CI Terraform/Bicep tfstate Blob credential harvest", "비CI 주체의 terraform.tfstate Blob 평문 시크릿 열람"),
    d!("DET-105", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1556", "CI/CD OIDC Environment required-reviewers removal", "CI/CD 프로덕션 환경 승인자 보호 규칙 해제"),
    d!("DET-106", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1195.001", "Azure Artifacts / Registry Dependency Confusion pull", "Azure Artifacts 업스트림 Dependency Confusion 감염"),
    d!("DET-107", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1496", "24h cross-subscription GPU VM / AKS GPU hijacking", "24시간 다중 구독 GPU VM/AKS GPU 노드풀 대량 생성"),
    d!("DET-108", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1566", "Azure Communication Services / Exchange mass-send hijack", "ACS/Exchange 대량 발송 권한 탈취·BEC 악용"),
    d!("DET-109", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1496", "Non-finance Azure Marketplace SaaS billing fraud", "비재무 주체의 Azure Marketplace 고액 SaaS 무단 구매"),
    d!("DET-110", DomainJAksSupplyChainBilling, "AP-26", "sub-shield.ap-26", "T1195.002", "GitOps ArgoCD / Flux source repository URL hijacking", "GitOps(ArgoCD/Flux) 리포지토리 소스 URL 변조"),
];

pub const TIER1_38_EXTENDED_DETECTORS: [ExtendedDetectorDescriptor; TIER1_DETECTOR_COUNT] = [
    d!("DET-111", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1078.004", "Multi-subscription lateral blast across 3+ subscriptions in 15m", "15분 내 3개 이상 다중 구독 횡적 확산 공격"),
    d!("DET-112", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1098", "Cross-tenant subscription transfer or directory change attempt", "구독 타 테넌트 이전 및 디렉터리 변경 시도"),
    d!("DET-113", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1133", "Unauthorized non-prod to prod VNet or vWAN peering", "비프로덕션·프로덕션 구독 간 무단 VNet/vWAN Peering"),
    d!("DET-114", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1562", "The same policy change in many subscriptions at once", "50+ 구독의 정책이 동시에 기준과 달라지는 이상"),
    d!("DET-115", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1562", "Unbounded or >=365d Azure Policy Exemption issuance", "만료일 없는 무기한·장기 Policy Exemption 발급"),
    d!("DET-116", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1552.001", "Cross-service listKeys/listSecrets sweep across 5+ providers in 10m", "10분 내 5종 이상 크로스-서비스 마스터 키 연속 스위핑"),
    d!("DET-117", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1535", "Forbidden unapproved overseas region resource sprawl", "미승인 해외 리전 리소스 확산"),
    d!("DET-118", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1562.001", "Anti-containment backdoor reverting isolation/NSG block within 15m", "격리·차단 직후 자동 롤백(침해 대응 방해) 백도어"),
    d!("DET-119", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1485", "Blast radius anomaly: 20+ destructive ARM deletes within 10m", "단일 주체 대규모 ARM 삭제 Blast Radius 이상"),
    d!("DET-120", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1078.004", "Unauthorized Break-Glass emergency account sign-in outside change window", "변경 창 외 Break-Glass 긴급 액세스 계정 비인가 사용"),
    d!("DET-121", DomainKMultiSubControl, "AP-27", "sub-shield.ap-27", "T1078.004", "Disabled account retaining active RBAC or token API usage", "비활성 계정의 잔존 RBAC·토큰 활성 호출"),
    d!("DET-122", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1499", "Production TLS certificate/secret/key expiring <=30d without auto-rotation", "TLS 인증서·시크릿·키 30일/7일 내 만료 예고"),
    d!("DET-123", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1499", "Subscription vCPU, Public IP, or Subnet IP >=85% saturation", "구독 쿼터 및 서브넷 IP 85%+ 고갈 임박"),
    d!("DET-124", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1499", "SNAT port exhaustion or default outbound without NAT Gateway", "SNAT 포트 고갈 및 NAT Gateway 미연결 장애 전조"),
    d!("DET-125", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1562.004", "NSG/Firewall blocking Azure platform health probe (168.63.129.16)", "NSG/방화벽의 Azure 헬스프로브(168.63.129.16) 차단"),
    d!("DET-126", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1489", "Key Vault firewall tightening disconnecting dependent workloads", "Key Vault 방화벽 강화로 인한 의존 워크로드 접근 단절 예고"),
    d!("DET-127", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1499", "Private DNS Zone missing VNet links or single custom DNS SPOF", "Private DNS Zone VNet 링크 누락 및 단일 DNS 장애점"),
    d!("DET-128", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1499", "Geo-DR Primary vs Secondary RBAC/NSG/Secret/DNS parity gap", "Geo-DR Primary-Secondary 구성 불일치 감지"),
    d!("DET-129", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1499", "AKS EOL Kubernetes version or 100% minAvailable PDB deadlock", "AKS 지원 종료 버전 및 100% PDB 노드 드레인 교착 위험"),
    d!("DET-130", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1489", "Misapplied ReadOnly resource lock causing autoscaling/write self-outage", "ReadOnly 락 오적용으로 인한 자동 갱신·스케일링 자가 장애"),
    d!("DET-131", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1496", "Subscription spending limit / credit exhaustion <=7d suspension risk", "구독 Spending Limit·크레딧 7일 내 소진 자동 정지 위험"),
    d!("DET-132", DomainLResilienceOutage, "AP-28", "sub-shield.ap-28", "T1499", "Storage/Cosmos/Service Bus 429 throttling storm cascade", "데이터 계층 429 쓰로틀링 폭주 연쇄 장애 전조"),
    d!("DET-133", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1190", "Front Door origin public access without X-Azure-FDID check", "Front Door 원본 X-Azure-FDID 미검증 WAF 우회"),
    d!("DET-134", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1190", "App Service deployment slot weaker security parity before prod swap", "App Service 배포 슬롯 보안 불일치 Swap 침투 위험"),
    d!("DET-135", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1078", "App Service SCM(Kudu) Basic Auth or FTPS AllAllowed re-enabled", "App Service Kudu 기본 인증·FTPS AllAllowed 재활성화"),
    d!("DET-136", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1195.002", "WEBSITE_RUN_FROM_PACKAGE pointing to unapproved external URL", "WEBSITE_RUN_FROM_PACKAGE 외부 비승인 URL 치환"),
    d!("DET-137", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1584.001", "Dangling DNS CNAME or Public IP subdomain takeover exposure", "Dangling CNAME/Public IP 서브도메인 탈취 노출"),
    d!("DET-138", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1078", "Storage Account SFTP or local user authentication enabled", "Storage SFTP·로컬 사용자 무단 활성화(Entra 감사 사각)"),
    d!("DET-139", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1583.006", "Unapproved Storage Account Static Website ($web) enabled", "Storage Static Website($web) 무단 활성화"),
    d!("DET-140", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1567", "Unapproved external Event Grid Webhook subscriber mirroring events", "Event Grid 외부 도메인 Webhook 무단 구독자 추가"),
    d!("DET-141", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1486", "Key Vault CMK mass disable or deletion (Denial-of-Decryption)", "Key Vault CMK 다수 일괄 비활성화·삭제(복호화 마비)"),
    d!("DET-142", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1490", "Backup Vault MUA Resource Guard proxy detachment", "Backup Vault MUA Resource Guard 연결 해제"),
    d!("DET-143", DomainMPaasBlindspots, "AP-29", "sub-shield.ap-29", "T1190", "Public AKS API Server unrestricted 0.0.0.0/0 authorizedIpRanges", "퍼블릭 AKS API Server authorizedIpRanges 0.0.0.0/0 개방"),
    d!("DET-144", DomainNAutonomySafety, "AP-30", "sub-shield.ap-30", "T1499", "Auto-remediation oscillating flapping DoS loop (>=4 in 30m)", "자율 복구(Auto-Remediation) 루프 Flapping DoS"),
    d!("DET-145", DomainNAutonomySafety, "AP-30", "sub-shield.ap-30", "T1036", "HIL approval fatigue flood concealing high-risk action", "HIL 승인 피로 유발 홍수 속 고위험 변경 은닉"),
    d!("DET-146", DomainNAutonomySafety, "AP-30", "sub-shield.ap-30", "T1078.004", "Agent Confused Deputy write outside caller RBAC scope via Agent MI", "에이전트 Confused Deputy 월권 대리 실행"),
    d!("DET-147", DomainNAutonomySafety, "AP-30", "sub-shield.ap-30", "T1530", "Agent session cross-tenant or cross-user context leak", "에이전트 세션 교차 테넌트·사용자 컨텍스트 누출"),
    d!("DET-148", DomainNAutonomySafety, "AP-30", "sub-shield.ap-30", "T1562.008", "Event Time vs Recorded Time >=30m ingestion lag blindspot", "Event Time 대비 Recorded Time 30분+ 수집 지연 공백"),
];

#[must_use]
pub fn all_148_extended_detectors() -> Vec<&'static ExtendedDetectorDescriptor> {
    ALL_110_EXTENDED_DETECTORS
        .iter()
        .chain(TIER1_38_EXTENDED_DETECTORS.iter())
        .collect()
}

#[must_use]
pub fn find_extended_detector_descriptor(id: &str) -> Option<&'static ExtendedDetectorDescriptor> {
    ALL_110_EXTENDED_DETECTORS
        .iter()
        .chain(TIER1_38_EXTENDED_DETECTORS.iter())
        .find(|d| d.id.eq_ignore_ascii_case(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn registry_contains_110_base_plus_38_tier1_unique_detectors() {
        assert_eq!(ALL_110_EXTENDED_DETECTORS.len(), 110);
        assert_eq!(TIER1_38_EXTENDED_DETECTORS.len(), 38);
        let all = all_148_extended_detectors();
        assert_eq!(all.len(), 148);
        let mut ids = BTreeSet::new();
        let mut per_dom: BTreeMap<&str, usize> = BTreeMap::new();
        for d in all {
            assert!(ids.insert(d.id), "duplicate detector id {}", d.id);
            *per_dom.entry(d.domain.code()).or_insert(0) += 1;
            assert_eq!(d.attack_path_id, d.domain.attack_path_id());
            assert_eq!(d.rule_id, d.domain.rule_id());
        }
        assert_eq!(per_dom.len(), 14);
        assert_eq!(per_dom["domain_k_multisub_control"], 11);
        assert_eq!(per_dom["domain_l_resilience_outage"], 11);
        assert_eq!(per_dom["domain_m_paas_blindspots"], 11);
        assert_eq!(per_dom["domain_n_autonomy_safety"], 5);
    }
}
