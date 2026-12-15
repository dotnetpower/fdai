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

#[derive(Clone, Debug, Default)]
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
    std::env::var(env_var)
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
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
    let env_secret = if hydrated_secret_value.is_none() {
        std::env::var(&spec.credential_env_var)
            .ok()
            .filter(|v| !v.trim().is_empty())
    } else {
        None
    };
    let effective_secret = hydrated_secret_value.or(env_secret.as_deref());
    match fetch_easm_feed_json_bounded(
        target_url,
        auth_header_name,
        effective_secret,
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
    let raw = std::env::var("FDAI_EASM_MONITORED_DOMAINS").unwrap_or_default();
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

/// Spawns the bounded background EASM Tier 1 passive CT-log polling scheduler when
/// `FDAI_EASM_MONITORED_DOMAINS` is explicitly configured by the operator.
/// When unconfigured, stays cleanly idle with zero outbound network traffic.
pub fn spawn_easm_live_poller_worker() {
    let domains = configured_monitored_domains_from_env();
    if domains.is_empty() {
        return;
    }
    let interval_secs = std::env::var("FDAI_EASM_POLL_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(EASM_CACHE_TTL_SECS)
        .max(900);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        loop {
            ticker.tick().await;
            for dom in &domains {
                let url = format!("https://crt.sh/?q=%25.{dom}&output=json");
                let _ = poll_ct_log_endpoint_async(&url, false).await;
            }
        }
    });
}
