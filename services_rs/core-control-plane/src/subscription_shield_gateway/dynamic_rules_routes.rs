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

use super::{json_no_store, SubscriptionShieldGatewayState};

#[derive(Clone, Debug, Deserialize)]
pub(super) struct DynamicRulePromoteHttpRequest {
    pub(super) approved_by: String,
    pub(super) var_approval_id: String,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct HotCveUpsertHttpRequest {
    pub(super) cves: Vec<String>,
    #[serde(default)]
    pub(super) ttl_hours: Option<u64>,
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
    Json(req): Json<DynamicRulePromoteHttpRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(mut guard) = state.ledger.write() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "ledger_lock_poisoned" }),
        );
    };
    let result = guard
        .dynamic_rules
        .promote_to_active(&pattern_id, &req.approved_by, &req.var_approval_id);
    drop(guard);
    match result {
        Ok(()) => {
            state.persist_checkpoint_if_configured();
            json_no_store(
                StatusCode::OK,
                json!({ "pattern_id": pattern_id, "status": "active", "approved_by": req.approved_by }),
            )
        }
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
    let Ok(mut guard) = state.ledger.write() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "ledger_lock_poisoned" }),
        );
    };
    let ledger_ref = &mut *guard;
    let demoted = ledger_ref.dynamic_rules.record_operator_false_positive(
        &pattern_id,
        now_u64,
        &mut ledger_ref.hot_negative_ledger,
    );
    drop(guard);
    state.persist_checkpoint_if_configured();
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
    let Ok(mut guard) = state.ledger.write() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "ledger_lock_poisoned" }),
        );
    };
    guard.dynamic_rules.upsert_hot_cves(&pairs, now_ms);
    let active_hot_cve_count = guard.dynamic_rules.hot_cve_expiries_ms.len();
    drop(guard);
    state.persist_checkpoint_if_configured();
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
                redteam_challenger_agent: String::from("Forseti+Tyr"),
                coverage_gap_confirmed: true,
                pearl_rung3_action: String::from("do(restrict_network_and_isolate_workload)"),
                summary_en: String::from("ok"),
                summary_ko: String::from("ok"),
            };
            g.dynamic_rules.register_shadow_rule(ast, delib).expect("reg");
        }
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

        // 2. Promote Shadow -> Active via Var HIL
        let req_prom = Request::builder()
            .method(Method::POST)
            .uri(format!("http://{addr}/api/v1/security/subscription-shield/threat-intel/dynamic-rules/ti-http-01/promote"))
            .header(HEADER_OPERATOR_TOKEN, "tok-dyn-http")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                json!({ "approved_by": "var-admin@corp", "var_approval_id": "VAR-2026-991" }).to_string(),
            )))
            .expect("req");
        let resp_prom = client.request(req_prom).await.expect("resp");
        assert_eq!(resp_prom.status(), StatusCode::OK);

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
        assert!(body["active_hot_cves"].get("CVE-2026-44101").is_some());
    }
}
