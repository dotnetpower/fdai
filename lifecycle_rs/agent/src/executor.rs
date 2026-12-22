//! Workload execution boundary for Lifecycle Agent: shell-free `kubectl` AKS rollout/rollback
//! executor + deterministic in-memory state-machine executor for verification and dry-run.

use crate::plan_verifier::{
    is_valid_component_slug, is_valid_k8s_namespace, is_valid_sha256_digest,
    validate_stencil_env_map, SignedUpgradePlan, ALLOWED_STENCIL_ENV_KEYS,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::process::Command;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedWorkloadHealth {
    pub healthy: bool,
    pub observed_images: BTreeMap<String, String>,
    pub summary: String,
}

pub trait WorkloadExecutor: Send + Sync {
    fn snapshot_current_images<'a>(
        &'a self,
        namespace: &'a str,
        components: &'a [String],
    ) -> BoxFuture<'a, Result<BTreeMap<String, String>, String>>;

    fn dry_run_upgrade<'a>(
        &'a self,
        namespace: &'a str,
        registry_prefix: &'a str,
        target_images: &'a BTreeMap<String, String>,
    ) -> BoxFuture<'a, Result<String, String>>;

    fn apply_schema_expand<'a>(
        &'a self,
        plan: &'a SignedUpgradePlan,
    ) -> BoxFuture<'a, Result<Option<u64>, String>>;

    /// Synchronize digest-pinned images from the signed Release source registry into the
    /// installation's local registry (e.g., customer ACR) before mutating live workloads.
    fn sync_target_images<'a>(
        &'a self,
        _registry_prefix: &'a str,
        _source_registry: Option<&'a str>,
        _target_images: &'a BTreeMap<String, String>,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async { Ok(String::from("no-sync-required")) })
    }

    fn apply_upgrade<'a>(
        &'a self,
        namespace: &'a str,
        registry_prefix: &'a str,
        target_images: &'a BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<String, String>>;

    fn observe_health<'a>(
        &'a self,
        namespace: &'a str,
        target_images: &'a BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>>;

    fn rollback<'a>(
        &'a self,
        namespace: &'a str,
        previous_images: &'a BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>>;

    /// Snapshots the current allowlisted `FDAI_STENCIL_*` env vars on `console-v1` for rollback.
    fn snapshot_current_stencil_env<'a>(
        &'a self,
        _namespace: &'a str,
    ) -> BoxFuture<'a, Result<BTreeMap<String, String>, String>> {
        Box::pin(async { Ok(BTreeMap::new()) })
    }

    /// Applies allowlisted `FDAI_STENCIL_*` environment variables (and optionally stages an
    /// opaque signed entitlement carrier handoff without ever deleting accepted grants).
    fn apply_stencil_env<'a>(
        &'a self,
        _namespace: &'a str,
        _target_stencil_env: &'a BTreeMap<String, String>,
        _entitlement_carrier_handoff: Option<&'a Value>,
        _timeout_secs: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async { Err(String::from("stencil_env_update_unsupported")) })
    }

    /// Independently observes that `console-v1` converged with the target edition and stencil env.
    fn observe_stencil_env<'a>(
        &'a self,
        _namespace: &'a str,
        _target_edition: &'a str,
        _target_stencil_env: &'a BTreeMap<String, String>,
        _timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        Box::pin(async { Err(String::from("stencil_env_observe_unsupported")) })
    }

    /// Rolls back `console-v1` `FDAI_STENCIL_*` environment variables while preserving any
    /// already-accepted entitlement grant.
    fn rollback_stencil_env<'a>(
        &'a self,
        _namespace: &'a str,
        _previous_stencil_env: &'a BTreeMap<String, String>,
        _timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        Box::pin(async { Err(String::from("stencil_env_rollback_unsupported")) })
    }
}

/// Maps logical Release Hub component slug to canonical Kubernetes Deployment and container name.
#[must_use]
pub fn component_k8s_names(component: &str) -> (String, String) {
    match component {
        "console-v1" => (String::from("fdai-console-v1"), String::from("console-v1")),
        "console-v4" => (String::from("fdai-console-v4"), String::from("console-v4")),
        "operator-service" => (String::from("fdai-operator-service"), String::from("operator")),
        "core-control-plane" => (String::from("fdai-core-control-plane"), String::from("core-control-plane")),
        other => (format!("fdai-{other}"), other.to_string()),
    }
}

#[must_use]
pub fn format_pinned_image_ref(registry_prefix: &str, component: &str, digest: &str) -> String {
    let prefix = registry_prefix.trim().trim_end_matches('/');
    let repo = format!("fdai-{component}");
    if prefix.is_empty() {
        format!("{repo}@{digest}")
    } else {
        format!("{prefix}/{repo}@{digest}")
    }
}

fn validate_registry_prefix(prefix: &str) -> Result<(), String> {
    let trimmed = prefix.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.len() > 256
        || trimmed.contains("://")
        || trimmed.bytes().any(|b| {
            !(b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/' | b':'))
        })
    {
        return Err(format!("invalid registry prefix '{trimmed}'"));
    }
    Ok(())
}

/// Real AKS/Kubernetes executor using shell-free `kubectl` argv invocations.
#[derive(Clone, Debug)]
pub struct KubectlExecutor {
    pub kubectl_bin: String,
    pub kubeconfig: Option<String>,
    pub schema_expand_bin: Option<String>,
}

impl Default for KubectlExecutor {
    fn default() -> Self {
        Self {
            kubectl_bin: String::from("kubectl"),
            kubeconfig: None,
            schema_expand_bin: None,
        }
    }
}

impl KubectlExecutor {
    async fn run_kubectl(&self, args: &[String], timeout_secs: u64) -> Result<String, String> {
        let mut cmd = Command::new(&self.kubectl_bin);
        if let Some(ref kc) = self.kubeconfig {
            cmd.arg("--kubeconfig").arg(kc);
        }
        cmd.args(args);
        let fut = cmd.output();
        let output = tokio::time::timeout(Duration::from_secs(timeout_secs.max(5)), fut)
            .await
            .map_err(|_| format!("kubectl timed out after {}s", timeout_secs.max(5)))?
            .map_err(|e| format!("failed to spawn kubectl: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if !output.status.success() {
            return Err(format!("kubectl failed ({}): {stderr}", output.status));
        }
        Ok(stdout)
    }
}

impl WorkloadExecutor for KubectlExecutor {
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
                let (deploy, _) = component_k8s_names(comp);
                let args = vec![
                    String::from("-n"),
                    namespace.to_string(),
                    String::from("get"),
                    format!("deployment/{deploy}"),
                    String::from("-o"),
                    String::from("jsonpath={.spec.template.spec.containers[0].image}"),
                ];
                let current_img = self.run_kubectl(&args, 15).await?;
                if current_img.is_empty() {
                    return Err(format!("empty current image for deployment/{deploy}"));
                }
                snapshot.insert(comp.clone(), current_img);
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
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            validate_registry_prefix(registry_prefix)?;
            for (comp, dg) in target_images {
                if !is_valid_component_slug(comp) || !is_valid_sha256_digest(dg) {
                    return Err(format!("invalid target image entry '{comp}' -> '{dg}'"));
                }
                let (deploy, container) = component_k8s_names(comp);
                let pinned = format_pinned_image_ref(registry_prefix, comp, dg);
                let args = vec![
                    String::from("-n"),
                    namespace.to_string(),
                    String::from("set"),
                    String::from("image"),
                    format!("deployment/{deploy}"),
                    format!("{container}={pinned}"),
                    String::from("--dry-run=server"),
                ];
                let _ = self.run_kubectl(&args, 20).await?;
            }
            Ok(format!("server dry-run passed for {} workload(s)", target_images.len()))
        })
    }

    fn apply_schema_expand<'a>(
        &'a self,
        plan: &'a SignedUpgradePlan,
    ) -> BoxFuture<'a, Result<Option<u64>, String>> {
        Box::pin(async move {
            let Some(ref bin) = self.schema_expand_bin else {
                return Ok(plan.target_schema_revision);
            };
            let mut cmd = Command::new(bin);
            cmd.arg("--target-release").arg(&plan.target_release_id);
            if let Some(rev) = plan.target_schema_revision {
                cmd.arg("--target-schema").arg(rev.to_string());
            }
            let output = tokio::time::timeout(Duration::from_secs(120), cmd.output())
                .await
                .map_err(|_| String::from("schema expand timed out"))?
                .map_err(|e| format!("failed to run schema expand command: {e}"))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err(format!("schema expand failed: {stderr}"));
            }
            Ok(plan.target_schema_revision)
        })
    }

    fn apply_upgrade<'a>(
        &'a self,
        namespace: &'a str,
        registry_prefix: &'a str,
        target_images: &'a BTreeMap<String, String>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            validate_registry_prefix(registry_prefix)?;
            for (comp, dg) in target_images {
                if !is_valid_component_slug(comp) || !is_valid_sha256_digest(dg) {
                    return Err(format!("invalid target image entry '{comp}' -> '{dg}'"));
                }
                let (deploy, container) = component_k8s_names(comp);
                let pinned = format_pinned_image_ref(registry_prefix, comp, dg);
                let args = vec![
                    String::from("-n"),
                    namespace.to_string(),
                    String::from("set"),
                    String::from("image"),
                    format!("deployment/{deploy}"),
                    format!("{container}={pinned}"),
                ];
                let _ = self.run_kubectl(&args, timeout_secs.min(60)).await?;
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
            let mut all_ok = true;
            let mut mismatches = Vec::new();
            for (comp, expected_digest) in target_images {
                let (deploy, _) = component_k8s_names(comp);
                let rollout_args = vec![
                    String::from("-n"),
                    namespace.to_string(),
                    String::from("rollout"),
                    String::from("status"),
                    format!("deployment/{deploy}"),
                    format!("--timeout={}s", timeout_secs.max(10)),
                ];
                if let Err(err) = self.run_kubectl(&rollout_args, timeout_secs.max(10) + 10).await {
                    all_ok = false;
                    mismatches.push(format!("{deploy}: {err}"));
                    continue;
                }
                let readback_args = vec![
                    String::from("-n"),
                    namespace.to_string(),
                    String::from("get"),
                    format!("deployment/{deploy}"),
                    String::from("-o"),
                    String::from("jsonpath={.spec.template.spec.containers[0].image}"),
                ];
                let live_img = self.run_kubectl(&readback_args, 15).await?;
                observed.insert(comp.clone(), live_img.clone());
                if !live_img.ends_with(expected_digest) {
                    all_ok = false;
                    mismatches.push(format!("{deploy} live image '{live_img}' != expected '{expected_digest}'"));
                }
            }
            let summary = if all_ok {
                format!("independently verified {} workload(s) ready with exact target digests", observed.len())
            } else {
                format!("independent observation failed: {}", mismatches.join("; "))
            };
            Ok(ObservedWorkloadHealth {
                healthy: all_ok,
                observed_images: observed,
                summary,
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
            let mut all_ok = true;
            let mut issues = Vec::new();
            for (comp, prev_ref) in previous_images {
                let (deploy, container) = component_k8s_names(comp);
                let set_args = vec![
                    String::from("-n"),
                    namespace.to_string(),
                    String::from("set"),
                    String::from("image"),
                    format!("deployment/{deploy}"),
                    format!("{container}={prev_ref}"),
                ];
                if let Err(err) = self.run_kubectl(&set_args, 30).await {
                    all_ok = false;
                    issues.push(format!("{deploy}: {err}"));
                    continue;
                }
                let rollout_args = vec![
                    String::from("-n"),
                    namespace.to_string(),
                    String::from("rollout"),
                    String::from("status"),
                    format!("deployment/{deploy}"),
                    format!("--timeout={}s", timeout_secs.max(10)),
                ];
                if let Err(err) = self.run_kubectl(&rollout_args, timeout_secs.max(10) + 10).await {
                    all_ok = false;
                    issues.push(format!("{deploy}: {err}"));
                    continue;
                }
                let get_args = vec![
                    String::from("-n"), namespace.to_owned(), String::from("get"),
                    format!("deployment/{deploy}"), String::from("-o"), String::from("json"),
                ];
                match self.run_kubectl(&get_args, 15).await
                    .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).map_err(|e| e.to_string()))
                {
                    Ok(doc) if ready_rollback_deployment(&doc, &container, prev_ref) => {
                        observed.insert(comp.clone(), prev_ref.clone());
                    }
                    Ok(_) => {
                        all_ok = false;
                        issues.push(format!("{deploy}: rollback image or ready generation does not match"));
                    }
                    Err(error) => {
                        all_ok = false;
                        issues.push(format!("{deploy}: rollback readback failed: {error}"));
                    }
                }
            }
            Ok(ObservedWorkloadHealth {
                healthy: all_ok,
                observed_images: observed,
                summary: if all_ok {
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
            let args = vec![
                String::from("-n"),
                namespace.to_string(),
                String::from("get"),
                format!("deployment/{deploy}"),
                String::from("-o"),
                String::from("json"),
            ];
            let raw = self.run_kubectl(&args, 30).await?;
            let doc: Value = serde_json::from_str(&raw)
                .map_err(|e| format!("failed to parse deployment/{deploy} json: {e}"))?;
            let mut out = BTreeMap::new();
            if let Some(containers) = doc.pointer("/spec/template/spec/containers").and_then(Value::as_array) {
                if let Some(c) = containers
                    .iter()
                    .find(|c| c.get("name").and_then(Value::as_str) == Some(container.as_str()))
                    .or_else(|| containers.first())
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
        namespace: &'a str,
        target_stencil_env: &'a BTreeMap<String, String>,
        _entitlement_carrier_handoff: Option<&'a Value>,
        timeout_secs: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            if !is_valid_k8s_namespace(namespace) {
                return Err(format!("invalid namespace '{namespace}'"));
            }
            validate_stencil_env_map(target_stencil_env, None).map_err(|r| r.detail)?;
            let (deploy, _) = component_k8s_names("console-v1");
            let mut args = vec![
                String::from("-n"),
                namespace.to_string(),
                String::from("set"),
                String::from("env"),
                format!("deployment/{deploy}"),
            ];
            for (k, v) in target_stencil_env {
                if v.is_empty() {
                    args.push(format!("{k}-"));
                } else {
                    args.push(format!("{k}={v}"));
                }
            }
            let _ = self.run_kubectl(&args, timeout_secs.min(60)).await?;
            let rollout_args = vec![
                String::from("-n"),
                namespace.to_string(),
                String::from("rollout"),
                String::from("status"),
                format!("deployment/{deploy}"),
                format!("--timeout={}s", timeout_secs.max(10)),
            ];
            let _ = self.run_kubectl(&rollout_args, timeout_secs.max(15)).await?;
            Ok(format!("applied {} stencil env key(s) on deployment/{deploy}", target_stencil_env.len()))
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
            let edition_ok = live.get("FDAI_STENCIL_EDITION").map(String::as_str) == Some(target_edition);
            let env_ok = target_stencil_env.iter().all(|(k, v)| {
                if v.is_empty() {
                    live.get(k).is_none_or(String::is_empty)
                } else {
                    live.get(k).map(String::as_str) == Some(v.as_str())
                }
            });
            let healthy = edition_ok && env_ok;
            Ok(ObservedWorkloadHealth {
                healthy,
                observed_images: BTreeMap::new(),
                summary: if healthy {
                    format!("deployment/fdai-console-v1 independently observed at edition '{target_edition}'")
                } else {
                    format!("deployment/fdai-console-v1 stencil env mismatch for edition '{target_edition}'")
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
            let (deploy, _) = component_k8s_names("console-v1");
            let mut args = vec![
                String::from("-n"),
                namespace.to_string(),
                String::from("set"),
                String::from("env"),
                format!("deployment/{deploy}"),
            ];
            for key in ALLOWED_STENCIL_ENV_KEYS {
                match previous_stencil_env.get(*key) {
                    Some(v) if !v.is_empty() => args.push(format!("{key}={v}")),
                    _ => args.push(format!("{key}-")),
                }
            }
            let _ = self.run_kubectl(&args, timeout_secs.min(60)).await?;
            let rollout_args = vec![
                String::from("-n"),
                namespace.to_string(),
                String::from("rollout"),
                String::from("status"),
                format!("deployment/{deploy}"),
                format!("--timeout={}s", timeout_secs.max(10)),
            ];
            let _ = self.run_kubectl(&rollout_args, timeout_secs.max(15)).await?;
            Ok(ObservedWorkloadHealth {
                healthy: true,
                observed_images: BTreeMap::new(),
                summary: format!("rolled back stencil env on deployment/{deploy}"),
            })
        })
    }
}

fn ready_rollback_deployment(doc: &serde_json::Value, container: &str, expected: &str) -> bool {
    let generation = doc.pointer("/metadata/generation").and_then(serde_json::Value::as_u64);
    let replicas = doc.pointer("/spec/replicas").and_then(serde_json::Value::as_u64);
    generation.is_some() && doc.pointer("/status/observedGeneration").and_then(serde_json::Value::as_u64) == generation
        && replicas.is_some_and(|count| count > 0)
        && ["/status/updatedReplicas", "/status/availableReplicas", "/status/replicas"].iter()
            .all(|path| doc.pointer(path).and_then(serde_json::Value::as_u64) == replicas)
        && doc.pointer("/spec/template/spec/containers").and_then(serde_json::Value::as_array).is_some_and(|containers| {
            containers.iter().any(|entry| entry["name"].as_str() == Some(container) && entry["image"].as_str() == Some(expected))
        })
}

#[cfg(test)]
#[test]
fn rollback_readback_refuses_superseded_or_unready_deployment() {
    let image = "registry.example.invalid/console@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let mut doc = serde_json::json!({
        "metadata": {"generation": 4},
        "spec": {"replicas": 1, "template": {"spec": {"containers": [{"name": "console-v1", "image": image}]}}},
        "status": {"observedGeneration": 4, "replicas": 1, "updatedReplicas": 1, "availableReplicas": 1},
    });
    assert!(ready_rollback_deployment(&doc, "console-v1", image));
    doc["metadata"]["generation"] = serde_json::json!(5);
    assert!(!ready_rollback_deployment(&doc, "console-v1", image));
    doc["status"]["observedGeneration"] = serde_json::json!(5);
    doc["spec"]["template"]["spec"]["containers"][0]["image"] = serde_json::json!("different-image");
    assert!(!ready_rollback_deployment(&doc, "console-v1", image));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultMode {
    None,
    FailDryRun,
    FailSchemaExpand,
    FailApply,
    FailHealthObservation,
    FailRollback,
}

#[derive(Clone, Debug)]
struct InMemoryState {
    live_images: BTreeMap<String, String>,
    live_stencil_env: BTreeMap<String, String>,
    staged_entitlement_carriers: Vec<Value>,
    fault: FaultMode,
    history: Vec<String>,
}

/// Deterministic state-machine executor used by unit/E2E tests and `--simulate` dry-runs.
#[derive(Clone, Debug)]
pub struct InMemoryWorkloadExecutor {
    inner: Arc<Mutex<InMemoryState>>,
}

impl InMemoryWorkloadExecutor {
    #[must_use]
    pub fn new(initial_images: BTreeMap<String, String>, fault: FaultMode) -> Self {
        Self::with_stencil_env(initial_images, BTreeMap::new(), fault)
    }

    #[must_use]
    pub fn with_stencil_env(
        initial_images: BTreeMap<String, String>,
        initial_stencil_env: BTreeMap<String, String>,
        fault: FaultMode,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(InMemoryState {
                live_images: initial_images,
                live_stencil_env: initial_stencil_env,
                staged_entitlement_carriers: Vec::new(),
                fault,
                history: Vec::new(),
            })),
        }
    }

    #[must_use]
    pub fn live_images(&self) -> BTreeMap<String, String> {
        self.inner
            .lock()
            .map(|g| g.live_images.clone())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn live_stencil_env(&self) -> BTreeMap<String, String> {
        self.inner
            .lock()
            .map(|g| g.live_stencil_env.clone())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn staged_entitlement_carriers(&self) -> Vec<Value> {
        self.inner
            .lock()
            .map(|g| g.staged_entitlement_carriers.clone())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn history(&self) -> Vec<String> {
        self.inner
            .lock()
            .map(|g| g.history.clone())
            .unwrap_or_default()
    }
}

impl WorkloadExecutor for InMemoryWorkloadExecutor {
    fn snapshot_current_images<'a>(
        &'a self,
        namespace: &'a str,
        components: &'a [String],
    ) -> BoxFuture<'a, Result<BTreeMap<String, String>, String>> {
        Box::pin(async move {
            let mut g = self
                .inner
                .lock()
                .map_err(|_| String::from("executor state lock poisoned"))?;
            g.history.push(format!("snapshot:{namespace}"));
            let mut out = BTreeMap::new();
            for c in components {
                let img = g
                    .live_images
                    .get(c)
                    .cloned()
                    .unwrap_or_else(|| format!("fdai-{c}@sha256:{}", "0".repeat(64)));
                out.insert(c.clone(), img);
            }
            Ok(out)
        })
    }

    fn dry_run_upgrade<'a>(
        &'a self,
        namespace: &'a str,
        _registry_prefix: &'a str,
        target_images: &'a BTreeMap<String, String>,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let mut g = self
                .inner
                .lock()
                .map_err(|_| String::from("executor state lock poisoned"))?;
            g.history.push(format!("dry_run:{namespace}"));
            if g.fault == FaultMode::FailDryRun {
                return Err(String::from("injected dry-run admission failure"));
            }
            Ok(format!("dry-run ok for {} workloads", target_images.len()))
        })
    }

    fn apply_schema_expand<'a>(
        &'a self,
        plan: &'a SignedUpgradePlan,
    ) -> BoxFuture<'a, Result<Option<u64>, String>> {
        Box::pin(async move {
            let mut g = self
                .inner
                .lock()
                .map_err(|_| String::from("executor state lock poisoned"))?;
            g.history.push(format!("schema_expand:{}", plan.target_release_id));
            if g.fault == FaultMode::FailSchemaExpand {
                return Err(String::from("injected schema expand failure"));
            }
            Ok(plan.target_schema_revision)
        })
    }

    fn apply_upgrade<'a>(
        &'a self,
        namespace: &'a str,
        registry_prefix: &'a str,
        target_images: &'a BTreeMap<String, String>,
        _timeout_secs: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let mut g = self
                .inner
                .lock()
                .map_err(|_| String::from("executor state lock poisoned"))?;
            g.history.push(format!("apply:{namespace}"));
            if g.fault == FaultMode::FailApply {
                return Err(String::from("injected workload apply failure"));
            }
            for (comp, dg) in target_images {
                g.live_images
                    .insert(comp.clone(), format_pinned_image_ref(registry_prefix, comp, dg));
            }
            Ok(format!("applied {} workloads", target_images.len()))
        })
    }

    fn observe_health<'a>(
        &'a self,
        namespace: &'a str,
        target_images: &'a BTreeMap<String, String>,
        _timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        Box::pin(async move {
            let mut g = self
                .inner
                .lock()
                .map_err(|_| String::from("executor state lock poisoned"))?;
            g.history.push(format!("observe:{namespace}"));
            if g.fault == FaultMode::FailHealthObservation {
                return Ok(ObservedWorkloadHealth {
                    healthy: false,
                    observed_images: g.live_images.clone(),
                    summary: String::from("injected post-rollout readiness probe failure"),
                });
            }
            let all_match = target_images
                .iter()
                .all(|(c, dg)| g.live_images.get(c).is_some_and(|live| live.ends_with(dg)));
            Ok(ObservedWorkloadHealth {
                healthy: all_match,
                observed_images: g.live_images.clone(),
                summary: if all_match {
                    String::from("all target image digests independently observed healthy")
                } else {
                    String::from("live image digest mismatch after apply")
                },
            })
        })
    }

    fn rollback<'a>(
        &'a self,
        namespace: &'a str,
        previous_images: &'a BTreeMap<String, String>,
        _timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        Box::pin(async move {
            let mut g = self
                .inner
                .lock()
                .map_err(|_| String::from("executor state lock poisoned"))?;
            g.history.push(format!("rollback:{namespace}"));
            if g.fault == FaultMode::FailRollback {
                return Ok(ObservedWorkloadHealth {
                    healthy: false,
                    observed_images: g.live_images.clone(),
                    summary: String::from("injected rollback verification failure"),
                });
            }
            for (comp, prev) in previous_images {
                g.live_images.insert(comp.clone(), prev.clone());
            }
            Ok(ObservedWorkloadHealth {
                healthy: true,
                observed_images: g.live_images.clone(),
                summary: format!("rolled back {} workloads to previous digests", previous_images.len()),
            })
        })
    }

    fn snapshot_current_stencil_env<'a>(
        &'a self,
        namespace: &'a str,
    ) -> BoxFuture<'a, Result<BTreeMap<String, String>, String>> {
        Box::pin(async move {
            let mut g = self
                .inner
                .lock()
                .map_err(|_| String::from("executor state lock poisoned"))?;
            g.history.push(format!("snapshot_stencil:{namespace}"));
            Ok(g.live_stencil_env.clone())
        })
    }

    fn apply_stencil_env<'a>(
        &'a self,
        namespace: &'a str,
        target_stencil_env: &'a BTreeMap<String, String>,
        entitlement_carrier_handoff: Option<&'a Value>,
        _timeout_secs: u64,
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            validate_stencil_env_map(target_stencil_env, None).map_err(|r| r.detail)?;
            let mut g = self
                .inner
                .lock()
                .map_err(|_| String::from("executor state lock poisoned"))?;
            g.history.push(format!("apply_stencil:{namespace}"));
            if g.fault == FaultMode::FailApply {
                return Err(String::from("injected stencil apply failure"));
            }
            if let Some(carrier) = entitlement_carrier_handoff {
                g.staged_entitlement_carriers.push(carrier.clone());
            }
            for (k, v) in target_stencil_env {
                if v.is_empty() {
                    g.live_stencil_env.remove(k);
                } else {
                    g.live_stencil_env.insert(k.clone(), v.clone());
                }
            }
            Ok(format!("applied {} stencil env key(s)", target_stencil_env.len()))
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
            let mut g = self
                .inner
                .lock()
                .map_err(|_| String::from("executor state lock poisoned"))?;
            g.history.push(format!("observe_stencil:{namespace}"));
            if g.fault == FaultMode::FailHealthObservation {
                return Ok(ObservedWorkloadHealth {
                    healthy: false,
                    observed_images: g.live_images.clone(),
                    summary: String::from("injected post-edition-upgrade readiness failure"),
                });
            }
            let edition_ok = g.live_stencil_env.get("FDAI_STENCIL_EDITION").map(String::as_str)
                == Some(target_edition);
            let env_ok = target_stencil_env.iter().all(|(k, v)| {
                if v.is_empty() {
                    g.live_stencil_env.get(k).is_none_or(String::is_empty)
                } else {
                    g.live_stencil_env.get(k).map(String::as_str) == Some(v.as_str())
                }
            });
            let healthy = edition_ok && env_ok;
            Ok(ObservedWorkloadHealth {
                healthy,
                observed_images: g.live_images.clone(),
                summary: if healthy {
                    format!("edition '{target_edition}' independently observed healthy")
                } else {
                    format!("live stencil env mismatch for edition '{target_edition}'")
                },
            })
        })
    }

    fn rollback_stencil_env<'a>(
        &'a self,
        namespace: &'a str,
        previous_stencil_env: &'a BTreeMap<String, String>,
        _timeout_secs: u64,
    ) -> BoxFuture<'a, Result<ObservedWorkloadHealth, String>> {
        Box::pin(async move {
            let mut g = self
                .inner
                .lock()
                .map_err(|_| String::from("executor state lock poisoned"))?;
            g.history.push(format!("rollback_stencil:{namespace}"));
            if g.fault == FaultMode::FailRollback {
                return Ok(ObservedWorkloadHealth {
                    healthy: false,
                    observed_images: g.live_images.clone(),
                    summary: String::from("injected stencil rollback failure"),
                });
            }
            // Restore previous stencil env while strictly preserving any accepted entitlement carriers.
            g.live_stencil_env = previous_stencil_env.clone();
            Ok(ObservedWorkloadHealth {
                healthy: true,
                observed_images: g.live_images.clone(),
                summary: String::from("rolled back stencil env while preserving accepted entitlement"),
            })
        })
    }
}
