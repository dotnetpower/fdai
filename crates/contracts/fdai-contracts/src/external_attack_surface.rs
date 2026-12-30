// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Canonical External Attack Surface Management (EASM) contracts for FDAI.
//!
//! Defines the normalized Outside-In observation envelope, the 12-domain EASM
//! detection taxonomy, FDAI's 3-tier terminology classification, Fail-Closed
//! authorization scope policy, 4-state Inside-Out/Outside-In reconciliation
//! states, and independent external containment verification receipts.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

pub const EASM_CONTRACT_SCHEMA_VERSION: &str = "fdai.easm.v1";

/// Canonical 12-domain EASM detection taxonomy aligned with major EASM platforms
/// and mapped onto FDAI's operational rollout priorities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EasmDetectionDomain {
    AssetShadowIt,
    RemoteAccessLoginVpn,
    DatabaseStorageInternal,
    DevOpsApiDefault,
    SoftwareCveKevEol,
    WebHeadersPrivacy,
    SslTlsCrypto,
    DomainDnsEmailAuth,
    SecretOsintLeak,
    CloudMisconfig,
    IotOtIcs,
    IpReputationEoc,
}

impl EasmDetectionDomain {
    pub const ALL: [Self; 12] = [
        Self::AssetShadowIt,
        Self::RemoteAccessLoginVpn,
        Self::DatabaseStorageInternal,
        Self::DevOpsApiDefault,
        Self::SoftwareCveKevEol,
        Self::WebHeadersPrivacy,
        Self::SslTlsCrypto,
        Self::DomainDnsEmailAuth,
        Self::SecretOsintLeak,
        Self::CloudMisconfig,
        Self::IotOtIcs,
        Self::IpReputationEoc,
    ];

    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::AssetShadowIt => "EASM-01",
            Self::RemoteAccessLoginVpn => "EASM-02",
            Self::DatabaseStorageInternal => "EASM-03",
            Self::DevOpsApiDefault => "EASM-04",
            Self::SoftwareCveKevEol => "EASM-05",
            Self::WebHeadersPrivacy => "EASM-06",
            Self::SslTlsCrypto => "EASM-07",
            Self::DomainDnsEmailAuth => "EASM-08",
            Self::SecretOsintLeak => "EASM-09",
            Self::CloudMisconfig => "EASM-10",
            Self::IotOtIcs => "EASM-11",
            Self::IpReputationEoc => "EASM-12",
        }
    }

    #[must_use]
    pub const fn rollout_priority(&self) -> &'static str {
        match self {
            Self::AssetShadowIt
            | Self::RemoteAccessLoginVpn
            | Self::DatabaseStorageInternal
            | Self::DevOpsApiDefault
            | Self::SoftwareCveKevEol
            | Self::CloudMisconfig => "P0",
            Self::WebHeadersPrivacy
            | Self::SslTlsCrypto
            | Self::DomainDnsEmailAuth
            | Self::SecretOsintLeak => "P1",
            Self::IotOtIcs | Self::IpReputationEoc => "P2",
        }
    }

    #[must_use]
    pub const fn label_en(&self) -> &'static str {
        match self {
            Self::AssetShadowIt => "Asset & Shadow IT Discovery",
            Self::RemoteAccessLoginVpn => "Remote Access, Login & VPN Portals",
            Self::DatabaseStorageInternal => "Exposed Databases & Internal Protocols",
            Self::DevOpsApiDefault => "DevOps, API & Default Surfaces",
            Self::SoftwareCveKevEol => "Registered Software CVE, KEV & EOL",
            Self::WebHeadersPrivacy => "Web Security Headers & Privacy",
            Self::SslTlsCrypto => "SSL/TLS Certificates & Cryptography",
            Self::DomainDnsEmailAuth => "Domain, DNS & Email Authentication",
            Self::SecretOsintLeak => "Credential, Secret & OSINT Leakage",
            Self::CloudMisconfig => "Cloud Storage & Workload Exposure",
            Self::IotOtIcs => "IoT, OT & Industrial Protocols",
            Self::IpReputationEoc => "IP Reputation & Evidence of Compromise",
        }
    }

    #[must_use]
    pub const fn label_ko(&self) -> &'static str {
        match self {
            Self::AssetShadowIt => "자산 및 Shadow IT 식별",
            Self::RemoteAccessLoginVpn => "원격 접속 · 로그인 · VPN 포털",
            Self::DatabaseStorageInternal => "DB · 스토리지 · 내부 프로토콜 노출",
            Self::DevOpsApiDefault => "DevOps · API · 기본 페이지 노출",
            Self::SoftwareCveKevEol => "공식 소프트웨어 CVE · KEV · EOL",
            Self::WebHeadersPrivacy => "웹 보안 헤더 · 개인정보 보호",
            Self::SslTlsCrypto => "SSL/TLS 인증서 · 암호화 구성",
            Self::DomainDnsEmailAuth => "도메인 · DNS · 이메일 인증",
            Self::SecretOsintLeak => "자격증명 · 비밀정보 · OSINT 유출",
            Self::CloudMisconfig => "클라우드 스토리지 · 워크로드 노출",
            Self::IotOtIcs => "IoT · OT · 산업 제어 프로토콜",
            Self::IpReputationEoc => "IP 평판 · 침해 징후(EoC)",
        }
    }
}

/// FDAI 3-tier finding classification preserving strict terminology boundaries:
/// - `ConfirmedCveKev`: registered CVE/KEV only ("취약점")
/// - `LatentExposureRisk`: exposed ports, portals, misconfigurations, attack paths ("노출 · 연계 위험")
/// - `PredictivePreCheckSignal`: visual or heuristic pre-check signals ("사전 점검 신호")
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EasmFindingTier {
    ConfirmedCveKev,
    LatentExposureRisk,
    PredictivePreCheckSignal,
}

impl EasmFindingTier {
    #[must_use]
    pub const fn label_en(&self) -> &'static str {
        match self {
            Self::ConfirmedCveKev => "Registered Vulnerability (CVE/KEV)",
            Self::LatentExposureRisk => "Exposure & Attack-Path Risk",
            Self::PredictivePreCheckSignal => "Pre-Check Signal",
        }
    }

    #[must_use]
    pub const fn label_ko(&self) -> &'static str {
        match self {
            Self::ConfirmedCveKev => "공식 취약점 (CVE/KEV)",
            Self::LatentExposureRisk => "노출 · 연계 위험",
            Self::PredictivePreCheckSignal => "사전 점검 신호",
        }
    }
}

/// Four-state reconciliation result between Outside-In observations and Inside-Out Azure ARG inventory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EasmReconciliationState {
    ManagedConfirmed,
    ManagedDrift,
    UnmanagedShadowIt,
    ExternalThirdParty,
}

impl EasmReconciliationState {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::ManagedConfirmed => "managed_confirmed",
            Self::ManagedDrift => "managed_drift",
            Self::UnmanagedShadowIt => "unmanaged_shadow_it",
            Self::ExternalThirdParty => "external_third_party",
        }
    }
}

/// Origin of an external surface observation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EasmProviderSource {
    #[default]
    CsvAttachment,
    Tier1PassiveOsint,
    Tier1ActiveProbe,
    DefenderEasm,
    CensysAsm,
    Shodan,
    CriminalIp,
}

/// Canonical normalized record representing one observed external endpoint or host exposure.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalSurfaceObservation {
    pub observation_id: String,
    pub source: EasmProviderSource,
    pub host: String,
    pub ip: String,
    pub port: u16,
    pub protocol: String,
    pub url: String,
    pub http_status: Option<u16>,
    pub page_title: String,
    pub server_banner: String,
    pub tls_version: String,
    pub cert_days_remaining: Option<i32>,
    pub missing_security_headers: Vec<String>,
    pub cve_ids: Vec<String>,
    pub kev_listed: bool,
    pub eol_product: bool,
    pub tags: Vec<String>,
    pub observed_at_ms: i64,
    pub azure_resource_id: Option<String>,
    pub subscription_id: Option<String>,
}

/// Fail-Closed authorization scope registry for ownership-verified external probing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizationScopePolicy {
    pub verified_domains: Vec<String>,
    pub dns_txt_verified_domains: Vec<String>,
    pub azure_arg_public_ips: Vec<String>,
    pub azure_arg_fqdns: Vec<String>,
    pub explicit_approved_cidrs_or_ips: Vec<String>,
    pub max_requests_per_domain_per_min: u32,
}

/// Deterministic decision returned by the Fail-Closed Authorization Scope Gate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorizationScopeDecision {
    Allowed {
        ownership_basis: String,
    },
    DeniedBlockedAddress {
        reason: String,
    },
    DeniedUnverifiedOwnership {
        reason: String,
    },
    DeniedThirdPartyHost {
        reason: String,
    },
    DeniedInvalidTarget {
        reason: String,
    },
}

impl AuthorizationScopeDecision {
    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }
}

/// Deterministic attacker-ROI triage assessment for one external surface observation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EasmRoiAssessment {
    pub observation_id: String,
    pub host: String,
    pub ip: String,
    pub port: u16,
    pub url: String,
    pub domain: EasmDetectionDomain,
    pub tier: EasmFindingTier,
    pub reconciliation_state: EasmReconciliationState,
    pub attacker_roi_score: u8,
    pub severity: String,
    pub surface_category: String,
    pub visual_capture_recommended: bool,
    pub scope_allowed: bool,
    pub rationale_en: String,
    pub rationale_ko: String,
    pub recommended_action_type: Option<String>,
    pub cve_ids: Vec<String>,
    pub kev_listed: bool,
}

/// Quantitative summary produced by the deterministic EASM triage engine.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EasmTriageSummary {
    pub total_observations: usize,
    pub unique_hosts: usize,
    pub critical_count: usize,
    pub high_count: usize,
    pub medium_count: usize,
    pub low_count: usize,
    pub confirmed_cve_kev_count: usize,
    pub latent_exposure_count: usize,
    pub predictive_signal_count: usize,
    pub login_or_vpn_portals: usize,
    pub exposed_db_or_admin_ports: usize,
    pub dev_or_default_surfaces: usize,
    pub managed_confirmed_count: usize,
    pub managed_drift_count: usize,
    pub shadow_it_count: usize,
    pub third_party_count: usize,
    pub scope_allowed_for_probe: usize,
    pub scope_denied_count: usize,
    pub visual_capture_candidates: usize,
}

/// Complete deterministic EASM triage report.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EasmTriageReport {
    pub schema_version: String,
    pub summary: EasmTriageSummary,
    pub assessments: Vec<EasmRoiAssessment>,
}

/// Independent post-remediation external effect observation receipt (Heimdall -> Saga).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalEffectVerificationReceipt {
    pub action_run_id: String,
    pub target_url: String,
    pub before_http_status: Option<u16>,
    pub after_http_status: Option<u16>,
    pub before_reachable: bool,
    pub after_reachable: bool,
    pub before_dhash64: Option<u64>,
    pub after_dhash64: Option<u64>,
    pub containment_verified: bool,
    pub observed_at_ms: i64,
    pub detail: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easm_contract_preserves_12_domains_and_strict_3tier_terminology() {
        assert_eq!(EasmDetectionDomain::ALL.len(), 12);
        for d in EasmDetectionDomain::ALL {
            assert!(d.code().starts_with("EASM-"));
            assert!(!d.label_en().is_empty());
            assert!(!d.label_ko().is_empty());
        }
        assert!(EasmFindingTier::ConfirmedCveKev.label_ko().contains("취약점"));
        assert!(!EasmFindingTier::LatentExposureRisk.label_ko().contains("취약점"));
        assert!(!EasmFindingTier::PredictivePreCheckSignal.label_ko().contains("취약점"));

        let obs = ExternalSurfaceObservation {
            observation_id: String::from("obs-1"),
            source: EasmProviderSource::CsvAttachment,
            host: String::from("vpn.example.com"),
            ip: String::from("203.0.113.10"),
            port: 443,
            protocol: String::from("https"),
            url: String::from("https://vpn.example.com/remote/login"),
            http_status: Some(200),
            page_title: String::from("SSL VPN Login"),
            ..Default::default()
        };
        let encoded = serde_json::to_string(&obs).expect("serialize observation");
        let decoded: ExternalSurfaceObservation =
            serde_json::from_str(&encoded).expect("deserialize observation");
        assert_eq!(obs, decoded);
    }
}
