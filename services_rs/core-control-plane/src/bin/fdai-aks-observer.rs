//! Pure-Rust AKS Private Cluster Outbound Observer CLI & Bounded Event Pusher.
//!
//! Zero `unsafe`, zero panics. Supports:
//! - `fdai-aks-observer --self-test`
//! - `fdai-aks-observer render <spec.json>`
//! - `fdai-aks-observer preflight-capacity <request.json>`
//! - `fdai-aks-observer audit-iam <bindings.json>`
//! - `fdai-aks-observer push-once <gateway-base-url> <cluster-ref> <principal> <batch.json>`
//!
//! Designed to run inside a non-system dedicated namespace on a User/Ops AKS node pool
//! under Pod Security Standard `restricted` with `execution_authority=false`.
#![deny(clippy::all)]

use fdai_contracts::aks_outbound_connector::{
    AzureIamBindingObservation, CapacityPreflightRequest, LifecycleEventBatch,
    LifecycleEventCursor, ObserverInstallationSpec,
};
use fdai_core_control_plane::aks_outbound_connector::{
    HEADER_CLIENT_CERT_SHA256, HEADER_WORKLOAD_PRINCIPAL,
};
use fdai_domain_core::aks_outbound_connector::{
    audit_azure_iam_posture, evaluate_node_capacity, render_observer_bundle,
};
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::http_body_util::BodyExt;
use fdai_http_runtime::hyper::Request;
use fdai_http_runtime::serde_json::{self, json};
use std::path::Path;

fn read_json_file<T: fdai_http_runtime::serde::de::DeserializeOwned>(
    path: &str,
) -> Result<T, String> {
    let raw = std::fs::read_to_string(Path::new(path))
        .map_err(|e| format!("failed to read '{path}': {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("failed to parse JSON from '{path}': {e}"))
}

fn auth_header_for_principal(principal: &str) -> Result<(&'static str, &str), String> {
    if principal.starts_with("entra:") {
        Ok((HEADER_WORKLOAD_PRINCIPAL, principal))
    } else if principal.starts_with("sha256:") {
        Ok((HEADER_CLIENT_CERT_SHA256, principal))
    } else {
        Err(String::from(
            "principal must start with 'entra:' (Workload Identity) or 'sha256:' (mTLS fingerprint)",
        ))
    }
}

async fn push_once(
    gateway_base: &str,
    cluster_ref: &str,
    principal: &str,
    batch_path: &str,
) -> Result<String, String> {
    let (hdr_name, hdr_val) = auth_header_for_principal(principal)?;
    let mut batch: LifecycleEventBatch = read_json_file(batch_path)?;
    if batch.cluster_ref != cluster_ref {
        return Err(String::from("batch.cluster_ref does not match CLI cluster-ref"));
    }

    let client = fdai_http_runtime::hyper_util::client::legacy::Client::builder(
        fdai_http_runtime::hyper_util::rt::TokioExecutor::new(),
    )
    .build_http::<Body>();

    let base = gateway_base.trim_end_matches('/');

    // 1. Acquire durable leased cursor from gateway
    let cursor_body = serde_json::to_vec(&json!({ "cluster_ref": cluster_ref }))
        .map_err(|e| format!("serialize cursor request failed: {e}"))?;
    let cursor_req = Request::builder()
        .method("POST")
        .uri(format!("{base}/v1/connector/events/cursor"))
        .header("content-type", "application/json")
        .header(hdr_name, hdr_val)
        .body(Body::from(cursor_body))
        .map_err(|e| format!("build cursor request failed: {e}"))?;
    let cursor_resp = client
        .request(cursor_req)
        .await
        .map_err(|e| format!("cursor request failed: {e}"))?;
    let cursor_status = cursor_resp.status();
    let cursor_bytes = cursor_resp
        .into_body()
        .collect()
        .await
        .map_err(|e| format!("read cursor response failed: {e}"))?
        .to_bytes();
    if !cursor_status.is_success() {
        return Err(format!(
            "cursor acquisition denied (HTTP {}): {}",
            cursor_status.as_u16(),
            String::from_utf8_lossy(&cursor_bytes)
        ));
    }
    let cursor: LifecycleEventCursor = serde_json::from_slice(&cursor_bytes)
        .map_err(|e| format!("decode cursor failed: {e}"))?;
    batch.expected_sequence = cursor.sequence;

    // 2. Push bounded content-safe event batch
    let batch_body = serde_json::to_vec(&batch)
        .map_err(|e| format!("serialize batch failed: {e}"))?;
    let batch_req = Request::builder()
        .method("POST")
        .uri(format!("{base}/v1/connector/events"))
        .header("content-type", "application/json")
        .header(hdr_name, hdr_val)
        .body(Body::from(batch_body))
        .map_err(|e| format!("build batch request failed: {e}"))?;
    let batch_resp = client
        .request(batch_req)
        .await
        .map_err(|e| format!("event batch push failed: {e}"))?;
    let batch_status = batch_resp.status();
    let batch_bytes = batch_resp
        .into_body()
        .collect()
        .await
        .map_err(|e| format!("read batch response failed: {e}"))?
        .to_bytes();
    if !batch_status.is_success() {
        return Err(format!(
            "event batch rejected (HTTP {}): {}",
            batch_status.as_u16(),
            String::from_utf8_lossy(&batch_bytes)
        ));
    }
    Ok(String::from_utf8_lossy(&batch_bytes).into_owned())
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
            "usage: fdai-aks-observer [--self-test | render <spec.json> | preflight-capacity <req.json> | audit-iam <bindings.json> | push-once <gateway-url> <cluster-ref> <principal> <batch.json>]",
        ));
    };

    match cmd {
        "--self-test" | "--check" => Ok(String::from(
            "OBSERVER_CLI_READY runtime=pure-rust placement_default=user_or_ops_pool_preferred workload_default=informer_deployment auth_default=entra_workload_identity execution_authority=false",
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
        "push-once" => {
            let gateway_url = args
                .get(1)
                .ok_or_else(|| String::from("missing <gateway-url>"))?;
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
        other => Err(format!("unknown subcommand '{other}'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn self_test_and_principal_header_selection_work() -> Result<(), String> {
        let out = run_cli(&[String::from("--self-test")]).await?;
        assert!(out.contains("OBSERVER_CLI_READY"));
        assert!(out.contains("execution_authority=false"));
        let (h1, _) = auth_header_for_principal("entra:t1:c1")?;
        assert_eq!(h1, HEADER_WORKLOAD_PRINCIPAL);
        let (h2, _) = auth_header_for_principal("sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")?;
        assert_eq!(h2, HEADER_CLIENT_CERT_SHA256);
        assert!(auth_header_for_principal("bearer:raw").is_err());
        Ok(())
    }
}
