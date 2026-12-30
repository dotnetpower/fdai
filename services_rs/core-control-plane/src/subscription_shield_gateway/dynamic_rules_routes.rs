// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Operator-authenticated HTTP routes for Dynamic Threat-Intelligence AST Rules & Hot-CVE Fast-Path
//! (`GET /threat-intel/dynamic-rules`, `POST .../promote`, `POST .../report-fp`, `POST /threat-intel/hot-cves`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use fdai_http_runtime::serde::Deserialize;
use fdai_http_runtime::serde_json::{json, Value};

use super::{
    json_no_store,
    SubscriptionShieldGatewayState,
};

/// The approver of a rule that was promoted while the shared control token was enough. Core could
/// not tell which person called, so that name is not a verified identity.
pub(super) const ACTOR_SOURCE_CLAIMED: &str = "claimed_by_operator_token_holder";
/// The approver signed in, and Core verified the token of that person.
pub(super) const ACTOR_SOURCE_SIGNED_IN: &str = "signed_in_person";

/// The signed-in person who sends this is the approver, so the request cannot name one.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DynamicRulePromoteHttpRequest {}

/// The signed-in Approver or Owner who calls. The shared control token is not enough to approve,
/// because it does not say which person holds it.
pub(super) async fn signed_in_approver(headers: &HeaderMap) -> Result<String, Response> {
    use fdai_http_runtime::OperatorRole::{Approver, Owner};
    crate::telemetry_gateway::authenticate_roles_with_role(headers, &[Approver, Owner])
        .await
        .map(|(person, _)| person)
        .map_err(|(status, body)| json_no_store(status, body.0))
}

fn approver_source(entry: &super::dynamic_rules_runtime::DynamicThreatRuleEntry) -> Option<&'static str> {
    entry.approved_by.as_ref().map(|_| {
        if entry.approver_signed_in { ACTOR_SOURCE_SIGNED_IN } else { ACTOR_SOURCE_CLAIMED }
    })
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct DynamicRuleRevokeHttpRequest {
    pub(super) revoked_by: String,
    pub(super) reason: String,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct HotCveUpsertHttpRequest {
    pub(super) cves: Vec<String>,
    #[serde(default)]
    pub(super) ttl_hours: Option<u64>,
}

/// Builds the serialized projection payload for Core -> Operator threat-intel synchronization.
pub(super) fn build_dynamic_rules_projection_payload(
    state: &SubscriptionShieldGatewayState,
) -> Option<Value> {
    let guard = state.ledger.read().ok()?;
    let rules: Vec<Value> = guard
        .dynamic_rules
        .rules
        .values()
        .map(|r| {
            json!({
                "pattern_id": r.ast.pattern_id,
                "status": r.status,
                "severity": r.ast.severity,
                "title_en": r.ast.title_en,
                "title_ko": r.ast.title_ko,
                "mitre_techniques": r.ast.mitre_techniques,
                "shadow_hits": r.shadow_hits,
                "active_hits": r.active_hits,
                "operator_false_positives": r.operator_false_positives,
                "approved_by": r.approved_by,
                "approved_by_source": approver_source(r),
                "var_approval_id": r.var_approval_id,
                "deliberation": r.deliberation,
                "provenance_sources": r.ast.provenance_sources,
            })
        })
        .collect();
    Some(json!({
        "count": rules.len(),
        "active_hot_cves": guard.dynamic_rules.hot_cve_expiries_ms,
        "rules": rules,
    }))
}

/// Best-effort bounded (3s timeout) Core -> Operator projection push invoked ONLY after releasing
/// all write locks on `state.ledger`. Never blocks or fails Core mutation responses if Operator is offline.
pub async fn sync_threat_intel_to_operator_if_configured(
    state: &SubscriptionShieldGatewayState,
) -> bool {
    let Some(base_url) = state.operator_sync_base_url.as_deref() else {
        return false;
    };
    if !is_safe_operator_sync_base_url(base_url) {
        return false;
    }
    let Some(token) = state.operator_control_token.as_deref() else {
        return false;
    };
    let Some(payload) = build_dynamic_rules_projection_payload(state) else {
        return false;
    };
    let url = format!(
        "{}/api/v1/operator/security/subscription-shield/threat-intel/sync",
        base_url.trim_end_matches('/')
    );
    let https = fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: fdai_http_runtime::hyper_util::client::legacy::Client<
        _,
        fdai_http_runtime::http_body_util::Full<fdai_http_runtime::hyper::body::Bytes>,
    > = fdai_http_runtime::hyper_util::client::legacy::Client::builder(
        fdai_http_runtime::hyper_util::rt::TokioExecutor::new(),
    )
    .build(https);
    let Ok(req) = fdai_http_runtime::hyper::Request::builder()
        .method(fdai_http_runtime::hyper::Method::POST)
        .uri(&url)
        .header(super::HEADER_OPERATOR_TOKEN, token)
        .header("content-type", "application/json")
        .body(fdai_http_runtime::http_body_util::Full::new(
            fdai_http_runtime::hyper::body::Bytes::from(payload.to_string()),
        ))
    else {
        return false;
    };
    match tokio::time::timeout(std::time::Duration::from_secs(3), client.request(req)).await {
        Ok(Ok(resp)) => resp.status().is_success(),
        _ => false,
    }
}

/// Fail-closed SSRF guard for Core -> Operator projection push base URLs, delegating to
/// the single SSOT outbound validator (IPv4/IPv6/NAT64/6to4/link-local/metadata/port-0).
#[must_use]
pub fn is_safe_operator_sync_base_url(base_url: &str) -> bool {
    crate::realtime_admin_alert_bridge::is_allowed_outbound_endpoint(base_url)
}

/// Spawns a non-blocking one-shot startup reconciliation pushing restored checkpoint
/// threat-intel rules and subscription snapshots to `operator-service` when configured.
pub fn spawn_initial_operator_projection_sync(state: SubscriptionShieldGatewayState) {
    if state.operator_sync_base_url.is_none() || state.operator_control_token.is_none() {
        return;
    }
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    tokio::spawn(async move {
        let _ = sync_threat_intel_to_operator_if_configured(&state).await;
        let restored_snapshots: Vec<fdai_contracts::subscription_security::SubscriptionSecuritySnapshot> =
            state
                .ledger
                .read()
                .map(|g| g.snapshots.values().take(64).cloned().collect())
                .unwrap_or_default();
        for snap in restored_snapshots {
            // Pure read-only re-evaluation avoids mutating novelty/incident state or firing
            // duplicate restart alert storms while restoring Operator projections on boot.
            let assessment =
                fdai_domain_core::subscription_security_shield::evaluate_subscription_defense(&snap);
            let synced = sync_assessment_to_operator_if_configured(&state, &assessment).await;
            if !synced {
                break;
            }
        }
    });
}

/// Best-effort bounded (3s timeout) Core -> Operator main assessment projection push invoked ONLY
/// after releasing all write locks on `state.ledger`. Feeds Operator `/overview`, `/choke-points`,
/// `/inbox-alerts`, and `/rule-outcomes` so Console Governance & Shield panels always reflect live
/// detections. Never blocks or fails Core evaluation responses if Operator is offline.
pub async fn sync_assessment_to_operator_if_configured(
    state: &SubscriptionShieldGatewayState,
    assessment: &fdai_contracts::subscription_security::SubscriptionDefenseAssessment,
) -> bool {
    let Some(base_url) = state.operator_sync_base_url.as_deref() else {
        return false;
    };
    if !is_safe_operator_sync_base_url(base_url)
        || !super::models_and_ledger::is_valid_subscription_id(&assessment.subscription_id)
    {
        return false;
    }
    let Some(token) = state.operator_control_token.as_deref() else {
        return false;
    };
    let Ok(payload) = fdai_http_runtime::serde_json::to_string(assessment) else {
        return false;
    };
    let url = format!(
        "{}/api/v1/operator/security/subscription-shield/sync",
        base_url.trim_end_matches('/')
    );
    let https = fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: fdai_http_runtime::hyper_util::client::legacy::Client<
        _,
        fdai_http_runtime::http_body_util::Full<fdai_http_runtime::hyper::body::Bytes>,
    > = fdai_http_runtime::hyper_util::client::legacy::Client::builder(
        fdai_http_runtime::hyper_util::rt::TokioExecutor::new(),
    )
    .build(https);
    let Ok(req) = fdai_http_runtime::hyper::Request::builder()
        .method(fdai_http_runtime::hyper::Method::POST)
        .uri(&url)
        .header(super::HEADER_OPERATOR_TOKEN, token)
        .header("content-type", "application/json")
        .body(fdai_http_runtime::http_body_util::Full::new(
            fdai_http_runtime::hyper::body::Bytes::from(payload),
        ))
    else {
        return false;
    };
    match tokio::time::timeout(std::time::Duration::from_secs(3), client.request(req)).await {
        Ok(Ok(resp)) => resp.status().is_success(),
        _ => false,
    }
}

/// Best-effort bounded (3s timeout) Core -> Operator multi-surface coverage push invoked ONLY
/// after releasing all write locks on `state.ledger`. Never blocks or fails Core mutation responses.
pub async fn sync_multi_surface_coverage_to_operator_if_configured(
    state: &SubscriptionShieldGatewayState,
    subscription_id: &str,
    receipt: &crate::subscription_shield_collector::MultiSurfaceCollectReceipt,
) -> bool {
    let Some(base_url) = state.operator_sync_base_url.as_deref() else {
        return false;
    };
    if !is_safe_operator_sync_base_url(base_url)
        || !super::models_and_ledger::is_valid_subscription_id(subscription_id)
    {
        return false;
    }
    let Some(token) = state.operator_control_token.as_deref() else {
        return false;
    };
    let payload = json!({
        "subscription_id": subscription_id,
        "multi_surface_coverage": receipt,
    });
    let url = format!(
        "{}/api/v1/operator/security/subscription-shield/multi-surface/sync",
        base_url.trim_end_matches('/')
    );
    let https = fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: fdai_http_runtime::hyper_util::client::legacy::Client<
        _,
        fdai_http_runtime::http_body_util::Full<fdai_http_runtime::hyper::body::Bytes>,
    > = fdai_http_runtime::hyper_util::client::legacy::Client::builder(
        fdai_http_runtime::hyper_util::rt::TokioExecutor::new(),
    )
    .build(https);
    let Ok(req) = fdai_http_runtime::hyper::Request::builder()
        .method(fdai_http_runtime::hyper::Method::POST)
        .uri(&url)
        .header(super::HEADER_OPERATOR_TOKEN, token)
        .header("content-type", "application/json")
        .body(fdai_http_runtime::http_body_util::Full::new(
            fdai_http_runtime::hyper::body::Bytes::from(payload.to_string()),
        ))
    else {
        return false;
    };
    match tokio::time::timeout(std::time::Duration::from_secs(3), client.request(req)).await {
        Ok(Ok(resp)) => resp.status().is_success(),
        _ => false,
    }
}

pub(super) async fn handle_list_dynamic_rules(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.ledger.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "ledger_lock_poisoned" }),
        );
    };
    let rules: Vec<Value> = guard
        .dynamic_rules
        .rules
        .values()
        .map(|r| {
            json!({
                "pattern_id": r.ast.pattern_id,
                "status": r.status,
                "severity": r.ast.severity,
                "title_en": r.ast.title_en,
                "title_ko": r.ast.title_ko,
                "mitre_techniques": r.ast.mitre_techniques,
                "shadow_hits": r.shadow_hits,
                "active_hits": r.active_hits,
                "operator_false_positives": r.operator_false_positives,
                "approved_by": r.approved_by,
                "approved_by_source": approver_source(r),
                "var_approval_id": r.var_approval_id,
                "deliberation": r.deliberation,
                "provenance_sources": r.ast.provenance_sources,
            })
        })
        .collect();
    json_no_store(
        StatusCode::OK,
        json!({
            "count": rules.len(),
            "active_hot_cves": guard.dynamic_rules.hot_cve_expiries_ms,
            "rules": rules,
        }),
    )
}

pub(super) async fn handle_promote_dynamic_rule(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Path(pattern_id): Path<String>,
    Json(DynamicRulePromoteHttpRequest {}): Json<DynamicRulePromoteHttpRequest>,
) -> Response {
    let approver = match signed_in_approver(&headers).await {
        Ok(approver) => approver,
        Err(refused) => return refused,
    };
    let result = {
        let Ok(mut guard) = state.ledger.write() else {
            return json_no_store(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "ledger_lock_poisoned" }),
            );
        };
        guard
            .dynamic_rules
            .promote_to_active(&pattern_id, &approver)
    };
    match result {
        Ok(()) => {
            state.persist_checkpoint_if_configured();
            let _ = sync_threat_intel_to_operator_if_configured(&state).await;
            json_no_store(
                StatusCode::OK,
                json!({
                    "pattern_id": pattern_id,
                    "status": "active",
                    "approved_by": approver,
                    "approved_by_source": ACTOR_SOURCE_SIGNED_IN,
                }),
            )
        }
        Err(msg) => json_no_store(StatusCode::CONFLICT, json!({ "error": msg })),
    }
}

pub(super) async fn handle_revoke_dynamic_rule(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Path(pattern_id): Path<String>,
    Json(req): Json<DynamicRuleRevokeHttpRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let now_u64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let result = {
        let Ok(mut guard) = state.ledger.write() else {
            return json_no_store(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "ledger_lock_poisoned" }),
            );
        };
        let ledger_ref = &mut *guard;
        ledger_ref.dynamic_rules.revoke_rule(
            &pattern_id,
            &req.revoked_by,
            &req.reason,
            now_u64,
            &mut ledger_ref.hot_negative_ledger,
        )
    };
    match result {
        Ok(()) => {
            state.persist_checkpoint_if_configured();
            let _ = sync_threat_intel_to_operator_if_configured(&state).await;
            json_no_store(
                StatusCode::OK,
                json!({
                    "pattern_id": pattern_id,
                    "status": "rejected",
                    "revoked_by": req.revoked_by,
                    "revoked_by_source": ACTOR_SOURCE_CLAIMED,
                    "reason": req.reason
                }),
            )
        }
        Err("revoke_requires_actor_and_reason") => json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "revoke_requires_actor_and_reason" }),
        ),
        Err(msg) => json_no_store(StatusCode::CONFLICT, json!({ "error": msg })),
    }
}

pub(super) async fn handle_report_dynamic_rule_fp(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Path(pattern_id): Path<String>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let now_u64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let demoted = {
        let Ok(mut guard) = state.ledger.write() else {
            return json_no_store(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "ledger_lock_poisoned" }),
            );
        };
        let ledger_ref = &mut *guard;
        ledger_ref.dynamic_rules.record_operator_false_positive(
            &pattern_id,
            now_u64,
            &mut ledger_ref.hot_negative_ledger,
        )
    };
    state.persist_checkpoint_if_configured();
    let _ = sync_threat_intel_to_operator_if_configured(&state).await;
    json_no_store(
        StatusCode::OK,
        json!({ "pattern_id": pattern_id, "auto_demoted": demoted }),
    )
}

pub(super) async fn handle_upsert_hot_cves(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<HotCveUpsertHttpRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let ttl_ms = i64::try_from(req.ttl_hours.unwrap_or(72).clamp(1, 168))
        .unwrap_or(72)
        .saturating_mul(3_600_000);
    let is_strict_cve = |s: &str| {
        let Some(rest) = s.strip_prefix("CVE-") else {
            return false;
        };
        let mut parts = rest.split('-');
        matches!(
            (parts.next(), parts.next(), parts.next()),
            (Some(y), Some(n), None)
                if y.len() == 4
                    && y.bytes().all(|b| b.is_ascii_digit())
                    && (4..=7).contains(&n.len())
                    && n.bytes().all(|b| b.is_ascii_digit())
        )
    };
    let pairs: Vec<(String, i64)> = req
        .cves
        .iter()
        .take(64)
        .map(|c| (c.trim().to_ascii_uppercase(), now_ms.saturating_add(ttl_ms)))
        .filter(|(c, _)| is_strict_cve(c))
        .collect();
    let active_hot_cve_count = {
        let Ok(mut guard) = state.ledger.write() else {
            return json_no_store(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "ledger_lock_poisoned" }),
            );
        };
        guard.dynamic_rules.upsert_hot_cves(&pairs, now_ms);
        guard.dynamic_rules.hot_cve_expiries_ms.len()
    };
    state.persist_checkpoint_if_configured();
    if !pairs.is_empty() {
        let cve_alerts: Vec<crate::realtime_admin_alert_bridge::AdminAlertSignal> = pairs
            .iter()
            .take(16)
            .map(|(cve_id, exp_ms)| crate::realtime_admin_alert_bridge::AdminAlertSignal {
                dedup_key: format!("hot-cve:{cve_id}"),
                source: String::from("threat_intel_hot_cve_api"),
                severity: String::from("critical"),
                scope: String::from("global-threat-intel"),
                title: format!("Fast-Path Hot-CVE registered via API: {cve_id}"),
                body: format!(
                    "Zero-LLM Fast-Path Hot-CVE {cve_id} registered via Threat-Intel API (expires_at_ms={exp_ms}). Immediate exposure verification recommended."
                ),
                korean: Some((
                    format!("실제 공격에 쓰이는 취약점이 등록됐습니다: {cve_id}"),
                    String::from("이 취약점에 영향받는 리소스가 있는지 확인하세요."),
                )),
                recommended_action: String::from("verify_cve_exposure_and_patch"),
                requires_hil_approval: true,
            })
            .collect();
        let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&cve_alerts);
    }
    let _ = sync_threat_intel_to_operator_if_configured(&state).await;
    json_no_store(
        StatusCode::OK,
        json!({ "upserted": pairs.len(), "active_hot_cve_count": active_hot_cve_count }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_shield_gateway::{
        build_subscription_shield_routes, HEADER_OPERATOR_TOKEN,
    };
    use fdai_contracts::subscription_security::AttackPathSeverity;
    use fdai_contracts::threat_pattern_ast::{
        DeclarativeThreatPatternAst, PantheonDeliberationReceipt, ThreatPredicateNode,
        THREAT_PATTERN_AST_SCHEMA_VERSION,
    };
    use fdai_http_runtime::http_body_util::{BodyExt, Full};
    use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
    use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};

    #[tokio::test]
    async fn live_http_dynamic_rules_routes_promote_auto_demote_and_upsert_hot_cves() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-dyn-http")));
        {
            let mut g = state.ledger.write().expect("lock");
            let ast = DeclarativeThreatPatternAst {
                schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
                pattern_id: String::from("ti-http-01"),
                title_en: String::from("Workflow exfil"),
                title_ko: String::from("워크플로우 유출"),
                severity: AttackPathSeverity::High,
                mitre_techniques: vec![String::from("T1041")],
                recommended_action_type: String::from("tool.file-security-followup"),
                root_predicate: ThreatPredicateNode::ArmResourceTypePresent {
                    arm_resource_type: String::from("Microsoft.Logic/workflows"),
                },
                unless_inhibitors: vec![],
                autonomy_mode: String::from("shadow"),
                requires_hil_approval: true,
                provenance_sources: vec![],
            };
            let delib = PantheonDeliberationReceipt {
                proposer_agent: String::from("Heimdall+Norns"),
                causal_verifier_agent: String::from("Mimir"),
                redteam_challenger_agent: String::from("Forseti"),
                coverage_gap_confirmed: true,
                pearl_rung3_action: String::from("do(restrict_network_and_isolate_workload)"),
                summary_en: String::from("ok"),
                summary_ko: String::from("ok"),
            };
            g.dynamic_rules.register_shadow_rule(ast, delib).expect("reg");
        }
        // Point operator sync at unreachable port 1 to verify non-blocking fault isolation!
        let state = state.with_operator_sync_base_url(String::from("http://127.0.0.1:1"));
        let app = build_subscription_shield_routes(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();

        // 1. Upsert Fast-Path Hot-CVE
        let req_cve = Request::builder()
            .method(Method::POST)
            .uri(format!("http://{addr}/api/v1/security/subscription-shield/threat-intel/hot-cves"))
            .header(HEADER_OPERATOR_TOKEN, "tok-dyn-http")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                json!({ "cves": ["CVE-2026-44101"], "ttl_hours": 72 }).to_string(),
            )))
            .expect("req");
        let resp_cve = client.request(req_cve).await.expect("resp");
        assert_eq!(resp_cve.status(), StatusCode::OK);

        // 2. Only a signed-in Approver or Owner promotes, and the request cannot name one.
        let send = |rule: &str, auth: Option<String>, body: Value| {
            let mut req = Request::builder()
                .method(Method::POST)
                .uri(format!("http://{addr}/api/v1/security/subscription-shield/{rule}/promote"))
                .header(HEADER_OPERATOR_TOKEN, "tok-dyn-http")
                .header("content-type", "application/json");
            if let Some(auth) = auth {
                req = req.header("authorization", auth);
            }
            let sent = client.request(req.body(Full::new(Bytes::from(body.to_string()))).expect("req"));
            async move { sent.await.expect("resp").status() }
        };
        let promote = |auth, body| send("threat-intel/dynamic-rules/ti-http-01", auth, body);
        let owner = || Some(crate::test_sign_in::bearer("person-a", "Owner"));
        assert_eq!(promote(None, json!({})).await, StatusCode::UNAUTHORIZED);
        let reader = Some(crate::test_sign_in::bearer("person-b", "Reader"));
        assert_eq!(promote(reader, json!({})).await, StatusCode::FORBIDDEN);
        let named = json!({ "approved_by": "var-admin@corp", "var_approval_id": "VAR-2026-991" });
        assert_eq!(promote(owner(), named).await, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(promote(owner(), json!({})).await, StatusCode::OK);

        // The same holds for a rule candidate. This one does not exist, so 404 is behind the check.
        let enforce = || json!({ "target_mode": "enforce", "shadow_verified": true });
        assert_eq!(send("rule-candidates/rc-one", None, enforce()).await, StatusCode::UNAUTHORIZED);
        assert_eq!(send("rule-candidates/rc-one", owner(), enforce()).await, StatusCode::NOT_FOUND);

        // 3. List rules and confirm status=active and hot_cve present
        let req_list = Request::builder()
            .method(Method::GET)
            .uri(format!("http://{addr}/api/v1/security/subscription-shield/threat-intel/dynamic-rules"))
            .header(HEADER_OPERATOR_TOKEN, "tok-dyn-http")
            .body(Full::new(Bytes::new()))
            .expect("req");
        let resp_list = client.request(req_list).await.expect("resp");
        assert_eq!(resp_list.status(), StatusCode::OK);
        let bytes = resp_list.into_body().collect().await.expect("body").to_bytes();
        let body: Value = fdai_http_runtime::serde_json::from_slice(&bytes).expect("json");
        assert_eq!(body["count"], 1);
        assert_eq!(body["rules"][0]["status"], "active");
        assert_eq!(body["rules"][0]["approved_by"], "person-a");
        assert_eq!(body["rules"][0]["approved_by_source"], super::ACTOR_SOURCE_SIGNED_IN);
        assert!(body["active_hot_cves"].get("CVE-2026-44101").is_some());

        // 4. Emergency Kill-Switch (/revoke) rejects empty actor/reason (400) and immediately stops rule (200)
        //    even when Operator projection endpoint is unreachable (non-blocking fault isolation).
        let req_bad_rev = Request::builder()
            .method(Method::POST)
            .uri(format!("http://{addr}/api/v1/security/subscription-shield/threat-intel/dynamic-rules/ti-http-01/revoke"))
            .header(HEADER_OPERATOR_TOKEN, "tok-dyn-http")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                json!({ "revoked_by": "", "reason": "" }).to_string(),
            )))
            .expect("bad rev");
        let resp_bad_rev = client.request(req_bad_rev).await.expect("resp bad rev");
        assert_eq!(resp_bad_rev.status(), StatusCode::BAD_REQUEST);

        let req_rev = Request::builder()
            .method(Method::POST)
            .uri(format!("http://{addr}/api/v1/security/subscription-shield/threat-intel/dynamic-rules/ti-http-01/revoke"))
            .header(HEADER_OPERATOR_TOKEN, "tok-dyn-http")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                json!({ "revoked_by": "var-oncall@corp", "reason": "emergency_kill_switch_test" }).to_string(),
            )))
            .expect("rev");
        let resp_rev = client.request(req_rev).await.expect("resp rev");
        assert_eq!(resp_rev.status(), StatusCode::OK);

        let req_list2 = Request::builder()
            .method(Method::GET)
            .uri(format!("http://{addr}/api/v1/security/subscription-shield/threat-intel/dynamic-rules"))
            .header(HEADER_OPERATOR_TOKEN, "tok-dyn-http")
            .body(Full::new(Bytes::new()))
            .expect("list2");
        let resp_list2 = client.request(req_list2).await.expect("resp list2");
        let bytes2 = resp_list2.into_body().collect().await.expect("b2").to_bytes();
        let body2: Value = fdai_http_runtime::serde_json::from_slice(&bytes2).expect("j2");
        assert_eq!(body2["rules"][0]["status"], "rejected");
    }

    #[tokio::test]
    async fn live_http_push_sync_delivers_multi_surface_coverage_to_operator_and_blocks_ssrf() {
        use std::sync::{Arc, Mutex};
        use fdai_http_runtime::axum::{routing::post, Json, Router};

        assert!(is_safe_operator_sync_base_url("https://operator.example.com"));
        assert!(is_safe_operator_sync_base_url("http://127.0.0.1:8081"));
        assert!(!is_safe_operator_sync_base_url("http://169.254.169.254"));
        assert!(!is_safe_operator_sync_base_url("https://user@169.254.169.254"));
        assert!(!is_safe_operator_sync_base_url("https://metadata.google.internal"));
        assert!(!is_safe_operator_sync_base_url("http://10.0.0.5:8080"));
        assert!(!is_safe_operator_sync_base_url("https://"));
        assert!(!is_safe_operator_sync_base_url("http://127.0.0.1:8081@evil.com"));
        assert!(!is_safe_operator_sync_base_url("http://localhost:8081@169.254.169.254"));

        let captured: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
        let cap_clone = Arc::clone(&captured);
        let mock_op = Router::new().route(
            "/api/v1/operator/security/subscription-shield/multi-surface/sync",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let cap = Arc::clone(&cap_clone);
                async move {
                    let tok = headers
                        .get(HEADER_OPERATOR_TOKEN)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    if let Ok(mut g) = cap.lock() {
                        g.push((tok, body));
                    }
                    StatusCode::OK
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, mock_op).await;
        });

        let receipt = crate::subscription_shield_collector::MultiSurfaceCollectReceipt {
            entra_graph_status: crate::subscription_shield_collector::SurfaceObservationStatus::Observed,
            entra_la_status: crate::subscription_shield_collector::SurfaceObservationStatus::Observed,
            l7_waf_status: crate::subscription_shield_collector::SurfaceObservationStatus::Observed,
            ddos_status: crate::subscription_shield_collector::SurfaceObservationStatus::Observed,
            defender_xdr_status: crate::subscription_shield_collector::SurfaceObservationStatus::SkippedUnconfigured,
            dataplane_pii_status: crate::subscription_shield_collector::SurfaceObservationStatus::Observed,
            discovered_workspaces: vec![String::from("00000000-0000-0000-0000-000000000777")],
            signals_collected: 3,
            blind_spots: vec![String::from("defender_xdr_edr_identity:SkippedUnconfigured")],
            complete_coverage: false,
        };

        // 1. SSRF URL must fail closed and never attempt HTTP
        let bad_state = SubscriptionShieldGatewayState::new(Some(String::from("tok-sync-e2e")))
            .with_operator_sync_base_url(String::from("http://169.254.169.254"));
        assert!(!sync_multi_surface_coverage_to_operator_if_configured(&bad_state, "sub-sync-01", &receipt).await);

        // 2. Valid operator URL delivers authenticated JSON projection
        let ok_state = SubscriptionShieldGatewayState::new(Some(String::from("tok-sync-e2e")))
            .with_operator_sync_base_url(format!("http://{addr}"));
        assert!(sync_multi_surface_coverage_to_operator_if_configured(&ok_state, "sub-sync-01", &receipt).await);

        let rows = captured.lock().expect("lock");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "tok-sync-e2e");
        assert_eq!(rows[0].1["subscription_id"], json!("sub-sync-01"));
        assert_eq!(rows[0].1["multi_surface_coverage"]["blind_spots"][0], json!("defender_xdr_edr_identity:SkippedUnconfigured"));
        srv.abort();
    }
}
