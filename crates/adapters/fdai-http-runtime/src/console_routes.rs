// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Console and ingestion read projections.
//!
//! A read that no store backs is answered as unavailable, never as an empty list: an empty list
//! tells the operator that nothing exists.

use crate::auth::{OperatorRole, VerifiedOperatorIdentity, READER_ROLES};
use crate::state_store::{RuntimeStateStore, StoredRuntimeSettings};
use serde_json::{json, Value};

fn pascal_role(role: OperatorRole) -> &'static str {
    match role {
        OperatorRole::Reader => "Reader",
        OperatorRole::Contributor => "Contributor",
        OperatorRole::Approver => "Approver",
        OperatorRole::Owner => "Owner",
        OperatorRole::BreakGlass => "BreakGlass",
    }
}

fn capabilities_for_role(role: OperatorRole) -> &'static [&'static str] {
    match role {
        OperatorRole::Reader => &["console.read", "audit.read", "incidents.read"],
        OperatorRole::Contributor => &[
            "console.read",
            "audit.read",
            "incidents.read",
            "incidents.intervene",
        ],
        OperatorRole::Approver => &[
            "console.read",
            "audit.read",
            "incidents.read",
            "incidents.intervene",
            "hil.approve",
        ],
        OperatorRole::Owner => &[
            "console.read",
            "audit.read",
            "incidents.read",
            "incidents.intervene",
            "hil.approve",
            "runtime.settings.manage",
            "iam.manage",
        ],
        OperatorRole::BreakGlass => &["break_glass.audit"],
    }
}

const UNMEASURED_CONTEXT_SECTIONS: [&str; 6] = [
    "memories",
    "policies",
    "subscriptions",
    "briefing_runs",
    "scheduled_continuations",
    "conversations",
];

/// Reads the console knows but this service cannot answer: nothing implements them here, or their
/// database did not answer.
#[must_use]
pub fn unavailable_read_reason(norm_path: &str) -> Option<&'static str> {
    match norm_path {
        "/background-tasks"
        | "/ingestion/cloud-knowledge"
        | "/documents"
        | "/notifications/inbox"
        | "/hil/report-line-contact-requests"
        | "/views/workflow-apps"
        | "/knowledge/github/sources" => Some("not_implemented"),
        "/findings" | "/detection-coverage" | "/detection-readiness" | "/rules"
        | "/rules/findings-summary" => Some("store_unavailable"),
        _ => None,
    }
}

/// 501 when nothing here implements the read, so nobody takes it for a fault of the service.
#[must_use]
pub fn unavailable_read_status(reason: &str) -> u16 {
    if reason == "not_implemented" { 501 } else { 503 }
}

#[must_use]
pub fn unavailable_read_body(norm_path: &str, reason: &str) -> Value {
    json!({
        "error": { "status": unavailable_read_status(reason), "message": "This read has no measured source." },
        "detail": "This read has no measured source.",
        "endpoint": norm_path,
        "measurement_state": "not-measured",
        "unavailable_reason": reason
    })
}

pub async fn build_console_get_projection(
    norm_path: &str,
    query_str: &str,
    service_id: &str,
    identity: &VerifiedOperatorIdentity,
    store: &RuntimeStateStore,
    infra: &crate::live_infra::LiveInfraHandle,
    now_iso: &str,
) -> Option<Value> {
    match norm_path {
        "/iam/self" if service_id == "operator-service" => {
            let roles: Vec<_> = identity
                .principal
                .roles
                .iter()
                .filter(|role| READER_ROLES.contains(role))
                .map(|role| pascal_role(*role))
                .collect();
            Some(json!({
                "principal": {
                    "subject_id": identity.principal.subject_id,
                    "username": identity.username,
                    "roles": roles
                },
                "request": null,
                "can_access_console": !roles.is_empty()
            }))
        }
        "/me/context" => {
            let pref = store
                .get_or_default_preference(&identity.principal.subject_id)
                .await;
            Some(json!({
                "preference": {
                    "principal_id": pref.principal_id,
                    "locale": pref.locale,
                    "verbosity": pref.verbosity,
                    "answer_detail": pref.answer_detail,
                    "answer_format": pref.answer_format,
                    "answer_preferences_enabled": pref.answer_preferences_enabled,
                    "answer_intent_detail": {},
                    "answer_intent_format": {},
                    "timezone": pref.timezone,
                    "share_with_learner": pref.share_with_learner,
                    "revision": pref.revision
                },
                // Nothing reads these here. The lists stay for the payload contract, and the names
                // below tell the caller that an empty list is not a measured zero.
                "unmeasured_sections": UNMEASURED_CONTEXT_SECTIONS,
                "memories": [],
                "policies": [],
                "subscriptions": [],
                "briefing_runs": [],
                "scheduled_continuations": [],
                "conversations": [],
                "conversation_page": {
                    "has_more": false,
                    "next_cursor": null
                }
            }))
        }
        "/findings" => infra.query_findings(now_iso).await,
        "/detection-coverage" | "/detection-readiness" => {
            infra.query_detection_coverage(now_iso).await
        }
        "/models/settings" => {
            let can_manage = identity.principal.roles.contains(&OperatorRole::Owner)
                || identity.principal.roles.contains(&OperatorRole::Approver);
            let ocr_probe = crate::local_ocr::probe_local_rust_ocr_cached();
            Some(json!({
                "region": null,
                "mixed_model_mode": "deterministic-rust",
                "environment": "dev",
                "resolved_metadata": {
                    "kind": "runtime-projection",
                    "source": "rust-axum-state",
                    "as_of": now_iso,
                    "digest": null
                },
                "discovery": {
                    "automatic": false,
                    "source": "rust-axum-state",
                    "status": "disabled"
                },
                "provisioning": {
                    "automatic": false,
                    "status": "not-configured",
                    "resolved_count": 0,
                    "hil_only_count": 0
                },
                "capabilities": [],
                "endpoint_inventory": [],
                "narrator": {
                    "selection_scope": "per-user",
                    "revision": 1,
                    "requested": "auto",
                    "effective": "rust-axum-runtime",
                    "fallback_reason": "no_model_candidates",
                    "current_auto_pick": "rust-axum-runtime",
                    "candidates": []
                },
                "web_search": {
                    "available": false,
                    "enabled": false,
                    "unavailable_reason": "not_configured",
                    "allowed_domains": [],
                    "revision": 1,
                    "can_manage": can_manage,
                    "provider": "none",
                    "project_configured": false,
                    "agent_name": null,
                    "model_deployment": null,
                    "provisioning_status": "not-configured",
                    "readiness_status": "unavailable",
                    "current_auto_pick": null,
                    "candidates": []
                },
                "document_ocr": {
                    "available": ocr_probe.available,
                    "revision": 1,
                    "desired_provider": crate::local_ocr::PROVIDER_LOCAL_RUST,
                    "effective_provider": crate::local_ocr::PROVIDER_LOCAL_RUST,
                    "local_rust_available": ocr_probe.available,
                    "engine": ocr_probe.engine,
                    "engine_version": ocr_probe.engine_version,
                    "languages": ocr_probe.languages,
                    "pdf_rasterizer": ocr_probe.pdf_rasterizer,
                    "probe_latency_ms": ocr_probe.probe_latency_ms,
                    "azure_available": false,
                    "azure_resource_desired": false,
                    "azure_resource_state": "absent",
                    "request_state": "absent",
                    "korean_enabled": ocr_probe.korean_enabled,
                    "english_enabled": ocr_probe.english_enabled,
                    "deprovision_requested": false,
                    "policy_digest": null,
                    "can_manage": can_manage,
                    "execution_authority": false
                },
                "model_routing": [],
                "t2_selection_scope": "system-governed",
                "t2_model_policy": {
                    "selection_scope": "governance-draft",
                    "invariant": "distinct-publisher",
                    "primary_candidates": [],
                    "secondary_candidates": [],
                    "active_primary": null,
                    "active_secondary": null,
                    "quorum_ready": false
                },
                "model_catalog": {
                    "available": false,
                    "source": "unavailable",
                    "region": null,
                    "models": []
                },
                "binding_policy": {
                    "environment": "dev",
                    "revision": 1,
                    "state": "not-configured",
                    "policy": null,
                    "policy_digest": null,
                    "can_manage": can_manage,
                    "execution_authority": false
                }
            }))
        }
        "/runtime/settings" => {
            let stored = store.runtime_settings_snapshot().await;
            Some(build_runtime_settings_json(
                &stored,
                identity,
                store.is_durable_disk_backed(),
            ))
        }
        "/iam" => Some(build_iam_overview_json(identity, now_iso)),
        "/ingestion/capabilities" => Some(json!({
            "supported_formats": ["text/plain", "text/markdown", "application/json", "application/pdf"],
            "storage_modes": ["workspace_draft", "governed_knowledge"],
            "max_file_size": 10_485_760,
            "max_batch_count": 20,
            "archives_enabled": false,
            "policy_versions": ["v1"],
            "direct_upload": false,
            "ocr_available": false,
            "collections": ["default"]
        })),
        "/rules" => {
            // With a database, a value in memory can be older than what another service saved.
            let store_overrides = if infra.pg_configured() {
                Default::default()
            } else {
                store.rule_activations_snapshot().await
            };
            infra.query_rules(query_str, &store_overrides, now_iso).await
        }
        "/rules/activations" => {
            let mut merged = infra.load_pg_rule_activations(now_iso).await;
            if !infra.pg_configured() {
                merged = store.rule_activations_snapshot().await;
            }
            let history = store.rule_activation_history_snapshot().await;
            Some(json!({
                "schema_version": "1.0.0",
                "observed_at": now_iso,
                "activations": merged,
                "history": history
            }))
        }
        "/rules/findings-summary" => infra.query_rules_findings_summary(now_iso).await,
        "/ontology/instances/states" => {
            let role_rank = crate::live_infra::caller_role_rank(&identity.principal.roles);
            let scope_label = crate::live_infra::access_scope_for_rank(role_rank);
            if let Some(mut live) = infra.query_ontology_instances_states(query_str, now_iso).await {
                if let Some(obj) = live.as_object_mut() {
                    obj.insert(String::from("access_scope_enforced"), json!(true));
                    obj.insert(String::from("caller_access_scope"), json!(scope_label));
                }
                return Some(live);
            }
            Some(json!({
                "schema_version": "1.0.0",
                "execution_authority": false,
                "mutation_authority": false,
                "access_scope_enforced": true,
                "caller_access_scope": scope_label,
                "source_kind": "inventory_snapshot_resource",
                "source_generation": "rust-axum-unbacked",
                "ontology_generation": "rust-axum-unbacked",
                "ontology_manifest_digest": null,
                "ontology_release_digest": null,
                "invalidation_watermark": 0,
                "source_cutoff": now_iso,
                "total_count": 0,
                "resources": [],
                "next_cursor": null,
                "complete": false,
                "truncation_reason": "store_unavailable"
            }))
        }
        "/ontology/instances" => {
            let role_rank = crate::live_infra::caller_role_rank(&identity.principal.roles);
            let scope_label = crate::live_infra::access_scope_for_rank(role_rank);
            if let Some(mut live) = infra.query_ontology_instances(query_str, now_iso).await {
                if let Some(obj) = live.as_object_mut() {
                    obj.insert(String::from("access_scope_enforced"), json!(true));
                    obj.insert(String::from("caller_access_scope"), json!(scope_label));
                }
                return Some(live);
            }
            Some(json!({
                "schema_version": "1.0.0",
                "ontology_release_digest": null,
                "source_generation": "rust-axum-unbacked",
                "source_cutoff": now_iso,
                "search": null,
                "resources": [],
                "next_cursor": null,
                "complete": false,
                "truncation_reason": "store_unavailable",
                "access_scope_enforced": true,
                "caller_access_scope": scope_label,
                "execution_authority": false,
                "mutation_authority": false
            }))
        }
        "/ontology/instances/explore" => {
            if let Some(live) = infra.query_ontology_instances_explore(query_str, now_iso).await {
                return Some(live);
            }
            Some(json!({
                "schema_version": "1.0.0",
                "execution_authority": false,
                "mutation_authority": false,
                "ontology_release_digest": null,
                "root": null,
                "nodes": [],
                "edges": [],
                "complete": false,
                "truncation_reason": "store_unavailable"
            }))
        }
        "/ontology/instances/lineage" => {
            if let Some(live) = infra.query_ontology_instances_lineage(query_str, now_iso).await {
                return Some(live);
            }
            Some(json!({
                "schema_version": "1.0.0",
                "execution_authority": false,
                "mutation_authority": false,
                "ontology_release_digest": null,
                "resource": null,
                "upstream": [],
                "downstream": [],
                "complete": false,
                "truncation_reason": "store_unavailable"
            }))
        }
        "/ontology/graph" => infra.query_ontology_graph(now_iso).await,
        "/handover/goals/invitation" => Some(json!({
            "invitation": null,
            "eligible": false
        })),
        "/notification-templates/incident-opened" => Some(json!({
            "template_id": "incident-opened",
            "subject": "[FDAI] Incident opened",
            "body_markdown": "Incident details will be attached by the Operator service."
        })),
        _ => None,
    }
}

pub fn build_runtime_settings_json(
    stored: &StoredRuntimeSettings,
    identity: &VerifiedOperatorIdentity,
    durable_store: bool,
) -> Value {
    let can_manage = identity.principal.roles.contains(&OperatorRole::Owner);
    let autonomy_override = stored.overrides.get("autonomy_default").cloned();
    let autonomy_effective = autonomy_override
        .clone()
        .unwrap_or_else(|| json!("shadow"));
    json!({
        "revision": stored.revision,
        "can_manage": can_manage,
        "updated_at": stored.updated_at,
        "updated_by": stored.updated_by,
        "integrations": [
            {
                "key": "axum-http-runtime",
                "source": "operator-service",
                "observed": true,
                "configured": true,
                "ready": true,
                "mode": "enabled",
                "reason": null
            }
        ],
        "runtime": {
            "environment": "dev",
            "state_store_durable": durable_store,
            "autonomy_default": autonomy_effective,
            "pantheon_enabled": false,
            "workflow_observation_enabled": true,
            "primary_transport_configured": crate::live_infra::event_broker_from_env().is_some(),
            "auxiliary_transport_configured": false,
            "case_history_configured": durable_store
        },
        "settings": [
            {
                "key": "autonomy_default",
                "group": "governance",
                "value_type": "enum",
                "environment_value": "shadow",
                "override_value": autonomy_override,
                "effective_value": autonomy_effective,
                "minimum": null,
                "maximum": null,
                "options": ["shadow", "enforce"],
                "restart_required": false,
                "available": true,
                "unavailable_reason": null
            }
        ],
        "teams_a1_onboarding": {
            "revision": 1,
            "state": "not-configured",
            "environment": "dev",
            "can_manage": can_manage,
            "execution_authority": false
        }
    })
}

fn build_iam_overview_json(identity: &VerifiedOperatorIdentity, now_iso: &str) -> Value {
    let is_owner = identity.principal.roles.contains(&OperatorRole::Owner);
    let principal_roles: Vec<&str> = identity
        .principal
        .roles
        .iter()
        .map(|r| pascal_role(*r))
        .collect();
    let mut cap_set = std::collections::BTreeSet::new();
    for r in &identity.principal.roles {
        for c in capabilities_for_role(*r) {
            cap_set.insert(*c);
        }
    }
    let principal_caps: Vec<&str> = cap_set.into_iter().collect();
    let all_roles: Vec<Value> = [
        (OperatorRole::Reader, true),
        (OperatorRole::Contributor, true),
        (OperatorRole::Approver, true),
        (OperatorRole::Owner, true),
        (OperatorRole::BreakGlass, false),
    ]
    .into_iter()
    .map(|(role, routine)| {
        json!({
            "value": pascal_role(role),
            "capabilities": capabilities_for_role(role),
            "routine_assignment": routine
        })
    })
    .collect();
    let azure_iam_groups = fdai_contracts::azure_iam_groups::load_embedded_azure_iam_catalog()
        .ok()
        .filter(|cat| fdai_domain_core::azure_iam_catalog::validate_azure_iam_catalog(cat).is_ok())
        .and_then(|cat| serde_json::to_value(cat).ok())
        .unwrap_or(Value::Null);
    json!({
        "principal": {
            "oid": identity.principal.subject_id,
            "roles": principal_roles,
            "capabilities": principal_caps
        },
        "roles": all_roles,
        "azure_iam_groups": azure_iam_groups,
        "assignment_boundary": "identity-provider-group",
        "access_authority": {
            "source": "server-verified",
            "is_owner": is_owner,
            "can_manage_group_membership": is_owner
        },
        "directory": {
            "source": "entra-jwt-claims",
            "availability": "available",
            "observed_at": now_iso,
            "detail": null
        },
        "workflow": {
            "access_request_authority": "proposal_only",
            "assignment_authority": "observation_only",
            "provider_mutation": "promotion_required"
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_nothing_answers_says_so_instead_of_listing_nothing() {
        for path in [
            "/background-tasks",
            "/documents",
            "/notifications/inbox",
            "/views/workflow-apps",
            "/knowledge/github/sources",
            "/ingestion/cloud-knowledge",
            "/hil/report-line-contact-requests",
        ] {
            let reason = unavailable_read_reason(path).unwrap_or_default();
            assert_eq!(reason, "not_implemented", "{path}");
            let body = unavailable_read_body(path, reason);
            assert_eq!(body["measurement_state"], "not-measured");
            assert_eq!(body["error"]["status"], 501, "{path}");
            for invented in ["items", "tasks", "total", "count", "unread_count", "available"] {
                assert!(body.get(invented).is_none(), "{path} still returns {invented}");
            }
        }
        assert!(unavailable_read_reason("/no-such-read").is_none());
        assert_eq!(unavailable_read_status(unavailable_read_reason("/findings").unwrap_or_default()), 503);
    }
}
