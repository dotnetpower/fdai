// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Production RemoteAuth, TrustedHost/Redirect, Correlation-ID, Metrics Guard, and PostgreSQL Hub Ledger.

use crate::auth::{AuthError, OperatorAuthenticator, OperatorPrincipalKind, VerifiedHubPrincipal};
use axum::http::header::{self, HeaderName};
use axum::http::{HeaderMap, Method, StatusCode};
use crate::hub_pg_auth::hub_pg_sign_in;
use fdai_adapter_postgres::{pg_quote_literal, PgConnectionConfig, PgQueryResult, PgWireClient};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq as _;

static CORRELATION_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Default)]
pub struct HubRemotePolicy {
    pub service_id: String,
    pub remote_origin: Option<String>,
    pub tenant_id: Option<String>,
    pub audience: Option<String>,
    pub spa_client_id: Option<String>,
    pub operator_scope: Option<String>,
    pub operator_ids: BTreeSet<String>,
    /// Release Hub only: people who may read but not change anything. `operator_ids` wins when a
    /// person is in both lists. The Lifecycle Hub has its own route roles and ignores this list.
    pub viewer_ids: BTreeSet<String>,
    /// Release Hub only: object ids of the people who may issue and revoke installation serials.
    pub serial_issuer_ids: BTreeSet<String>,
    pub public_catalog_export: bool,
    pub allowed_hosts: BTreeSet<String>,
    pub redirect_hosts: BTreeSet<String>,
    pub metrics_bearer: Option<String>,
    /// Required Entra App Role for Lifecycle Agent workload tokens (default `Agent.Access`).
    pub agent_role: String,
    /// Required Entra App Role for Release Hub service-to-service readers (default `Catalog.Read`).
    pub service_role: String,
    /// Optional Entra principal OID allowlist for Release Hub service-to-service readers.
    pub service_object_ids: BTreeSet<String>,
    /// Required Entra App Role for Release Hub CI/CD release publishers (default `Release.Publish`).
    pub publisher_role: String,
    /// Strict Entra principal OID allowlist for Release Hub CI/CD release publishers (fail-closed if empty).
    pub publisher_object_ids: BTreeSet<String>,
    /// Per-installation Entra principal OID bindings for Lifecycle Agents.
    /// When non-empty, an Agent token may only access an installation explicitly bound to its OID.
    pub agent_bindings: BTreeMap<String, BTreeSet<String>>,
}

fn parse_agent_bindings_str(raw: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for entry in raw.split([';', ',']) {
        let trimmed = entry.trim();
        let Some((inst, oids)) = trimmed.split_once('=') else {
            continue;
        };
        let inst_id = inst.trim();
        if inst_id.is_empty() {
            continue;
        }
        let slot = out.entry(inst_id.to_string()).or_default();
        for oid in oids.split('|') {
            let norm = oid.trim().to_ascii_lowercase();
            if !norm.is_empty() {
                slot.insert(norm);
            }
        }
    }
    out
}

impl HubRemotePolicy {
    #[must_use]
    pub fn from_env(service_id: &str) -> Self {
        let remote_cfg_auth = std::env::var("FDAI_HUB_REMOTE_CONFIG")
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|doc| doc.get("auth").cloned());

        let origin_env = match service_id {
            "release-hub" => std::env::var("FDAI_RELEASE_HUB_REMOTE_ORIGIN").ok(),
            "hub" => std::env::var("FDAI_LIFECYCLE_HUB_REMOTE_ORIGIN").ok(),
            _ => None,
        }
        .or_else(|| std::env::var("FDAI_HUB_REMOTE_ORIGIN").ok())
        .or_else(|| {
            remote_cfg_auth
                .as_ref()
                .and_then(|a| a.get("origin"))
                .and_then(Value::as_str)
                .map(String::from)
        })
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty());

        let tenant_id = std::env::var("FDAI_ENTRA_TENANT_ID")
            .ok()
            .or_else(|| {
                remote_cfg_auth
                    .as_ref()
                    .and_then(|a| a.get("tenant_id"))
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let audience = std::env::var("FDAI_API_AUDIENCE")
            .ok()
            .or_else(|| {
                remote_cfg_auth
                    .as_ref()
                    .and_then(|a| a.get("audience"))
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let spa_client_id = std::env::var("FDAI_HUB_SPA_CLIENT_ID")
            .ok()
            .or_else(|| {
                remote_cfg_auth
                    .as_ref()
                    .and_then(|a| a.get("spa_client_id"))
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .or_else(|| audience.clone())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let operator_scope = std::env::var("FDAI_HUB_OPERATOR_SCOPE")
            .ok()
            .or_else(|| {
                remote_cfg_auth
                    .as_ref()
                    .and_then(|a| a.get("operator_scope"))
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let people = |env: &str, key: &str| {
            principal_list(&std::env::var(env).unwrap_or_default(), remote_cfg_auth.as_ref(), key)
        };
        let operator_ids = people("FDAI_HUB_OPERATOR_IDS", "operator_ids");
        let viewer_ids = people("FDAI_HUB_VIEWER_IDS", "viewer_ids");
        let serial_issuer_ids = people("FDAI_CUSTOMER_REGISTRY_ISSUER_IDS", "serial_issuer_ids");

        let public_catalog_export = std::env::var("FDAI_HUB_PUBLIC_CATALOG_EXPORT")
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or_else(|| {
                remote_cfg_auth
                    .as_ref()
                    .and_then(|a| a.get("public_catalog_export"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            });

        let mut allowed_hosts: BTreeSet<String> = std::env::var("FDAI_HUB_ALLOWED_HOSTS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if let Some(ref orig) = origin_env {
            if let Some(host) = extract_origin_host(orig) {
                allowed_hosts.insert(host);
            }
        }
        let redirect_hosts: BTreeSet<String> = std::env::var("FDAI_HUB_REDIRECT_HOSTS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        let metrics_bearer = std::env::var("FDAI_METRICS_BEARER")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let agent_role = std::env::var("FDAI_HUB_AGENT_ROLE")
            .ok()
            .or_else(|| {
                remote_cfg_auth
                    .as_ref()
                    .and_then(|a| a.get("agent_role"))
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from("Agent.Access"));

        let service_role = std::env::var("FDAI_HUB_SERVICE_ROLE")
            .ok()
            .or_else(|| {
                remote_cfg_auth
                    .as_ref()
                    .and_then(|a| a.get("service_role"))
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from("Catalog.Read"));

        let mut service_object_ids: BTreeSet<String> = std::env::var("FDAI_HUB_SERVICE_OBJECT_IDS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if let Some(soid) = remote_cfg_auth
            .as_ref()
            .and_then(|a| a.get("service_object_id"))
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
        {
            service_object_ids.insert(soid);
        }

        let publisher_role = std::env::var("FDAI_HUB_PUBLISHER_ROLE")
            .ok()
            .or_else(|| {
                remote_cfg_auth
                    .as_ref()
                    .and_then(|a| a.get("publisher_role"))
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from("Release.Publish"));

        let mut publisher_object_ids: BTreeSet<String> =
            std::env::var("FDAI_HUB_PUBLISHER_OBJECT_IDS")
                .unwrap_or_default()
                .split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect();
        if let Some(arr) = remote_cfg_auth
            .as_ref()
            .and_then(|a| a.get("publisher_object_ids"))
            .and_then(Value::as_array)
        {
            for item in arr {
                if let Some(s) = item.as_str() {
                    let norm = s.trim().to_ascii_lowercase();
                    if !norm.is_empty() {
                        publisher_object_ids.insert(norm);
                    }
                }
            }
        }

        let mut agent_bindings = std::env::var("FDAI_HUB_AGENT_BINDINGS")
            .map(|raw| parse_agent_bindings_str(&raw))
            .unwrap_or_default();
        if let Some(obj) = remote_cfg_auth
            .as_ref()
            .and_then(|a| a.get("agent_bindings"))
            .and_then(Value::as_object)
        {
            for (inst_id, val) in obj {
                let slot = agent_bindings.entry(inst_id.clone()).or_default();
                if let Some(s) = val.as_str() {
                    let norm = s.trim().to_ascii_lowercase();
                    if !norm.is_empty() {
                        slot.insert(norm);
                    }
                } else if let Some(arr) = val.as_array() {
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            let norm = s.trim().to_ascii_lowercase();
                            if !norm.is_empty() {
                                slot.insert(norm);
                            }
                        }
                    }
                }
            }
        }

        let local_cli_active = std::env::var("FDAI_OPERATOR_API_LOCAL_AZURE_CLI")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
        let (eff_tenant_id, eff_spa_client_id) = if local_cli_active
            && origin_env.is_none()
            && operator_scope.is_none()
        {
            (None, None)
        } else {
            (tenant_id, spa_client_id)
        };

        Self {
            service_id: service_id.to_string(),
            remote_origin: origin_env,
            tenant_id: eff_tenant_id,
            audience,
            spa_client_id: eff_spa_client_id,
            operator_scope,
            operator_ids,
            viewer_ids,
            serial_issuer_ids,
            public_catalog_export,
            allowed_hosts,
            redirect_hosts,
            metrics_bearer,
            agent_role,
            service_role,
            service_object_ids,
            publisher_role,
            publisher_object_ids,
            agent_bindings,
        }
    }

    /// Whether this person may only read the Release Hub.
    #[must_use]
    pub fn is_release_viewer(&self, id: &VerifiedHubPrincipal) -> bool {
        id.principal_kind == OperatorPrincipalKind::Human
            && lists_principal(&self.viewer_ids, id)
            && !lists_principal(&self.operator_ids, id)
    }

    /// Whether this person is named as an operator, not merely let in because the list is empty.
    #[must_use]
    pub fn is_named_operator(&self, id: &VerifiedHubPrincipal) -> bool {
        id.principal_kind == OperatorPrincipalKind::Human && lists_principal(&self.operator_ids, id)
    }

    #[must_use]
    pub fn is_remote_mode(&self) -> bool {
        self.remote_origin.is_some() || self.tenant_id.is_some()
    }

    #[must_use]
    pub fn auth_config_json(&self, entra_extra: Option<Value>) -> Value {
        if self.is_remote_mode() {
            let authority = self
                .tenant_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|t| format!("https://login.microsoftonline.com/{t}"));
            let scope = match (
                self.audience.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                self.operator_scope.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            ) {
                (_, Some(sc)) if sc.starts_with("api://") || sc.starts_with("https://") || sc.contains('/') => {
                    Some(sc.to_string())
                }
                (Some(aud), Some(sc)) => {
                    let base = aud.trim_end_matches('/');
                    if base.starts_with("api://") || base.starts_with("https://") {
                        Some(format!("{base}/{sc}"))
                    } else {
                        Some(format!("api://{base}/{sc}"))
                    }
                }
                (Some(aud), None) => {
                    let base = aud.trim_end_matches('/');
                    if base.starts_with("api://") || base.starts_with("https://") {
                        Some(format!("{base}/.default"))
                    } else {
                        Some(format!("api://{base}/.default"))
                    }
                }
                (None, Some(sc)) => Some(sc.to_string()),
                (None, None) => None,
            };
            let remote_complete = self
                .spa_client_id
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
                && authority.is_some()
                && scope.is_some()
                && self
                    .remote_origin
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
            let profile = if remote_complete {
                "remote-development"
            } else {
                "remote-unconfigured"
            };
            let mut doc = json!({
                "profile": profile,
                "tenant_id": self.tenant_id,
                "audience": self.audience,
                "authority": authority,
                "clientId": self.spa_client_id,
                "spa_client_id": self.spa_client_id,
                "operator_scope": self.operator_scope,
                "scope": scope,
                "origin": self.remote_origin,
                "public_catalog_export": self.public_catalog_export,
            });
            if let (Some(e), Some(obj)) = (entra_extra, doc.as_object_mut()) {
                obj.insert(String::from("entra"), e);
            }
            doc
        } else if let Some(e) = entra_extra {
            json!({ "profile": "local-development", "entra": e })
        } else {
            json!({ "profile": "local-development" })
        }
    }
}

fn extract_origin_host(origin: &str) -> Option<String> {
    let rest = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))?;
    let authority = rest.split('/').next()?;
    let host = if authority.starts_with('[') {
        authority.split(']').next().map(|h| format!("{h}]"))?
    } else {
        authority.split(':').next()?.to_string()
    };
    Some(host.to_ascii_lowercase())
}

fn strip_port_from_host_header(host_hdr: &str) -> String {
    let h = host_hdr.trim().to_ascii_lowercase();
    if let Some(rest) = h.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return rest[..end].to_string();
        }
    }
    h.split(':').next().unwrap_or("").to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostCheckOutcome {
    Allowed,
    RedirectPermanent(String),
    UntrustedHost,
}

#[must_use]
pub fn check_trusted_host(
    headers: &HeaderMap,
    method: &Method,
    path_and_query: &str,
    policy: &HubRemotePolicy,
) -> HostCheckOutcome {
    check_trusted_host_with_peer(headers, method, path_and_query, policy, None)
}

#[must_use]
pub fn check_trusted_host_with_peer(
    headers: &HeaderMap,
    method: &Method,
    path_and_query: &str,
    policy: &HubRemotePolicy,
    peer_ip: Option<IpAddr>,
) -> HostCheckOutcome {
    if matches!(*method, Method::GET | Method::HEAD)
        && matches!(path_and_query.split('?').next().unwrap_or(""), "/healthz" | "/readyz")
    {
        return HostCheckOutcome::Allowed;
    }
    if !policy.is_remote_mode() && peer_ip.is_some_and(|ip| !ip.is_loopback()) {
        return HostCheckOutcome::UntrustedHost;
    }
    let Some(host_raw) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        if policy.is_remote_mode() || peer_ip.is_some() {
            return HostCheckOutcome::UntrustedHost;
        }
        return HostCheckOutcome::Allowed;
    };
    let host_only = strip_port_from_host_header(host_raw);
    if host_only.is_empty() {
        return HostCheckOutcome::UntrustedHost;
    }
    if policy.redirect_hosts.contains(&host_only) {
        if matches!(*method, Method::GET | Method::HEAD) {
            if let Some(ref target) = policy.remote_origin {
                return HostCheckOutcome::RedirectPermanent(format!("{target}{path_and_query}"));
            }
        }
        return HostCheckOutcome::UntrustedHost;
    }
    if !policy.allowed_hosts.is_empty() {
        return if policy.allowed_hosts.contains(&host_only) {
            HostCheckOutcome::Allowed
        } else {
            HostCheckOutcome::UntrustedHost
        };
    }
    if policy.is_remote_mode() {
        return HostCheckOutcome::UntrustedHost;
    }
    let is_loopback = host_only == "localhost"
        || host_only == "127.0.0.1"
        || host_only == "::1"
        || host_only.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    if is_loopback {
        HostCheckOutcome::Allowed
    } else {
        HostCheckOutcome::UntrustedHost
    }
}

fn is_valid_download_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg.len() <= 64
        && seg
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn is_valid_download_artifact_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg.len() <= 96
        && !seg.starts_with('.')
        && !seg.ends_with('.')
        && !seg.contains("..")
        && seg.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'-' | b'_' | b'.')
        })
}

/// Classify Lifecycle Hub endpoints callable by an installation-bound Lifecycle Agent
/// (`Agent.Access` workload token). Returns `Some(None)` for public-key discovery,
/// `Some(Some(installation_id))` for installation-scoped Agent routes, or `None` for
/// operator-only routes.
fn classify_lifecycle_agent_route<'a>(method: &Method, path: &'a str) -> Option<Option<&'a str>> {
    if matches!(*method, Method::GET | Method::HEAD) && path == "/v1/hub/public-key" {
        return Some(None);
    }
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match (method, segs.as_slice()) {
        (&Method::GET | &Method::HEAD, ["v1", "installations", inst_id, "plan"]) => {
            Some(Some(*inst_id))
        }
        // Agent pull channel for active lifecycle commands (suppression / authority lowering /
        // break-glass / kill switch) signed by the Hub key.
        (&Method::GET | &Method::HEAD, ["v1", "installations", inst_id, "commands", "active"]) => {
            Some(Some(*inst_id))
        }
        (
            &Method::POST,
            ["v1", "installations", inst_id, "state" | "enrollment" | "enrollment-request"],
        ) => Some(Some(*inst_id)),
        (&Method::POST, ["v1", "enrollments", inst_id, "requests"]) => Some(Some(*inst_id)),
        (&Method::POST, ["v1", "installations", inst_id, "plans", _plan_id, "reports"]) => {
            Some(Some(*inst_id))
        }
        _ => None,
    }
}

/// `/v1/catalog/image-signatures/<repository>/sha256:<64 hex digits>`: signatures of published images.
fn is_image_signature_path(path: &str) -> bool {
    path.strip_prefix(crate::image_signature::RELAY_PATH).and_then(|rest| rest.split_once('/')).is_some_and(
        |(repository, digest)| {
            is_valid_download_segment(repository)
                && digest.strip_prefix("sha256:").is_some_and(|hex| {
                    hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                })
        },
    )
}

/// The published vulnerability data: the offer, its key, and `/v1/vulnerability-data/<version>/<file>`.
/// A Lifecycle Hub reads them without an account and checks the signatures itself.
fn is_vulnerability_data_path(path: &str) -> bool {
    match path.strip_prefix("/v1/vulnerability-data") {
        Some("" | "/public-key") => true,
        Some(rest) => rest.strip_prefix('/').and_then(|rest| rest.split_once('/')).is_some_and(|(version, file)| {
            !version.is_empty()
                && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                && !version.contains("..")
                && file.strip_prefix("fdai-vulnerability-data-").and_then(|file| file.strip_prefix(version)).is_some_and(
                    |kind| matches!(kind, ".tar.gz" | ".tar.gz.sha256" | ".tar.gz.sha256.sig"),
                )
        }),
        None => false,
    }
}

fn is_release_hub_service_read_route(method: &Method, path: &str) -> bool {
    matches!(*method, Method::GET | Method::HEAD)
        && (path.starts_with("/v1/catalog/") || path == "/v2/" || path.starts_with("/v2/"))
}

/// Classify Release Hub routes callable by an allowlisted CI/CD publisher workload
/// (`Release.Publish` app role + explicit `FDAI_HUB_PUBLISHER_OBJECT_IDS` OID match).
/// Strictly scoped to reading catalog state, uploading OCI manifest pointers, and
/// registering/publishing/promoting releases — never key rotation, revocation, or admin APIs.
fn is_release_hub_publisher_route(method: &Method, path: &str) -> bool {
    if matches!(*method, Method::GET | Method::HEAD) && (path == "/v1/catalog" || path.starts_with("/v1/catalog/")) {
        return true;
    }
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match (method, segs.as_slice()) {
        (&Method::PUT, ["v2", ns, repo, "manifests", reference])
            if !ns.is_empty() && !repo.is_empty() && !reference.is_empty() =>
        {
            true
        }
        (&Method::POST, ["v1", "releases", release_id, "register" | "publish" | "promote"])
            if !release_id.is_empty() =>
        {
            true
        }
        _ => false,
    }
}

fn scope_claim_matches(scopes: &BTreeSet<String>, required_scope: &str) -> bool {
    let req_trim = required_scope.trim();
    if req_trim.is_empty() {
        return false;
    }
    let req_tail = req_trim.rsplit('/').next().unwrap_or(req_trim);
    scopes.iter().any(|sc| {
        let s = sc.trim();
        // Exact (case-insensitive) match always wins. Otherwise only a *short-form* token scope
        // (Entra `scp` values carry no resource prefix, e.g. `Hub.Access`) may match the tail of
        // a fully-qualified required scope. A token scope qualified with a different resource
        // (`api://other-app/Hub.Access`) never matches on its last path segment alone.
        s.eq_ignore_ascii_case(req_trim)
            || (!s.is_empty() && !s.contains('/') && s.eq_ignore_ascii_case(req_tail))
    })
}

/// People named in a comma-separated variable or, when it is empty, in the remote configuration.
fn principal_list(env: &str, config: Option<&Value>, key: &str) -> BTreeSet<String> {
    let normalize = |raw: &str| Some(raw.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let from_env: BTreeSet<String> = env.split(',').filter_map(normalize).collect();
    if !from_env.is_empty() {
        return from_env;
    }
    let listed = config.and_then(|auth| auth.get(key)).and_then(Value::as_array);
    listed.into_iter().flatten().filter_map(Value::as_str).filter_map(normalize).collect()
}

/// Whether an allowlist names this person by object id or sign-in name.
fn lists_principal(ids: &BTreeSet<String>, id: &VerifiedHubPrincipal) -> bool {
    let name = id.username.as_deref().unwrap_or("").to_ascii_lowercase();
    ids.contains(&id.subject_id.to_ascii_lowercase()) || (!name.is_empty() && ids.contains(&name))
}

pub(crate) fn authorize_hub_principal(
    id: VerifiedHubPrincipal,
    policy: &HubRemotePolicy,
    method: &Method,
    path: &str,
    is_release_hub: bool,
) -> Result<VerifiedHubPrincipal, (StatusCode, String)> {
    let service_role = if policy.service_role.is_empty() {
        "Catalog.Read"
    } else {
        policy.service_role.as_str()
    };
    let publisher_role = if policy.publisher_role.is_empty() {
        "Release.Publish"
    } else {
        policy.publisher_role.as_str()
    };
    let principal_low = id.subject_id.to_ascii_lowercase();
    if id.principal_kind == OperatorPrincipalKind::Workload {
        if is_release_hub {
            let has_publisher_role = id
                .app_roles
                .iter()
                .any(|r| r.eq_ignore_ascii_case(publisher_role));
            if has_publisher_role
                && !policy.publisher_object_ids.is_empty()
                && policy.publisher_object_ids.contains(&principal_low)
                && is_release_hub_publisher_route(method, path)
            {
                return Ok(id);
            }
            let has_service_role = id
                .app_roles
                .iter()
                .any(|r| r.eq_ignore_ascii_case(service_role));
            if !has_service_role {
                return Err((
                    StatusCode::FORBIDDEN,
                    String::from("publisher_route_or_principal_forbidden"),
                ));
            }
            if !is_release_hub_service_read_route(method, path) {
                return Err((
                    StatusCode::FORBIDDEN,
                    String::from("service_route_forbidden"),
                ));
            }
            if !policy.service_object_ids.is_empty()
                && !policy.service_object_ids.contains(&principal_low)
            {
                return Err((
                    StatusCode::FORBIDDEN,
                    String::from("service_principal_not_allowlisted"),
                ));
            }
            return Ok(id);
        }
        let Some(maybe_inst_id) = classify_lifecycle_agent_route(method, path) else {
            return Err((
                StatusCode::FORBIDDEN,
                String::from("agent_route_forbidden"),
            ));
        };
        if let Some(inst_id) = maybe_inst_id {
            if policy.agent_bindings.is_empty() {
                return Err((
                    StatusCode::FORBIDDEN,
                    String::from("agent_bindings_not_configured"),
                ));
            }
            let Some(allowed_oids) = policy.agent_bindings.get(inst_id) else {
                return Err((
                    StatusCode::FORBIDDEN,
                    String::from("agent_installation_unbound"),
                ));
            };
            if !allowed_oids.contains(&principal_low) {
                return Err((
                    StatusCode::FORBIDDEN,
                    String::from("agent_installation_mismatch"),
                ));
            }
        }
        return Ok(id);
    }
    let operator_id_matched = lists_principal(&policy.operator_ids, &id);
    let viewer = is_release_hub && policy.is_release_viewer(&id);
    if !policy.operator_ids.is_empty() && !operator_id_matched && !viewer {
        return Err((StatusCode::FORBIDDEN, String::from("operator_not_allowlisted")));
    }
    let scope_matched = policy
        .operator_scope
        .as_deref()
        .is_some_and(|req_sc| scope_claim_matches(&id.scopes, req_sc));
    let rbac_matched = !id.rbac_roles.is_empty();
    if policy.operator_scope.is_some() && !scope_matched && !rbac_matched {
        return Err((StatusCode::FORBIDDEN, String::from("operator_scope_or_role_required")));
    }
    if !(operator_id_matched || viewer || scope_matched || rbac_matched) {
        return Err((StatusCode::FORBIDDEN, String::from("operator_authorization_required")));
    }
    if viewer && !matches!(*method, Method::GET | Method::HEAD) {
        return Err((StatusCode::FORBIDDEN, String::from("viewer_read_only")));
    }
    // Authentication only establishes *that* the human may call the Hub. A scope-only match
    // (delegated `scp` without app role / mapped group / operator_ids) is capped at Contributor
    // by the service's route-level RBAC table; Approver requires an explicit role grant.
    Ok(id)
}

/// Enforce Entra RS256 JWT / Bearer authentication when remote mode is active.
/// Returns `Ok(Some(subject_id))` if authenticated via Bearer token, `Ok(None)` if local/public,
/// or `Err((status, reason))` if denied (fail-closed 401/403).
pub async fn enforce_hub_remote_auth(
    authenticator: &OperatorAuthenticator,
    policy: &HubRemotePolicy,
    headers: &HeaderMap,
    method: &Method,
    path: &str,
    is_release_hub: bool,
) -> Result<Option<String>, (StatusCode, String)> {
    enforce_hub_remote_auth_principal(authenticator, policy, headers, method, path, is_release_hub)
        .await
        .map(|opt| opt.map(|p| p.subject_id))
}

/// Enforce Entra RS256 JWT / Bearer authentication when remote mode is active and return the
/// full verified principal (including `scp`, `roles`, `groups`, and mapped `rbac_roles`) for
/// downstream route-level authorization and per-request audit attribution.
pub async fn enforce_hub_remote_auth_principal(
    authenticator: &OperatorAuthenticator,
    policy: &HubRemotePolicy,
    headers: &HeaderMap,
    method: &Method,
    path: &str,
    is_release_hub: bool,
) -> Result<Option<VerifiedHubPrincipal>, (StatusCode, String)> {
    if !policy.is_remote_mode() {
        return Ok(None);
    }
    if matches!(path, "/healthz" | "/readyz" | "/auth/config")
        || (matches!(*method, Method::GET | Method::HEAD)
            && matches!(path, "/setup" | "/setup/" | "/setup/setup.css" | "/setup/setup.js"))
    {
        return Ok(None);
    }
    if path == "/metrics"
        && matches!(*method, Method::GET | Method::HEAD)
        && policy.metrics_bearer.is_some()
        && check_metrics_bearer(headers, policy)
    {
        return Ok(None);
    }
    if is_release_hub && policy.public_catalog_export {
        let mut parts = path.split('/');
        let is_safe_download_path = path.starts_with("/v1/downloads/")
            && !path.contains("..")
            && !path.contains('%')
            && matches!(
                (
                    parts.next(),
                    parts.next(),
                    parts.next(),
                    parts.next(),
                    parts.next(),
                    parts.next()
                ),
                (Some(""), Some("v1"), Some("downloads"), Some(tool), None, None)
                    | (Some(""), Some("v1"), Some("downloads"), Some(tool), Some(""), None)
                    if is_valid_download_segment(tool)
            )
            || (path.starts_with("/v1/downloads/")
                && !path.contains("..")
                && !path.contains('%')
                && {
                    let mut p = path.split('/');
                    matches!(
                        (p.next(), p.next(), p.next(), p.next(), p.next(), p.next()),
                        (Some(""), Some("v1"), Some("downloads"), Some(tool), Some(target), None)
                            if is_valid_download_segment(tool)
                                && is_valid_download_artifact_segment(target)
                    )
                });
        let is_public_get = matches!(*method, Method::GET | Method::HEAD)
            && (matches!(
                path,
                "/v1/catalog/export"
                    | "/v1/catalog/metadata"
                    | "/v1/catalog/public-key"
                    | "/install"
                    | "/install.sh"
                    | "/install.ps1"
                    | "/v1/downloads"
                    | "/v1/downloads/"
                    | "/v1/downloads/index.css"
                    | "/v1/downloads/manifest"
                    | "/v1/downloads/manifest.sig"
                    | "/v1/downloads/checksums.txt"
            ) || is_safe_download_path
                || is_image_signature_path(path)
                || is_vulnerability_data_path(path));
        // Installations report themselves without an account, so the Hub never treats a report as proof.
        let is_public_intake = *method == Method::POST
            && matches!(path, "/v1/deployment-requests" | "/v1/installation-reports");
        if is_public_get || is_public_intake {
            return Ok(None);
        }
    }
    let auth_hdr = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    let service_role = if policy.service_role.is_empty() {
        "Catalog.Read"
    } else {
        policy.service_role.as_str()
    };
    let publisher_role = if policy.publisher_role.is_empty() {
        "Release.Publish"
    } else {
        policy.publisher_role.as_str()
    };
    let agent_role = if policy.agent_role.is_empty() {
        "Agent.Access"
    } else {
        policy.agent_role.as_str()
    };
    let allowed_workload_roles: Vec<&str> = if is_release_hub {
        if policy.publisher_object_ids.is_empty() {
            vec![service_role]
        } else {
            vec![service_role, publisher_role]
        }
    } else {
        vec![agent_role]
    };
    match authenticator
        .authenticate_hub_principal(auth_hdr, &allowed_workload_roles)
        .await
    {
        Ok(id) => authorize_hub_principal(id, policy, method, path, is_release_hub).map(Some),
        Err(AuthError::Unauthenticated(m)) => Err((StatusCode::UNAUTHORIZED, m)),
        Err(AuthError::Forbidden(m)) => Err((StatusCode::FORBIDDEN, m)),
    }
}

#[must_use]
pub fn check_metrics_bearer(headers: &HeaderMap, policy: &HubRemotePolicy) -> bool {
    let Some(ref expected) = policy.metrics_bearer else {
        return true;
    };
    let provided = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    constant_time_eq_str(provided, expected)
}

#[must_use]
pub fn constant_time_eq_str(a: &str, b: &str) -> bool {
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

#[must_use]
pub fn resolve_or_generate_correlation_id(headers: &HeaderMap) -> String {
    if let Some(raw) = headers.get(HeaderName::from_static("x-correlation-id")).and_then(|v| v.to_str().ok()) {
        let cleaned: String = raw
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .take(64)
            .collect();
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let seq = CORRELATION_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("corr-{ts:x}-{seq:x}")
}

pub fn log_structured_hub_event(service: &str, level: &str, event: &str, correlation_id: &str, detail: &str) {
    let safe_detail: String = detail
        .chars()
        .filter(|c| !c.is_control())
        .take(240)
        .collect();
    let rec = json!({
        "service": service,
        "level": level,
        "event": event,
        "correlation_id": correlation_id,
        "detail": safe_detail,
    });
    eprintln!("{rec}");
}

/// Process-local storage health counters rendered on the Lifecycle Hub `/metrics` endpoint.
#[derive(Debug, Default)]
pub struct HubStorageMetrics {
    pub pg_state_save_failed_total: AtomicU64,
    pub state_cas_conflict_total: AtomicU64,
    pub hydration_failures_total: AtomicU64,
    pub state_file_save_failed_total: AtomicU64,
    pub audit_archive_records_total: AtomicU64,
}

impl HubStorageMetrics {
    /// Renders the counters in Prometheus text exposition format using `prefix` (e.g. `fdai_lifecycle_hub`).
    #[must_use]
    pub fn render_prometheus(&self, prefix: &str) -> String {
        let rows = [
            ("pg_state_save_failed_total", &self.pg_state_save_failed_total),
            ("state_cas_conflict_total", &self.state_cas_conflict_total),
            ("hydration_failures_total", &self.hydration_failures_total),
            ("state_file_save_failed_total", &self.state_file_save_failed_total),
            ("audit_archive_records_total", &self.audit_archive_records_total),
        ];
        let mut out = String::new();
        for (name, counter) in rows {
            let v = counter.load(Ordering::Relaxed);
            out.push_str(&format!("# TYPE {prefix}_{name} counter\n{prefix}_{name} {v}\n"));
        }
        out
    }

    pub fn incr(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

/// Result of an optimistic compare-and-swap state write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PgCasOutcome {
    Saved,
    Conflict,
}

/// One append-only audit archive row written atomically with the state CAS update.
#[derive(Clone, Debug)]
pub struct PgAuditArchiveRow {
    pub sequence: u64,
    pub record_hash: String,
    pub installation_id: String,
    pub action: String,
    pub record_json: String,
}

/// Optional PostgreSQL dual-backend state ledger for multi-replica production deployments.
#[derive(Clone, Debug)]
pub struct HubPgLedger {
    pub cfg: PgConnectionConfig,
    pub table_name: String,
    schema_ready: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

fn pg_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

impl HubPgLedger {
    fn dsn_from_env(service_id: &str) -> Option<String> {
        match service_id {
            "release-hub" => std::env::var("FDAI_RELEASE_HUB_DATABASE_URL").ok(),
            "hub" => std::env::var("FDAI_LIFECYCLE_HUB_DATABASE_URL").ok(),
            _ => None,
        }
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("FDAI_HUB_DATABASE_URL").ok())
        .filter(|s| !s.trim().is_empty())
    }

    /// Builds a ledger from an explicit DSN; invalid DSNs are an error (never a silent fallback).
    pub fn from_dsn(service_id: &str, dsn: &str) -> Result<Self, String> {
        let cfg = PgConnectionConfig::from_dsn(dsn).map_err(|e| format!("invalid PostgreSQL DSN: {e}"))?;
        let table_name = match service_id {
            "release-hub" => String::from("fdai_release_hub_state_ledger"),
            "hub" => String::from("fdai_lifecycle_hub_state_ledger"),
            _ => String::from("fdai_hub_state_ledger"),
        };
        Ok(Self {
            cfg,
            table_name,
            schema_ready: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        })
    }

    /// Returns `Ok(None)` when no DSN is configured, and `Err` when the DSN is invalid.
    pub fn try_from_env(service_id: &str) -> Result<Option<Self>, String> {
        match Self::dsn_from_env(service_id) {
            None => Ok(None),
            Some(dsn) => Self::from_dsn(service_id, &dsn).map(Some),
        }
    }

    async fn query(&self, sql: &str) -> Result<PgQueryResult, String> {
        PgWireClient::query_once(&hub_pg_sign_in(&self.cfg).await?, sql).await
    }

    #[must_use]
    pub fn audit_archive_table(&self) -> String {
        format!("{}_audit_archive", self.table_name)
    }

    #[must_use]
    pub fn blob_table(&self) -> String {
        format!("{}_blobs", self.table_name)
    }

    /// Runs the idempotent DDL once per process (subsequent calls are no-ops).
    pub async fn ensure_schema(&self) -> Result<(), String> {
        if self.schema_ready.load(Ordering::Acquire) {
            return Ok(());
        }
        let ddl = format!(
            "CREATE TABLE IF NOT EXISTS {t} (singleton_id SMALLINT PRIMARY KEY CHECK (singleton_id = 1), revision BIGINT NOT NULL, state_json TEXT NOT NULL, updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()); \
             CREATE TABLE IF NOT EXISTS {a} (sequence BIGINT PRIMARY KEY, record_hash TEXT NOT NULL, installation_id TEXT NOT NULL, action TEXT NOT NULL, record_json TEXT NOT NULL, archived_at TIMESTAMPTZ NOT NULL DEFAULT NOW()); \
             CREATE TABLE IF NOT EXISTS {b} (blob_key TEXT PRIMARY KEY, sha256 TEXT NOT NULL, body TEXT NOT NULL, updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW());",
            t = self.table_name,
            a = self.audit_archive_table(),
            b = self.blob_table(),
        );
        self.query(&ddl).await?;
        self.schema_ready.store(true, Ordering::Release);
        Ok(())
    }

    pub async fn load_state_json(&self) -> Result<Option<String>, String> {
        Ok(self.load_state_with_revision().await?.map(|(_, s)| s))
    }

    /// Loads the singleton state row together with its stored revision (CAS token).
    pub async fn load_state_with_revision(&self) -> Result<Option<(u64, String)>, String> {
        self.ensure_schema().await?;
        let sql = format!(
            "SELECT revision::TEXT, state_json FROM {} WHERE singleton_id = 1 LIMIT 1;",
            self.table_name
        );
        let res = self.query(&sql).await?;
        let Some(row) = res.rows.first() else {
            return Ok(None);
        };
        let rev = row
            .first()
            .and_then(Clone::clone)
            .and_then(|r| r.trim().parse::<u64>().ok())
            .ok_or_else(|| String::from("pg_state_revision_invalid"))?;
        let body = row
            .get(1)
            .and_then(Clone::clone)
            .ok_or_else(|| String::from("pg_state_json_missing"))?;
        Ok(Some((rev, body)))
    }

    /// Monotonic upsert. A rejected (non-newer) revision is reported as an error, never a silent Ok.
    pub async fn save_state_json(&self, revision: u64, state_json: &str) -> Result<(), String> {
        self.ensure_schema().await?;
        let quoted = pg_quote_literal(state_json);
        let rev_i64 = pg_i64(revision);
        let sql = format!(
            "INSERT INTO {t} (singleton_id, revision, state_json, updated_at) VALUES (1, {rev_i64}, {quoted}, NOW()) ON CONFLICT (singleton_id) DO UPDATE SET revision = EXCLUDED.revision, state_json = EXCLUDED.state_json, updated_at = NOW() WHERE {t}.revision < EXCLUDED.revision RETURNING revision;",
            t = self.table_name
        );
        let res = self.query(&sql).await?;
        if res.rows.is_empty() {
            return Err(String::from("pg_state_save_rejected_stale_revision"));
        }
        Ok(())
    }

    /// Builds the single-statement CAS write. Archive rows are inserted in the same statement only
    /// when the state row update succeeds, so archive and anchor commit atomically.
    #[must_use]
    pub fn build_cas_sql(
        &self,
        expected_revision: u64,
        new_revision: u64,
        state_json: &str,
        archive: &[PgAuditArchiveRow],
    ) -> String {
        let t = &self.table_name;
        let quoted = pg_quote_literal(state_json);
        let exp = pg_i64(expected_revision);
        let new = pg_i64(new_revision);
        let upd = format!(
            "INSERT INTO {t} (singleton_id, revision, state_json, updated_at) VALUES (1, {new}, {quoted}, NOW()) ON CONFLICT (singleton_id) DO UPDATE SET revision = EXCLUDED.revision, state_json = EXCLUDED.state_json, updated_at = NOW() WHERE {t}.revision = {exp} RETURNING revision"
        );
        if archive.is_empty() {
            return format!("WITH upd AS ({upd}) SELECT (SELECT COUNT(*) FROM upd)::TEXT AS updated, '0' AS archived;");
        }
        let values: Vec<String> = archive
            .iter()
            .map(|r| {
                format!(
                    "({}::BIGINT, {}, {}, {}, {})",
                    pg_i64(r.sequence),
                    pg_quote_literal(&r.record_hash),
                    pg_quote_literal(&r.installation_id),
                    pg_quote_literal(&r.action),
                    pg_quote_literal(&r.record_json)
                )
            })
            .collect();
        format!(
            "WITH upd AS ({upd}), arc AS (INSERT INTO {a} (sequence, record_hash, installation_id, action, record_json) SELECT v.sequence, v.record_hash, v.installation_id, v.action, v.record_json FROM (VALUES {vals}) AS v(sequence, record_hash, installation_id, action, record_json) WHERE EXISTS (SELECT 1 FROM upd) ON CONFLICT (sequence) DO NOTHING RETURNING 1) SELECT (SELECT COUNT(*) FROM upd)::TEXT AS updated, (SELECT COUNT(*) FROM arc)::TEXT AS archived;",
            a = self.audit_archive_table(),
            vals = values.join(", "),
        )
    }

    /// Optimistic compare-and-swap write: succeeds only when the stored revision equals
    /// `expected_revision` (or no row exists yet). Zero updated rows is reported as `Conflict`.
    pub async fn save_state_json_cas(
        &self,
        expected_revision: u64,
        new_revision: u64,
        state_json: &str,
        archive: &[PgAuditArchiveRow],
    ) -> Result<PgCasOutcome, String> {
        self.ensure_schema().await?;
        let sql = self.build_cas_sql(expected_revision, new_revision, state_json, archive);
        let res = self.query(&sql).await?;
        let updated = res
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(Clone::clone)
            .and_then(|v| v.trim().parse::<u64>().ok())
            .ok_or_else(|| String::from("pg_state_cas_result_missing"))?;
        Ok(if updated >= 1 { PgCasOutcome::Saved } else { PgCasOutcome::Conflict })
    }

    /// Reads archived audit rows (newest first) with optional exact-match filters.
    pub async fn load_audit_archive_page(
        &self,
        installation_id: Option<&str>,
        action: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<String>, String> {
        self.ensure_schema().await?;
        let mut filters = Vec::new();
        if let Some(i) = installation_id {
            filters.push(format!("installation_id = {}", pg_quote_literal(i)));
        }
        if let Some(a) = action {
            filters.push(format!("action = {}", pg_quote_literal(a)));
        }
        let where_sql = if filters.is_empty() { String::new() } else { format!("WHERE {}", filters.join(" AND ")) };
        let sql = format!(
            "SELECT record_json FROM {} {where_sql} ORDER BY sequence DESC OFFSET {} LIMIT {};",
            self.audit_archive_table(),
            offset,
            limit.min(1000)
        );
        let res = self.query(&sql).await?;
        Ok(res.rows.into_iter().filter_map(|r| r.into_iter().next().flatten()).collect())
    }

    /// Reads the archived audit rows in ascending sequence order within `[from_seq, to_seq]`.
    pub async fn load_audit_archive_range(&self, from_seq: u64, to_seq: u64) -> Result<Vec<String>, String> {
        self.ensure_schema().await?;
        let sql = format!(
            "SELECT record_json FROM {} WHERE sequence >= {} AND sequence <= {} ORDER BY sequence ASC;",
            self.audit_archive_table(),
            pg_i64(from_seq),
            pg_i64(to_seq)
        );
        let res = self.query(&sql).await?;
        Ok(res.rows.into_iter().filter_map(|r| r.into_iter().next().flatten()).collect())
    }

    pub async fn save_blob(&self, key: &str, sha256: &str, body: &str) -> Result<(), String> {
        self.ensure_schema().await?;
        let sql = format!(
            "INSERT INTO {b} (blob_key, sha256, body, updated_at) VALUES ({k}, {s}, {v}, NOW()) ON CONFLICT (blob_key) DO UPDATE SET sha256 = EXCLUDED.sha256, body = EXCLUDED.body, updated_at = NOW() RETURNING blob_key;",
            b = self.blob_table(),
            k = pg_quote_literal(key),
            s = pg_quote_literal(sha256),
            v = pg_quote_literal(body),
        );
        let res = self.query(&sql).await?;
        if res.rows.is_empty() {
            return Err(String::from("pg_blob_save_no_row"));
        }
        Ok(())
    }

    pub async fn load_blob(&self, key: &str) -> Result<Option<(String, String)>, String> {
        self.ensure_schema().await?;
        let sql = format!(
            "SELECT sha256, body FROM {} WHERE blob_key = {} LIMIT 1;",
            self.blob_table(),
            pg_quote_literal(key)
        );
        let res = self.query(&sql).await?;
        Ok(res.rows.into_iter().next().and_then(|r| {
            let mut it = r.into_iter();
            match (it.next().flatten(), it.next().flatten()) {
                (Some(s), Some(b)) => Some((s, b)),
                _ => None,
            }
        }))
    }

    /// Readiness probe over the process-wide pooled connection (no fresh TCP/SCRAM per call).
    pub async fn check_ready(&self) -> bool {
        self.query("SELECT 1;")
            .await
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn sample_policy(allowed: &[&str], remote_origin: Option<&str>) -> HubRemotePolicy {
        HubRemotePolicy {
            service_id: String::from("release-hub"),
            remote_origin: remote_origin.map(String::from),
            tenant_id: None,
            audience: None,
            spa_client_id: None,
            operator_scope: None,
            operator_ids: BTreeSet::new(),
            viewer_ids: BTreeSet::new(),
            serial_issuer_ids: BTreeSet::new(),
            public_catalog_export: false,
            allowed_hosts: allowed.iter().map(|s| s.to_ascii_lowercase()).collect(),
            redirect_hosts: BTreeSet::new(),
            metrics_bearer: Some(String::from("test-metrics-token")),
            agent_role: String::from("Agent.Access"),
            service_role: String::from("Catalog.Read"),
            service_object_ids: BTreeSet::new(),
            publisher_role: String::from("Release.Publish"),
            publisher_object_ids: BTreeSet::new(),
            agent_bindings: BTreeMap::new(),
        }
    }

    #[test]
    fn trusted_host_enforces_loopback_and_allowed_hosts() -> Result<(), String> {
        let local_policy = sample_policy(&[], None);
        let mut h_loop = HeaderMap::new();
        h_loop.insert(
            header::HOST,
            HeaderValue::from_str("127.0.0.1:8022").map_err(|e| e.to_string())?,
        );
        assert_eq!(
            check_trusted_host(&h_loop, &Method::GET, "/healthz", &local_policy),
            HostCheckOutcome::Allowed
        );

        let mut h_ext = HeaderMap::new();
        h_ext.insert(
            header::HOST,
            HeaderValue::from_str("20.1.2.3:8022").map_err(|e| e.to_string())?,
        );
        assert_eq!(
            check_trusted_host(&h_ext, &Method::GET, "/v1/stencils", &local_policy),
            HostCheckOutcome::UntrustedHost
        );
        // Kubelet / ACA probes send Pod IP in Host header and must succeed on /healthz & /readyz.
        assert_eq!(
            check_trusted_host(&h_ext, &Method::GET, "/healthz", &local_policy),
            HostCheckOutcome::Allowed
        );
        assert_eq!(
            check_trusted_host(&h_ext, &Method::GET, "/readyz", &local_policy),
            HostCheckOutcome::Allowed
        );

        let allow_policy = sample_policy(&["20.1.2.3", "fdai-release-hub"], None);
        assert_eq!(
            check_trusted_host(&h_ext, &Method::GET, "/v1/stencils", &allow_policy),
            HostCheckOutcome::Allowed
        );
        Ok(())
    }

    #[test]
    fn metrics_bearer_requires_exact_match() -> Result<(), String> {
        let policy = sample_policy(&[], None);
        let mut h_ok = HeaderMap::new();
        h_ok.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str("Bearer test-metrics-token").map_err(|e| e.to_string())?,
        );
        assert!(check_metrics_bearer(&h_ok, &policy));

        let mut h_bad = HeaderMap::new();
        h_bad.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str("Bearer wrong").map_err(|e| e.to_string())?,
        );
        assert!(!check_metrics_bearer(&h_bad, &policy));
        Ok(())
    }

    #[test]
    fn lifecycle_agent_route_classification_and_bindings_enforce_strict_boundary() {
        assert_eq!(
            classify_lifecycle_agent_route(&Method::GET, "/v1/hub/public-key"),
            Some(None)
        );
        assert_eq!(
            classify_lifecycle_agent_route(&Method::GET, "/v1/installations/console1/plan"),
            Some(Some("console1"))
        );
        assert_eq!(
            classify_lifecycle_agent_route(&Method::POST, "/v1/installations/console1/state"),
            Some(Some("console1"))
        );
        assert_eq!(
            classify_lifecycle_agent_route(
                &Method::POST,
                "/v1/installations/console1/plans/plan-1/reports"
            ),
            Some(Some("console1"))
        );
        assert_eq!(
            classify_lifecycle_agent_route(
                &Method::POST,
                "/v1/installations/console1/enrollment-request"
            ),
            Some(Some("console1"))
        );
        // Operator-only routes MUST never be classified as Agent routes.
        assert_eq!(
            classify_lifecycle_agent_route(
                &Method::POST,
                "/v1/installations/console1/enrollment/approve"
            ),
            None
        );
        assert_eq!(classify_lifecycle_agent_route(&Method::GET, "/v1/audit"), None);
        assert_eq!(
            classify_lifecycle_agent_route(&Method::POST, "/v1/catalog/import"),
            None
        );

        let bindings = parse_agent_bindings_str("console1=oid-a|OID-B;console2=oid-c");
        assert!(bindings["console1"].contains("oid-a"));
        assert!(bindings["console1"].contains("oid-b"));
        assert!(bindings["console2"].contains("oid-c"));

        assert!(is_release_hub_service_read_route(&Method::GET, "/v1/catalog/export"));
        assert!(is_release_hub_service_read_route(&Method::GET, "/v2/fdai/console-v1/manifests/0.5.3"));
        assert!(!is_release_hub_service_read_route(&Method::POST, "/v1/releases/0.5.3/publish"));

        // Release.Publish CI/CD routes are tightly scoped to catalog reads, OCI manifest PUT, and release register/publish/promote.
        assert!(is_release_hub_publisher_route(&Method::GET, "/v1/catalog"));
        assert!(is_release_hub_publisher_route(&Method::PUT, "/v2/fdai/console-v1/manifests/0.5.5"));
        assert!(is_release_hub_publisher_route(&Method::POST, "/v1/releases/0.5.5/register"));
        assert!(is_release_hub_publisher_route(&Method::POST, "/v1/releases/0.5.5/publish"));
        assert!(is_release_hub_publisher_route(&Method::POST, "/v1/releases/0.5.5/promote"));
        assert!(!is_release_hub_publisher_route(&Method::POST, "/v1/releases/0.5.5/revoke"));
        assert!(!is_release_hub_publisher_route(&Method::POST, "/v1/keys/rotate"));
        assert!(!is_release_hub_publisher_route(&Method::GET, "/v1/audit"));
    }

    #[test]
    fn remote_auth_config_json_includes_msal_client_authority_and_scope() {
        let mut p = sample_policy(&["hub.example.com"], Some("https://hub.example.com"));
        p.tenant_id = Some(String::from("00000000-0000-4000-8000-000000000010"));
        p.audience = Some(String::from("00000000-0000-4000-8000-000000000020"));
        p.spa_client_id = Some(String::from("00000000-0000-4000-8000-000000000030"));
        p.operator_scope = Some(String::from("Hub.Access"));

        let cfg = p.auth_config_json(None);
        assert_eq!(cfg["profile"], "remote-development");
        assert_eq!(cfg["clientId"], "00000000-0000-4000-8000-000000000030");
        assert_eq!(
            cfg["authority"],
            "https://login.microsoftonline.com/00000000-0000-4000-8000-000000000010"
        );
        assert_eq!(
            cfg["scope"],
            "api://00000000-0000-4000-8000-000000000020/Hub.Access"
        );
        assert_eq!(cfg["audience"], "00000000-0000-4000-8000-000000000020");
        assert_eq!(cfg["origin"], "https://hub.example.com");

        // Incomplete remote config MUST report remote-unconfigured rather than remote-development.
        let mut incomplete = p;
        incomplete.spa_client_id = None;
        let bad_cfg = incomplete.auth_config_json(None);
        assert_eq!(bad_cfg["profile"], "remote-unconfigured");
    }

    #[test]
    fn trusted_host_fails_closed_on_missing_host_empty_allowed_hosts_and_non_loopback_peer() -> Result<(), String> {
        let mut remote_empty = sample_policy(&[], Some("https://hub.example.com"));
        remote_empty.allowed_hosts.clear();
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_str("hub.example.com").map_err(|e| e.to_string())?);
        assert_eq!(
            check_trusted_host(&h, &Method::GET, "/v1/installations", &remote_empty),
            HostCheckOutcome::UntrustedHost
        );
        // Missing Host header in remote mode MUST fail closed.
        let remote_ok = sample_policy(&["hub.example.com"], Some("https://hub.example.com"));
        assert_eq!(
            check_trusted_host(&HeaderMap::new(), &Method::GET, "/v1/installations", &remote_ok),
            HostCheckOutcome::UntrustedHost
        );
        // Local mode with non-loopback peer IP MUST fail closed even with localhost Host header.
        let local_policy = sample_policy(&[], None);
        let mut h_loc = HeaderMap::new();
        h_loc.insert(header::HOST, HeaderValue::from_str("127.0.0.1:8021").map_err(|e| e.to_string())?);
        let ext_ip: IpAddr = "203.0.113.5".parse().map_err(|e: std::net::AddrParseError| e.to_string())?;
        assert_eq!(
            check_trusted_host_with_peer(&h_loc, &Method::GET, "/v1/installations", &local_policy, Some(ext_ip)),
            HostCheckOutcome::UntrustedHost
        );
        // Local mode with real socket peer and missing Host MUST fail closed.
        let loop_ip: IpAddr = "127.0.0.1".parse().map_err(|e: std::net::AddrParseError| e.to_string())?;
        assert_eq!(
            check_trusted_host_with_peer(&HeaderMap::new(), &Method::GET, "/v1/installations", &local_policy, Some(loop_ip)),
            HostCheckOutcome::UntrustedHost
        );
        Ok(())
    }

    #[tokio::test]
    async fn metrics_bearer_allowed_in_remote_mode_and_scope_matcher_handles_uri_and_short_form() -> Result<(), String> {
        let mut policy = sample_policy(&["hub.example.com"], Some("https://hub.example.com"));
        policy.tenant_id = Some(String::from("t-1"));
        policy.audience = Some(String::from("app-1"));
        let auth = OperatorAuthenticator::new(crate::auth::AuthMode::FailClosedUnconfigured);
        let mut h = HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str("Bearer test-metrics-token").map_err(|e| e.to_string())?,
        );
        let res = enforce_hub_remote_auth_principal(&auth, &policy, &h, &Method::GET, "/metrics", false).await;
        assert!(res.is_ok());
        assert!(res.map_err(|e| e.1)?.is_none());

        let scopes: BTreeSet<String> = [String::from("Hub.Access")].into_iter().collect();
        assert!(scope_claim_matches(&scopes, "api://app-1/Hub.Access"));
        assert!(scope_claim_matches(&scopes, "hub.access"));
        assert!(!scope_claim_matches(&scopes, "Other.Scope"));
        let foreign: BTreeSet<String> =
            [String::from("api://other-app/Hub.Access")].into_iter().collect();
        assert!(!scope_claim_matches(&foreign, "api://app-1/Hub.Access"));
        assert!(!scope_claim_matches(&foreign, "Hub.Access"));
        assert!(scope_claim_matches(&foreign, "API://other-app/hub.access"));
        assert_eq!(
            classify_lifecycle_agent_route(&Method::GET, "/v1/installations/console1/commands/active"),
            Some(Some("console1"))
        );
        assert_eq!(
            classify_lifecycle_agent_route(&Method::POST, "/v1/installations/console1/commands"),
            None
        );
        Ok(())
    }

    #[test]
    fn people_come_from_the_variable_first_and_the_configuration_otherwise() {
        let config = json!({"operator_ids": ["Op-1"], "viewer_ids": [" View-1 ", "", 7]});
        assert_eq!(principal_list("", Some(&config), "viewer_ids"), [String::from("view-1")].into());
        assert_eq!(principal_list("A, b,", Some(&config), "viewer_ids"), [String::from("a"), String::from("b")].into());
        assert!(principal_list("", Some(&json!({"operator_ids": ["op"]})), "viewer_ids").is_empty());
        assert!(principal_list("", None, "operator_ids").is_empty());
    }

    #[test]
    fn release_viewers_read_but_never_change_the_release_hub() {
        let person = |subject: &str, name: &str| VerifiedHubPrincipal {
            subject_id: String::from(subject),
            principal_kind: OperatorPrincipalKind::Human,
            username: Some(String::from(name)),
            authorized_party: None,
            app_roles: BTreeSet::new(),
            scopes: [String::from("Hub.Access")].into(),
            groups: BTreeSet::new(),
            // Even a mapped approver role does not lift the explicit view-only listing.
            rbac_roles: [crate::auth::OperatorRole::Approver].into(),
            authenticated_via_credential: true,
        };
        let mut policy = sample_policy(&["hub.example.com"], Some("https://hub.example.com"));
        policy.operator_scope = Some(String::from("Hub.Access"));
        policy.operator_ids = [String::from("operator-oid"), String::from("both-oid")].into();
        policy.viewer_ids = [String::from("viewer-oid"), String::from("named@example.com"), String::from("both-oid")].into();
        let check = |policy: &HubRemotePolicy, id: VerifiedHubPrincipal, method: Method, path: &str, release: bool| {
            authorize_hub_principal(id, policy, &method, path, release).err().map(|e| e.1)
        };
        let viewer = || person("VIEWER-OID", "viewer@example.com");

        assert_eq!(check(&policy, viewer(), Method::GET, "/v1/catalog", true), None);
        assert_eq!(check(&policy, viewer(), Method::HEAD, "/v1/catalog/export", true), None);
        let digest = format!("sha256:{}", "a".repeat(64));
        assert!(is_image_signature_path(&format!("/v1/catalog/image-signatures/fdai-console-v1/{digest}")));
        for path in ["fdai-console-v1", "../fdai-console-v1/sha256:aa", "a/b/c", &format!("a%2fb/{digest}"), &format!("a/{digest}/x")] {
            assert!(!is_image_signature_path(&format!("/v1/catalog/image-signatures/{path}")), "{path}");
        }
        assert_eq!(check(&policy, person("other", "Named@Example.com"), Method::GET, "/v1/catalog", true), None);
        for (method, path) in [
            (Method::POST, "/v1/releases/1.0.0/publish"),
            (Method::POST, "/v1/releases/1.0.0/recall"),
            (Method::POST, "/v1/capabilities/x/recall"),
            (Method::POST, "/v1/catalog/renew"),
            (Method::POST, "/v1/stencil-grants"),
            (Method::POST, "/v1/customer-installations"),
            (Method::POST, "/v1/stencils/compose"),
            (Method::PUT, "/v2/fdai/console-v1/manifests/1.0.0"),
            (Method::DELETE, "/v1/anything"),
        ] {
            assert_eq!(check(&policy, viewer(), method, path, true).as_deref(), Some("viewer_read_only"), "{path}");
        }

        // An operator in both lists keeps full access, and an unlisted person still gets nothing.
        assert_eq!(check(&policy, person("both-oid", "b@example.com"), Method::POST, "/v1/catalog/renew", true), None);
        assert_eq!(
            check(&policy, person("stranger", "s@example.com"), Method::GET, "/v1/catalog", true).as_deref(),
            Some("operator_not_allowlisted")
        );
        // The list opens nothing on the Lifecycle Hub.
        assert_eq!(
            check(&policy, viewer(), Method::GET, "/v1/installations", false).as_deref(),
            Some("operator_not_allowlisted")
        );
        // A viewer stays a viewer when the operator list is open to every tenant user.
        policy.operator_ids.clear();
        assert_eq!(check(&policy, viewer(), Method::POST, "/v1/catalog/renew", true).as_deref(), Some("viewer_read_only"));
        // The listing does not replace the Hub scope.
        let mut unscoped = viewer();
        unscoped.scopes.clear();
        unscoped.rbac_roles.clear();
        assert_eq!(
            check(&policy, unscoped, Method::GET, "/v1/catalog", true).as_deref(),
            Some("operator_scope_or_role_required")
        );
    }

    #[test]
    fn authorize_hub_principal_fails_closed_on_empty_agent_bindings_and_unauthorized_humans() {
        let mut policy = sample_policy(&["hub.example.com"], Some("https://hub.example.com"));
        policy.service_id = String::from("hub");

        let agent = VerifiedHubPrincipal {
            subject_id: String::from("agent-oid-1"),
            principal_kind: OperatorPrincipalKind::Workload,
            username: None,
            authorized_party: Some(String::from("app-1")),
            app_roles: [String::from("Agent.Access")].into_iter().collect(),
            scopes: BTreeSet::new(),
            groups: BTreeSet::new(),
            rbac_roles: BTreeSet::new(),
            authenticated_via_credential: true,
        };
        let err = authorize_hub_principal(
            agent.clone(),
            &policy,
            &Method::GET,
            "/v1/installations/inst-1/plan",
            false,
        )
        .err();
        assert_eq!(err.map(|e| e.1), Some(String::from("agent_bindings_not_configured")));

        policy.agent_bindings.insert(
            String::from("inst-1"),
            [String::from("agent-oid-1")].into_iter().collect(),
        );
        assert!(authorize_hub_principal(
            agent,
            &policy,
            &Method::GET,
            "/v1/installations/inst-1/plan",
            false,
        )
        .is_ok());

        let bare_human = VerifiedHubPrincipal {
            subject_id: String::from("human-oid-1"),
            principal_kind: OperatorPrincipalKind::Human,
            username: Some(String::from("rando@tenant.com")),
            authorized_party: Some(String::from("spa-1")),
            app_roles: BTreeSet::new(),
            scopes: BTreeSet::new(),
            groups: BTreeSet::new(),
            rbac_roles: BTreeSet::new(),
            authenticated_via_credential: true,
        };
        let err = authorize_hub_principal(
            bare_human.clone(),
            &policy,
            &Method::GET,
            "/v1/installations",
            false,
        )
        .err();
        assert_eq!(err.map(|e| e.1), Some(String::from("operator_authorization_required")));

        let mut scoped_policy = policy.clone();
        scoped_policy.operator_scope = Some(String::from("Hub.Access"));
        let err2 = authorize_hub_principal(
            bare_human.clone(),
            &scoped_policy,
            &Method::GET,
            "/v1/installations",
            false,
        )
        .err();
        assert_eq!(err2.map(|e| e.1), Some(String::from("operator_scope_or_role_required")));

        let mut scoped_human = bare_human.clone();
        scoped_human.scopes.insert(String::from("Hub.Access"));
        assert!(authorize_hub_principal(
            scoped_human,
            &scoped_policy,
            &Method::GET,
            "/v1/installations",
            false,
        )
        .is_ok());

        let mut rbac_human = bare_human;
        rbac_human.rbac_roles.insert(crate::auth::OperatorRole::Approver);
        assert!(authorize_hub_principal(
            rbac_human,
            &scoped_policy,
            &Method::GET,
            "/v1/installations",
            false,
        )
        .is_ok());
    }

    #[test]
    fn pg_ledger_rejects_invalid_dsn_and_builds_atomic_cas_sql() -> Result<(), String> {
        assert!(HubPgLedger::from_dsn("hub", "definitely not a dsn").is_err());
        let ledger = HubPgLedger::from_dsn("hub", "postgres://u:p@127.0.0.1:5432/db")?;
        let plain = ledger.build_cas_sql(4, 5, "{}", &[]);
        assert!(plain.contains("WHERE fdai_lifecycle_hub_state_ledger.revision = 4"));
        assert!(plain.contains("VALUES (1, 5, '{}', NOW())"));
        assert!(plain.contains("RETURNING revision"));
        let row = PgAuditArchiveRow {
            sequence: 7,
            record_hash: String::from("ab"),
            installation_id: String::from("inst-1"),
            action: String::from("a'b"),
            record_json: String::from("{\"x\":1}"),
        };
        let with_archive = ledger.build_cas_sql(4, 5, "{}", &[row]);
        assert!(with_archive.contains("fdai_lifecycle_hub_state_ledger_audit_archive"));
        assert!(with_archive.contains("WHERE EXISTS (SELECT 1 FROM upd)"));
        assert!(with_archive.contains("'a''b'"));
        assert_eq!(ledger.audit_archive_table(), "fdai_lifecycle_hub_state_ledger_audit_archive");
        Ok(())
    }

    #[test]
    fn storage_metrics_render_all_counters() {
        let m = HubStorageMetrics::default();
        HubStorageMetrics::incr(&m.pg_state_save_failed_total);
        HubStorageMetrics::incr(&m.state_cas_conflict_total);
        HubStorageMetrics::incr(&m.state_cas_conflict_total);
        let text = m.render_prometheus("fdai_lifecycle_hub");
        assert!(text.contains("fdai_lifecycle_hub_pg_state_save_failed_total 1\n"));
        assert!(text.contains("fdai_lifecycle_hub_state_cas_conflict_total 2\n"));
        assert!(text.contains("fdai_lifecycle_hub_hydration_failures_total 0\n"));
    }
}
