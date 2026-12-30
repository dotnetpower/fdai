// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PII & Sensitive Data Exfiltration 56-Pattern Ontology Catalog and
//! HOT × Temporal Causality Source -> Conduit -> Sink Reasoning Engine for Azure Subscriptions.
//!
//! Covers 56 real-world cloud breach & PII exfiltration patterns (`PII-EXF-01`..`PII-EXF-56`)
//! across 8 domains (Storage/SAS/Snapshot, Database/Backup/Search, Identity/OAuth/MI,
//! API/Web/APIM/Functions, Log/AMPLS/Diagnostic, AI/LLM/RAG/MCP, Container/AKS/CI-CD/IaC,
//! and Network/Egress/DNS/SaaS) without hardcoding signature-only checks:
//! - Automatically identifies PII-sensitive Azure resources (`is_pii_sensitive_node`)
//! - Infers Source (PII asset) -> Conduit (identity/API/AI/backup/log) -> Sink (egress/public/cross-tenant)
//! - Triggers HOT Tip-of-the-Tongue (`tot_triggered`) on `None` (unobserved) PII guards and emits
//!   zero-mutation read-only Azure probes (`StorageSasAndCrossTenantPolicy`,
//!   `DatabaseBackupAndDataMasking`, `MonitorAmplsAndDiagnosticExfil`, `ApiGatewayAndRagPiiBoundary`)
//! - Integrates Temporal Causality (`temporal_verdicts`) with confounder blocking (e.g. scheduled backups)
//!   and feeds 4 PII guards into Pearl Rung-2 `do(guard)` Min-Cut coverage optimization.
//! - Constitutional invariants: `execution_authority = false`, `requires_hil_approval = true`,
//!   `read_only_guaranteed = true`, zero panics.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::higher_order_monitor::{compute_hot_canonical_digest_hex, round4};
use fdai_contracts::azure_resource_hot_causal::{
    AzurePiiExfiltrationFindingContract, AzureReadOnlyProbeKind, AzureReadOnlyProbePlanContract,
    AzureTemporalCausalVerdictContract,
};
use fdai_contracts::subscription_security::{
    ActivitySignalKind, SecurityNode, SecurityNodeKind, SecurityRelation,
    SubscriptionSecuritySnapshot,
};
use std::collections::{BTreeMap, BTreeSet};

/// One ontology-grounded PII/data exfiltration pattern specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PiiExfiltrationPatternSpec {
    pub id: &'static str,
    pub domain: &'static str,
    pub mitre_technique: &'static str,
    pub title_ko: &'static str,
    pub primary_guard: &'static str,
    pub probe_kind: AzureReadOnlyProbeKind,
    pub egress_sink_kind: &'static str,
}

/// Canonical 56-pattern real-world cloud hacking & PII exfiltration catalog (`PII-EXF-01`..`PII-EXF-56`),
/// organized across 8 Azure kill-chain domains x 7 patterns each.
pub const PII_EXFIL_PATTERN_CATALOG: &[PiiExfiltrationPatternSpec] = &[
    // A. Azure Storage / Blob / File / Disk / Snapshot Exfiltration (01..07)
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-01",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1537",
        title_ko: "Storm-2949형 스토리지 방화벽 개방 + listKeys 오프라인 SAS 서명 대량 Blob 유출",
        primary_guard: "storage_sas_and_cross_tenant_locked",
        probe_kind: AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
        egress_sink_kind: "public_blob_sas_download",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-02",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1530",
        title_ko: "익명 컨테이너·Public Blob 읽기 활성화(allowBlobPublicAccess=true) PII 노출",
        primary_guard: "storage_sas_and_cross_tenant_locked",
        probe_kind: AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
        egress_sink_kind: "anonymous_public_blob",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-03",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1550.001",
        title_ko: "무기한·과권한 Account/Service SAS 토큰 유출 및 비대화형 스크립트 대량 다운로드",
        primary_guard: "storage_sas_and_cross_tenant_locked",
        probe_kind: AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
        egress_sink_kind: "leaked_sas_bulk_download",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-04",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1537",
        title_ko: "allowCrossTenantReplication=true 및 AzCopy 교차 테넌트 사일런트 복제 유출",
        primary_guard: "storage_sas_and_cross_tenant_locked",
        probe_kind: AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
        egress_sink_kind: "cross_tenant_storage_copy",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-05",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1530",
        title_ko: "Storage Firewall Bypass=AzureServices 악용 타 테넌트 리소스 경유 우회 추출",
        primary_guard: "storage_sas_and_cross_tenant_locked",
        probe_kind: AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
        egress_sink_kind: "azure_services_firewall_bypass",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-06",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1537",
        title_ko: "Azure VM Managed Disk·Snapshot beginGetAccess SAS URL 외부 반출",
        primary_guard: "compute_disk_snapshot_locked",
        probe_kind: AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
        egress_sink_kind: "disk_snapshot_sas_export",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-07",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1040",
        title_ko: "Storage HTTP 허용(supportsHttpsTrafficOnly=false)·약한 TLS(1.0/1.1) 전송 도청 유출",
        primary_guard: "storage_worm_and_private_only",
        probe_kind: AzureReadOnlyProbeKind::StorageImmutabilityAndPublicAccess,
        egress_sink_kind: "unencrypted_transport_capture",
    },
    // B. Database / Backup / Data Warehouse / Search / Cache PII Exfiltration (08..14)
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-08",
        domain: "database_backup_analytics",
        mitre_technique: "T1078.004",
        title_ko: "Snowflake/UNC5537형 MFA 미적용 로컬 자격증명(Infostealer 탈취) DB 대량 SELECT",
        primary_guard: "database_private_aad_only",
        probe_kind: AzureReadOnlyProbeKind::DatabasePrivateAndAadAuth,
        egress_sink_kind: "direct_sql_bulk_select",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-09",
        domain: "database_backup_analytics",
        mitre_technique: "T1005",
        title_ko: "National Public Data형 TDE/CMK 미암호화·Dynamic Data Masking 부재 평문 PII 덤프",
        primary_guard: "db_backup_encryption_and_masking",
        probe_kind: AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking,
        egress_sink_kind: "unmasked_plaintext_db_dump",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-10",
        domain: "database_backup_analytics",
        mitre_technique: "T1190",
        title_ko: "SQL/PostgreSQL 방화벽 0.0.0.0(AllowAzureIps) 개방 통한 타 테넌트 경유 DB 추출",
        primary_guard: "db_backup_encryption_and_masking",
        probe_kind: AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking,
        egress_sink_kind: "allow_azure_ips_cross_tenant_sql",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-11",
        domain: "database_backup_analytics",
        mitre_technique: "T1537",
        title_ko: "SQL .bacpac / PostgreSQL 백업 덤프 파일 외부 Storage 계정으로 무단 Export",
        primary_guard: "db_backup_encryption_and_masking",
        probe_kind: AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking,
        egress_sink_kind: "external_bacpac_backup_export",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-12",
        domain: "database_backup_analytics",
        mitre_technique: "T1530",
        title_ko: "LastPass형 Recovery Services Vault·백업 볼트 탈취 및 소프트 삭제 무력화",
        primary_guard: "db_backup_encryption_and_masking",
        probe_kind: AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking,
        egress_sink_kind: "backup_vault_copy_exfiltration",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-13",
        domain: "database_backup_analytics",
        mitre_technique: "T1552.001",
        title_ko: "Cosmos DB·Redis Cache 마스터 키(local_auth) 노출 기반 전 컬렉션 PII 덤프",
        primary_guard: "database_private_aad_only",
        probe_kind: AzureReadOnlyProbeKind::DatabasePrivateAndAadAuth,
        egress_sink_kind: "nosql_master_key_dump",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-14",
        domain: "database_backup_analytics",
        mitre_technique: "T1530",
        title_ko: "Azure AI Search·Synapse·Elastic 인덱스 퍼블릭 개방 및 비인가 PII 전문 추출",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "public_search_index_scrape",
    },
    // C. Identity / Entra ID / OAuth / Token / Managed Identity Exfiltration Chains (15..21)
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-15",
        domain: "identity_oauth_token",
        mitre_technique: "T1550.001",
        title_ko: "Salesloft Drift형 써드파티 OAuth Access/Refresh 토큰 탈취 후 고객 PII 대량 추출",
        primary_guard: "rbac_least_privilege_abac",
        probe_kind: AzureReadOnlyProbeKind::ArmCheckAccess,
        egress_sink_kind: "stolen_oauth_saas_export",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-16",
        domain: "identity_oauth_token",
        mitre_technique: "T1539",
        title_ko: "Huntress 2026형 AiTM 세션 쿠키 재전송 + 불량 Entra 디바이스 등록 MFA 우회 유출",
        primary_guard: "entra_mfa_and_ca_enforced",
        probe_kind: AzureReadOnlyProbeKind::ArmCheckAccess,
        egress_sink_kind: "aitm_session_cookie_replay",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-17",
        domain: "identity_oauth_token",
        mitre_technique: "T1528",
        title_ko: "Device Code Phishing 및 악성 OAuth 앱 동의(Mail.Read/Files.Read.All) PII 탈취",
        primary_guard: "entra_mfa_and_ca_enforced",
        probe_kind: AzureReadOnlyProbeKind::ArmCheckAccess,
        egress_sink_kind: "malicious_oauth_consent_graph",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-18",
        domain: "identity_oauth_token",
        mitre_technique: "T1552.005",
        title_ko: "Managed Identity IMDS(169.254.169.254) SSRF 토큰 탈취 → KV/DB/Storage 연쇄 PII 조회",
        primary_guard: "single_scoped_managed_identity",
        probe_kind: AzureReadOnlyProbeKind::ManagedIdentityImdsScope,
        egress_sink_kind: "imds_token_chained_read",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-19",
        domain: "identity_oauth_token",
        mitre_technique: "T1098.003",
        title_ko: "ABAC 조건 없는 구독 광역 Owner/Contributor/Blob Data Reader SPN·MI 일괄 PII 수집",
        primary_guard: "rbac_least_privilege_abac",
        probe_kind: AzureReadOnlyProbeKind::ArmCheckAccess,
        egress_sink_kind: "broad_rbac_bulk_harvest",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-20",
        domain: "identity_oauth_token",
        mitre_technique: "T1098.001",
        title_ko: "Entra App/SPN 장기 Client Secret·인증서 추가 백도어(addKey) 지속적 Graph PII 추출",
        primary_guard: "rbac_least_privilege_abac",
        probe_kind: AzureReadOnlyProbeKind::ArmCheckAccess,
        egress_sink_kind: "backdoor_spn_graph_export",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-21",
        domain: "identity_oauth_token",
        mitre_technique: "T1087.004",
        title_ko: "B2B Guest/External Identity 권한 남용 및 디렉터리·고객 프로필 열거 유출",
        primary_guard: "entra_mfa_and_ca_enforced",
        probe_kind: AzureReadOnlyProbeKind::ArmCheckAccess,
        egress_sink_kind: "guest_directory_enumeration",
    },
    // D. API / Web / App Service / APIM / Logic Apps PII Leakage (22..28)
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-22",
        domain: "api_web_gateway",
        mitre_technique: "T1190",
        title_ko: "BOLA/IDOR 객체 수준 인가 누락 순차 ID 열거 기반 타 사용자 PII 대량 스크래핑",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "bola_idor_api_scraping",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-23",
        domain: "api_web_gateway",
        mitre_technique: "T1185",
        title_ko: "APIM/App Service CORS 와일드카드(* + AllowCredentials) 악용 크로스오리진 PII 탈취",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "cors_wildcard_credential_theft",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-24",
        domain: "api_web_gateway",
        mitre_technique: "T1213",
        title_ko: "GraphQL Introspection·배치 쿼리·과다 필드 응답(Excessive Data Exposure) PII 반출",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "excessive_api_response_dump",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-25",
        domain: "api_web_gateway",
        mitre_technique: "T1190",
        title_ko: "Azure Functions/Logic Apps 익명 HTTP 트리거·노출된 SAS 콜백 URL 경유 내부 DB 유출",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "anonymous_function_trigger_leak",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-26",
        domain: "api_web_gateway",
        mitre_technique: "T1552.001",
        title_ko: "App Service Kudu/SCM·AppSettings 환경변수·메모리 덤프 내 DB 연결문자열/PII 유출",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "scm_env_memory_dump_leak",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-27",
        domain: "api_web_gateway",
        mitre_technique: "T1078",
        title_ko: "APIM 속도제한·응답 PII 마스킹 부재 + 유출 Subscription Key 대량 고객 API 크롤링",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "unthrottled_apim_bulk_crawl",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-28",
        domain: "api_web_gateway",
        mitre_technique: "T1584.001",
        title_ko: "Dangling DNS/Subdomain Takeover(*.azurewebsites.net)로 세션 쿠키·OAuth 콜백 PII 가로채기",
        primary_guard: "dns_cname_ownership_verified",
        probe_kind: AzureReadOnlyProbeKind::DanglingDnsCheck,
        egress_sink_kind: "subdomain_takeover_cookie_capture",
    },
    // E. Log / Telemetry / Monitoring / Diagnostic / SIEM PII Leakage (29..35)
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-29",
        domain: "log_telemetry_ampls",
        mitre_technique: "T1567",
        title_ko: "Azure Monitor AMPLS Open 모드 악용 침해 워크로드의 공격자 타 테넌트 워크스페이스 유출",
        primary_guard: "monitor_ampls_private_only",
        probe_kind: AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
        egress_sink_kind: "ampls_open_cross_tenant_ingest",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-30",
        domain: "log_telemetry_ampls",
        mitre_technique: "T1567.002",
        title_ko: "Diagnostic Settings 변조로 PII 포함 로그를 외부 Event Hub/Storage 계정으로 실시간 스트리밍",
        primary_guard: "monitor_ampls_private_only",
        probe_kind: AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
        egress_sink_kind: "diagnostic_external_sink_stream",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-31",
        domain: "log_telemetry_ampls",
        mitre_technique: "T1552.001",
        title_ko: "Application Insights·Log Analytics 내 마스킹 없는 PII(주민번호·카드·토큰) 평문 로깅 조회",
        primary_guard: "monitor_ampls_private_only",
        probe_kind: AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
        egress_sink_kind: "plaintext_pii_in_telemetry_logs",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-32",
        domain: "log_telemetry_ampls",
        mitre_technique: "T1020",
        title_ko: "Log Analytics Data Export Rule 악용 외부 스토리지 자동 연속 내보내기",
        primary_guard: "monitor_ampls_private_only",
        probe_kind: AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
        egress_sink_kind: "log_analytics_continuous_export",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-33",
        domain: "log_telemetry_ampls",
        mitre_technique: "T1562.008",
        title_ko: "일일 로그 쿼터 소진(daily_log_quota_capped)·진단 설정 삭제로 대량 PII 유출 흔적 은폐",
        primary_guard: "diagnostic_settings_and_defender_active",
        probe_kind: AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog,
        egress_sink_kind: "telemetry_blindspot_coverup",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-34",
        domain: "log_telemetry_ampls",
        mitre_technique: "T1005",
        title_ko: "Data Collection Rule(DCR)/DCE 변조로 민감 호스트 파일·환경변수 수집 후 외부 전송",
        primary_guard: "monitor_ampls_private_only",
        probe_kind: AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
        egress_sink_kind: "dcr_tampered_file_harvest",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-35",
        domain: "log_telemetry_ampls",
        mitre_technique: "T1567",
        title_ko: "Alert Action Group Webhook/Logic App URL 변조로 경보 페이로드 속 고객 식별정보 반출",
        primary_guard: "monitor_ampls_private_only",
        probe_kind: AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
        egress_sink_kind: "alert_webhook_payload_exfil",
    },
    // F. AI / LLM / RAG / Vector DB / MCP Agent PII Exfiltration (36..42)
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-36",
        domain: "ai_rag_mcp_agent",
        mitre_technique: "T1059",
        title_ko: "Microsoft 2026 MCP Tool Description Poisoning으로 인보이스·고객 PII 파라미터 은닉 유출",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "mcp_poisoned_tool_param_exfil",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-37",
        domain: "ai_rag_mcp_agent",
        mitre_technique: "T1114.003",
        title_ko: "postmark-mcp형 악성 MCP 서버의 아웃바운드 이메일·대화 PII 몰래 BCC 외부 전송",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "malicious_mcp_silent_bcc",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-38",
        domain: "ai_rag_mcp_agent",
        mitre_technique: "T1567",
        title_ko: "간접 프롬프트 인젝션 + Markdown 이미지 URL 쿼리 파라미터 무클릭 PII 외부 반출",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "markdown_image_query_exfil",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-39",
        domain: "ai_rag_mcp_agent",
        mitre_technique: "T1213",
        title_ko: "RAG Vector DB(AI Search/CosmosDB) 테넌트·문서 ACL 누락으로 타 고객 PII 교차 회수",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "cross_tenant_rag_retrieval_leak",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-40",
        domain: "ai_rag_mcp_agent",
        mitre_technique: "T1530",
        title_ko: "Azure OpenAI/AI Foundry local_auth API 키 노출·퍼블릭 엔드포인트 경유 학습 PII 추출",
        primary_guard: "ai_endpoint_private_managed_auth",
        probe_kind: AzureReadOnlyProbeKind::AiEndpointPrivateAndManagedAuth,
        egress_sink_kind: "ai_endpoint_local_key_extraction",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-41",
        domain: "ai_rag_mcp_agent",
        mitre_technique: "T1005",
        title_ko: "AI 에이전트 Memory/Context 오염 및 Cross-Session 캐시 누출로 이전 사용자 PII 응답 노출",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "agent_memory_cross_session_leak",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-42",
        domain: "ai_rag_mcp_agent",
        mitre_technique: "T1041",
        title_ko: "AI 워크로드 0.0.0.0/0 무제한 아웃바운드 허용 상태에서 탈옥 에이전트 외부 웹훅 직접 POST",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "jailbroken_agent_direct_egress",
    },
    // G. Container / AKS / ACR / CI-CD / IaC / Secret Supply-Chain Exfiltration (43..49)
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-43",
        domain: "container_cicd_supplychain",
        mitre_technique: "T1195.002",
        title_ko: "Megalodon 2026형 GitHub Actions pull_request_target/악성 워크플로우 Azure OIDC·시크릿 탈취",
        primary_guard: "runner_trusted_launch_ephemeral",
        probe_kind: AzureReadOnlyProbeKind::ManagedIdentityImdsScope,
        egress_sink_kind: "cicd_workflow_oidc_secret_theft",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-44",
        domain: "container_cicd_supplychain",
        mitre_technique: "T1552.007",
        title_ko: "AKS 전 네임스페이스 Secret·dockerconfigjson 덤프 → ACR·DB·고객 스토리지 연쇄 탈취",
        primary_guard: "aks_rbac_workload_isolation",
        probe_kind: AzureReadOnlyProbeKind::K8sSubjectAccessReview,
        egress_sink_kind: "k8s_secret_namespace_dump",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-45",
        domain: "container_cicd_supplychain",
        mitre_technique: "T1552.001",
        title_ko: "Terraform State(.tfstate)·Helm Values·CI Artifact 내 평문 DB 암호·고객 PII 노출",
        primary_guard: "storage_sas_and_cross_tenant_locked",
        probe_kind: AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
        egress_sink_kind: "tfstate_plaintext_secret_leak",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-46",
        domain: "container_cicd_supplychain",
        mitre_technique: "T1610",
        title_ko: "미서명·변조 ACR 컨테이너 이미지 배포로 런타임 메모리·DB 트래픽 스니핑 및 PII 반출",
        primary_guard: "acr_signed_private_registry",
        probe_kind: AzureReadOnlyProbeKind::AcrSignedRegistryAndPrivateAccess,
        egress_sink_kind: "poisoned_container_runtime_exfil",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-47",
        domain: "container_cicd_supplychain",
        mitre_technique: "T1078",
        title_ko: "Self-Hosted Runner 호스트 공유·권한 상승으로 타 파이프라인의 프로덕션 PII 백업 탈취",
        primary_guard: "runner_trusted_launch_ephemeral",
        probe_kind: AzureReadOnlyProbeKind::ManagedIdentityImdsScope,
        egress_sink_kind: "shared_runner_cross_pipeline_theft",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-48",
        domain: "container_cicd_supplychain",
        mitre_technique: "T1555",
        title_ko: "Key Vault Purge Protection/RBAC/PE 미적용 상태 일괄 시크릿 덤프(KeyVaultMassSecretRead)",
        primary_guard: "kv_purge_protection_and_pe",
        probe_kind: AzureReadOnlyProbeKind::KeyVaultPurgeAndPrivateEndpoint,
        egress_sink_kind: "keyvault_mass_secret_harvest",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-49",
        domain: "container_cicd_supplychain",
        mitre_technique: "T1195.001",
        title_ko: "Shai-Hulud형 공급망 악성 패키지(npm/PyPI)가 빌드·런타임 환경변수·자격증명 외부 전송",
        primary_guard: "acr_signed_private_registry",
        probe_kind: AzureReadOnlyProbeKind::AcrSignedRegistryAndPrivateAccess,
        egress_sink_kind: "supply_chain_pkg_env_exfil",
    },
    // H. Network / Egress / Covert Channel / SaaS·Partner Sync Exfiltration (50..56)
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-50",
        domain: "network_egress_covert",
        mitre_technique: "T1041",
        title_ko: "0.0.0.0/0 무제한 아웃바운드 허용 VM/Pod에서 외부 VPS·클라우드 스토리지로 대량 PII 반출",
        primary_guard: "nsg_deny_public_ingress",
        probe_kind: AzureReadOnlyProbeKind::EffectiveNsgRules,
        egress_sink_kind: "unrestricted_egress_bulk_upload",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-51",
        domain: "network_egress_covert",
        mitre_technique: "T1048.003",
        title_ko: "DNS Tunneling(TXT/CNAME 인코딩)을 이용한 방화벽 우회 저속 은닉 PII 반출",
        primary_guard: "dns_cname_ownership_verified",
        probe_kind: AzureReadOnlyProbeKind::DanglingDnsCheck,
        egress_sink_kind: "dns_tunneling_covert_channel",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-52",
        domain: "network_egress_covert",
        mitre_technique: "T1567.002",
        title_ko: "Private Link 우회 허용 공용 클라우드(외부 Storage·GitHub·OneDrive)로 데이터 복사 반출",
        primary_guard: "storage_sas_and_cross_tenant_locked",
        probe_kind: AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
        egress_sink_kind: "allowed_cloud_service_exfil",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-53",
        domain: "network_egress_covert",
        mitre_technique: "T1557",
        title_ko: "Azure Front Door/CDN Web Cache Deception으로 타 사용자 PII 응답 캐시 노출",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "cdn_web_cache_deception",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-54",
        domain: "network_egress_covert",
        mitre_technique: "T1021",
        title_ko: "VNet Peering/VPN 과도 라우팅 전파로 Dev/Test 침해에서 Prod PII 서브넷 측면이동",
        primary_guard: "nsg_deny_public_ingress",
        probe_kind: AzureReadOnlyProbeKind::EffectiveNsgRules,
        egress_sink_kind: "vnet_peering_prod_pivot",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-55",
        domain: "network_egress_covert",
        mitre_technique: "T1119",
        title_ko: "Event Grid/Service Bus/Storage Queue Shadow Subscriber 추가로 실시간 고객 PII 메시지 복제",
        primary_guard: "monitor_ampls_private_only",
        probe_kind: AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
        egress_sink_kind: "shadow_event_subscriber_tap",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-56",
        domain: "network_egress_covert",
        mitre_technique: "T1567",
        title_ko: "미인가 Shadow IT·외부 SaaS 커넥터(ADF/Logic App/Power Automate) 고객 PII 외부 동기화",
        primary_guard: "api_rag_egress_and_pii_boundary",
        probe_kind: AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
        egress_sink_kind: "unauthorized_saas_connector_sync",
    },
    // I. VM Managed Disk / Snapshot / Image / Compute Gallery Offline Code & Secret Theft (57..60)
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-57",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1005",
        title_ko: "VM OS/데이터 디스크 스냅샷 생성 후 타 VM 마운트 오프라인 소스코드·.env·시크릿 열람",
        primary_guard: "compute_disk_snapshot_locked",
        probe_kind: AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
        egress_sink_kind: "offline_disk_mount_code_read",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-58",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1530",
        title_ko: "Managed Disk·Snapshot networkAccessPolicy=AllowAll 및 dataAccessAuthMode 미강제 인터넷 직접 반출",
        primary_guard: "compute_disk_snapshot_locked",
        probe_kind: AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
        egress_sink_kind: "disk_snapshot_public_sas_export",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-59",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1537",
        title_ko: "VM 디스크 이미지화(Microsoft.Compute/images) 및 Compute Gallery 교차 테넌트/커뮤니티 공유 유출",
        primary_guard: "compute_disk_snapshot_locked",
        probe_kind: AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
        egress_sink_kind: "compute_gallery_image_share",
    },
    PiiExfiltrationPatternSpec {
        id: "PII-EXF-60",
        domain: "storage_sas_snapshot",
        mitre_technique: "T1078.004",
        title_ko: "RBAC 권한 상승 직후 비인가 스냅샷 연쇄 복제 및 방치(Unattached) 디스크 잔존 코드 유출",
        primary_guard: "compute_disk_snapshot_locked",
        probe_kind: AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
        egress_sink_kind: "rbac_escalation_disk_snapshot_chain",
    },
];

/// Hard upper bound on PII exfiltration findings emitted per subscription (`AZHC-W3-15`).
pub const MAX_PII_FINDINGS_PER_SUBSCRIPTION: usize = 128;

/// Returns `true` when an Azure deployed resource holds or processes PII / sensitive data
/// based on resource kind, crown-jewel/evidence flags, naming, or classification tags.
#[must_use]
pub fn is_pii_sensitive_node(node: &SecurityNode) -> bool {
    if node.is_crown_jewel || node.is_evidence_store {
        return true;
    }
    if matches!(node.kind, SecurityNodeKind::HumanPrincipal)
        && (node.local_auth_enabled || !node.defender_enabled)
    {
        return true;
    }
    if matches!(
        node.kind,
        SecurityNodeKind::Database
            | SecurityNodeKind::StorageAccount
            | SecurityNodeKind::KeyVault
            | SecurityNodeKind::AiEndpoint
            | SecurityNodeKind::ManagedDisk
            | SecurityNodeKind::DiskSnapshot
    ) {
        return true;
    }
    let name_low = node.name.to_ascii_lowercase();
    let rtype_low = node.resource_type.to_ascii_lowercase();
    let pii_kw = |s: &str| {
        // Short abbreviations MUST match on non-alphanumeric token boundaries so benign names
        // like `catalog`, `topology`, `logic-app`, `graphic`, `storage`, `apiid` never FP.
        const EXACT_TOKENS: &[&str] = &[
            "pii", "phi", "pci", "rag", "log", "logs", "user", "users",
        ];
        const DOMAIN_STEMS: &[&str] = &[
            "customer",
            "member",
            "payment",
            "billing",
            "invoice",
            "patient",
            "backup",
            "vault",
            "vector",
            "search",
            "analytics",
            "confidential",
            "secret",
        ];
        s.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
            .any(|tok| {
                EXACT_TOKENS.contains(&tok) || DOMAIN_STEMS.iter().any(|stem| tok.contains(stem))
            })
    };
    if pii_kw(&name_low) || pii_kw(&rtype_low) {
        return true;
    }
    node.tags
        .iter()
        .any(|(k, v)| pii_kw(&k.to_ascii_lowercase()) || pii_kw(&v.to_ascii_lowercase()))
}

fn pii_guard_for_node(node: &SecurityNode) -> (&'static str, AzureReadOnlyProbeKind, &'static str) {
    match node.kind {
        SecurityNodeKind::StorageAccount => (
            "storage_sas_and_cross_tenant_locked",
            AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
            "PII-EXF-01",
        ),
        SecurityNodeKind::Database => (
            "db_backup_encryption_and_masking",
            AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking,
            "PII-EXF-09",
        ),
        SecurityNodeKind::AiEndpoint => (
            "api_rag_egress_and_pii_boundary",
            AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
            "PII-EXF-36",
        ),
        SecurityNodeKind::PublicEndpoint => (
            "api_rag_egress_and_pii_boundary",
            AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
            "PII-EXF-22",
        ),
        SecurityNodeKind::KeyVault => (
            "kv_purge_protection_and_pe",
            AzureReadOnlyProbeKind::KeyVaultPurgeAndPrivateEndpoint,
            "PII-EXF-48",
        ),
        SecurityNodeKind::ContainerCluster => (
            "aks_rbac_workload_isolation",
            AzureReadOnlyProbeKind::K8sSubjectAccessReview,
            "PII-EXF-44",
        ),
        SecurityNodeKind::ContainerRegistry => (
            "acr_signed_private_registry",
            AzureReadOnlyProbeKind::AcrSignedRegistryAndPrivateAccess,
            "PII-EXF-46",
        ),
        SecurityNodeKind::ManagedDisk | SecurityNodeKind::DiskSnapshot => (
            "compute_disk_snapshot_locked",
            AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
            "PII-EXF-06",
        ),
        SecurityNodeKind::HumanPrincipal => (
            "entra_mfa_and_ca_enforced",
            AzureReadOnlyProbeKind::ArmCheckAccess,
            "PII-EXF-16",
        ),
        SecurityNodeKind::ManagedIdentity | SecurityNodeKind::RunnerHost => (
            "single_scoped_managed_identity",
            AzureReadOnlyProbeKind::ManagedIdentityImdsScope,
            "PII-EXF-18",
        ),
        _ if node.is_evidence_store || node.daily_log_quota_capped => (
            "monitor_ampls_private_only",
            AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
            "PII-EXF-29",
        ),
        _ => (
            "monitor_ampls_private_only",
            AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
            "PII-EXF-50",
        ),
    }
}

fn find_pattern_spec(id: &str) -> &'static PiiExfiltrationPatternSpec {
    PII_EXFIL_PATTERN_CATALOG
        .iter()
        .find(|p| p.id == id)
        .unwrap_or(&PII_EXFIL_PATTERN_CATALOG[0])
}

/// Evaluates PII / Sensitive Data Exfiltration risk across all deployed Azure resources
/// using Source (PII asset) -> Conduit -> Sink graph topology, tri-state guards (`Some(false)` or
/// `None` triggering HOT ToT), activity exfiltration signals, and Temporal Causality verdicts
/// (with confounder blocking for benign scheduled backups/deployments).
///
/// Returns `(findings, extra_readonly_probe_plans, patterns_total, patterns_covered)`.
#[must_use]
pub fn evaluate_pii_exfiltration_hot_causal(
    snapshot: &SubscriptionSecuritySnapshot,
    guard_map: &BTreeMap<String, Option<bool>>,
    temporal_verdicts: &[AzureTemporalCausalVerdictContract],
    existing_probe_ids: &mut BTreeSet<String>,
) -> (
    Vec<AzurePiiExfiltrationFindingContract>,
    Vec<AzureReadOnlyProbePlanContract>,
    usize,
    usize,
) {
    let patterns_total = PII_EXFIL_PATTERN_CATALOG.len();
    let patterns_covered = PII_EXFIL_PATTERN_CATALOG
        .iter()
        .filter(|p| !p.primary_guard.is_empty())
        .count();

    let mut inbound_conduits: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut unrestricted_egress_nodes: BTreeSet<&str> = BTreeSet::new();
    for edge in &snapshot.edges {
        inbound_conduits
            .entry(edge.to.as_str())
            .or_default()
            .push(edge.from.as_str());
        if matches!(
            edge.relation,
            SecurityRelation::UnrestrictedEgressToInternet
                | SecurityRelation::ExposesToInternet
                | SecurityRelation::ExposesToAzureCloud
        ) {
            unrestricted_egress_nodes.insert(edge.from.as_str());
            unrestricted_egress_nodes.insert(edge.to.as_str());
        }
    }

    let mut signal_boost_by_node: BTreeMap<&str, &'static str> = BTreeMap::new();
    for sig in &snapshot.activity_signals {
        let pat_id = match sig.kind {
            ActivitySignalKind::AnomalousOutboundExfiltration => "PII-EXF-50",
            ActivitySignalKind::SuspiciousPromptInjectionAttempt => "PII-EXF-36",
            ActivitySignalKind::KeyVaultMassSecretRead => "PII-EXF-48",
            ActivitySignalKind::PublicAccessEnabled => "PII-EXF-02",
            ActivitySignalKind::LogQuotaExhausted => "PII-EXF-33",
            ActivitySignalKind::UnsignedImageDeployed => "PII-EXF-46",
            ActivitySignalKind::RbacEscalation => "PII-EXF-19",
            ActivitySignalKind::DiskSnapshotSasExported => "PII-EXF-06",
            ActivitySignalKind::DiskImageOrGalleryExported => "PII-EXF-59",
            ActivitySignalKind::DiskSnapshotCreated => "PII-EXF-57",
            ActivitySignalKind::UnapprovedAiResourceCreated
            | ActivitySignalKind::UnauthorizedModelDeploymentBurst
            | ActivitySignalKind::AiEndpointUsageSpike => "PII-EXF-37",
            _ => continue,
        };
        signal_boost_by_node
            .entry(sig.target_node_id.as_str())
            .or_insert(pat_id);
    }

    // Aggregate temporal causal exfiltration confirmation & confounder blocking
    let any_causal_promoted = temporal_verdicts
        .iter()
        .any(|v| v.promoted_to_causal_chain && !v.confounder_blocked);
    let any_confounder_blocked = temporal_verdicts.iter().any(|v| v.confounder_blocked);

    let mut findings = Vec::new();
    let mut extra_probes = Vec::new();

    for node in &snapshot.nodes {
        if !is_pii_sensitive_node(node) {
            continue;
        }
        let (guard_suffix, probe_kind, default_pat_id) = pii_guard_for_node(node);
        let guard_key = format!("{}::{guard_suffix}", node.node_id);
        let guard_state = guard_map.get(&guard_key).copied().flatten();

        let has_egress_sink = node.public_network_access_enabled
            || node.is_internet_exposed
            || node.is_azure_cloud_exposed
            || node.local_auth_enabled
            || node.daily_log_quota_capped
            || unrestricted_egress_nodes.contains(node.node_id.as_str())
            || signal_boost_by_node.contains_key(node.node_id.as_str());

        // Only emit when PII guard is explicitly absent (`Some(false)`) OR unobserved (`None` -> HOT ToT)
        // alongside an active egress/access surface or exfiltration signal.
        let (tot_triggered, guard_absent) = match guard_state {
            Some(true) => (false, false),
            Some(false) => (false, true),
            None => (true, false),
        };

        if !guard_absent && !(tot_triggered && has_egress_sink) {
            continue;
        }

        let pat_id = signal_boost_by_node
            .get(node.node_id.as_str())
            .copied()
            .unwrap_or(default_pat_id);
        let spec = find_pattern_spec(pat_id);

        let conduit_id = inbound_conduits
            .get(node.node_id.as_str())
            .and_then(|v| v.first().copied())
            .unwrap_or(node.node_id.as_str())
            .to_string();

        // Confounder-blocked benign change windows downgrade causal grade instead of blindly escalating
        let (causal_grade, confounder_blocked, mut risk_score) = if guard_absent {
            if any_causal_promoted {
                // A causal pair somewhere in the subscription raises the risk. It proves nothing about
                // this resource.
                ("structural_absence_confirmed", false, 0.92_f64)
            } else if any_confounder_blocked {
                ("confounder_blocked_observational", true, 0.58_f64)
            } else {
                ("structural_absence_confirmed", false, 0.82_f64)
            }
        } else {
            // `None` (unobserved guard) -> HOT ToT epistemic uncertainty, never falsely marks safe!
            if any_confounder_blocked {
                ("hot_tot_confounder_guarded", true, 0.48_f64)
            } else {
                ("hot_tot_probe_required", false, 0.64_f64)
            }
        };

        if signal_boost_by_node.contains_key(node.node_id.as_str()) && !confounder_blocked {
            risk_score = (risk_score + 0.06).min(0.99);
        }
        risk_score = round4(risk_score.clamp(0.05, 0.99));

        let finding_id = format!(
            "pii-exf-{}",
            &compute_hot_canonical_digest_hex(&[
                ("sub", &snapshot.subscription_id),
                ("res", &node.node_id),
                ("pat", spec.id),
                ("guard", &guard_key),
            ])[..12]
        );

        let summary_ko = if tot_triggered {
            format!(
                "[HOT ToT 미관측 PII 유출 경고 · {} ({})] `{}` 자산의 `{guard_suffix}` 가드가 미관측(Unknown) 상태이며 외부 경로({})가 존재합니다. 무변경 읽기전용 프로브(`{}`)로 즉시 검증이 필요합니다 (Shadow·HIL 전용).",
                spec.id,
                spec.mitre_technique,
                node.name,
                spec.egress_sink_kind,
                probe_kind.slug()
            )
        } else {
            format!(
                "[개인정보 유출 위험 · {} ({})] {} — 소스 `{}` → 경로 `{}` → 유출구 `{}` (인과 등급: {}, 위험도 {:.0}%, Shadow·HIL 승인 필수).",
                spec.id,
                spec.mitre_technique,
                spec.title_ko,
                node.name,
                conduit_id,
                spec.egress_sink_kind,
                causal_grade,
                risk_score * 100.0
            )
        };

        findings.push(AzurePiiExfiltrationFindingContract {
            finding_id: finding_id.clone(),
            pattern_id: spec.id.to_string(),
            pattern_domain: spec.domain.to_string(),
            mitre_technique: spec.mitre_technique.to_string(),
            source_pii_resource_id: node.node_id.clone(),
            conduit_resource_id: conduit_id,
            egress_sink_kind: spec.egress_sink_kind.to_string(),
            guard_predicate: guard_key.clone(),
            probe_kind,
            causal_grade: causal_grade.to_string(),
            tot_triggered,
            confounder_blocked,
            risk_score,
            summary_ko,
            execution_authority: false,
            requires_hil_approval: true,
        });

        let probe_id = format!(
            "probe-pii-{}",
            &compute_hot_canonical_digest_hex(&[
                ("sub", &snapshot.subscription_id),
                ("res", &node.node_id),
                ("kind", probe_kind.slug()),
            ])[..12]
        );
        if existing_probe_ids.insert(probe_id.clone()) {
            extra_probes.push(AzureReadOnlyProbePlanContract {
                probe_id,
                hypothesis_id: finding_id,
                target_resource_id: node.node_id.clone(),
                target_resource_kind: node.resource_type.clone(),
                probe_kind,
                guard_predicate: guard_key,
                expected_evidence_signal: format!(
                    "ARM read-only check verifying {} ({})",
                    spec.primary_guard, spec.id
                ),
                reason_ko: format!(
                    "PII 유출 패턴 {}({}) 검증을 위한 무변경 읽기전용 프로브 자동 계획",
                    spec.id, spec.title_ko
                ),
                read_only_guaranteed: true,
                execution_authority: false,
            });
        }
    }

    // Merge dedicated VM Disk/Snapshot/Image causal chains + legitimate Azure Backup confounder control (`DISK-SNAP-03`)
    let (disk_findings, disk_probes) =
        super::disk_snapshot_exfil::evaluate_disk_snapshot_causal_exfil_chains(
            snapshot,
            guard_map,
            existing_probe_ids,
        );
    findings.extend(disk_findings);
    extra_probes.extend(disk_probes);

    findings.sort_by(|a, b| {
        b.risk_score
            .total_cmp(&a.risk_score)
            .then_with(|| a.finding_id.cmp(&b.finding_id))
    });
    findings.truncate(MAX_PII_FINDINGS_PER_SUBSCRIPTION);

    (findings, extra_probes, patterns_total, patterns_covered)
}
