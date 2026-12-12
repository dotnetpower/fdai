//! SRP submodule `part6_vm_forensic_danger_zone` for `settings` domain.
//!
//! Exposes Owner-only Dual-Lock Danger Zone configuration and deterministic 3-layer
//! out-of-band VM deployment posture evaluation without granting direct Azure execution authority.

#[allow(unused_imports)]
use super::*;

pub(super) const VM_FORENSIC_DANGER_ZONE_KV_KEY: &str = "settings:iam:vm-forensic-danger-zone:v1";

pub(super) async fn api_settings_iam_vm_forensic_get(State(state): State<AppState>) -> Response {
    let saved = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, VM_FORENSIC_DANGER_ZONE_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };

    let active_policy = saved
        .as_ref()
        .and_then(|v| {
            fdai_domain_core::vm_oob_deployment::validate_vm_forensic_danger_zone_policy(v).ok()
        })
        .unwrap_or_else(
            fdai_domain_core::vm_oob_deployment::default_vm_forensic_danger_zone_policy,
        );
    let tfvars_preview =
        fdai_domain_core::vm_oob_deployment::render_vm_forensic_optin_tfvars_preview(
            &active_policy,
        );

    let (vm_total, private_vm_total, public_vm_total, unknown_vm_total, vm_measured) = if state
        .db
        .is_configured()
    {
        let sql = "SELECT COUNT(*), \
                          COUNT(*) FILTER (WHERE LOWER(COALESCE(properties->'properties'->>'publicNetworkAccess', '')) = 'disabled' \
                                              OR properties->'properties'->'networkProfile'->>'publicIpCount' = '0'), \
                          COUNT(*) FILTER (WHERE LOWER(COALESCE(properties->'properties'->>'publicNetworkAccess', '')) = 'enabled' \
                                              OR (properties->'properties'->'networkProfile'->>'publicIpCount' IS NOT NULL \
                                                  AND properties->'properties'->'networkProfile'->>'publicIpCount' <> '0')) \
                   FROM ontology_resource \
                   WHERE object_type = 'Resource' \
                     AND LOWER(COALESCE(properties->>'resource_type', properties->>'type', '')) LIKE '%virtualmachines%'";
        match state.db.query_single_readonly(sql).await {
            Ok(res) => {
                let row = res.rows.first();
                let total = row
                    .and_then(|r| r.first())
                    .and_then(|c| c.as_deref())
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0);
                let priv_cnt = row
                    .and_then(|r| r.get(1))
                    .and_then(|c| c.as_deref())
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0);
                let pub_cnt = row
                    .and_then(|r| r.get(2))
                    .and_then(|c| c.as_deref())
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0);
                let unk_cnt = (total - priv_cnt - pub_cnt).max(0);
                (
                    Some(total),
                    Some(priv_cnt),
                    Some(pub_cnt),
                    Some(unk_cnt),
                    true,
                )
            }
            Err(_) => (None, None, None, None, false),
        }
    } else {
        (None, None, None, None, false)
    };

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if saved.is_some() { "postgres-direct" } else { "default-fail-closed" },
            "domain": "settings",
            "panel": "settings-iam",
            "measurement_status": if vm_measured { "measured" } else { "not-measured" },
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "policy": active_policy,
            "tfvars_preview": tfvars_preview,
            "opt_in_terraform_module": "infra/modules/vm-forensic-snapshot-rbac",
            "observed_vm_inventory": {
                "measurement_status": if vm_measured { "measured" } else { "not-measured" },
                "vm_total": vm_total,
                "private_network_vm_total": private_vm_total,
                "public_network_vm_total": public_vm_total,
                "unknown_network_vm_total": unknown_vm_total
            },
            "detection_layers": [
                {
                    "id": "layer1_control_plane",
                    "name": "Azure Activity Log & Resource Graph Delta",
                    "owner_agent": "Huginn",
                    "azure_role": "FDAI Reader",
                    "private_network_ready": true
                },
                {
                    "id": "layer2_data_plane_fim",
                    "name": "SSH / Bastion / Serial Console & AMA File Integrity Monitoring",
                    "owner_agent": "Heimdall",
                    "azure_role": "FDAI Reader + AMPLS Private Link",
                    "private_network_ready": true
                },
                {
                    "id": "layer3_attestation_and_blind_spot",
                    "name": "Signed IaC Deployment Attestation & AMA Heartbeat Tampering Guard",
                    "owner_agent": "Heimdall",
                    "azure_role": "FDAI Reader",
                    "private_network_ready": true
                }
            ],
            "constitutional_invariants": {
                "iac_verified_zero_touch": true,
                "direct_ssh_allowed": false,
                "public_sas_allowed": false,
                "retain_raw_source": false,
                "dual_lock_required": true,
                "execution_authority": false
            }
        }),
    )
}

fn now_unix_epoch_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Fail-closed Owner role & actor verification for Danger Zone policy mutations.
/// Rejects missing or non-Owner roles and requires a sanitized actor id or Authorization header.
fn require_verified_owner_actor(headers: &HeaderMap) -> Result<String, &'static str> {
    let role = headers
        .get("x-fdai-actor-role")
        .or_else(|| headers.get("x-fdai-role"))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    match role.as_deref() {
        Some("owner") => {}
        _ => return Err("owner_role_required"),
    }
    let actor_id = headers
        .get("x-fdai-actor-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= MAX_ID_LEN && !has_control_chars(s))
        .map(ToOwned::to_owned);
    if let Some(actor) = actor_id {
        return Ok(actor);
    }
    if extract_auth(headers).is_some() {
        return Ok(String::from("verified-bearer-owner"));
    }
    Err("owner_actor_identity_required")
}

pub(super) async fn api_settings_iam_vm_forensic_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut req): Json<Value>,
) -> Response {
    let verified_actor = match require_verified_owner_actor(&headers) {
        Ok(actor) => actor,
        Err(code) => {
            return settings_json_response(
                StatusCode::FORBIDDEN,
                json!({
                    "error": code,
                    "message": "Danger Zone VM forensic opt-in policy requires verified Owner role and actor identity",
                    "validated": false,
                    "persisted": false,
                    "direct_infra_mutation_blocked": true,
                    "execution_authority": false
                }),
            );
        }
    };

    if validate_policy_object(&req).is_err() || req.to_string().len() > MAX_POLICY_BYTES {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "payload_too_large_or_too_deep",
                "message": "Danger Zone policy payload exceeds allowed JSON depth or byte limit",
                "validated": false,
                "persisted": false,
                "direct_infra_mutation_blocked": true,
                "execution_authority": false
            }),
        );
    }

    if let Some(obj) = req.as_object_mut() {
        let enabled = obj.get("enabled").and_then(Value::as_bool).unwrap_or(false);
        if enabled
            && obj
                .get("granted_at_epoch_s")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                == 0
        {
            obj.insert(
                String::from("granted_at_epoch_s"),
                json!(now_unix_epoch_s()),
            );
        }
    }

    let validated =
        match fdai_domain_core::vm_oob_deployment::validate_vm_forensic_danger_zone_policy(&req) {
            Ok(v) => v,
            Err(reason) => {
                return settings_json_response(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({
                        "error": "invalid_vm_forensic_danger_zone_policy",
                        "message": reason,
                        "validated": false,
                        "persisted": false,
                        "direct_infra_mutation_blocked": true,
                        "execution_authority": false
                    }),
                );
            }
        };

    let tfvars_preview =
        fdai_domain_core::vm_oob_deployment::render_vm_forensic_optin_tfvars_preview(&validated);

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-iam-vm-forensic-danger-zone");
        match state
            .db
            .execute_audited_kv_mutation(
                VM_FORENSIC_DANGER_ZONE_KV_KEY,
                &validated.to_string(),
                &verified_actor,
                "settings.iam.vm_forensic_danger_zone.draft",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-iam",
                        "validated": true,
                        "persisted": true,
                        "verified_actor": verified_actor,
                        "direct_infra_mutation_blocked": true,
                        "execution_authority": false,
                        "policy": validated,
                        "tfvars_preview": tfvars_preview,
                        "receipt": receipt
                    }),
                );
            }
            Err(error) => return settings_persistence_failure("settings-iam", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "local-validator",
            "domain": "settings",
            "panel": "settings-iam",
            "validated": true,
            "persisted": false,
            "verified_actor": verified_actor,
            "direct_infra_mutation_blocked": true,
            "execution_authority": false,
            "policy": validated,
            "tfvars_preview": tfvars_preview,
            "reason": "PostgreSQL mutations disabled or offline; validated Danger Zone draft only (zero direct Azure mutation)."
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct VmForensicEvaluateRequest {
    pub(super) signal: Value,
    #[serde(default)]
    pub(super) vm_meta: Value,
    #[serde(default)]
    pub(super) policy_override: Option<Value>,
}

pub(super) async fn api_settings_iam_vm_forensic_evaluate(
    State(state): State<AppState>,
    Json(req): Json<VmForensicEvaluateRequest>,
) -> Response {
    if !req.signal.is_object() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_signal_payload",
                "message": "signal must be a JSON object",
                "execution_authority": false
            }),
        );
    }
    if !(req.vm_meta.is_object() || req.vm_meta.is_null()) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_vm_meta_payload",
                "message": "vm_meta must be a JSON object or null",
                "execution_authority": false
            }),
        );
    }
    if validate_policy_object(&req.signal).is_err()
        || req.signal.to_string().len() > MAX_POLICY_BYTES
        || (req.vm_meta.is_object()
            && (validate_policy_object(&req.vm_meta).is_err()
                || req.vm_meta.to_string().len() > MAX_POLICY_BYTES))
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "payload_too_large_or_too_deep",
                "message": "evaluate request exceeds allowed JSON depth or byte limit",
                "execution_authority": false
            }),
        );
    }
    let policy = if let Some(override_val) = req.policy_override {
        if validate_policy_object(&override_val).is_err()
            || override_val.to_string().len() > MAX_POLICY_BYTES
        {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "payload_too_large_or_too_deep",
                    "message": "policy_override exceeds allowed JSON depth or byte limit",
                    "execution_authority": false
                }),
            );
        }
        match fdai_domain_core::vm_oob_deployment::validate_vm_forensic_danger_zone_policy(
            &override_val,
        ) {
            Ok(v) => v,
            Err(reason) => {
                return settings_json_response(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({
                        "error": "invalid_vm_forensic_danger_zone_policy",
                        "message": reason,
                        "execution_authority": false
                    }),
                );
            }
        }
    } else if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, VM_FORENSIC_DANGER_ZONE_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
            .and_then(|v| {
                fdai_domain_core::vm_oob_deployment::validate_vm_forensic_danger_zone_policy(&v)
                    .ok()
            })
            .unwrap_or_else(
                fdai_domain_core::vm_oob_deployment::default_vm_forensic_danger_zone_policy,
            )
    } else {
        fdai_domain_core::vm_oob_deployment::default_vm_forensic_danger_zone_policy()
    };

    let posture = fdai_domain_core::vm_oob_deployment::evaluate_vm_deployment_posture(&req.signal);
    let gate = fdai_domain_core::vm_oob_deployment::evaluate_vm_forensic_trigger_gate(
        &posture,
        &policy,
        &req.vm_meta,
    );
    let vm_rid = req
        .vm_meta
        .get("vm_resource_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let heimdall_drift_preview =
        fdai_domain_core::vm_oob_deployment::build_heimdall_oob_drift_event(
            &posture, &gate, vm_rid,
        );

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "deterministic-core",
            "domain": "settings",
            "panel": "settings-iam",
            "posture": posture,
            "gate": gate,
            "heimdall_drift_preview": heimdall_drift_preview,
            "policy_applied": policy,
            "execution_authority": false
        }),
    )
}

#[cfg(test)]
mod vm_forensic_danger_zone_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use tower::ServiceExt as _;

    fn offline_state() -> AppState {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        AppState::from_repo_root(root, "http://127.0.0.1:59996".to_string())
    }

    async fn read_json(resp: Response) -> Option<Value> {
        let bytes = resp.into_body().collect().await.ok()?.to_bytes();
        serde_json::from_slice(&bytes).ok()
    }

    #[tokio::test]
    async fn settings_iam_vm_forensic_danger_zone_enforces_dual_lock_and_private_network_invariants(
    ) {
        let app = router().with_state(offline_state());

        let get_req = HttpRequest::builder()
            .method("GET")
            .uri("/api/v4/settings/iam/vm-forensic-danger-zone")
            .body(Body::empty())
            .expect("build GET req");
        let get_resp = app.clone().oneshot(get_req).await.expect("GET oneshot");
        assert_eq!(get_resp.status(), StatusCode::OK);
        let get_json = read_json(get_resp).await.expect("GET json");
        assert_eq!(get_json.pointer("/policy/enabled"), Some(&json!(false)));
        assert_eq!(get_json.pointer("/policy/mode"), Some(&json!("off")));
        assert_eq!(
            get_json.pointer("/constitutional_invariants/direct_ssh_allowed"),
            Some(&json!(false))
        );

        // Missing role header MUST fail closed with 403 Forbidden (RT-VMOOB-01)
        let missing_role_req = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/iam/vm-forensic-danger-zone")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"enabled": false, "mode": "off"}).to_string(),
            ))
            .expect("build missing role PATCH");
        let missing_role_resp = app
            .clone()
            .oneshot(missing_role_req)
            .await
            .expect("missing role PATCH oneshot");
        assert_eq!(missing_role_resp.status(), StatusCode::FORBIDDEN);

        let forbidden_req = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/iam/vm-forensic-danger-zone")
            .header("content-type", "application/json")
            .header("x-fdai-actor-role", "Contributor")
            .header("x-fdai-actor-id", "eng@example.com")
            .body(Body::from(
                json!({"enabled": false, "mode": "off"}).to_string(),
            ))
            .expect("build forbidden PATCH");
        let forbidden_resp = app
            .clone()
            .oneshot(forbidden_req)
            .await
            .expect("forbidden PATCH oneshot");
        assert_eq!(forbidden_resp.status(), StatusCode::FORBIDDEN);

        for bad_payload in [
            json!({"enabled": true, "mode": "agentless_disk_snapshot", "private_network_mode": "allow_private_disk_access", "direct_ssh_allowed": true, "owner_risk_acknowledged": true, "approved_iac_principals": ["spn-gh-oidc"], "scope_allowlist": ["rg-prod-app"]}),
            json!({"enabled": true, "mode": "agentless_disk_snapshot", "private_network_mode": "allow_all_public_sas", "direct_ssh_allowed": false, "owner_risk_acknowledged": true, "approved_iac_principals": ["spn-gh-oidc"], "scope_allowlist": ["rg-prod-app"]}),
            json!({"enabled": true, "mode": "agentless_disk_snapshot", "private_network_mode": "allow_private_disk_access", "direct_ssh_allowed": false, "owner_risk_acknowledged": true, "approved_iac_principals": ["spn-gh-oidc"], "scope_allowlist": ["*"]}),
        ] {
            let bad_req = HttpRequest::builder()
                .method("PATCH")
                .uri("/api/v4/settings/iam/vm-forensic-danger-zone")
                .header("content-type", "application/json")
                .header("x-fdai-actor-role", "Owner")
                .header("x-fdai-actor-id", "owner@example.com")
                .body(Body::from(bad_payload.to_string()))
                .expect("build bad PATCH");
            let bad_resp = app
                .clone()
                .oneshot(bad_req)
                .await
                .expect("bad PATCH oneshot");
            assert_eq!(bad_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        let ok_policy = json!({
            "enabled": true,
            "mode": "agentless_disk_snapshot",
            "private_network_mode": "allow_private_disk_access",
            "direct_ssh_allowed": false,
            "retain_raw_source": false,
            "owner_risk_acknowledged": true,
            "ttl_hours": 24,
            "approved_iac_principals": ["spn-gh-oidc"],
            "scope_allowlist": ["rg-prod-app"]
        });
        let patch_req = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v4/settings/iam/vm-forensic-danger-zone")
            .header("content-type", "application/json")
            .header("x-fdai-actor-role", "Owner")
            .header("x-fdai-actor-id", "owner@example.com")
            .body(Body::from(ok_policy.to_string()))
            .expect("build ok PATCH");
        let patch_resp = app
            .clone()
            .oneshot(patch_req)
            .await
            .expect("ok PATCH oneshot");
        assert_eq!(patch_resp.status(), StatusCode::OK);
        let patch_json = read_json(patch_resp).await.expect("ok PATCH json");
        assert_eq!(patch_json.get("validated"), Some(&json!(true)));
        assert_eq!(
            patch_json.get("verified_actor"),
            Some(&json!("owner@example.com"))
        );
        assert!(
            patch_json
                .pointer("/policy/expires_at_epoch_s")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                > 0
        );

        // Non-object vm_meta fails closed with 400 Bad Request (RT-VMOOB-20)
        let bad_meta = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/vm-forensic-danger-zone/evaluate")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"signal": {}, "vm_meta": "invalid"}).to_string(),
            ))
            .expect("build bad vm_meta");
        let bad_meta_resp = app
            .clone()
            .oneshot(bad_meta)
            .await
            .expect("bad vm_meta oneshot");
        assert_eq!(bad_meta_resp.status(), StatusCode::BAD_REQUEST);

        let eval_iac = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/vm-forensic-danger-zone/evaluate")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "signal": {
                        "approved_iac_principals": ["spn-gh-oidc"],
                        "last_control_plane_caller": "spn-gh-oidc",
                        "non_iac_control_plane_ops": [],
                        "attestation_present": true,
                        "attestation_digest_matches": true,
                        "ssh_or_bastion_sessions_after_attestation": 0,
                        "fim_change_events_after_attestation": 0,
                        "ama_heartbeat_age_seconds": 30,
                        "max_heartbeat_staleness_seconds": 600,
                        "is_private_network": true,
                        "ampls_connected": true
                    },
                    "vm_meta": {
                        "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1",
                        "resource_group": "rg-prod-app",
                        "dual_lock_rbac_verified": true,
                        "is_private_network": true,
                        "disk_access_private_endpoint_ready": true
                    },
                    "policy_override": ok_policy
                })
                .to_string(),
            ))
            .expect("build eval IaC");
        let eval_iac_resp = app
            .clone()
            .oneshot(eval_iac)
            .await
            .expect("eval IaC oneshot");
        assert_eq!(eval_iac_resp.status(), StatusCode::OK);
        let eval_iac_json = read_json(eval_iac_resp).await.expect("eval IaC json");
        assert_eq!(
            eval_iac_json.pointer("/posture/disposition"),
            Some(&json!("iac_verified_zero_touch"))
        );
        assert_eq!(
            eval_iac_json.pointer("/gate/action"),
            Some(&json!("skip_iac_verified"))
        );

        let eval_oob = HttpRequest::builder()
            .method("POST")
            .uri("/api/v4/settings/iam/vm-forensic-danger-zone/evaluate")
            .header("content-type", "application/json")
            .body(Body::from(
                json!({
                    "signal": {
                        "approved_iac_principals": ["spn-gh-oidc"],
                        "last_control_plane_caller": "spn-gh-oidc",
                        "non_iac_control_plane_ops": [],
                        "attestation_present": true,
                        "attestation_digest_matches": true,
                        "ssh_or_bastion_sessions_after_attestation": 1,
                        "fim_change_events_after_attestation": 2,
                        "ama_heartbeat_age_seconds": 30,
                        "max_heartbeat_staleness_seconds": 600,
                        "is_private_network": true,
                        "ampls_connected": true
                    },
                    "vm_meta": {
                        "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-priv-1",
                        "resource_group": "rg-prod-app",
                        "dual_lock_rbac_verified": true,
                        "is_private_network": true,
                        "vm_deallocated": true,
                        "cmk_encrypted": false,
                        "disk_access_private_endpoint_ready": true
                    },
                    "policy_override": ok_policy
                })
                .to_string(),
            ))
            .expect("build eval OOB");
        let eval_oob_resp = app
            .clone()
            .oneshot(eval_oob)
            .await
            .expect("eval OOB oneshot");
        assert_eq!(eval_oob_resp.status(), StatusCode::OK);
        let eval_oob_json = read_json(eval_oob_resp).await.expect("eval OOB json");
        assert_eq!(
            eval_oob_json.pointer("/posture/disposition"),
            Some(&json!("out_of_band_data_plane_fim"))
        );
        assert_eq!(
            eval_oob_json.pointer("/gate/action"),
            Some(&json!("trigger_agentless_disk_snapshot"))
        );
    }
}
