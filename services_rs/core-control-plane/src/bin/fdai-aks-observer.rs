// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust AKS Private Cluster Outbound Observer CLI & Bounded HTTPS Event Pusher.
//!
//! Zero `unsafe`, zero panics. Hardened against plaintext credential leakage, SSRF/IMDS,
//! symlink attacks, unbounded file/response reads, and hung network sockets:
//! - Enforces `https://` via `hyper-rustls` TLS for all non-loopback gateways
//! - Rejects link-local IMDS (`169.254.0.0/16`), embedded credentials (`@`), queries/fragments
//! - Rejects symlinks/non-regular files and caps input JSON at `2 MiB`, HTTP responses at `1 MiB`
//! - Enforces a `15s` per-request timeout and signs every request with the key from the enrollment
#![deny(clippy::all)]

use fdai_contracts::aks_outbound_connector::{
    is_valid_https_origin, AzureIamBindingObservation, CapacityPreflightRequest,
    ConfiguredDeploymentPlan, InventorySnapshotSubmission, LifecycleEventBatch,
    LifecycleEventCursor, ObserverInstallationSpec, RuntimeClusterTopologyInput,
    RuntimeDeploymentSelection,
};
use fdai_core_control_plane::aks_observer_snapshot::{build_submission, ClusterApi};
use fdai_core_control_plane::aks_outbound_connector::{
    compute_edge_attestation_hex, is_valid_cluster_ref, observer_key_version,
    HEADER_CLIENT_CERT_SHA256, HEADER_EDGE_ATTESTATION, HEADER_EDGE_KEY_VERSION,
    HEADER_EDGE_TIMESTAMP, HEADER_WORKLOAD_PRINCIPAL, MAX_CONNECTOR_BODY_BYTES,
};
use fdai_domain_core::aks_outbound_connector::{
    audit_azure_iam_posture, configure_runtime_deployment, evaluate_node_capacity,
    recommend_runtime_deployment_options, render_observer_bundle,
    verify_configured_deployment_plan,
};
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::http_body_util::{BodyExt, Limited};
use fdai_http_runtime::hyper::Request;
use fdai_http_runtime::serde_json::{self, json, Value};
use std::fs::OpenOptions;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const MAX_INPUT_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
pub const HTTP_REQUEST_TIMEOUT_SECONDS: u64 = 15;

fn read_json_file<T: fdai_http_runtime::serde::de::DeserializeOwned>(
    path: &str,
) -> Result<T, String> {
    let p = Path::new(path);
    let link_meta = std::fs::symlink_metadata(p)
        .map_err(|e| format!("failed to inspect '{path}': {e}"))?;
    if !link_meta.file_type().is_file() {
        return Err(format!("refusing to read non-regular file or symlink '{path}'"));
    }
    let file = OpenOptions::new()
        .read(true)
        .open(p)
        .map_err(|e| format!("failed to open '{path}': {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("failed to stat open handle '{path}': {e}"))?;
    if !meta.file_type().is_file() || meta.len() > MAX_INPUT_FILE_BYTES {
        return Err(format!(
            "input file '{path}' is non-regular or exceeds MAX_INPUT_FILE_BYTES ({MAX_INPUT_FILE_BYTES})"
        ));
    }
    let mut raw = String::new();
    file.take(MAX_INPUT_FILE_BYTES + 1)
        .read_to_string(&mut raw)
        .map_err(|e| format!("failed to read '{path}': {e}"))?;
    if (raw.len() as u64) > MAX_INPUT_FILE_BYTES {
        return Err(format!(
            "input file '{path}' exceeded MAX_INPUT_FILE_BYTES during read"
        ));
    }
    serde_json::from_str(&raw).map_err(|e| format!("failed to parse JSON from '{path}': {e}"))
}

fn validate_gateway_base_url(gateway_base: &str) -> Result<(), String> {
    let trimmed = gateway_base.trim_end_matches('/');
    if trimmed.contains('@')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains("169.254.")
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(String::from(
            "gateway URL must not contain userinfo, query, fragment, control chars, or IMDS IP",
        ));
    }
    if is_valid_https_origin(trimmed) {
        return Ok(());
    }
    Err(String::from(
        "gateway URL must be a valid https:// origin (plaintext http:// is forbidden)",
    ))
}

fn auth_header_for_principal(principal: &str) -> Result<(&'static str, &str), String> {
    if principal.starts_with("entra:") && principal.len() >= 10 && principal.len() <= 256 {
        Ok((HEADER_WORKLOAD_PRINCIPAL, principal))
    } else if let Some(hex) = principal.strip_prefix("sha256:") {
        if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            Ok((HEADER_CLIENT_CERT_SHA256, principal))
        } else {
            Err(String::from("invalid sha256 fingerprint format"))
        }
    } else {
        Err(String::from(
            "principal must start with 'entra:' (Workload Identity) or 'sha256:' (mTLS fingerprint)",
        ))
    }
}

fn env_text(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn now_epoch_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// The observer key and its version, as the enrollment issued them.
fn observer_key() -> Result<(String, u32), String> {
    let key = env_text("FDAI_EDGE_HMAC_KEY")
        .ok_or_else(|| String::from("FDAI_EDGE_HMAC_KEY is not set; enroll this observer first"))?;
    let version = observer_key_version(&key).ok_or_else(|| {
        String::from("FDAI_EDGE_HMAC_KEY is not a key from an enrollment (fdaiobs1.<version>.<key>)")
    })?;
    Ok((key, version))
}

async fn post_gateway_json(
    gateway_base: &str,
    path: &str,
    principal: &str,
    body_bytes: Vec<u8>,
) -> Result<(u16, Vec<u8>), String> {
    validate_gateway_base_url(gateway_base)?;
    let (hdr_name, hdr_val) = auth_header_for_principal(principal)?;
    let (key, key_version) = observer_key()?;
    let now_ts = now_epoch_s();
    let attestation = compute_edge_attestation_hex(
        key.as_bytes(),
        now_ts,
        "POST",
        path,
        principal,
        &body_bytes,
    );
    // A gateway inside a private network often has a certificate from a private CA.
    let gateway_ca = env_text("FDAI_GATEWAY_CA_PEM");
    let client = fdai_http_runtime::build_private_https_client::<Body>(
        gateway_ca.as_deref().map(str::as_bytes),
        true,
    )
    .map_err(|e| format!("FDAI_GATEWAY_CA_PEM: {e}"))?;

    let base = gateway_base.trim_end_matches('/');
    let req_timeout = Duration::from_secs(HTTP_REQUEST_TIMEOUT_SECONDS);
    let req = Request::builder()
        .method("POST")
        .uri(format!("{base}{path}"))
        .header("content-type", "application/json")
        .header(hdr_name, hdr_val)
        .header(HEADER_EDGE_TIMESTAMP, now_ts.to_string())
        .header(HEADER_EDGE_KEY_VERSION, key_version.to_string())
        .header(HEADER_EDGE_ATTESTATION, attestation)
        .body(Body::from(body_bytes))
        .map_err(|e| format!("build request to '{path}' failed: {e}"))?;
    let resp = tokio::time::timeout(req_timeout, client.request(req))
        .await
        .map_err(|_| format!("request to '{path}' timed out"))?
        .map_err(|e| format!("request to '{path}' failed: {e}"))?;
    let status = resp.status().as_u16();
    let bytes = tokio::time::timeout(
        req_timeout,
        Limited::new(resp.into_body(), MAX_RESPONSE_BYTES).collect(),
    )
    .await
    .map_err(|_| format!("response read from '{path}' timed out"))?
    .map_err(|e| format!("response read from '{path}' failed: {e}"))?
    .to_bytes();
    Ok((status, bytes.to_vec()))
}

async fn push_once(
    gateway_base: &str,
    cluster_ref: &str,
    principal: &str,
    batch_path: &str,
) -> Result<String, String> {
    if !is_valid_cluster_ref(cluster_ref) {
        return Err(String::from("invalid cluster_ref"));
    }
    let mut batch: LifecycleEventBatch = read_json_file(batch_path)?;
    if batch.cluster_ref != cluster_ref {
        return Err(String::from("batch.cluster_ref does not match CLI cluster-ref"));
    }
    let cursor_body = serde_json::to_vec(&json!({ "cluster_ref": cluster_ref }))
        .map_err(|e| format!("serialize cursor request failed: {e}"))?;
    let (cursor_status, cursor_bytes) =
        post_gateway_json(gateway_base, "/v1/connector/events/cursor", principal, cursor_body)
            .await?;
    if !(200..300).contains(&cursor_status) {
        return Err(format!(
            "cursor acquisition denied (HTTP {cursor_status}): {}",
            String::from_utf8_lossy(&cursor_bytes)
        ));
    }
    let cursor: LifecycleEventCursor = serde_json::from_slice(&cursor_bytes)
        .map_err(|e| format!("decode cursor failed: {e}"))?;
    batch.expected_sequence = cursor.sequence;

    let batch_body = serde_json::to_vec(&batch)
        .map_err(|e| format!("serialize batch failed: {e}"))?;
    let (batch_status, batch_bytes) =
        post_gateway_json(gateway_base, "/v1/connector/events", principal, batch_body).await?;
    if !(200..300).contains(&batch_status) {
        return Err(format!(
            "event batch rejected (HTTP {batch_status}): {}",
            String::from_utf8_lossy(&batch_bytes)
        ));
    }
    Ok(String::from_utf8_lossy(&batch_bytes).into_owned())
}

async fn push_snapshot(
    gateway_base: &str,
    cluster_ref: &str,
    principal: &str,
    snapshot_path: &str,
) -> Result<String, String> {
    if !is_valid_cluster_ref(cluster_ref) {
        return Err(String::from("invalid cluster_ref"));
    }
    let submission: InventorySnapshotSubmission = read_json_file(snapshot_path)?;
    send_snapshot(gateway_base, cluster_ref, principal, &submission).await
}

async fn send_snapshot(
    gateway_base: &str,
    cluster_ref: &str,
    principal: &str,
    submission: &InventorySnapshotSubmission,
) -> Result<String, String> {
    if submission.cluster_ref != cluster_ref {
        return Err(String::from(
            "snapshot.cluster_ref does not match CLI cluster-ref",
        ));
    }
    let body = serde_json::to_vec(submission)
        .map_err(|e| format!("serialize snapshot failed: {e}"))?;
    if body.len() > MAX_CONNECTOR_BODY_BYTES {
        return Err(format!(
            "the snapshot of {} objects is {} bytes, and Core accepts {MAX_CONNECTOR_BODY_BYTES}",
            submission.resources.len(),
            body.len()
        ));
    }
    let (status, bytes) =
        post_gateway_json(gateway_base, "/v1/connector/snapshots", principal, body).await?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "snapshot rejected (HTTP {status}): {}",
            String::from_utf8_lossy(&bytes)
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

async fn run_probe(
    gateway_base: &str,
    cluster_ref: &str,
    principal: &str,
    nonce: &str,
) -> Result<String, String> {
    if !is_valid_cluster_ref(cluster_ref) {
        return Err(String::from("invalid cluster_ref"));
    }
    let body = serde_json::to_vec(&json!({ "cluster_ref": cluster_ref, "nonce": nonce }))
        .map_err(|e| format!("serialize probe failed: {e}"))?;
    let (status, bytes) =
        post_gateway_json(gateway_base, "/v1/connector/probe", principal, body).await?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "gateway probe rejected (HTTP {status}): {}",
            String::from_utf8_lossy(&bytes)
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InformerServeConfig {
    gateway_origin: String,
    auth_profile: String,
    rbac_profile: String,
    lease_name: String,
    lease_namespace: String,
    allowed_namespaces: Vec<String>,
    once: bool,
}

fn parse_informer_serve_args(args: &[String]) -> Result<InformerServeConfig, String> {
    let mut gateway_origin = String::new();
    let mut auth_profile = String::from("entra_workload_identity");
    let mut rbac_profile = String::from("namespace_scoped_allowlist");
    let mut lease_name = String::from("fdai-aks-observer");
    let mut lease_namespace = String::from("fdai-observer");
    let mut allowed_namespaces: Vec<String> = vec![String::from("default")];
    let mut once = false;

    let mut i = 0usize;
    while i < args.len() {
        let flag = args[i].as_str();
        match flag {
            "--gateway-origin" => {
                i += 1;
                gateway_origin = args
                    .get(i)
                    .ok_or_else(|| String::from("missing value for --gateway-origin"))?
                    .clone();
            }
            "--auth-profile" => {
                i += 1;
                auth_profile = args
                    .get(i)
                    .ok_or_else(|| String::from("missing value for --auth-profile"))?
                    .clone();
            }
            "--rbac-profile" => {
                i += 1;
                rbac_profile = args
                    .get(i)
                    .ok_or_else(|| String::from("missing value for --rbac-profile"))?
                    .clone();
            }
            "--lease-name" => {
                i += 1;
                lease_name = args
                    .get(i)
                    .ok_or_else(|| String::from("missing value for --lease-name"))?
                    .clone();
            }
            "--lease-namespace" => {
                i += 1;
                lease_namespace = args
                    .get(i)
                    .ok_or_else(|| String::from("missing value for --lease-namespace"))?
                    .clone();
            }
            "--allowed-namespaces" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or_else(|| String::from("missing value for --allowed-namespaces"))?;
                allowed_namespaces = raw
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
            }
            "--once" => {
                once = true;
            }
            other => {
                return Err(format!("unknown informer-serve argument '{other}'"));
            }
        }
        i += 1;
    }

    validate_gateway_base_url(&gateway_origin)?;
    if lease_name.trim().is_empty() || lease_namespace.trim().is_empty() {
        return Err(String::from(
            "informer-serve requires non-empty --lease-name and --lease-namespace",
        ));
    }
    Ok(InformerServeConfig {
        gateway_origin,
        auth_profile,
        rbac_profile,
        lease_name,
        lease_namespace,
        allowed_namespaces,
        once,
    })
}

const SNAPSHOT_INTERVAL: Duration = Duration::from_secs(300);
const RETRY_INTERVAL: Duration = Duration::from_secs(60);
const CLUSTER_TOKEN_PATH: &str = "/api-identity/token";
const CLUSTER_CA_PATH: &str = "/api-identity/ca.crt";

/// Who the observer is for Core. The key itself stays in the environment.
struct Delivery {
    cluster_ref: String,
    principal: String,
}

impl Delivery {
    /// Fails with the settings that are still missing, so the log names what the operator has to do.
    fn from_env() -> Result<Self, String> {
        let settings =
            ["FDAI_OBSERVER_CLUSTER_REF", "FDAI_OBSERVER_PRINCIPAL", "FDAI_EDGE_HMAC_KEY"];
        let missing: Vec<&str> =
            settings.into_iter().filter(|name| env_text(name).is_none()).collect();
        if !missing.is_empty() {
            return Err(format!("not enrolled yet; missing {}", missing.join(", ")));
        }
        observer_key()?;
        let delivery = Self {
            cluster_ref: env_text("FDAI_OBSERVER_CLUSTER_REF").unwrap_or_default(),
            principal: env_text("FDAI_OBSERVER_PRINCIPAL").unwrap_or_default(),
        };
        if !is_valid_cluster_ref(&delivery.cluster_ref) {
            return Err(String::from("FDAI_OBSERVER_CLUSTER_REF is not valid"));
        }
        auth_header_for_principal(&delivery.principal)?;
        Ok(delivery)
    }

    /// Collects one complete snapshot and sends it to Core.
    async fn deliver(&self, cfg: &InformerServeConfig) -> Result<Value, String> {
        let ca = std::fs::read(env_text("FDAI_CLUSTER_CA_PATH").as_deref().unwrap_or(CLUSTER_CA_PATH))
            .map_err(|e| format!("cannot read the cluster CA: {e}"))?;
        let token = env_text("FDAI_CLUSTER_TOKEN_PATH").unwrap_or_else(|| String::from(CLUSTER_TOKEN_PATH));
        let api = ClusterApi::new(
            &env_text("KUBERNETES_SERVICE_HOST")
                .ok_or_else(|| String::from("KUBERNETES_SERVICE_HOST is not set"))?,
            env_text("KUBERNETES_SERVICE_PORT").as_deref().unwrap_or("443"),
            &ca,
            token.into(),
        )?;
        let observed_at = now_epoch_s();
        let whole_cluster = cfg.rbac_profile == "cluster_wide_read_only";
        let found = api
            .collect((!whole_cluster).then_some(cfg.allowed_namespaces.as_slice()))
            .await?;
        let mut submission = build_submission(&self.cluster_ref, found.resources, observed_at)?;
        let images_sent = submission.resources.iter().any(|resource| !resource.images.is_empty() || !resource.init_images.is_empty());
        let mut sent = send_snapshot(&cfg.gateway_origin, &self.cluster_ref, &self.principal, &submission).await;
        // A Core from before image names existed drops them and then refuses the digest, and in a large
        // cluster they can be what makes the snapshot too big. The objects matter more than the names.
        let refused = |reason: &String| {
            reason.starts_with("snapshot rejected (HTTP 4") || reason.starts_with("the snapshot of ")
        };
        let without_images = images_sent && sent.as_ref().is_err_and(refused);
        if without_images {
            submission.resources.iter_mut().for_each(|resource| {
                resource.images.clear();
                resource.init_images.clear();
            });
            submission = build_submission(&self.cluster_ref, submission.resources, observed_at)?;
            sent = send_snapshot(&cfg.gateway_origin, &self.cluster_ref, &self.principal, &submission).await;
        }
        sent?;
        Ok(json!({
            "event": "observer_snapshot_delivered",
            "generation": submission.generation_sequence,
            "resources": submission.resources.len(),
            "images_left_out": without_images,
            "not_permitted": found.not_permitted,
            "execution_authority": false
        }))
    }
}

/// Delivers one snapshot, writes the result to the log, and returns when to try again.
async fn deliver_and_log(delivery: &Result<Delivery, String>, cfg: &InformerServeConfig) -> Duration {
    let outcome = match delivery {
        Ok(delivery) => delivery.deliver(cfg).await,
        Err(reason) => Err(reason.clone()),
    };
    match outcome {
        Ok(line) => {
            println!("{line}");
            SNAPSHOT_INTERVAL
        }
        Err(reason) => {
            println!(
                "{}",
                json!({
                    "event": "observer_snapshot_failed",
                    "reason": reason,
                    "execution_authority": false
                })
            );
            RETRY_INTERVAL
        }
    }
}

fn write_spool_heartbeat(cfg: &InformerServeConfig, cycle: u64, api_token_present: bool) {
    let spool_dir = Path::new("/spool");
    if !spool_dir.is_dir() {
        return;
    }
    let now_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u64, |d| d.as_secs());
    let payload = json!({
        "service": "fdai-aks-observer",
        "mode": "informer-serve",
        "cycle": cycle,
        "unix_s": now_s,
        "lease_name": cfg.lease_name,
        "lease_namespace": cfg.lease_namespace,
        "auth_profile": cfg.auth_profile,
        "rbac_profile": cfg.rbac_profile,
        "allowed_namespaces": cfg.allowed_namespaces,
        "k8s_projected_token_present": api_token_present,
        "execution_authority": false
    });
    if let Ok(bytes) = serde_json::to_vec(&payload) {
        let _ = std::fs::write(spool_dir.join("heartbeat.json"), bytes);
    }
}

/// Kubernetes stops a Pod with SIGTERM. A first process that doesn't handle it is killed only after
/// the whole grace period.
async fn stop_signal() {
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = terminate => {}
    }
}

async fn run_informer_serve(args: &[String]) -> Result<String, String> {
    let cfg = parse_informer_serve_args(args)?;
    let api_token_present = Path::new("/api-identity/token").is_file();
    let api_ca_present = Path::new("/api-identity/ca.crt").is_file();
    let entra_token_present = Path::new("/var/run/secrets/azure/tokens/azure-identity-token").is_file();
    let k8s_host = std::env::var("KUBERNETES_SERVICE_HOST").unwrap_or_default();

    let startup_line = json!({
        "event": "observer_informer_started",
        "lease_name": cfg.lease_name,
        "lease_namespace": cfg.lease_namespace,
        "gateway_origin": cfg.gateway_origin,
        "auth_profile": cfg.auth_profile,
        "rbac_profile": cfg.rbac_profile,
        "allowed_namespaces": cfg.allowed_namespaces,
        "k8s_api_host_configured": !k8s_host.is_empty(),
        "k8s_projected_token_present": api_token_present,
        "k8s_ca_present": api_ca_present,
        "entra_federated_token_present": entra_token_present,
        "execution_authority": false
    })
    .to_string();

    write_spool_heartbeat(&cfg, 1, api_token_present);
    let delivery = Delivery::from_env();
    if cfg.once {
        let Ok(delivery) = &delivery else {
            return Ok(startup_line);
        };
        return Ok(format!("{startup_line}\n{}", delivery.deliver(&cfg).await?));
    }

    println!("{startup_line}");

    // Runs next to the heartbeat and the stop signal, so a slow delivery holds up neither.
    let deliveries = async {
        loop {
            tokio::time::sleep(deliver_and_log(&delivery, &cfg).await).await;
        }
    };
    tokio::pin!(deliveries);
    let stop = stop_signal();
    tokio::pin!(stop);
    let mut cycle: u64 = 1;
    let mut ticker = tokio::time::interval(Duration::from_secs(30));
    ticker.tick().await;

    loop {
        tokio::select! {
            () = &mut deliveries => {}
            _ = ticker.tick() => {
                cycle = cycle.saturating_add(1);
                let token_ok = Path::new("/api-identity/token").is_file();
                write_spool_heartbeat(&cfg, cycle, token_ok);
                println!(
                    "{}",
                    json!({
                        "event": "observer_heartbeat",
                        "cycle": cycle,
                        "lease_name": cfg.lease_name,
                        "k8s_projected_token_present": token_ok,
                        "execution_authority": false
                    })
                );
            }
            () = &mut stop => {
                return Ok(json!({
                    "event": "observer_informer_stopped",
                    "reason": "signal",
                    "cycles": cycle,
                    "execution_authority": false
                }).to_string());
            }
        }
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exit_code = match run_cli(&args).await {
        Ok(out) => {
            println!("{out}");
            0
        }
        Err(err) => {
            eprintln!("fdai-aks-observer error: {err}");
            1
        }
    };
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}

async fn run_cli(args: &[String]) -> Result<String, String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Err(String::from(
            "usage: fdai-aks-observer [--self-test | render <spec.json> | preflight-capacity <req.json> | audit-iam <bindings.json> | push-once <https-gateway-url> <cluster-ref> <principal> <batch.json>]",
        ));
    };

    match cmd {
        "--self-test" | "--check" => Ok(String::from(
            "OBSERVER_CLI_READY runtime=pure-rust tls=https-only placement_default=user_or_ops_pool_preferred workload_default=informer_deployment auth_default=entra_workload_identity execution_authority=false",
        )),
        "render" => {
            let path = args.get(1).ok_or_else(|| String::from("missing <spec.json>"))?;
            let spec: ObserverInstallationSpec = read_json_file(path)?;
            let bundle = render_observer_bundle(&spec).map_err(String::from)?;
            serde_json::to_string_pretty(&bundle).map_err(|e| e.to_string())
        }
        "preflight-capacity" => {
            let path = args.get(1).ok_or_else(|| String::from("missing <req.json>"))?;
            let req: CapacityPreflightRequest = read_json_file(path)?;
            let verdict = evaluate_node_capacity(&req).map_err(String::from)?;
            serde_json::to_string_pretty(&verdict).map_err(|e| e.to_string())
        }
        "audit-iam" => {
            let path = args.get(1).ok_or_else(|| String::from("missing <bindings.json>"))?;
            let bindings: Vec<AzureIamBindingObservation> = read_json_file(path)?;
            let report = audit_azure_iam_posture(&bindings);
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
        }
        "recommend" => {
            let path = args.get(1).ok_or_else(|| String::from("missing <topology.json>"))?;
            let input: RuntimeClusterTopologyInput = read_json_file(path)?;
            let rec = recommend_runtime_deployment_options(&input).map_err(String::from)?;
            serde_json::to_string_pretty(&rec).map_err(|e| e.to_string())
        }
        "configure" => {
            let topo_path = args.get(1).ok_or_else(|| String::from("missing <topology.json>"))?;
            let sel_path = args.get(2).ok_or_else(|| String::from("missing <selection.json>"))?;
            let input: RuntimeClusterTopologyInput = read_json_file(topo_path)?;
            let selection: RuntimeDeploymentSelection = read_json_file(sel_path)?;
            let plan = configure_runtime_deployment(&input, &selection).map_err(String::from)?;
            serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())
        }
        "verify-plan" => {
            let topo_path = args.get(1).ok_or_else(|| String::from("missing <topology.json>"))?;
            let plan_path = args.get(2).ok_or_else(|| String::from("missing <plan.json>"))?;
            let input: RuntimeClusterTopologyInput = read_json_file(topo_path)?;
            let plan: ConfiguredDeploymentPlan = read_json_file(plan_path)?;
            verify_configured_deployment_plan(&plan, &input).map_err(String::from)?;
            serde_json::to_string_pretty(&json!({
                "verified": true,
                "plan_digest": plan.plan_digest,
                "ready_for_cluster_apply": plan.ready_for_cluster_apply,
                "pending_binding_fields": plan.pending_binding_fields,
                "execution_authority": false
            }))
            .map_err(|e| e.to_string())
        }
        "push-once" => {
            let gateway_url = args
                .get(1)
                .ok_or_else(|| String::from("missing <https-gateway-url>"))?;
            let cluster_ref = args
                .get(2)
                .ok_or_else(|| String::from("missing <cluster-ref>"))?;
            let principal = args
                .get(3)
                .ok_or_else(|| String::from("missing <principal>"))?;
            let batch_path = args
                .get(4)
                .ok_or_else(|| String::from("missing <batch.json>"))?;
            push_once(gateway_url, cluster_ref, principal, batch_path).await
        }
        "push-snapshot" => {
            let gateway_url = args
                .get(1)
                .ok_or_else(|| String::from("missing <https-gateway-url>"))?;
            let cluster_ref = args
                .get(2)
                .ok_or_else(|| String::from("missing <cluster-ref>"))?;
            let principal = args
                .get(3)
                .ok_or_else(|| String::from("missing <principal>"))?;
            let snap_path = args
                .get(4)
                .ok_or_else(|| String::from("missing <snapshot.json>"))?;
            push_snapshot(gateway_url, cluster_ref, principal, snap_path).await
        }
        "probe" => {
            let gateway_url = args
                .get(1)
                .ok_or_else(|| String::from("missing <https-gateway-url>"))?;
            let cluster_ref = args
                .get(2)
                .ok_or_else(|| String::from("missing <cluster-ref>"))?;
            let principal = args
                .get(3)
                .ok_or_else(|| String::from("missing <principal>"))?;
            let nonce = args.get(4).map_or("preflight", String::as_str);
            run_probe(gateway_url, cluster_ref, principal, nonce).await
        }
        "informer-serve" => run_informer_serve(&args[1..]).await,
        other => Err(format!("unknown subcommand '{other}'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn self_test_tls_url_guard_and_principal_selection_work() -> Result<(), String> {
        let out = run_cli(&[String::from("--self-test")]).await?;
        assert!(out.contains("OBSERVER_CLI_READY"));
        assert!(out.contains("tls=https-only"));
        assert!(out.contains("execution_authority=false"));

        // RT-05: plaintext HTTP, userinfo, and IMDS MUST be rejected
        assert!(validate_gateway_base_url("https://gw.internal.fdai.local:8443").is_ok());
        assert!(validate_gateway_base_url("http://gw.internal.fdai.local:8443").is_err());
        assert!(validate_gateway_base_url("https://169.254.169.254:443").is_err());
        assert!(validate_gateway_base_url("https://user:pass@gw.internal.fdai.local:8443").is_err());

        let (h1, _) = auth_header_for_principal("entra:tenant1:client1")?;
        assert_eq!(h1, HEADER_WORKLOAD_PRINCIPAL);
        let (h2, _) = auth_header_for_principal(
            "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )?;
        assert_eq!(h2, HEADER_CLIENT_CERT_SHA256);
        assert!(auth_header_for_principal("bearer:raw").is_err());

        // informer-serve must accept the exact Deployment manifest args and enforce https-only
        let serve_out = run_cli(&[
            String::from("informer-serve"),
            String::from("--gateway-origin"),
            String::from("https://connector-gw.internal.fdai.local:8443"),
            String::from("--auth-profile"),
            String::from("entra_workload_identity"),
            String::from("--rbac-profile"),
            String::from("namespace_scoped_allowlist"),
            String::from("--lease-name"),
            String::from("fdai-observer-test"),
            String::from("--lease-namespace"),
            String::from("fdai-observer"),
            String::from("--allowed-namespaces"),
            String::from("default,prod"),
            String::from("--once"),
        ])
        .await?;
        assert!(serve_out.contains("observer_informer_started"));
        assert!(serve_out.contains("\"execution_authority\":false"));
        assert!(run_cli(&[
            String::from("informer-serve"),
            String::from("--gateway-origin"),
            String::from("http://insecure.local:80"),
            String::from("--once"),
        ])
        .await
        .is_err());
        Ok(())
    }
}
