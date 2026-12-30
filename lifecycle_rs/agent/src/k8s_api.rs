// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Native in-cluster Kubernetes API executor (no `kubectl` binary required).
//!
//! Authenticates with the projected ServiceAccount token (re-read per request so rotated tokens
//! are honored) and trusts only the ServiceAccount `ca.crt`. Operations: Deployment GET/LIST,
//! strategic-merge PATCH of container image/env (with `?dryRun=All` for admission dry-run),
//! server-side apply of the staged entitlement Secret, and rollout-status polling on
//! `observedGeneration`/`updatedReplicas`/`availableReplicas`.

use crate::executor::{
    allowed_stencil_env_of, component_k8s_names, deployment_container, deployment_converged,
    extract_carrier_b64, format_pinned_image_ref, ready_rollback_deployment, run_schema_expand,
    stencil_env_issues, topology_from_deployment_list, BoxFuture, ObservedWorkloadHealth,
    RuntimeTopologySnapshot, WorkloadExecutor,
};
use crate::plan_verifier::{
    is_valid_component_slug, is_valid_k8s_namespace, is_valid_sha256_digest,
    validate_stencil_env_map, SignedUpgradePlan, ALLOWED_STENCIL_ENV_KEYS,
};
use fdai_http_runtime::axum::body::Bytes;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use fdai_http_runtime::hyper_util::client::legacy::connect::HttpConnector;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const SERVICE_ACCOUNT_DIR: &str = "/var/run/secrets/kubernetes.io/serviceaccount";
const MAX_K8S_BODY_BYTES: usize = 8 * 1024 * 1024;
const FIELD_MANAGER: &str = "fdai-lifecycle-agent";
const STAGED_ENTITLEMENT_SECRET: &str = "fdai-staged-entitlement";
const CARRIER_ENV_KEY: &str = "FDAI_RUNTIME_ENTITLEMENT_CARRIER";

type K8sHttpClient = Client<HttpsConnector<HttpConnector>, Full<Bytes>>;

#[derive(Clone, Debug)]
enum TokenSource {
    File(PathBuf),
    Static(String),
    None,
}

/// Minimal Kubernetes REST client bound to one API server.
#[derive(Clone)]
pub struct K8sApiClient {
    base_url: String,
    token: TokenSource,
    http: K8sHttpClient,
}

impl std::fmt::Debug for K8sApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("K8sApiClient").field("base_url", &self.base_url).finish_non_exhaustive()
    }
}

fn build_tls_client(ca_pem: &[u8]) -> Result<K8sHttpClient, String> {
    use rustls::pki_types::pem::PemObject as _;
    use rustls::pki_types::CertificateDer;
    let mut roots = rustls::RootCertStore::empty();
    for cert in CertificateDer::pem_slice_iter(ca_pem) {
        let cert = cert.map_err(|e| format!("invalid ServiceAccount ca.crt PEM: {e}"))?;
        roots
            .add(cert)
            .map_err(|e| format!("invalid ServiceAccount CA certificate: {e}"))?;
    }
    if roots.is_empty() {
        return Err(String::from("ServiceAccount ca.crt contains no certificates"));
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("failed to configure TLS for Kubernetes API: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let https = HttpsConnectorBuilder::new()
        .with_tls_config(config)
        .https_only()
        .enable_http1()
        .build();
    Ok(Client::builder(TokioExecutor::new()).build(https))
}

impl K8sApiClient {
    /// In-cluster configuration from `KUBERNETES_SERVICE_HOST/PORT` + ServiceAccount files.
    pub fn in_cluster() -> Result<Self, String> {
        Self::in_cluster_from(
            std::env::var("KUBERNETES_SERVICE_HOST").ok().as_deref(),
            std::env::var("KUBERNETES_SERVICE_PORT").ok().as_deref(),
            Path::new(SERVICE_ACCOUNT_DIR),
        )
    }

    pub fn in_cluster_from(host: Option<&str>, port: Option<&str>, sa_dir: &Path) -> Result<Self, String> {
        let host = host.map(str::trim).filter(|h| !h.is_empty()).ok_or_else(|| {
            String::from(
                "KUBERNETES_SERVICE_HOST is not set: the k8s runtime must run in-cluster \
                 (or set FDAI_AGENT_KUBECTL_BIN to use an explicit kubectl fallback)",
            )
        })?;
        let port = port.map(str::trim).filter(|p| !p.is_empty()).unwrap_or("443");
        if port.parse::<u16>().is_err() {
            return Err(format!("invalid KUBERNETES_SERVICE_PORT '{port}'"));
        }
        if host.bytes().any(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))) {
            return Err(format!("invalid KUBERNETES_SERVICE_HOST '{host}'"));
        }
        let host_part = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
        let token_path = sa_dir.join("token");
        if !token_path.is_file() {
            return Err(format!("ServiceAccount token not found at {}", token_path.display()));
        }
        let ca_path = sa_dir.join("ca.crt");
        let ca = std::fs::read(&ca_path)
            .map_err(|e| format!("failed to read ServiceAccount CA {}: {e}", ca_path.display()))?;
        Ok(Self {
            base_url: format!("https://{host_part}:{port}"),
            token: TokenSource::File(token_path),
            http: build_tls_client(&ca)?,
        })
    }

    /// Explicit API endpoint (e.g. `kubectl proxy` on loopback, or a test server). Plain
    /// `http://` is only permitted on loopback.
    pub fn with_base_url(base_url: &str, bearer_token: Option<String>) -> Result<Self, String> {
        let base = base_url.trim().trim_end_matches('/');
        let loopback = ["http://127.0.0.1", "http://localhost", "http://[::1]"]
            .iter()
            .any(|p| base.starts_with(p));
        if !(base.starts_with("https://") || loopback) {
            return Err(format!("Kubernetes API base URL must be https:// or loopback http:// (got {base})"));
        }
        let https = HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_or_http()
            .enable_http1()
            .build();
        Ok(Self {
            base_url: base.to_string(),
            token: bearer_token.map_or(TokenSource::None, TokenSource::Static),
            http: Client::builder(TokioExecutor::new()).build(https),
        })
    }

    fn bearer(&self) -> Result<Option<String>, String> {
        let raw = match &self.token {
            TokenSource::None => return Ok(None),
            TokenSource::Static(t) => t.clone(),
            TokenSource::File(p) => std::fs::read_to_string(p)
                .map_err(|e| format!("failed to read ServiceAccount token {}: {e}", p.display()))?,
        };
        let tok = raw.trim().to_string();
        if tok.is_empty() || tok.bytes().any(|b| b < 0x21 || b == 0x7f) {
            return Err(String::from("ServiceAccount token is empty or malformed"));
        }
        Ok(Some(tok))
    }

    /// Issues one API request returning `(status, json)`; non-JSON bodies map to `Value::Null`.
    pub async fn request(
        &self,
        method: &str,
        path_and_query: &str,
        content_type: Option<&str>,
        body: Option<Vec<u8>>,
        timeout: Duration,
    ) -> Result<(u16, Value), String> {
        let url = format!("{}{path_and_query}", self.base_url);
        let mut builder = HyperRequest::builder()
            .method(method)
            .uri(&url)
            .header("accept", "application/json")
            .header("user-agent", "fdai-lifecycle-agent");
        if let Some(ct) = content_type {
            builder = builder.header("content-type", ct);
        }
        if let Some(tok) = self.bearer()? {
            builder = builder.header("authorization", format!("Bearer {tok}"));
        }
        let req = builder
            .body(Full::new(Bytes::from(body.unwrap_or_default())))
            .map_err(|e| format!("failed to build Kubernetes API request: {e}"))?;
        let resp = tokio::time::timeout(timeout, self.http.request(req))
            .await
            .map_err(|_| format!("Kubernetes API {method} {path_and_query} timed out"))?
            .map_err(|e| format!("Kubernetes API {method} {path_and_query} failed: {e}"))?;
        let status = resp.status().as_u16();
        let bytes = Limited::new(resp.into_body(), MAX_K8S_BODY_BYTES)
            .collect()
            .await
            .map_err(|e| format!("failed to read Kubernetes API response: {e}"))?
            .to_bytes();
        let doc = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Ok((status, doc))
    }

    async fn expect_ok(
        &self,
        method: &str,
        path_and_query: &str,
        content_type: Option<&str>,
        body: Option<Value>,
    ) -> Result<Value, String> {
        let bytes = body
            .map(|b| serde_json::to_vec(&b).map_err(|e| format!("failed to encode Kubernetes request: {e}")))
            .transpose()?;
        let (status, doc) = self
            .request(method, path_and_query, content_type, bytes, Duration::from_secs(30))
            .await?;
        if (200..300).contains(&status) {
            return Ok(doc);
        }
        let msg = doc.get("message").and_then(Value::as_str).unwrap_or("unexpected status");
        let reason = doc.get("reason").and_then(Value::as_str).unwrap_or("");
        Err(format!("Kubernetes API {method} {path_and_query} returned HTTP {status} {reason}: {msg}"))
    }
}

#[must_use]
pub fn deployment_path(namespace: &str, name: &str) -> String {
    format!("/apis/apps/v1/namespaces/{namespace}/deployments/{name}")
}

/// Strategic-merge patch targeting exactly one named container's image.
#[must_use]
pub fn image_patch_body(container: &str, image: &str) -> Value {
    json!({"spec": {"template": {"spec": {"containers": [{"name": container, "image": image}]}}}})
}

/// Strategic-merge patch setting (`Some`) or deleting (`None`) env entries on one container.
#[must_use]
pub fn env_patch_body(container: &str, entries: &[(String, Option<Value>)]) -> Value {
    let env: Vec<Value> = entries
        .iter()
        .map(|(name, val)| match val {
            Some(Value::String(v)) => json!({"name": name, "value": v, "valueFrom": null}),
            Some(value_from) => json!({"name": name, "valueFrom": value_from, "value": null}),
            None => json!({"name": name, "$patch": "delete"}),
        })
        .collect();
    json!({"spec": {"template": {"spec": {"containers": [{"name": container, "env": env}]}}}})
}

fn container_names(doc: &Value) -> Vec<String> {
    doc.pointer("/spec/template/spec/containers")
        .and_then(Value::as_array)
        .map(|cs| {
            cs.iter()
                .filter_map(|c| c.get("name").and_then(Value::as_str).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn has_progress_deadline_exceeded(doc: &Value) -> bool {
    doc.pointer("/status/conditions")
        .and_then(Value::as_array)
        .is_some_and(|conds| {
            conds.iter().any(|c| {
                c.get("type").and_then(Value::as_str) == Some("Progressing")
                    && c.get("reason").and_then(Value::as_str) == Some("ProgressDeadlineExceeded")
            })
        })
}

/// Native executor implementing the full Lifecycle Agent k8s workload contract.
#[derive(Clone, Debug)]
pub struct K8sApiExecutor {
    pub client: K8sApiClient,
    pub schema_expand_bin: Option<String>,
    pub rollout_poll_interval: Duration,
}

impl K8sApiExecutor {
    #[must_use]
    pub fn new(client: K8sApiClient, schema_expand_bin: Option<String>) -> Self {
        Self {
            client,
            schema_expand_bin,
            rollout_poll_interval: Duration::from_secs(2),
        }
    }

    pub async fn get_deployment(&self, namespace: &str, name: &str) -> Result<Value, String> {
        self.client
            .expect_ok("GET", &deployment_path(namespace, name), None, None)
            .await
    }

    /// Fails closed when the named container is missing (a strategic merge would otherwise
    /// silently append a brand-new container to the pod template).
    async fn require_container(&self, namespace: &str, deploy: &str, container: &str) -> Result<Value, String> {
        let doc = self.get_deployment(namespace, deploy).await?;
        if !container_names(&doc).iter().any(|n| n == container) {
            return Err(format!("deployment/{deploy} has no container named '{container}'"));
        }
        Ok(doc)
    }

    async fn patch_deployment(&self, namespace: &str, deploy: &str, body: Value, dry_run: bool) -> Result<Value, String> {
        let mut path = format!("{}?fieldManager={FIELD_MANAGER}", deployment_path(namespace, deploy));
        if dry_run {
            path.push_str("&dryRun=All");
        }
        self.client
            .expect_ok("PATCH", &path, Some("application/strategic-merge-patch+json"), Some(body))
            .await
    }

    /// Polls until the Deployment has observed its latest generation and every replica is
    /// updated and available (equivalent to `kubectl rollout status`).
    pub async fn wait_for_rollout(&self, namespace: &str, deploy: &str, timeout_secs: u64) -> Result<Value, String> {
        let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
        loop {
            let doc = self.get_deployment(namespace, deploy).await?;
            if deployment_converged(&doc) {
                return Ok(doc);
            }
            if has_progress_deadline_exceeded(&doc) {
                return Err(format!("deployment/{deploy} exceeded its progress deadline"));
            }
            if Instant::now() >= deadline {
                let avail = doc.pointer("/status/availableReplicas").and_then(Value::as_u64).unwrap_or(0);
                let want = doc.pointer("/spec/replicas").and_then(Value::as_u64).unwrap_or(1);
                return Err(format!(
                    "deployment/{deploy} rollout did not converge within {timeout_secs}s (available={avail}/{want})"
                ));
            }
            tokio::time::sleep(self.rollout_poll_interval).await;
        }
    }

    async fn set_image(&self, namespace: &str, comp: &str, image: &str, dry_run: bool) -> Result<(), String> {
        let (deploy, container) = component_k8s_names(comp);
        self.require_container(namespace, &deploy, &container).await?;
        self.patch_deployment(namespace, &deploy, image_patch_body(&container, image), dry_run)
            .await
            .map(|_| ())
    }

    async fn stage_entitlement_secret(&self, namespace: &str, carrier_b64: &str) -> Result<(), String> {
        let secret = json!({
            "apiVersion": "v1",
            "kind": "Secret",
            "metadata": {"name": STAGED_ENTITLEMENT_SECRET, "namespace": namespace},
            "type": "Opaque",
            "stringData": {CARRIER_ENV_KEY: carrier_b64},
        });
        let path = format!(
            "/api/v1/namespaces/{namespace}/secrets/{STAGED_ENTITLEMENT_SECRET}?fieldManager={FIELD_MANAGER}&force=true"
        );
        self.client
            .expect_ok("PATCH", &path, Some("application/apply-patch+yaml"), Some(secret))
            .await
            .map(|_| ())
    }

    async fn patch_env(&self, namespace: &str, component: &str, entries: &[(String, Option<Value>)], timeout_secs: u64) -> Result<Value, String> {
        let (deploy, container) = component_k8s_names(component);
        self.require_container(namespace, &deploy, &container).await?;
        self.patch_deployment(namespace, &deploy, env_patch_body(&container, entries), false)
            .await?;
        self.wait_for_rollout(namespace, &deploy, timeout_secs.max(10)).await
    }
}

fn validate_targets(namespace: &str, target_images: &BTreeMap<String, String>) -> Result<(), String> {
    if !is_valid_k8s_namespace(namespace) {
        return Err(format!("invalid namespace '{namespace}'"));
    }
    for (comp, dg) in target_images {
        if !is_valid_component_slug(comp) || !is_valid_sha256_digest(dg) {
            return Err(format!("invalid target image entry '{comp}' -> '{dg}'"));
        }
    }
    Ok(())
}

fn validate_registry_prefix(prefix: &str) -> Result<(), String> {
    let trimmed = prefix.trim();
    if trimmed.len() > 256
        || trimmed.contains("://")
        || trimmed
            .bytes()
            .any(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/' | b':')))
    {
        return Err(format!("invalid registry prefix '{trimmed}'"));
    }
    Ok(())
}

impl WorkloadExecutor for K8sApiExecutor {
    fn snapshot_current_images<'a>(
        &'a self,
        namespace: &'a str,
        components: &'a [String],
    ) -> BoxFuture<'a, Result<BTreeMap<String, String>, String>> {
        Box::pin(async move {
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            let mut snapshot = BTreeMap::new();
            for comp in components {
                if !is_valid_component_slug(comp) {
                    return Err(format!("invalid component slug '{comp}'"));
                }
                let (deploy, container) = component_k8s_names(comp);
                let doc = self.require_container(namespace, &deploy, &container).await?;
                let image = deployment_container(&doc, &container)
                    .and_then(|c| c.get("image"))
                    .and_then(Value::as_str)
                    .filter(|i| !i.trim().is_empty())
                    .ok_or_else(|| format!("empty current image for deployment/{deploy}"))?;
                snapshot.insert(comp.clone(), image.to_string());
            }
            Ok(snapshot)
        })
    }

    fn dry_run_upgrade<'a>(
        &'a self,
        namespace: &'a str,
        registry_prefix: &'a str,
        target_images: &'a BTreeMap<String, String>,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            validate_targets(namespace, target_images)?;
            validate_registry_prefix(registry_prefix)?;
            for (comp, dg) in target_images {
                let pinned = format_pinned_image_ref(registry_prefix, comp, dg);
                self.set_image(namespace, comp, &pinned, true).await?;
            }
            Ok(format!("server dry-run passed for {} workload(s)", target_images.len()))
        })
    }

    fn apply_schema_expand<'a>(
        &'a self,
        plan: &'a SignedUpgradePlan,
        migrator_image: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<u64>, String>> {
        Box::pin(run_schema_expand(self.schema_expand_bin.as_deref(), plan, migrator_image))
    }

    fn apply_upgrade<'a>(
        &'a self,
        namespace: &'a str,
        registry_prefix: &'a str,
        target_images: &'a BTreeMap<String, String>,
        _timeout_secs: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            validate_targets(namespace, target_images)?;
            validate_registry_prefix(registry_prefix)?;
            for (comp, dg) in target_images {
                let pinned = format_pinned_image_ref(registry_prefix, comp, dg);
                self.set_image(namespace, comp, &pinned, false).await?;
            }
            Ok(format!("dispatched digest-pinned image update for {} workload(s)", target_images.len()))
        })
    }

    fn observe_health<'a>(
        &'a self,
        namespace: &'a str,
        target_images: &'a BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        Box::pin(async move {
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            let mut observed = BTreeMap::new();
            let mut mismatches = Vec::new();
            for (comp, expected_digest) in target_images {
                let (deploy, container) = component_k8s_names(comp);
                match self.wait_for_rollout(namespace, &deploy, timeout_secs.max(10)).await {
                    Err(err) => mismatches.push(format!("{deploy}: {err}")),
                    Ok(doc) => {
                        let live = deployment_container(&doc, &container)
                            .and_then(|c| c.get("image"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if !live.ends_with(expected_digest.as_str()) {
                            mismatches.push(format!("{deploy} live image '{live}' != expected '{expected_digest}'"));
                        }
                        observed.insert(comp.clone(), live);
                    }
                }
            }
            let healthy = mismatches.is_empty();
            Ok(ObservedWorkloadHealth {
                healthy,
                summary: if healthy {
                    format!("independently verified {} workload(s) ready with exact target digests", observed.len())
                } else {
                    format!("independent observation failed: {}", mismatches.join("; "))
                },
                observed_images: observed,
            })
        })
    }

    fn rollback<'a>(
        &'a self,
        namespace: &'a str,
        previous_images: &'a BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        Box::pin(async move {
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            let mut observed = BTreeMap::new();
            let mut issues = Vec::new();
            for (comp, prev_ref) in previous_images {
                let (deploy, container) = component_k8s_names(comp);
                if let Err(err) = self.set_image(namespace, comp, prev_ref, false).await {
                    issues.push(format!("{deploy}: {err}"));
                    continue;
                }
                match self.wait_for_rollout(namespace, &deploy, timeout_secs.max(10)).await {
                    Ok(doc) if ready_rollback_deployment(&doc, &container, prev_ref) => {
                        observed.insert(comp.clone(), prev_ref.clone());
                    }
                    Ok(_) => issues.push(format!("{deploy}: rollback image or ready generation does not match")),
                    Err(err) => issues.push(format!("{deploy}: {err}")),
                }
            }
            let healthy = issues.is_empty();
            Ok(ObservedWorkloadHealth {
                healthy,
                observed_images: observed,
                summary: if healthy {
                    format!("rolled back and verified {} workload(s)", previous_images.len())
                } else {
                    format!("rollback incomplete: {}", issues.join("; "))
                },
            })
        })
    }

    fn snapshot_current_stencil_env<'a>(
        &'a self,
        namespace: &'a str,
    ) -> BoxFuture<'a, Result<BTreeMap<String, String>, String>> {
        Box::pin(async move {
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            let (deploy, container) = component_k8s_names("console-v1");
            let doc = self.get_deployment(namespace, &deploy).await?;
            Ok(allowed_stencil_env_of(&doc, &container))
        })
    }

    fn apply_stencil_env<'a>(
        &'a self,
        namespace: &'a str,
        target_stencil_env: &'a BTreeMap<String, String>,
        entitlement_carrier_handoff: Option<&'a Value>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            validate_stencil_env_map(target_stencil_env, None).map_err(|r| r.detail)?;
            let mut staged_core = false;
            if let Some(carrier_b64) = extract_carrier_b64(entitlement_carrier_handoff)? {
                self.stage_entitlement_secret(namespace, &carrier_b64).await?;
                let entries = vec![
                    (
                        String::from(CARRIER_ENV_KEY),
                        Some(json!({"secretKeyRef": {"name": STAGED_ENTITLEMENT_SECRET, "key": CARRIER_ENV_KEY}})),
                    ),
                    (
                        String::from("FDAI_ACCEPTED_INSTALLATION_ENTITLEMENT_SOURCE"),
                        Some(json!("carrier")),
                    ),
                ];
                self.patch_env(namespace, "core-control-plane", &entries, timeout_secs).await?;
                staged_core = true;
            }
            let entries: Vec<(String, Option<Value>)> = target_stencil_env
                .iter()
                .map(|(k, v)| (k.clone(), (!v.is_empty()).then(|| json!(v))))
                .collect();
            for component in ["console-v1", "operator-service"] {
                self.patch_env(namespace, component, &entries, timeout_secs).await?;
            }
            Ok(format!(
                "applied {} stencil env key(s) on console-v1 & operator-service (core_carrier_staged={staged_core})",
                target_stencil_env.len()
            ))
        })
    }

    fn observe_stencil_env<'a>(
        &'a self,
        namespace: &'a str,
        target_edition: &'a str,
        target_stencil_env: &'a BTreeMap<String, String>,
        _timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        Box::pin(async move {
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            let mut issues = Vec::new();
            for component in ["console-v1", "operator-service"] {
                let (deploy, container) = component_k8s_names(component);
                let doc = self.get_deployment(namespace, &deploy).await?;
                issues.extend(stencil_env_issues(&doc, &deploy, &container, target_edition, target_stencil_env));
            }
            let healthy = issues.is_empty();
            Ok(ObservedWorkloadHealth {
                healthy,
                observed_images: BTreeMap::new(),
                summary: if healthy {
                    format!("deployments fdai-console-v1 & fdai-operator-service converged at edition '{target_edition}'")
                } else {
                    issues.join("; ")
                },
            })
        })
    }

    fn rollback_stencil_env<'a>(
        &'a self,
        namespace: &'a str,
        previous_stencil_env: &'a BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        Box::pin(async move {
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            let entries: Vec<(String, Option<Value>)> = ALLOWED_STENCIL_ENV_KEYS
                .iter()
                .map(|key| {
                    let restored = previous_stencil_env.get(*key).filter(|v| !v.is_empty()).map(|v| json!(v));
                    ((*key).to_string(), restored)
                })
                .collect();
            for component in ["console-v1", "operator-service"] {
                self.patch_env(namespace, component, &entries, timeout_secs).await?;
            }
            Ok(ObservedWorkloadHealth {
                healthy: true,
                observed_images: BTreeMap::new(),
                summary: String::from("rolled back stencil env on fdai-console-v1 & fdai-operator-service"),
            })
        })
    }

    fn observe_runtime_topology<'a>(
        &'a self,
        namespace: &'a str,
    ) -> BoxFuture<'a, Result<RuntimeTopologySnapshot, String>> {
        Box::pin(async move {
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            let path = format!("/apis/apps/v1/namespaces/{namespace}/deployments");
            let doc = self.client.expect_ok("GET", &path, None, None).await?;
            Ok(topology_from_deployment_list(&doc))
        })
    }
}

#[cfg(test)]
#[path = "k8s_api_tests.rs"]
mod tests;
