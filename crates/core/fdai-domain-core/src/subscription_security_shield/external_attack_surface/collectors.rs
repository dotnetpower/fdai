// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Tier 1 passive OSINT/hygiene analyzers and Tier 2 BYOK EASM / EoC connector contracts.
//!
//! Strictly deterministic, zero raw secret retention (redacts discovered credentials to masked
//! previews), Fail-Closed Authorization Scope Gate enforced, and strictly aligned with the
//! three-tier terminology contract (`ConfirmedCveKev` vs `LatentExposureRisk` vs
//! `PredictivePreCheckSignal`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use fdai_contracts::external_attack_surface::{
    AuthorizationScopePolicy, EasmDetectionDomain, EasmFindingTier, EasmProviderSource,
    ExternalSurfaceObservation,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::subscription_security_shield::external_attack_surface::scope_gate::{
    is_valid_host_label, validate_authorization_scope,
};

const DANGLING_CLOUD_SUFFIXES: &[&str] = &[
    ".azurewebsites.net",
    ".cloudapp.azure.com",
    ".cloudapp.net",
    ".blob.core.windows.net",
    ".trafficmanager.net",
    ".azurefd.net",
    ".azure-api.net",
    ".azurecr.io",
    ".azureedge.net",
    ".herokuapp.com",
    ".s3.amazonaws.com",
    ".github.io",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassiveDnsEmailSnapshot {
    pub domain: String,
    pub cname_target: Option<String>,
    pub cname_target_resolves: bool,
    pub spf_record: Option<String>,
    pub dmarc_record: Option<String>,
    pub dkim_selectors_present: bool,
    pub observed_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassiveCtTlsSnapshot {
    pub host: String,
    pub resolved_ip: String,
    pub port: u16,
    pub tls_version: String,
    pub cert_days_remaining: Option<i32>,
    pub self_signed: bool,
    pub ct_log_source: String,
    pub observed_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicJsSecretFinding {
    pub source_url: String,
    pub host: String,
    pub secret_kind: String,
    pub masked_preview: String,
    pub domain: EasmDetectionDomain,
    pub tier: EasmFindingTier,
    pub severity: String,
    pub rationale_ko: String,
    pub rationale_en: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ByokEasmProvider {
    DefenderEasm,
    Censys,
    Shodan,
    CriminalIp,
}

impl ByokEasmProvider {
    #[must_use]
    pub fn canonical_base_url(self) -> &'static str {
        match self {
            Self::DefenderEasm => "https://management.azure.com",
            Self::Censys => "https://search.censys.io/api/v2",
            Self::Shodan => "https://api.shodan.io",
            Self::CriminalIp => "https://api.criminalip.io/v1",
        }
    }

    #[must_use]
    pub fn provider_source(self) -> EasmProviderSource {
        match self {
            Self::DefenderEasm => EasmProviderSource::DefenderEasm,
            Self::Censys => EasmProviderSource::CensysAsm,
            Self::Shodan => EasmProviderSource::Shodan,
            Self::CriminalIp => EasmProviderSource::CriminalIp,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DefenderEasm => "defender_easm",
            Self::Censys => "censys",
            Self::Shodan => "shodan",
            Self::CriminalIp => "criminal_ip",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByokConnectorConfig {
    pub provider: ByokEasmProvider,
    /// Environment variable / secret store key name ONLY (never a literal API key).
    pub credential_env_var: String,
    pub read_only_enforced: bool,
    pub max_requests_per_minute: u16,
    pub timeout_secs: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByokProviderRequestSpec {
    pub provider: ByokEasmProvider,
    pub method: String,
    pub endpoint_url: String,
    pub credential_env_var: String,
    pub timeout_secs: u16,
    pub max_requests_per_minute: u16,
}

fn mask_secret_preview(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() < 18 {
        return String::from("****[redacted]");
    }
    let head: String = trimmed.chars().take(3).collect();
    let tail: String = trimmed
        .chars()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{head}****{tail}")
}

fn normalize_host(raw: &str) -> String {
    raw.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// Evaluates Tier 1 passive DNS dangling-CNAME and email-authentication hygiene (SPF/DMARC/DKIM)
/// into canonical `ExternalSurfaceObservation` records strictly gated by `AuthorizationScopePolicy`.
#[must_use]
pub fn evaluate_passive_dns_and_email_hygiene(
    policy: &AuthorizationScopePolicy,
    snapshots: &[PassiveDnsEmailSnapshot],
) -> Vec<ExternalSurfaceObservation> {
    let mut out = Vec::new();
    for snap in snapshots {
        let host = normalize_host(&snap.domain);
        if !is_valid_host_label(&host) {
            continue;
        }
        if !validate_authorization_scope(&host, "", policy).is_allowed() {
            continue;
        }

        if let Some(target_raw) = snap.cname_target.as_deref() {
            let target = normalize_host(target_raw);
            let cloud_suffix = DANGLING_CLOUD_SUFFIXES
                .iter()
                .any(|suffix| target.ends_with(suffix));
            if cloud_suffix && !snap.cname_target_resolves {
                let mut obs = ExternalSurfaceObservation::default();
                obs.observation_id = format!("t1-dangling-cname:{host}:{target}");
                obs.source = EasmProviderSource::Tier1PassiveOsint;
                obs.observed_at_ms = snap.observed_at_ms;
                obs.host = host.clone();
                obs.protocol = String::from("dns");
                obs.server_banner = format!("dangling CNAME -> {target} (NXDOMAIN)");
                obs.tags = vec![
                    String::from("dangling_cname"),
                    String::from("subdomain_takeover_risk"),
                    String::from("easm-08"),
                ];
                out.push(obs);
            }
        }

        let spf_low = snap
            .spf_record
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let spf_weak = spf_low.is_empty() || spf_low.contains("+all") || spf_low.contains("?all");
        let dmarc_low = snap
            .dmarc_record
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let dmarc_weak = dmarc_low.is_empty() || dmarc_low.contains("p=none");

        if spf_weak || dmarc_weak || !snap.dkim_selectors_present {
            let mut gaps = Vec::new();
            if spf_weak {
                gaps.push("spf_missing_or_permissive");
            }
            if dmarc_weak {
                gaps.push("dmarc_missing_or_p_none");
            }
            if !snap.dkim_selectors_present {
                gaps.push("dkim_selector_absent");
            }
            let mut obs = ExternalSurfaceObservation::default();
            obs.observation_id = format!("t1-email-auth:{host}");
            obs.source = EasmProviderSource::Tier1PassiveOsint;
            obs.observed_at_ms = snap.observed_at_ms;
            obs.host = host;
            obs.protocol = String::from("dns");
            obs.server_banner = format!("Email auth gap: {}", gaps.join(", "));
            obs.tags = vec![
                String::from("email_auth_gap"),
                String::from("spf_dmarc_dkim"),
                String::from("easm-08"),
            ];
            out.push(obs);
        }
    }
    out
}

/// Evaluates Tier 1 passive Certificate Transparency & TLS handshake snapshots into canonical
/// `ExternalSurfaceObservation` records after verifying scope authorization.
#[must_use]
pub fn evaluate_passive_ct_and_tls_observations(
    policy: &AuthorizationScopePolicy,
    snapshots: &[PassiveCtTlsSnapshot],
) -> Vec<ExternalSurfaceObservation> {
    let mut out = Vec::new();
    for snap in snapshots {
        let host = normalize_host(&snap.host);
        if !is_valid_host_label(&host) {
            continue;
        }
        if !validate_authorization_scope(&host, snap.resolved_ip.trim(), policy).is_allowed() {
            continue;
        }
        let mut obs = ExternalSurfaceObservation::default();
        obs.observation_id = format!(
            "t1-ct-tls:{}:{}:{}",
            host,
            snap.port,
            snap.ct_log_source.trim()
        );
        obs.source = EasmProviderSource::Tier1PassiveOsint;
        obs.observed_at_ms = snap.observed_at_ms;
        obs.host = host;
        obs.ip = snap.resolved_ip.trim().to_string();
        obs.port = snap.port;
        obs.protocol = String::from("https");
        obs.tls_version = snap.tls_version.trim().to_string();
        obs.cert_days_remaining = snap.cert_days_remaining;
        let mut tags = vec![String::from("ct_log_discovered")];
        if snap.self_signed {
            tags.push(String::from("self_signed_cert"));
        }
        obs.tags = tags;
        out.push(obs);
    }
    out
}

/// Scans public JS/HTML/config response text for accidental credential or endpoint leakage.
/// Always masks matched values so raw secrets never enter findings, logs, or reports.
#[must_use]
pub fn scan_public_js_bundle_for_secrets(
    source_url: &str,
    host: &str,
    content: &str,
) -> Vec<PublicJsSecretFinding> {
    let norm_host = normalize_host(host);
    let mut findings = Vec::new();
    let mut seen_kinds: BTreeSet<String> = BTreeSet::new();

    for line in content.lines().take(50_000) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();

        let has_acct_key =
            low.contains("account") && low.contains("key=") && low.contains("accountname=");
        if has_acct_key && seen_kinds.insert(String::from("azure_storage_connection_string")) {
            findings.push(PublicJsSecretFinding {
                source_url: source_url.to_string(),
                host: norm_host.clone(),
                secret_kind: String::from("azure_storage_connection_string"),
                masked_preview: mask_secret_preview(trimmed),
                domain: EasmDetectionDomain::SecretOsintLeak,
                tier: EasmFindingTier::LatentExposureRisk,
                severity: String::from("critical"),
                rationale_ko: String::from(
                    "공개 클라이언트 번들에서 스토리지 연결 문자열 패턴이 감지되었습니다.",
                ),
                rationale_en: String::from(
                    "Cloud storage connection string pattern detected in public client bundle.",
                ),
            });
        }

        if low.contains("sv=") && low.contains("sig=") && (low.contains("se=") || low.contains("sp=")) {
            if seen_kinds.insert(String::from("azure_sas_token")) {
                findings.push(PublicJsSecretFinding {
                    source_url: source_url.to_string(),
                    host: norm_host.clone(),
                    secret_kind: String::from("azure_sas_token"),
                    masked_preview: mask_secret_preview(trimmed),
                    domain: EasmDetectionDomain::SecretOsintLeak,
                    tier: EasmFindingTier::LatentExposureRisk,
                    severity: String::from("high"),
                    rationale_ko: String::from(
                        "공개 클라이언트 번들에서 서명된 SAS 토큰(sv/sig) 패턴이 감지되었습니다.",
                    ),
                    rationale_en: String::from(
                        "Signed SAS token (sv/sig) pattern detected in public client bundle.",
                    ),
                });
            }
        }

        for (kind, needle, sev) in [
            ("github_pat_token", "ghp_", "critical"),
            ("github_fine_grained_token", "github_pat_", "critical"),
            ("aws_access_key_id", "akia", "high"),
            ("private_key_pem_header", "-----begin private key-----", "critical"),
        ] {
            if let Some(pos) = low.find(needle) {
                let slice = &trimmed[pos..trimmed.len().min(pos + 32)];
                let token_ok = if kind == "private_key_pem_header" {
                    true
                } else {
                    slice.len() >= 16
                        && slice
                            .chars()
                            .take(16)
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                };
                if token_ok && seen_kinds.insert(String::from(kind)) {
                    findings.push(PublicJsSecretFinding {
                        source_url: source_url.to_string(),
                        host: norm_host.clone(),
                        secret_kind: String::from(kind),
                        masked_preview: mask_secret_preview(slice),
                        domain: EasmDetectionDomain::SecretOsintLeak,
                        tier: EasmFindingTier::LatentExposureRisk,
                        severity: String::from(sev),
                        rationale_ko: format!(
                            "공개 클라이언트 자산에서 시크릿 패턴({kind})이 감지되어 즉시 폐기·회전 확인이 필요합니다."
                        ),
                        rationale_en: format!(
                            "Potential credential pattern ({kind}) detected in public asset; verify and rotate immediately."
                        ),
                    });
                }
            }
        }
    }

    findings
}

/// Builds a validated, strictly read-only, allowlisted HTTPS request specification for a Tier 2
/// BYOK EASM connector. Fails closed if `read_only_enforced` is false, if the credential reference
/// looks like a literal secret rather than an env-var identifier, or if the query target is invalid.
pub fn build_byok_provider_request_spec(
    cfg: &ByokConnectorConfig,
    policy: &AuthorizationScopePolicy,
    query_host: &str,
) -> Result<ByokProviderRequestSpec, String> {
    if !cfg.read_only_enforced {
        return Err(String::from(
            "BYOK EASM connector must enforce read_only_enforced=true",
        ));
    }
    let env_var = cfg.credential_env_var.trim();
    if env_var.is_empty()
        || !env_var
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        || !env_var.starts_with("FDAI_BYOK_")
    {
        return Err(String::from(
            "credential_env_var must be an uppercase FDAI_BYOK_* environment variable reference, never a literal secret",
        ));
    }
    let host = normalize_host(query_host);
    if !is_valid_host_label(&host) {
        return Err(format!("invalid BYOK query host '{query_host}'"));
    }
    let scope_decision = validate_authorization_scope(&host, "", policy);
    if !scope_decision.is_allowed() {
        return Err(format!(
            "BYOK query denied by Authorization Scope Gate: {scope_decision:?}"
        ));
    }

    let base = cfg.provider.canonical_base_url();
    let endpoint_url = match cfg.provider {
        ByokEasmProvider::DefenderEasm => {
            format!("{base}/providers/Microsoft.Easm/workspaces?api-version=2023-04-01-preview&host={host}")
        }
        ByokEasmProvider::Censys => {
            format!("{base}/hosts/search?q=services.tls.certificates.leaf_data.names:{host}")
        }
        ByokEasmProvider::Shodan => format!("{base}/shodan/host/search?query=hostname:{host}"),
        ByokEasmProvider::CriminalIp => format!("{base}/asset/search?query=domain:{host}"),
    };

    let policy_rpm_cap = if policy.max_requests_per_domain_per_min > 0 {
        u16::try_from(policy.max_requests_per_domain_per_min.min(60)).unwrap_or(60)
    } else {
        60
    };
    Ok(ByokProviderRequestSpec {
        provider: cfg.provider,
        method: String::from("GET"),
        endpoint_url,
        credential_env_var: env_var.to_string(),
        timeout_secs: cfg.timeout_secs.clamp(5, 60),
        max_requests_per_minute: cfg.max_requests_per_minute.clamp(1, policy_rpm_cap),
    })
}

/// Normalizes P2 external IP reputation & Evidence of Compromise (EoC) feed JSON arrays
/// (`c2_beacon`, `webshell_indicator`, `blocklisted_ip`, `botnet_member`) into canonical
/// `ExternalSurfaceObservation` records for Domain 12 (`IpReputationEoc`).
#[must_use]
pub fn normalize_ip_reputation_and_eoc_json(
    provider: ByokEasmProvider,
    payload: &Value,
    observed_at_ms: i64,
) -> Vec<ExternalSurfaceObservation> {
    let items = if let Some(arr) = payload.as_array() {
        arr.as_slice()
    } else if let Some(arr) = payload.get("indicators").and_then(Value::as_array) {
        arr.as_slice()
    } else if let Some(arr) = payload.get("results").and_then(Value::as_array) {
        arr.as_slice()
    } else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (idx, item) in items.iter().take(5_000).enumerate() {
        let ip = item
            .get("ip")
            .or_else(|| item.get("ip_address"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let host = item
            .get("host")
            .or_else(|| item.get("domain"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if ip.is_empty() && host.is_empty() {
            continue;
        }
        let indicator = item
            .get("indicator")
            .or_else(|| item.get("category"))
            .or_else(|| item.get("threat_type"))
            .and_then(Value::as_str)
            .unwrap_or("reputation_blocklisted")
            .trim()
            .to_ascii_lowercase();
        let score = item
            .get("abuse_score")
            .or_else(|| item.get("risk_score"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let mut obs = ExternalSurfaceObservation::default();
        obs.observation_id = format!("p2-eoc:{}:{idx}:{ip}:{host}", provider.as_str());
        obs.source = provider.provider_source();
        obs.observed_at_ms = observed_at_ms;
        obs.ip = ip;
        obs.host = host;
        obs.protocol = String::from("reputation");
        obs.server_banner = format!("indicator={indicator} risk_score={score}");
        let mut tags = vec![
            String::from("easm-12"),
            String::from("reputation_eoc"),
            indicator,
        ];
        if score >= 75 {
            tags.push(String::from("high_confidence_eoc"));
        }
        obs.tags = tags;
        out.push(obs);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::external_attack_surface::AuthorizationScopePolicy;

    fn sample_policy() -> AuthorizationScopePolicy {
        AuthorizationScopePolicy {
            verified_domains: vec![String::from("contoso.example")],
            dns_txt_verified_domains: vec![String::from("contoso.example")],
            azure_arg_public_ips: vec![String::from("203.0.113.10")],
            azure_arg_fqdns: vec![String::from("vpn.contoso.example")],
            explicit_approved_cidrs_or_ips: vec![String::from("203.0.113.0/24")],
            max_requests_per_domain_per_min: 30,
        }
    }

    #[test]
    fn passive_dns_email_and_js_secret_collectors_detect_and_mask() {
        let policy = sample_policy();
        let dns = evaluate_passive_dns_and_email_hygiene(
            &policy,
            &[
                PassiveDnsEmailSnapshot {
                    domain: String::from("legacy.contoso.example"),
                    cname_target: Some(String::from("old-app.azurewebsites.net")),
                    cname_target_resolves: false,
                    spf_record: Some(String::from("v=spf1 +all")),
                    dmarc_record: Some(String::from("v=DMARC1; p=none")),
                    dkim_selectors_present: false,
                    observed_at_ms: 1_797_000_000_000,
                },
                PassiveDnsEmailSnapshot {
                    domain: String::from("out-of-scope.other.net"),
                    cname_target: Some(String::from("victim.azurewebsites.net")),
                    cname_target_resolves: false,
                    spf_record: None,
                    dmarc_record: None,
                    dkim_selectors_present: false,
                    observed_at_ms: 1_797_000_000_000,
                },
            ],
        );
        assert_eq!(dns.len(), 2, "only in-scope dangling CNAME + email auth gap emitted");
        assert!(dns.iter().any(|o| o.tags.iter().any(|t| t == "dangling_cname")));
        assert!(dns.iter().any(|o| o.tags.iter().any(|t| t == "email_auth_gap")));

        let mut js = String::from("const c = 'AccountName=demo;Account");
        js.push_str("Key=SYNTHETIC_FIXTURE_TOKEN_987654';\nconst s = 'https://demo.blob.core.windows.net/c?sv=2022-11-02&se=2027-01-01&sp=r&sig=SYNTHETIC_SIG_FIXTURE';");
        let secrets = scan_public_js_bundle_for_secrets(
            "https://app.contoso.example/app.js",
            "app.contoso.example",
            &js,
        );
        assert_eq!(secrets.len(), 2);
        for hit in &secrets {
            assert!(!hit.masked_preview.contains("SYNTHETIC_FIXTURE_TOKEN"));
            assert!(!hit.masked_preview.contains("SYNTHETIC_SIG_FIXTURE"));
            assert_eq!(hit.tier, EasmFindingTier::LatentExposureRisk);
        }
    }

    #[test]
    fn byok_connector_rejects_literal_secret_and_normalizes_eoc() {
        let policy = sample_policy();
        let bad_cfg = ByokConnectorConfig {
            provider: ByokEasmProvider::Shodan,
            credential_env_var: String::from("literal_api_key_not_env_var"),
            read_only_enforced: true,
            max_requests_per_minute: 10,
            timeout_secs: 15,
        };
        assert!(build_byok_provider_request_spec(&bad_cfg, &policy, "vpn.contoso.example").is_err());

        let good_cfg = ByokConnectorConfig {
            provider: ByokEasmProvider::Shodan,
            credential_env_var: String::from("FDAI_BYOK_SHODAN_API_KEY"),
            read_only_enforced: true,
            max_requests_per_minute: 10,
            timeout_secs: 15,
        };
        let req = build_byok_provider_request_spec(&good_cfg, &policy, "vpn.contoso.example")
            .expect("valid BYOK spec");
        assert_eq!(req.method, "GET");
        assert!(req.endpoint_url.starts_with("https://api.shodan.io/"));

        let eoc_json = serde_json::json!({
            "indicators": [
                {"ip": "203.0.113.44", "domain": "vpn.contoso.example", "category": "c2_beacon", "risk_score": 92}
            ]
        });
        let eoc = normalize_ip_reputation_and_eoc_json(
            ByokEasmProvider::CriminalIp,
            &eoc_json,
            1_797_000_000_000,
        );
        assert_eq!(eoc.len(), 1);
        assert!(eoc[0].tags.iter().any(|t| t == "high_confidence_eoc"));
    }
}
