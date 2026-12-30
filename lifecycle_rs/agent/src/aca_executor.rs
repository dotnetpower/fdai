// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Azure Container Apps (ACA) `WorkloadExecutor` using Azure ARM REST API.
//!
//! Enforces FDAI's seven safeguards without shelling out to `az` CLI:
//! - Deterministic dependency rollout order (`core-control-plane` -> `operator-service` -> `console-v1`)
//! - Strict local app allowlist (`component_apps`) and digest-pinned image references (`@sha256:...`)
//! - Pre-mutation snapshot + dry-run ARM & registry boundary verification
//! - Template-scoped ARM PATCH that preserves secrets, ingress, custom domains, Easy Auth, and scale
//! - Independent ARM readback + `/healthz` + `/readyz` + fail-closed Easy Auth boundary observation
//! - Automatic reverse-order rollback with independent post-rollback health verification

use crate::azure_auth::{AzureTokenProvider, ARM_RESOURCE_URI};
use crate::executor::{
    extract_carrier_b64, format_pinned_image_ref, BoxFuture, ObservedWorkloadHealth,
    RuntimeTopologySnapshot, WorkloadExecutor,
};
use crate::plan_verifier::{
    is_valid_component_slug, is_valid_sha256_digest, validate_stencil_env_map, SignedUpgradePlan,
    ALLOWED_STENCIL_ENV_KEYS,
};
use fdai_http_runtime::axum::body::Bytes;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::ServiceHttpConnector;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::process::Command;

#[path = "aca_migration.rs"]
mod migration;

const MAX_ARM_BODY_BYTES: usize = 1024 * 1024;
const MAX_PROBE_BODY_BYTES: usize = 64 * 1024;
const DEFAULT_ARM_BASE_URL: &str = "https://management.azure.com";
const DEFAULT_ACA_API_VERSION: &str = "2024-03-01";
const ROLLOUT_PRIORITY: [&str; 3] = [
    "core-control-plane",
    "operator-service",
    "console-v1",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcaAppTarget {
    pub app_name: String,
    pub container_name: String,
    pub health_url: Option<String>,
    pub require_auth_boundary: bool,
}

#[derive(Clone, Debug)]
pub struct AcaTargetConfig {
    pub subscription_id: String,
    pub resource_group: String,
    pub component_apps: BTreeMap<String, AcaAppTarget>,
    pub arm_base_url: String,
    pub api_version: String,
    pub schema_expand_bin: Option<String>,
    /// The app that runs this agent. Without it the agent keeps its version.
    pub agent_app: Option<String>,
    pub poll_ready_interval_ms: u64,
}

impl AcaTargetConfig {
    pub fn validate(&self) -> Result<(), String> {
        if !is_valid_azure_uuid(&self.subscription_id) {
            return Err(format!("invalid Azure subscription id '{}'", self.subscription_id));
        }
        if !is_valid_azure_rg(&self.resource_group) {
            return Err(format!("invalid Azure resource group '{}'", self.resource_group));
        }
        if self.component_apps.is_empty() {
            return Err(String::from("ACA target configuration must map at least one component"));
        }
        let base = self.arm_base_url.trim().trim_end_matches('/');
        if !fdai_contracts::loopback::is_https_or_loopback_http_url(base) {
            return Err(format!("ARM base URL must use https:// or loopback (got '{base}')"));
        }
        for (comp, app) in &self.component_apps {
            if !is_valid_component_slug(comp) {
                return Err(format!("invalid component slug '{comp}'"));
            }
            if !is_valid_aca_name(&app.app_name) {
                return Err(format!("invalid ACA app name '{}'", app.app_name));
            }
            if !is_valid_aca_name(&app.container_name) {
                return Err(format!("invalid ACA container name '{}'", app.container_name));
            }
            if let Some(ref url) = app.health_url {
                let u = url.trim();
                // An installation with a private network reaches its Console by app name. That name exists only
                // inside the Container Apps environment.
                let own_app = self.component_apps.values().any(|a| u == format!("http://{}", a.app_name));
                if !own_app && !fdai_contracts::loopback::is_https_or_loopback_http_url(u) {
                    return Err(format!("health_url must use https:// or loopback (got '{u}')"));
                }
            }
        }
        Ok(())
    }

    /// Build default 3-service FDAI Console ACA mapping.
    #[must_use]
    pub fn default_console_stack(
        subscription_id: String,
        resource_group: String,
        console_url: Option<String>,
    ) -> Self {
        let mut apps = BTreeMap::new();
        apps.insert(
            String::from("console-v1"),
            AcaAppTarget {
                app_name: String::from("ca-fdai-console-v1"),
                container_name: String::from("ca-fdai-console-v1"),
                health_url: console_url.map(|u| u.trim().trim_end_matches('/').to_string()),
                require_auth_boundary: true,
            },
        );
        apps.insert(
            String::from("operator-service"),
            AcaAppTarget {
                app_name: String::from("ca-fdai-operator-api"),
                container_name: String::from("ca-fdai-operator-api"),
                health_url: None,
                require_auth_boundary: false,
            },
        );
        apps.insert(
            String::from("core-control-plane"),
            AcaAppTarget {
                app_name: String::from("ca-fdai-core"),
                container_name: String::from("ca-fdai-core"),
                health_url: None,
                require_auth_boundary: false,
            },
        );
        Self {
            subscription_id,
            resource_group,
            component_apps: apps,
            arm_base_url: String::from(DEFAULT_ARM_BASE_URL),
            api_version: String::from(DEFAULT_ACA_API_VERSION),
            schema_expand_bin: None,
            agent_app: None,
            poll_ready_interval_ms: 3_000,
        }
    }
}

/// Parse `--aca-app component=app_name[:container_name]` specification.
pub fn parse_aca_app_spec(raw: &str) -> Result<(String, AcaAppTarget), String> {
    let Some((comp_raw, rhs)) = raw.split_once('=') else {
        return Err(format!(
            "invalid --aca-app '{raw}' (expected component=app_name[:container_name])"
        ));
    };
    let comp = comp_raw.trim().to_string();
    if !is_valid_component_slug(&comp) {
        return Err(format!("invalid component slug '{comp}' in --aca-app"));
    }
    let (app_name, container_name) = match rhs.split_once(':') {
        Some((a, c)) => (a.trim().to_string(), c.trim().to_string()),
        None => {
            let a = rhs.trim().to_string();
            (a.clone(), a)
        }
    };
    if !is_valid_aca_name(&app_name) || !is_valid_aca_name(&container_name) {
        return Err(format!("invalid ACA app/container name in '{raw}'"));
    }
    Ok((
        comp.clone(),
        AcaAppTarget {
            app_name,
            container_name,
            health_url: None,
            require_auth_boundary: comp == "console-v1",
        },
    ))
}

fn is_valid_azure_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b[8] == b'-'
        && b[13] == b'-'
        && b[18] == b'-'
        && b[23] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, &c)| matches!(i, 8 | 13 | 18 | 23) || c.is_ascii_hexdigit())
}

fn is_valid_azure_rg(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 90
        && b[0].is_ascii_alphanumeric()
        && !s.ends_with('.')
        && !s.contains("..")
        && b.iter().all(|&c| {
            c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-' | b'(' | b')')
        })
}

fn is_valid_aca_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 63
        && b[0].is_ascii_lowercase()
        && (b[b.len() - 1].is_ascii_lowercase() || b[b.len() - 1].is_ascii_digit())
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn ordered_components(keys: impl Iterator<Item = String>, reverse: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = Vec::new();
    for k in keys {
        if ROLLOUT_PRIORITY.contains(&k.as_str()) {
            out.push(k);
        } else {
            rest.push(k);
        }
    }
    out.sort_by_key(|k| {
        ROLLOUT_PRIORITY
            .iter()
            .position(|p| p == k)
            .unwrap_or(usize::MAX)
    });
    rest.sort();
    out.extend(rest);
    if reverse {
        out.reverse();
    }
    out
}

fn extract_registry_host(image_or_prefix: &str) -> Option<String> {
    let trimmed = image_or_prefix.trim();
    let first = trimmed.split('/').next()?;
    if first.contains('.') || first.contains(':') {
        Some(first.to_ascii_lowercase())
    } else {
        None
    }
}

pub struct AcaWorkloadExecutor {
    config: AcaTargetConfig,
    token_provider: Arc<dyn AzureTokenProvider>,
    /// Pooled HTTPS client shared by every ARM call and health probe (not built per request).
    http: AcaHttpClient,
}

/// A new registry took 7 minutes to receive the images of one release (2026-12-27).
const IMPORT_TIMEOUT: Duration = Duration::from_secs(900);

type AcaHttpClient = Client<ServiceHttpConnector, Full<Bytes>>;

fn build_aca_http_client() -> AcaHttpClient {
    fdai_http_runtime::build_service_http_client(Duration::from_secs(10), 4, Duration::from_secs(90))
}

impl AcaWorkloadExecutor {
    pub fn new(
        config: AcaTargetConfig,
        token_provider: Arc<dyn AzureTokenProvider>,
    ) -> Result<Self, String> {
        config.validate()?;
        Ok(Self {
            config,
            token_provider,
            http: build_aca_http_client(),
        })
    }

    fn acr_import_arm_url(&self, acr_name: &str) -> String {
        let base = self.config.arm_base_url.trim().trim_end_matches('/');
        format!(
            "{base}/subscriptions/{}/resourceGroups/{}/providers/Microsoft.ContainerRegistry/registries/{acr_name}/importImage?api-version=2023-07-01",
            self.config.subscription_id,
            self.config.resource_group,
        )
    }

    fn app_arm_url(&self, app_name: &str) -> String {
        let base = self.config.arm_base_url.trim().trim_end_matches('/');
        format!(
            "{base}/subscriptions/{}/resourceGroups/{}/providers/Microsoft.App/containerApps/{}?api-version={}",
            self.config.subscription_id,
            self.config.resource_group,
            app_name,
            self.config.api_version,
        )
    }

    fn app_list_secrets_arm_url(&self, app_name: &str) -> String {
        let base = self.config.arm_base_url.trim().trim_end_matches('/');
        format!(
            "{base}/subscriptions/{}/resourceGroups/{}/providers/Microsoft.App/containerApps/{}/listSecrets?api-version={}",
            self.config.subscription_id,
            self.config.resource_group,
            app_name,
            self.config.api_version,
        )
    }

    async fn list_app_secrets(&self, app_name: &str) -> Result<Vec<Value>, String> {
        let url = self.app_list_secrets_arm_url(app_name);
        let (status, doc) = self.arm_request("POST", &url, None).await?;
        if status != 200 {
            let err_msg = doc
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("listSecrets rejected");
            return Err(format!(
                "ARM POST listSecrets for '{app_name}' failed (HTTP {status}): {err_msg}"
            ));
        }
        Ok(doc
            .get("value")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    async fn wait_for_app_convergence(
        &self,
        app_name: &str,
        timeout_secs: u64,
    ) -> Result<String, String> {
        let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
        let poll_interval = Duration::from_millis(self.config.poll_ready_interval_ms.max(10));
        loop {
            let live = self.fetch_app(app_name).await?;
            let prov = live
                .pointer("/properties/provisioningState")
                .and_then(Value::as_str)
                .unwrap_or("");
            let latest = live
                .pointer("/properties/latestRevisionName")
                .and_then(Value::as_str)
                .unwrap_or("");
            let ready = live
                .pointer("/properties/latestReadyRevisionName")
                .and_then(Value::as_str)
                .unwrap_or("");
            if prov == "Failed" || prov == "Canceled" {
                return Err(format!(
                    "ACA app '{app_name}' entered terminal provisioningState '{prov}'"
                ));
            }
            if prov == "Succeeded" && !ready.is_empty() && ready == latest {
                return Ok(ready.to_string());
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "ACA app '{app_name}' timed out waiting for revision convergence (prov='{prov}', latest='{latest}', ready='{ready}')"
                ));
            }
            tokio::time::sleep(poll_interval).await;
        }
    }

    async fn patch_app_stencil_env(
        &self,
        target: &AcaAppTarget,
        env_map: &BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> Result<String, String> {
        let current = self.fetch_app(&target.app_name).await?;
        let mut template = current
            .pointer("/properties/template")
            .cloned()
            .ok_or_else(|| format!("ACA app '{}' missing properties.template", target.app_name))?;
        let containers = template
            .get_mut("containers")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| format!("ACA app '{}' missing template.containers", target.app_name))?;
        let mut updated = false;
        for c in containers.iter_mut() {
            if c.get("name").and_then(Value::as_str) == Some(target.container_name.as_str()) {
                let mut env_arr = c
                    .get("env")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                env_arr.retain(|item| {
                    item.get("name")
                        .and_then(Value::as_str)
                        .is_none_or(|k| !env_map.contains_key(k))
                });
                for (k, v) in env_map {
                    if !v.is_empty() {
                        env_arr.push(json!({"name": k, "value": v}));
                    }
                }
                c["env"] = Value::Array(env_arr);
                updated = true;
                break;
            }
        }
        if !updated {
            return Err(format!(
                "ACA app '{}' does not contain container '{}'",
                target.app_name, target.container_name
            ));
        }
        let patch_body = serde_json::to_vec(&json!({ "properties": { "template": template } }))
            .map_err(|e| format!("failed to serialize ACA stencil PATCH body: {e}"))?;
        let url = self.app_arm_url(&target.app_name);
        let (status, doc) = self.arm_request("PATCH", &url, Some(patch_body)).await?;
        if !(200..300).contains(&status) {
            let err_msg = doc
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("ARM PATCH rejected");
            return Err(format!(
                "ARM PATCH stencil env '{}' failed (HTTP {status}): {err_msg}",
                target.app_name
            ));
        }
        self.wait_for_app_convergence(&target.app_name, timeout_secs)
            .await
    }

    async fn stage_entitlement_carrier_on_core(
        &self,
        carrier_b64: &str,
        timeout_secs: u64,
    ) -> Result<String, String> {
        let Some(core_target) = self.config.component_apps.get("core-control-plane") else {
            return Err(String::from(
                "core-control-plane target missing from ACA executor config for entitlement handoff",
            ));
        };
        let current = self.fetch_app(&core_target.app_name).await?;
        let existing_secrets = self.list_app_secrets(&core_target.app_name).await?;
        let mut merged_secrets: Vec<Value> = existing_secrets
            .into_iter()
            .filter(|s| {
                s.get("name").and_then(Value::as_str) != Some("staged-entitlement-carrier")
            })
            .collect();
        merged_secrets.push(json!({
            "name": "staged-entitlement-carrier",
            "value": carrier_b64,
        }));

        let mut template = current
            .pointer("/properties/template")
            .cloned()
            .ok_or_else(|| format!("ACA app '{}' missing properties.template", core_target.app_name))?;
        let containers = template
            .get_mut("containers")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| format!("ACA app '{}' missing template.containers", core_target.app_name))?;
        let mut updated = false;
        for c in containers.iter_mut() {
            if c.get("name").and_then(Value::as_str) == Some(core_target.container_name.as_str()) {
                let mut env_arr = c
                    .get("env")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                env_arr.retain(|item| {
                    item.get("name").and_then(Value::as_str).is_none_or(|k| {
                        k != "FDAI_RUNTIME_ENTITLEMENT_CARRIER"
                            && k != "FDAI_ACCEPTED_INSTALLATION_ENTITLEMENT_SOURCE"
                    })
                });
                env_arr.push(json!({
                    "name": "FDAI_ACCEPTED_INSTALLATION_ENTITLEMENT_SOURCE",
                    "value": "carrier",
                }));
                env_arr.push(json!({
                    "name": "FDAI_RUNTIME_ENTITLEMENT_CARRIER",
                    "secretRef": "staged-entitlement-carrier",
                }));
                c["env"] = Value::Array(env_arr);
                updated = true;
                break;
            }
        }
        if !updated {
            return Err(format!(
                "ACA app '{}' does not contain container '{}'",
                core_target.app_name, core_target.container_name
            ));
        }

        let patch_body = serde_json::to_vec(&json!({
            "properties": {
                "configuration": { "secrets": merged_secrets },
                "template": template,
            }
        }))
        .map_err(|e| format!("failed to serialize ACA Core carrier PATCH body: {e}"))?;
        let url = self.app_arm_url(&core_target.app_name);
        let (status, doc) = self.arm_request("PATCH", &url, Some(patch_body)).await?;
        if !(200..300).contains(&status) {
            let err_msg = doc
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("ARM PATCH rejected");
            return Err(format!(
                "ARM PATCH Core entitlement carrier '{}' failed (HTTP {status}): {err_msg}",
                core_target.app_name
            ));
        }
        self.wait_for_app_convergence(&core_target.app_name, timeout_secs)
            .await
    }

    async fn arm_request(
        &self,
        method: &str,
        url: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(u16, Value), String> {
        let (status, doc, _) = self.arm_request_with_location(method, url, body).await?;
        Ok((status, doc))
    }

    /// Like `arm_request`, and returns where Azure reports the progress of a started operation. The address
    /// is kept only when it is on the same ARM host, because the request carries the bearer token.
    async fn arm_request_with_location(
        &self,
        method: &str,
        url: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(u16, Value, Option<String>), String> {
        let bearer = self
            .token_provider
            .acquire_token(ARM_RESOURCE_URI)
            .await?
            .ok_or_else(|| String::from("ARM bearer token is required for ACA executor"))?;

        let client = &self.http;
        let mut builder = HyperRequest::builder()
            .method(method)
            .uri(url)
            .header("accept", "application/json")
            .header("authorization", format!("Bearer {bearer}"));
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        } else if method == "POST" {
            // Azure answers 411 to an empty POST without a length, and hyper doesn't add one by itself.
            builder = builder.header("content-length", "0");
        }
        let req = builder
            .body(Full::new(Bytes::from(body.unwrap_or_default())))
            .map_err(|e| format!("failed to build ARM request: {e}"))?;
        let resp = tokio::time::timeout(Duration::from_secs(30), client.request(req))
            .await
            .map_err(|_| format!("ARM {method} {url} timed out"))?
            .map_err(|e| format!("ARM {method} {url} failed: {e}"))?;
        let status = resp.status().as_u16();
        let arm_root = format!("{}/", self.config.arm_base_url.trim().trim_end_matches('/'));
        let location = resp
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .filter(|value| value.starts_with(&arm_root))
            .map(str::to_string);
        let bytes = Limited::new(resp.into_body(), MAX_ARM_BODY_BYTES)
            .collect()
            .await
            .map_err(|e| format!("failed to read ARM response body: {e}"))?
            .to_bytes();
        let doc = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                json!({ "raw": String::from_utf8_lossy(&bytes).into_owned() })
            })
        };
        Ok((status, doc, location))
    }

    /// Asks Azure to copy one digest into the customer registry, and waits until the copy is finished.
    async fn import_from_registry(
        &self,
        url: &str,
        src_host: &str,
        acr_name: &str,
        repository: &str,
        digest: &str,
        target: Value,
    ) -> Result<(), String> {
        let what = format!("cross-ACR import of {src_host}/{repository}@{digest} into '{acr_name}'");
        let mut request = json!({
            "source": { "registryUri": src_host, "sourceImage": format!("{repository}@{digest}") },
            "mode": "Force",
        });
        if let (Some(request), Value::Object(target)) = (request.as_object_mut(), target) {
            request.extend(target);
        }
        let body = serde_json::to_vec(&request)
            .map_err(|e| format!("failed to serialize ACR importImage request: {e}"))?;
        let (mut status, mut doc, operation) = self.arm_request_with_location("POST", url, Some(body)).await?;
        let deadline = tokio::time::Instant::now() + IMPORT_TIMEOUT;
        while status == 202 {
            let Some(operation) = operation.as_deref() else { break };
            if tokio::time::Instant::now() >= deadline {
                return Err(format!("{what} did not finish within {} minutes", IMPORT_TIMEOUT.as_secs() / 60));
            }
            tokio::time::sleep(Duration::from_millis(self.config.poll_ready_interval_ms)).await;
            (status, doc, _) = self.arm_request_with_location("GET", operation, None).await?;
            if matches!(status, 401 | 403) {
                // Azure accepted the copy, but this identity may not read its progress.
                return Ok(());
            }
        }
        if !(200..300).contains(&status) {
            let err_msg =
                doc.pointer("/error/message").and_then(Value::as_str).unwrap_or("ARM ACR importImage rejected");
            let private_hint = if status == 403
                || err_msg.to_ascii_lowercase().contains("publicnetworkaccess")
                || err_msg.to_ascii_lowercase().contains("firewall")
            {
                " (for Private Endpoint ACR, ensure --allow-trusted-services true is enabled and the Lifecycle Agent UAMI holds Contributor or Container Registry Data Importer/Reader on the target ACR, or pre-mirror images into the spoke ACR)"
            } else {
                ""
            };
            return Err(format!("{what} failed (HTTP {status}): {err_msg}{private_hint}"));
        }
        if doc.get("status").and_then(Value::as_str) == Some("Failed") {
            return Err(format!("{what} reported terminal status Failed"));
        }
        Ok(())
    }

    async fn fetch_app(&self, app_name: &str) -> Result<Value, String> {
        let url = self.app_arm_url(app_name);
        let (status, doc) = self.arm_request("GET", &url, None).await?;
        if status != 200 {
            let err_msg = doc
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("unexpected ARM status");
            return Err(format!("ARM GET containerApp '{app_name}' failed (HTTP {status}): {err_msg}"));
        }
        Ok(doc)
    }

    async fn patch_app_template(&self, app_name: &str, template: &Value) -> Result<(), String> {
        let body = serde_json::to_vec(&json!({ "properties": { "template": template } }))
            .map_err(|e| format!("failed to serialize ACA PATCH body: {e}"))?;
        for attempt in 1.. {
            let (status, doc) = self.arm_request("PATCH", &self.app_arm_url(app_name), Some(body.clone())).await?;
            if (200..300).contains(&status) {
                break;
            }
            let err_msg = doc.pointer("/error/message").and_then(Value::as_str).unwrap_or("ARM PATCH rejected");
            if attempt >= CHANGE_ATTEMPTS || !is_refused_pull(err_msg) {
                return Err(format!("ARM PATCH containerApp '{app_name}' failed (HTTP {status}): {err_msg}"));
            }
            eprintln!("[fdai-agent] the registry refused an image pull of '{app_name}' (attempt {attempt}/{CHANGE_ATTEMPTS}); trying again");
            tokio::time::sleep(self.change_retry_delay()).await;
        }
        Ok(())
    }

    fn change_retry_delay(&self) -> Duration {
        Duration::from_millis(self.config.poll_ready_interval_ms.max(10)) * 5
    }

    async fn patch_app_container_image(
        &self,
        target: &AcaAppTarget,
        new_image: &str,
        timeout_secs: u64,
    ) -> Result<String, String> {
        let current = self.fetch_app(&target.app_name).await?;
        let mut template = current
            .pointer("/properties/template")
            .cloned()
            .ok_or_else(|| format!("ACA app '{}' missing properties.template", target.app_name))?;
        let containers = template
            .get_mut("containers")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| format!("ACA app '{}' missing template.containers", target.app_name))?;

        let mut updated = false;
        for c in containers.iter_mut() {
            if c.get("name").and_then(Value::as_str) == Some(target.container_name.as_str()) {
                c["image"] = Value::String(new_image.to_string());
                updated = true;
                break;
            }
        }
        if !updated {
            return Err(format!(
                "ACA app '{}' does not contain container '{}'",
                target.app_name, target.container_name
            ));
        }

        self.patch_app_template(&target.app_name, &template).await?;

        // Wait until provisioning succeeds and latestReadyRevisionName converges.
        let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
        let poll_interval = Duration::from_millis(self.config.poll_ready_interval_ms.max(10));
        let mut attempt = 1;
        loop {
            let live = self.fetch_app(&target.app_name).await?;
            let prov = live
                .pointer("/properties/provisioningState")
                .and_then(Value::as_str)
                .unwrap_or("");
            let latest = live
                .pointer("/properties/latestRevisionName")
                .and_then(Value::as_str)
                .unwrap_or("");
            let ready = live
                .pointer("/properties/latestReadyRevisionName")
                .and_then(Value::as_str)
                .unwrap_or("");
            let live_img = find_container_image(&live, &target.container_name).unwrap_or_default();

            // Azure can accept a change and refuse the image pull later, and the app does not say why it failed.
            if prov == "Failed" && attempt < CHANGE_ATTEMPTS && Instant::now() < deadline {
                eprintln!("[fdai-agent] the change of '{}' failed (attempt {attempt}/{CHANGE_ATTEMPTS}); sending it again", target.app_name);
                attempt += 1;
                tokio::time::sleep(self.change_retry_delay()).await;
                self.patch_app_template(&target.app_name, &template).await?;
                continue;
            }
            if prov == "Failed" || prov == "Canceled" {
                return Err(format!(
                    "ACA app '{}' entered terminal provisioningState '{prov}'",
                    target.app_name
                ));
            }
            if prov == "Succeeded" && !ready.is_empty() && ready == latest && live_img == new_image {
                return Ok(ready.to_string());
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "ACA app '{}' timed out waiting for revision convergence (prov='{prov}', latest='{latest}', ready='{ready}')",
                    target.app_name
                ));
            }
            tokio::time::sleep(poll_interval).await;
        }
    }
}

/// How often one change of an app is sent. A closed registry can refuse single image pulls while its private
/// address is not known everywhere, and Azure then rejects a change that works a moment later.
const CHANGE_ATTEMPTS: u32 = 3;

fn is_refused_pull(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("unable to pull image") || error.contains("is not allowed access")
}

fn runs_agent_image(container: &Value) -> bool {
    container.get("image").and_then(Value::as_str).is_some_and(|image| image.contains("/fdai-lifecycle-agent"))
}

fn find_container_image(app_doc: &Value, container_name: &str) -> Option<String> {
    app_doc
        .pointer("/properties/template/containers")
        .and_then(Value::as_array)?
        .iter()
        .find(|c| c.get("name").and_then(Value::as_str) == Some(container_name))
        .and_then(|c| c.get("image"))
        .and_then(Value::as_str)
        .map(String::from)
}

fn app_allows_registry(app_doc: &Value, required_host: &str) -> bool {
    let Some(regs) = app_doc
        .pointer("/properties/configuration/registries")
        .and_then(Value::as_array)
    else {
        return false;
    };
    regs.iter().any(|r| {
        r.get("server")
            .and_then(Value::as_str)
            .is_some_and(|s| s.trim().eq_ignore_ascii_case(required_host))
    })
}

async fn http_probe_json(client: &AcaHttpClient, url: &str) -> Result<(u16, Option<Value>), String> {
    let req = HyperRequest::builder()
        .method("GET")
        .uri(url)
        .header("accept", "application/json")
        .body(Full::new(Bytes::new()))
        .map_err(|e| format!("failed to build probe request for {url}: {e}"))?;
    let resp = tokio::time::timeout(Duration::from_secs(10), client.request(req))
        .await
        .map_err(|_| format!("health probe to {url} timed out"))?
        .map_err(|e| format!("health probe to {url} failed: {e}"))?;
    let status = resp.status().as_u16();
    let parsed = Limited::new(resp.into_body(), MAX_PROBE_BODY_BYTES)
        .collect()
        .await
        .ok()
        .and_then(|c| serde_json::from_slice::<Value>(&c.to_bytes()).ok());
    Ok((status, parsed))
}

async fn http_probe_status(client: &AcaHttpClient, url: &str) -> Result<u16, String> {
    http_probe_json(client, url).await.map(|(code, _)| code)
}

async fn verify_http_health_and_boundary(client: &AcaHttpClient, target: &AcaAppTarget) -> Result<(), String> {
    let Some(ref base) = target.health_url else {
        return Ok(());
    };
    let root = base.trim().trim_end_matches('/');
    let h_code = http_probe_status(client, &format!("{root}/healthz")).await?;
    if h_code != 200 {
        return Err(format!("{root}/healthz returned HTTP {h_code}"));
    }
    let r_code = http_probe_status(client, &format!("{root}/readyz")).await?;
    if r_code != 200 {
        return Err(format!("{root}/readyz returned HTTP {r_code}"));
    }
    if target.require_auth_boundary {
        let meta_code = http_probe_status(client, &format!("{root}/api/v1/meta")).await?;
        if meta_code == 200 || !matches!(meta_code, 302 | 401 | 403) {
            return Err(format!(
                "fail-closed auth boundary violated on {root}/api/v1/meta (expected 302/401/403, got HTTP {meta_code})"
            ));
        }
    }
    Ok(())
}

impl WorkloadExecutor for AcaWorkloadExecutor {
    fn snapshot_current_images<'a>(
        &'a self,
        _namespace: &'a str,
        components: &'a [String],
    ) -> BoxFuture<'a, Result<BTreeMap<String, String>, String>> {
        let comps: Vec<String> = components.to_vec();
        Box::pin(async move {
            let mut snap = BTreeMap::new();
            for comp in comps {
                let target = self.config.component_apps.get(&comp).ok_or_else(|| {
                    format!("component '{comp}' is outside local ACA app boundary")
                })?;
                let doc = self.fetch_app(&target.app_name).await?;
                let img = find_container_image(&doc, &target.container_name).ok_or_else(|| {
                    format!(
                        "container '{}' not found in ACA app '{}'",
                        target.container_name, target.app_name
                    )
                })?;
                snap.insert(comp, img);
            }
            Ok(snap)
        })
    }

    fn dry_run_upgrade<'a>(
        &'a self,
        _namespace: &'a str,
        registry_prefix: &'a str,
        target_images: &'a BTreeMap<String, String>,
    ) -> BoxFuture<'a, Result<String, String>> {
        let prefix = registry_prefix.to_string();
        let images = target_images.clone();
        Box::pin(async move {
            if images.is_empty() {
                return Err(String::from("dry-run rejected: target_images is empty"));
            }
            let ordered = ordered_components(images.keys().cloned(), false);
            for comp in &ordered {
                let digest = &images[comp];
                if !is_valid_component_slug(comp) || !is_valid_sha256_digest(digest) {
                    return Err(format!("invalid image pin {comp}@{digest}"));
                }
                let target = self.config.component_apps.get(comp).ok_or_else(|| {
                    format!("dry-run rejected: component '{comp}' is outside local ACA app boundary")
                })?;
                let doc = self.fetch_app(&target.app_name).await?;
                let prov = doc
                    .pointer("/properties/provisioningState")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if prov != "Succeeded" {
                    return Err(format!(
                        "dry-run rejected: ACA app '{}' provisioningState is '{prov}' (expected Succeeded)",
                        target.app_name
                    ));
                }
                if find_container_image(&doc, &target.container_name).is_none() {
                    return Err(format!(
                        "dry-run rejected: container '{}' missing in ACA app '{}'",
                        target.container_name, target.app_name
                    ));
                }
                let new_ref = format_pinned_image_ref(&prefix, comp, digest);
                if let Some(req_host) = extract_registry_host(&new_ref) {
                    if !app_allows_registry(&doc, &req_host) {
                        return Err(format!(
                            "dry-run rejected: registry '{req_host}' is not configured on ACA app '{}'",
                            target.app_name
                        ));
                    }
                }
            }
            Ok(format!(
                "aca-dry-run-ok rg={} apps={}",
                self.config.resource_group,
                ordered.len()
            ))
        })
    }

    fn apply_schema_expand<'a>(
        &'a self,
        plan: &'a SignedUpgradePlan,
        migrator_image: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<u64>, String>> {
        let target_rev = plan.target_schema_revision;
        let bin = self.config.schema_expand_bin.clone();
        Box::pin(async move {
            let Some(expand_bin) = bin else {
                let Some(image) = migrator_image else {
                    return Ok(None);
                };
                self.migrate_database(image).await?;
                return Ok(target_rev);
            };
            let Some(rev) = target_rev else {
                return Ok(None);
            };
            let out = Command::new(&expand_bin)
                .arg("--target-revision")
                .arg(rev.to_string())
                .output()
                .await
                .map_err(|e| format!("failed to spawn schema expand binary '{expand_bin}': {e}"))?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                return Err(format!("schema expand failed: {}", stderr.trim()));
            }
            Ok(Some(rev))
        })
    }

    fn update_agent<'a>(&'a self, image: &'a str) -> BoxFuture<'a, Result<Option<String>, String>> {
        Box::pin(async move {
            let Some(app_name) = self.config.agent_app.as_deref() else {
                return Ok(None);
            };
            let app = self.fetch_app(app_name).await?;
            let mut template = app
                .pointer("/properties/template")
                .cloned()
                .ok_or_else(|| format!("ACA app '{app_name}' missing properties.template"))?;
            let container = template
                .get_mut("containers")
                .and_then(Value::as_array_mut)
                .and_then(|all| all.iter_mut().find(|c| runs_agent_image(c)))
                .ok_or_else(|| format!("ACA app '{app_name}' has no Lifecycle Agent container"))?;
            if container["image"] == image {
                return Ok(Some(format!("{app_name} already uses {image}")));
            }
            container["image"] = json!(image);
            self.patch_app_template(app_name, &template).await?;
            Ok(Some(format!("{app_name} moves to {image}")))
        })
    }

    fn sync_target_images<'a>(
        &'a self,
        registry_prefix: &'a str,
        source_registry: Option<&'a str>,
        release_id: &'a str,
        target_images: &'a BTreeMap<String, String>,
        signatures: &'a BTreeMap<String, String>,
    ) -> BoxFuture<'a, Result<String, String>> {
        let prefix = registry_prefix.to_string();
        let src_reg = source_registry.map(|s| s.trim().to_ascii_lowercase());
        let images = target_images.clone();
        Box::pin(async move {
            let Some(src_host) = src_reg.filter(|s| !s.is_empty()) else {
                return Ok(String::from("no-source-registry-sync-skipped"));
            };
            let Some(target_host) = extract_registry_host(&prefix) else {
                return Ok(String::from("no-target-registry-host"));
            };
            if src_host.eq_ignore_ascii_case(&target_host) {
                return Ok(String::from("same-registry-no-sync"));
            }
            let Some(acr_name) = target_host.strip_suffix(".azurecr.io") else {
                return Err(format!(
                    "cross-registry sync from '{src_host}' to non-ACR host '{target_host}' is not supported automatically"
                ));
            };
            if acr_name.len() < 5
                || acr_name.len() > 50
                || !acr_name.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                return Err(format!("invalid target ACR name '{acr_name}'"));
            }
            let ordered = ordered_components(images.keys().cloned(), false);
            let url = self.acr_import_arm_url(acr_name);
            for comp in &ordered {
                let digest = &images[comp];
                if !is_valid_component_slug(comp) || !is_valid_sha256_digest(digest) {
                    return Err(format!("invalid digest pin for cross-ACR import: {comp}@{digest}"));
                }
                let repository = format!("fdai-{comp}");
                // Azure refuses a copy without a tag, and a registry can delete an image that has none.
                let tag = json!({ "targetTags": [format!("{repository}:{release_id}")] });
                self.import_from_registry(&url, &src_host, acr_name, &repository, digest, tag).await?;
                // The signature belongs to the image by its digest. A tag would look like another release.
                let Some(signature) = signatures.get(digest) else { continue };
                let untagged = json!({ "targetTags": [], "untaggedTargetRepositories": [repository] });
                if let Err(error) =
                    self.import_from_registry(&url, &src_host, acr_name, &repository, signature, untagged).await
                {
                    eprintln!("[fdai-agent] the image was checked and copied, but its signature was not: {error}");
                }
            }
            Ok(format!(
                "acr-imported count={} from={src_host} to={target_host}",
                ordered.len()
            ))
        })
    }

    fn apply_upgrade<'a>(
        &'a self,
        _namespace: &'a str,
        registry_prefix: &'a str,
        target_images: &'a BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        let prefix = registry_prefix.to_string();
        let images = target_images.clone();
        Box::pin(async move {
            let ordered = ordered_components(images.keys().cloned(), false);
            let mut revisions = Vec::with_capacity(ordered.len());
            for comp in ordered {
                let digest = &images[&comp];
                let target = self.config.component_apps.get(&comp).ok_or_else(|| {
                    format!("component '{comp}' is outside local ACA app boundary")
                })?;
                let image_ref = format_pinned_image_ref(&prefix, &comp, digest);
                let rev = self
                    .patch_app_container_image(target, &image_ref, timeout_secs)
                    .await?;
                revisions.push(format!("{comp}={rev}"));
            }
            Ok(format!("aca-applied {}", revisions.join(",")))
        })
    }

    fn observe_health<'a>(
        &'a self,
        _namespace: &'a str,
        target_images: &'a BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        let images = target_images.clone();
        Box::pin(async move {
            let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
            let poll_interval = Duration::from_millis(self.config.poll_ready_interval_ms.max(10));
            let ordered = ordered_components(images.keys().cloned(), false);

            loop {
                let mut observed = BTreeMap::new();
                let mut all_ok = true;
                let mut issues = Vec::new();

                for comp in &ordered {
                    let expected_digest = &images[comp];
                    let Some(target) = self.config.component_apps.get(comp) else {
                        all_ok = false;
                        issues.push(format!("{comp}:outside_boundary"));
                        continue;
                    };
                    match self.fetch_app(&target.app_name).await {
                        Ok(doc) => {
                            let prov = doc
                                .pointer("/properties/provisioningState")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let latest = doc
                                .pointer("/properties/latestRevisionName")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let ready = doc
                                .pointer("/properties/latestReadyRevisionName")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let live_img =
                                find_container_image(&doc, &target.container_name).unwrap_or_default();
                            let digest_match = live_img.ends_with(&format!("@{expected_digest}"));
                            observed.insert(comp.clone(), live_img);
                            if prov != "Succeeded" || ready.is_empty() || ready != latest || !digest_match {
                                all_ok = false;
                                issues.push(format!(
                                    "{comp}:not_converged(prov={prov},latest={latest},ready={ready},digest_match={digest_match})"
                                ));
                                continue;
                            }
                            if let Err(probe_err) = verify_http_health_and_boundary(&self.http, target).await {
                                all_ok = false;
                                issues.push(format!("{comp}:{probe_err}"));
                            }
                        }
                        Err(e) => {
                            all_ok = false;
                            issues.push(format!("{comp}:{e}"));
                        }
                    }
                }

                if all_ok {
                    return Ok(ObservedWorkloadHealth {
                        healthy: true,
                        observed_images: observed,
                        summary: format!(
                            "aca-health-verified rg={} apps={}",
                            self.config.resource_group,
                            ordered.len()
                        ),
                    });
                }

                let last_summary = issues.join("; ");
                if Instant::now() >= deadline {
                    return Ok(ObservedWorkloadHealth {
                        healthy: false,
                        observed_images: observed,
                        summary: last_summary,
                    });
                }
                tokio::time::sleep(poll_interval).await;
            }
        })
    }

    fn rollback<'a>(
        &'a self,
        _namespace: &'a str,
        previous_images: &'a BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        let prev = previous_images.clone();
        Box::pin(async move {
            let ordered = ordered_components(prev.keys().cloned(), true);
            let mut observed = BTreeMap::new();
            let mut issues = Vec::new();
            let mut all_ok = true;

            for comp in &ordered {
                let prev_img = &prev[comp];
                let Some(target) = self.config.component_apps.get(comp) else {
                    all_ok = false;
                    issues.push(format!("{comp}:outside_boundary"));
                    continue;
                };
                if let Err(e) = self
                    .patch_app_container_image(target, prev_img, timeout_secs)
                    .await
                {
                    all_ok = false;
                    issues.push(format!("{comp}:rollback_patch_failed:{e}"));
                    continue;
                }
                if let Err(probe_err) = verify_http_health_and_boundary(&self.http, target).await {
                    all_ok = false;
                    issues.push(format!("{comp}:post_rollback_probe_failed:{probe_err}"));
                    continue;
                }
                let doc = match self.fetch_app(&target.app_name).await {
                    Ok(doc) => doc,
                    Err(error) => {
                        all_ok = false;
                        issues.push(format!("{comp}:rollback_readback_failed:{error}"));
                        continue;
                    }
                };
                let latest = doc.pointer("/properties/latestRevisionName").and_then(Value::as_str);
                let ready = doc.pointer("/properties/latestReadyRevisionName").and_then(Value::as_str);
                let live = find_container_image(&doc, &target.container_name);
                if latest.filter(|revision| !revision.is_empty()).is_some() && latest == ready
                    && doc.pointer("/properties/provisioningState").and_then(Value::as_str) == Some("Succeeded")
                    && doc.pointer("/properties/configuration/activeRevisionsMode").and_then(Value::as_str) == Some("Single")
                    && live.as_deref() == Some(prev_img.as_str())
                {
                    observed.insert(comp.clone(), prev_img.clone());
                } else {
                    all_ok = false;
                    issues.push(format!("{comp}:rollback image or ready revision does not match"));
                }
            }

            Ok(ObservedWorkloadHealth {
                healthy: all_ok,
                observed_images: observed,
                summary: if all_ok {
                    format!(
                        "aca-rollback-verified rg={} apps={}",
                        self.config.resource_group,
                        ordered.len()
                    )
                } else {
                    issues.join("; ")
                },
            })
        })
    }

    fn snapshot_current_stencil_env<'a>(
        &'a self,
        _namespace: &'a str,
    ) -> BoxFuture<'a, Result<BTreeMap<String, String>, String>> {
        Box::pin(async move {
            let Some(target) = self.config.component_apps.get("console-v1") else {
                return Err(String::from("console-v1 target missing from ACA executor config"));
            };
            let current = self.fetch_app(&target.app_name).await?;
            let mut out = BTreeMap::new();
            if let Some(containers) = current.pointer("/properties/template/containers").and_then(Value::as_array) {
                if let Some(c) = containers
                    .iter()
                    .find(|c| c.get("name").and_then(Value::as_str) == Some(target.container_name.as_str()))
                {
                    if let Some(envs) = c.get("env").and_then(Value::as_array) {
                        for entry in envs {
                            if let (Some(k), Some(v)) = (
                                entry.get("name").and_then(Value::as_str),
                                entry.get("value").and_then(Value::as_str),
                            ) {
                                if ALLOWED_STENCIL_ENV_KEYS.contains(&k) {
                                    out.insert(k.to_string(), v.to_string());
                                }
                            }
                        }
                    }
                }
            }
            Ok(out)
        })
    }

    fn apply_stencil_env<'a>(
        &'a self,
        _namespace: &'a str,
        target_stencil_env: &'a BTreeMap<String, String>,
        entitlement_carrier_handoff: Option<&'a Value>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        let env_map = target_stencil_env.clone();
        let handoff = entitlement_carrier_handoff.cloned();
        Box::pin(async move {
            validate_stencil_env_map(&env_map, None).map_err(|r| r.detail)?;
            let mut staged_core_rev: Option<String> = None;
            if let Some(carrier_b64) = extract_carrier_b64(handoff.as_ref())? {
                let rev = self
                    .stage_entitlement_carrier_on_core(&carrier_b64, timeout_secs)
                    .await?;
                staged_core_rev = Some(rev);
            }
            let Some(console_target) = self.config.component_apps.get("console-v1") else {
                return Err(String::from("console-v1 target missing from ACA executor config"));
            };
            let console_rev = self
                .patch_app_stencil_env(console_target, &env_map, timeout_secs)
                .await?;
            let operator_rev = if let Some(op_target) = self.config.component_apps.get("operator-service") {
                Some(
                    self.patch_app_stencil_env(op_target, &env_map, timeout_secs)
                        .await?,
                )
            } else {
                None
            };
            Ok(format!(
                "ACA stencil converged: console={console_rev}, operator={}, core_carrier={}",
                operator_rev.as_deref().unwrap_or("skipped"),
                staged_core_rev.as_deref().unwrap_or("unchanged"),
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
            let live = self.snapshot_current_stencil_env(namespace).await?;
            let Some(target) = self.config.component_apps.get("console-v1") else {
                return Err(String::from("console-v1 target missing from ACA executor config"));
            };
            let probe_ok = verify_http_health_and_boundary(&self.http, target).await.is_ok();
            let mut runtime_stencil_ok = true;
            if let Some(ref base) = target.health_url {
                let root = base.trim().trim_end_matches('/');
                if let Ok((200, Some(ready_doc))) = http_probe_json(&self.http, &format!("{root}/readyz")).await {
                    if let Some(live_id) = ready_doc
                        .pointer("/stencil/stencilId")
                        .or_else(|| ready_doc.pointer("/stencil/stencil_id"))
                        .or_else(|| ready_doc.pointer("/stencil/edition"))
                        .and_then(Value::as_str)
                    {
                        if live_id != target_edition {
                            runtime_stencil_ok = false;
                        }
                    }
                }
            }
            let edition_ok = live.get("FDAI_STENCIL_EDITION").map(String::as_str) == Some(target_edition);
            let env_ok = target_stencil_env.iter().all(|(k, v)| {
                if v.is_empty() {
                    live.get(k).is_none_or(String::is_empty)
                } else {
                    live.get(k).map(String::as_str) == Some(v.as_str())
                }
            });
            let mut operator_ok = true;
            if let Some(op_target) = self.config.component_apps.get("operator-service") {
                if let Ok(op_doc) = self.fetch_app(&op_target.app_name).await {
                    let mut op_live = BTreeMap::new();
                    if let Some(containers) = op_doc.pointer("/properties/template/containers").and_then(Value::as_array) {
                        if let Some(c) = containers.iter().find(|c| c.get("name").and_then(Value::as_str) == Some(op_target.container_name.as_str())) {
                            if let Some(envs) = c.get("env").and_then(Value::as_array) {
                                for entry in envs {
                                    if let (Some(k), Some(v)) = (entry.get("name").and_then(Value::as_str), entry.get("value").and_then(Value::as_str)) {
                                        if ALLOWED_STENCIL_ENV_KEYS.contains(&k) {
                                            op_live.insert(k.to_string(), v.to_string());
                                        }
                                    }
                                }
                            }
                        }
                    }
                    operator_ok = op_live.get("FDAI_STENCIL_EDITION").map(String::as_str) == Some(target_edition);
                } else {
                    operator_ok = false;
                }
            }
            let mut notice_summary = String::from("unprobed");
            if let Some(core_or_op_url) = self
                .config
                .component_apps
                .get("operator-service")
                .and_then(|t| t.health_url.as_deref())
                .or_else(|| {
                    self.config
                        .component_apps
                        .get("core-control-plane")
                        .and_then(|t| t.health_url.as_deref())
                })
            {
                let root = core_or_op_url.trim().trim_end_matches('/');
                if let Ok((200, Some(doc))) = http_probe_json(&self.http, &format!("{root}/v1/licensing/notice")).await {
                    if let Some(n) = doc.get("notice").and_then(Value::as_str) {
                        notice_summary = n.to_string();
                    }
                }
            }
            let healthy = probe_ok && runtime_stencil_ok && edition_ok && env_ok && operator_ok;
            Ok(ObservedWorkloadHealth {
                healthy,
                observed_images: BTreeMap::new(),
                summary: if healthy {
                    format!("ACA console-v1 & operator-service independently observed healthy at edition '{target_edition}' (licensing_notice={notice_summary})")
                } else {
                    format!("ACA stencil verification failed (probe_ok={probe_ok}, runtime_stencil_ok={runtime_stencil_ok}, edition_ok={edition_ok}, env_ok={env_ok}, operator_ok={operator_ok}, licensing_notice={notice_summary})")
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
        let mut restore = BTreeMap::new();
        for key in ALLOWED_STENCIL_ENV_KEYS {
            restore.insert(
                (*key).to_string(),
                previous_stencil_env.get(*key).cloned().unwrap_or_default(),
            );
        }
        Box::pin(async move {
            match self.apply_stencil_env(namespace, &restore, None, timeout_secs).await {
                Ok(msg) => Ok(ObservedWorkloadHealth {
                    healthy: true,
                    observed_images: BTreeMap::new(),
                    summary: format!("ACA stencil rollback succeeded: {msg}"),
                }),
                Err(e) => Ok(ObservedWorkloadHealth {
                    healthy: false,
                    observed_images: BTreeMap::new(),
                    summary: format!("ACA stencil rollback failed: {e}"),
                }),
            }
        })
    }

    fn observe_runtime_topology<'a>(
        &'a self,
        namespace: &'a str,
    ) -> BoxFuture<'a, Result<RuntimeTopologySnapshot, String>> {
        Box::pin(async move {
            let mut snap = RuntimeTopologySnapshot::default();
            if let Ok(env_map) = self.snapshot_current_stencil_env(namespace).await {
                snap.current_edition = env_map.get("FDAI_STENCIL_EDITION").cloned();
            }
            for (comp, target) in &self.config.component_apps {
                if self.fetch_app(&target.app_name).await.is_ok() {
                    snap.observed_workloads.push(comp.clone());
                }
            }
            if let Some(url) = self
                .config
                .component_apps
                .get("operator-service")
                .and_then(|t| t.health_url.as_deref())
                .or_else(|| {
                    self.config
                        .component_apps
                        .get("core-control-plane")
                        .and_then(|t| t.health_url.as_deref())
                })
            {
                let root = url.trim().trim_end_matches('/');
                if let Ok((200, Some(doc))) = http_probe_json(&self.http, &format!("{root}/v1/licensing/notice")).await {
                    snap.entitlement_status = match doc.get("notice").and_then(Value::as_str) {
                        Some("none") => Some(String::from("active-full")),
                        Some("not-activated") => Some(String::from("not-activated")),
                        Some(other) if other.starts_with("trial") => Some(String::from("trial-active")),
                        _ => None,
                    };
                }
            }
            Ok(snap)
        })
    }
}
