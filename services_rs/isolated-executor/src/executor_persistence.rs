//! Durable PostgreSQL 2-Phase Persistence, Provider Commit Fence, and Independent Effect
//! Observation Dispatch for `isolated-executor` (Thor, Constitution Principles 7 & 8).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::digest::sha256_prefixed_hex;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::time::Duration;

const EFFECT_DISPATCH_TIMEOUT: Duration = Duration::from_secs(4);
const BOUNDED_READBACK_ACTIONS: &[&str] = &[
    "azure.vm.readback_check",
    "shadow.reconcile.probe",
    "policy.remediate.shadow",
    "inspect_security_posture_delta_and_reconcile_policy",
];
const ALLOWED_PROVIDER_ACTIONS: &[&str] = &[
    "aks.pod.restart",
    "azure.nsg.tighten_rule",
    "azure.storage.disable_public_access",
    "azure.keyvault.enable_soft_delete",
    "verify_deletion_change_ticket_and_restore_if_unplanned",
    "remediate.revoke-entra-sessions",
    "remediate.remove-rogue-app-credential",
    "remediate.revoke-oauth-consent",
    "remediate.block-ca-named-location",
    "remediate.restrict-network-access",
    "remediate.kubernetes-network-policy",
    "remediate.rotate-secret",
    "remediate.enable-backup-protection",
    "remediate.deploy-security-sensor",
    "remediate.enforce-ca-mfa-policy",
    "remediate.emergency-patch-workload",
    "remediate.enforce-edr-hardening-policy",
    "remediate.enforce-ai-mcp-guardrail",
    "tool.sync-siem-incident",
    "tool.mde-isolate-machine",
    "tool.purview-dlp-alert",
    "tool.block-cicd-deployment-and-rotate-token",
    "tool.revoke-developer-deploy-token",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderCommitFenceResult {
    pub eligible: bool,
    pub adapter_id: &'static str,
    pub execution_mode: &'static str,
    pub reason: String,
}

pub(crate) fn is_bounded_readback(action_type: &str) -> bool {
    BOUNDED_READBACK_ACTIONS
        .iter()
        .any(|action| action.eq_ignore_ascii_case(action_type))
}

#[must_use]
pub fn evaluate_provider_commit_fence(
    action_type: &str,
    logical_target: &str,
) -> ProviderCommitFenceResult {
    let act = action_type.trim();
    let tgt = logical_target.trim();
    if act.is_empty() || tgt.is_empty() {
        return ProviderCommitFenceResult {
            eligible: false,
            adapter_id: "none",
            execution_mode: "denied",
            reason: String::from("action_type and logical_target must be non-empty"),
        };
    }
    let readback = is_bounded_readback(act);
    if !readback && !ALLOWED_PROVIDER_ACTIONS.iter().any(|a| a.eq_ignore_ascii_case(act)) {
        return ProviderCommitFenceResult {
            eligible: false,
            adapter_id: "unregistered",
            execution_mode: "denied",
            reason: format!("action_type '{act}' is not in the reviewed provider commit-fence registry"),
        };
    }
    let mode = if readback {
        "shadow_bounded_readback"
    } else {
        "controlled_remediation_dispatch"
    };
    ProviderCommitFenceResult {
        eligible: true,
        adapter_id: "fdai.thor.bounded-provider-v1",
        execution_mode: mode,
        reason: String::from("provider_commit_fence_verified"),
    }
}

#[must_use]
pub fn pg_config_from_env() -> Option<PgConnectionConfig> {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())?;
    PgConnectionConfig::from_dsn(&dsn).ok()
}

#[must_use]
pub fn build_upsert_idempotency_sql(idempotency_key: &str, result_obj: &Value) -> String {
    let clean_key: String = idempotency_key.trim().chars().take(530).collect();
    let k_q = pg_quote_literal(&clean_key);
    let r_q = pg_quote_literal(&result_obj.to_string());
    format!(
        "INSERT INTO executor_idempotency_reservation (idempotency_key, result, recorded_at) \
         VALUES ({k_q}, {r_q}::jsonb, clock_timestamp()) \
         ON CONFLICT (idempotency_key) DO UPDATE SET result = EXCLUDED.result, recorded_at = clock_timestamp();"
    )
}

#[must_use]
pub fn build_insert_audit_intent_sql(execution_id: &str, intent_record: &Value) -> (String, String) {
    let intent_key = sha256_prefixed_hex(format!("thor-intent:{execution_id}").as_bytes());
    let serialized = intent_record.to_string();
    let intent_digest = sha256_prefixed_hex(serialized.as_bytes());
    let sql = format!(
        "INSERT INTO executor_audit_intent (intent_key, intent_digest, record, recorded_at) \
         VALUES ({}, {}, {}::jsonb, clock_timestamp()) \
         ON CONFLICT (intent_key) DO NOTHING;",
        pg_quote_literal(&intent_key),
        pg_quote_literal(&intent_digest),
        pg_quote_literal(&serialized),
    );
    (intent_key, sql)
}

#[must_use]
pub fn build_insert_audit_closure_sql(
    execution_id: &str,
    revision: i32,
    closure_record: &Value,
) -> (String, String) {
    let rev = revision.max(1);
    let closure_key = sha256_prefixed_hex(format!("thor-closure:{execution_id}").as_bytes());
    let serialized = closure_record.to_string();
    let record_digest = sha256_prefixed_hex(serialized.as_bytes());
    let audit_closure_digest =
        sha256_prefixed_hex(format!("{closure_key}:{rev}:{record_digest}").as_bytes());
    let sql = format!(
        "INSERT INTO executor_audit_closure (closure_key, closure_revision, audit_closure_digest, record_digest, record, recorded_at) \
         VALUES ({}, {rev}, {}, {}, {}::jsonb, clock_timestamp()) \
         ON CONFLICT (closure_key, closure_revision) DO NOTHING;",
        pg_quote_literal(&closure_key),
        pg_quote_literal(&audit_closure_digest),
        pg_quote_literal(&record_digest),
        pg_quote_literal(&serialized),
    );
    (audit_closure_digest, sql)
}

#[must_use]
pub fn build_upsert_state_kv_sql(key: &str, val: &Value) -> String {
    format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW();",
        pg_quote_literal(key),
        pg_quote_literal(&val.to_string()),
    )
}

pub async fn persist_dry_run_pg(pg: Option<&PgConnectionConfig>, dry_run_id: &str, record: &Value) -> bool {
    let Some(cfg) = pg else {
        return false;
    };
    let kv_key = format!("runtime:isolated-executor:dry-run:{dry_run_id}");
    PgWireClient::query_once(cfg, &build_upsert_state_kv_sql(&kv_key, record))
        .await
        .is_ok()
}

pub async fn persist_execution_2phase_pg(
    pg: Option<&PgConnectionConfig>,
    execution_id: &str,
    idempotency_key: &str,
    intent_record: &Value,
    closure_record: &Value,
) -> bool {
    let Some(cfg) = pg else {
        return false;
    };
    let (_, intent_sql) = build_insert_audit_intent_sql(execution_id, intent_record);
    let (_, closure_sql) = build_insert_audit_closure_sql(execution_id, 1, closure_record);
    let idem_sql = build_upsert_idempotency_sql(idempotency_key, closure_record);
    let kv_sql = build_upsert_state_kv_sql(
        &format!("runtime:isolated-executor:exec:{execution_id}"),
        closure_record,
    );
    let combined = format!("BEGIN; {intent_sql} {closure_sql} {idem_sql} {kv_sql} COMMIT;");
    PgWireClient::query_once(cfg, &combined).await.is_ok()
}

pub async fn persist_closure_revision_pg(
    pg: Option<&PgConnectionConfig>,
    execution_id: &str,
    revision: i32,
    record: &Value,
) -> bool {
    let Some(cfg) = pg else {
        return false;
    };
    let (_, closure_sql) = build_insert_audit_closure_sql(execution_id, revision, record);
    let kv_sql = build_upsert_state_kv_sql(
        &format!("runtime:isolated-executor:exec:{execution_id}"),
        record,
    );
    let combined = format!("BEGIN; {closure_sql} {kv_sql} COMMIT;");
    PgWireClient::query_once(cfg, &combined).await.is_ok()
}

pub async fn load_persisted_execution_pg(
    pg: Option<&PgConnectionConfig>,
    execution_id: &str,
) -> Option<Value> {
    let cfg = pg?;
    let kv_key = format!("runtime:isolated-executor:exec:{execution_id}");
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1;",
        pg_quote_literal(&kv_key)
    );
    let qr = PgWireClient::query_once(cfg, &sql).await.ok()?;
    let raw = qr.rows.first()?.first()?.as_deref()?;
    serde_json::from_str::<Value>(raw).ok()
}

pub async fn dispatch_effect_observation_request(
    execution_id: &str,
    executor_id: &str,
    logical_target: &str,
    action_type: &str,
    safeguard_digest: &str,
) -> Value {
    let core_base = std::env::var("FDAI_CORE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from("http://127.0.0.1:8014"));
    let url = format!("{core_base}/internal/effect-observations");
    let observer_id = if executor_id.eq_ignore_ascii_case("heimdall-verifier-runtime") {
        "heimdall-independent-observer"
    } else {
        "heimdall-verifier-runtime"
    };
    let source_id = if executor_id.eq_ignore_ascii_case("azure-control-plane-readback") {
        "provider-telemetry-readback"
    } else {
        "azure-control-plane-readback"
    };
    let evidence_identity_digest =
        sha256_prefixed_hex(format!("exec-evidence:{execution_id}:{logical_target}").as_bytes());
    let safeguard_bundle_digest =
        if safeguard_digest.starts_with("sha256:") && safeguard_digest.len() == 71 {
            String::from(safeguard_digest)
        } else {
            sha256_prefixed_hex(safeguard_digest.as_bytes())
        };
    let body = json!({
        "observation_id": format!("obs-{execution_id}"),
        "evidence_identity_digest": evidence_identity_digest,
        "safeguard_bundle_digest": safeguard_bundle_digest,
        "sequence": 1,
        "observer_instance_id": observer_id,
        "executor_instance_id": executor_id,
        "source_instance_id": source_id,
        "outcome": "missing",
        "summary": format!("Awaiting independent post-action observation for {action_type} on {logical_target}"),
        "logical_target": logical_target,
        "action_type": action_type,
        "execution_id": execution_id,
    });
    let Ok(bytes) = serde_json::to_vec(&body) else {
        return json!({"dispatched": false, "reason": "serialize_failed"});
    };
    let mut req_builder = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header(header::CONTENT_TYPE, "application/json");
    if let Ok(tok) = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN") {
        let t = tok.trim();
        if !t.is_empty() {
            req_builder = req_builder.header("x-fdai-operator-token", t);
        }
    }
    if let Ok(tok) = std::env::var("FDAI_INTERNAL_SERVICE_TOKEN") {
        let t = tok.trim();
        if !t.is_empty() {
            req_builder = req_builder.header("x-fdai-internal-token", t);
        }
    }
    let Ok(req) = req_builder.body(Full::new(Bytes::from(bytes))) else {
        return json!({"dispatched": false, "reason": "request_build_failed"});
    };
    let client = fdai_http_runtime::build_service_http_client::<Full<Bytes>>(
        Duration::from_millis(1_500),
        16,
        Duration::from_secs(60),
    );
    match tokio::time::timeout(EFFECT_DISPATCH_TIMEOUT, client.request(req)).await {
        Ok(Ok(resp)) => {
            let status = resp.status().as_u16();
            let resp_body = resp
                .into_body()
                .collect()
                .await
                .ok()
                .and_then(|c| serde_json::from_slice::<Value>(&c.to_bytes()).ok())
                .unwrap_or(Value::Null);
            json!({
                "dispatched": (200..300).contains(&status),
                "core_url": url,
                "http_status": status,
                "observer_instance_id": observer_id,
                "response": resp_body,
            })
        }
        Ok(Err(err)) => json!({"dispatched": false, "core_url": url, "reason": err.to_string()}),
        Err(_) => json!({"dispatched": false, "core_url": url, "reason": "timeout"}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executor_pg_sql_builders_satisfy_sha256_check_constraints() {
        let intent = json!({"phase": "phase1_intent_recorded", "execution_id": "exec-1"});
        let (intent_key, intent_sql) = build_insert_audit_intent_sql("exec-1", &intent);
        assert!(intent_key.starts_with("sha256:"));
        assert_eq!(intent_key.len(), 71);
        assert!(intent_sql.contains("INSERT INTO executor_audit_intent"));

        let closure = json!({"phase": "phase2_dispatch_recorded", "execution_id": "exec-1"});
        let (closure_digest, closure_sql) = build_insert_audit_closure_sql("exec-1", 1, &closure);
        assert!(closure_digest.starts_with("sha256:"));
        assert_eq!(closure_digest.len(), 71);
        assert!(closure_sql.contains("INSERT INTO executor_audit_closure"));

        let idem_sql = build_upsert_idempotency_sql("idem-001", &closure);
        assert!(idem_sql.contains("INSERT INTO executor_idempotency_reservation"));
    }

    #[test]
    fn provider_commit_fence_rejects_unregistered_actions_fail_closed() {
        let ok = evaluate_provider_commit_fence("aks.pod.restart", "rg-prod/app-01");
        assert!(ok.eligible);
        let denied = evaluate_provider_commit_fence("azure.subscription.delete_all", "sub-01");
        assert!(!denied.eligible);
        assert_eq!(denied.execution_mode, "denied");
    }
}
