// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Live Tier 1/2 and P1/P2 External Attack Surface Management (EASM) network polling transport
//! and `settings/integrations` BYOK connector secret hydration boundary.
//!
//! Security & operational invariants:
//! - Strict HTTPS host allowlist for Tier 1 passive OSINT (`crt.sh`, RDAP registries) and
//!   Tier 2 BYOK connectors (`management.azure.com`, `search.censys.io`, `api.shodan.io`,
//!   `api.criminalip.io`, `api.abuseipdb.com`).
//! - Redirects are blocked (SSRF guard), per-request timeout is bounded (8s), and response
//!   payloads are hard-capped at 2 MiB via `http_body_util::Limited`.
//! - Secret tokens are hydrated strictly from `FDAI_BYOK_*` environment/Key Vault references
//!   and are NEVER serialized into JSON responses, logs, or audit receipts (`secrets_exposed: false`).
//! - Offline/unconfigured environments degrade honestly with zero fabricated observations.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::external_attack_surface::{
    AuthorizationScopePolicy, EasmProviderSource, ExternalSurfaceObservation,
};
use fdai_domain_core::subscription_security_shield::external_attack_surface::{
    build_byok_provider_request_spec, normalize_byok_easm_json, normalize_ip_reputation_and_eoc_json,
    ByokConnectorConfig, ByokEasmProvider,
};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use crate::db::DbHandle;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const EASM_FEED_TIMEOUT_SECS: u64 = 8;
const MAX_EASM_FEED_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const EASM_CACHE_TTL_SECS: u64 = 1_800;
const MAX_CACHED_EASM_OBSERVATIONS: usize = 2_000;

const ALLOWED_EASM_FEED_HOSTS: [&str; 9] = [
    "crt.sh",
    "rdap.arin.net",
    "rdap.apnic.net",
    "rdap.ripe.net",
    "management.azure.com",
    "search.censys.io",
    "api.shodan.io",
    "api.criminalip.io",
    "api.abuseipdb.com",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EasmConnectorEnvSpec {
    pub provider_id: &'static str,
    pub display_name: &'static str,
    pub tier: &'static str,
    pub env_var_name: &'static str,
    pub auth_header_name: &'static str,
    pub auth_scheme_prefix: &'static str,
    pub read_only_enforced: bool,
}

pub const EASM_BYOK_CONNECTOR_SPECS: [EasmConnectorEnvSpec; 5] = [
    EasmConnectorEnvSpec {
        provider_id: "microsoft_defender_easm",
        display_name: "Microsoft Defender EASM",
        tier: "tier2_byok",
        env_var_name: "FDAI_BYOK_DEFENDER_EASM_KEY",
        auth_header_name: "authorization",
        auth_scheme_prefix: "Bearer ",
        read_only_enforced: true,
    },
    EasmConnectorEnvSpec {
        provider_id: "censys_asm",
        display_name: "Censys ASM",
        tier: "tier2_byok",
        env_var_name: "FDAI_BYOK_CENSYS_TOKEN",
        auth_header_name: "authorization",
        auth_scheme_prefix: "Bearer ",
        read_only_enforced: true,
    },
    EasmConnectorEnvSpec {
        provider_id: "shodan",
        display_name: "Shodan Enterprise",
        tier: "tier2_byok",
        env_var_name: "FDAI_BYOK_SHODAN_API_KEY",
        auth_header_name: "x-api-key",
        auth_scheme_prefix: "",
        read_only_enforced: true,
    },
    EasmConnectorEnvSpec {
        provider_id: "criminal_ip",
        display_name: "Criminal IP ASM",
        tier: "tier2_byok",
        env_var_name: "FDAI_BYOK_CRIMINAL_IP_KEY",
        auth_header_name: "x-api-key",
        auth_scheme_prefix: "",
        read_only_enforced: true,
    },
    EasmConnectorEnvSpec {
        provider_id: "abuseipdb_eoc",
        display_name: "IP Reputation / EoC Feed",
        tier: "p2_reputation_eoc",
        env_var_name: "FDAI_BYOK_ABUSEIPDB_KEY",
        auth_header_name: "key",
        auth_scheme_prefix: "",
        read_only_enforced: true,
    },
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EasmLivePollReceipt {
    pub provider_id: String,
    pub endpoint_host: String,
    pub observed_at_ms: i64,
    pub observation_count: usize,
    pub status: String,
    pub error: Option<String>,
    pub secrets_exposed: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct EasmLivePollCache {
    updated_at_secs: u64,
    observations: Vec<ExternalSurfaceObservation>,
    receipts: Vec<EasmLivePollReceipt>,
}

static EASM_LIVE_POLL_CACHE: OnceLock<RwLock<EasmLivePollCache>> = OnceLock::new();

fn live_poll_cache() -> &'static RwLock<EasmLivePollCache> {
    EASM_LIVE_POLL_CACHE.get_or_init(|| RwLock::new(EasmLivePollCache::default()))
}

fn unix_secs_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn unix_ms_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn is_env_secret_present(env_var: &str) -> bool {
    fdai_contracts::runtime_settings::var(env_var)
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

fn configured_poll_interval_secs() -> u64 {
    fdai_contracts::runtime_settings::var("FDAI_EASM_POLL_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(EASM_CACHE_TTL_SECS)
        .max(900)
}

fn byok_connector_spec_for_provider(
    provider: ByokEasmProvider,
) -> Option<&'static EasmConnectorEnvSpec> {
    let target_id = match provider {
        ByokEasmProvider::DefenderEasm => "microsoft_defender_easm",
        ByokEasmProvider::Censys => "censys_asm",
        ByokEasmProvider::Shodan => "shodan",
        ByokEasmProvider::CriminalIp => "criminal_ip",
    };
    EASM_BYOK_CONNECTOR_SPECS
        .iter()
        .find(|spec| spec.provider_id == target_id)
}

/// Formats a hydrated BYOK credential for an HTTP header without duplicating an existing scheme prefix.
#[must_use]
pub fn format_byok_auth_header_value(raw_secret: &str, scheme_prefix: &str) -> String {
    let trimmed = raw_secret.trim();
    if trimmed.is_empty() || scheme_prefix.is_empty() {
        return trimmed.to_string();
    }
    let prefix_lower = scheme_prefix.to_ascii_lowercase();
    if trimmed.to_ascii_lowercase().starts_with(&prefix_lower) {
        trimmed.to_string()
    } else {
        format!("{scheme_prefix}{trimmed}")
    }
}

/// Returns true only for globally routable IPv4 addresses eligible for P2 IP reputation / EoC queries.
/// Excludes RFC 1918, RFC 6598 CGNAT, RFC 2544 benchmarking, RFC 6890 IETF protocol assignments
/// (`192.0.0.0/24`), Azure WireServer (`168.63.129.16`), `0.0.0.0/8`, and reserved `240.0.0.0/4`.
/// Matches `scope_gate::is_non_public_ip` by keeping RFC 5737 TEST-NET fixture addresses compatible
/// with generic-scope EASM integration tests.
#[must_use]
pub fn is_public_ipv4_for_eoc(ip_str: &str) -> bool {
    let Ok(IpAddr::V4(v4)) = ip_str.trim().parse::<IpAddr>() else {
        return false;
    };
    let o = v4.octets();
    let is_cgnat = o[0] == 100 && (64..=127).contains(&o[1]);
    let is_this_network = o[0] == 0;
    let is_ietf_protocol = o[0] == 192 && o[1] == 0 && o[2] == 0;
    let is_azure_wireserver = o == [168, 63, 129, 16];
    let is_benchmark = o[0] == 198 && (18..=19).contains(&o[1]);
    let is_reserved = o[0] >= 240;
    !(v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_multicast()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || is_cgnat
        || is_this_network
        || is_ietf_protocol
        || is_azure_wireserver
        || is_benchmark
        || is_reserved)
}

/// Builds a secret-free summary of configured Tier 1/2/P2 EASM connectors for
/// `settings/integrations` without ever emitting token values or secret prefixes.
#[must_use]
pub fn build_easm_integrations_summary() -> Value {
    let mut configured_count = 0usize;
    let providers: Vec<Value> = EASM_BYOK_CONNECTOR_SPECS
        .iter()
        .map(|spec| {
            let configured = is_env_secret_present(spec.env_var_name);
            if configured {
                configured_count += 1;
            }
            json!({
                "provider_id": spec.provider_id,
                "display_name": spec.display_name,
                "tier": spec.tier,
                "secret_env_ref": spec.env_var_name,
                "configured": configured,
                "read_only_enforced": spec.read_only_enforced,
                "secrets_exposed": false
            })
        })
        .collect();

    let (cached_count, receipts) = live_poll_cache()
        .read()
        .map(|guard| {
            let fresh = unix_secs_now().saturating_sub(guard.updated_at_secs) <= EASM_CACHE_TTL_SECS;
            if fresh {
                (guard.observations.len(), guard.receipts.clone())
            } else {
                (0, guard.receipts.clone())
            }
        })
        .unwrap_or((0, Vec::new()));

    let monitored_domains = configured_monitored_domains_from_env();
    json!({
        "schema_version": "fdai.settings.easm_connectors.v1",
        "secrets_exposed": false,
        "read_only_enforced": true,
        "tier1_passive_osint": {
            "ct_log_enabled": true,
            "rdap_dns_enabled": true,
            "monitored_domains_env_ref": "FDAI_EASM_MONITORED_DOMAINS",
            "monitored_domains_count": monitored_domains.len(),
            "scheduler_active": !monitored_domains.is_empty(),
            "poll_interval_secs": configured_poll_interval_secs(),
            "allowed_hosts": ALLOWED_EASM_FEED_HOSTS
        },
        "configured_byok_count": configured_count,
        "total_byok_providers": EASM_BYOK_CONNECTOR_SPECS.len(),
        "cached_live_observations": cached_count,
        "recent_poll_receipts": receipts,
        "providers": providers
    })
}

/// Validates an EASM feed URL against the strict HTTPS host allowlist and SSRF/IP guards.
/// `allow_loopback_test` permits `http://127.0.0.1:<port>/...` exclusively for deterministic
/// local integration tests.
pub fn validate_easm_feed_url(raw_url: &str, allow_loopback_test: bool) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty()
        || trimmed.len() > 2_048
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(String::from("easm_feed_url_malformed"));
    }
    let lower = trimmed.to_ascii_lowercase();
    if allow_loopback_test && lower.starts_with("http://127.0.0.1:") {
        let rest = &trimmed["http://127.0.0.1:".len()..];
        let port_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let port_str = &rest[..port_end];
        if let Ok(port) = port_str.parse::<u16>() {
            if port >= 1024 && !rest[..port_end].contains('@') && !rest.contains('@') {
                return Ok(trimmed.to_string());
            }
        }
        return Err(String::from("easm_loopback_url_invalid"));
    }
    if !lower.starts_with("https://") {
        return Err(String::from("easm_feed_requires_https"));
    }
    let without_scheme = &trimmed["https://".len()..];
    let authority = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.contains('@') || authority.is_empty() {
        return Err(String::from("easm_feed_authority_rejected"));
    }
    let mut host_port = authority.split(':');
    let raw_host = host_port.next().unwrap_or_default();
    if let Some(port_part) = host_port.next() {
        if port_part != "443" || host_port.next().is_some() {
            return Err(String::from("easm_feed_non_standard_port_rejected"));
        }
    }
    let host = raw_host
        .trim_matches(|c| c == '[' || c == ']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.parse::<IpAddr>().is_ok() {
        return Err(String::from("easm_feed_raw_ip_rejected"));
    }
    if !ALLOWED_EASM_FEED_HOSTS.contains(&host.as_str()) {
        return Err(format!("easm_feed_host_not_allowlisted:{host}"));
    }
    Ok(trimmed.to_string())
}

fn extract_host_for_receipt(url: &str) -> String {
    let without_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    without_scheme
        .split('/')
        .next()
        .unwrap_or("unknown")
        .to_string()
}

/// Fetches a bounded JSON body from an allowlisted EASM endpoint with redirect blocking and
/// strict timeout/size limits.
pub async fn fetch_easm_feed_json_bounded(
    raw_url: &str,
    auth_header_name: Option<&str>,
    auth_header_value: Option<&str>,
    allow_loopback_test: bool,
) -> Result<Value, String> {
    let clean_url = validate_easm_feed_url(raw_url, allow_loopback_test)?;
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let mut builder = Request::builder()
        .method(Method::GET)
        .uri(&clean_url)
        .header("accept", "application/json")
        .header("user-agent", "fdai-console-easm-poller/1.0");
    if let (Some(name), Some(val)) = (auth_header_name, auth_header_value) {
        if !name.trim().is_empty() && !val.trim().is_empty() {
            builder = builder.header(name.trim(), val.trim());
        }
    }
    let req = builder
        .body(Full::new(Bytes::new()))
        .map_err(|e| format!("easm_req_build_error:{e}"))?;
    let resp = tokio::time::timeout(
        Duration::from_secs(EASM_FEED_TIMEOUT_SECS),
        client.request(req),
    )
    .await
    .map_err(|_| String::from("easm_feed_request_timeout"))?
    .map_err(|e| format!("easm_feed_transport_error:{e}"))?;
    if resp.status().is_redirection() {
        return Err(String::from("easm_redirect_blocked_ssrf_guard"));
    }
    if !resp.status().is_success() {
        return Err(format!("easm_feed_http_status_{}", resp.status().as_u16()));
    }
    let limited = Limited::new(resp.into_body(), MAX_EASM_FEED_RESPONSE_BYTES);
    let collected = tokio::time::timeout(
        Duration::from_secs(EASM_FEED_TIMEOUT_SECS),
        limited.collect(),
    )
    .await
    .map_err(|_| String::from("easm_feed_body_timeout"))?
    .map_err(|e| format!("easm_feed_body_error:{e}"))?;
    serde_json::from_slice::<Value>(&collected.to_bytes())
        .map_err(|e| format!("easm_feed_invalid_json:{e}"))
}

/// Parses passive Certificate Transparency (`crt.sh` JSON array) entries into canonical
/// `ExternalSurfaceObservation` records, deduplicating SAN/CN hostnames safely.
#[must_use]
pub fn normalize_ct_log_json_entries(
    payload: &Value,
    observed_at_ms: i64,
) -> Vec<ExternalSurfaceObservation> {
    let Some(items) = payload.as_array() else {
        return Vec::new();
    };
    let mut seen_hosts: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for (idx, item) in items.iter().take(500).enumerate() {
        let raw_names = item
            .get("name_value")
            .or_else(|| item.get("common_name"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let issuer = item
            .get("issuer_name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let not_after = item
            .get("not_after")
            .and_then(Value::as_str)
            .unwrap_or_default();
        for line in raw_names.lines() {
            let host = line
                .trim()
                .trim_start_matches("*.")
                .trim_end_matches('.')
                .to_ascii_lowercase();
            if host.is_empty()
                || !host.contains('.')
                || host.contains(' ')
                || !seen_hosts.insert(host.clone())
            {
                continue;
            }
            let mut tags = vec![String::from("ct_log_passive"), String::from("tls_certificate")];
            if !not_after.is_empty() {
                tags.push(format!("cert_not_after:{not_after}"));
            }
            out.push(ExternalSurfaceObservation {
                observation_id: format!("ct-live-{idx}-{}", out.len()),
                source: EasmProviderSource::Tier1PassiveOsint,
                host: host.clone(),
                ip: String::new(),
                port: 443,
                protocol: String::from("https"),
                url: format!("https://{host}"),
                http_status: None,
                page_title: String::from("Passive CT-Log Certificate Discovery"),
                server_banner: issuer.chars().take(128).collect(),
                tags,
                observed_at_ms,
                ..Default::default()
            });
        }
    }
    out
}

/// Polls a Tier 1 passive Certificate Transparency endpoint and records observations in the
/// in-memory EASM live cache.
pub async fn poll_ct_log_endpoint_async(
    endpoint_url: &str,
    allow_loopback_test: bool,
) -> (EasmLivePollReceipt, Vec<ExternalSurfaceObservation>) {
    let observed_at_ms = unix_ms_now();
    let endpoint_host = extract_host_for_receipt(endpoint_url);
    match fetch_easm_feed_json_bounded(endpoint_url, None, None, allow_loopback_test).await {
        Ok(payload) => {
            let obs = normalize_ct_log_json_entries(&payload, observed_at_ms);
            let receipt = EasmLivePollReceipt {
                provider_id: String::from("ct_log_passive"),
                endpoint_host,
                observed_at_ms,
                observation_count: obs.len(),
                status: String::from("ok"),
                error: None,
                secrets_exposed: false,
            };
            record_live_easm_poll_observations(&obs, receipt.clone());
            (receipt, obs)
        }
        Err(err) => {
            let receipt = EasmLivePollReceipt {
                provider_id: String::from("ct_log_passive"),
                endpoint_host,
                observed_at_ms,
                observation_count: 0,
                status: String::from("error"),
                error: Some(err),
                secrets_exposed: false,
            };
            record_live_easm_poll_observations(&[], receipt.clone());
            (receipt, Vec::new())
        }
    }
}

/// Polls a Tier 2 BYOK EASM endpoint using a validated `ByokConnectorConfig` and
/// `AuthorizationScopePolicy`, enforcing read-only HTTP GET and env-var-only secret hydration.
pub async fn poll_byok_easm_endpoint_async(
    config: &ByokConnectorConfig,
    policy: &AuthorizationScopePolicy,
    query_host: &str,
    endpoint_override_url: Option<&str>,
    auth_header_name: Option<&str>,
    hydrated_secret_value: Option<&str>,
    allow_loopback_test: bool,
) -> (EasmLivePollReceipt, Vec<ExternalSurfaceObservation>) {
    let observed_at_ms = unix_ms_now();
    let spec = match build_byok_provider_request_spec(config, policy, query_host) {
        Ok(spec) => spec,
        Err(err) => {
            let receipt = EasmLivePollReceipt {
                provider_id: config.provider.as_str().to_string(),
                endpoint_host: String::from("rejected-by-policy"),
                observed_at_ms,
                observation_count: 0,
                status: String::from("rejected"),
                error: Some(err),
                secrets_exposed: false,
            };
            return (receipt, Vec::new());
        }
    };
    let target_url = endpoint_override_url.unwrap_or(spec.endpoint_url.as_str());
    let endpoint_host = extract_host_for_receipt(target_url);
    let spec_meta = byok_connector_spec_for_provider(config.provider);
    let effective_header_name = auth_header_name.or_else(|| spec_meta.map(|s| s.auth_header_name));
    let scheme_prefix = spec_meta.map_or("", |s| s.auth_scheme_prefix);
    let env_secret = if hydrated_secret_value.is_none() {
        fdai_contracts::runtime_settings::var(&spec.credential_env_var)
            .ok()
            .filter(|v| !v.trim().is_empty())
    } else {
        None
    };
    let formatted_secret = hydrated_secret_value
        .or(env_secret.as_deref())
        .map(|raw| format_byok_auth_header_value(raw, scheme_prefix));
    match fetch_easm_feed_json_bounded(
        target_url,
        effective_header_name,
        formatted_secret.as_deref(),
        allow_loopback_test,
    )
    .await
    {
        Ok(payload) => {
            let obs = normalize_byok_easm_json(
                config.provider.provider_source(),
                &payload,
                observed_at_ms,
            );
            let receipt = EasmLivePollReceipt {
                provider_id: config.provider.as_str().to_string(),
                endpoint_host,
                observed_at_ms,
                observation_count: obs.len(),
                status: String::from("ok"),
                error: None,
                secrets_exposed: false,
            };
            record_live_easm_poll_observations(&obs, receipt.clone());
            (receipt, obs)
        }
        Err(err) => {
            let receipt = EasmLivePollReceipt {
                provider_id: config.provider.as_str().to_string(),
                endpoint_host,
                observed_at_ms,
                observation_count: 0,
                status: String::from("error"),
                error: Some(err),
                secrets_exposed: false,
            };
            record_live_easm_poll_observations(&[], receipt.clone());
            (receipt, Vec::new())
        }
    }
}

/// Polls a P2 IP Reputation / Evidence of Compromise (EoC) feed endpoint and normalizes
/// Domain 12 (`IpReputationEoc`) observations into the live cache.
pub async fn poll_ip_reputation_eoc_endpoint_async(
    provider: ByokEasmProvider,
    endpoint_url: &str,
    auth_header_name: Option<&str>,
    hydrated_secret_value: Option<&str>,
    allow_loopback_test: bool,
) -> (EasmLivePollReceipt, Vec<ExternalSurfaceObservation>) {
    let observed_at_ms = unix_ms_now();
    let endpoint_host = extract_host_for_receipt(endpoint_url);
    match fetch_easm_feed_json_bounded(
        endpoint_url,
        auth_header_name,
        hydrated_secret_value,
        allow_loopback_test,
    )
    .await
    {
        Ok(payload) => {
            let obs = normalize_ip_reputation_and_eoc_json(provider, &payload, observed_at_ms);
            let receipt = EasmLivePollReceipt {
                provider_id: format!("{}_eoc", provider.as_str()),
                endpoint_host,
                observed_at_ms,
                observation_count: obs.len(),
                status: String::from("ok"),
                error: None,
                secrets_exposed: false,
            };
            record_live_easm_poll_observations(&obs, receipt.clone());
            (receipt, obs)
        }
        Err(err) => {
            let receipt = EasmLivePollReceipt {
                provider_id: format!("{}_eoc", provider.as_str()),
                endpoint_host,
                observed_at_ms,
                observation_count: 0,
                status: String::from("error"),
                error: Some(err),
                secrets_exposed: false,
            };
            record_live_easm_poll_observations(&[], receipt.clone());
            (receipt, Vec::new())
        }
    }
}

pub fn record_live_easm_poll_observations(
    new_obs: &[ExternalSurfaceObservation],
    receipt: EasmLivePollReceipt,
) {
    if let Ok(mut guard) = live_poll_cache().write() {
        let now_s = unix_secs_now();
        if now_s.saturating_sub(guard.updated_at_secs) > EASM_CACHE_TTL_SECS {
            guard.observations.clear();
        }
        guard.updated_at_secs = now_s;
        let mut seen: BTreeSet<String> = guard
            .observations
            .iter()
            .map(|o| o.observation_id.clone())
            .collect();
        for o in new_obs {
            if guard.observations.len() >= MAX_CACHED_EASM_OBSERVATIONS {
                break;
            }
            if seen.insert(o.observation_id.clone()) {
                guard.observations.push(o.clone());
            }
        }
        guard.receipts.push(receipt);
        if guard.receipts.len() > 24 {
            let drop_n = guard.receipts.len() - 24;
            guard.receipts.drain(0..drop_n);
        }
    }
}

/// Returns fresh cached Outside-In EASM observations from recent live polls, or an empty
/// vector when unpolled or expired (never fabricates records).
#[must_use]
pub fn cached_live_easm_observations() -> Vec<ExternalSurfaceObservation> {
    live_poll_cache()
        .read()
        .map(|guard| {
            if unix_secs_now().saturating_sub(guard.updated_at_secs) <= EASM_CACHE_TTL_SECS {
                guard.observations.clone()
            } else {
                Vec::new()
            }
        })
        .unwrap_or_default()
}

/// Parses verified domains configured via `FDAI_EASM_MONITORED_DOMAINS` (comma-separated).
/// Rejects malformed, IP-literal, or wildcard-prefixed strings fail-closed.
#[must_use]
pub fn configured_monitored_domains_from_env() -> Vec<String> {
    let raw = fdai_contracts::runtime_settings::var("FDAI_EASM_MONITORED_DOMAINS").unwrap_or_default();
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for part in raw.split(',') {
        let dom = part.trim().trim_end_matches('.').to_ascii_lowercase();
        if dom.len() < 4
            || !dom.contains('.')
            || dom.parse::<IpAddr>().is_ok()
            || !dom
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
        {
            continue;
        }
        if seen.insert(dom.clone()) {
            out.push(dom);
            if out.len() >= 16 {
                break;
            }
        }
    }
    out
}

/// Optional loopback-only endpoint overrides used by deterministic integration tests to verify
/// the full Tier 1 CT-log -> Tier 2 BYOK -> P2 EoC scheduled polling cycle without live network calls.
#[derive(Clone, Debug, Default)]
pub struct EasmScheduledPollOverrides {
    pub ct_log_url: Option<String>,
    pub byok_endpoints: Vec<(ByokEasmProvider, String, String)>,
    pub eoc_endpoint: Option<(String, String)>,
    pub extra_eoc_ips: Vec<String>,
}

/// Runs one bounded Tier 1 CT-log -> Tier 2 BYOK -> P2 EoC polling cycle across verified domains.
/// All BYOK providers remain strictly read-only (`read_only_enforced = true`) and honor the
/// fail-closed `AuthorizationScopePolicy` and `FDAI_BYOK_*` env-only credential contract.
pub async fn run_easm_scheduled_poll_cycle(
    domains: &[String],
    overrides: Option<&EasmScheduledPollOverrides>,
    allow_loopback_test: bool,
) -> Vec<EasmLivePollReceipt> {
    if domains.is_empty() {
        return Vec::new();
    }
    let mut receipts = Vec::new();
    let mut discovered_public_ips = BTreeSet::new();
    let policy = AuthorizationScopePolicy {
        verified_domains: domains.iter().take(16).cloned().collect(),
        max_requests_per_domain_per_min: 30,
        ..AuthorizationScopePolicy::default()
    };
    let timeout_secs_u16 = u16::try_from(EASM_FEED_TIMEOUT_SECS).unwrap_or(8);

    // 1. Tier 1 passive CT-log polling
    for dom in domains.iter().take(16) {
        let ct_url = overrides
            .and_then(|o| o.ct_log_url.clone())
            .unwrap_or_else(|| format!("https://crt.sh/?q=%25.{dom}&output=json"));
        let (receipt, obs) = poll_ct_log_endpoint_async(&ct_url, allow_loopback_test).await;
        for o in obs {
            if is_public_ipv4_for_eoc(&o.ip) {
                discovered_public_ips.insert(o.ip);
            }
        }
        receipts.push(receipt);
    }

    // 2. Tier 2 BYOK read-only connectors (explicit test overrides or configured FDAI_BYOK_* env keys)
    if let Some(ov) = overrides.filter(|o| !o.byok_endpoints.is_empty()) {
        let target_domain = domains[0].as_str();
        for (provider, override_url, raw_secret) in &ov.byok_endpoints {
            if let Some(spec) = byok_connector_spec_for_provider(*provider) {
                let cfg = ByokConnectorConfig {
                    provider: *provider,
                    credential_env_var: String::from(spec.env_var_name),
                    read_only_enforced: true,
                    max_requests_per_minute: 30,
                    timeout_secs: timeout_secs_u16,
                };
                let (receipt, obs) = poll_byok_easm_endpoint_async(
                    &cfg,
                    &policy,
                    target_domain,
                    Some(override_url.as_str()),
                    None,
                    Some(raw_secret.as_str()),
                    allow_loopback_test,
                )
                .await;
                for o in obs {
                    if is_public_ipv4_for_eoc(&o.ip) {
                        discovered_public_ips.insert(o.ip);
                    }
                }
                receipts.push(receipt);
            }
        }
    } else {
        let configured_providers: [(ByokEasmProvider, &str); 4] = [
            (ByokEasmProvider::DefenderEasm, "FDAI_BYOK_DEFENDER_EASM_KEY"),
            (ByokEasmProvider::Censys, "FDAI_BYOK_CENSYS_TOKEN"),
            (ByokEasmProvider::Shodan, "FDAI_BYOK_SHODAN_API_KEY"),
            (ByokEasmProvider::CriminalIp, "FDAI_BYOK_CRIMINAL_IP_KEY"),
        ];
        for (provider, env_var) in configured_providers {
            if !is_env_secret_present(env_var) {
                continue;
            }
            let cfg = ByokConnectorConfig {
                provider,
                credential_env_var: String::from(env_var),
                read_only_enforced: true,
                max_requests_per_minute: 30,
                timeout_secs: timeout_secs_u16,
            };
            for dom in domains.iter().take(4) {
                let (receipt, obs) = poll_byok_easm_endpoint_async(
                    &cfg,
                    &policy,
                    dom,
                    None,
                    None,
                    None,
                    allow_loopback_test,
                )
                .await;
                for o in obs {
                    if is_public_ipv4_for_eoc(&o.ip) {
                        discovered_public_ips.insert(o.ip);
                    }
                }
                receipts.push(receipt);
            }
        }
    }

    // 3. P2 IP reputation / Evidence of Compromise (EoC) feed polling (bounded to 8 public IPv4s/cycle)
    if let Some(ov) = overrides {
        for ip in &ov.extra_eoc_ips {
            if is_public_ipv4_for_eoc(ip) {
                discovered_public_ips.insert(ip.clone());
            }
        }
    }
    for cached in cached_live_easm_observations() {
        if is_public_ipv4_for_eoc(&cached.ip) {
            discovered_public_ips.insert(cached.ip);
        }
    }
    if let Some((eoc_url, eoc_secret)) = overrides.and_then(|o| o.eoc_endpoint.as_ref()) {
        if !discovered_public_ips.is_empty() {
            let (receipt, _obs) = poll_ip_reputation_eoc_endpoint_async(
                ByokEasmProvider::CriminalIp,
                eoc_url,
                Some("key"),
                Some(eoc_secret.as_str()),
                allow_loopback_test,
            )
            .await;
            receipts.push(receipt);
        }
    } else if let Ok(abuse_key) = fdai_contracts::runtime_settings::var("FDAI_BYOK_ABUSEIPDB_KEY") {
        let trimmed_key = abuse_key.trim();
        if !trimmed_key.is_empty() {
            for ip in discovered_public_ips.into_iter().take(8) {
                let url = format!(
                    "https://api.abuseipdb.com/api/v2/check?ipAddress={ip}&maxAgeInDays=30"
                );
                let (receipt, _obs) = poll_ip_reputation_eoc_endpoint_async(
                    ByokEasmProvider::CriminalIp,
                    &url,
                    Some("key"),
                    Some(trimmed_key),
                    allow_loopback_test,
                )
                .await;
                receipts.push(receipt);
            }
        }
    }

    receipts
}

const SHARED_KEY: &str = "runtime:external-exposure:latest:v1";
/// How soon every Console shows a new result.
const LOOK_EVERY: Duration = Duration::from_secs(20);

async fn share_results(db: &DbHandle) {
    let held = live_poll_cache().read().ok().and_then(|held| serde_json::to_string(&*held).ok());
    let Some(held) = held.filter(|_| db.settings_mutations_allowed()) else { return };
    let idem = format!("external-exposure-{}", unix_secs_now());
    if let Err(reason) = db.execute_audited_kv_mutation(SHARED_KEY, &held, "fdai-external-exposure", "external_exposure_poll", &idem).await {
        eprintln!("external exposure: the result was not shared: {reason}");
    }
}

async fn take_shared_results(db: &DbHandle) {
    let Ok(found) = db.query_single_readonly(&format!("SELECT value::text FROM state_kv WHERE key = '{SHARED_KEY}'")).await else { return };
    let shared = found.rows.first().and_then(|row| serde_json::from_str::<EasmLivePollCache>(&crate::db::cell_str(row, 0)).ok());
    if let (Some(shared), Ok(mut held)) = (shared, live_poll_cache().write()) {
        if shared.updated_at_secs > held.updated_at_secs {
            *held = shared;
        }
    }
}

/// Spawns the bounded background EASM Tier 1 CT-log + Tier 2 BYOK + P2 EoC polling scheduler
/// when `FDAI_EASM_MONITORED_DOMAINS` is explicitly configured by the operator.
/// When unconfigured, stays cleanly idle with zero outbound network traffic.
///
/// Several Consoles can run. One of them asks the services, and the others take its results from the database.
pub fn spawn_easm_live_poller_worker(db: DbHandle) {
    let domains = configured_monitored_domains_from_env();
    if domains.is_empty() {
        return;
    }
    let interval_secs = configured_poll_interval_secs();
    tokio::spawn(async move {
        let mut asked_at: Option<tokio::time::Instant> = None;
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if !crate::shared_work::is_mine() {
                take_shared_results(&db).await;
            } else if asked_at.is_none_or(|at| at.elapsed() >= Duration::from_secs(interval_secs)) {
                asked_at = Some(tokio::time::Instant::now());
                let _ = run_easm_scheduled_poll_cycle(&domains, None, false).await;
                share_results(&db).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_ipv4_for_eoc_excludes_rfc6890_wireserver_benchmark_and_reserved_ranges() {
        assert!(is_public_ipv4_for_eoc("8.8.8.8"));
        assert!(is_public_ipv4_for_eoc("1.1.1.1"));
        assert!(is_public_ipv4_for_eoc("203.0.113.55"));
        assert!(!is_public_ipv4_for_eoc("168.63.129.16"));
        assert!(!is_public_ipv4_for_eoc("192.0.0.1"));
        assert!(!is_public_ipv4_for_eoc("198.18.0.1"));
        assert!(!is_public_ipv4_for_eoc("240.0.0.1"));
        assert!(!is_public_ipv4_for_eoc("0.1.2.3"));
        assert!(!is_public_ipv4_for_eoc("100.64.1.1"));
    }
}
