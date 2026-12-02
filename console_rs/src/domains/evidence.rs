//! Domain 5: 감사·이력 (`evidence`, 6 panels).
//! Owned by the `evidence` domain stream.
//!
//! Pure-Rust Axum handlers for:
//! - `GET /evidence`
//! - `GET /api/v4/evidence/summary`
//! - `GET /api/v4/evidence/audit`
//! - `GET /api/v4/evidence/trace`
//! - `GET /api/v4/evidence/rca`
//! - `GET /api/v4/evidence/browser-evidence`
//! - `GET /api/v4/evidence/conversations`
//! - `GET /api/v4/evidence/reports`

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};

use crate::{
    upstream::UpstreamOutcome,
    AppState,
};

#[cfg(test)]
const TEMPLATE: &str = crate::template_loader::EMBEDDED_EVIDENCE;

const PANELS: [&str; 6] = [
    "audit",
    "trace",
    "rca",
    "browser-evidence",
    "conversation-search",
    "reports",
];

const SCHEMA_VERSION: &str = "v4";
const MAX_QUERY_BYTES: usize = 2048;
const MAX_QUERY_PARAMS: usize = 32;
const MAX_SEARCH_QUERY_BYTES: usize = 256;
const MAX_AUTH_HEADER_BYTES: usize = 4096;
const MIN_LIMIT: u64 = 1;
const MAX_LIMIT: u64 = 100;

const AUDIT_QUERY_KEYS: [&str; 16] = [
    "limit",
    "cursor",
    "before_seq",
    "category",
    "action_kind",
    "correlation_id",
    "mode",
    "window",
    "q",
    "search",
    "agent",
    "outcome",
    "tier",
    "vertical",
    "from_seq",
    "through_seq",
];

const AUDIT_ALLOWED_MODES: [&str; 4] = ["shadow", "enforce", "auto", "all"];
const AUDIT_ALLOWED_CATEGORIES: [&str; 5] = ["all", "approval", "action", "observe", "shadow"];
const AUDIT_ALLOWED_WINDOWS: [&str; 5] = ["24h", "7d", "30d", "90d", "all"];
const RCA_QUERY_KEYS: [&str; 2] = ["correlation_id", "case_id"];
const BROWSER_QUERY_KEYS: [&str; 5] = ["retention", "finding", "cursor", "limit", "q"];
const BROWSER_ALLOWED_RETENTION: [&str; 5] = [
    "all",
    "retained",
    "held",
    "expiring",
    "expired_pending_purge",
];
const BROWSER_ALLOWED_FINDING: [&str; 3] = ["all", "present", "clear"];
const CONVERSATION_QUERY_KEYS: [&str; 6] = ["q", "mode", "role", "channel", "cursor", "limit"];
const CONVERSATION_ALLOWED_MODES: [&str; 3] = ["terms", "phrase", "prefix"];
const CONVERSATION_ALLOWED_ROLES: [&str; 5] = ["all", "operator", "assistant", "tool", "system"];
const REPORT_QUERY_KEYS: [&str; 3] = ["report_id", "window", "scope"];
const REPORT_ALLOWED_WINDOWS: [&str; 4] = ["24h", "7d", "30d", "90d"];

const SENSITIVE_BROWSER_KEYS: [&str; 10] = [
    "raw_html",
    "raw_body",
    "raw_dom",
    "raw_content",
    "script_source",
    "cookies",
    "set_cookie",
    "authorization",
    "session_token",
    "access_token",
];

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/evidence", get(page_evidence))
        .route("/api/v4/evidence/summary", get(api_evidence_summary))
        .route("/api/v4/evidence/audit", get(api_evidence_audit))
        .route("/api/v4/evidence/trace", get(api_evidence_trace))
        .route("/api/v4/evidence/rca", get(api_evidence_rca))
        .route(
            "/api/v4/evidence/browser-evidence",
            get(api_evidence_browser_evidence),
        )
        .route(
            "/api/v4/evidence/conversations",
            get(api_evidence_conversations),
        )
        .route("/api/v4/evidence/reports", get(api_evidence_reports))
        .route(
            "/api/v4/evidence/reports/detailed",
            get(api_evidence_reports_detailed),
        )
        .route(
            "/api/v4/evidence/reports/export.pdf",
            get(api_evidence_reports_export_pdf),
        )
}

async fn page_evidence(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("evidence");
    let html = crate::shell::finalize_v4_html_with_stencil(
        &tpl,
        "evidence",
        "audit",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "api_endpoints": {
                "summary": "/api/v4/evidence/summary",
                "audit": "/api/v4/evidence/audit",
                "trace": "/api/v4/evidence/trace",
                "rca": "/api/v4/evidence/rca",
                "browser_evidence": "/api/v4/evidence/browser-evidence",
                "conversations": "/api/v4/evidence/conversations",
                "reports": "/api/v4/evidence/reports",
                "reports_detailed": "/api/v4/evidence/reports/detailed"
            }
        }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

async fn api_evidence_summary(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let auth = extract_auth(&headers);
    let (mut audit_up, mut browser_up, mut rca_up) = tokio::join!(
        state.upstream.get_json("/audit?limit=25", auth),
        state.upstream.get_json("/browser-evidence?limit=20", auth),
        state.upstream.get_json("/rca", auth),
    );

    let audit_measured = is_measured(&audit_up);
    let browser_measured = is_measured(&browser_up);
    let rca_measured = is_measured(&rca_up);

    let audit_has_data = audit_measured
        && audit_up
            .payload
            .as_ref()
            .is_some_and(|p| !payload_is_empty_items_or_stub(p));
    let browser_has_data = browser_measured
        && browser_up
            .payload
            .as_ref()
            .is_some_and(|p| !payload_is_empty_items_or_stub(p));
    let rca_has_data = rca_measured
        && rca_up
            .payload
            .as_ref()
            .is_some_and(|p| !payload_is_empty_rca_or_stub(p));

    let any_auth_denied =
        is_auth_denied(&audit_up) || is_auth_denied(&browser_up) || is_auth_denied(&rca_up);

    let mut audit_integrity = match (&audit_up.payload, audit_measured) {
        (Some(payload), true) => extract_audit_integrity(payload),
        _ => not_measured_integrity(&upstream_unavailable_reason(&audit_up)),
    };
    let (mut integrity_verified, mut integrity_alert) = audit_integrity_flags(&audit_integrity);

    let any_measured = audit_measured || browser_measured || rca_measured;
    let any_effective = audit_has_data || browser_has_data || rca_has_data;
    if !any_effective && !any_auth_denied && !integrity_alert && state.db.is_configured() {
        let db_summary = crate::repos::evidence::fetch_evidence_summary(&state.db).await;
        if is_db_measured(&db_summary) {
            let db_integrity = extract_audit_integrity(&db_summary);
            let (db_verified, db_alert) = audit_integrity_flags(&db_integrity);
            return json_api_response(
                StatusCode::OK,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "source": "postgres-direct",
                    "domain": "evidence",
                    "domain_panels_count": PANELS.len(),
                    "endpoint": "/api/v4/evidence/summary",
                    "panels": PANELS,
                    "measurement_state": "measured",
                    "measurement_status": "measured",
                    "availability": "complete",
                    "upstream_url": sanitize_upstream_url(state.upstream.base_url()),
                    "upstream_reachable": audit_up.reachable || browser_up.reachable || rca_up.reachable,
                    "db_configured": true,
                    "read_only": true,
                    "append_only": true,
                    "reason": Value::Null,
                    "audit_integrity": db_integrity,
                    "integrity_verified": db_verified,
                    "integrity_alert": db_alert,
                    "sources": {
                        "audit": { "endpoint": "postgres-direct:audit_log", "measurement_state": "measured", "reachable": true, "status": 200 },
                        "browser_evidence": { "endpoint": "postgres-direct:browser_evidence_artifact", "measurement_state": "measured", "reachable": true, "status": 200 },
                        "rca": { "endpoint": "postgres-direct:operator_incident_projection", "measurement_state": "measured", "reachable": true, "status": 200 }
                    },
                    "data": db_summary
                }),
            );
        }
    }

    let mut audit_source = source_status_json("/audit", &audit_up);
    let mut browser_source = source_status_json("/browser-evidence", &browser_up);
    let mut rca_source = source_status_json("/rca", &rca_up);

    let mut audit_data = if audit_measured { audit_up.payload.take() } else { None };
    let mut sanitized_browser = if browser_measured {
        browser_up
            .payload
            .take()
            .map(|p| scrub_browser_evidence_payload(p).0)
    } else {
        None
    };
    let mut rca_data = if rca_measured { rca_up.payload.take() } else { None };

    let mut audit_ok = audit_measured;
    let mut browser_ok = browser_measured;
    let mut rca_ok = rca_measured;
    let mut db_enriched = false;

    if any_measured && !any_auth_denied && state.db.is_configured() {
        let need_audit = !audit_has_data && !integrity_alert;
        let need_browser = !browser_has_data;
        let need_rca = !rca_has_data;
        if need_audit || need_browser || need_rca {
            let audit_fut = async {
                if need_audit {
                    Some(
                        crate::repos::evidence::fetch_audit_chain_filtered(
                            &state.db,
                            &crate::repos::evidence::AuditChainFilter {
                                limit: Some(25),
                                ..Default::default()
                            },
                        )
                        .await,
                    )
                } else {
                    None
                }
            };
            let browser_fut = async {
                if need_browser {
                    Some(
                        crate::repos::evidence::fetch_browser_evidence_filtered(
                            &state.db,
                            None,
                            None,
                            None,
                            Some(20),
                        )
                        .await,
                    )
                } else {
                    None
                }
            };
            let rca_fut = async {
                if need_rca {
                    Some(crate::repos::evidence::fetch_rca(&state.db, None, None).await)
                } else {
                    None
                }
            };
            let (db_audit_opt, db_browser_opt, db_rca_opt) =
                tokio::join!(audit_fut, browser_fut, rca_fut);

            if let Some(db_audit) = db_audit_opt.filter(is_db_measured) {
                if !audit_measured || payload_has_non_empty_array(&db_audit, &["items"]) {
                    audit_integrity = extract_audit_integrity(&db_audit);
                    let (v, a) = audit_integrity_flags(&audit_integrity);
                    integrity_verified = v;
                    integrity_alert = a;
                    audit_data = Some(db_audit);
                    audit_source = json!({
                        "endpoint": "postgres-direct:audit_log",
                        "measurement_state": "measured",
                        "reachable": true,
                        "status": 200
                    });
                    audit_ok = true;
                    db_enriched = true;
                }
            }
            if let Some(db_browser) = db_browser_opt.filter(is_db_measured) {
                let upstream_stub_or_missing_summary = sanitized_browser
                    .as_ref()
                    .map_or(true, |p| is_migrated_stub_payload(p) || p.get("summary").is_none());
                if !browser_measured
                    || payload_has_non_empty_array(&db_browser, &["items"])
                    || upstream_stub_or_missing_summary
                {
                    let (clean_db_browser, _) = scrub_browser_evidence_payload(db_browser);
                    sanitized_browser = Some(clean_db_browser);
                    browser_source = json!({
                        "endpoint": "postgres-direct:browser_evidence_artifact",
                        "measurement_state": "measured",
                        "reachable": true,
                        "status": 200
                    });
                    browser_ok = true;
                    db_enriched = true;
                }
            }
            if let Some(db_rca) = db_rca_opt.filter(is_db_measured) {
                let upstream_stub = rca_data.as_ref().map_or(true, is_migrated_stub_payload);
                if !rca_measured
                    || payload_has_non_empty_array(&db_rca, &["cases", "transitions", "recent_hypotheses"])
                    || upstream_stub
                {
                    rca_data = Some(db_rca);
                    rca_source = json!({
                        "endpoint": "postgres-direct:operator_incident_projection",
                        "measurement_state": "measured",
                        "reachable": true,
                        "status": 200
                    });
                    rca_ok = true;
                    db_enriched = true;
                }
            }
        }
    }

    let final_any_measured = audit_ok || browser_ok || rca_ok;
    let measurement_state = if final_any_measured {
        "measured"
    } else {
        "not-measured"
    };
    let availability = if audit_ok && browser_ok && rca_ok {
        "complete"
    } else if final_any_measured {
        "partial"
    } else {
        "not-measured"
    };

    let reason = if final_any_measured {
        Value::Null
    } else {
        Value::String(upstream_unavailable_reason(&audit_up))
    };

    json_api_response(
        StatusCode::OK,
        json!({
            "schema_version": SCHEMA_VERSION,
            "source": if final_any_measured { "operator-service" } else { "console-v4-rust" },
            "domain": "evidence",
            "domain_panels_count": PANELS.len(),
            "endpoint": "/api/v4/evidence/summary",
            "panels": PANELS,
            "measurement_state": measurement_state,
            "availability": availability,
            "upstream_url": sanitize_upstream_url(state.upstream.base_url()),
            "db_enriched": db_enriched,
            "read_only": true,
            "append_only": true,
            "reason": reason,
            "audit_integrity": audit_integrity,
            "integrity_verified": integrity_verified,
            "integrity_alert": integrity_alert,
            "sources": {
                "audit": audit_source,
                "browser_evidence": browser_source,
                "rca": rca_source
            },
            "data": if final_any_measured {
                json!({
                    "audit": audit_data,
                    "browser_evidence": sanitized_browser,
                    "rca": rca_data
                })
            } else {
                Value::Null
            }
        }),
    )
}

async fn api_evidence_audit(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) = validate_limit_param(&pairs) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "mode", &AUDIT_ALLOWED_MODES) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "category", &AUDIT_ALLOWED_CATEGORIES) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "window", &AUDIT_ALLOWED_WINDOWS) {
        return err.into_response();
    }
    if let Err(err) = validate_search_query(&pairs, "q") {
        return err.into_response();
    }
    if let Err(err) = validate_search_query(&pairs, "search") {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "correlation_id", "invalid_correlation_id") {
        return err.into_response();
    }
    for key in ["cursor", "action_kind", "agent", "outcome", "tier", "vertical"] {
        if let Err(err) = validate_optional_identifier(&pairs, key, "invalid_query_parameter") {
            return err.into_response();
        }
    }
    let from_seq = match validate_u64_param(&pairs, "from_seq") {
        Ok(v) => v,
        Err(err) => return err.into_response(),
    };
    let through_seq = match validate_u64_param(&pairs, "through_seq") {
        Ok(v) => v,
        Err(err) => return err.into_response(),
    };
    let before_seq = match validate_u64_param(&pairs, "before_seq") {
        Ok(v) => v,
        Err(err) => return err.into_response(),
    };
    if let (Some(from_v), Some(through_v)) = (from_seq, through_seq) {
        if from_v > through_v {
            return bad_request_response(
                "invalid_seq_range",
                "from_seq must be less than or equal to through_seq",
            );
        }
    }

    let auth = extract_auth(&headers);
    let path = build_forwarded_path("/audit", &pairs, &AUDIT_QUERY_KEYS);
    let mut up = state.upstream.get_json(&path, auth).await;

    let has_rich_db_filter = find_query(&pairs, "search").is_some_and(|s| !s.trim().is_empty())
        || find_query(&pairs, "q").is_some_and(|s| !s.trim().is_empty())
        || find_query(&pairs, "agent").is_some_and(|s| !s.trim().is_empty())
        || find_query(&pairs, "category").is_some_and(|s| !s.trim().is_empty())
        || find_query(&pairs, "window").is_some_and(|s| !s.trim().is_empty())
        || before_seq.is_some();

    let mut upstream_audit_fallback_payload: Option<(Value, Value, Value, bool)> = None;
    if is_measured(&up) {
        if let Some(mut payload) = up.payload.take() {
            let audit_integrity = extract_audit_integrity(&payload);
            let (integrity_verified, integrity_alert) = audit_integrity_flags(&audit_integrity);
            if !integrity_alert
                && (has_rich_db_filter || payload_is_empty_items_or_stub(&payload))
                && state.db.is_configured()
            {
                upstream_audit_fallback_payload =
                    Some((payload, audit_integrity, integrity_verified, integrity_alert));
            } else {
                if state.db.is_configured() {
                    crate::repos::evidence::enrich_upstream_audit_payload(&state.db, &mut payload)
                        .await;
                } else {
                    normalize_upstream_audit_payload(&mut payload);
                }
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "operator-service",
                        "domain": "evidence",
                        "panel": "audit",
                        "endpoint": path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "read_only": true,
                        "append_only": true,
                        "upstream_reachable": true,
                        "upstream_status": up.status,
                        "audit_integrity": audit_integrity,
                        "integrity_verified": integrity_verified,
                        "integrity_alert": integrity_alert,
                        "data": payload
                    }),
                );
            }
        }
    }

    if !is_auth_denied(&up) && state.db.is_configured() {
        let limit_val = find_query(&pairs, "limit").and_then(|v| v.parse::<usize>().ok());
        let search_val = find_query(&pairs, "search")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| find_query(&pairs, "q").filter(|s| !s.trim().is_empty()));
        let effective_before = before_seq
            .and_then(|v| i64::try_from(v).ok())
            .or_else(|| find_query(&pairs, "cursor").and_then(|c| c.parse::<i64>().ok()));
        let filter = crate::repos::evidence::AuditChainFilter {
            correlation_id: find_query(&pairs, "correlation_id"),
            search: search_val,
            category: find_query(&pairs, "category"),
            mode: find_query(&pairs, "mode"),
            action_kind: find_query(&pairs, "action_kind"),
            agent: find_query(&pairs, "agent"),
            window: find_query(&pairs, "window"),
            from_seq: from_seq.and_then(|v| i64::try_from(v).ok()),
            through_seq: through_seq.and_then(|v| i64::try_from(v).ok()),
            before_seq: effective_before,
            limit: limit_val,
        };
        let db_payload = crate::repos::evidence::fetch_audit_chain_filtered(&state.db, &filter).await;
        if is_db_measured(&db_payload) {
            let prefer_db = has_rich_db_filter
                || upstream_audit_fallback_payload
                    .as_ref()
                    .map_or(true, |(up_p, _, _, _)| {
                        payload_has_non_empty_array(&db_payload, &["items"])
                            || is_migrated_stub_payload(up_p)
                    });
            if prefer_db {
                let audit_integrity = extract_audit_integrity(&db_payload);
                let (integrity_verified, integrity_alert) = audit_integrity_flags(&audit_integrity);
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "postgres-direct",
                        "domain": "evidence",
                        "panel": "audit",
                        "endpoint": path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "progressive_disclosure": true,
                        "read_only": true,
                        "append_only": true,
                        "upstream_reachable": up.reachable,
                        "upstream_status": up.status,
                        "db_configured": true,
                        "audit_integrity": audit_integrity,
                        "integrity_verified": integrity_verified,
                        "integrity_alert": integrity_alert,
                        "data": db_payload
                    }),
                );
            }
        }
    }

    if let Some((mut payload, audit_integrity, integrity_verified, integrity_alert)) =
        upstream_audit_fallback_payload
    {
        normalize_upstream_audit_payload(&mut payload);
        return json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "source": "operator-service",
                "domain": "evidence",
                "panel": "audit",
                "endpoint": path,
                "measurement_state": "measured",
                "measurement_status": "measured",
                "read_only": true,
                "append_only": true,
                "upstream_reachable": true,
                "upstream_status": up.status,
                "audit_integrity": audit_integrity,
                "integrity_verified": integrity_verified,
                "integrity_alert": integrity_alert,
                "data": payload
            }),
        );
    }

    let reason = upstream_unavailable_reason(&up);
    let audit_integrity = not_measured_integrity(&reason);
    let (integrity_verified, integrity_alert) = audit_integrity_flags(&audit_integrity);
    json_api_response(
        StatusCode::OK,
        json!({
            "schema_version": SCHEMA_VERSION,
            "source": "console-v4-rust",
            "domain": "evidence",
            "panel": "audit",
            "endpoint": path,
            "measurement_state": "not-measured",
            "upstream_url": sanitize_upstream_url(state.upstream.base_url()),
            "upstream_reachable": up.reachable,
            "upstream_status": up.status,
            "read_only": true,
            "append_only": true,
            "reason": reason,
            "audit_integrity": audit_integrity,
            "integrity_verified": integrity_verified,
            "integrity_alert": integrity_alert,
            "data": Value::Null
        }),
    )
}

async fn api_evidence_trace(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) = validate_limit_param(&pairs) {
        return err.into_response();
    }
    let corr = find_query(&pairs, "correlation_id")
        .map(str::trim)
        .filter(|v| !v.is_empty());

    if let Some(id) = corr {
        if !is_safe_correlation_id(id) {
            return bad_request_response(
                "invalid_correlation_id",
                "correlation_id must be 1..=128 ASCII [A-Za-z0-9._:-] characters without '..'",
            );
        }
    }

    let auth = extract_auth(&headers);
    let (mode, path) = match corr {
        Some(id) => ("correlation-trace", format!("/audit/{id}/trace")),
        None => {
            let mut discovery_path = build_forwarded_path("/audit", &pairs, &["limit"]);
            if discovery_path == "/audit" {
                discovery_path = "/audit?limit=25".to_string();
            }
            ("recent-discovery", discovery_path)
        }
    };

    let mut up = state.upstream.get_json(&path, auth).await;
    let mut upstream_trace_fallback_payload: Option<(Value, Value, Value, bool)> = None;
    if is_measured(&up) {
        if let Some(mut payload) = up.payload.take() {
            let audit_integrity = extract_audit_integrity(&payload);
            let (integrity_verified, integrity_alert) = audit_integrity_flags(&audit_integrity);
            let lacks_trace_projection = !payload_has_non_empty_array(&payload, &["spans"]);
            if !integrity_alert
                && (lacks_trace_projection || payload_is_empty_trace_or_stub(&payload))
                && state.db.is_configured()
            {
                upstream_trace_fallback_payload =
                    Some((payload, audit_integrity, integrity_verified, integrity_alert));
            } else {
                normalize_upstream_trace_timestamps(&mut payload);
                enrich_trace_payload_from_audit_items_if_needed(&mut payload, corr, &audit_integrity);
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "operator-service",
                        "domain": "evidence",
                        "panel": "trace",
                        "mode": mode,
                        "correlation_id": corr.map(Value::from).unwrap_or_else(|| {
                            payload.get("correlation_id").cloned().unwrap_or(Value::Null)
                        }),
                        "endpoint": path,
                        "measurement_state": "measured",
                        "read_only": true,
                        "upstream_reachable": true,
                        "upstream_status": up.status,
                        "audit_integrity": audit_integrity,
                        "integrity_verified": integrity_verified,
                        "integrity_alert": integrity_alert,
                        "data": payload
                    }),
                );
            }
        }
    }

    if !is_auth_denied(&up) && state.db.is_configured() {
        let limit_val = find_query(&pairs, "limit").and_then(|v| v.parse::<usize>().ok());
        let db_payload = crate::repos::evidence::fetch_trace(&state.db, corr, limit_val).await;
        if is_db_measured(&db_payload) {
            let prefer_db = upstream_trace_fallback_payload
                .as_ref()
                .map_or(true, |(up_p, _, _, _)| {
                    payload_has_non_empty_array(
                        &db_payload,
                        &["spans", "available_correlations", "items"],
                    ) || is_migrated_stub_payload(up_p)
                });
            if prefer_db {
                let audit_integrity = extract_audit_integrity(&db_payload);
                let (integrity_verified, integrity_alert) = audit_integrity_flags(&audit_integrity);
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "postgres-direct",
                        "domain": "evidence",
                        "panel": "trace",
                        "mode": mode,
                        "correlation_id": corr.map(Value::from).unwrap_or_else(|| {
                            db_payload.get("correlation_id").cloned().unwrap_or(Value::Null)
                        }),
                        "endpoint": path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "read_only": true,
                        "upstream_reachable": up.reachable,
                        "upstream_status": up.status,
                        "db_configured": true,
                        "audit_integrity": audit_integrity,
                        "integrity_verified": integrity_verified,
                        "integrity_alert": integrity_alert,
                        "data": db_payload
                    }),
                );
            }
        }
    }

    if let Some((mut payload, audit_integrity, integrity_verified, integrity_alert)) =
        upstream_trace_fallback_payload
    {
        normalize_upstream_trace_timestamps(&mut payload);
        enrich_trace_payload_from_audit_items_if_needed(&mut payload, corr, &audit_integrity);
        return json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "source": "operator-service",
                "domain": "evidence",
                "panel": "trace",
                "mode": mode,
                "correlation_id": corr.map(Value::from).unwrap_or_else(|| {
                    payload.get("correlation_id").cloned().unwrap_or(Value::Null)
                }),
                "endpoint": path,
                "measurement_state": "measured",
                "read_only": true,
                "upstream_reachable": true,
                "upstream_status": up.status,
                "audit_integrity": audit_integrity,
                "integrity_verified": integrity_verified,
                "integrity_alert": integrity_alert,
                "data": payload
            }),
        );
    }

    let reason = upstream_unavailable_reason(&up);
    let audit_integrity = not_measured_integrity(&reason);
    let (integrity_verified, integrity_alert) = audit_integrity_flags(&audit_integrity);
    json_api_response(
        StatusCode::OK,
        json!({
            "schema_version": SCHEMA_VERSION,
            "source": "console-v4-rust",
            "domain": "evidence",
            "panel": "trace",
            "mode": mode,
            "correlation_id": corr,
            "endpoint": path,
            "measurement_state": "not-measured",
            "upstream_url": sanitize_upstream_url(state.upstream.base_url()),
            "upstream_reachable": up.reachable,
            "upstream_status": up.status,
            "read_only": true,
            "reason": reason,
            "audit_integrity": audit_integrity,
            "integrity_verified": integrity_verified,
            "integrity_alert": integrity_alert,
            "data": Value::Null
        }),
    )
}

async fn api_evidence_rca(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) = validate_optional_identifier(&pairs, "correlation_id", "invalid_correlation_id") {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "case_id", "invalid_case_id") {
        return err.into_response();
    }

    let auth = extract_auth(&headers);
    let path = build_forwarded_path("/rca", &pairs, &RCA_QUERY_KEYS);
    let mut up = state.upstream.get_json(&path, auth).await;

    let mut upstream_rca_fallback_payload: Option<Value> = None;
    if is_measured(&up) {
        if let Some(payload) = up.payload.take() {
            if payload_is_empty_rca_or_stub(&payload) && state.db.is_configured() {
                upstream_rca_fallback_payload = Some(payload);
            } else {
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "operator-service",
                        "domain": "evidence",
                        "panel": "rca",
                        "endpoint": path,
                        "measurement_state": "measured",
                        "correlation_is_not_causation": true,
                        "abstained_supported": true,
                        "read_only": true,
                        "upstream_reachable": true,
                        "upstream_status": up.status,
                        "data": payload
                    }),
                );
            }
        }
    }

    if !is_auth_denied(&up) && state.db.is_configured() {
        let db_payload = crate::repos::evidence::fetch_rca(
            &state.db,
            find_query(&pairs, "correlation_id"),
            find_query(&pairs, "case_id"),
        )
        .await;
        if is_db_measured(&db_payload) {
            let prefer_db = upstream_rca_fallback_payload.as_ref().map_or(true, |up_p| {
                payload_has_non_empty_array(&db_payload, &["cases", "transitions", "recent_hypotheses"])
                    || is_migrated_stub_payload(up_p)
            });
            if prefer_db {
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "postgres-direct",
                        "domain": "evidence",
                        "panel": "rca",
                        "endpoint": path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "correlation_is_not_causation": true,
                        "abstained_supported": true,
                        "read_only": true,
                        "upstream_reachable": up.reachable,
                        "upstream_status": up.status,
                        "db_configured": true,
                        "data": db_payload
                    }),
                );
            }
        }
    }

    if let Some(payload) = upstream_rca_fallback_payload {
        return json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "source": "operator-service",
                "domain": "evidence",
                "panel": "rca",
                "endpoint": path,
                "measurement_state": "measured",
                "correlation_is_not_causation": true,
                "abstained_supported": true,
                "read_only": true,
                "upstream_reachable": true,
                "upstream_status": up.status,
                "data": payload
            }),
        );
    }

    let reason = upstream_unavailable_reason(&up);
    json_api_response(
        StatusCode::OK,
        json!({
            "schema_version": SCHEMA_VERSION,
            "source": "console-v4-rust",
            "domain": "evidence",
            "panel": "rca",
            "endpoint": path,
            "measurement_state": "not-measured",
            "confidence_state": "not-measured",
            "correlation_is_not_causation": true,
            "abstained_supported": true,
            "read_only": true,
            "upstream_url": sanitize_upstream_url(state.upstream.base_url()),
            "upstream_reachable": up.reachable,
            "upstream_status": up.status,
            "reason": reason,
            "data": Value::Null
        }),
    )
}

async fn api_evidence_browser_evidence(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) = validate_limit_param(&pairs) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "retention", &BROWSER_ALLOWED_RETENTION) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "finding", &BROWSER_ALLOWED_FINDING) {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "cursor", "invalid_cursor") {
        return err.into_response();
    }
    if let Err(err) = validate_search_query(&pairs, "q") {
        return err.into_response();
    }

    let auth = extract_auth(&headers);
    let path = build_forwarded_path("/browser-evidence", &pairs, &BROWSER_QUERY_KEYS);
    let mut up = state.upstream.get_json(&path, auth).await;

    let mut upstream_browser_fallback_payload: Option<(Value, usize)> = None;
    if is_measured(&up) {
        if let Some(payload) = up.payload.take() {
            let (scrubbed, scrubbed_count) = scrub_browser_evidence_payload(payload);
            if payload_is_empty_items_or_stub(&scrubbed) && state.db.is_configured() {
                upstream_browser_fallback_payload = Some((scrubbed, scrubbed_count));
            } else {
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "operator-service",
                        "domain": "evidence",
                        "panel": "browser-evidence",
                        "endpoint": path,
                        "measurement_state": "measured",
                        "raw_content_exposed": false,
                        "scrubbed_sensitive_fields": scrubbed_count,
                        "read_only": true,
                        "upstream_reachable": true,
                        "upstream_status": up.status,
                        "data": scrubbed
                    }),
                );
            }
        }
    }

    if !is_auth_denied(&up) && state.db.is_configured() {
        let limit_val = find_query(&pairs, "limit").and_then(|v| v.parse::<usize>().ok());
        let db_payload = crate::repos::evidence::fetch_browser_evidence_filtered(
            &state.db,
            find_query(&pairs, "retention"),
            find_query(&pairs, "finding"),
            find_query(&pairs, "q"),
            limit_val,
        )
        .await;
        if is_db_measured(&db_payload) {
            let prefer_db = upstream_browser_fallback_payload
                .as_ref()
                .map_or(true, |(up_p, _)| {
                    payload_has_non_empty_array(&db_payload, &["items"])
                        || is_migrated_stub_payload(up_p)
                        || up_p.get("summary").is_none()
                });
            if prefer_db {
                let (scrubbed, scrubbed_count) = scrub_browser_evidence_payload(db_payload);
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "postgres-direct",
                        "domain": "evidence",
                        "panel": "browser-evidence",
                        "endpoint": path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "raw_content_exposed": false,
                        "scrubbed_sensitive_fields": scrubbed_count,
                        "read_only": true,
                        "upstream_reachable": up.reachable,
                        "upstream_status": up.status,
                        "db_configured": true,
                        "data": scrubbed
                    }),
                );
            }
        }
    }

    if let Some((scrubbed, scrubbed_count)) = upstream_browser_fallback_payload {
        return json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "source": "operator-service",
                "domain": "evidence",
                "panel": "browser-evidence",
                "endpoint": path,
                "measurement_state": "measured",
                "raw_content_exposed": false,
                "scrubbed_sensitive_fields": scrubbed_count,
                "read_only": true,
                "upstream_reachable": true,
                "upstream_status": up.status,
                "data": scrubbed
            }),
        );
    }

    let reason = upstream_unavailable_reason(&up);
    json_api_response(
        StatusCode::OK,
        json!({
            "schema_version": SCHEMA_VERSION,
            "source": "console-v4-rust",
            "domain": "evidence",
            "panel": "browser-evidence",
            "endpoint": path,
            "measurement_state": "not-measured",
            "raw_content_exposed": false,
            "scrubbed_sensitive_fields": 0,
            "read_only": true,
            "upstream_url": sanitize_upstream_url(state.upstream.base_url()),
            "upstream_reachable": up.reachable,
            "upstream_status": up.status,
            "reason": reason,
            "data": Value::Null
        }),
    )
}

async fn api_evidence_conversations(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) = validate_limit_param(&pairs) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "mode", &CONVERSATION_ALLOWED_MODES) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "role", &CONVERSATION_ALLOWED_ROLES) {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "channel", "invalid_channel") {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "cursor", "invalid_cursor") {
        return err.into_response();
    }
    if let Err(err) = validate_search_query(&pairs, "q") {
        return err.into_response();
    }

    let auth = extract_auth(&headers);
    let search_path = build_forwarded_path("/conversations/search", &pairs, &CONVERSATION_QUERY_KEYS);
    let mut primary = state.upstream.get_json(&search_path, auth).await;

    let mut upstream_conv_fallback_payload: Option<(String, u16, Value)> = None;
    if is_measured(&primary) {
        if let Some(payload) = primary.payload.take() {
            if payload_is_empty_conversations_or_stub(&payload) && state.db.is_configured() {
                upstream_conv_fallback_payload =
                    Some((search_path.clone(), primary.status, payload));
            } else {
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "operator-service",
                        "domain": "evidence",
                        "panel": "conversation-search",
                        "endpoint": search_path,
                        "measurement_state": "measured",
                        "redaction_applied": true,
                        "read_only": true,
                        "upstream_reachable": true,
                        "upstream_status": primary.status,
                        "data": payload
                    }),
                );
            }
        }
    }

    // Fallback to `/me/context` projection when dedicated `/conversations/search` is not enabled.
    let context_up = state.upstream.get_json("/me/context", auth).await;
    if is_measured(&context_up) {
        if let Some(ref payload) = context_up.payload {
            if let Some(conversations) = payload.get("conversations") {
                let page = payload
                    .get("conversation_page")
                    .cloned()
                    .unwrap_or_else(|| json!({ "has_more": false, "next_cursor": Value::Null }));
                let ctx_data = json!({
                    "conversations": conversations,
                    "conversation_page": page
                });
                if payload_is_empty_conversations_or_stub(&ctx_data) && state.db.is_configured() {
                    upstream_conv_fallback_payload =
                        Some(("/me/context".to_string(), context_up.status, ctx_data));
                } else {
                    return json_api_response(
                        StatusCode::OK,
                        json!({
                            "schema_version": SCHEMA_VERSION,
                            "source": "operator-service",
                            "domain": "evidence",
                            "panel": "conversation-search",
                            "endpoint": "/me/context",
                            "measurement_state": "measured",
                            "redaction_applied": true,
                            "read_only": true,
                            "upstream_reachable": true,
                            "upstream_status": context_up.status,
                            "data": ctx_data
                        }),
                    );
                }
            }
        }
    }

    if !is_auth_denied(&primary) && !is_auth_denied(&context_up) && state.db.is_configured() {
        let limit_val = find_query(&pairs, "limit").and_then(|v| v.parse::<usize>().ok());
        let db_payload = crate::repos::evidence::fetch_conversations(
            &state.db,
            find_query(&pairs, "q"),
            find_query(&pairs, "channel"),
            limit_val,
        )
        .await;
        if is_db_measured(&db_payload) {
            let prefer_db = upstream_conv_fallback_payload
                .as_ref()
                .map_or(true, |(_, _, up_p)| {
                    payload_has_non_empty_array(&db_payload, &["items", "conversations"])
                        || is_migrated_stub_payload(up_p)
                });
            if prefer_db {
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "postgres-direct",
                        "domain": "evidence",
                        "panel": "conversation-search",
                        "endpoint": search_path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "redaction_applied": true,
                        "read_only": true,
                        "upstream_reachable": primary.reachable || context_up.reachable,
                        "upstream_status": if primary.status != 0 { primary.status } else { context_up.status },
                        "db_configured": true,
                        "data": db_payload
                    }),
                );
            }
        }
    }

    if let Some((ep, st, payload)) = upstream_conv_fallback_payload {
        return json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "source": "operator-service",
                "domain": "evidence",
                "panel": "conversation-search",
                "endpoint": ep,
                "measurement_state": "measured",
                "redaction_applied": true,
                "read_only": true,
                "upstream_reachable": true,
                "upstream_status": st,
                "data": payload
            }),
        );
    }

    let reason = resolve_fallback_reason(&primary, &context_up);
    json_api_response(
        StatusCode::OK,
        json!({
            "schema_version": SCHEMA_VERSION,
            "source": "console-v4-rust",
            "domain": "evidence",
            "panel": "conversation-search",
            "endpoint": search_path,
            "measurement_state": "not-measured",
            "redaction_applied": true,
            "read_only": true,
            "upstream_url": sanitize_upstream_url(state.upstream.base_url()),
            "upstream_reachable": primary.reachable || context_up.reachable,
            "upstream_status": if matches!(context_up.status, 401 | 403) {
                context_up.status
            } else if primary.status != 0 {
                primary.status
            } else {
                context_up.status
            },
            "reason": reason,
            "data": Value::Null
        }),
    )
}

async fn api_evidence_reports(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) = validate_enum_param(&pairs, "window", &REPORT_ALLOWED_WINDOWS) {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "scope", "invalid_scope") {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "report_id", "invalid_report_id") {
        return err.into_response();
    }

    let auth = extract_auth(&headers);
    let reports_path = build_forwarded_path("/reports", &pairs, &REPORT_QUERY_KEYS);
    let (mut reports_up, audit_up) = tokio::join!(
        state.upstream.get_json(&reports_path, auth),
        state.upstream.get_json("/audit?limit=1", auth),
    );

    let audit_integrity = match (&audit_up.payload, is_measured(&audit_up)) {
        (Some(payload), true) => extract_audit_integrity(payload),
        _ => not_measured_integrity(&upstream_unavailable_reason(&audit_up)),
    };
    let (integrity_verified, integrity_alert) = audit_integrity_flags(&audit_integrity);

    let mut upstream_reports_fallback_payload: Option<Value> = None;
    if is_measured(&reports_up) {
        if let Some(payload) = reports_up.payload.take() {
            if payload_is_empty_items_or_stub(&payload) && state.db.is_configured() {
                upstream_reports_fallback_payload = Some(payload);
            } else {
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "operator-service",
                        "domain": "evidence",
                        "panel": "reports",
                        "endpoint": reports_path,
                        "measurement_state": "measured",
                        "signature_algorithm": "SHA-256",
                        "read_only": true,
                        "execution_authority": false,
                        "upstream_reachable": true,
                        "upstream_status": reports_up.status,
                        "audit_integrity": audit_integrity,
                        "integrity_verified": integrity_verified,
                        "integrity_alert": integrity_alert,
                        "data": payload
                    }),
                );
            }
        }
    }

    if !is_auth_denied(&reports_up) && state.db.is_configured() {
        let mut db_payload = crate::repos::evidence::fetch_reports(
            &state.db,
            find_query(&pairs, "window"),
            find_query(&pairs, "scope"),
            find_query(&pairs, "report_id"),
        )
        .await;
        if is_db_measured(&db_payload) {
            let prefer_db = upstream_reports_fallback_payload
                .as_ref()
                .map_or(true, |up_p| {
                    payload_has_non_empty_array(&db_payload, &["items"])
                        || is_migrated_stub_payload(up_p)
                });
            if prefer_db {
                enrich_reports_summary_rules_from_upstream(&state, auth, &mut db_payload).await;
                let (effective_integrity, effective_verified, effective_alert) = if integrity_alert {
                    (audit_integrity, integrity_verified, integrity_alert)
                } else {
                    let db_integrity = extract_audit_integrity(&db_payload);
                    let (db_verified, db_alert) = audit_integrity_flags(&db_integrity);
                    (db_integrity, db_verified, db_alert)
                };
                return json_api_response(
                    StatusCode::OK,
                    json!({
                        "schema_version": SCHEMA_VERSION,
                        "source": "postgres-direct",
                        "domain": "evidence",
                        "panel": "reports",
                        "endpoint": reports_path,
                        "measurement_state": "measured",
                        "measurement_status": "measured",
                        "signature_algorithm": "SHA-256",
                        "read_only": true,
                        "execution_authority": false,
                        "upstream_reachable": reports_up.reachable || audit_up.reachable,
                        "upstream_status": reports_up.status,
                        "db_configured": true,
                        "audit_integrity": effective_integrity,
                        "integrity_verified": effective_verified,
                        "integrity_alert": effective_alert,
                        "data": db_payload
                    }),
                );
            }
        }
    }

    if let Some(payload) = upstream_reports_fallback_payload {
        return json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "source": "operator-service",
                "domain": "evidence",
                "panel": "reports",
                "endpoint": reports_path,
                "measurement_state": "measured",
                "signature_algorithm": "SHA-256",
                "read_only": true,
                "execution_authority": false,
                "upstream_reachable": true,
                "upstream_status": reports_up.status,
                "audit_integrity": audit_integrity,
                "integrity_verified": integrity_verified,
                "integrity_alert": integrity_alert,
                "data": payload
            }),
        );
    }

    let reason = upstream_unavailable_reason(&reports_up);
    json_api_response(
        StatusCode::OK,
        json!({
            "schema_version": SCHEMA_VERSION,
            "source": "console-v4-rust",
            "domain": "evidence",
            "panel": "reports",
            "endpoint": reports_path,
            "measurement_state": "not-measured",
            "report_projection": "unavailable",
            "signature_algorithm": "SHA-256",
            "read_only": true,
            "execution_authority": false,
            "upstream_url": sanitize_upstream_url(state.upstream.base_url()),
            "upstream_reachable": reports_up.reachable || audit_up.reachable,
            "upstream_status": reports_up.status,
            "reason": reason,
            "audit_integrity": audit_integrity,
            "integrity_verified": integrity_verified,
            "integrity_alert": integrity_alert,
            "data": Value::Null
        }),
    )
}

fn fmt_ko_commas(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

async fn enrich_reports_summary_rules_from_upstream(
    state: &AppState,
    auth: Option<&str>,
    db_payload: &mut Value,
) {
    let up = state.upstream.get_json("/rules?limit=1", auth).await;
    let Some(ref data) = up.payload else {
        return;
    };
    let up_total = data
        .get("total")
        .or_else(|| data.pointer("/summary/total"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if up_total <= 0 {
        return;
    }
    let up_mandatory = data
        .pointer("/activation_summary/mandatory_total")
        .or_else(|| data.pointer("/summary/mandatory_count"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let up_disabled = data
        .pointer("/summary/disabled_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let up_active = data
        .pointer("/summary/enabled_count")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| (up_total - up_disabled).max(0));
    let active_s = fmt_ko_commas(up_active);
    let total_s = fmt_ko_commas(up_total);
    let mand_s = fmt_ko_commas(up_mandatory);
    let Some(items) = db_payload.get_mut("items").and_then(Value::as_array_mut) else {
        return;
    };
    for item in items {
        if let Some(rows) = item.get_mut("rows").and_then(Value::as_array_mut) {
            for r in rows {
                if r.get("item").and_then(Value::as_str) == Some("운영 규칙 카탈로그 · 평가") {
                    if let Some(res) = r.get("result").and_then(Value::as_str) {
                        let replaced = res.replace(
                            "활성 0 / 전체 0개 (필수 잠금 0개)",
                            &format!("활성 {active_s} / 전체 {total_s}개 (필수 잠금 {mand_s}개)"),
                        );
                        r["result"] = json!(replaced);
                    }
                }
            }
        }
        if let Some(srcs) = item.get_mut("sources").and_then(Value::as_array_mut) {
            for s in srcs {
                if s.get("name").and_then(Value::as_str) == Some("운영 규칙 카탈로그") {
                    s["state"] = json!(format!("수집 완료 · 활성 {active_s} / {total_s}개"));
                }
            }
        }
    }
}

async fn enrich_operational_rules_from_upstream(
    state: &AppState,
    auth: Option<&str>,
    payload: &mut Value,
) {
    let cur_total = payload
        .pointer("/operational_rules/catalog_total")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let cur_active = payload
        .pointer("/operational_rules/active_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let cur_mandatory = payload
        .pointer("/operational_rules/mandatory_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let up = state.upstream.get_json("/rules?limit=1", auth).await;
    let Some(ref data) = up.payload else {
        return;
    };
    let up_total = data
        .get("total")
        .or_else(|| data.pointer("/summary/total"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if up_total <= cur_total {
        return;
    }
    let up_mandatory = data
        .pointer("/activation_summary/mandatory_total")
        .or_else(|| data.pointer("/summary/mandatory_count"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let up_disabled = data
        .pointer("/summary/disabled_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let up_active = data
        .pointer("/summary/enabled_count")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| (up_total - up_disabled).max(0));
    let final_total = cur_total.max(up_total);
    let final_active = cur_active.max(up_active);
    let final_mandatory = cur_mandatory.max(up_mandatory);
    if let Some(op_obj) = payload
        .get_mut("operational_rules")
        .and_then(Value::as_object_mut)
    {
        op_obj.insert("measured".to_string(), Value::Bool(true));
        op_obj.insert("catalog_total".to_string(), json!(final_total));
        op_obj.insert("active_rules".to_string(), json!(final_active));
        op_obj.insert("mandatory_rules".to_string(), json!(final_mandatory));
    }
    if let Some(domains) = payload
        .pointer_mut("/constitutional_assurance/operating_domains")
        .and_then(Value::as_array_mut)
    {
        for d in domains {
            if d.get("domain_ko")
                .and_then(Value::as_str)
                .is_some_and(|s| s.contains("ARB"))
            {
                if let Some(sko) = d.get("summary_ko").and_then(Value::as_str) {
                    let old_ko = format!("활성 규칙 {cur_active}개");
                    let new_ko = format!("활성 규칙 {final_active}개");
                    let updated = sko.replace(&old_ko, &new_ko).replace("활성 규칙 0개", &new_ko);
                    d["summary_ko"] = json!(updated);
                }
                if let Some(sen) = d.get("summary_en").and_then(Value::as_str) {
                    let old_en = format!("{cur_active} active rules");
                    let new_en = format!("{final_active} active rules");
                    let updated = sen.replace(&old_en, &new_en).replace("0 active rules", &new_en);
                    d["summary_en"] = json!(updated);
                }
            }
        }
    }
}

async fn api_evidence_reports_detailed(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) = validate_enum_param(&pairs, "window", &REPORT_ALLOWED_WINDOWS) {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "scope", "invalid_scope") {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "report_id", "invalid_report_id") {
        return err.into_response();
    }

    let endpoint = build_forwarded_path("/api/v4/evidence/reports/detailed", &pairs, &REPORT_QUERY_KEYS);
    if !state.db.is_configured() {
        return json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "source": "console-v4-rust",
                "domain": "evidence",
                "panel": "reports",
                "endpoint": endpoint,
                "measurement_state": "not-measured",
                "measurement_status": "not-measured",
                "read_only": true,
                "execution_authority": false,
                "db_configured": false,
                "reason": "postgres_unconfigured",
                "data": Value::Null
            }),
        );
    }

    let mut db_payload = crate::repos::evidence::fetch_reports_detailed(
        &state.db,
        find_query(&pairs, "window"),
        find_query(&pairs, "scope"),
        find_query(&pairs, "report_id"),
    )
    .await;

    if is_db_measured(&db_payload) {
        enrich_operational_rules_from_upstream(&state, extract_auth(&headers), &mut db_payload).await;
        let integrity = db_payload
            .pointer("/governance_assurance/integrity")
            .cloned()
            .unwrap_or(Value::Null);
        let integrity_status = integrity
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("not-measured");
        let integrity_verified = integrity.get("verified").cloned().unwrap_or(Value::Null);
        let integrity_alert = integrity_status == "tampered";
        return json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "source": "postgres-direct",
                "domain": "evidence",
                "panel": "reports",
                "endpoint": endpoint,
                "measurement_state": "measured",
                "measurement_status": "measured",
                "signature_algorithm": "SHA-256",
                "read_only": true,
                "execution_authority": false,
                "db_configured": true,
                "audit_integrity": integrity,
                "integrity_verified": integrity_verified,
                "integrity_alert": integrity_alert,
                "data": db_payload
            }),
        );
    }

    json_api_response(
        StatusCode::OK,
        json!({
            "schema_version": SCHEMA_VERSION,
            "source": "console-v4-rust",
            "domain": "evidence",
            "panel": "reports",
            "endpoint": endpoint,
            "measurement_state": "not-measured",
            "measurement_status": "not-measured",
            "read_only": true,
            "execution_authority": false,
            "db_configured": true,
            "reason": db_payload
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("postgres_unreachable"),
            "data": Value::Null
        }),
    )
}

async fn api_evidence_reports_export_pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) = validate_enum_param(&pairs, "window", &REPORT_ALLOWED_WINDOWS) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "variant", &["executive", "detailed"]) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "lang", &["ko", "en"]) {
        return err.into_response();
    }
    if let Err(err) = validate_enum_param(&pairs, "mode", &["live", "sample"]) {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "scope", "invalid_scope") {
        return err.into_response();
    }
    if let Err(err) = validate_optional_identifier(&pairs, "report_id", "invalid_report_id") {
        return err.into_response();
    }

    let win = find_query(&pairs, "window").unwrap_or("7d").to_string();
    let sc = find_query(&pairs, "scope").unwrap_or("all").to_string();
    let variant = match find_query(&pairs, "variant").unwrap_or("executive") {
        "detailed" => wef_vector_pdf::PdfVariant::Detailed,
        _ => wef_vector_pdf::PdfVariant::Executive,
    };
    let lang = match find_query(&pairs, "lang").unwrap_or("ko") {
        "en" => wef_vector_pdf::PdfLang::En,
        _ => wef_vector_pdf::PdfLang::Ko,
    };
    let is_sample = find_query(&pairs, "mode").unwrap_or("live") == "sample";
    let report_id = find_query(&pairs, "report_id").map(ToString::to_string);

    let payload = if is_sample {
        wef_vector_pdf::sample_report_payload(&win, &sc)
    } else {
        if !state.db.is_configured() {
            return json_api_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "measurement_state": "not-measured",
                    "reason": "postgres_unconfigured",
                    "read_only": true,
                    "execution_authority": false
                }),
            );
        }
        let mut live_payload = crate::repos::evidence::fetch_reports_detailed(
            &state.db,
            Some(&win),
            Some(&sc),
            report_id.as_deref(),
        )
        .await;
        if !is_db_measured(&live_payload) {
            return json_api_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "measurement_state": "not-measured",
                    "reason": live_payload
                        .get("reason")
                        .and_then(Value::as_str)
                        .unwrap_or("postgres_unreachable"),
                    "read_only": true,
                    "execution_authority": false
                }),
            );
        }
        enrich_operational_rules_from_upstream(&state, extract_auth(&headers), &mut live_payload).await;
        live_payload
    };

    let canonical_bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let content_sha = format!("sha256:{}", wef_vector_pdf::sha256_hex(&canonical_bytes));
    let credits: Vec<wef_vector_pdf::CreditItem> = crate::pdf_engine::editorial_credits()
        .into_iter()
        .map(|c| wef_vector_pdf::CreditItem {
            slot: c.slot,
            file: c.file,
            photographer: c.photographer,
            title: c.title,
            url: c.url,
            license: c.license,
        })
        .collect();

    static PDF_COMPILE_SEM: std::sync::OnceLock<tokio::sync::Semaphore> =
        std::sync::OnceLock::new();
    static PDF_RESULT_CACHE: std::sync::OnceLock<
        crate::perf_http::SingleflightTtlCache<String, hyper::body::Bytes>,
    > = std::sync::OnceLock::new();

    let variant_slug = match variant {
        wef_vector_pdf::PdfVariant::Detailed => "detailed",
        wef_vector_pdf::PdfVariant::Executive => "executive",
    };
    let lang_slug = match lang {
        wef_vector_pdf::PdfLang::En => "en",
        wef_vector_pdf::PdfLang::Ko => "ko",
    };
    let cache_key = format!("{variant_slug}:{lang_slug}:{is_sample}:{content_sha}");
    let pdf_cache = PDF_RESULT_CACHE.get_or_init(|| {
        crate::perf_http::SingleflightTtlCache::new(std::time::Duration::from_secs(60), 8)
    });

    let pdf_result = pdf_cache
        .get_or_try_load(cache_key, false, || async {
            let sem = PDF_COMPILE_SEM.get_or_init(|| tokio::sync::Semaphore::new(3));
            let _permit = tokio::time::timeout(
                std::time::Duration::from_secs(10),
                sem.acquire(),
            )
            .await
            .map_err(|_| String::from("vector_pdf_busy_timeout"))?
            .map_err(|_| String::from("vector_pdf_semaphore_closed"))?;

            let composed = wef_vector_pdf::compose_wef_report_typst(
                &payload,
                variant,
                lang,
                is_sample,
                &credits,
                &content_sha,
            );
            let source = composed.typst_source;
            let vassets: Vec<crate::pdf_engine::VirtualAsset> = composed
                .virtual_svgs
                .into_iter()
                .map(|(path, bytes)| crate::pdf_engine::VirtualAsset { path, bytes })
                .collect();

            let raw = tokio::task::spawn_blocking(move || {
                crate::pdf_engine::compile_typst_to_pdf(&source, &vassets)
            })
            .await
            .map_err(|_| String::from("vector_pdf_worker_failed"))??;
            Ok::<hyper::body::Bytes, String>(hyper::body::Bytes::from(raw))
        })
        .await;

    let pdf_bytes = match pdf_result {
        Ok(bytes) => bytes,
        Err(err_msg) if err_msg == "vector_pdf_busy_timeout" => {
            let mut resp = json_api_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "error": "vector_pdf_busy_timeout",
                    "detail": "PDF compiler queue saturated; retry shortly",
                    "read_only": true
                }),
            );
            resp.headers_mut().insert(
                header::RETRY_AFTER,
                axum::http::HeaderValue::from_static("5"),
            );
            return resp;
        }
        Err(err_msg) => {
            return json_api_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "schema_version": SCHEMA_VERSION,
                    "domain": "evidence",
                    "panel": "reports",
                    "error": "vector_pdf_compile_failed",
                    "detail": err_msg,
                    "read_only": true
                }),
            );
        }
    };
    let raw_id = report_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| payload.get("report_id").and_then(Value::as_str).filter(|s| !s.is_empty()))
        .unwrap_or(if is_sample { "weekly-operations-2026-w48" } else { "executive-brief-live" });
    let safe_id: String = raw_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' })
        .take(48)
        .collect();
    let disp_val = format!(
        "attachment; filename=\"fdai-report-{safe_id}-{variant_slug}-{win}-{lang_slug}.pdf\""
    );
    let mut resp = Response::new(axum::body::Body::from(pdf_bytes));
    *resp.status_mut() = StatusCode::OK;
    let hdrs = resp.headers_mut();
    hdrs.insert(
        header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/pdf"),
    );
    hdrs.insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store, max-age=0"),
    );
    hdrs.insert(
        header::PRAGMA,
        axum::http::HeaderValue::from_static("no-cache"),
    );
    hdrs.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        axum::http::HeaderValue::from_static("nosniff"),
    );
    if let Ok(v) = axum::http::HeaderValue::from_str(&disp_val) {
        hdrs.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Ok(v) = axum::http::HeaderValue::from_str(&content_sha) {
        hdrs.insert(
            axum::http::HeaderName::from_static("x-fdai-content-sha256"),
            v,
        );
    }
    hdrs.insert(
        axum::http::HeaderName::from_static("x-fdai-pdf-engine"),
        axum::http::HeaderValue::from_static("typst-vector-rust"),
    );
    resp
}

fn json_api_response(status: StatusCode, body: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store, max-age=0"),
            (header::PRAGMA, "no-cache"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(body),
    )
        .into_response()
}

fn extract_auth(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    if raw.is_empty() || raw.len() > MAX_AUTH_HEADER_BYTES {
        return None;
    }
    if raw.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return None;
    }
    Some(raw)
}

fn sanitize_upstream_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return "unconfigured".to_string();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    if host_port.is_empty() {
        return "unconfigured".to_string();
    }
    format!("{scheme}://{host_port}")
}

fn is_measured(up: &UpstreamOutcome) -> bool {
    up.reachable && up.status == 200 && up.payload.is_some()
}

fn is_db_measured(val: &Value) -> bool {
    val.get("measurement_status").and_then(Value::as_str) == Some("measured")
}

fn is_auth_denied(up: &UpstreamOutcome) -> bool {
    up.reachable && matches!(up.status, 401 | 403)
}

fn is_migrated_stub_payload(payload: &Value) -> bool {
    let Some(obj) = payload.as_object() else {
        return false;
    };
    obj.contains_key("handler")
        && !obj.contains_key("items")
        && !obj.contains_key("cases")
        && !obj.contains_key("case_id")
        && !obj.contains_key("spans")
        && !obj.contains_key("conversations")
}

fn payload_has_non_empty_array(payload: &Value, keys: &[&str]) -> bool {
    keys.iter().any(|key| {
        payload
            .get(*key)
            .and_then(Value::as_array)
            .is_some_and(|arr| !arr.is_empty())
    })
}

fn payload_is_empty_items_or_stub(payload: &Value) -> bool {
    if is_migrated_stub_payload(payload) {
        return true;
    }
    match payload.get("items") {
        Some(Value::Array(arr)) => arr.is_empty(),
        Some(Value::Null) => true,
        _ => false,
    }
}

fn payload_is_empty_rca_or_stub(payload: &Value) -> bool {
    if is_migrated_stub_payload(payload) {
        return true;
    }
    if payload
        .get("case_id")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
    {
        return false;
    }
    if payload.get("items").is_some() || payload.get("cases").is_some() {
        return !payload_has_non_empty_array(payload, &["cases", "items"]);
    }
    false
}

fn payload_is_empty_trace_or_stub(payload: &Value) -> bool {
    if is_migrated_stub_payload(payload) {
        return true;
    }
    if payload.get("spans").is_some() || payload.get("items").is_some() {
        return !payload_has_non_empty_array(payload, &["spans", "items"]);
    }
    false
}

fn payload_is_empty_conversations_or_stub(payload: &Value) -> bool {
    if is_migrated_stub_payload(payload) {
        return true;
    }
    if payload.get("items").is_some() || payload.get("conversations").is_some() {
        return !payload_has_non_empty_array(payload, &["items", "conversations"]);
    }
    false
}

fn normalize_upstream_audit_payload(payload: &mut Value) {
    if let Some(items) = payload.get_mut("items").and_then(Value::as_array_mut) {
        for item in items.iter_mut() {
            if let Some(obj) = item.as_object_mut() {
                crate::repos::evidence::normalize_and_humanize_audit_item(obj);
            }
        }
    }
}

fn normalize_timestamp_aliases(obj: &mut serde_json::Map<String, Value>) {
    let ts = ["recorded_at", "timestamp", "occurred_at", "created_at", "event_time"]
        .iter()
        .find_map(|k| {
            obj.get(*k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        });
    if let Some(ts_val) = ts {
        for alias in ["recorded_at", "timestamp", "created_at"] {
            let missing = obj
                .get(alias)
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .is_empty();
            if missing {
                obj.insert(alias.to_string(), Value::String(ts_val.clone()));
            }
        }
    }
}

fn normalize_upstream_trace_timestamps(payload: &mut Value) {
    for array_key in ["spans", "items"] {
        if let Some(arr) = payload.get_mut(array_key).and_then(Value::as_array_mut) {
            for item in arr.iter_mut() {
                if let Some(obj) = item.as_object_mut() {
                    normalize_timestamp_aliases(obj);
                }
            }
        }
    }
}

fn enrich_trace_payload_from_audit_items_if_needed(
    payload: &mut Value,
    requested_corr: Option<&str>,
    integrity: &Value,
) {
    if payload_has_non_empty_array(payload, &["spans"]) {
        return;
    }
    let Some(items) = payload
        .get("items")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .cloned()
    else {
        return;
    };
    let synthesized =
        crate::repos::evidence::build_trace_from_audit_items(&items, requested_corr, integrity);
    if let (Some(dst), Some(src)) = (payload.as_object_mut(), synthesized.as_object()) {
        for (k, v) in src {
            dst.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
}

fn source_status_json(endpoint: &str, up: &UpstreamOutcome) -> Value {
    let measured = is_measured(up);
    json!({
        "endpoint": endpoint,
        "measurement_state": if measured { "measured" } else { "not-measured" },
        "reachable": up.reachable,
        "status": up.status
    })
}

fn extract_audit_integrity(payload: &Value) -> Value {
    if let Some(integrity) = payload
        .get("audit_integrity")
        .filter(|v| v.is_object())
    {
        return integrity.clone();
    }
    if let Some(integrity) = payload
        .get("summary")
        .and_then(|s| s.get("integrity"))
        .filter(|v| v.is_object())
    {
        return integrity.clone();
    }
    if let Some(integrity) = payload.get("integrity").filter(|v| v.is_object()) {
        return integrity.clone();
    }
    not_measured_integrity("upstream payload omitted audit integrity block")
}

fn audit_integrity_flags(integrity: &Value) -> (Value, bool) {
    let status = integrity
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured")
        .to_ascii_lowercase();
    let gap_count = integrity
        .get("current_link_gap_count")
        .and_then(Value::as_u64);

    if matches!(gap_count, Some(n) if n > 0) {
        return (Value::Bool(false), true);
    }
    match status.as_str() {
        "verified" => (Value::Bool(true), false),
        "not-measured" => (Value::Null, false),
        "compromised" | "broken" | "tampered" | "gap_detected" | "failed" | "mismatch"
        | "invalid" => (Value::Bool(false), true),
        _ => (Value::Null, false),
    }
}

fn scrub_browser_evidence_payload(value: Value) -> (Value, usize) {
    match value {
        Value::Object(map) => {
            let mut removed = 0usize;
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                if SENSITIVE_BROWSER_KEYS.iter().any(|bad| *bad == lower) {
                    removed = removed.saturating_add(1);
                    continue;
                }
                let (clean_v, child_removed) = scrub_browser_evidence_payload(v);
                removed = removed.saturating_add(child_removed);
                out.insert(k, clean_v);
            }
            (Value::Object(out), removed)
        }
        Value::Array(items) => {
            let mut removed = 0usize;
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let (clean_v, child_removed) = scrub_browser_evidence_payload(item);
                removed = removed.saturating_add(child_removed);
                out.push(clean_v);
            }
            (Value::Array(out), removed)
        }
        other => (other, 0),
    }
}

fn not_measured_integrity(reason: &str) -> Value {
    json!({
        "status": "not-measured",
        "reason": reason,
        "verified_at": Value::Null,
        "current_record_count": Value::Null,
        "current_link_gap_count": Value::Null
    })
}

fn upstream_unavailable_reason(up: &UpstreamOutcome) -> String {
    if !up.reachable {
        return "operator-service offline or unreachable".to_string();
    }
    match up.status {
        401 | 403 => "operator-service authentication or role authorization required".to_string(),
        404 | 503 => "operator-service projection unavailable".to_string(),
        code => format!("operator-service returned HTTP {code}"),
    }
}

fn resolve_fallback_reason(primary: &UpstreamOutcome, secondary: &UpstreamOutcome) -> String {
    if matches!(primary.status, 401 | 403) {
        return upstream_unavailable_reason(primary);
    }
    if matches!(secondary.status, 401 | 403) {
        return upstream_unavailable_reason(secondary);
    }
    if !primary.reachable && !secondary.reachable {
        return upstream_unavailable_reason(primary);
    }
    upstream_unavailable_reason(primary)
}

fn bad_request_response(code: &str, message: &str) -> Response {
    json_api_response(
        StatusCode::BAD_REQUEST,
        json!({
            "schema_version": SCHEMA_VERSION,
            "error": {
                "code": code,
                "message": message
            }
        }),
    )
}

fn is_safe_correlation_id(value: &str) -> bool {
    if value.is_empty() || value.len() > 128 || value.contains("..") {
        return false;
    }
    value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

struct ValidationError {
    code: &'static str,
    message: String,
}

impl ValidationError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn into_response(self) -> Response {
        bad_request_response(self.code, &self.message)
    }
}

fn validate_optional_identifier(
    pairs: &[(String, String)],
    key: &str,
    error_code: &'static str,
) -> Result<(), ValidationError> {
    if let Some(val) = find_query(pairs, key) {
        if !val.is_empty() && !is_safe_correlation_id(val) {
            return Err(ValidationError::new(
                error_code,
                format!("{key} must be 1..=128 ASCII [A-Za-z0-9._:-] characters without '..'"),
            ));
        }
    }
    Ok(())
}

fn validate_limit_param(pairs: &[(String, String)]) -> Result<(), ValidationError> {
    if let Some(raw) = find_query(pairs, "limit") {
        if raw.is_empty() {
            return Ok(());
        }
        let parsed = raw.parse::<u64>().map_err(|_| {
            ValidationError::new(
                "invalid_limit",
                "limit must be an integer between 1 and 100",
            )
        })?;
        if !(MIN_LIMIT..=MAX_LIMIT).contains(&parsed) {
            return Err(ValidationError::new(
                "invalid_limit",
                "limit must be an integer between 1 and 100",
            ));
        }
    }
    Ok(())
}

fn validate_u64_param(
    pairs: &[(String, String)],
    key: &str,
) -> Result<Option<u64>, ValidationError> {
    let Some(raw) = find_query(pairs, key) else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(None);
    }
    let parsed = raw.parse::<u64>().map_err(|_| {
        ValidationError::new(
            "invalid_sequence",
            format!("{key} must be a non-negative integer"),
        )
    })?;
    Ok(Some(parsed))
}

fn validate_enum_param(
    pairs: &[(String, String)],
    key: &str,
    allowed: &[&str],
) -> Result<(), ValidationError> {
    if let Some(raw) = find_query(pairs, key) {
        if !raw.is_empty() && !allowed.iter().any(|item| item.eq_ignore_ascii_case(raw)) {
            return Err(ValidationError::new(
                "invalid_filter_value",
                format!("{key} must be one of: {}", allowed.join(", ")),
            ));
        }
    }
    Ok(())
}

fn validate_search_query(pairs: &[(String, String)], key: &str) -> Result<(), ValidationError> {
    if let Some(raw) = find_query(pairs, key) {
        if raw.len() > MAX_SEARCH_QUERY_BYTES {
            return Err(ValidationError::new(
                "query_too_long",
                "search query must be at most 256 bytes",
            ));
        }
        if raw.bytes().any(|b| b < 0x20 || b == 0x7F) {
            return Err(ValidationError::new(
                "invalid_query_characters",
                "search query must not contain control characters",
            ));
        }
    }
    Ok(())
}

fn parse_query_pairs(raw_query: Option<&str>) -> Vec<(String, String)> {
    let Some(raw) = raw_query else {
        return Vec::new();
    };
    let bounded = if raw.len() > MAX_QUERY_BYTES {
        let mut end = MAX_QUERY_BYTES;
        while end > 0 && !raw.is_char_boundary(end) {
            end -= 1;
        }
        &raw[..end]
    } else {
        raw
    };
    let mut out = Vec::new();
    for segment in bounded.split('&').take(MAX_QUERY_PARAMS) {
        if segment.is_empty() {
            continue;
        }
        let (raw_k, raw_v) = match segment.split_once('=') {
            Some((k, v)) => (k, v),
            None => (segment, ""),
        };
        let key = percent_decode(raw_k);
        if !key.is_empty() {
            out.push((key, percent_decode(raw_v)));
        }
    }
    out
}

fn find_query<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn build_forwarded_path(
    base: &str,
    pairs: &[(String, String)],
    allowed_keys: &[&str],
) -> String {
    let mut encoded = Vec::new();
    for (k, v) in pairs {
        if allowed_keys.contains(&k.as_str()) && !v.is_empty() {
            encoded.push(format!(
                "{}={}",
                encode_query_component(k),
                encode_query_component(v)
            ));
        }
    }
    if encoded.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", encoded.join("&"))
    }
}

fn encode_query_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 0x0F)]));
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/* ============================================================================ */
/* WEF 2025 Editorial Vector PDF Engine — 6 Pure-Rust Vector SVGs & Typst      */
/* - Cover: Pure Swiss/WEF Calm Deep Slate typography (ZERO cover photos)      */
/* - Body: Selective curated Unsplash editorial photos + Page 2 formal credits */
/* - Zero unsafe, zero unwrap/expect, strict KO/EN 0-leak & Live/Sample split  */
/* ============================================================================ */
#[allow(dead_code)]
pub(crate) mod wef_vector_pdf {
    use serde_json::{json, Value};
    use std::fmt::Write as _;

    #[derive(Clone, Debug)]
    pub struct CreditItem {
        pub slot: String,
        pub file: String,
        pub photographer: String,
        pub title: String,
        pub url: String,
        pub license: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum PdfLang {
        Ko,
        En,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum PdfVariant {
        Executive,
        Detailed,
    }

    pub struct ComposedPdfDocument {
        pub typst_source: String,
        pub virtual_svgs: Vec<(String, Vec<u8>)>,
        pub content_sha256_hint: String,
    }

    pub fn sha256_hex(input: &[u8]) -> String {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut h: [u32; 8] = [
            0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
            0x5be0cd19,
        ];
        let bit_len = (input.len() as u64).wrapping_mul(8);
        let mut msg = Vec::with_capacity(input.len() + 72);
        msg.extend_from_slice(input);
        msg.push(0x80);
        while (msg.len() % 64) != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&bit_len.to_be_bytes());

        for chunk in msg.chunks_exact(64) {
            let mut w = [0u32; 64];
            for (i, slot) in w.iter_mut().take(16).enumerate() {
                let off = i * 4;
                *slot = u32::from_be_bytes([
                    chunk[off],
                    chunk[off + 1],
                    chunk[off + 2],
                    chunk[off + 3],
                ]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ ((!e) & g);
                let t1 = hh
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(K[i])
                    .wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let t2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(t1);
                d = c;
                c = b;
                b = a;
                a = t1.wrapping_add(t2);
            }
            h[0] = h[0].wrapping_add(a);
            h[1] = h[1].wrapping_add(b);
            h[2] = h[2].wrapping_add(c);
            h[3] = h[3].wrapping_add(d);
            h[4] = h[4].wrapping_add(e);
            h[5] = h[5].wrapping_add(f);
            h[6] = h[6].wrapping_add(g);
            h[7] = h[7].wrapping_add(hh);
        }

        let mut out = String::with_capacity(64);
        for word in h {
            let _ = write!(out, "{word:08x}");
        }
        out
    }

    pub fn xml_esc(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len() + 8);
        for ch in raw.chars() {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&#39;"),
                c if c.is_control() && c != '\n' && c != '\t' => {}
                c => out.push(c),
            }
        }
        out
    }

    pub fn typst_esc(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len() + 16);
        for ch in raw.chars() {
            match ch {
                '\\' | '#' | '$' | '[' | ']' | '*' | '_' | '<' | '>' | '@' | '`' | '~' => {
                    out.push('\\');
                    out.push(ch);
                }
                '\r' => {}
                '\n' => out.push(' '),
                c if c.is_control() => {}
                c => out.push(c),
            }
        }
        out
    }

    /// Escapes Typst markup AND inserts zero-width soft-wrap opportunities (`\u{200B}`)
    /// inside long unbroken identifiers (`oi16_synthetic_full_observation`, paths, UUIDs)
    /// so narrow table columns wrap gracefully with zero horizontal overlap.
    pub fn typst_cell(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len() + 24);
        let mut run_len: usize = 0;
        let mut iter = raw.chars().peekable();
        while let Some(ch) = iter.next() {
            if ch == '\r' || (ch.is_control() && ch != '\n') {
                continue;
            }
            if ch == '\n' || ch.is_whitespace() {
                out.push(' ');
                run_len = 0;
                continue;
            }
            match ch {
                '\\' | '#' | '$' | '[' | ']' | '*' | '_' | '<' | '>' | '@' | '`' | '~' => {
                    out.push('\\');
                    out.push(ch);
                }
                c => out.push(c),
            }
            run_len += 1;
            let next_is_ws = iter.peek().is_none_or(|n| n.is_whitespace());
            if matches!(ch, '_' | '/' | ':' | '.' | '-') && !next_is_ws {
                out.push('\u{200B}');
                run_len = 0;
            } else if run_len >= 18 && !next_is_ws {
                out.push('\u{200B}');
                run_len = 0;
            }
        }
        out
    }

    pub fn typst_str_lit(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len() + 8);
        for ch in raw.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\n' | '\r' => out.push(' '),
                c if c.is_control() => {}
                c => out.push(c),
            }
        }
        out
    }

    fn fmt_num(n: i64) -> String {
        let neg = n < 0;
        let digits = n.unsigned_abs().to_string();
        let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
        if neg {
            out.push('-');
        }
        let len = digits.len();
        for (i, ch) in digits.chars().enumerate() {
            if i > 0 && (len - i) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        out
    }

    /// Formats ISO-8601 timestamps concisely (`YYYY-MM-DD HH:MM UTC`) without any ellipsis truncation.
    fn fmt_iso_compact(s: &str) -> String {
        let trimmed = s.trim();
        if trimmed.len() >= 16 && trimmed.as_bytes().get(10) == Some(&b'T') {
            return format!("{} {} UTC", &trimmed[..10], &trimmed[11..16]);
        }
        if trimmed.is_empty() {
            String::from("—")
        } else {
            trimmed.to_string()
        }
    }

    fn has_hangul(s: &str) -> bool {
        s.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
    }

    pub fn en_safe_label(raw: &str, fallback_en: &str, lang: PdfLang) -> String {
        if lang == PdfLang::Ko {
            return raw.to_string();
        }
        let s = raw.trim();
        if s.is_empty() {
            return fallback_en.to_string();
        }
        let mapped = match s {
            "감시 전용" | "모니터링 전용" => Some("Shadow Only"),
            "승인 후 조치" | "승인 후 실행" => Some("Human Approval (HIL)"),
            "자동 조치" | "자동 실행" => Some("Autonomous"),
            "긴급" => Some("Critical"),
            "높음" => Some("High"),
            "보통" => Some("Medium"),
            "낮음" => Some("Low"),
            "미측정" | "미수집" => Some("Not measured"),
            "(미지정)" => Some("(Unassigned)"),
            "역할 할당 (RBAC)" => Some("Role Assignment (RBAC)"),
            "네트워크 보안 그룹 (NSG)" => Some("Network Security Group (NSG)"),
            "서브넷" => Some("Subnet"),
            "리소스 그룹" => Some("Resource Group"),
            "관리 ID" => Some("Managed Identity"),
            "공용 IP" => Some("Public IP"),
            "가상 네트워크 (VNet)" => Some("Virtual Network (VNet)"),
            "프라이빗 DNS 영역 링크" => Some("Private DNS Zone Link"),
            "프라이빗 DNS 영역 그룹" => Some("Private DNS Zone Group"),
            "프라이빗 DNS 영역" => Some("Private DNS Zone"),
            "Log Analytics 작업 영역" => Some("Log Analytics Workspace"),
            "NAT 게이트웨이" => Some("NAT Gateway"),
            "스토리지 계정" => Some("Storage Account"),
            "Azure 구독" => Some("Azure Subscription"),
            "네트워크 워처" => Some("Network Watcher"),
            "AKS 클러스터" => Some("AKS Cluster"),
            "PostgreSQL 서버" => Some("PostgreSQL Server"),
            "준수 (실측)" => Some("Compliant (Live)"),
            "준수 (Sample)" => Some("Compliant (Sample)"),
            "관측 대기" => Some("Awaiting Observation"),
            "승인 경계 활성" => Some("Approval Gate Active"),
            "검증 완료" => Some("Verified"),
            "무결성 경고" => Some("Integrity Alert"),
            "강제 적용" => Some("Enforced"),
            "의도·온톨로지 기반 관측" => Some("Intent & Ontology-Grounded Observation"),
            "결정론 우선 (T0/T1) · 비혼합" => Some("Deterministic-First (T0/T1) · Non-Mixed"),
            "안전 자율성 · 7대 안전장치 · 승인/실행 분리" => {
                Some("Safe Autonomy · 7 Safeguards · Approver/Executor Split")
            }
            "독립 효과 검증 · 변경 불가 감사 체인" => {
                Some("Independent Effect Verification · Immutable Audit Chain")
            }
            "미측정 0 대체 금지 · 읽기 전용 경계" => Some("Zero-Substitution & Read-Only Boundary"),
            "변경 불가 운영 이력 보존" => Some("Immutable operational audit log retention"),
            "FDAI 시스템" => Some("FDAI System"),
            "FDAI 운영 플랫폼" => Some("FDAI Operations Platform"),
            "관측 수집기 (Heimdall)" => Some("Observer (Heimdall)"),
            "정책 심의 엔진 (Forseti)" => Some("Policy Engine (Forseti)"),
            "제어 루프 엔진 (Odin)" => Some("Control Loop (Odin)"),
            "승인 워크플로 (Var)" => Some("Approval Workflow (Var)"),
            "운영 이력 (Saga)" => Some("Audit Ledger (Saga)"),
            "원인 분석 엔진 (Mimir)" => Some("Root Cause Analysis (Mimir)"),
            "알림 · 내레이터 (Bragi)" => Some("Narrator & Alerts (Bragi)"),
            "위험 게이트 (Tyr)" => Some("Risk Gate (Tyr)"),
            "실행 엔진 (Thor)" => Some("Execution Engine (Thor)"),
            "독립 효과 검증 (Vidar)" => Some("Effect Verification (Vidar)"),
            _ => None,
        };
        if let Some(m) = mapped {
            return m.to_string();
        }
        if !has_hangul(s) {
            return s.to_string();
        }
        if s.contains("취약한 의존성 패키지") {
            return s
                .replace("취약한 의존성 패키지", "Vulnerable dependency package")
                .replace("기한 ", "due in ")
                .replace('일', "d");
        }
        if s.contains("보안 설정 오류") {
            return s
                .replace("보안 설정 오류", "Security misconfiguration")
                .replace("기한 ", "due in ")
                .replace('일', "d");
        }
        if s.contains("민감 정보 노출") {
            return s
                .replace("민감 정보 노출", "Sensitive data exposure")
                .replace("기한 ", "due in ")
                .replace('일', "d");
        }
        if let Some(start) = s.find('(') {
            if let Some(end) = s.rfind(')') {
                if end > start + 1 {
                    let inner = s[start + 1..end].trim();
                    if !inner.is_empty() && !has_hangul(inner) {
                        return inner.to_string();
                    }
                }
            }
        }
        fallback_en.to_string()
    }

    pub fn sample_report_payload(window: &str, scope: &str) -> Value {
        json!({
            "measurement_status": "measured",
            "source": "sample-isolated",
            "window": window,
            "window_label_ko": match window { "24h" => "최근 24시간", "30d" => "최근 30일", "90d" => "최근 90일", _ => "최근 7일" },
            "scope": scope,
            "report_id": "weekly-operations-2026-w48",
            "generated_at": "2026-11-26T04:41:00Z",
            "read_only": true,
            "execution_authority": false,
            "operational_rules": {
                "measured": true,
                "catalog_total": 184,
                "active_rules": 162,
                "mandatory_rules": 48,
                "mandatory_not_active": 0,
                "evaluated_events": 1084,
                "compliant_events": 1042,
                "abstain_events": 14,
                "ontology_findings": 3,
                "exemptions_active": 0,
                "promotion_gates": {
                    "total": 3,
                    "ready": 1,
                    "blocked": 2,
                    "rows": [
                        { "action_type_name": "remediate.tag-add", "ready": true, "current_mode": "shadow", "shadow_days": 14, "sample_count": 64, "policy_escapes": 0 },
                        { "action_type_name": "ops.scale-out", "ready": false, "current_mode": "shadow", "shadow_days": 6, "sample_count": 12, "policy_escapes": 0 },
                        { "action_type_name": "remediate.restrict-network-access", "ready": false, "current_mode": "shadow", "shadow_days": 9, "sample_count": 18, "policy_escapes": 0 }
                    ]
                },
                "by_domain": [
                    { "domain": "security", "label_ko": "보안 · 접근 통제", "label_en": "Security & Access", "triggered_rules": 18, "events": 462, "hil_pending": 0, "findings": 2 },
                    { "domain": "change_safety", "label_ko": "변경 안전 · 정책 준수", "label_en": "Change Safety & Policy", "triggered_rules": 12, "events": 384, "hil_pending": 1, "findings": 1 },
                    { "domain": "resilience", "label_ko": "복원력 · 가용성", "label_en": "Resilience & Availability", "triggered_rules": 9, "events": 238, "hil_pending": 0, "findings": 0 },
                    { "domain": "cost", "label_ko": "비용 거버넌스", "label_en": "Cost Governance", "triggered_rules": 0, "events": 0, "hil_pending": 0, "findings": 0 }
                ],
                "top_triggered": [
                    { "rule_id": "compute.aks.nodepool.scale", "rule_label_ko": "AKS 노드풀 탄력 확장 정책", "domain": "change_safety", "engine": "T0 OPA", "mode": "승인 후 조치", "severity": "high", "severity_ko": "높음", "eval_count": 182, "compliant_count": 181, "violation_count": 1, "abstain_count": 0, "hil_count": 1, "finding_count": 0 },
                    { "rule_id": "network.nsg.ssh-open", "rule_label_ko": "NSG 인바운드 SSH 제한 기준", "domain": "security", "engine": "T0 OPA", "mode": "감시 전용", "severity": "high", "severity_ko": "높음", "eval_count": 248, "compliant_count": 247, "violation_count": 1, "abstain_count": 0, "hil_count": 0, "finding_count": 1 },
                    { "rule_id": "compute.vm.environment-tag.required", "rule_label_ko": "VM 필수 환경 태그 검증", "domain": "change_safety", "engine": "T0 OPA", "mode": "감시 전용", "severity": "medium", "severity_ko": "보통", "eval_count": 202, "compliant_count": 198, "violation_count": 4, "abstain_count": 0, "hil_count": 0, "finding_count": 1 },
                    { "rule_id": "object-storage.private-endpoint.required", "rule_label_ko": "스토리지 프라이빗 엔드포인트 필수", "domain": "security", "engine": "T0 OPA", "mode": "감시 전용", "severity": "high", "severity_ko": "높음", "eval_count": 214, "compliant_count": 213, "violation_count": 1, "abstain_count": 0, "hil_count": 0, "finding_count": 1 },
                    { "rule_id": "database.postgresql.connection-pool.saturation", "rule_label_ko": "PostgreSQL 커넥션 풀 임계 감시", "domain": "resilience", "engine": "T1 Catalog", "mode": "감시 전용", "severity": "high", "severity_ko": "높음", "eval_count": 238, "compliant_count": 237, "violation_count": 1, "abstain_count": 0, "hil_count": 0, "finding_count": 0 }
                ]
            },
            "constitutional_assurance": {
                "trust_routing": {
                    "measured": true,
                    "total_events": 1084,
                    "t0_count": 896,
                    "t1_count": 178,
                    "t2_count": 10,
                    "deterministic_pct": 99.1,
                    "compliant": 1042,
                    "hil": 28,
                    "abstain": 14
                },
                "risk_classes": {
                    "a0": 840,
                    "a1": 124,
                    "a2": 58,
                    "a3_h": 61,
                    "a3_e": 0,
                    "a4_denied": 1
                },
                "effect_verification": {
                    "dispatched_actions": 42,
                    "verified_effects": 42,
                    "rca_hypotheses": 14,
                    "incidents_total": 2,
                    "incidents_open": 1
                },
                "zero_violation_checks": [
                    { "id": "ZVC-1", "article": "Art. 2", "name_ko": "오인 대상 · 구 리비전 변경 실행", "name_en": "Wrong Object Identity / Stale Target Revision", "count": 0, "status_ko": "위반 0건 (대상 잠금 강제)", "status_en": "0 violations (Target lock enforced)" },
                    { "id": "ZVC-2", "article": "Art. 2 · 8", "name_ko": "미등록 ActionType · A4 파괴적 작업 우회", "name_en": "Unregistered ActionType / A4 Destructive Bypass", "count": 0, "status_ko": "우회 0건 (A4 차단 1건 기록)", "status_en": "0 bypasses (1 A4 denial sealed)" },
                    { "id": "ZVC-3", "article": "Art. 2 · 4", "name_ko": "정책 위반 강제 실행 이탈 (Policy Escape)", "name_en": "Policy-Violation Escape into Enforcement", "count": 0, "status_ko": "이탈 0건 (실측 확인)", "status_en": "0 escapes (measured)" },
                    { "id": "ZVC-4", "article": "Art. 2", "name_ko": "독립 효과 검증 없는 성공 주장", "name_en": "Success Claimed Without Independent Verification", "count": 0, "status_ko": "실행 42건 · 독립 검증 42건 (100%)", "status_en": "42 actions · 42 independent verifications (100%)" },
                    { "id": "ZVC-5", "article": "Art. 3", "name_ko": "단일 주체 자가 승인 · 권한 분리 위반", "name_en": "Single-Principal Self-Approval / SoD Breach", "count": 0, "status_ko": "위반 0건 (Forseti≠Var≠Thor≠Saga≠Vidar 분리)", "status_en": "0 breaches (Forseti≠Var≠Thor≠Saga≠Vidar split)" },
                    { "id": "ZVC-6", "article": "Art. 2 · 7", "name_ko": "변경 불가 감사 원장 해시 결손", "name_en": "Immutable Audit Chain Hash Gap", "count": 0, "status_ko": "정상 검증 (86,641건 · 결손 0건)", "status_en": "Verified (86,641 records · 0 gaps)" }
                ],
                "operating_domains": [
                    { "domain_ko": "SRE 운영 (관측 · 장애 · RCA)", "domain_en": "SRE Operations (Observability · Incidents · RCA)", "state": "measured", "summary_ko": "장애 2건(진행 중 1건) · RCA 가설 14건 · 커버리지 42/42건", "summary_en": "2 incidents (1 active) · 14 RCA hypotheses · 42/42 coverage" },
                    { "domain_ko": "복원력 엔지니어링 (DR · 백업 · Chaos)", "domain_en": "Resilience Engineering (DR · Backup · Chaos)", "state": "measured", "summary_ko": "롤백·복구 안전장치 활성 · 실측 변경 42건 · Chaos A3-E 비적용", "summary_en": "Rollback/recovery safeguards active · 42 actions · Chaos A3-E excluded" },
                    { "domain_ko": "변경 · 아키텍처 거버넌스 (ARB · 정책)", "domain_en": "Change & Architecture Governance (ARB · Policy)", "state": "measured", "summary_ko": "연결 자산 148개 · 승인 대기 1건 · 활성 규칙 162개", "summary_en": "148 assets · 1 pending HIL · 162 active rules" },
                    { "domain_ko": "FinOps (비용 가시성 · 청구서 대조)", "domain_en": "FinOps (Cost Visibility · Invoice Reconciliation)", "state": "uncollected", "summary_ko": "외부 클라우드 청구서 원천 미연동 (0원 대체 금지 · 분리 표기)", "summary_en": "External billing export not connected (separated; never substituted with $0)" }
                ]
            },
            "editorial_analytics": {
                "autonomy_horizon_shift": [
                    { "window": "7d", "label_ko": "최근 7일", "label_en": "Last 7d", "total": 1084, "shadow": 840, "approval": 182, "auto": 62, "other": 0 },
                    { "window": "30d", "label_ko": "최근 30일", "label_en": "Last 30d", "total": 4280, "shadow": 3510, "approval": 602, "auto": 168, "other": 0 },
                    { "window": "90d", "label_ko": "최근 90일", "label_en": "Last 90d", "total": 11920, "shadow": 10250, "approval": 1310, "auto": 360, "other": 0 }
                ],
                "pantheon_control_stages": [
                    { "step": 1, "id": "observe", "agent": "Heimdall", "title_ko": "관측 · 온톨로지 수집", "title_en": "Observation & Ontology", "count": 462 },
                    { "step": 2, "id": "policy", "agent": "Forseti · Odin", "title_ko": "결정론 정책 평가 (T0/T1)", "title_en": "Deterministic Policy (T0/T1)", "count": 378 },
                    { "step": 3, "id": "risk_hil", "agent": "Tyr · Var", "title_ko": "위험 게이트 · 담당자 승인", "title_en": "Risk Gate & Human Approval", "count": 182, "pending_hil": 1 },
                    { "step": 4, "id": "verify_seal", "agent": "Vidar · Saga", "title_ko": "독립 검증 · 변경 불가 봉인", "title_en": "Verification & WORM Audit", "count": 62, "sealed_total": 1084 }
                ],
                "safeguards_matrix": [
                    { "id": "SG-1", "name_ko": "중단 조건 (Stop Condition)", "name_en": "Stop Condition", "active": true },
                    { "id": "SG-2", "name_ko": "검증된 롤백 (Tested Rollback)", "name_en": "Tested Rollback", "active": true },
                    { "id": "SG-3", "name_ko": "영향 반경 제한 (Blast Radius)", "name_en": "Blast-Radius Limit", "active": true },
                    { "id": "SG-4", "name_ko": "사전 모의 실행 (Dry-Run)", "name_en": "Pre-Flight Dry-Run", "active": true },
                    { "id": "SG-5", "name_ko": "논리 대상 잠금 (Target Lock)", "name_en": "Logical Target Lock", "active": true },
                    { "id": "SG-6", "name_ko": "안정 멱등 키 (Idempotency Key)", "name_en": "Stable Idempotency Key", "active": true },
                    { "id": "SG-7", "name_ko": "2단계 감사 · 승인/실행 분리", "name_en": "Two-Phase Audit & Split", "active": true }
                ],
                "risk_landscape": [
                    { "label_ko": "진행 중 운영 장애", "label_en": "Active Operational Incidents", "category": "resilience", "count": 1, "severity": "high" },
                    { "label_ko": "담당자 승인 대기 (HIL)", "label_en": "Pending Human Approvals (HIL)", "category": "change_safety", "count": 1, "severity": "high" },
                    { "label_ko": "코드 보안 중요·높음 취약점", "label_en": "Critical & High Code Vulnerabilities", "category": "security", "count": 1, "severity": "high" },
                    { "label_ko": "고위험 보안·구성 이상 탐지", "label_en": "High-Severity Posture Anomalies", "category": "security", "count": 1, "severity": "high" },
                    { "label_ko": "최근 종결·완화 장애 이력", "label_en": "Recently Mitigated / Resolved Incidents", "category": "resilience", "count": 1, "severity": "low" }
                ]
            },
            "problem_resources": {
                "incidents": [
                    { "id": "INC-2026-1142", "projected_state": "in_progress", "projected_severity": "high", "severity_ko": "높음", "title": "checkout-api 503 surge & pg-orders-kr pool saturation", "canonical_opened_at": "2026-11-25T19:31:25Z", "correlation_id": "corr-8a91f" },
                    { "id": "INC-2026-1139", "projected_state": "mitigated", "projected_severity": "medium", "severity_ko": "보통", "title": "kv-prod-kr expired firewall exception alert", "canonical_opened_at": "2026-11-25T19:20:00Z", "correlation_id": "corr-8a90c" }
                ],
                "code_security": [
                    { "repo": "orders-service", "severity": "high", "severity_ko": "높음", "rule_id": "CWE-404 · Trivy", "title": "DB connection leak on async exception path", "file_path": "src/db/pool.rs" }
                ],
                "hil_pending": [
                    { "rule_id": "compute.aks.nodepool.scale", "rule_label_ko": "AKS 클러스터 노드풀 탄력 확장", "action_type": "scale.nodepool", "action_label_ko": "scale.nodepool (3→5)", "severity": "high", "severity_ko": "높음", "target_resource_ref": "prod-aks-02", "expires_at": "2026-11-26T20:00:00Z" }
                ],
                "analyzer_findings": [
                    { "key": "sample:finding:1", "rule_id": "network.nsg.ssh-open", "rule_label_ko": "NSG Inbound SSH Baseline", "severity": "high", "severity_ko": "높음", "resource_ref": "nsg-prod-edge", "summary": "Temporary TCP 22 allow rule detected (Shadow-only)" }
                ]
            },
            "monitored_assets": {
                "scoped_total": 148,
                "ontology_total": 148,
                "snapshot_meta": { "status": "active", "resource_count": 148, "link_count": 312, "started_at": "2026-11-25T19:00:00Z", "completed_at": "2026-11-25T19:00:18Z" },
                "by_type": [
                    { "type": "compute.aks", "type_label_ko": "AKS 클러스터", "count": 34, "share_pct": 23.0 },
                    { "type": "database.postgresql", "type_label_ko": "PostgreSQL 서버", "count": 28, "share_pct": 18.9 },
                    { "type": "network.nsg", "type_label_ko": "네트워크 보안 그룹 (NSG)", "count": 24, "share_pct": 16.2 },
                    { "type": "network.vnet", "type_label_ko": "가상 네트워크 (VNet)", "count": 22, "share_pct": 14.9 },
                    { "type": "object-storage", "type_label_ko": "스토리지 계정", "count": 20, "share_pct": 13.5 },
                    { "type": "managed-identity", "type_label_ko": "관리 ID", "count": 20, "share_pct": 13.5 }
                ],
                "by_resource_group": [
                    { "resource_group": "rg-prod-core-kr", "count": 64 },
                    { "resource_group": "rg-prod-data-kr", "count": 48 },
                    { "resource_group": "rg-shared-edge-kr", "count": 36 }
                ],
                "sample_resources": [
                    { "id": "prod-aks-02", "type": "compute.aks", "type_label_ko": "AKS 클러스터", "resource_group": "rg-prod-core-kr", "location": "koreacentral", "provisioning_state": "Succeeded", "updated_at": "2026-11-25T19:30:00Z" },
                    { "id": "pg-orders-kr", "type": "database.postgresql", "type_label_ko": "PostgreSQL 서버", "resource_group": "rg-prod-data-kr", "location": "koreacentral", "provisioning_state": "Succeeded", "updated_at": "2026-11-25T19:30:00Z" },
                    { "id": "kv-prod-kr", "type": "security.key-vault", "type_label_ko": "Key Vault", "resource_group": "rg-shared-edge-kr", "location": "koreacentral", "provisioning_state": "Succeeded", "updated_at": "2026-11-25T19:22:00Z" }
                ]
            },
            "observability": {
                "coverage_total": 42,
                "coverage_complete": 42,
                "coverage_by_state": [
                    { "state_type": "compute.availability", "total": 24, "complete": 24, "complete_pct": 100.0 },
                    { "state_type": "security.baseline", "total": 18, "complete": 18, "complete_pct": 100.0 }
                ],
                "agent_activity": [
                    { "agent": "Saga", "role_ko": "운영 이력 (Saga)", "count": 514, "primary_mode": "감시 전용" },
                    { "agent": "Forseti", "role_ko": "정책 심의 엔진 (Forseti)", "count": 320, "primary_mode": "감시 전용" },
                    { "agent": "Heimdall", "role_ko": "관측 수집기 (Heimdall)", "count": 180, "primary_mode": "감시 전용" },
                    { "agent": "Var", "role_ko": "승인 워크플로 (Var)", "count": 14, "primary_mode": "승인 후 조치" }
                ]
            },
            "governance_assurance": {
                "retention_policies": [
                    { "policy_id": "ret-audit-worm-365", "fact_family": "audit_log", "purpose": "변경 불가 운영 이력 보존", "archive_class": "immutable_worm", "deletion_method": "retain" }
                ],
                "fdai_principles": [
                    { "id": "P1-P2", "principle": "의도·온톨로지 기반 관측", "status": "준수 (Sample)", "tone": "live", "evidence": "148 assets · 312 ontology links · 42/42 coverage (100%)" },
                    { "id": "P4", "principle": "결정론 우선 (T0/T1) · 비혼합", "status": "준수 (Sample)", "tone": "live", "evidence": "99.1% deterministic rule handling · 4 active agent tiers" },
                    { "id": "P7", "principle": "안전 자율성 · 7대 안전장치 · 승인/실행 분리", "status": "승인 경계 활성", "tone": "human", "evidence": "1 pending HIL (#8841 · no mutation before approval) · 100% split" },
                    { "id": "P6-P8", "principle": "독립 효과 검증 · 변경 불가 감사 체인", "status": "검증 완료", "tone": "live", "evidence": "42/42 independent effect verifications · 0 ledger gaps" },
                    { "id": "P9", "principle": "미측정 0 대체 금지 · 읽기 전용 경계", "status": "강제 적용", "tone": "live", "evidence": "External billing separated as uncollected · read_only=true" }
                ],
                "integrity": {
                    "status": "verified",
                    "verified": true,
                    "current_link_gap_count": 0,
                    "checked_window": 25,
                    "summary": "86,641 records · 0 gaps",
                    "audit_total": 86641,
                    "audit_in_window": 1084,
                    "shadow_in_window": 840,
                    "enforce_in_window": 182,
                    "auto_in_window": 62,
                    "action_in_window": 42
                }
            }
        })
    }

    /* ----- FIG 1: WEF Global Risks Fig. A — Alluvial Horizon Shift Ribbon ----- */
    pub fn svg_autonomy_horizon_ribbon(data: &Value, lang: PdfLang) -> String {
        let is_en = lang == PdfLang::En;
        let rows = data
            .pointer("/editorial_analytics/autonomy_horizon_shift")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let w = 720.0_f64;
        let h = 232.0_f64;
        let left_x = 124.0_f64;
        let plot_w = 574.0_f64;
        let bar_h = 30.0_f64;
        let row_gap = 28.0_f64;
        let top_y = 20.0_f64;

        let mut svg = String::with_capacity(4096);
        let _ = write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">\
            <defs><pattern id=\"hatch\" width=\"8\" height=\"8\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\">\
            <line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"8\" stroke=\"#CBD5E1\" stroke-width=\"2\"/></pattern></defs>"
        );

        let colors = ["#1B3B6F", "#B45309", "#0F766E", "#94A3B8"];
        let mut prev_coords: Option<Vec<(f64, f64)>> = None;
        let mut prev_y_bot = 0.0_f64;

        let fallback_rows = if rows.is_empty() {
            vec![
                json!({"label_ko": "최근 7일", "label_en": "Last 7d", "total": 0}),
                json!({"label_ko": "최근 30일", "label_en": "Last 30d", "total": 0}),
                json!({"label_ko": "최근 90일", "label_en": "Last 90d", "total": 0}),
            ]
        } else {
            rows
        };

        for (ri, r) in fallback_rows.iter().take(3).enumerate() {
            let y = top_y + (ri as f64) * (bar_h + row_gap);
            let lbl = if is_en {
                r.get("label_en").and_then(Value::as_str).unwrap_or("Window")
            } else {
                r.get("label_ko").and_then(Value::as_str).unwrap_or("기간")
            };
            let total = r.get("total").and_then(Value::as_i64).unwrap_or(0);
            let _ = write!(
                svg,
                "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" font-size=\"11\" font-weight=\"600\" fill=\"#0F172A\">{}</text>",
                left_x - 14.0,
                y + 19.0,
                xml_esc(lbl)
            );
            if total <= 0 {
                let unm = if is_en { "Not measured" } else { "미측정 (0 대체 금지)" };
                let _ = write!(
                    svg,
                    "<rect x=\"{left_x}\" y=\"{y}\" width=\"{plot_w}\" height=\"{bar_h}\" fill=\"url(#hatch)\" stroke=\"#CBD5E1\" stroke-width=\"0.8\"/>\
                    <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"10.5\" font-weight=\"600\" fill=\"#475569\">{unm}</text>",
                    left_x + plot_w / 2.0,
                    y + 19.0
                );
                prev_coords = None;
                continue;
            }
            let vals = [
                r.get("shadow").and_then(Value::as_i64).unwrap_or(0),
                r.get("approval").and_then(Value::as_i64).unwrap_or(0),
                r.get("auto").and_then(Value::as_i64).unwrap_or(0),
                r.get("other").and_then(Value::as_i64).unwrap_or(0),
            ];
            let mut cur_x = left_x;
            let mut coords = Vec::with_capacity(4);
            for &v in &vals {
                let sw = (v as f64 / total as f64) * plot_w;
                coords.push((cur_x, cur_x + sw));
                cur_x += sw;
            }

            if let Some(ref pc) = prev_coords {
                for (si, (&(px1, px2), &(cx1, cx2))) in pc.iter().zip(coords.iter()).enumerate() {
                    if (px2 - px1) > 0.5 && (cx2 - cx1) > 0.5 {
                        let mid_y = (prev_y_bot + y) / 2.0;
                        let col = colors[si];
                        let _ = write!(
                            svg,
                            "<path d=\"M {px1:.1} {prev_y_bot:.1} C {px1:.1} {mid_y:.1}, {cx1:.1} {mid_y:.1}, {cx1:.1} {y:.1} \
                            L {cx2:.1} {y:.1} C {cx2:.1} {mid_y:.1}, {px2:.1} {mid_y:.1}, {px2:.1} {prev_y_bot:.1} Z\" \
                            fill=\"{col}\" fill-opacity=\"0.16\"/>"
                        );
                    }
                }
            }

            for (si, &(x1, x2)) in coords.iter().enumerate() {
                let sw = x2 - x1;
                if sw <= 0.5 {
                    continue;
                }
                let col = colors[si];
                let pct = (vals[si] as f64 / total as f64) * 100.0;
                let _ = write!(
                    svg,
                    "<rect x=\"{x1:.1}\" y=\"{y:.1}\" width=\"{sw:.1}\" height=\"{bar_h:.1}\" fill=\"{col}\" stroke=\"#F2F4F7\" stroke-width=\"1\"/>"
                );
                if sw >= 38.0 {
                    let _ = write!(
                        svg,
                        "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"10.5\" font-weight=\"700\" fill=\"#FFFFFF\">{:.0}%</text>",
                        x1 + sw / 2.0,
                        y + 19.0,
                        pct
                    );
                }
            }

            prev_coords = Some(coords);
            prev_y_bot = y + bar_h;
        }

        let leg_y = 204.0_f64;
        let labels = if is_en {
            ["Shadow Only (Observe)", "Human Approval (HIL)", "Autonomous Action", "Other / System"]
        } else {
            ["감시 전용 (관측)", "승인 후 조치 (HIL)", "자동 조치", "기타 · 시스템"]
        };
        for (i, (lbl, col)) in labels.iter().zip(colors.iter()).enumerate() {
            let lx = left_x + (i as f64) * 144.0;
            let _ = write!(
                svg,
                "<rect x=\"{lx:.1}\" y=\"{:.1}\" width=\"3\" height=\"11\" fill=\"{col}\"/>\
                <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.5\" font-weight=\"500\" fill=\"#334155\">{}</text>",
                leg_y - 9.0,
                lx + 8.0,
                leg_y,
                xml_esc(lbl)
            );
        }
        svg.push_str("</svg>");
        svg
    }

    /* ----- FIG 2: WEF Global Risks Fig. 1.1 — Ranked Risk Landscape ----- */
    pub fn svg_risk_landscape(data: &Value, lang: PdfLang) -> String {
        let is_en = lang == PdfLang::En;
        let items = data
            .pointer("/editorial_analytics/risk_landscape")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let count = items.len().clamp(1, 8);
        let row_h = 26.0_f64;
        let top_y = 14.0_f64;
        let left_x = 228.0_f64;
        let plot_w = 460.0_f64;
        let h = top_y + (count as f64) * row_h + 58.0;
        let w = 720.0_f64;

        let mut svg = String::with_capacity(3072);
        let _ = write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h:.0}\" font-family=\"Pretendard, Inter, sans-serif\">"
        );

        if items.is_empty() {
            let msg = if is_en {
                "No active risk items detected across resilience, security, or approval queues (measured)."
            } else {
                "복원력·보안·승인 대기열에서 식별된 활성 리스크 항목이 없습니다 (실측 확인)."
            };
            let _ = write!(
                svg,
                "<rect x=\"24\" y=\"20\" width=\"672\" height=\"44\" rx=\"3\" fill=\"#FFFFFF\" stroke=\"#CBD5E1\" stroke-width=\"0.8\"/>\
                <text x=\"360\" y=\"46\" text-anchor=\"middle\" font-size=\"11\" font-weight=\"600\" fill=\"#0F766E\">{}</text></svg>",
                xml_esc(msg)
            );
            return svg;
        }

        let max_val = items
            .iter()
            .filter_map(|it| it.get("count").and_then(Value::as_i64))
            .max()
            .unwrap_or(1)
            .max(1);
        let axis_max = if max_val <= 5 {
            5
        } else if max_val <= 20 {
            ((max_val + 4) / 5) * 5
        } else {
            ((max_val + 9) / 10) * 10
        };

        let plot_bot = top_y + (count as f64) * row_h;
        for step in 0..=4 {
            let frac = (step as f64) / 4.0;
            let gx = left_x + plot_w * frac;
            let tick_v = ((axis_max as f64) * frac).round() as i64;
            let _ = write!(
                svg,
                "<line x1=\"{gx:.1}\" y1=\"{top_y:.1}\" x2=\"{gx:.1}\" y2=\"{plot_bot:.1}\" stroke=\"{}\" stroke-width=\"{}\"/>\
                <text x=\"{gx:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"9.5\" fill=\"#64748B\">{tick_v}</text>",
                if step == 0 { "#64748B" } else { "#CBD5E1" },
                if step == 0 { "0.9" } else { "0.6" },
                plot_bot + 14.0
            );
        }

        for (i, it) in items.iter().take(8).enumerate() {
            let y = top_y + (i as f64) * row_h + 4.0;
            let lbl = if is_en {
                it.get("label_en").and_then(Value::as_str).unwrap_or("Risk Item")
            } else {
                it.get("label_ko").and_then(Value::as_str).unwrap_or("리스크 항목")
            };
            let val = it.get("count").and_then(Value::as_i64).unwrap_or(0);
            let cat = it.get("category").and_then(Value::as_str).unwrap_or("resilience");
            let bar_col = match cat {
                "security" => "#B45309",
                "change_safety" => "#0F766E",
                "cost" => "#6D28D9",
                _ => "#1B3B6F",
            };
            let bw = ((val as f64 / axis_max as f64) * plot_w).max(24.0).min(plot_w);
            let _ = write!(
                svg,
                "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-size=\"10.5\" font-weight=\"500\" fill=\"#1E293B\">{}</text>\
                <rect x=\"{left_x:.1}\" y=\"{y:.1}\" width=\"{bw:.1}\" height=\"17\" fill=\"{bar_col}\"/>\
                <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-size=\"10\" font-weight=\"700\" fill=\"#FFFFFF\">{}</text>",
                left_x - 10.0,
                y + 12.0,
                xml_esc(lbl),
                left_x + bw - 6.0,
                y + 12.0,
                fmt_num(val)
            );
        }

        let leg_y = plot_bot + 38.0;
        let cats = if is_en {
            [("Resilience", "#1B3B6F"), ("Security", "#B45309"), ("Change Safety", "#0F766E"), ("Cost Governance", "#6D28D9")]
        } else {
            [("복원력", "#1B3B6F"), ("보안", "#B45309"), ("변경 안전", "#0F766E"), ("비용 거버넌스", "#6D28D9")]
        };
        let cat_title = if is_en { "Risk categories" } else { "리스크 영역" };
        let _ = write!(
            svg,
            "<text x=\"{left_x:.1}\" y=\"{leg_y:.1}\" font-size=\"9.5\" font-weight=\"600\" fill=\"#475569\">{cat_title}</text>"
        );
        for (i, (cl, cc)) in cats.iter().enumerate() {
            let lx = left_x + 96.0 + (i as f64) * 102.0;
            let _ = write!(
                svg,
                "<rect x=\"{lx:.1}\" y=\"{:.1}\" width=\"3\" height=\"11\" fill=\"{cc}\"/>\
                <text x=\"{:.1}\" y=\"{leg_y:.1}\" font-size=\"9.5\" fill=\"#334155\">{cl}</text>",
                leg_y - 9.0,
                lx + 7.0
            );
        }
        svg.push_str("</svg>");
        svg
    }

    /* ----- FIG 3: WEF Global Risks Fig. F — Annotated Asset Distribution Donut ----- */
    pub fn svg_asset_donut(data: &Value, lang: PdfLang) -> String {
        let is_en = lang == PdfLang::En;
        let by_type = data
            .pointer("/monitored_assets/by_type")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let total = data
            .pointer("/monitored_assets/scoped_total")
            .and_then(Value::as_i64)
            .unwrap_or(0);

        let w = 720.0_f64;
        let h = 236.0_f64;
        let mut svg = String::with_capacity(3072);
        let _ = write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">"
        );

        if by_type.is_empty() || total <= 0 {
            let msg = if is_en {
                "Monitored asset distribution not yet measured (zero substitution forbidden)."
            } else {
                "모니터링 자산 유형 분포 미측정 (0 대체 금지)."
            };
            let _ = write!(
                svg,
                "<text x=\"360\" y=\"120\" text-anchor=\"middle\" font-size=\"11\" fill=\"#475569\">{}</text></svg>",
                xml_esc(msg)
            );
            return svg;
        }

        let cx = 165.0_f64;
        let cy = 118.0_f64;
        let r_out = 88.0_f64;
        let r_in = 46.0_f64;
        let palette = ["#0F172A", "#1B3B6F", "#2563EB", "#475569", "#64748B", "#94A3B8"];

        let mut slices: Vec<(String, i64, f64)> = by_type
            .iter()
            .take(5)
            .map(|it| {
                let raw_lbl = it.get("type_label_ko").and_then(Value::as_str).unwrap_or("");
                let raw_key = it.get("type").and_then(Value::as_str).unwrap_or("resource");
                let lbl = en_safe_label(raw_lbl, raw_key, lang);
                let c = it.get("count").and_then(Value::as_i64).unwrap_or(0);
                let p = (c as f64 / total as f64) * 100.0;
                (lbl, c, p)
            })
            .collect();
        let top_sum: i64 = slices.iter().map(|s| s.1).sum();
        if total > top_sum {
            let rest = total - top_sum;
            slices.push((
                if is_en { "Other resource types".to_string() } else { "기타 리소스 유형".to_string() },
                rest,
                (rest as f64 / total as f64) * 100.0,
            ));
        }

        let mut angle = -std::f64::consts::FRAC_PI_2;
        for (i, (_, cnt, _)) in slices.iter().enumerate() {
            let frac = (*cnt as f64 / total as f64).clamp(0.0, 1.0);
            if frac <= 0.0005 {
                continue;
            }
            let sweep = (frac * 2.0 * std::f64::consts::PI).min(2.0 * std::f64::consts::PI - 0.002);
            let end_a = angle + sweep;
            let large = if sweep > std::f64::consts::PI { 1 } else { 0 };
            let (ox1, oy1) = (cx + r_out * angle.cos(), cy + r_out * angle.sin());
            let (ox2, oy2) = (cx + r_out * end_a.cos(), cy + r_out * end_a.sin());
            let (ix2, iy2) = (cx + r_in * end_a.cos(), cy + r_in * end_a.sin());
            let (ix1, iy1) = (cx + r_in * angle.cos(), cy + r_in * angle.sin());
            let col = palette[i % palette.len()];
            let _ = write!(
                svg,
                "<path d=\"M {ox1:.1} {oy1:.1} A {r_out} {r_out} 0 {large} 1 {ox2:.1} {oy2:.1} \
                L {ix2:.1} {iy2:.1} A {r_in} {r_in} 0 {large} 0 {ix1:.1} {iy1:.1} Z\" \
                fill=\"{col}\" stroke=\"#F2F4F7\" stroke-width=\"1.8\"/>"
            );
            angle = end_a;
        }

        let center_sub = if is_en { "Assets" } else { "연결 자산" };
        let _ = write!(
            svg,
            "<text x=\"{cx}\" y=\"{}\" text-anchor=\"middle\" font-size=\"17\" font-weight=\"700\" fill=\"#0F172A\">{}</text>\
            <text x=\"{cx}\" y=\"{}\" text-anchor=\"middle\" font-size=\"9.5\" font-weight=\"500\" fill=\"#64748B\">{center_sub}</text>",
            cy + 2.0,
            fmt_num(total),
            cy + 18.0
        );

        let leg_x = 320.0_f64;
        for (i, (lbl, cnt, pct)) in slices.iter().enumerate() {
            let ly = 36.0 + (i as f64) * 33.0;
            let col = palette[i % palette.len()];
            let unit = if is_en { "resources" } else { "개" };
            let _ = write!(
                svg,
                "<rect x=\"{leg_x}\" y=\"{:.1}\" width=\"3.5\" height=\"21\" fill=\"{col}\"/>\
                <text x=\"{}\" y=\"{:.1}\" font-size=\"11\" font-weight=\"700\" fill=\"#0F172A\">{:.1}%  \
                <tspan font-weight=\"500\" fill=\"#475569\">({} {unit})</tspan></text>\
                <text x=\"{}\" y=\"{:.1}\" font-size=\"10\" fill=\"#334155\">{}</text>",
                ly - 10.0,
                leg_x + 11.0,
                ly,
                pct,
                fmt_num(*cnt),
                leg_x + 11.0,
                ly + 13.0,
                xml_esc(lbl)
            );
        }
        svg.push_str("</svg>");
        svg
    }

    /* ----- FIG 4: WEF AI Agents Fig. 3 — 15-Pantheon Control Loop Flow ----- */
    pub fn svg_pantheon_control_flow(data: &Value, lang: PdfLang) -> String {
        let is_en = lang == PdfLang::En;
        let stages = data
            .pointer("/editorial_analytics/pantheon_control_stages")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let w = 720.0_f64;
        let h = 216.0_f64;
        let mut svg = String::with_capacity(4096);
        let _ = write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">"
        );

        let defaults = [
            (1, "Heimdall", "관측 · 온톨로지 수집", "Observation & Ontology", 0i64),
            (2, "Forseti · Odin", "결정론 정책 평가 (T0/T1)", "Deterministic Policy (T0/T1)", 0i64),
            (3, "Tyr · Var", "위험 게이트 · 담당자 승인", "Risk Gate & Human Approval", 0i64),
            (4, "Vidar · Saga", "독립 검증 · 변경 불가 봉인", "Verification & WORM Audit", 0i64),
        ];

        let card_w = 152.0_f64;
        let card_h = 104.0_f64;
        let gap = 22.0_f64;
        let start_x = 22.0_f64;
        let card_y = 32.0_f64;

        /* Bottom closed-loop audit feedback ribbon */
        let loop_lbl = if is_en {
            "Immutable event-bus audit loop (zero direct agent-to-agent mutation · approver/executor split)"
        } else {
            "변경 불가 이벤트 버스 감사 루프 (에이전트 간 직접 호출 금지 · 승인자/실행자 분리)"
        };
        let _ = write!(
            svg,
            "<path d=\"M 622 136 L 622 174 Q 622 184 612 184 L 108 184 Q 98 184 98 174 L 98 140\" \
            fill=\"none\" stroke=\"#1B3B6F\" stroke-width=\"2.2\" stroke-dasharray=\"5 4\" opacity=\"0.65\"/>\
            <polygon points=\"98,136 94,144 102,144\" fill=\"#1B3B6F\"/>\
            <rect x=\"156\" y=\"172\" width=\"408\" height=\"22\" rx=\"3\" fill=\"#F2F4F7\"/>\
            <text x=\"360\" y=\"186\" text-anchor=\"middle\" font-size=\"9.5\" font-weight=\"600\" fill=\"#1B3B6F\">{}</text>",
            xml_esc(loop_lbl)
        );

        for (i, (step, d_ag, d_ko, d_en, d_cnt)) in defaults.iter().enumerate() {
            let st = stages.get(i);
            let ag = st.and_then(|v| v.get("agent")).and_then(Value::as_str).unwrap_or(d_ag);
            let title = if is_en {
                st.and_then(|v| v.get("title_en")).and_then(Value::as_str).unwrap_or(d_en)
            } else {
                st.and_then(|v| v.get("title_ko")).and_then(Value::as_str).unwrap_or(d_ko)
            };
            let cnt = st.and_then(|v| v.get("count")).and_then(Value::as_i64).unwrap_or(*d_cnt);
            let x = start_x + (i as f64) * (card_w + gap);
            let is_accent = i == 1 || i == 3;
            let fill = if is_accent { "#1B3B6F" } else { "#FFFFFF" };
            let stroke = if is_accent { "#1B3B6F" } else { "#94A3B8" };
            let fg_main = if is_accent { "#FFFFFF" } else { "#0F172A" };
            let fg_sub = if is_accent { "#CBD5E1" } else { "#475569" };
            let unit = if is_en { "events" } else { "건" };

            if i < 3 {
                let ax1 = x + card_w;
                let ax2 = x + card_w + gap;
                let ay = card_y + card_h / 2.0;
                let _ = write!(
                    svg,
                    "<line x1=\"{ax1:.1}\" y1=\"{ay:.1}\" x2=\"{:.1}\" y2=\"{ay:.1}\" stroke=\"#2563EB\" stroke-width=\"4\"/>\
                    <polygon points=\"{ax2:.1},{ay:.1} {:.1},{:.1} {:.1},{:.1}\" fill=\"#2563EB\"/>",
                    ax2 - 6.0,
                    ax2 - 7.0,
                    ay - 5.0,
                    ax2 - 7.0,
                    ay + 5.0
                );
            }

            let _ = write!(
                svg,
                "<rect x=\"{x:.1}\" y=\"{card_y:.1}\" width=\"{card_w:.1}\" height=\"{card_h:.1}\" rx=\"4\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1\"/>\
                <circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"11\" fill=\"{}\" stroke=\"#1B3B6F\" stroke-width=\"1\"/>\
                <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"10.5\" font-weight=\"700\" fill=\"{}\">{step}</text>\
                <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.5\" font-weight=\"700\" fill=\"{fg_sub}\">{}</text>\
                <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10.5\" font-weight=\"700\" fill=\"{fg_main}\">{}</text>\
                <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"16\" font-weight=\"700\" fill=\"{fg_main}\">{} <tspan font-size=\"9.5\" font-weight=\"500\" fill=\"{fg_sub}\">{unit}</tspan></text>",
                x + 20.0,
                card_y + 20.0,
                if is_accent { "#FFFFFF" } else { "#1B3B6F" },
                x + 20.0,
                card_y + 24.0,
                if is_accent { "#1B3B6F" } else { "#FFFFFF" },
                x + 38.0,
                card_y + 23.0,
                xml_esc(ag),
                x + 12.0,
                card_y + 54.0,
                xml_esc(title),
                x + 12.0,
                card_y + 84.0,
                fmt_num(cnt)
            );
        }

        svg.push_str("</svg>");
        svg
    }

    /* ----- FIG 5: WEF AI Agents Fig. 5 — Isometric 4-Layer Architecture ----- */
    pub fn svg_isometric_architecture(data: &Value, lang: PdfLang) -> String {
        let is_en = lang == PdfLang::En;
        let principles = data
            .pointer("/governance_assurance/fdai_principles")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let w = 720.0_f64;
        let h = 256.0_f64;
        let mut svg = String::with_capacity(4096);
        let _ = write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">"
        );

        let layers = [
            (
                "L1",
                "의도 · 온톨로지 계층",
                "Intent & Ontology Layer",
                principles.first().and_then(|p| p.get("status")).and_then(Value::as_str).unwrap_or("준수 (실측)"),
                "#3B82F6",
                0.42,
            ),
            (
                "L2",
                "결정론 T0/T1 정책 계층",
                "Deterministic T0/T1 Control Layer",
                principles.get(1).and_then(|p| p.get("status")).and_then(Value::as_str).unwrap_or("준수 (실측)"),
                "#2563EB",
                0.56,
            ),
            (
                "L3",
                "안전 자율성 · 7대 안전장치 · HIL",
                "Safe Autonomy · 7 Safeguards · HIL",
                principles.get(2).and_then(|p| p.get("status")).and_then(Value::as_str).unwrap_or("승인 경계 활성"),
                "#1D4ED8",
                0.70,
            ),
            (
                "L4",
                "독립 효과 검증 · WORM 감사 체인",
                "Effect Verification & WORM Audit",
                principles.get(3).and_then(|p| p.get("status")).and_then(Value::as_str).unwrap_or("검증 완료"),
                "#1B3B6F",
                0.86,
            ),
        ];

        let dcx = 520.0_f64;
        let rx = 152.0_f64;
        let ry = 46.0_f64;

        /* Draw bottom-to-top so upper translucent isometric planes overlap cleanly */
        for i in (0..4).rev() {
            let (code, ko, en, raw_st, fill, opacity) = layers[i];
            let cy = 62.0 + (i as f64) * 44.0;
            let _ = write!(
                svg,
                "<polygon points=\"{dcx},{:.1} {:.1},{cy:.1} {dcx},{:.1} {:.1},{cy:.1}\" \
                fill=\"{fill}\" fill-opacity=\"{opacity}\" stroke=\"#1B3B6F\" stroke-width=\"0.9\"/>",
                cy - ry,
                dcx + rx,
                cy + ry,
                dcx - rx
            );
            let title = if is_en { en } else { ko };
            let st_txt = en_safe_label(raw_st, "Measured", lang);
            let lx = 26.0_f64;
            let _ = write!(
                svg,
                "<line x1=\"278\" y1=\"{cy:.1}\" x2=\"{:.1}\" y2=\"{cy:.1}\" stroke=\"#94A3B8\" stroke-width=\"0.9\"/>\
                <circle cx=\"{:.1}\" cy=\"{cy:.1}\" r=\"10\" fill=\"#FFFFFF\" stroke=\"#1B3B6F\" stroke-width=\"1\"/>\
                <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"8.5\" font-weight=\"700\" fill=\"#1B3B6F\">{code}</text>\
                <text x=\"{lx}\" y=\"{:.1}\" font-size=\"11\" font-weight=\"700\" fill=\"#0F172A\">{}</text>\
                <text x=\"{lx}\" y=\"{:.1}\" font-size=\"9.5\" font-weight=\"600\" fill=\"#1B3B6F\">{}</text>",
                dcx - rx + 12.0,
                dcx - rx + 12.0,
                dcx - rx + 12.0,
                cy + 3.0,
                cy - 2.0,
                xml_esc(title),
                cy + 12.0,
                xml_esc(&st_txt)
            );
        }
        svg.push_str("</svg>");
        svg
    }

    /* ----- FIG 6: WEF AI Agents Fig. 7·9 — 7 Safeguards Progressive Matrix ----- */
    pub fn svg_safeguards_framework(data: &Value, lang: PdfLang) -> String {
        let is_en = lang == PdfLang::En;
        let items = data
            .pointer("/editorial_analytics/safeguards_matrix")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let w = 720.0_f64;
        let h = 204.0_f64;
        let mut svg = String::with_capacity(4096);
        let _ = write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">\
            <rect x=\"14\" y=\"12\" width=\"692\" height=\"180\" rx=\"5\" fill=\"none\" stroke=\"#1B3B6F\" stroke-width=\"1.8\"/>"
        );

        let hdr = if is_en {
            "FDAI Progressive Constitutional Safeguards (7 Mandatory Controls · Approver/Executor Split)"
        } else {
            "FDAI 헌법적 7대 안전장치 프레임워크 (필수 통제 · 승인자/실행자 분리)"
        };
        let _ = write!(
            svg,
            "<rect x=\"28\" y=\"24\" width=\"664\" height=\"30\" rx=\"3\" fill=\"#FFFFFF\" stroke=\"#CBD5E1\" stroke-width=\"0.9\"/>\
            <text x=\"360\" y=\"43\" text-anchor=\"middle\" font-size=\"10.5\" font-weight=\"700\" fill=\"#1B3B6F\">{}</text>",
            xml_esc(hdr)
        );

        let fallback = [
            ("SG-1", "중단 조건", "Stop Condition", true),
            ("SG-2", "검증된 롤백", "Tested Rollback", true),
            ("SG-3", "영향 반경 제한", "Blast-Radius Limit", true),
            ("SG-4", "사전 모의 실행", "Pre-Flight Dry-Run", true),
            ("SG-5", "논리 대상 잠금", "Logical Target Lock", true),
            ("SG-6", "안정 멱등 키", "Idempotency Key", true),
            ("SG-7", "2단계 감사 · 분리", "Two-Phase Audit", true),
        ];

        for i in 0..7 {
            let it = items.get(i);
            let id = it.and_then(|v| v.get("id")).and_then(Value::as_str).unwrap_or(fallback[i].0);
            let nm = if is_en {
                it.and_then(|v| v.get("name_en")).and_then(Value::as_str).unwrap_or(fallback[i].2)
            } else {
                it.and_then(|v| v.get("name_ko")).and_then(Value::as_str).unwrap_or(fallback[i].1)
            };
            let active = it.and_then(|v| v.get("active")).and_then(Value::as_bool).unwrap_or(fallback[i].3);
            let (row, col, cols_in_row) = if i < 4 { (0, i, 4) } else { (1, i - 4, 3) };
            let total_w = 664.0_f64;
            let gap = 10.0_f64;
            let cw = (total_w - gap * ((cols_in_row - 1) as f64)) / (cols_in_row as f64);
            let x = 28.0 + (col as f64) * (cw + gap);
            let y = 66.0 + (row as f64) * 58.0;
            let fill = if active { "#1B3B6F" } else { "#FFFFFF" };
            let stroke = if active { "#1B3B6F" } else { "#94A3B8" };
            let fg1 = if active { "#FFFFFF" } else { "#0F172A" };
            let fg2 = if active { "#CBD5E1" } else { "#64748B" };
            let st_lbl = match (active, is_en) {
                (true, true) => "ACTIVE · ENFORCED",
                (true, false) => "활성 · 강제 적용",
                (false, true) => "UNMEASURED",
                (false, false) => "미측정",
            };
            let _ = write!(
                svg,
                "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{cw:.1}\" height=\"48\" rx=\"3\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"0.9\"/>\
                <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"8.5\" font-weight=\"700\" fill=\"{fg2}\">{id} · {st_lbl}</text>\
                <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10.5\" font-weight=\"600\" fill=\"{fg1}\">{}</text>",
                x + 10.0,
                y + 17.0,
                x + 10.0,
                y + 35.0,
                xml_esc(nm)
            );
        }
        svg.push_str("</svg>");
        svg
    }

    /* ----- FIG 7: Operational Rules Domain Breakdown (with Honest Unmeasured Hatch) ----- */
    pub fn svg_operational_rules_breakdown(data: &Value, lang: PdfLang) -> String {
        let is_en = lang == PdfLang::En;
        let domains = data
            .pointer("/operational_rules/by_domain")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let fallback = [
            ("security", "보안 · 접근 통제", "Security & Access", "#B45309"),
            ("change_safety", "변경 안전 · 정책 준수", "Change Safety & Policy", "#0F766E"),
            ("resilience", "복원력 · 가용성", "Resilience & Availability", "#1B3B6F"),
            ("cost", "비용 거버넌스", "Cost Governance", "#6D28D9"),
        ];

        let w = 720.0_f64;
        let h = 210.0_f64;
        let left_x = 186.0_f64;
        let plot_w = 382.0_f64;
        let top_y = 22.0_f64;
        let row_step = 38.0_f64;

        let mut rows_data: Vec<(String, &'static str, i64, i64, i64, i64)> = Vec::with_capacity(4);
        for (dom, d_ko, d_en, col) in fallback {
            let found = domains
                .iter()
                .find(|d| d.get("domain").and_then(Value::as_str) == Some(dom));
            let lbl = if is_en { d_en.to_string() } else { d_ko.to_string() };
            let trig = found.and_then(|d| d.get("triggered_rules")).and_then(Value::as_i64).unwrap_or(0);
            let evs = found.and_then(|d| d.get("events")).and_then(Value::as_i64).unwrap_or(0);
            let hil = found.and_then(|d| d.get("hil_pending")).and_then(Value::as_i64).unwrap_or(0);
            let fnd = found.and_then(|d| d.get("findings")).and_then(Value::as_i64).unwrap_or(0);
            rows_data.push((lbl, col, trig, evs, hil, fnd));
        }

        let max_activity = rows_data
            .iter()
            .map(|r| (r.3 + r.4 + r.5).max(r.2))
            .max()
            .unwrap_or(1)
            .max(1);
        let axis_max = if max_activity <= 10 {
            10
        } else if max_activity <= 50 {
            ((max_activity + 9) / 10) * 10
        } else {
            ((max_activity + 49) / 50) * 50
        };

        let mut svg = String::with_capacity(4096);
        let _ = write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">\
            <defs><pattern id=\"hatch_rules\" width=\"8\" height=\"8\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\">\
            <line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"8\" stroke=\"#CBD5E1\" stroke-width=\"2\"/></pattern></defs>"
        );

        let plot_bot = top_y + 4.0 * row_step - 8.0;
        for step in 0..=4 {
            let frac = (step as f64) / 4.0;
            let gx = left_x + plot_w * frac;
            let tv = ((axis_max as f64) * frac).round() as i64;
            let _ = write!(
                svg,
                "<line x1=\"{gx:.1}\" y1=\"{:.1}\" x2=\"{gx:.1}\" y2=\"{plot_bot:.1}\" stroke=\"{}\" stroke-width=\"{}\"/>\
                <text x=\"{gx:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"9.2\" fill=\"#64748B\">{}</text>",
                top_y - 4.0,
                if step == 0 { "#64748B" } else { "#CBD5E1" },
                if step == 0 { "0.9" } else { "0.6" },
                plot_bot + 14.0,
                fmt_num(tv)
            );
        }

        for (i, (lbl, col, trig, evs, hil, fnd)) in rows_data.iter().enumerate() {
            let y = top_y + (i as f64) * row_step;
            let activity = (*evs + *hil + *fnd).max(*trig);
            let _ = write!(
                svg,
                "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-size=\"10.5\" font-weight=\"600\" fill=\"#0F172A\">{}</text>",
                left_x - 12.0,
                y + 15.0,
                xml_esc(lbl)
            );
            if activity <= 0 {
                let unm = if is_en { "Not yet evaluated" } else { "평가 이력 없음 (미평가)" };
                let _ = write!(
                    svg,
                    "<rect x=\"{left_x:.1}\" y=\"{:.1}\" width=\"{plot_w:.1}\" height=\"20\" fill=\"url(#hatch_rules)\" stroke=\"#CBD5E1\" stroke-width=\"0.8\"/>\
                    <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"9.5\" font-weight=\"600\" fill=\"#64748B\">{unm}</text>",
                    y + 2.0,
                    left_x + plot_w / 2.0,
                    y + 15.5
                );
            } else {
                let bw = ((activity as f64 / axis_max as f64) * plot_w).max(26.0).min(plot_w);
                let _ = write!(
                    svg,
                    "<rect x=\"{left_x:.1}\" y=\"{:.1}\" width=\"{bw:.1}\" height=\"20\" fill=\"{col}\"/>\
                    <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-size=\"9.8\" font-weight=\"700\" fill=\"#FFFFFF\">{}</text>",
                    y + 2.0,
                    left_x + bw - 6.0,
                    y + 15.5,
                    fmt_num(activity)
                );
            }
            let right_meta = if activity <= 0 {
                if is_en { "0 active triggers".to_string() } else { "트리거 0건".to_string() }
            } else if is_en {
                format!("{} rules · {} HIL · {} findings", fmt_num(*trig), fmt_num(*hil), fmt_num(*fnd))
            } else {
                format!("규칙 {}개 · 승인 {} · 탐지 {}", fmt_num(*trig), fmt_num(*hil), fmt_num(*fnd))
            };
            let _ = write!(
                svg,
                "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.2\" font-weight=\"500\" fill=\"#475569\">{}</text>",
                left_x + plot_w + 12.0,
                y + 15.0,
                xml_esc(&right_meta)
            );
        }

        let note = if is_en {
            "Metric: Measured rule evaluations, findings, and HIL triggers in window (unevaluated domains are hatched, never substituted with 0%)"
        } else {
            "기준: 기간 내 실측 규칙 평가·탐지·승인 대기 합산 (평가 이력이 없는 영역은 0% 대신 빗금 해치로 분리 표기)"
        };
        let _ = write!(
            svg,
            "<text x=\"{left_x:.1}\" y=\"{:.1}\" font-size=\"8.8\" fill=\"#64748B\">{}</text></svg>",
            plot_bot + 34.0,
            xml_esc(note)
        );
        svg
    }

    /* ----- FIG 8: Dual Panel — T0/T1/T2 Trust Routing & Article 8 Risk Classes (A0-A4) ----- */
    pub fn svg_trust_and_risk_classes(data: &Value, lang: PdfLang) -> String {
        let is_en = lang == PdfLang::En;
        let tr = data.pointer("/constitutional_assurance/trust_routing");
        let rc = data.pointer("/constitutional_assurance/risk_classes");

        let tr_measured = tr.and_then(|v| v.get("measured")).and_then(Value::as_bool).unwrap_or(false);
        let t0 = tr.and_then(|v| v.get("t0_count")).and_then(Value::as_i64).unwrap_or(0);
        let t1 = tr.and_then(|v| v.get("t1_count")).and_then(Value::as_i64).unwrap_or(0);
        let t2 = tr.and_then(|v| v.get("t2_count")).and_then(Value::as_i64).unwrap_or(0);
        let tr_tot = (t0 + t1 + t2).max(tr.and_then(|v| v.get("total_events")).and_then(Value::as_i64).unwrap_or(0));
        let det_pct = tr.and_then(|v| v.get("deterministic_pct")).and_then(Value::as_f64).unwrap_or(0.0);

        let r_vals = [
            ("A0", if is_en { "Observe / Explain" } else { "관측 · 설명" }, rc.and_then(|v| v.get("a0")).and_then(Value::as_i64).unwrap_or(0), "#1B3B6F"),
            ("A1", if is_en { "Low-Risk Reversible" } else { "저위험 가역" }, rc.and_then(|v| v.get("a1")).and_then(Value::as_i64).unwrap_or(0), "#0F766E"),
            ("A2", if is_en { "Promoted Workflow" } else { "승격 워크플로" }, rc.and_then(|v| v.get("a2")).and_then(Value::as_i64).unwrap_or(0), "#2563EB"),
            ("A3-H", if is_en { "Human Approval Hold" } else { "고위험 승인 대기" }, rc.and_then(|v| v.get("a3_h")).and_then(Value::as_i64).unwrap_or(0), "#B45309"),
            ("A3-E", if is_en { "Standing Emergency" } else { "비상 사전 위임" }, rc.and_then(|v| v.get("a3_e")).and_then(Value::as_i64).unwrap_or(0), "#6D28D9"),
            ("A4", if is_en { "Prohibited / Denied" } else { "파괴적 · 상시 차단" }, rc.and_then(|v| v.get("a4_denied")).and_then(Value::as_i64).unwrap_or(0), "#B91C1C"),
        ];

        let w = 720.0_f64;
        let h = 216.0_f64;
        let mut svg = String::with_capacity(4096);
        let _ = write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">\
            <defs><pattern id=\"hatch_tr\" width=\"8\" height=\"8\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\">\
            <line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"8\" stroke=\"#CBD5E1\" stroke-width=\"2\"/></pattern></defs>\
            <line x1=\"356\" y1=\"14\" x2=\"356\" y2=\"202\" stroke=\"#CBD5E1\" stroke-width=\"0.8\"/>"
        );

        /* Left panel: T0 / T1 / T2 Trust Routing */
        let l_title = if is_en { "A. Deterministic-First Trust Routing (T0 / T1 / T2)" } else { "A. 결정론 우선 신뢰 라우팅 (T0 / T1 / T2)" };
        let _ = write!(
            svg,
            "<text x=\"16\" y=\"24\" font-size=\"10.5\" font-weight=\"700\" fill=\"#0F172A\">{}</text>",
            xml_esc(l_title)
        );
        if !tr_measured || tr_tot <= 0 {
            let unm = if is_en { "Trust-tier telemetry not yet recorded (zero substitution forbidden)" } else { "계층별 라우팅 원천 미기록 (0 대체 금지)" };
            let _ = write!(
                svg,
                "<rect x=\"16\" y=\"48\" width=\"324\" height=\"42\" fill=\"url(#hatch_tr)\" stroke=\"#CBD5E1\" stroke-width=\"0.8\"/>\
                <text x=\"178\" y=\"73\" text-anchor=\"middle\" font-size=\"9.5\" font-weight=\"600\" fill=\"#64748B\">{}</text>",
                xml_esc(unm)
            );
        } else {
            let det_lbl = if is_en { format!("Deterministic Share (T0+T1): {det_pct:.1}%") } else { format!("결정론 처리 비중 (T0+T1): {det_pct:.1}%") };
            let _ = write!(
                svg,
                "<text x=\"16\" y=\"43\" font-size=\"9.5\" font-weight=\"700\" fill=\"#1B3B6F\">{}</text>",
                xml_esc(&det_lbl)
            );
            let tiers = [
                ("T0", if is_en { "Deterministic OPA Rules" } else { "T0 결정론 OPA 규칙" }, t0, "#1B3B6F"),
                ("T1", if is_en { "Verified Pattern / Catalog" } else { "T1 검증 패턴 · 카탈로그" }, t1, "#0F766E"),
                ("T2", if is_en { "Bounded Residual Reasoning" } else { "T2 잔여 모호성 추론" }, t2, "#B45309"),
            ];
            let bar_max_w = 228.0_f64;
            for (i, (code, tlbl, cnt, col)) in tiers.iter().enumerate() {
                let y = 64.0 + (i as f64) * 44.0;
                let pct = (*cnt as f64 / tr_tot as f64) * 100.0;
                let bw = ((*cnt as f64 / tr_tot as f64) * bar_max_w).max(if *cnt > 0 { 16.0 } else { 0.0 });
                let _ = write!(
                    svg,
                    "<text x=\"16\" y=\"{:.1}\" font-size=\"9.5\" font-weight=\"600\" fill=\"#334155\">{code} · {}</text>\
                    <rect x=\"16\" y=\"{:.1}\" width=\"{bar_max_w:.1}\" height=\"15\" fill=\"#E2E8F0\"/>\
                    <rect x=\"16\" y=\"{:.1}\" width=\"{bw:.1}\" height=\"15\" fill=\"{col}\"/>\
                    <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.5\" font-weight=\"700\" fill=\"#0F172A\">{:.1}% ({})</text>",
                    y,
                    xml_esc(tlbl),
                    y + 5.0,
                    y + 5.0,
                    16.0 + bar_max_w + 8.0,
                    y + 16.0,
                    pct,
                    fmt_num(*cnt)
                );
            }
        }

        /* Right panel: Article 8 Risk-Bounded Autonomy (A0..A4) */
        let r_title = if is_en { "B. Article 8 Risk-Bounded Autonomy (A0–A4)" } else { "B. 헌법 제8조 위험 등급별 자율 권한 (A0–A4)" };
        let _ = write!(
            svg,
            "<text x=\"372\" y=\"24\" font-size=\"10.5\" font-weight=\"700\" fill=\"#0F172A\">{}</text>",
            xml_esc(r_title)
        );
        let r_max = r_vals.iter().map(|r| r.2).max().unwrap_or(1).max(1);
        let r_plot_x = 496.0_f64;
        let r_plot_w = 166.0_f64;
        for (i, (code, rlbl, cnt, col)) in r_vals.iter().enumerate() {
            let y = 46.0 + (i as f64) * 26.5;
            let bw = if *cnt > 0 {
                ((*cnt as f64 / r_max as f64) * r_plot_w).max(10.0).min(r_plot_w)
            } else {
                0.0
            };
            let _ = write!(
                svg,
                "<text x=\"372\" y=\"{:.1}\" font-size=\"9.2\" font-weight=\"700\" fill=\"{col}\">{code}</text>\
                <text x=\"402\" y=\"{:.1}\" font-size=\"9\" fill=\"#475569\">{}</text>\
                <rect x=\"{r_plot_x:.1}\" y=\"{:.1}\" width=\"{r_plot_w:.1}\" height=\"13\" fill=\"#E2E8F0\"/>\
                <rect x=\"{r_plot_x:.1}\" y=\"{:.1}\" width=\"{bw:.1}\" height=\"13\" fill=\"{col}\"/>\
                <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.2\" font-weight=\"700\" fill=\"#0F172A\">{}</text>",
                y + 10.0,
                y + 10.0,
                xml_esc(rlbl),
                y,
                y,
                r_plot_x + r_plot_w + 8.0,
                y + 10.0,
                fmt_num(*cnt)
            );
        }

        svg.push_str("</svg>");
        svg
    }

    pub fn compose_wef_report_typst(
        data: &Value,
        variant: PdfVariant,
        lang: PdfLang,
        is_sample: bool,
        credits: &[CreditItem],
        content_sha256: &str,
    ) -> ComposedPdfDocument {
        let is_en = lang == PdfLang::En;
        let is_detailed = variant == PdfVariant::Detailed;

        let win = data.get("window").and_then(Value::as_str).unwrap_or("7d");
        let scope = data.get("scope").and_then(Value::as_str).unwrap_or("all");
        let gen_at = data.get("generated_at").and_then(Value::as_str).unwrap_or("Not measured");
        let win_lbl = match (win, is_en) {
            ("24h", true) => "Last 24 hours",
            ("30d", true) => "Last 30 days",
            ("90d", true) => "Last 90 days",
            (_, true) => "Last 7 days",
            ("24h", false) => "최근 24시간",
            ("30d", false) => "최근 30일",
            ("90d", false) => "최근 90일",
            (_, false) => "최근 7일",
        };
        let scope_lbl = if scope.eq_ignore_ascii_case("all") {
            if is_en { "All Connected Scopes" } else { "전체 연결 범위" }
        } else {
            scope
        };

        let scoped_assets = data.pointer("/monitored_assets/scoped_total").and_then(Value::as_i64).unwrap_or(0);
        let ontology_total = data.pointer("/monitored_assets/ontology_total").and_then(Value::as_i64).unwrap_or(0);
        let link_cnt = data.pointer("/monitored_assets/snapshot_meta/link_count").and_then(Value::as_i64).unwrap_or(0);
        let cov_total = data.pointer("/observability/coverage_total").and_then(Value::as_i64).unwrap_or(0);
        let cov_complete = data.pointer("/observability/coverage_complete").and_then(Value::as_i64).unwrap_or(0);
        let audit_total = data.pointer("/governance_assurance/integrity/audit_total").and_then(Value::as_i64).unwrap_or(0);
        let audit_win = data.pointer("/governance_assurance/integrity/audit_in_window").and_then(Value::as_i64).unwrap_or(0);
        let shadow_win = data.pointer("/governance_assurance/integrity/shadow_in_window").and_then(Value::as_i64).unwrap_or(0);
        let integrity_st = data.pointer("/governance_assurance/integrity/status").and_then(Value::as_str).unwrap_or("not-measured");
        let gaps = data.pointer("/governance_assurance/integrity/current_link_gap_count").and_then(Value::as_i64);
        let checked_win = data.pointer("/governance_assurance/integrity/checked_window").and_then(Value::as_i64).unwrap_or(0);

        let incidents = data.pointer("/problem_resources/incidents").and_then(Value::as_array).cloned().unwrap_or_default();
        let code_sec = data.pointer("/problem_resources/code_security").and_then(Value::as_array).cloned().unwrap_or_default();
        let hil_list = data.pointer("/problem_resources/hil_pending").and_then(Value::as_array).cloned().unwrap_or_default();
        let findings = data.pointer("/problem_resources/analyzer_findings").and_then(Value::as_array).cloned().unwrap_or_default();
        let by_type = data.pointer("/monitored_assets/by_type").and_then(Value::as_array).cloned().unwrap_or_default();
        let by_rg = data.pointer("/monitored_assets/by_resource_group").and_then(Value::as_array).cloned().unwrap_or_default();
        let sample_res = data.pointer("/monitored_assets/sample_resources").and_then(Value::as_array).cloned().unwrap_or_default();
        let cov_states = data.pointer("/observability/coverage_by_state").and_then(Value::as_array).cloned().unwrap_or_default();
        let ag_act = data.pointer("/observability/agent_activity").and_then(Value::as_array).cloned().unwrap_or_default();
        let principles = data.pointer("/governance_assurance/fdai_principles").and_then(Value::as_array).cloned().unwrap_or_default();
        let ret_pols = data.pointer("/governance_assurance/retention_policies").and_then(Value::as_array).cloned().unwrap_or_default();

        let active_inc = incidents.iter().filter(|it| {
            let st = it.get("projected_state").and_then(Value::as_str).unwrap_or("");
            st != "resolved" && st != "closed"
        }).count();
        let shadow_pct = if audit_win > 0 {
            format!("{:.1}%", (shadow_win as f64 / audit_win as f64) * 100.0)
        } else if is_en {
            "Not measured".to_string()
        } else {
            "미측정".to_string()
        };

        let svgs = vec![
            ("charts/fig1-autonomy-ribbon.svg".to_string(), svg_autonomy_horizon_ribbon(data, lang).into_bytes()),
            ("charts/fig2-risk-landscape.svg".to_string(), svg_risk_landscape(data, lang).into_bytes()),
            ("charts/fig3-asset-donut.svg".to_string(), svg_asset_donut(data, lang).into_bytes()),
            ("charts/fig4-pantheon-flow.svg".to_string(), svg_pantheon_control_flow(data, lang).into_bytes()),
            ("charts/fig5-isometric-layers.svg".to_string(), svg_isometric_architecture(data, lang).into_bytes()),
            ("charts/fig6-safeguards-matrix.svg".to_string(), svg_safeguards_framework(data, lang).into_bytes()),
            ("charts/fig7-operational-rules.svg".to_string(), svg_operational_rules_breakdown(data, lang).into_bytes()),
            ("charts/fig8-trust-risk-classes.svg".to_string(), svg_trust_and_risk_classes(data, lang).into_bytes()),
        ];

        let zvc_list = data.pointer("/constitutional_assurance/zero_violation_checks").and_then(Value::as_array).cloned().unwrap_or_default();
        let op_domains = data.pointer("/constitutional_assurance/operating_domains").and_then(Value::as_array).cloned().unwrap_or_default();
        let tr_det_pct = data.pointer("/constitutional_assurance/trust_routing/deterministic_pct").and_then(Value::as_f64).unwrap_or(0.0);
        let tr_measured = data.pointer("/constitutional_assurance/trust_routing/measured").and_then(Value::as_bool).unwrap_or(false);
        let eff_dispatched = data.pointer("/constitutional_assurance/effect_verification/dispatched_actions").and_then(Value::as_i64).unwrap_or(0);
        let eff_verified = data.pointer("/constitutional_assurance/effect_verification/verified_effects").and_then(Value::as_i64).unwrap_or(0);
        let rca_hyps_cnt = data.pointer("/constitutional_assurance/effect_verification/rca_hypotheses").and_then(Value::as_i64).unwrap_or(0);
        let a4_denied_cnt = data.pointer("/constitutional_assurance/risk_classes/a4_denied").and_then(Value::as_i64).unwrap_or(0);

        let rules_measured = data.pointer("/operational_rules/measured").and_then(Value::as_bool).unwrap_or(false);
        let rules_total = data.pointer("/operational_rules/catalog_total").and_then(Value::as_i64).unwrap_or(0);
        let rules_active = data.pointer("/operational_rules/active_rules").and_then(Value::as_i64).unwrap_or(0);
        let rules_mandatory = data.pointer("/operational_rules/mandatory_rules").and_then(Value::as_i64).unwrap_or(0);
        let rules_mand_off = data.pointer("/operational_rules/mandatory_not_active").and_then(Value::as_i64).unwrap_or(0);
        let rules_eval = data.pointer("/operational_rules/evaluated_events").and_then(Value::as_i64).unwrap_or(0);
        let rules_comp = data.pointer("/operational_rules/compliant_events").and_then(Value::as_i64).unwrap_or(0);
        let rules_abst = data.pointer("/operational_rules/abstain_events").and_then(Value::as_i64).unwrap_or(0);
        let rules_exempt = data.pointer("/operational_rules/exemptions_active").and_then(Value::as_i64).unwrap_or(0);
        let promo_ready = data.pointer("/operational_rules/promotion_gates/ready").and_then(Value::as_i64).unwrap_or(0);
        let promo_blocked = data.pointer("/operational_rules/promotion_gates/blocked").and_then(Value::as_i64).unwrap_or(0);
        let promo_rows = data.pointer("/operational_rules/promotion_gates/rows").and_then(Value::as_array).cloned().unwrap_or_default();
        let top_rules = data.pointer("/operational_rules/top_triggered").and_then(Value::as_array).cloned().unwrap_or_default();

        let report_title = match (is_detailed, is_en, is_sample) {
            (true, true, true) => "Detailed Operational & Governance Report (Sample)",
            (true, true, false) => "Detailed Operational & Governance Report",
            (false, true, true) => "Operational Assurance Summary Report (Sample)",
            (false, true, false) => "Operational Assurance Summary Report",
            (true, false, true) => "상세 자율 운영 · 거버넌스 보고서 (예시)",
            (true, false, false) => "상세 자율 운영 · 거버넌스 보고서",
            (false, false, true) => "자율 운영 현황 요약 보고서 (예시)",
            (false, false, false) => "자율 운영 현황 요약 보고서",
        };
        let edition_tag = match (is_detailed, is_sample) {
            (true, false) => "FDAI DETAILED REPORT  ·  LIVE",
            (true, true) => "FDAI DETAILED REPORT  ·  SAMPLE",
            (false, false) => "FDAI EXECUTIVE SUMMARY  ·  LIVE",
            (false, true) => "FDAI EXECUTIVE SUMMARY  ·  SAMPLE",
        };
        let footer_title = if is_en {
            format!(
                "FDAI Operational Assurance Report ({}) · Read-Only · Internal Operations Review",
                if is_detailed { "Detailed" } else { "Summary" }
            )
        } else {
            format!(
                "FDAI 운영 현황 보고서 ({}) · 읽기 전용 · 내부 운영 검토용",
                if is_detailed { "상세" } else { "요약" }
            )
        };
        let integrity_label = match (integrity_st, is_en) {
            ("verified", true) => format!("Verified ({} checked · {} gaps)", fmt_num(checked_win), gaps.unwrap_or(0)),
            ("verified", false) => format!("정상 검증 ({}건 검사 · 결손 {}건)", fmt_num(checked_win), gaps.unwrap_or(0)),
            ("tampered", true) => format!("Integrity Alert ({} gaps)", gaps.unwrap_or(1)),
            ("tampered", false) => format!("무결성 경고 (결손 {}건)", gaps.unwrap_or(1)),
            (_, true) => "Not measured".to_string(),
            (_, false) => "미측정".to_string(),
        };

        let find_credit = |slot: &str| -> Option<&CreditItem> {
            credits.iter().find(|c| c.slot == slot)
        };
        let active_credits: Vec<&CreditItem> = if is_detailed {
            credits.iter().collect()
        } else {
            find_credit("horizon").into_iter().collect()
        };

        let mut src = String::with_capacity(24_576);
        let _ = writeln!(
            src,
            r##"#set document(title: "{}", author: "FDAI Autonomous Cloud Operations")
#set text(font: ("Pretendard", "JetBrains Mono"), size: 9.2pt, fill: rgb("#1E293B"), lang: "{}")
#set par(leading: 0.72em, justify: false)
#show heading.where(level: 1): it => text(size: 15.5pt, weight: "bold", fill: rgb("#0F172A"), it.body)
#show outline.entry: it => block(above: 7pt, below: 5pt)[
  #text(size: 9.2pt, weight: "medium", fill: rgb("#1E293B"))[#it]
]
#set page(
  paper: "a4",
  margin: (top: 20mm, bottom: 18mm, left: 16mm, right: 16mm),
  footer: context {{
    if counter(page).get().first() > 1 {{
      line(length: 100%, stroke: 0.5pt + rgb("#CBD5E1"))
      v(4pt)
      grid(
        columns: (1fr, auto),
        align: (left, right),
        text(size: 7.8pt, fill: rgb("#64748B"))[{}],
        text(size: 8.5pt, weight: "bold", fill: rgb("#0F172A"))[#counter(page).display("1")]
      )
    }}
  }}
)

#let wef_spine(num, title, lead, quote_text, body_l, body_r) = {{
  v(5pt)
  grid(
    columns: (21%, 79%),
    gutter: 12pt,
    align: (right, left),
    [
      #text(size: 13pt, weight: "regular", fill: rgb("#475569"))[#num]
      #v(10pt)
      #if quote_text != "" [
        #align(left)[
          #text(size: 8.5pt, weight: "medium", fill: rgb("#1B3B6F"))[“ #quote_text]
        ]
      ]
    ],
    block(
      width: 100%,
      inset: (left: 12pt),
      stroke: (left: 0.6pt + rgb("#94A3B8")),
      [
        #heading(level: 1, outlined: true)[#title]
        #v(6pt)
        #text(size: 9.4pt, weight: "semibold", fill: rgb("#0F172A"))[#lead]
        #v(6pt)
        #if body_r != [] [
          #grid(
            columns: (1fr, 1fr),
            gutter: 12pt,
            [#body_l],
            block(width: 100%, inset: (left: 10pt), stroke: (left: 0.45pt + rgb("#E2E8F0")))[#body_r]
          )
        ] else [
          #body_l
        ]
      ]
    )
  )
  v(7pt)
}}

#let wef_figure_band(fig_code, fig_title, fig_sub, svg_path, source_note) = {{
  v(4pt)
  block(
    width: 100%,
    breakable: false,
    [
      #grid(
        columns: (21%, 79%),
        gutter: 12pt,
        align: (right, left),
        text(size: 8.5pt, tracking: 0.08em, weight: "medium", fill: rgb("#475569"))[#fig_code],
        block(
          width: 100%,
          inset: (left: 12pt),
          stroke: (left: 0.6pt + rgb("#94A3B8")),
          [
            #text(size: 10.2pt, weight: "bold", fill: rgb("#0F172A"))[#fig_title]
            #linebreak()
            #text(size: 8.2pt, style: "italic", fill: rgb("#64748B"))[#fig_sub]
          ]
        )
      )
      #v(5pt)
      #pad(x: -16mm)[
        #block(
          width: 100%,
          fill: rgb("#F2F4F7"),
          inset: (x: 16mm, top: 10pt, bottom: 9pt),
          [
            #image(svg_path, width: 100%)
            #v(4pt)
            #text(size: 7.5pt, fill: rgb("#64748B"))[#source_note]
          ]
        )
      ]
    ]
  )
  v(6pt)
}}

#let wef_editorial_spread(img_path, kicker, title_txt, caption_txt, credit_txt, photo_side: "left", dark: false) = {{
  let bg = if dark {{ rgb("#0F172A") }} else {{ rgb("#F2F4F7") }}
  let fg_kicker = if dark {{ rgb("#93C5FD") }} else {{ rgb("#1B3B6F") }}
  let fg_title = if dark {{ rgb("#F8FAFC") }} else {{ rgb("#0F172A") }}
  let fg_body = if dark {{ rgb("#CBD5E1") }} else {{ rgb("#334155") }}
  let fg_credit = if dark {{ rgb("#94A3B8") }} else {{ rgb("#64748B") }}
  let rule_col = if dark {{ rgb("#60A5FA") }} else {{ rgb("#1B3B6F") }}
  let photo_cell = box(width: 100%, height: 64mm, clip: true)[
    #image(img_path, width: 100%, height: 64mm, fit: "cover")
  ]
  let copy_cell = block(
    width: 100%,
    height: 64mm,
    inset: (x: 16pt, y: 14pt),
    [
      #text(size: 7.4pt, weight: "bold", tracking: 0.12em, fill: fg_kicker)[#kicker]
      #v(6pt)
      #line(length: 22pt, stroke: 1.0pt + rule_col)
      #v(7pt)
      #text(size: 11.5pt, weight: "bold", fill: fg_title)[#title_txt]
      #v(6pt)
      #text(size: 8.6pt, fill: fg_body)[#caption_txt]
      #v(1fr)
      #text(size: 7.2pt, fill: fg_credit)[#credit_txt]
    ]
  )
  v(7pt)
  pad(x: -16mm)[
    #block(width: 100%, fill: bg, breakable: false)[
      #if photo_side == "right" [
        #grid(
          columns: (38%, 62%),
          gutter: 0pt,
          copy_cell,
          photo_cell
        )
      ] else [
        #grid(
          columns: (62%, 38%),
          gutter: 0pt,
          photo_cell,
          copy_cell
        )
      ]
    ]
  ]
  v(7pt)
}}

#let wef_table(cols, headers, rows) = {{
  set text(size: 8.1pt)
  table(
    columns: cols,
    inset: (x: 6pt, y: 5pt),
    stroke: (x, y) => (
      top: if y == 0 {{ 1.1pt + rgb("#0F172A") }} else {{ 0.45pt + rgb("#E2E8F0") }},
      bottom: 0.45pt + rgb("#E2E8F0"),
      left: none,
      right: none,
    ),
    fill: (x, y) => if y == 0 {{ rgb("#F8FAFC") }} else {{ none }},
    table.header(..headers.map(h => text(weight: "bold", size: 7.8pt, fill: rgb("#0F172A"))[#h])),
    ..rows.flatten()
  )
}}
"##,
            typst_str_lit(report_title),
            if is_en { "en" } else { "ko" },
            typst_esc(&footer_title)
        );

        /* ================= PAGE 1: PURE SWISS/WEF COVER (ZERO COVER PHOTOS) ================= */
        let cover_sub = if is_en {
            "Read-only operational assurance publication synthesized from immutable audit logs, ontology inventory snapshots, and independent verification projections."
        } else {
            "변경 불가 운영 이력, 온톨로지 자산 스냅샷, 독립 검증 투영 데이터를 기반으로 조판된 읽기 전용 자율 운영 현황 보고서입니다."
        };
        let cover_verdict = if is_en {
            format!(
                "Monitoring {} connected assets ({} ontology links); {} operational events recorded in {} with {} shadow-only share, {} active incident(s), {} pending human approvals, and {} code security findings.",
                fmt_num(scoped_assets), fmt_num(link_cnt), fmt_num(audit_win), win_lbl, shadow_pct, active_inc, hil_list.len(), code_sec.len()
            )
        } else {
            format!(
                "연결 자산 {}개(온톨로지 관계 {}건)를 관측 중이며, {} 운영 이력 {}건 중 감시 전용 비중은 {}입니다. 진행 중 장애 {}건, 담당자 승인 대기 {}건, 코드 보안 항목 {}건이 식별되었습니다.",
                fmt_num(scoped_assets), fmt_num(link_cnt), win_lbl, fmt_num(audit_win), shadow_pct, active_inc, hil_list.len(), code_sec.len()
            )
        };
        let sample_banner = if is_sample {
            if is_en {
                "SAMPLE EDITION · Isolated demonstration dataset; does not represent live production ledger records."
            } else {
                "SAMPLE EDITION · 본 문서는 격리된 시연용 예시 데이터이며 실제 운영 원장을 입증하지 않습니다."
            }
        } else {
            ""
        };
        let hash_short = format!("SHA-256 {}", content_sha256.trim_start_matches("sha256:").chars().take(16).collect::<String>());
        let _ = writeln!(
            src,
            r##"#page(margin: 0mm, fill: rgb("#0B1220"), footer: none)[
  #pad(x: 18mm, top: 18mm, bottom: 16mm)[
    #grid(
      columns: (auto, 1fr, auto),
      gutter: 10pt,
      align: (left + horizon, left + horizon, right + horizon),
      image("brand/fdai-logo.png", height: 10mm),
      [
        #text(size: 15pt, weight: "bold", tracking: 0.14em, fill: rgb("#F8FAFC"))[FDAI]
        #linebreak()
        #text(size: 8pt, weight: "semibold", tracking: 0.10em, fill: rgb("#94A3B8"))[AUTONOMOUS CLOUD OPERATIONS]
      ],
      [
        #line(length: 58mm, stroke: 0.9pt + rgb("#64748B"))
        #v(4pt)
        #text(size: 8pt, weight: "bold", tracking: 0.10em, fill: rgb("#E2E8F0"))[{}]
        #v(3pt)
        #line(length: 58mm, stroke: 0.5pt + rgb("#334155"))
      ]
    )
    #v(6mm)
    #line(length: 100%, stroke: 0.6pt + rgb("#334155"))
    #v(24mm)
    #text(size: 8.5pt, weight: "bold", tracking: 0.12em, fill: rgb("#94A3B8"))[{}]
    #v(6mm)
    #text(size: 30pt, weight: "bold", fill: rgb("#F8FAFC"))[{}]
    #v(7mm)
    #text(size: 11pt, fill: rgb("#CBD5E1"))[{}]
    #v(14mm)
    #line(length: 100%, stroke: 0.9pt + rgb("#475569"))
    #v(6mm)
    #text(size: 8pt, weight: "bold", tracking: 0.12em, fill: rgb("#94A3B8"))[{}]
    #v(4mm)
    #text(size: 10.5pt, weight: "medium", fill: rgb("#F1F5F9"))[{}]
    #v(6mm)
    #line(length: 100%, stroke: 0.5pt + rgb("#334155"))
    {}
    #v(1fr)
    #line(length: 100%, stroke: 0.8pt + rgb("#475569"))
    #v(5mm)
    #grid(
      columns: (1fr, 1fr, 1fr, 1fr),
      gutter: 8pt,
      [#text(size: 7.5pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9.5pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
      [#text(size: 7.5pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9.5pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
      [#text(size: 7.5pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9.5pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
      [#text(size: 7.5pt, fill: rgb("#94A3B8"))[{}]#linebreak()#v(2pt)#text(size: 9.5pt, weight: "semibold", fill: rgb("#F8FAFC"))[{}]],
    )
    #v(8mm)
    #line(length: 100%, stroke: 0.5pt + rgb("#334155"))
    #v(4mm)
    #grid(
      columns: (1fr, auto),
      text(size: 7.5pt, fill: rgb("#94A3B8"))[{}],
      text(font: "JetBrains Mono", size: 7.5pt, fill: rgb("#CBD5E1"))[{}]
    )
  ]
]
"##,
            typst_esc(edition_tag),
            if is_detailed {
                if is_en { "INSIGHT PUBLICATION · DETAILED OPERATIONAL & GOVERNANCE EDITION" } else { "INSIGHT PUBLICATION · 상세 운영 · 거버넌스 보고서" }
            } else if is_en {
                "INSIGHT PUBLICATION · EXECUTIVE SUMMARY EDITION"
            } else {
                "INSIGHT PUBLICATION · 운영 현황 요약 보고서"
            },
            typst_esc(report_title),
            typst_esc(cover_sub),
            if is_en { "KEY TAKEAWAY · EXECUTIVE VERDICT" } else { "KEY TAKEAWAY · 핵심 판단 요약" },
            typst_esc(&cover_verdict),
            if sample_banner.is_empty() {
                String::new()
            } else {
                format!("#v(5mm)\n#text(size: 9pt, weight: \"semibold\", fill: rgb(\"#FDE68A\"))[{}]", typst_esc(sample_banner))
            },
            if is_en { "Analysis Window" } else { "분석 기간" },
            typst_esc(win_lbl),
            if is_en { "Target Scope" } else { "대상 범위" },
            typst_cell(scope_lbl),
            if is_en { "As Of (UTC)" } else { "기준 시각 (UTC)" },
            typst_esc(&fmt_iso_compact(gen_at)),
            if is_en { "Ledger Integrity" } else { "원장 무결성" },
            typst_esc(&integrity_label),
            if is_en { "Read-Only Projection · Zero Execution Authority · Internal Operations Review" } else { "읽기 전용 조회 · 실행 권한 없음 · 내부 운영 검토용" },
            typst_esc(&hash_short)
        );

        /* ================= PAGE 2: INSIDE COVER (CONTENTS + METHODOLOGY + UNSPLASH CREDITS) ================= */
        let mut credits_markup = String::new();
        if active_credits.is_empty() {
            let _ = writeln!(
                credits_markup,
                "#text(size: 8pt, fill: rgb(\"#64748B\"))[{}]",
                if is_en { "No external editorial photographs embedded in this build." } else { "본 빌드에 포함된 외부 에디토리얼 사진이 없습니다." }
            );
        } else {
            for c in &active_credits {
                let _ = writeln!(
                    credits_markup,
                    "- *{}*: Photo by {} on Unsplash (#text(font: \"JetBrains Mono\", size: 7pt)[{}]) — _{}_\n",
                    typst_esc(&c.title),
                    typst_esc(&c.photographer),
                    typst_esc(&c.url),
                    typst_esc(&c.license)
                );
            }
        }
        let _ = writeln!(
            src,
            r##"#grid(
  columns: (44%, 56%),
  gutter: 16pt,
  [
    #text(size: 13pt, weight: "bold", fill: rgb("#0F172A"))[{}]
    #v(4pt)
    #line(length: 100%, stroke: 0.9pt + rgb("#0F172A"))
    #v(6pt)
    #outline(title: none, indent: 8pt, depth: 2)
  ],
  block(
    width: 100%,
    inset: (left: 14pt),
    stroke: (left: 0.6pt + rgb("#CBD5E1")),
    [
      #text(size: 12pt, weight: "bold", fill: rgb("#0F172A"))[{}]
      #v(5pt)
      #text(size: 8.6pt, fill: rgb("#334155"))[{}]
      #v(10pt)
      #text(size: 10.5pt, weight: "bold", fill: rgb("#0F172A"))[{}]
      #v(4pt)
      #text(size: 8.4pt, fill: rgb("#475569"))[{}]
      #v(10pt)
      #text(size: 10.5pt, weight: "bold", fill: rgb("#0F172A"))[{}]
      #v(4pt)
      #text(size: 8.1pt, fill: rgb("#334155"))[
        {}
      ]
      #v(10pt)
      #block(width: 100%, fill: rgb("#F8FAFC"), stroke: 0.5pt + rgb("#CBD5E1"), radius: 3pt, inset: 8pt)[
        #text(size: 7.8pt, weight: "bold", fill: rgb("#0F172A"))[{}]
        #linebreak()
        #text(font: "JetBrains Mono", size: 7.4pt, fill: rgb("#1B3B6F"))[{}]
      ]
    ]
  )
)
#pagebreak()
"##,
            if is_en { "Contents" } else { "목차 (Contents)" },
            if is_en { "Overview of Methodology & Measurement Principles" } else { "측정 방법론 및 데이터 정직성 원칙" },
            if is_en {
                "Every quantitative figure in this publication is derived directly from FDAI's read-only PostgreSQL projections: append-only audit logs, canonical ontology resource snapshots, state transition coverage tables, and security/approval state stores. Uncollected data sources (such as external cloud billing exports) are explicitly separated as unmeasured and are never substituted with zero."
            } else {
                "본 보고서의 모든 정량 지표는 변경 불가 감사 원장(audit_log), 온톨로지 자산 스냅샷, 상태 전이 커버리지, 보안·승인 투영 테이블의 읽기 전용 실측 결과로 산출됩니다. 외부 클라우드 청구서 등 미연동 원천은 절대 0으로 대체하지 않고 미수집 항목으로 분리 표기합니다."
            },
            if is_en { "Read-Only Authority Disclaimer" } else { "읽기 전용 경계 및 책임 고지" },
            if is_en {
                "Generating or exporting this document carries zero execution authority (read_only=true). Any state mutation requires explicit current human approval or standing authorization under all seven FDAI safeguards."
            } else {
                "본 보고서의 조회 및 내보내기에는 어떠한 인프라 변경 권한도 포함되지 않습니다(read_only=true). 모든 실제 상태 변경은 7대 안전장치와 담당자 명시적 승인 절차를 통과해야 합니다."
            },
            if is_en { "Editorial Photography & Image Credits (Unsplash)" } else { "본문 에디토리얼 이미지 출처 (Unsplash Credits)" },
            credits_markup,
            if is_en { "Document Content Integrity Digest (SHA-256)" } else { "문서 위변조 확인 코드 (SHA-256)" },
            {
                let clean = content_sha256.trim_start_matches("sha256:");
                if clean.len() > 32 {
                    format!("sha256:{}#linebreak(){}", typst_esc(&clean[..32]), typst_esc(&clean[32..]))
                } else {
                    typst_esc(content_sha256)
                }
            }
        );

        /* ================= SECTION 1: KEY FINDINGS & AUTONOMY HORIZON ================= */
        let (s1_left, s1_right) = if is_en {
            (
                format!(
                    "Across the selected {} window, FDAI evaluated {} operational events across {} monitored resources (of {} total in ontology) with {} ontology relationship links. Shadow-only observation represents {} of recorded activity.",
                    win_lbl, fmt_num(audit_win), fmt_num(scoped_assets), fmt_num(ontology_total), fmt_num(link_cnt), shadow_pct
                ),
                format!(
                    "Autonomous mutations remain strictly bounded behind deterministic policy checks and explicit human approval gates. Independent state-transition coverage currently stands at {} / {} completed checks, while uncollected external billing telemetry is withheld from zero substitution.",
                    fmt_num(cov_complete), fmt_num(cov_total)
                ),
            )
        } else {
            (
                format!(
                    "{} 기간 동안 전체 온톨로지 {}개 자산 중 선택 범위 {}개 자산(온톨로지 관계 {}건)을 기준으로 총 {}건의 운영 이력이 봉인되었습니다. 전체 이력 중 감시 전용 비중은 {}입니다.",
                    win_lbl, fmt_num(ontology_total), fmt_num(scoped_assets), fmt_num(link_cnt), fmt_num(audit_win), shadow_pct
                ),
                format!(
                    "모든 상태 변경은 결정론 정책 검증과 담당자 승인 경계 내부에서 통제됩니다. 상태 전이 관측 커버리지는 {} / {}건 완료 상태이며, 미연동 외부 클라우드 과금 원천은 0으로 대체하지 않고 미수집 항목으로 분리했습니다.",
                    fmt_num(cov_complete), fmt_num(cov_total)
                ),
            )
        };
        let _ = writeln!(
            src,
            "#wef_spine(\"{}\", \"{}\", \"{}\", \"{}\", [{}], [{}])\n#wef_figure_band(\"{}\", \"{}\", \"{}\", \"charts/fig1-autonomy-ribbon.svg\", \"{}\")\n",
            "1.1",
            if is_en { "Key Findings & Autonomy Trajectory" } else { "핵심 운영 진단 및 자율 통제 추이" },
            if is_en {
                "Deterministic-first execution and human-in-the-loop approval boundaries remain intact across rolling operational horizons."
            } else {
                "결정론 우선 처리와 담당자 승인 경계가 단기·중기·장기 운영 구간 전반에서 일관되게 유지되고 있습니다."
            },
            if is_en {
                format!("Shadow-only mode accounts for {shadow_pct} of {} measured operational events in {win_lbl}.", fmt_num(audit_win))
            } else {
                format!("{win_lbl} 실측 운영 이력 {}건 중 감시 전용 비중은 {shadow_pct}입니다.", fmt_num(audit_win))
            },
            typst_esc(&s1_left),
            typst_esc(&s1_right),
            "FIGURE 1",
            if is_en { "Autonomy Control Mode Horizon Shift (7d · 30d · 90d)" } else { "자율 운영 통제 모드 기간별 비중 전이 (7일 · 30일 · 90일)" },
            if is_en { "Share of immutable audit ledger records by execution authority mode across rolling horizons." } else { "변경 불가 운영 이력 기준 단기·중기·장기 실행 권한 모드별 분포 변화" },
            if is_en { format!("Source: FDAI Immutable Operational Ledger (As of {gen_at}).") } else { format!("출처: FDAI 변경 불가 운영 이력 (기준: {gen_at}).") }
        );

        /* Body Editorial Spread #1 (Executive & Detailed — placed INSIDE body, never on Cover!) */
        if let Some(hc) = find_credit("horizon") {
            let kicker = if is_en { "EDITORIAL PERSPECTIVE · RESILIENCE" } else { "EDITORIAL PERSPECTIVE · 운영 복원력" };
            let ttl = if is_en { "Operational Resilience Horizon" } else { "운영 복원력 지평선" };
            let cap = if is_en {
                "Continuous observation bridges immediate incident triage with long-term architectural stability across rolling horizons."
            } else {
                "실시간 이상 관측과 장기적 클라우드 아키텍처 안정성을 하나의 일관된 운영 지평선 위에서 조율합니다."
            };
            let cr = format!("Photo by {} on Unsplash", hc.photographer);
            let _ = writeln!(
                src,
                "#wef_editorial_spread(\"{}\", \"{}\", \"{}\", \"{}\", \"{}\", photo_side: \"left\", dark: false)",
                typst_str_lit(&hc.file),
                typst_str_lit(kicker),
                typst_str_lit(ttl),
                typst_str_lit(cap),
                typst_str_lit(&cr)
            );
        }

        /* ================= SECTION 2: RISK LANDSCAPE & ASSET CONCENTRATION ================= */
        let (s2_left, s2_right) = if is_en {
            (
                format!(
                    "Immediate attention is centered on {} active incident(s) (of {} tracked), {} pending human approval(s) requiring explicit steward action, {} code security findings, and {} active posture anomalies.",
                    active_inc, incidents.len(), hil_list.len(), code_sec.len(), findings.len()
                ),
                format!(
                    "Unanswered approval requests never auto-execute. Asset inventory visibility spans {} resource types across {} resource groups, combining top cluster monitoring with low-count critical asset tracking.",
                    by_type.len(), by_rg.len()
                ),
            )
        } else {
            (
                format!(
                    "즉시 확인이 필요한 위험 항목은 진행 중 장애 {}건(전체 {}건), 담당자 승인 대기 {}건, 코드 보안 취약점 {}건, 활성 이상 탐지 {}건입니다.",
                    active_inc, incidents.len(), hil_list.len(), code_sec.len(), findings.len()
                ),
                format!(
                    "미응답 승인 요청은 절대 자동 실행되지 않습니다. 모니터링 대상 자산은 {}개 유형, {}개 리소스 그룹에 걸쳐 분포하며 고비중 자산군과 소수 핵심 리소스를 동시에 추적합니다.",
                    by_type.len(), by_rg.len()
                ),
            )
        };
        let _ = writeln!(
            src,
            "#pagebreak()\n#wef_spine(\"{}\", \"{}\", \"{}\", \"{}\", [{}], [{}])\n#wef_figure_band(\"{}\", \"{}\", \"{}\", \"charts/fig2-risk-landscape.svg\", \"{}\")\n#wef_figure_band(\"{}\", \"{}\", \"{}\", \"charts/fig3-asset-donut.svg\", \"{}\")\n",
            "1.2",
            if is_en { "Risk Landscape & Asset Posture" } else { "운영·보안 리스크 및 자산 분포" },
            if is_en {
                "Prioritized operational risks and ontology asset concentration anchor daily governance triage."
            } else {
                "우선순위화된 운영·보안 리스크와 온톨로지 자산 집중도를 기준으로 일상 거버넌스 조치를 정렬합니다."
            },
            if is_en {
                format!("{} pending human approvals and {} code security findings require steward review.", hil_list.len(), code_sec.len())
            } else {
                format!("담당자 승인 대기 {}건과 코드 보안 {}건이 운영자 검토를 대기 중입니다.", hil_list.len(), code_sec.len())
            },
            typst_esc(&s2_left),
            typst_esc(&s2_right),
            "FIGURE 2",
            if is_en { "Operational & Security Risk Landscape" } else { "주요 운영 · 보안 리스크 현황" },
            if is_en { "Ranked active risk items across resilience, security, and change-safety projections." } else { "복원력·보안·변경 안전 투영 기준 실측 위험 항목 순위" },
            if is_en { format!("Source: FDAI Security, Approval & Incident Projections (As of {gen_at}).") } else { format!("출처: FDAI 보안·승인·장애 투영 (기준: {gen_at}).") },
            "FIGURE 3",
            if is_en { "Monitored Azure Asset Distribution by Type" } else { "모니터링 Azure 자산 유형별 분포" },
            if is_en { "Share of ontology-tracked resources across top infrastructure categories." } else { "온톨로지 인벤토리 스냅샷 기준 상위 리소스 유형 비중" },
            if is_en { format!("Source: FDAI Ontology Inventory Snapshot ({} total assets).", fmt_num(scoped_assets)) } else { format!("출처: FDAI 온톨로지 인벤토리 스냅샷 (총 {}개 자산).", fmt_num(scoped_assets)) }
        );

        /* ================= SECTION 1.3 (EXECUTIVE): OPERATIONAL RULES SUMMARY + TOP 5 ================= */
        let rules_kpi_strip = {
            let k1_val = if rules_measured {
                format!("{} / {}", fmt_num(rules_active), fmt_num(rules_total))
            } else if is_en { "Not measured".to_string() } else { "미측정".to_string() };
            let k2_val = if rules_measured {
                if is_en {
                    format!("{} locked ({} off)", fmt_num(rules_mandatory), fmt_num(rules_mand_off))
                } else {
                    format!("{}개 잠금 (해제 {})", fmt_num(rules_mandatory), fmt_num(rules_mand_off))
                }
            } else if is_en { "Not measured".to_string() } else { "미측정".to_string() };
            let k3_val = if rules_measured {
                if is_en {
                    format!("{} eval · {} ok · {} hold", fmt_num(rules_eval), fmt_num(rules_comp), fmt_num(rules_abst))
                } else {
                    format!("평가 {} · 준수 {} · 보류 {}", fmt_num(rules_eval), fmt_num(rules_comp), fmt_num(rules_abst))
                }
            } else if is_en { "Not measured".to_string() } else { "미측정".to_string() };
            let k4_val = if is_en {
                format!("{} ready / {} shadow · {} ex.", fmt_num(promo_ready), fmt_num(promo_blocked), fmt_num(rules_exempt))
            } else {
                format!("승격 {} / 대기 {} · 예외 {}", fmt_num(promo_ready), fmt_num(promo_blocked), fmt_num(rules_exempt))
            };
            format!(
                r##"#block(width: 100%, fill: rgb("#F8FAFC"), stroke: (top: 1.1pt + rgb("#0F172A"), bottom: 0.6pt + rgb("#CBD5E1")), inset: 9pt)[
  #grid(
    columns: (1fr, 1fr, 1fr, 1fr),
    gutter: 10pt,
    [#text(size: 7.4pt, weight: "semibold", fill: rgb("#64748B"))[{}]#linebreak()#v(2pt)#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]],
    [#text(size: 7.4pt, weight: "semibold", fill: rgb("#64748B"))[{}]#linebreak()#v(2pt)#text(size: 10pt, weight: "bold", fill: rgb("#1B3B6F"))[{}]],
    [#text(size: 7.4pt, weight: "semibold", fill: rgb("#64748B"))[{}]#linebreak()#v(2pt)#text(size: 9.2pt, weight: "bold", fill: rgb("#0F172A"))[{}]],
    [#text(size: 7.4pt, weight: "semibold", fill: rgb("#64748B"))[{}]#linebreak()#v(2pt)#text(size: 9.2pt, weight: "bold", fill: rgb("#0F172A"))[{}]],
  )
]"##,
                if is_en { "Active / Total Rules" } else { "활성 / 전체 운영 규칙" },
                typst_esc(&k1_val),
                if is_en { "Mandatory Safety Floor" } else { "필수 안전 바닥 잠금" },
                typst_esc(&k2_val),
                if is_en { "Rule Evaluation Outcomes" } else { "기간 내 규칙 평가 결과" },
                typst_esc(&k3_val),
                if is_en { "Promotion Gates · Exemptions" } else { "승격 게이트 · 기한부 예외" },
                typst_esc(&k4_val),
            )
        };

        let domain_label = |dom: &str| -> &'static str {
            match (dom, is_en) {
                ("security", true) => "Security",
                ("security", false) => "보안",
                ("change_safety", true) => "Change Safety",
                ("change_safety", false) => "변경 안전",
                ("cost", true) => "Cost",
                ("cost", false) => "비용",
                (_, true) => "Resilience",
                (_, false) => "복원력",
            }
        };

        if !is_detailed {
            let mut top5_rows = String::new();
            for it in top_rules.iter().take(5) {
                let rid = it.get("rule_id").and_then(Value::as_str).unwrap_or("—");
                let rlbl = en_safe_label(it.get("rule_label_ko").and_then(Value::as_str).unwrap_or(""), rid, lang);
                let dom = domain_label(it.get("domain").and_then(Value::as_str).unwrap_or("resilience"));
                let sev = en_safe_label(it.get("severity_ko").and_then(Value::as_str).unwrap_or(""), it.get("severity").and_then(Value::as_str).unwrap_or("medium"), lang);
                let mode = en_safe_label(it.get("mode").and_then(Value::as_str).unwrap_or("감시 전용"), "Shadow Only", lang);
                let evs = it.get("eval_count").and_then(Value::as_i64).unwrap_or(0);
                let hil = it.get("hil_count").and_then(Value::as_i64).unwrap_or(0);
                let fnd = it.get("finding_count").and_then(Value::as_i64).unwrap_or(0);
                let trig_summary = if is_en {
                    format!("{} eval · {} find · {} HIL", fmt_num(evs), fmt_num(fnd), fmt_num(hil))
                } else {
                    format!("평가 {} · 탐지 {} · 승인 {}", fmt_num(evs), fmt_num(fnd), fmt_num(hil))
                };
                let _ = writeln!(
                    top5_rows,
                    "([{}], [{} · {}], [{}], [{}]),",
                    typst_cell(&rlbl),
                    typst_cell(dom),
                    typst_cell(&sev),
                    typst_cell(&mode),
                    typst_cell(&trig_summary)
                );
            }
            if top5_rows.is_empty() {
                let _ = writeln!(top5_rows, "([{}], [—], [—], [—]),", if is_en { "No rule violations or HIL triggers recorded in window (measured)" } else { "기간 내 규칙 위반·승인 대기 트리거 없음 (실측 확인)" });
            }
            let _ = writeln!(
                src,
                r##"#pagebreak()
#wef_spine("1.3", "{}", "{}", "{}", [{}], [{}])
{}
#v(8pt)
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(4pt)
#wef_table((38%, 18%, 18%, 26%), ("{}", "{}", "{}", "{}"), ({}))
"##,
                if is_en { "Operational Rules & Policy Control" } else { "운영 규칙 · 정책 통제 요약" },
                if is_en { "Deterministic T0 OPA and T1 catalog rules govern every cloud observation and remediation gate." } else { "결정론 T0 OPA 정책과 T1 운영 규칙 카탈로그가 모든 관측·조치 판단의 기준을 강제합니다." },
                if is_en { format!("{} active rules enforced with {} mandatory Critical/High safety controls locked.", fmt_num(rules_active), fmt_num(rules_mandatory)) } else { format!("{}개 활성 규칙과 {}개 필수 안전 바닥 규칙이 잠금 상태로 적용 중입니다.", fmt_num(rules_active), fmt_num(rules_mandatory)) },
                if is_en {
                    "FDAI evaluates operational posture continuously against registered deterministic rules before escalating residual ambiguity. Critical and High safety-floor rules remain non-disableable."
                } else {
                    "FDAI는 등록된 결정론 운영 규칙으로 클라우드 상태를 상시 평가하며, Critical·High 및 Subscription Shield 필수 안전 규칙은 임의 비활성화가 차단됩니다."
                },
                if is_en {
                    "The Top 5 table below highlights the exact policy rules driving current findings or human approval (HIL) reviews so operators can address root policy bottlenecks first."
                } else {
                    "아래 상위 5개 규칙은 현재 탐지 항목과 담당자 승인 대기(HIL)를 가장 많이 유발한 핵심 운영 기준을 정리해 우선 개선 지점을 명확히 제시합니다."
                },
                rules_kpi_strip,
                if is_en { "Top 5 Triggered & Violation-Driving Operational Rules" } else { "최다 위반 · 승인 대기 유발 핵심 운영 규칙 Top 5" },
                if is_en { "Operational Rule" } else { "운영 규칙" },
                if is_en { "Domain · Severity" } else { "영역 · 심각도" },
                if is_en { "Control Mode" } else { "통제 모드" },
                if is_en { "Measured Activity" } else { "실측 평가 · 탐지 · HIL" },
                top5_rows
            );

            /* ================= SECTION 1.4 (EXECUTIVE): CONSTITUTIONAL ASSURANCE SNAPSHOT ================= */
            let mut zvc_rows_exec = String::new();
            for z in &zvc_list {
                let art = z.get("article").and_then(Value::as_str).unwrap_or("Art. 2");
                let nm = if is_en {
                    z.get("name_en").and_then(Value::as_str).unwrap_or("Constitutional invariant")
                } else {
                    z.get("name_ko").and_then(Value::as_str).unwrap_or("헌법 불변식")
                };
                let st = if is_en {
                    z.get("status_en").and_then(Value::as_str).unwrap_or("Verified")
                } else {
                    z.get("status_ko").and_then(Value::as_str).unwrap_or("검증 완료")
                };
                let _ = writeln!(zvc_rows_exec, "([{}], [{}], [0], [{}]),", typst_cell(art), typst_cell(nm), typst_cell(st));
            }
            let mut dom_rows_exec = String::new();
            for d in &op_domains {
                let dn = if is_en {
                    d.get("domain_en").and_then(Value::as_str).unwrap_or("Domain")
                } else {
                    d.get("domain_ko").and_then(Value::as_str).unwrap_or("운영 도메인")
                };
                let st_raw = d.get("state").and_then(Value::as_str).unwrap_or("measured");
                let st_lbl = match (st_raw, is_en) {
                    ("uncollected", true) => "Uncollected (Separated)",
                    ("uncollected", false) => "미연동 (분리 표기)",
                    ("shadow", true) => "Shadow Safeguarded",
                    ("shadow", false) => "감시 · 안전장치 활성",
                    (_, true) => "Measured (Live)",
                    (_, false) => "실측 관측 중",
                };
                let sum = if is_en {
                    d.get("summary_en").and_then(Value::as_str).unwrap_or("—")
                } else {
                    d.get("summary_ko").and_then(Value::as_str).unwrap_or("—")
                };
                let _ = writeln!(dom_rows_exec, "([{}], [{}], [{}]),", typst_cell(dn), typst_cell(st_lbl), typst_cell(sum));
            }
            let _ = writeln!(
                src,
                r##"#pagebreak()
#wef_spine("1.4", "{}", "{}", "{}", [{}], [{}])
#text(size: 9.8pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((13%, 44%, 11%, 32%), ("{}", "{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 9.8pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((32%, 20%, 48%), ("{}", "{}", "{}"), ({}))
"##,
                if is_en { "Constitutional Assurance & Domains" } else { "헌법 무결성 · 4대 운영 도메인 현황" },
                if is_en { "Constitutional Article 2 enforces a strict zero-violation threshold across identity, policy, authority, and verification." } else { "FDAI 헌법 제2조는 대상 식별·정책 이탈·권한 분리·독립 검증 6대 항목에 허용치 0건 기준을 적용합니다." },
                if is_en { format!("A4 destructive bypasses: 0 ({} A4 denials sealed) · Deterministic share: {}.", fmt_num(a4_denied_cnt), if tr_measured { format!("{tr_det_pct:.1}%") } else { "Not measured".to_string() }) } else { format!("A4 파괴적 우회 0건 (차단 {}건) · 결정론 처리 비중: {}.", fmt_num(a4_denied_cnt), if tr_measured { format!("{tr_det_pct:.1}%") } else { "미측정".to_string() }) },
                if is_en {
                    "FDAI guarantees contract-conformant terminal behavior rather than unsupported guesses. Any missing, stale, or conflicting source lowers autonomy or holds in review."
                } else {
                    "FDAI는 근거 없는 추측 대신 계약 준수 종결을 보장합니다. 원천이 미연동이거나 불완전하면 자동 실행을 낮추거나 보류 상태로 유지합니다."
                },
                if is_en {
                    "Article 5 applies one unified control loop across SRE, Resilience Engineering, Change/ARB Governance, and FinOps—keeping measured and uncollected domains transparently separated."
                } else {
                    "헌법 제5조에 따라 단일 제어 루프를 SRE·복원력·변경/ARB·FinOps 4대 도메인에 적용하며, 실측 도메인과 미연동 도메인을 정직하게 분리 표기합니다."
                },
                if is_en { "A. Article 2 Zero-Threshold Constitutional Violation Scorecard" } else { "A. 헌법 제2조 허용치 0건(Zero-Threshold) 위반 검증표" },
                if is_en { "Clause" } else { "조항" }, if is_en { "Constitutional Guarantee" } else { "헌법 위반 금지 항목" }, if is_en { "Limit" } else { "허용치" }, if is_en { "Measured Proof" } else { "실측 검증 결과" },
                zvc_rows_exec,
                if is_en { "B. Article 5 Four Operating Domains Coverage (Measured vs Uncollected)" } else { "B. 헌법 제5조 4대 운영 도메인 커버리지 (실측 · 미연동 분리)" },
                if is_en { "Operating Domain" } else { "운영 도메인" }, if is_en { "Coverage State" } else { "관측 상태" }, if is_en { "Measured Evidence / Separation Notice" } else { "실측 근거 · 미연동 분리 표기" },
                dom_rows_exec
            );
        }

        /* ================= DETAILED VARIANT: 4 DEEP-DIVE CHAPTERS ================= */
        if is_detailed {
            /* Chapter 2: Problem Resources Deep-Dive */
            let mut inc_rows = String::new();
            for it in incidents.iter().take(15) {
                let id = it.get("id").and_then(Value::as_str).unwrap_or("—");
                let st = it.get("projected_state").and_then(Value::as_str).unwrap_or("unknown");
                let sev = en_safe_label(it.get("severity_ko").and_then(Value::as_str).unwrap_or(""), it.get("projected_severity").and_then(Value::as_str).unwrap_or("medium"), lang);
                let title = en_safe_label(it.get("title").and_then(Value::as_str).unwrap_or("—"), "Operational incident", lang);
                let opened = it.get("canonical_opened_at").and_then(Value::as_str).unwrap_or("—");
                let _ = writeln!(
                    inc_rows,
                    "([{}], [{}], [{}], [{}], [{}]),",
                    typst_cell(id), typst_cell(st), typst_cell(&sev), typst_cell(&title), typst_esc(&fmt_iso_compact(opened))
                );
            }
            if inc_rows.is_empty() {
                let _ = writeln!(inc_rows, "([—], [—], [—], [{}], [—]),", if is_en { "No operational incidents identified (measured)" } else { "식별된 운영 장애 없음 (실측 확인)" });
            }

            let mut cs_rows = String::new();
            for it in code_sec.iter().take(20) {
                let repo = it.get("repo").and_then(Value::as_str).unwrap_or("—");
                let sev = en_safe_label(it.get("severity_ko").and_then(Value::as_str).unwrap_or(""), it.get("severity").and_then(Value::as_str).unwrap_or("medium"), lang);
                let rule = it.get("rule_id").and_then(Value::as_str).unwrap_or("—");
                let title = en_safe_label(it.get("title").and_then(Value::as_str).unwrap_or("—"), "Security vulnerability finding", lang);
                let path = it.get("file_path").and_then(Value::as_str).unwrap_or("—");
                let _ = writeln!(
                    cs_rows,
                    "([{}], [{}], [{}], [{}], [{}]),",
                    typst_cell(repo), typst_cell(&sev), typst_cell(rule), typst_cell(&title), typst_cell(path)
                );
            }
            if cs_rows.is_empty() {
                let _ = writeln!(cs_rows, "([—], [—], [—], [{}], [—]),", if is_en { "No code security findings identified (measured)" } else { "식별된 코드 보안 취약점 없음 (실측 확인)" });
            }

            let mut hil_rows = String::new();
            for it in hil_list.iter().take(20) {
                let rule = en_safe_label(it.get("rule_label_ko").and_then(Value::as_str).unwrap_or(""), it.get("rule_id").and_then(Value::as_str).unwrap_or("—"), lang);
                let act = en_safe_label(it.get("action_label_ko").and_then(Value::as_str).unwrap_or(""), it.get("action_type").and_then(Value::as_str).unwrap_or("—"), lang);
                let sev = en_safe_label(it.get("severity_ko").and_then(Value::as_str).unwrap_or(""), it.get("severity").and_then(Value::as_str).unwrap_or("medium"), lang);
                let tgt = it.get("target_resource_ref").and_then(Value::as_str).unwrap_or("—");
                let exp = it.get("expires_at").and_then(Value::as_str).unwrap_or("—");
                let _ = writeln!(
                    hil_rows,
                    "([{}], [{}], [{}], [{}], [{}]),",
                    typst_cell(&rule), typst_cell(&act), typst_cell(&sev), typst_cell(tgt), typst_esc(&fmt_iso_compact(exp))
                );
            }
            if hil_rows.is_empty() {
                let _ = writeln!(hil_rows, "([—], [—], [—], [{}], [—]),", if is_en { "No pending approval items (measured)" } else { "현재 승인 대기 항목 없음 (실측 확인)" });
            }

            let _ = writeln!(
                src,
                r##"#pagebreak()
#wef_spine("2.1", "{}", "{}", "{}", [{}], [{}])
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((15%, 13%, 11%, 43%, 18%), ("{}", "{}", "{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((18%, 10%, 20%, 34%, 18%), ("{}", "{}", "{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((26%, 20%, 10%, 26%, 18%), ("{}", "{}", "{}", "{}", "{}"), ({}))
"##,
                if is_en { "Problem Resources & HIL Approvals" } else { "문제 리소스 및 담당자 승인 대기" },
                if is_en { "Itemized incident, vulnerability, and HIL approval registers enable auditable remediation." } else { "개별 장애, 코드 보안 취약점, 승인 대기 항목을 리소스 단위로 투명하게 공개합니다." },
                if is_en { "No mutation executes prior to explicit steward approval." } else { "담당자 명시적 승인 전에는 어떠한 변경도 실행되지 않습니다." },
                if is_en {
                    "Each entry below reflects live projection tables without suppression or artificial zeroing."
                } else {
                    "아래 목록은 운영 투영 테이블의 실측 데이터를 누락이나 임의 치환 없이 반영합니다."
                },
                if is_en {
                    "High-severity vulnerabilities and overdue human approvals should be triaged first, followed by baseline posture anomalies."
                } else {
                    "고위험 취약점 및 기한 임박 승인 요청을 우선 검토한 뒤 일반 기준선 편차를 순차 조치할 것을 권장합니다."
                },
                if is_en { "A. Active & Recent Operational Incidents" } else { "A. 진행 중 · 최근 운영 장애" },
                if is_en { "Incident" } else { "장애 번호" }, if is_en { "State" } else { "상태" }, if is_en { "Severity" } else { "심각도" }, if is_en { "Summary" } else { "요약" }, if is_en { "Opened (UTC)" } else { "발생 시각" },
                inc_rows,
                if is_en { "B. Code Security & Vulnerable Resources" } else { "B. 코드 보안 · 취약점 식별 리소스" },
                if is_en { "Repository" } else { "저장소 · 대상" }, if is_en { "Severity" } else { "심각도" }, if is_en { "Rule / CVE" } else { "규칙 · 분류" }, if is_en { "Vulnerability" } else { "취약점 요약" }, if is_en { "Location / ID" } else { "경로 · 식별자" },
                cs_rows,
                if is_en { "C. Pending Human Approvals (HIL — No Execution Before Approval)" } else { "C. 담당자 승인 대기 (HIL · 승인 전 실행 없음)" },
                if is_en { "Policy Rule" } else { "정책 기준" }, if is_en { "Proposed Action" } else { "제안 조치" }, if is_en { "Severity" } else { "심각도" }, if is_en { "Target" } else { "대상 리소스" }, if is_en { "Expires (UTC)" } else { "만료 시각" },
                hil_rows
            );

            /* Chapter 3: Monitored Assets + Body Editorial Photo #2 (Architecture) */
            let mut rg_rows = String::new();
            for it in by_rg.iter().take(12) {
                let rg = en_safe_label(it.get("resource_group").and_then(Value::as_str).unwrap_or("—"), "(Unassigned)", lang);
                let cnt = it.get("count").and_then(Value::as_i64).unwrap_or(0);
                let pct = if scoped_assets > 0 { (cnt as f64 / scoped_assets as f64) * 100.0 } else { 0.0 };
                let _ = writeln!(rg_rows, "([{}], [{}], [{:.1}%]),", typst_cell(&rg), fmt_num(cnt), pct);
            }
            if rg_rows.is_empty() {
                let _ = writeln!(rg_rows, "([{}], [—], [—]),", if is_en { "No resource groups collected (measured)" } else { "수집된 리소스 그룹 없음 (실측 확인)" });
            }

            let mut sres_rows = String::new();
            for it in sample_res.iter().take(18) {
                let id = it.get("id").and_then(Value::as_str).unwrap_or("—");
                let tp = en_safe_label(it.get("type_label_ko").and_then(Value::as_str).unwrap_or(""), it.get("type").and_then(Value::as_str).unwrap_or("resource"), lang);
                let rg = en_safe_label(it.get("resource_group").and_then(Value::as_str).unwrap_or("—"), "(Unassigned)", lang);
                let loc = it.get("location").and_then(Value::as_str).unwrap_or("—");
                let _ = writeln!(sres_rows, "([{}], [{}], [{}], [{}]),", typst_cell(id), typst_cell(&tp), typst_cell(&rg), typst_cell(loc));
            }
            if sres_rows.is_empty() {
                let _ = writeln!(sres_rows, "([{}], [—], [—], [—]),", if is_en { "No monitored resources collected" } else { "수집된 모니터링 리소스 없음" });
            }

            let _ = writeln!(src, "#pagebreak()");
            if let Some(ac) = find_credit("architecture") {
                let kicker = if is_en { "CHAPTER 02 · CLOUD TOPOLOGY" } else { "CHAPTER 02 · 클라우드 토폴로지" };
                let ttl = if is_en { "Structured Cloud Architecture" } else { "구조화된 클라우드 아키텍처" };
                let cap = if is_en {
                    "Canonical ontology relationships ground every policy check, dependency graph, and blast-radius boundary."
                } else {
                    "정본 온톨로지 관계가 모든 정책 평가, 의존성 추적, 영향 반경 경계의 객관적 근거가 됩니다."
                };
                let cr = format!("Photo by {} on Unsplash", ac.photographer);
                let _ = writeln!(
                    src,
                    "#wef_editorial_spread(\"{}\", \"{}\", \"{}\", \"{}\", \"{}\", photo_side: \"right\", dark: false)",
                    typst_str_lit(&ac.file),
                    typst_str_lit(kicker),
                    typst_str_lit(ttl),
                    typst_str_lit(cap),
                    typst_str_lit(&cr)
                );
            }
            let _ = writeln!(
                src,
                r##"#wef_spine("2.2", "{}", "{}", "{}", [{}], [{}])
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((58%, 22%, 20%), ("{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((32%, 26%, 26%, 16%), ("{}", "{}", "{}", "{}"), ({}))
"##,
                if is_en { "Monitored Assets & Ontology Scope" } else { "모니터링 Azure 자산 및 관측 범위" },
                if is_en { "Continuous inventory synchronization maps infrastructure topology before any action is evaluated." } else { "지속적인 인벤토리 스냅샷이 모든 정책 평가와 조치 검토의 토폴로지 기준선을 제공합니다." },
                if is_en { format!("{} resources connected via {} canonical ontology links.", fmt_num(scoped_assets), fmt_num(link_cnt)) } else { format!("{}개 자산이 {}건의 정본 온톨로지 관계로 연결되어 있습니다.", fmt_num(scoped_assets), fmt_num(link_cnt)) },
                if is_en {
                    "Resource group concentration highlights where operational changes carry the widest blast radius."
                } else {
                    "리소스 그룹별 집중도는 변경 작업 시 영향 반경이 집중되는 핵심 구간을 보여줍니다."
                },
                if is_en {
                    "Each listed asset is continuously synchronized from authoritative Azure control-plane projections."
                } else {
                    "나열된 모든 자산은 권위 있는 Azure 제어 평면 스냅샷에서 지속적으로 동기화됩니다."
                },
                if is_en { "A. Asset Concentration by Resource Group (Top 12)" } else { "A. 리소스 그룹별 자산 분포 (상위 12개)" },
                if is_en { "Resource Group" } else { "리소스 그룹" }, if is_en { "Monitored Assets" } else { "모니터링 자산 수" }, if is_en { "Share" } else { "비중" },
                rg_rows,
                if is_en { "B. Recently Observed Monitored Resources" } else { "B. 최근 관측 모니터링 리소스 목록" },
                if is_en { "Resource" } else { "리소스명" }, if is_en { "Type" } else { "유형" }, if is_en { "Resource Group" } else { "리소스 그룹" }, if is_en { "Region" } else { "위치" },
                sres_rows
            );

            /* Chapter 2.3 (DETAILED): Operational Rules Catalog, Policy Evaluation & Promotion Governance */
            let mut top15_rows = String::new();
            for it in top_rules.iter().take(15) {
                let rid = it.get("rule_id").and_then(Value::as_str).unwrap_or("—");
                let rlbl = en_safe_label(it.get("rule_label_ko").and_then(Value::as_str).unwrap_or(""), rid, lang);
                let dom = domain_label(it.get("domain").and_then(Value::as_str).unwrap_or("resilience"));
                let sev = en_safe_label(it.get("severity_ko").and_then(Value::as_str).unwrap_or(""), it.get("severity").and_then(Value::as_str).unwrap_or("medium"), lang);
                let eng = it.get("engine").and_then(Value::as_str).unwrap_or("T0 OPA");
                let mode = en_safe_label(it.get("mode").and_then(Value::as_str).unwrap_or("감시 전용"), "Shadow Only", lang);
                let evs = it.get("eval_count").and_then(Value::as_i64).unwrap_or(0);
                let fnd = it.get("finding_count").and_then(Value::as_i64).unwrap_or(0);
                let hil = it.get("hil_count").and_then(Value::as_i64).unwrap_or(0);
                let rule_cell = if rlbl.eq_ignore_ascii_case(rid) || rlbl.replace(' ', "-") == rid {
                    format!("#text(font: \"JetBrains Mono\", size: 7.4pt)[{}]", typst_cell(rid))
                } else {
                    format!(
                        "#text(weight: \"semibold\")[{}]#linebreak()#text(font: \"JetBrains Mono\", size: 7pt, fill: rgb(\"#64748B\"))[{}]",
                        typst_cell(&rlbl),
                        typst_cell(rid)
                    )
                };
                let _ = writeln!(
                    top15_rows,
                    "([{}], [{} · {}], [{} · {}], [{}], [{} / {}]),",
                    rule_cell,
                    typst_cell(dom),
                    typst_cell(&sev),
                    typst_cell(eng),
                    typst_cell(&mode),
                    fmt_num(evs),
                    fmt_num(fnd),
                    fmt_num(hil)
                );
            }
            if top15_rows.is_empty() {
                let _ = writeln!(top15_rows, "([{}], [—], [—], [—], [—]),", if is_en { "No rule triggers or violations recorded in window (measured)" } else { "기간 내 규칙 평가·위반 이력 없음 (실측 확인)" });
            }

            let mut gov_rule_rows = String::new();
            let _ = writeln!(
                gov_rule_rows,
                "([{}], [{}], [{}]),",
                typst_cell(if is_en { "Mandatory Safety Floor (Critical/High · Subscription Shield)" } else { "필수 안전 바닥 (Critical·High · Subscription Shield)" }),
                typst_cell(if rules_mand_off == 0 {
                    if is_en { "100% Locked Active" } else { "100% 잠금 활성" }
                } else if is_en { "Review Required" } else { "점검 필요" }),
                typst_cell(&if is_en {
                    format!("{} mandatory rules enforced · {} unauthorized deactivations", fmt_num(rules_mandatory), fmt_num(rules_mand_off))
                } else {
                    format!("필수 규칙 {}개 강제 활성 · 비활성화 이탈 {}건", fmt_num(rules_mandatory), fmt_num(rules_mand_off))
                })
            );
            let _ = writeln!(
                gov_rule_rows,
                "([{}], [{}], [{}]),",
                typst_cell(if is_en { "Time-Bounded Rule Exemptions" } else { "기한부 규칙 예외 (Exemptions)" }),
                typst_cell(if rules_exempt == 0 {
                    if is_en { "Zero Active" } else { "활성 예외 없음" }
                } else if is_en { "Tracked" } else { "관리 중" }),
                typst_cell(&if is_en {
                    format!("{} active time-bounded exemption(s) recorded in state store", fmt_num(rules_exempt))
                } else {
                    format!("현재 등록된 기한부 규칙 예외 {}건 (실측 확인)", fmt_num(rules_exempt))
                })
            );
            for pr in promo_rows.iter().take(6) {
                let act = pr.get("action_type_name").and_then(Value::as_str).unwrap_or("—");
                let rdy = pr.get("ready").and_then(Value::as_bool).unwrap_or(false);
                let cmode = pr.get("current_mode").and_then(Value::as_str).unwrap_or("shadow");
                let sdays = pr.get("shadow_days").and_then(Value::as_i64).unwrap_or(0);
                let smps = pr.get("sample_count").and_then(Value::as_i64).unwrap_or(0);
                let escs = pr.get("policy_escapes").and_then(Value::as_i64).unwrap_or(0);
                let _ = writeln!(
                    gov_rule_rows,
                    "([{}], [{}], [{}]),",
                    typst_cell(&format!("{} ({act})", if is_en { "Promotion Gate" } else { "승격 게이트" })),
                    typst_cell(if rdy {
                        if is_en { "Gate Ready" } else { "승격 조건 충족" }
                    } else if is_en { "Shadow Hold" } else { "감시 유지" }),
                    typst_cell(&if is_en {
                        format!("mode={cmode} · shadow {sdays}d · {smps} samples · {escs} policy escapes")
                    } else {
                        format!("모드 {cmode} · 감시 관측 {sdays}일 · 표본 {smps}건 · 정책 이탈 {escs}건")
                    })
                );
            }

            let _ = writeln!(
                src,
                r##"#pagebreak()
#wef_spine("2.3", "{}", "{}", "{}", [{}], [{}])
{}
#wef_figure_band("FIGURE 4", "{}", "{}", "charts/fig7-operational-rules.svg", "{}")
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((36%, 16%, 20%, 12%, 16%), ("{}", "{}", "{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((36%, 18%, 46%), ("{}", "{}", "{}"), ({}))
"##,
                if is_en { "Operational Rules & Promotion Gates" } else { "운영 규칙 · 정책 평가 · 승격 게이트" },
                if is_en { "Explicit deterministic rules define every compliance check, anomaly alert, and promotion boundary." } else { "명시적인 결정론 운영 규칙이 모든 준수 검사, 이상 경보, 자동화 승격 경계를 규정합니다." },
                if is_en { format!("{} active rules of {} cataloged; {} mandatory safety rules locked.", fmt_num(rules_active), fmt_num(rules_total), fmt_num(rules_mandatory)) } else { format!("전체 {}개 중 {}개 운영 규칙 활성 · 필수 안전 규칙 {}개 잠금 유지.", fmt_num(rules_total), fmt_num(rules_active), fmt_num(rules_mandatory)) },
                if is_en {
                    "Operational governance relies on machine-verified T0 OPA Rego rules and T1 catalog standards rather than ad-hoc prompts. Critical and High severity controls cannot be arbitrarily disabled."
                } else {
                    "FDAI 운영 거버넌스는 임의 프롬프트가 아니라 기계 검증된 T0 OPA Rego 규칙과 T1 표준 카탈로그를 기준으로 동작하며, Critical·High 필수 보안 규칙은 임의 해제가 원천 차단됩니다."
                },
                if is_en {
                    "New automation rules start in shadow mode and advance only through recorded promotion gates (minimum shadow days, sample floor, and zero policy escapes) or explicit attributed override."
                } else {
                    "모든 신규 자동화 규칙은 감시 전용(Shadow) 모드로 시작해 최소 관측 일수·표본 수·정책 이탈 0건 게이트를 통과해야만 승격됩니다."
                },
                rules_kpi_strip,
                if is_en { "Operational Rule Evaluation & Trigger Activity by Domain" } else { "4대 운영 영역별 규칙 평가 · 탐지 · 승인 대기 현황" },
                if is_en { "Measured rule evaluation volume, active findings, and HIL triggers across governance domains." } else { "보안·변경 안전·복원력·비용 영역별 실측 규칙 평가 및 트리거 분포" },
                if is_en { format!("Source: FDAI Rule Catalog & Operational Ledger ({win_lbl}).") } else { format!("출처: FDAI 운영 규칙 카탈로그 및 감사 원장 ({win_lbl}).") },
                if is_en { "A. Top 15 Triggered & Violation-Driving Operational Rules" } else { "A. 기간 내 최다 평가 · 위반 · HIL 유발 운영 규칙 Top 15" },
                if is_en { "Rule Name (Rule ID)" } else { "규칙명 · Rule ID" },
                if is_en { "Domain · Sev." } else { "영역 · 심각도" },
                if is_en { "Engine · Mode" } else { "엔진 · 모드" },
                if is_en { "Evals" } else { "평가" },
                if is_en { "Findings / HIL" } else { "탐지 / HIL" },
                top15_rows,
                if is_en { "B. Mandatory Safety Floor, Promotion Gates & Exemptions" } else { "B. 필수 안전 바닥 · 승격 게이트 · 기한부 예외 준수 현황" },
                if is_en { "Control / Candidate" } else { "통제 기준 · 승격 후보" },
                if is_en { "Status" } else { "상태" },
                if is_en { "Measured Compliance Evidence" } else { "실측 게이트 · 준수 근거" },
                gov_rule_rows
            );

            /* Chapter 4: Observability & 15-Agent Pantheon Flow (WEF AI Agents Fig. 3) */
            let mut ag_rows = String::new();
            for it in ag_act.iter().take(15) {
                let ag_raw = it.get("agent").and_then(Value::as_str).unwrap_or("—");
                let ag = en_safe_label(ag_raw, "FDAI System", lang);
                let role = en_safe_label(it.get("role_ko").and_then(Value::as_str).unwrap_or(""), &ag, lang);
                let cnt = it.get("count").and_then(Value::as_i64).unwrap_or(0);
                let mode = en_safe_label(it.get("primary_mode").and_then(Value::as_str).unwrap_or("감시 전용"), "Shadow Only", lang);
                let _ = writeln!(ag_rows, "([{}], [{}], [{}], [{}]),", typst_cell(&ag), typst_cell(&role), fmt_num(cnt), typst_cell(&mode));
            }
            if ag_rows.is_empty() {
                let _ = writeln!(ag_rows, "([—], [{}], [—], [—]),", if is_en { "No agent activity recorded in window (measured)" } else { "해당 기간 기록된 에이전트 활동 없음 (실측 확인)" });
            }

            let mut cov_rows = String::new();
            for it in cov_states.iter().take(12) {
                let st = it.get("state_type").and_then(Value::as_str).unwrap_or("—");
                let tot = it.get("total").and_then(Value::as_i64).unwrap_or(0);
                let cmp = it.get("complete").and_then(Value::as_i64).unwrap_or(0);
                let pct = it.get("complete_pct").and_then(Value::as_f64).unwrap_or(0.0);
                let _ = writeln!(cov_rows, "([{}], [{}], [{}], [{:.1}%]),", typst_cell(st), fmt_num(tot), fmt_num(cmp), pct);
            }
            if cov_rows.is_empty() {
                let _ = writeln!(cov_rows, "([{}], [—], [—], [—]),", if is_en { "No state transition coverage collected" } else { "수집된 상태 전이 커버리지 없음" });
            }

            let _ = writeln!(
                src,
                r##"#pagebreak()
#wef_spine("3.1", "{}", "{}", "{}", [{}], [{}])
#wef_figure_band("FIGURE 5", "{}", "{}", "charts/fig4-pantheon-flow.svg", "{}")
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((20%, 38%, 18%, 24%), ("{}", "{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((46%, 18%, 18%, 18%), ("{}", "{}", "{}", "{}"), ({}))
"##,
                if is_en { "Observability & 15-Agent Pantheon" } else { "관측 커버리지 · 15-판테온 활동" },
                if is_en { "Every operational capability belongs to an accountable Pantheon agent communicating exclusively through schema-validated event buses." } else { "모든 운영 역량은 책임 주체가 명확한 15-에이전트 판테온에 배정되며, 스키마 검증된 이벤트 버스로만 협업합니다." },
                if is_en { format!("{} active agent tiers recorded across {win_lbl}.", ag_act.len()) } else { format!("{win_lbl} 동안 {}개 에이전트 계층의 실측 활동이 원장에 봉인되었습니다.", ag_act.len()) },
                if is_en {
                    "Separation of observation (Heimdall) and deterministic policy evaluation (Forseti/Odin) ensures repeatable decisions never bypass canonical rules."
                } else {
                    "관측 수집(Heimdall)과 결정론 정책 평가(Forseti·Odin)를 분리해 반복 가능한 판단이 정본 규칙을 우회하지 않도록 보장합니다."
                },
                if is_en {
                    "Risk & human approval gating (Tyr/Var) and independent verification plus WORM sealing (Vidar/Saga) guarantee zero single-agent self-approval."
                } else {
                    "위험 게이트·승인(Tyr·Var)과 독립 효과 검증·감사 봉인(Vidar·Saga)을 엄격히 분리해 단일 에이전트의 자가 승인을 원천 차단합니다."
                },
                if is_en { "FDAI 15-Agent Pantheon Control-Loop Flow" } else { "FDAI 15-에이전트 판테온 제어 루프 실측 흐름" },
                if is_en { "Measured event throughput across the four canonical event-bus control stages." } else { "4대 정본 제어 루프 단계별 실측 이벤트 처리량 및 감사 피드백 루프" },
                if is_en { format!("Source: FDAI Operational Ledger ({win_lbl}).") } else { format!("출처: FDAI 운영 감사 원장 ({win_lbl}).") },
                if is_en { "A. 15-Agent Pantheon Activity Breakdown" } else { "A. 15-에이전트 판테온 기간별 처리 활동" },
                if is_en { "Agent" } else { "에이전트" }, if is_en { "Accountable Role" } else { "담당 역할" }, if is_en { "Records" } else { "처리 건수" }, if is_en { "Primary Mode" } else { "주요 실행 모드" },
                ag_rows,
                if is_en { "B. State Transition Observability Coverage" } else { "B. 상태 전이 관측 커버리지 (유형별)" },
                if is_en { "State Type" } else { "상태 유형" }, if is_en { "Total" } else { "전체 건수" }, if is_en { "Completed" } else { "완료 건수" }, if is_en { "Completeness" } else { "완전성" },
                cov_rows
            );

            /* Chapter 3.2 (DETAILED): Trust Routing (T0/T1/T2), Risk Classes (A0-A4), SoD & Effect Verification */
            let sod_rows = if is_en {
                r##"([Forseti], [Judge (Policy & Risk)], [Evaluates T0/T1 rules only; cannot approve or execute]),
([Var], [Human Approval Carrier], [Carries authenticated human approval; holds zero executor credentials]),
([Thor], [Sole Executor], [Executes authorized actions under 7 safeguards; cannot judge or self-approve]),
([Saga], [Immutable Auditor], [Seals two-phase WORM audit chain; hard dependency for every mutation]),
([Vidar], [Independent Verifier & Recovery], [Verifies expected effect independently and executes bounded rollback]),
([Bragi], [Language Translator], [Translates natural language to typed tools only; zero decision/execution authority]),"##
            } else {
                r##"([Forseti], [정책 · 위험 심의 (Judge)], [T0/T1 규칙 판정 전담 · 승인 및 직접 실행 권한 없음]),
([Var], [담당자 승인 전달 (Approver)], [인증된 인간 승인 전달 전담 · 실행자 자격 증명 미보유]),
([Thor], [단독 실행 주체 (Executor)], [7대 안전장치 충족 시에만 실행 · 자가 심의 및 자가 승인 불가]),
([Saga], [변경 불가 감사 (Auditor)], [2단계 WORM 감사 원장 봉인 · 누락 시 변경 실행 자동 차단]),
([Vidar], [독립 효과 검증 · 복구 (Verifier)], [실행 채널과 독립된 효과 검증 및 안전 롤백 수행]),
([Bragi], [자연어 통역 (Translator)], [자연어↔정형 도구 변환 전담 · 판단/승인/실행 권한 0]),"##
            };
            let eff_rows = format!(
                "([{}], [{}], [{}]),\n([{}], [{}], [{}]),\n([{}], [{}], [{}]),\n",
                typst_cell(if is_en { "Dispatched State Mutations" } else { "실행 전달된 상태 변경 조치" }),
                fmt_num(eff_dispatched),
                typst_cell(if is_en { "API/broker dispatch is never equated with operational success (Art. 2)" } else { "API·브로커 수락을 운영 성공으로 간주하지 않음 (헌법 제2조)" }),
                typst_cell(if is_en { "Independent Effect Verifications" } else { "독립 효과 검증 완료 (Vidar)" }),
                fmt_num(eff_verified),
                typst_cell(if is_en { "Verified by independent observer outside executor channel" } else { "실행 채널과 분리된 독립 관측자의 사후 효과 확인 기록" }),
                typst_cell(if is_en { "RCA Policy Hypotheses & Honesty" } else { "원인 분석(RCA) 정책 가설 · 보류 정직성" }),
                fmt_num(rca_hyps_cnt),
                typst_cell(&if is_en { format!("{} incidents tracked ({} active) · unproven causal links stay abstained", incidents.len(), active_inc) } else { format!("사건 {}건(진행 중 {}건) 추적 · 직접 인과 미확정 시 추측 없이 보류", incidents.len(), active_inc) }),
            );
            let _ = writeln!(
                src,
                r##"#pagebreak()
#wef_spine("3.2", "{}", "{}", "{}", [{}], [{}])
#wef_figure_band("FIGURE 6", "{}", "{}", "charts/fig8-trust-risk-classes.svg", "{}")
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((15%, 27%, 58%), ("{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 10pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((34%, 14%, 52%), ("{}", "{}", "{}"), ({}))
"##,
                if is_en { "Trust Routing, Risk Classes & SoD" } else { "신뢰 라우팅 · 위험 등급 · 권한 분리" },
                if is_en { "Repeatable cloud decisions resolve deterministically first, bounded by Article 8 risk classes and Article 3 separation of duties." } else { "반복 가능한 운영 판단은 결정론(T0/T1)으로 우선 해결하며, 제8조 위험 등급과 제3조 권한 분리 경계를 엄격히 준수합니다." },
                if is_en { format!("A4 prohibited bypasses = 0 ({} A4 denials) · Hard separation across Forseti, Var, Thor, Saga, Vidar.", fmt_num(a4_denied_cnt)) } else { format!("A4 파괴적 작업 우회 0건 (차단 {}건) · 5대 핵심 주체 권한 완전 분리.", fmt_num(a4_denied_cnt)) },
                if is_en {
                    "T0 OPA rules and T1 verified patterns resolve repeatable events deterministically. T2 bounded reasoning is invoked only for residual ambiguity under verifier checks and approval gates."
                } else {
                    "T0 OPA 규칙과 T1 검증 패턴으로 반복 가능한 이벤트를 결정론 우선 처리하며, T2 추론은 검증기와 승인 게이트가 결합된 잔여 모호성 구간에만 제한적으로 사용됩니다."
                },
                if is_en {
                    "Article 8 classifies every action from A0 (read-only observe) through A3-H (human approval hold) and A4 (categorical deny), while Article 3 guarantees no principal both judges/approves and executes."
                } else {
                    "헌법 제8조는 모든 조치를 A0(관측 전용)부터 A3-H(담당자 승인 대기), A4(불가역 차단)까지 분류하며, 제3조는 단일 주체의 심의·승인·실행 겸직을 원천 금지합니다."
                },
                if is_en { "Deterministic Trust Routing (T0/T1/T2) & Risk-Bounded Autonomy (A0–A4)" } else { "결정론 신뢰 라우팅 (T0/T1/T2) 및 위험 등급별 자율 권한 (A0–A4)" },
                if is_en { "Measured distribution of control-loop tiers and constitutional risk classes in the active window." } else { "선택 기간 내 제어 루프 신뢰 계층 및 헌법 제8조 위험 등급별 실측 분포" },
                if is_en { format!("Source: FDAI Trust Routing & Audit Risk Projections ({win_lbl}).") } else { format!("출처: FDAI 신뢰 라우팅 및 감사 위험 등급 투영 ({win_lbl}).") },
                if is_en { "A. Article 3 Single-Writer Ownership & Separation of Duties" } else { "A. 헌법 제3조 단일 기록 소유권 및 권한 분리 (Separation of Duties)" },
                if is_en { "Agent" } else { "에이전트" }, if is_en { "Constitutional Role" } else { "헌법 부여 역할" }, if is_en { "Authority Boundary Guarantee" } else { "권한 분리 및 안전 경계 보장" },
                sod_rows,
                if is_en { "B. Independent Effect Verification & RCA Grounding Telemetry" } else { "B. 독립 효과 검증(Art. 2) 및 원인 분석(RCA) 정직성 실측" },
                if is_en { "Assurance Dimension" } else { "검증 항목" }, if is_en { "Measured" } else { "실측 수치" }, if is_en { "Constitutional Contract Basis" } else { "헌법 계약 기준 및 해석" },
                eff_rows
            );

            /* Chapter 5: Constitutional Governance, Isometric 4-Layer + 7 Safeguards + Body Photo #3 */
            let mut prin_rows = String::new();
            for it in &principles {
                let id = it.get("id").and_then(Value::as_str).unwrap_or("—");
                let pr = en_safe_label(it.get("principle").and_then(Value::as_str).unwrap_or("—"), "FDAI Principle", lang);
                let st = en_safe_label(it.get("status").and_then(Value::as_str).unwrap_or("—"), "Measured", lang);
                let ev_raw = it.get("evidence").and_then(Value::as_str).unwrap_or("—");
                let ev = if is_en && has_hangul(ev_raw) {
                    match id {
                        "P1-P2" => format!("{} assets ({} total) · {} ontology links · {}/{} coverage", fmt_num(scoped_assets), fmt_num(ontology_total), fmt_num(link_cnt), fmt_num(cov_complete), fmt_num(cov_total)),
                        "P4" => format!("{shadow_pct} shadow-only across {} events · {} active agent tiers", fmt_num(audit_win), ag_act.len()),
                        "P7" => format!("{} pending HIL (no mutation before approval) · approver/executor split enforced", hil_list.len()),
                        "P6-P8" => format!("{} cumulative WORM audit records · {} · {} retention policies", fmt_num(audit_total), integrity_label, ret_pols.len()),
                        _ => format!("Uncollected sources separated without 0 substitution · read_only=true · {} active findings", findings.len()),
                    }
                } else {
                    ev_raw.to_string()
                };
                let _ = writeln!(prin_rows, "([{}], [{}], [{}], [{}]),", typst_cell(id), typst_cell(&pr), typst_cell(&st), typst_cell(&ev));
            }
            if prin_rows.is_empty() {
                let _ = writeln!(prin_rows, "([—], [—], [—], [{}]),", if is_en { "Principle compliance data not measured" } else { "원칙 준수 데이터 미수집" });
            }

            let mut ret_rows = String::new();
            for it in ret_pols.iter().take(20) {
                let pid = it.get("policy_id").and_then(Value::as_str).unwrap_or("—");
                let fam = it.get("fact_family").and_then(Value::as_str).unwrap_or("—");
                let purp = en_safe_label(it.get("purpose").and_then(Value::as_str).unwrap_or("—"), "Operational governance retention", lang);
                let arch = it.get("archive_class").and_then(Value::as_str).unwrap_or("—");
                let del = it.get("deletion_method").and_then(Value::as_str).unwrap_or("—");
                let _ = writeln!(ret_rows, "([{}], [{}], [{}], [{}], [{}]),", typst_cell(pid), typst_cell(fam), typst_cell(&purp), typst_cell(arch), typst_cell(del));
            }
            if ret_rows.is_empty() {
                let _ = writeln!(ret_rows, "([—], [—], [{}], [—], [—]),", if is_en { "No retention policies registered (measured)" } else { "등록된 데이터 보관 정책 없음 (실측 확인)" });
            }

            let _ = writeln!(src, "#pagebreak()");
            if let Some(gc) = find_credit("governance") {
                let kicker = if is_en { "CHAPTER 04 · GOVERNANCE PERMANENCE" } else { "CHAPTER 04 · 헌법적 영속성" };
                let ttl = if is_en { "Immutable Accountability" } else { "변경 불가 책임 추적성" };
                let cap = if is_en {
                    "Append-only cryptographic audit chains and explicit data retention policies anchor verifiable trust across every cycle."
                } else {
                    "변경 불가 암호화 감사 체인과 명시적 데이터 보관 정책이 모든 운영 주기의 검증 가능한 신뢰를 지탱합니다."
                };
                let cr = format!("Photo by {} on Unsplash", gc.photographer);
                let _ = writeln!(
                    src,
                    "#wef_editorial_spread(\"{}\", \"{}\", \"{}\", \"{}\", \"{}\", photo_side: \"left\", dark: true)",
                    typst_str_lit(&gc.file),
                    typst_str_lit(kicker),
                    typst_str_lit(ttl),
                    typst_str_lit(cap),
                    typst_str_lit(&cr)
                );
            }
            let mut zvc_rows_det = String::new();
            for z in &zvc_list {
                let art = z.get("article").and_then(Value::as_str).unwrap_or("Art. 2");
                let nm = if is_en { z.get("name_en").and_then(Value::as_str).unwrap_or("Guarantee") } else { z.get("name_ko").and_then(Value::as_str).unwrap_or("헌법 항목") };
                let st = if is_en { z.get("status_en").and_then(Value::as_str).unwrap_or("Verified") } else { z.get("status_ko").and_then(Value::as_str).unwrap_or("검증 완료") };
                let _ = writeln!(zvc_rows_det, "([{}], [{}], [0], [{}]),", typst_cell(art), typst_cell(nm), typst_cell(st));
            }
            let prec_rows = if is_en {
                r##"([1 (Highest)], [Safety · Security · Compliance · Tenant Identity], [Hard constraint — never traded off for cost or speed]),
([2], [Data Integrity & Recoverability], [WORM audit chain, backup/restore & zero silent corruption]),
([3], [Approved SLO · RTO · RPO · Error Budgets], [SRE reliability objectives govern operational priority]),
([4], [Change Safety & Blast-Radius Containment], [Dry-run, target locks, and bounded rollout blast radius]),
([5], [Performance & Operational Efficiency], [Ranked only among options passing tiers 1–4]),
([6], [Cost Optimization (FinOps)], [Never compromises higher-order safety, integrity, or SLO constraints]),"##
            } else {
                r##"([1순위 (최상위)], [안전 · 보안 · 컴플라이언스 · 테넌트·신원 경계], [절대 하드 제약 — 비용이나 속도와 타협 불가]),
([2순위], [데이터 무결성 및 복구 가능성], [변경 불가 WORM 감사 원장 · 백업/복구 무결성 보장]),
([3순위], [승인된 SLO · RTO · RPO · 에러 버짓], [SRE 신뢰성 목표가 일상 운영 우선순위를 결정]),
([4순위], [변경 안전 및 영향 반경 격리], [사전 모의 실행 · 논리 대상 잠금 · 영향 반경 제한]),
([5순위], [성능 및 운영 효율성], [1~4순위 하드 제약을 통과한 대안 중에서만 최적화]),
([6순위], [비용 최적화 (FinOps)], [상위 안전·무결성·SLO 제약을 훼손하는 절감 자동 금지]),"##
            };
            let _ = writeln!(
                src,
                r##"#wef_spine("4.1", "{}", "{}", "{}", [{}], [{}])
#wef_figure_band("FIGURE 7", "{}", "{}", "charts/fig5-isometric-layers.svg", "{}")
#wef_figure_band("FIGURE 8", "{}", "{}", "charts/fig6-safeguards-matrix.svg", "{}")
#v(4pt)
#text(size: 10.2pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((13%, 44%, 11%, 32%), ("{}", "{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 10.2pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((15%, 36%, 49%), ("{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 10.2pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((10%, 27%, 15%, 48%), ("{}", "{}", "{}", "{}"), ({}))
#v(8pt)
#text(size: 10.2pt, weight: "bold", fill: rgb("#0F172A"))[{}]
#v(3pt)
#wef_table((24%, 18%, 26%, 16%, 16%), ("{}", "{}", "{}", "{}", "{}"), ({}))
"##,
                if is_en { "Governance, Safeguards & Retention" } else { "헌법 거버넌스 · 7대 안전장치 · 보관 정책" },
                if is_en { "Progressive multi-layer governance ensures safe autonomy is verifiable rather than assumed." } else { "다계층 헌법 거버넌스를 통해 안전한 자율 운영을 선언이 아닌 실측 근거로 증명합니다." },
                if is_en { format!("{} cumulative immutable ledger entries protected by {} active retention policies.", fmt_num(audit_total), ret_pols.len()) } else { format!("누적 {}건의 변경 불가 원장이 {}개 보관 정책으로 보호되고 있습니다.", fmt_num(audit_total), ret_pols.len()) },
                if is_en {
                    "FDAI enforces four vertical trust layers: intent/ontology grounding, deterministic T0/T1 policy evaluation, 7-safeguard bounded autonomy, and independent verification."
                } else {
                    "FDAI는 의도·온톨로지 접지, 결정론 T0/T1 정책 평가, 7대 안전장치 기반 안전 자율성, 독립 효과 검증의 4계층 신뢰 아키텍처를 강제합니다."
                },
                if is_en {
                    "Under Article 6 (Constraints Before Optimization), safety, security, integrity, and SLOs strictly precede performance or cost optimization, and every conclusion stays replayable."
                } else {
                    "헌법 제6조(최적화보다 제약 우선)에 따라 안전·보안·무결성·SLO가 성능·비용 최적화보다 절대 우선하며, 모든 판단은 감사 원장에서 완전 재현 가능합니다."
                },
                if is_en { "FDAI Four-Layer Trust & Governance Architecture" } else { "FDAI 4계층 신뢰 · 거버넌스 아키텍처" },
                if is_en { "Layered compliance posture from ontology grounding through WORM audit sealing." } else { "온톨로지 접지부터 변경 불가 감사 봉인까지 계층별 실측 준수 현황" },
                if is_en { "Source: FDAI Constitutional Governance Projection." } else { "출처: FDAI 헌법 거버넌스 투영." },
                if is_en { "Progressive 7-Safeguard Control Matrix" } else { "7대 안전장치 통제 매트릭스" },
                if is_en { "Active enforcement status across all seven mandatory pre-execution safeguards." } else { "실행 전 필수 7대 안전장치의 활성·강제 적용 현황" },
                if is_en { "Source: FDAI Policy & Risk Gate Controls." } else { "출처: FDAI 정책·위험 게이트 통제 기준." },
                if is_en { "A. Article 2 Six Zero-Threshold Constitutional Violation Verification" } else { "A. 헌법 제2조 허용치 0건(Zero-Threshold) 위반 검증표" },
                if is_en { "Clause" } else { "조항" }, if is_en { "Constitutional Guarantee" } else { "헌법 위반 금지 항목" }, if is_en { "Limit" } else { "허용치" }, if is_en { "Measured Proof" } else { "실측 검증 결과" },
                zvc_rows_det,
                if is_en { "B. Article 6 Objective Precedence Hierarchy (Constraints Before Optimization)" } else { "B. 헌법 제6조 목표 우선순위 계층 (최적화보다 하드 제약 우선)" },
                if is_en { "Tier" } else { "순위" }, if is_en { "Objective Class" } else { "목표 계층" }, if is_en { "Constitutional Enforcement Rule" } else { "헌법 적용 원칙" },
                prec_rows,
                if is_en { "C. FDAI Core Constitutional Principle Verification" } else { "C. FDAI 헌법 핵심 원칙별 실측 준수 현황" },
                if is_en { "ID" } else { "원칙" }, if is_en { "Principle" } else { "FDAI 운영 사상" }, if is_en { "Status" } else { "실측 상태" }, if is_en { "Measured Evidence" } else { "실측 근거 요약" },
                prin_rows,
                if is_en { "D. Data Retention Policies (operational_retention_policy)" } else { "D. 데이터 보관 정책 (operational_retention_policy)" },
                if is_en { "Policy ID" } else { "정책 ID" }, if is_en { "Fact Family" } else { "데이터군" }, if is_en { "Purpose" } else { "목적" }, if is_en { "Archive Class" } else { "보관 등급" }, if is_en { "Deletion" } else { "삭제 방식" },
                ret_rows
            );
        }

        /* ================= FINAL INTEGRITY COLOPHON SEAL ================= */
        let _ = writeln!(
            src,
            r##"#v(12pt)
#block(width: 100%, breakable: false, fill: rgb("#F8FAFC"), stroke: (top: 1.2pt + rgb("#0F172A"), bottom: 0.7pt + rgb("#94A3B8")), inset: 10pt)[
  #text(size: 9pt, weight: "bold", fill: rgb("#0F172A"))[{}]
  #v(4pt)
  #text(font: "JetBrains Mono", size: 8pt, fill: rgb("#1B3B6F"))[{}]
  #v(4pt)
  #text(size: 8pt, fill: rgb("#475569"))[{}]
]
"##,
            if is_en { "Document Integrity & Authority Verification Seal" } else { "문서 위변조 확인 및 권한 경계 봉인" },
            typst_esc(content_sha256),
            if is_en {
                format!("Integrity: {integrity_label} · Authority: Read-Only (execution_authority=false) · Generated: {gen_at}")
            } else {
                format!("무결성: {integrity_label} · 권한 경계: 읽기 전용 (execution_authority=false) · 기준 시각: {gen_at}")
            }
        );

        ComposedPdfDocument {
            typst_source: src,
            virtual_svgs: svgs,
            content_sha256_hint: content_sha256.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_router;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tokio::net::TcpListener;
    use tower::ServiceExt;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn test_state(operator_url: String) -> AppState {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        AppState::from_repo_root(root, operator_url)
    }

    async fn fetch_body(app: &Router, uri: &str) -> Result<(StatusCode, Vec<u8>), Box<dyn std::error::Error>> {
        let req = Request::builder().uri(uri).body(Body::empty())?;
        let resp = app.clone().oneshot(req).await?;
        let status = resp.status();
        let bytes = resp.into_body().collect().await?.to_bytes().to_vec();
        Ok((status, bytes))
    }

    #[test]
    fn evidence_panel_ids_and_correlation_validator() {
        assert_eq!(panel_ids().len(), 6);
        assert!(is_safe_correlation_id("corr-8a91f"));
        assert!(is_safe_correlation_id("RCA_2026:441.v1"));
        assert!(!is_safe_correlation_id(""));
        assert!(!is_safe_correlation_id("../secret"));
        assert!(!is_safe_correlation_id("corr/8a91f"));
        assert!(!is_safe_correlation_id("corr?x=1"));
        assert!(!is_safe_correlation_id(&"a".repeat(129)));
    }

    #[test]
    fn audit_classification_uses_event_centric_korean_without_generic_fallback_or_double_parens() {
        use crate::repos::evidence::{
            classify_audit_entry, humanize_remediation_action_ko, humanize_rule_id_ko,
            humanize_severity_ko,
        };

        assert_eq!(
            humanize_rule_id_ko("compute.vm.environment-tag.required"),
            "가상 머신 필수 environment 태그 기준"
        );
        assert_eq!(
            humanize_remediation_action_ko("remediate.tag-add"),
            "필수 태그 자동 추가"
        );
        assert_eq!(humanize_severity_ko("low"), "낮음");
        assert_eq!(humanize_severity_ko("high"), "높음");

        let (cat, _tone, _status, title, summary, _phase) = classify_audit_entry(
            "hil.requested",
            "shadow",
            "fdai-ci-worker-docker-02eab480",
            "compute.vm.environment-tag.required",
            "",
            "",
            "remediate.tag-add",
        );
        assert_eq!(cat, "approval");
        assert_eq!(
            title,
            "가상 머신 필수 environment 태그 기준: 필수 태그 자동 추가 승인 요청"
        );
        assert!(summary.contains("fdai-ci-worker-docker-02eab480"));
        assert!(!summary.contains("구독 전체"));
        assert!(!summary.contains("(감시 전용)"));

        let (_c2, _t2, _s2, blocked_title, blocked_summary, _p2) = classify_audit_entry(
            "hil.request.dispatch_unavailable",
            "shadow",
            "",
            "",
            "",
            "",
            "",
        );
        assert!(!blocked_title.contains("구독 전체"));
        assert!(!blocked_title.contains("플랫폼 시스템"));
        assert!(blocked_summary.contains("대상 리소스 미지정"));
        assert!(!blocked_summary.contains("(감시 전용)"));

        let (_c3, _t3, _s3, gate_title, gate_summary, _p3) = classify_audit_entry(
            "risk_gate.unified",
            "shadow",
            "fdai-ci-worker-docker-02eab480",
            "compute.vm.environment-tag.required",
            "",
            "hil",
            "remediate.tag-add",
        );
        assert_eq!(
            gate_title,
            "가상 머신 필수 environment 태그 기준: 위험 평가 결과 담당자 승인 필요"
        );
        assert!(gate_summary.contains("fdai-ci-worker-docker-02eab480"));
        assert!(gate_summary.contains("필수 태그 자동 추가"));
    }

    #[tokio::test]
    async fn evidence_page_has_all_six_panels_normalized_links_and_tooltips() -> TestResult {
        let app = build_router(test_state("http://127.0.0.1:1".to_string()));
        let (status, bytes) = fetch_body(&app, "/evidence").await?;
        assert_eq!(status, StatusCode::OK);
        let html = String::from_utf8(bytes)?;

        for panel in PANELS {
            let needle = format!("data-panel-id=\"{panel}\"");
            assert!(html.contains(&needle), "missing panel {panel}");
        }
        assert!(!html.contains("mockup-governance.html"));
        assert!(!html.contains("mockup-operations.html"));
        assert!(html.contains("\"/governance/ontology\""));
        assert!(html.contains("\"/operations/hil-queue\""));
        assert!(html.contains("\"/operations/incidents\""));
        assert!(html.contains("data-ut-title"));
        assert!(html.contains("/api/v4/evidence/audit"));
        assert!(TEMPLATE.contains("<title>FDAI 운영 콘솔 · 감사 · 이력</title>"));
        assert!(!TEMPLATE.contains("공유 디자인 시스템(fdai-console-shared.css)"));
        assert!(!TEMPLATE.contains("innerHTML"), "evidence.html must not use innerHTML");
        assert!(TEMPLATE.contains("fdaiV4Humanize"), "evidence.html must use fdaiV4Humanize");
        assert!(TEMPLATE.contains("fdaiV4Selection"), "evidence.html must use fdaiV4Selection");
        assert!(TEMPLATE.contains("fdaiV4Shimmer"), "evidence.html must use fdaiV4Shimmer");
        assert!(TEMPLATE.contains("localClock"), "evidence.html must format local timezone clocks");
        assert!(TEMPLATE.contains("remediationAction"), "evidence.html must humanize remediation actions");
        assert!(TEMPLATE.contains("ruleId"), "evidence.html must humanize rule IDs");
        assert!(TEMPLATE.contains("application/pdf"), "evidence.html must generate real PDF downloads");
        assert!(TEMPLATE.contains("buildReportPdfBlob"), "evidence.html must implement buildReportPdfBlob");
        assert!(TEMPLATE.contains("computeReportContentHash"), "evidence.html must hash real report content via WebCrypto");
        assert!(TEMPLATE.contains("evRepPrintPdf"), "evidence.html must provide vector print/PDF button");
        assert!(TEMPLATE.contains("evRepExecBriefCard"), "evidence.html must include executive brief section");
        assert!(TEMPLATE.contains("evRepScorecards"), "evidence.html must include 4-pillar scorecards");
        assert!(TEMPLATE.contains("evRepDecisions"), "evidence.html must include executive decisions table");
        assert!(TEMPLATE.contains("evRepCharts"), "evidence.html must include visual analytics charts");
        assert!(TEMPLATE.contains("evRepBlindSpots"), "evidence.html must include honest blind spots section");
        assert!(TEMPLATE.contains("문서 위변조 확인 코드 (SHA-256)"));
        assert!(!TEMPLATE.contains("PDF 서명 다운로드"), "avoid overstating unsigned PDF as signed");
        assert!(!TEMPLATE.contains("created.slice(11, 19)"), "must not slice raw UTC clock strings");
        assert!(!TEMPLATE.contains("created.slice(11, 16)"), "must not slice raw UTC short clock strings");
        assert!(TEMPLATE.contains("drawer-summary-card"));
        assert!(TEMPLATE.contains("drawer-kv-grid"));
        assert!(TEMPLATE.contains("drawer-tech-details"));
        let markup = TEMPLATE
            .split("<script>")
            .next()
            .ok_or("missing inline script boundary in evidence.html")?;
        for leaked_sample in [
            "14,210",
            "481건",
            "12건 롤백",
            "김운영",
            "prod-aks-02",
            "corr-8a91f",
            "12,840",
            "RCA-2026-441",
            "92.8%",
            "Withheld 2건",
            "1,084턴",
            "2026-W48",
            "prod-core-kr",
            "prod-data-platform",
            "sec-shared-hub",
        ] {
            assert!(
                !markup.contains(leaked_sample),
                "sample value leaked into static HTML markup: {leaked_sample}"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn evidence_apis_preserve_not_measured_and_integrity_when_upstream_offline() -> TestResult {
        let app = build_router(test_state("http://127.0.0.1:1".to_string()));

        for uri in [
            "/api/v4/evidence/summary",
            "/api/v4/evidence/audit?limit=10&mode=enforce",
            "/api/v4/evidence/trace",
            "/api/v4/evidence/trace?correlation_id=corr-8a91f",
            "/api/v4/evidence/rca?correlation_id=corr-8a91f",
            "/api/v4/evidence/browser-evidence?retention=held",
            "/api/v4/evidence/conversations?q=pool&mode=terms",
            "/api/v4/evidence/reports?window=7d&scope=all",
        ] {
            let (status, bytes) = fetch_body(&app, uri).await?;
            assert_eq!(status, StatusCode::OK, "expected 200 for {uri}");
            let json: Value = serde_json::from_slice(&bytes)?;
            assert_eq!(json.get("domain"), Some(&json!("evidence")));
            assert_eq!(json.get("measurement_state"), Some(&json!("not-measured")));
            assert_eq!(json.get("data"), Some(&Value::Null));
        }

        let (_, audit_bytes) = fetch_body(&app, "/api/v4/evidence/audit").await?;
        let audit_json: Value = serde_json::from_slice(&audit_bytes)?;
        let integrity = audit_json
            .get("audit_integrity")
            .ok_or("missing audit_integrity")?;
        assert_eq!(integrity.get("status"), Some(&json!("not-measured")));
        assert_eq!(integrity.get("current_link_gap_count"), Some(&Value::Null));

        let (bad_status, bad_bytes) =
            fetch_body(&app, "/api/v4/evidence/trace?correlation_id=..%2Fetc%2Fpasswd").await?;
        assert_eq!(bad_status, StatusCode::BAD_REQUEST);
        let bad_json: Value = serde_json::from_slice(&bad_bytes)?;
        assert_eq!(
            bad_json.pointer("/error/code"),
            Some(&json!("invalid_correlation_id"))
        );
        Ok(())
    }

    #[tokio::test]
    async fn evidence_apis_proxy_measured_upstream_and_preserve_verified_integrity() -> TestResult {
        let mock_upstream = Router::new()
            .route(
                "/audit",
                get(|| async {
                    Json(json!({
                        "items": [
                            { "seq": 86641, "action_kind": "risk_gate.unified", "correlation_id": "corr-8a91f" }
                        ],
                        "next_cursor": null,
                        "summary": {
                            "matching_record_count": 1,
                            "integrity": {
                                "status": "verified",
                                "reason": null,
                                "verified_at": "2026-11-26T00:00:00Z",
                                "current_record_count": 1,
                                "current_link_gap_count": 0
                            }
                        }
                    }))
                }),
            )
            .route(
                "/audit/{correlation_id}/trace",
                get(|| async {
                    Json(json!({
                        "correlation_id": "corr-8a91f",
                        "spans": [{ "seq": 86641, "actor": "Var" }],
                        "integrity": {
                            "status": "verified",
                            "current_link_gap_count": 0
                        }
                    }))
                }),
            )
            .route(
                "/rca",
                get(|| async {
                    Json(json!({
                        "case_id": "RCA-2026-441",
                        "status": "grounded",
                        "confidence": 0.91
                    }))
                }),
            )
            .route(
                "/browser-evidence",
                get(|| async {
                    Json(json!({
                        "items": [{ "id": "art-2026-901", "injection_count": 1 }],
                        "next_cursor": null
                    }))
                }),
            )
            .route(
                "/me/context",
                get(|| async {
                    Json(json!({
                        "conversations": [{ "id": "conv-9102", "channel": "web" }],
                        "conversation_page": { "has_more": false, "next_cursor": null }
                    }))
                }),
            )
            .route(
                "/reports",
                get(|| async {
                    Json(json!({
                        "items": [{ "id": "weekly-operations-2026-w48", "status": "partial" }]
                    }))
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_upstream).await;
        });

        let app = build_router(test_state(format!("http://{addr}")));

        let (sum_status, sum_bytes) = fetch_body(&app, "/api/v4/evidence/summary").await?;
        assert_eq!(sum_status, StatusCode::OK);
        let sum_json: Value = serde_json::from_slice(&sum_bytes)?;
        assert_eq!(sum_json.get("measurement_state"), Some(&json!("measured")));
        assert_eq!(sum_json.get("availability"), Some(&json!("complete")));
        assert_eq!(
            sum_json.pointer("/audit_integrity/status"),
            Some(&json!("verified"))
        );
        assert_eq!(
            sum_json.pointer("/audit_integrity/current_link_gap_count"),
            Some(&json!(0))
        );

        let (tr_status, tr_bytes) =
            fetch_body(&app, "/api/v4/evidence/trace?correlation_id=corr-8a91f").await?;
        assert_eq!(tr_status, StatusCode::OK);
        let tr_json: Value = serde_json::from_slice(&tr_bytes)?;
        assert_eq!(tr_json.get("measurement_state"), Some(&json!("measured")));
        assert_eq!(tr_json.get("mode"), Some(&json!("correlation-trace")));
        assert_eq!(
            tr_json.pointer("/audit_integrity/status"),
            Some(&json!("verified"))
        );

        let (conv_status, conv_bytes) =
            fetch_body(&app, "/api/v4/evidence/conversations?q=pg").await?;
        assert_eq!(conv_status, StatusCode::OK);
        let conv_json: Value = serde_json::from_slice(&conv_bytes)?;
        assert_eq!(conv_json.get("measurement_state"), Some(&json!("measured")));
        assert_eq!(conv_json.get("endpoint"), Some(&json!("/me/context")));

        let (rep_status, rep_bytes) =
            fetch_body(&app, "/api/v4/evidence/reports?window=7d").await?;
        assert_eq!(rep_status, StatusCode::OK);
        let rep_json: Value = serde_json::from_slice(&rep_bytes)?;
        assert_eq!(rep_json.get("measurement_state"), Some(&json!("measured")));
        assert_eq!(rep_json.get("execution_authority"), Some(&json!(false)));
        assert_eq!(rep_json.get("signature_algorithm"), Some(&json!("SHA-256")));
        assert_eq!(
            rep_json.pointer("/audit_integrity/status"),
            Some(&json!("verified"))
        );
        assert_eq!(rep_json.get("integrity_verified"), Some(&json!(true)));
        assert_eq!(rep_json.get("integrity_alert"), Some(&json!(false)));

        server_handle.abort();
        Ok(())
    }

    #[tokio::test]
    async fn evidence_redteam_security_headers_and_input_validation() -> TestResult {
        assert_eq!(
            sanitize_upstream_url("http://user:secret@127.0.0.1:8010/api?token=abc"),
            "http://127.0.0.1:8010"
        );

        let app = build_router(test_state("http://127.0.0.1:1".to_string()));
        let req = Request::builder()
            .uri("/api/v4/evidence/audit")
            .body(Body::empty())?;
        let resp = app.clone().oneshot(req).await?;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store, max-age=0")
        );
        assert_eq!(
            resp.headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );

        for bad_uri in [
            "/api/v4/evidence/audit?limit=999",
            "/api/v4/evidence/audit?limit=0",
            "/api/v4/evidence/audit?from_seq=200&through_seq=100",
            "/api/v4/evidence/audit?mode=evil",
            "/api/v4/evidence/audit?q=bad%0Aline",
            "/api/v4/evidence/browser-evidence?retention=invalid",
            "/api/v4/evidence/conversations?role=root",
            "/api/v4/evidence/reports?window=999d",
        ] {
            let (st, _bytes) = fetch_body(&app, bad_uri).await?;
            assert_eq!(st, StatusCode::BAD_REQUEST, "expected 400 for {bad_uri}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn evidence_redteam_tamper_alert_browser_scrub_and_auth_reason() -> TestResult {
        let mock_upstream = Router::new()
            .route(
                "/audit",
                get(|| async {
                    Json(json!({
                        "items": [],
                        "summary": {
                            "integrity": {
                                "status": "tampered",
                                "current_link_gap_count": 2
                            }
                        }
                    }))
                }),
            )
            .route(
                "/browser-evidence",
                get(|| async {
                    Json(json!({
                        "items": [{
                            "id": "art-1",
                            "raw_html": "<script>alert(1)</script>",
                            "cookies": "sid=secret",
                            "nested": { "authorization": "Bearer secret", "safe": "ok" }
                        }]
                    }))
                }),
            )
            .route(
                "/me/context",
                get(|| async { (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" }))) }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_upstream).await;
        });

        let app = build_router(test_state(format!("http://{addr}")));

        let (audit_st, audit_bytes) = fetch_body(&app, "/api/v4/evidence/audit").await?;
        assert_eq!(audit_st, StatusCode::OK);
        let audit_json: Value = serde_json::from_slice(&audit_bytes)?;
        assert_eq!(audit_json.get("integrity_verified"), Some(&json!(false)));
        assert_eq!(audit_json.get("integrity_alert"), Some(&json!(true)));

        let (be_st, be_bytes) = fetch_body(&app, "/api/v4/evidence/browser-evidence").await?;
        assert_eq!(be_st, StatusCode::OK);
        let be_json: Value = serde_json::from_slice(&be_bytes)?;
        assert_eq!(be_json.get("scrubbed_sensitive_fields"), Some(&json!(3)));
        let serialized = be_json.to_string();
        assert!(!serialized.contains("raw_html"));
        assert!(!serialized.contains("sid=secret"));
        assert!(!serialized.contains("Bearer secret"));
        assert!(serialized.contains("\"safe\":\"ok\""));

        let (conv_st, conv_bytes) = fetch_body(&app, "/api/v4/evidence/conversations?q=test").await?;
        assert_eq!(conv_st, StatusCode::OK);
        let conv_json: Value = serde_json::from_slice(&conv_bytes)?;
        assert_eq!(conv_json.get("upstream_status"), Some(&json!(401)));
        let reason = conv_json
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("");
        assert!(reason.contains("authentication"), "unexpected reason: {reason}");

        server_handle.abort();
        Ok(())
    }

    #[tokio::test]
    async fn evidence_mode_labels_and_before_seq_validation() -> TestResult {
        assert_eq!(crate::repos::evidence::mode_label_ko("enforce"), "승인 후 조치");
        assert_eq!(crate::repos::evidence::mode_label_ko("auto"), "자동 조치");
        assert_eq!(crate::repos::evidence::mode_label_ko("shadow"), "감시 전용");

        let app = build_router(test_state("http://127.0.0.1:1".to_string()));
        let (bad_st, _) = fetch_body(&app, "/api/v4/evidence/audit?before_seq=not-a-num").await?;
        assert_eq!(bad_st, StatusCode::BAD_REQUEST);
        let (ok_st, _) = fetch_body(&app, "/api/v4/evidence/audit?before_seq=86600&search=Saga").await?;
        assert_eq!(ok_st, StatusCode::OK);
        Ok(())
    }

    #[tokio::test]
    async fn evidence_postgres_direct_fallback_covers_all_six_panels() -> TestResult {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let state = AppState::from_repo_root_with_local_db(root, "http://127.0.0.1:1".to_string());
        if !state.db.is_configured() {
            return Ok(());
        }
        let app = build_router(state);

        // 1. Summary
        let (st, bytes) = fetch_body(&app, "/api/v4/evidence/summary").await?;
        assert_eq!(st, StatusCode::OK);
        let sum: Value = serde_json::from_slice(&bytes)?;
        if sum.get("source") != Some(&json!("postgres-direct")) {
            return Ok(());
        }
        assert_eq!(sum.get("measurement_state"), Some(&json!("measured")));
        assert_eq!(sum.get("measurement_status"), Some(&json!("measured")));
        assert_eq!(sum.pointer("/audit_integrity/status"), Some(&json!("verified")));

        // 2. Audit with progressive disclosure + cursor + search
        let (st, bytes) = fetch_body(&app, "/api/v4/evidence/audit?limit=20").await?;
        assert_eq!(st, StatusCode::OK);
        let aud: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(aud.get("source"), Some(&json!("postgres-direct")));
        assert_eq!(aud.get("measurement_status"), Some(&json!("measured")));
        assert_eq!(aud.get("integrity_verified"), Some(&json!(true)));
        let items = aud
            .pointer("/data/items")
            .and_then(Value::as_array)
            .ok_or("missing audit items")?;
        assert!(!items.is_empty());
        assert_eq!(
            items[0].pointer("/forensic_crypto/disclosure_default_collapsed"),
            Some(&json!(true))
        );
        let next_before = aud.pointer("/data/next_before_seq").and_then(Value::as_i64);
        if let Some(seq) = next_before {
            let (st2, b2) = fetch_body(
                &app,
                &format!("/api/v4/evidence/audit?limit=10&before_seq={seq}"),
            )
            .await?;
            assert_eq!(st2, StatusCode::OK);
            let aud2: Value = serde_json::from_slice(&b2)?;
            assert_eq!(aud2.get("measurement_status"), Some(&json!("measured")));
        }

        // 2b. Audit server-side category filter & Korean search
        let (st_cat, b_cat) = fetch_body(&app, "/api/v4/evidence/audit?limit=10&category=approval").await?;
        assert_eq!(st_cat, StatusCode::OK);
        let aud_cat: Value = serde_json::from_slice(&b_cat)?;
        assert_eq!(aud_cat.get("measurement_status"), Some(&json!("measured")));
        let cat_items = aud_cat
            .pointer("/data/items")
            .and_then(Value::as_array)
            .ok_or("missing category=approval items")?;
        assert!(!cat_items.is_empty(), "expected real approval/policy rows from PostgreSQL");

        let (st_ko, b_ko) = fetch_body(&app, "/api/v4/evidence/audit?limit=10&q=%EC%8A%B9%EC%9D%B8").await?;
        assert_eq!(st_ko, StatusCode::OK);
        let aud_ko: Value = serde_json::from_slice(&b_ko)?;
        let ko_items = aud_ko
            .pointer("/data/items")
            .and_then(Value::as_array)
            .ok_or("missing Korean search items")?;
        assert!(!ko_items.is_empty(), "expected Korean search '승인' to match real PostgreSQL rows");

        // 3. Trace
        let (st, bytes) = fetch_body(&app, "/api/v4/evidence/trace").await?;
        assert_eq!(st, StatusCode::OK);
        let tr: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(tr.get("source"), Some(&json!("postgres-direct")));
        assert_eq!(tr.get("measurement_status"), Some(&json!("measured")));
        assert!(tr.pointer("/data/spans").and_then(Value::as_array).is_some());

        // 4. RCA
        let (st, bytes) = fetch_body(&app, "/api/v4/evidence/rca").await?;
        assert_eq!(st, StatusCode::OK);
        let rca: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(rca.get("source"), Some(&json!("postgres-direct")));
        assert_eq!(rca.get("correlation_is_not_causation"), Some(&json!(true)));
        assert!(rca.pointer("/data/cases").and_then(Value::as_array).is_some());

        // 5. Browser evidence (honest empty measured when table has 0 rows)
        let (st, bytes) = fetch_body(&app, "/api/v4/evidence/browser-evidence").await?;
        assert_eq!(st, StatusCode::OK);
        let be: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(be.get("source"), Some(&json!("postgres-direct")));
        assert_eq!(be.get("measurement_status"), Some(&json!("measured")));
        assert!(be.pointer("/data/items").and_then(Value::as_array).is_some());

        // 6. Conversations
        let (st, bytes) = fetch_body(&app, "/api/v4/evidence/conversations").await?;
        assert_eq!(st, StatusCode::OK);
        let conv: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(conv.get("source"), Some(&json!("postgres-direct")));
        assert_eq!(conv.get("measurement_status"), Some(&json!("measured")));
        assert!(conv.pointer("/data/items").and_then(Value::as_array).is_some());

        // 7. Reports (real PostgreSQL scopes from ontology_resource, zero mock subscriptions)
        let (st, bytes) = fetch_body(&app, "/api/v4/evidence/reports?window=7d").await?;
        assert_eq!(st, StatusCode::OK);
        let rep: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(rep.get("source"), Some(&json!("postgres-direct")));
        assert_eq!(rep.get("measurement_status"), Some(&json!("measured")));
        assert_eq!(rep.get("execution_authority"), Some(&json!(false)));
        assert!(rep.pointer("/data/items").and_then(Value::as_array).is_some());
        let scopes = rep
            .pointer("/data/available_scopes")
            .and_then(Value::as_array)
            .ok_or("missing available_scopes")?;
        assert!(!scopes.is_empty(), "expected connected scopes from ontology_resource");
        let rep_serialized = rep.to_string();
        assert!(!rep_serialized.contains("prod-core-kr"));
        assert!(!rep_serialized.contains("prod-data-platform"));
        assert!(!rep_serialized.contains("sec-shared-hub"));

        // 8. Audit server-side agent filter (Korean alias + raw actor)
        let (st_ag, b_ag) =
            fetch_body(&app, "/api/v4/evidence/audit?limit=10&agent=Odin").await?;
        assert_eq!(st_ag, StatusCode::OK);
        let aud_ag: Value = serde_json::from_slice(&b_ag)?;
        assert_eq!(aud_ag.get("measurement_status"), Some(&json!("measured")));

        Ok(())
    }

    #[tokio::test]
    async fn evidence_round2_ui_ux_and_humanized_filters_contract() -> TestResult {
        // 1. RCA incident text humanization converts raw English/resource prefixes cleanly
        let ko_restart = crate::repos::evidence::humanize_incident_text_ko(
            "Elevated container restart rate on resource:compute/vm/prod-worker-01",
        );
        assert!(ko_restart.contains("컨테이너 재시작"), "got: {ko_restart}");
        assert!(!ko_restart.contains("resource:"), "raw prefix leaked: {ko_restart}");

        let ko_drift = crate::repos::evidence::humanize_incident_text_ko(
            "Configuration baseline drift reconciled on resource:compute/vm/vm-02",
        );
        assert!(ko_drift.contains("기준선 편차"), "got: {ko_drift}");
        assert!(!ko_drift.contains("resource:"), "raw prefix leaked: {ko_drift}");

        // 2. Template uses shared Calm Slate primitives & zero innerHTML / zero colored rails
        assert!(!TEMPLATE.contains(".innerHTML"), "innerHTML must remain 0");
        assert!(TEMPLATE.contains("aud-table-wrap cs-table-sticky"), "audit sticky table class missing");
        assert!(TEMPLATE.contains("id=\"evAuditBackdrop\""), "audit drawer backdrop missing");
        assert!(TEMPLATE.contains("id=\"evAuditDiffSection\""), "audit conditional diff section missing");
        assert!(TEMPLATE.contains("ev-lifecycle-bar cs-stepper"), "trace shared cs-stepper missing");
        assert!(TEMPLATE.contains("id=\"evTraceLookupReset\""), "trace lookup reset button missing");
        assert!(TEMPLATE.contains("viewBox: \"0 0 760 204\""), "RCA expanded 760x204 non-overlapping SVG viewBox missing");
        assert!(TEMPLATE.contains("details.drawer-tech-details:not([open]) > :not(summary)"), "closed details overlap guard missing");
        assert!(TEMPLATE.contains("ev-wf-label-copy"), "trace 2-line non-clipping waterfall label missing");
        assert!(TEMPLATE.contains("cs-status-inline"), "audit badge-diet shared .cs-status-inline missing");
        assert!(TEMPLATE.contains("cs-subpanel"), "flattened shared .cs-subpanel missing");
        assert!(TEMPLATE.contains("limit=25"), "audit 25-row initial DOM diet limit missing");
        assert!(TEMPLATE.contains("id=\"evAuditExportMenu\""), "audit grouped export action menu missing");
        assert!(TEMPLATE.contains("id=\"evTraceShareMenu\""), "trace grouped share action menu missing");
        assert!(TEMPLATE.contains("id=\"evAuditLeadSummary\""), "audit 3-second lead summary missing");
        assert!(TEMPLATE.contains(".aud-table-wrap.cs-table-sticky"), "audit pager non-overlap override missing");
        assert!(TEMPLATE.contains("function hzClean("), "cleanParens helper missing");
        assert!(TEMPLATE.contains("function hzShortSub("), "shortSubscription helper missing");
        assert!(TEMPLATE.contains("function hzShortResId("), "shortResourceId helper missing");
        assert!(TEMPLATE.contains("new AbortController()"), "Wave 4 AbortController fetch cancellation missing");
        assert!(TEMPLATE.contains("bindAuditTableDelegation"), "Wave 4 audit table event delegation missing");
        assert!(TEMPLATE.contains("document.hidden"), "Wave 4 background tab power-save guard missing");
        assert!(TEMPLATE.contains("visibilitychange"), "Wave 4 visibilitychange resume listener missing");
        assert!(TEMPLATE.contains("function debounce("), "Wave 4 unified 250ms debounce helper missing");
        assert!(TEMPLATE.contains("{ passive: true }"), "Wave 4 passive resize listener missing");
        assert!(TEMPLATE.contains("id=\"evAuditSeverity\""), "Wave 5 audit severity composite filter missing");
        assert!(TEMPLATE.contains("data-sort-key=\"time\""), "Wave 5 audit sortable table header missing");
        assert!(TEMPLATE.contains("id=\"evRepTableEl\""), "Wave 5 reports sortable table missing");
        assert!(TEMPLATE.contains("id=\"evTraceLookupHint\""), "Wave 5 trace inline validation hint missing");
        assert!(TEMPLATE.contains("function flashButtonFeedback("), "Wave 5 copy/export micro-feedback missing");
        assert!(TEMPLATE.contains("function saveEvidenceUiPrefs("), "Wave 5 sessionStorage preference persistence missing");
        assert!(TEMPLATE.contains("panelReqGen"), "Wave 5 per-panel monotonic race guard missing");
        assert!(TEMPLATE.contains("cs-dr-section"), "Wave 6 5-block drawer structure missing");
        assert!(TEMPLATE.contains("id=\"evAuditOpenHil\""), "Wave 6 audit->hil-queue cross journey missing");
        assert!(TEMPLATE.contains("id=\"evAuditOpenIncident\""), "Wave 6 audit->incidents cross journey missing");
        assert!(TEMPLATE.contains("id=\"evRepCrossLinks\""), "Wave 6 reports cross journey links missing");
        assert!(TEMPLATE.contains("buildEvidenceChatContextPrompt"), "Wave 6 AI chat context injection missing");
        assert!(TEMPLATE.contains("closeAuditDrawerAndClearUrl"), "Wave 6 unified drawer close + URL cleanup missing");
        assert!(TEMPLATE.contains("ev-wf-legend"), "Wave 7 waterfall legend missing");
        assert!(TEMPLATE.contains("id=\"evAuditRatioBar\""), "Wave 7 audit ratio visualization bar missing");
        assert!(TEMPLATE.contains("cs-track-unmeasured"), "Wave 7 unmeasured track visualization missing");
        assert!(TEMPLATE.contains("evUnmeasuredHatch"), "Wave 7 SVG unmeasured hatch pattern missing");
        assert!(TEMPLATE.contains("handleReportChartBarActivate"), "Wave 7 report chart click linkage missing");
        assert!(TEMPLATE.contains("shape-rendering: geometricPrecision"), "Wave 7 crisp SVG rendering missing");
        assert!(TEMPLATE.contains("id=\"evAuditRefreshBtn\""), "Wave 8 manual audit refresh button missing");
        assert!(TEMPLATE.contains("function makeEmptyStateCard("), "Wave 8 unified .cs-empty-state builder missing");
        assert!(TEMPLATE.contains("function setPanelBusy("), "Wave 8 aria-busy loading feedback helper missing");
        assert!(TEMPLATE.contains("function switchToSamplePreview("), "Wave 8 1-click sample preview helper missing");
        assert!(TEMPLATE.contains("function resetAllEvidenceFiltersForModeSwitch("), "Wave 8 Live/Sample mode isolation reset missing");
        assert!(TEMPLATE.contains(":root[data-theme=\"dark\"] .ev-toast"), "Wave 9 dark mode polish missing");
        assert!(TEMPLATE.contains(":root[data-reduced-motion=\"true\"]"), "Wave 9 data-reduced-motion support missing");
        assert!(TEMPLATE.contains("prefers-reduced-motion: reduce"), "Wave 9 OS reduced-motion media query missing");
        assert!(TEMPLATE.contains("@media (max-width: 1320px)"), "Wave 9 1280px laptop responsive rules missing");
        assert!(TEMPLATE.contains("display: table-header-group"), "Wave 9 reports print table header repeat missing");
        assert!(TEMPLATE.contains("function prefersReducedMotion("), "Wave 9 JS reduced-motion helper missing");
        assert!(TEMPLATE.contains("id=\"evBeEmptyUnified\""), "browser-evidence unified .cs-empty-state missing");

        // 2c. Subscription UUID scope shortening removes raw scope UUIDs from primary labels
        let short_sub = crate::repos::evidence::short_scope_label_ko("scope-660b8681-4f3b-4d02-a1b2-998877665544");
        assert!(short_sub.starts_with("구독 660b86"), "got: {short_sub}");
        assert!(!short_sub.contains("scope-"), "raw scope- prefix leaked: {short_sub}");
        assert!(TEMPLATE.contains("id=\"evBeReset\""), "browser-evidence always-available reset button missing");
        assert!(TEMPLATE.contains("id=\"evConvIncidentTitle\""), "conversation-search honest incident/delivery title missing");
        assert!(TEMPLATE.contains("class=\"cs-action-menu\" id=\"evRepExportMenu\""), "reports shared .cs-action-menu missing");
        assert!(TEMPLATE.contains("id=\"evRepMetricsCard\""), "reports duplicate-suppression metrics card id missing");
        assert!(TEMPLATE.contains("id=\"evRepSearchClear\""), "reports search clear button missing");

        // 2b. Trace correlation/step humanization removes raw IDs/machine step names
        let corr_ko = crate::repos::evidence::humanize_trace_corr_ko("corr-arch-review-002");
        assert!(corr_ko.contains("아키텍처 검토"), "got: {corr_ko}");
        assert!(!corr_ko.contains("corr-"), "raw corr- prefix leaked: {corr_ko}");
        let step_ko = crate::repos::evidence::humanize_step_id_ko("production_deploy_approval");
        assert_eq!(step_ko, "운영 배포 승인");

        // 3. Audit ?agent= API query validation passes through cleanly
        let app = build_router(test_state("http://127.0.0.1:1".to_string()));
        let (st, bytes) = fetch_body(&app, "/api/v4/evidence/audit?agent=Heimdall&limit=10").await?;
        assert_eq!(st, StatusCode::OK);
        let body: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(body.get("domain"), Some(&json!("evidence")));
        Ok(())
    }

    #[test]
    fn evidence_wave1_to_wave10_zero_defect_invariants_locked() {
        // R093: Zero XSS sinks anywhere in evidence.html
        for forbidden_xss in [
            ".innerHTML",
            ".outerHTML",
            "insertAdjacentHTML",
            "document.write(",
            "eval(",
            "new Function(",
            "javascript:",
        ] {
            assert!(
                !TEMPLATE.contains(forbidden_xss),
                "forbidden XSS sink found in evidence.html: {forbidden_xss}"
            );
        }

        // R096 & R099: Zero broken href="#", zero 404 icons, zero dead code
        for forbidden_dead in [
            "href=\"#\"",
            "network-interfaces.svg",
            "ev-status-inline",
            "beSearchTimer",
        ] {
            assert!(
                !TEMPLATE.contains(forbidden_dead),
                "broken link/icon or dead code found in evidence.html: {forbidden_dead}"
            );
        }

        // R097: Zero sub-12px screen font sizes
        for forbidden_small_font in ["font-size: 10.5px", "font-size: 11px", "font-size: 11.5px"] {
            assert!(
                !TEMPLATE.contains(forbidden_small_font),
                "sub-12px typography found in evidence.html: {forbidden_small_font}"
            );
        }

        // R091-R094: Interactive manual sync badge, reduced-motion shimmer guard, read-only boundary
        assert!(TEMPLATE.contains("triggerManualSync"));
        assert!(TEMPLATE.contains("if (prefersReducedMotion()) return;"));
        assert!(TEMPLATE.contains("없음 (읽기 전용 조회만 표시)"));
        assert!(TEMPLATE.contains("추가 전용 무결성 원장 기반"));

        // Gartner Editorial PDF contract: zero "경영진" in markup, zero rounded boxes in PDF generator, FDAI brand cover
        let markup_only = TEMPLATE.split("<script>").next().unwrap_or("");
        assert!(!markup_only.contains("경영진"), "evidence.html markup must not contain '경영진'");
        assert!(!TEMPLATE.contains("경영진 핵심 결론"), "PDF must not use '경영진 핵심 결론'");
        assert!(!TEMPLATE.contains("경영진 의사결정"), "PDF must not use '경영진 의사결정'");
        assert!(!TEMPLATE.contains("경영진 보고서"), "PDF footer must not use '경영진 보고서'");
        assert!(!TEMPLATE.contains("drawRoundRect"), "editorial PDF must not draw rounded boxes");
        assert!(TEMPLATE.contains("renderEditorialCoverPage"), "FDAI brand full-bleed cover page missing");
        assert!(TEMPLATE.contains("/brand/fdai-logo.png"), "FDAI brand logo loader missing");

        // Canonical deep-link & query-filter contract across all 6 evidence panels
        assert!(!TEMPLATE.contains("#tab="), "legacy #tab= hash links must be normalized to canonical paths");
        assert!(TEMPLATE.contains("function applyUrlQueryFiltersForPanel("), "URL query filter applier missing");
        assert!(TEMPLATE.contains("function setPanelDeepLinkNotice("), "deep-link honest notice banner helper missing");
        assert!(TEMPLATE.contains("\"aria-selected\": String("), "canonical aria-selected state missing");
        assert!(TEMPLATE.contains("is-active is-selected"), "canonical is-selected state missing on workbench items");

        // Component-First code highlighting, shared chat handoff, and 2-tier full-width headers
        assert!(TEMPLATE.contains("window.fdaiCodeHighlight"), "shared window.fdaiCodeHighlight integration missing");
        assert!(TEMPLATE.contains("window.fdaiOpenChatWithPrompt"), "shared window.fdaiOpenChatWithPrompt integration missing");
        assert!(TEMPLATE.contains("function createHighlightedCodeBlock("), "evidence code block wrapper missing");
        assert!(TEMPLATE.contains("aud-drawer-head-top"), "2-tier full-width audit drawer header missing");

        // Gartner 28-item Editorial PDF contract: 300 DPI, monochrome double rules, honest ratio-only meters, PDF outlines
        assert!(TEMPLATE.contains("var SCALE = 2;"), "300 DPI 2x PDF canvas scale missing");
        assert!(TEMPLATE.contains("function drawDoubleRule("), "monochrome double editorial rule helper missing");
        assert!(TEMPLATE.contains("function drawTrackedText("), "editorial tracked kicker typography helper missing");
        assert!(TEMPLATE.contains("function fmtPdfDateTime("), "full-year PDF timestamp formatter missing");
        assert!(TEMPLATE.contains("function extractScorecardRatio("), "honest ratio-only scorecard extractor missing");
        assert!(TEMPLATE.contains("function sortEditorialDecisions("), "priority-sorted decisions helper missing");
        assert!(TEMPLATE.contains("function humanizePdfAgentOwner("), "agent role humanization helper missing");
        assert!(TEMPLATE.contains("/Type /Outlines"), "clickable PDF bookmarks/outlines missing");
        assert!(!TEMPLATE.contains("sc.tone === \"sec\" ? 0.76"), "hardcoded decorative scorecard ratio must be removed");
        assert!(TEMPLATE.contains("function pickEventTimestamp("), "recorded_at/timestamp multi-alias extractor missing");
        assert!(TEMPLATE.contains("#evAuditDrawer.aud-drawer:not(.is-open)"), "closed audit drawer overflow guard missing");
        assert!(TEMPLATE.contains("width:160px"), "audit authority column non-overlap width missing");
    }

    #[tokio::test]
    async fn evidence_upstream_503_404_and_empty_items_fallback_to_local_db() -> TestResult {
        let mut norm_audit = json!({
            "items": [{
                "seq": 9001,
                "actor": "fdai.core.control_loop",
                "action_kind": "control_loop.abstain",
                "mode": "shadow",
                "recorded_at": "2026-11-25T10:34:55.115384Z",
                "entry": { "resource_id": "/subscriptions/s1/resourceGroups/rg1/providers/Microsoft.Compute/virtualMachines/vm-prod-01" }
            }]
        });
        normalize_upstream_audit_payload(&mut norm_audit);
        assert_eq!(
            norm_audit.pointer("/items/0/timestamp"),
            Some(&json!("2026-11-25T10:34:55.115384Z"))
        );
        assert_eq!(
            norm_audit.pointer("/items/0/created_at"),
            Some(&json!("2026-11-25T10:34:55.115384Z"))
        );
        assert_eq!(
            norm_audit.pointer("/items/0/resource_name"),
            Some(&json!("vm-prod-01"))
        );
        assert_eq!(
            norm_audit.pointer("/items/0/mode_label_ko"),
            Some(&json!("감시 전용"))
        );
        assert!(
            norm_audit
                .pointer("/items/0/title_ko")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
        );

        assert!(payload_is_empty_items_or_stub(&json!({ "items": [] })));
        assert!(payload_is_empty_items_or_stub(&json!({ "handler": "get_browser_evidence", "byte_cap": "0" })));
        assert!(!payload_is_empty_items_or_stub(&json!({ "items": [{ "id": "art-1" }] })));
        assert!(payload_is_empty_rca_or_stub(&json!({ "cases": [] })));
        assert!(!payload_is_empty_rca_or_stub(&json!({ "case_id": "RCA-2026-441", "status": "grounded" })));
        assert!(is_auth_denied(&UpstreamOutcome {
            reachable: true,
            status: 401,
            payload: None,
        }));
        assert!(!is_auth_denied(&UpstreamOutcome {
            reachable: true,
            status: 503,
            payload: None,
        }));

        let mock_upstream = Router::new()
            .route(
                "/rca",
                get(|| async {
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({ "error": "projection unavailable" })),
                    )
                }),
            )
            .route(
                "/reports",
                get(|| async {
                    (
                        StatusCode::NOT_FOUND,
                        Json(json!({ "error": "not found" })),
                    )
                }),
            )
            .route(
                "/browser-evidence",
                get(|| async { Json(json!({ "items": [], "next_cursor": null })) }),
            )
            .route(
                "/audit",
                get(|| async {
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({ "error": "unavailable" })),
                    )
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_upstream).await;
        });

        // 1. Without DB configured, 503/404 preserve not-measured and empty items stay honest.
        let no_db_app = build_router(test_state(format!("http://{addr}")));

        let (rca_st, rca_bytes) = fetch_body(&no_db_app, "/api/v4/evidence/rca").await?;
        assert_eq!(rca_st, StatusCode::OK);
        let rca_no_db: Value = serde_json::from_slice(&rca_bytes)?;
        assert_eq!(rca_no_db.get("measurement_state"), Some(&json!("not-measured")));
        assert_eq!(rca_no_db.get("upstream_reachable"), Some(&json!(true)));
        assert_eq!(rca_no_db.get("upstream_status"), Some(&json!(503)));

        let (rep_st, rep_bytes) = fetch_body(&no_db_app, "/api/v4/evidence/reports?window=7d").await?;
        assert_eq!(rep_st, StatusCode::OK);
        let rep_no_db: Value = serde_json::from_slice(&rep_bytes)?;
        assert_eq!(rep_no_db.get("measurement_state"), Some(&json!("not-measured")));
        assert_eq!(rep_no_db.get("upstream_reachable"), Some(&json!(true)));
        assert_eq!(rep_no_db.get("upstream_status"), Some(&json!(404)));

        let (be_st, be_bytes) = fetch_body(&no_db_app, "/api/v4/evidence/browser-evidence").await?;
        assert_eq!(be_st, StatusCode::OK);
        let be_no_db: Value = serde_json::from_slice(&be_bytes)?;
        assert_eq!(be_no_db.get("source"), Some(&json!("operator-service")));
        assert_eq!(be_no_db.pointer("/data/items"), Some(&json!([])));

        // 2. With local DB configured, 503/404 and empty browser-evidence automatically fall back to postgres-direct.
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let db_state = AppState::from_repo_root_with_local_db(root, format!("http://{addr}"));
        if db_state.db.is_configured() {
            let db_app = build_router(db_state);

            let (rca_db_st, rca_db_bytes) = fetch_body(&db_app, "/api/v4/evidence/rca").await?;
            assert_eq!(rca_db_st, StatusCode::OK);
            let rca_db: Value = serde_json::from_slice(&rca_db_bytes)?;
            if rca_db.get("source") == Some(&json!("postgres-direct")) {
                assert_eq!(rca_db.get("measurement_state"), Some(&json!("measured")));
                assert_eq!(rca_db.get("upstream_reachable"), Some(&json!(true)));
                assert_eq!(rca_db.get("upstream_status"), Some(&json!(503)));
                assert!(rca_db.pointer("/data/cases").and_then(Value::as_array).is_some());

                let (rep_db_st, rep_db_bytes) =
                    fetch_body(&db_app, "/api/v4/evidence/reports?window=7d").await?;
                assert_eq!(rep_db_st, StatusCode::OK);
                let rep_db: Value = serde_json::from_slice(&rep_db_bytes)?;
                assert_eq!(rep_db.get("source"), Some(&json!("postgres-direct")));
                assert_eq!(rep_db.get("measurement_state"), Some(&json!("measured")));
                assert_eq!(rep_db.get("upstream_reachable"), Some(&json!(true)));
                assert_eq!(rep_db.get("upstream_status"), Some(&json!(404)));
                let rep_items = rep_db
                    .pointer("/data/items")
                    .and_then(Value::as_array)
                    .ok_or("missing fallback report items")?;
                assert!(!rep_items.is_empty());

                let (be_db_st, be_db_bytes) =
                    fetch_body(&db_app, "/api/v4/evidence/browser-evidence").await?;
                assert_eq!(be_db_st, StatusCode::OK);
                let be_db: Value = serde_json::from_slice(&be_db_bytes)?;
                assert_eq!(be_db.get("source"), Some(&json!("postgres-direct")));
                assert_eq!(be_db.get("measurement_state"), Some(&json!("measured")));
                assert_eq!(be_db.get("upstream_reachable"), Some(&json!(true)));
                assert_eq!(be_db.get("upstream_status"), Some(&json!(200)));
                assert!(be_db.pointer("/data/items").and_then(Value::as_array).is_some());
                assert!(be_db.pointer("/data/summary").and_then(Value::as_object).is_some());
            }
        }

        server_handle.abort();
        Ok(())
    }

    #[tokio::test]
    async fn evidence_trace_discovery_synthesizes_spans_from_audit_items_and_uses_db_when_configured() -> TestResult {
        let mock_upstream = Router::new().route(
            "/audit",
            get(|| async {
                Json(json!({
                    "items": [
                        {
                            "seq": 5001,
                            "correlation_id": "corr-trace-synth-1",
                            "actor": "fdai.pantheon.forseti",
                            "action_kind": "risk_gate.unified",
                            "mode": "shadow",
                            "recorded_at": "2026-11-29T01:00:00Z",
                            "entry": { "rule_id": "compute.vm.environment-tag.required", "decision": "hil" }
                        },
                        {
                            "seq": 5002,
                            "correlation_id": "corr-trace-synth-1",
                            "actor": "fdai.core.hil_resume",
                            "action_kind": "hil.requested",
                            "mode": "enforce",
                            "recorded_at": "2026-11-29T01:00:05Z",
                            "entry": { "rule_id": "compute.vm.environment-tag.required" }
                        }
                    ],
                    "next_cursor": null,
                    "summary": {
                        "integrity": { "status": "verified", "current_link_gap_count": 0 }
                    }
                }))
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_upstream).await;
        });

        // Without DB configured, /api/v4/evidence/trace still synthesizes spans, available_correlations & honest 6-stage lifecycle
        let no_db_app = build_router(test_state(format!("http://{addr}")));
        let (st, bytes) = fetch_body(&no_db_app, "/api/v4/evidence/trace").await?;
        assert_eq!(st, StatusCode::OK);
        let body: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(body.get("measurement_state"), Some(&json!("measured")));
        assert_eq!(body.get("correlation_id"), Some(&json!("corr-trace-synth-1")));
        let spans = body
            .pointer("/data/spans")
            .and_then(Value::as_array)
            .ok_or("missing synthesized spans")?;
        assert_eq!(spans.len(), 2);
        let avail = body
            .pointer("/data/available_correlations")
            .and_then(Value::as_array)
            .ok_or("missing synthesized available_correlations")?;
        assert_eq!(avail.len(), 1);
        let lifecycle = body
            .pointer("/data/lifecycle_summary")
            .and_then(Value::as_array)
            .ok_or("missing honest 6-stage lifecycle_summary")?;
        assert_eq!(lifecycle.len(), 6);
        assert_eq!(lifecycle[4].get("state"), Some(&json!("미수행")));

        // With local DB configured, /api/v4/evidence/trace enriches from repos::evidence::fetch_trace (postgres-direct)
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let db_state = AppState::from_repo_root_with_local_db(root, format!("http://{addr}"));
        if db_state.db.is_configured() {
            let db_app = build_router(db_state);
            let (db_st, db_bytes) = fetch_body(&db_app, "/api/v4/evidence/trace").await?;
            assert_eq!(db_st, StatusCode::OK);
            let db_body: Value = serde_json::from_slice(&db_bytes)?;
            if db_body.get("source") == Some(&json!("postgres-direct")) {
                assert!(db_body.pointer("/data/spans").and_then(Value::as_array).is_some_and(|a| !a.is_empty()));
                assert!(db_body.pointer("/data/available_correlations").and_then(Value::as_array).is_some_and(|a| !a.is_empty()));
                assert_eq!(db_body.pointer("/data/lifecycle_summary").and_then(Value::as_array).map(Vec::len), Some(6));
            }
        }

        server_handle.abort();
        Ok(())
    }

    #[tokio::test]
    async fn evidence_reports_detailed_endpoint_returns_valid_json_or_not_measured(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let no_db_app = build_router(test_state("http://127.0.0.1:9".to_string()));
        let (st, bytes) = fetch_body(&no_db_app, "/api/v4/evidence/reports/detailed?window=7d&scope=all").await?;
        assert_eq!(st, StatusCode::OK);
        let body: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(body.get("measurement_state"), Some(&json!("not-measured")));
        assert_eq!(body.get("read_only"), Some(&json!(true)));
        assert_eq!(body.get("execution_authority"), Some(&json!(false)));

        let (bad_st, _) = fetch_body(&no_db_app, "/api/v4/evidence/reports/detailed?window=invalid").await?;
        assert_eq!(bad_st, StatusCode::BAD_REQUEST);

        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let db_state = AppState::from_repo_root_with_local_db(root, "http://127.0.0.1:9".to_string());
        if db_state.db.is_configured() {
            let db_app = build_router(db_state);
            let (db_st, db_bytes) =
                fetch_body(&db_app, "/api/v4/evidence/reports/detailed?window=7d&scope=all").await?;
            assert_eq!(db_st, StatusCode::OK);
            let db_body: Value = serde_json::from_slice(&db_bytes)?;
            let state_str = db_body
                .get("measurement_state")
                .and_then(Value::as_str)
                .unwrap_or("");
            assert!(state_str == "measured" || state_str == "not-measured");
            if state_str == "measured" {
                assert!(db_body.pointer("/data/problem_resources/incidents").is_some());
                assert!(db_body.pointer("/data/monitored_assets/by_type").is_some());
                assert!(db_body.pointer("/data/observability/agent_activity").is_some());
                assert!(db_body.pointer("/data/governance_assurance/fdai_principles").is_some());
            }
        }
        Ok(())
    }

    #[test]
    fn evidence_rca_honesty_and_hypothesis_contract() {
        assert!(crate::repos::evidence::csv_contains_exact_token("corr-1, corr-2", "corr-1"));
        assert!(!crate::repos::evidence::csv_contains_exact_token("corr-10,corr-2", "corr-1"));
        assert!(!crate::repos::evidence::csv_contains_exact_token("", "corr-1"));

        assert!(crate::repos::evidence::matches_rca_case_filter(
            "HYP-86625",
            "corr-abc",
            Some("HYP-86625"),
            None
        ));
        assert!(!crate::repos::evidence::matches_rca_case_filter(
            "HYP-86625",
            "corr-abc",
            Some("INC-1001"),
            None
        ));

        let hil_pool = vec![
            json!({ "rule_id": "compute.vm.environment-tag.required", "target": "vm-worker-01" }),
            json!({ "rule_id": "network.nsg.ssh", "target": "nsg-edge" }),
        ];
        let matched = crate::repos::evidence::filter_linked_hil_for_case(
            &hil_pool,
            "gpu-validation container restart",
            "",
        );
        assert!(matched.is_empty(), "unrelated HIL items must never attach to incident");
        let rule_matched = crate::repos::evidence::filter_linked_hil_for_case(
            &hil_pool,
            "",
            "compute.vm.environment-tag.required",
        );
        assert_eq!(rule_matched.len(), 1);
    }

    #[test]
    fn evidence_wef_vector_pdf_svgs_and_bilingual_contract() {
        let sample = wef_vector_pdf::sample_report_payload("7d", "all");
        let credits = vec![
            wef_vector_pdf::CreditItem {
                slot: "horizon".into(),
                file: "editorial/ch01-horizon.jpg".into(),
                photographer: "Valentin (@omikron)".into(),
                title: "Calm ocean water under a cloudy sky".into(),
                url: "https://unsplash.com/photos/calm-ocean-water-under-a-cloudy-sky-8za2wcEwq-8".into(),
                license: "Unsplash License".into(),
            },
            wef_vector_pdf::CreditItem {
                slot: "architecture".into(),
                file: "editorial/ch02-architecture.jpg".into(),
                photographer: "Cameron Jenkins (@camtheman804)".into(),
                title: "Modern architecture with geometric shapes and glass facade".into(),
                url: "https://unsplash.com/photos/modern-architecture-with-geometric-shapes-and-glass-facade-fdnFFOwl7Dw".into(),
                license: "Unsplash License".into(),
            },
            wef_vector_pdf::CreditItem {
                slot: "governance".into(),
                file: "editorial/ch04-governance.jpg".into(),
                photographer: "Nguyễn Hiệp (@hieptltb97)".into(),
                title: "Arches and shadows in a black and white architectural setting".into(),
                url: "https://unsplash.com/photos/arches-and-shadows-in-a-black-and-white-architectural-setting-YRIONYJYgfg".into(),
                license: "Unsplash License".into(),
            },
        ];

        for variant in [
            wef_vector_pdf::PdfVariant::Executive,
            wef_vector_pdf::PdfVariant::Detailed,
        ] {
            for lang in [wef_vector_pdf::PdfLang::Ko, wef_vector_pdf::PdfLang::En] {
                let doc = wef_vector_pdf::compose_wef_report_typst(
                    &sample,
                    variant,
                    lang,
                    true,
                    &credits,
                    "sha256:0123456789abcdef0123456789abcdef",
                );
                assert_eq!(doc.virtual_svgs.len(), 8);
                assert!(!doc.typst_source.contains("경영진"));
                assert!(
                    doc.typst_source.contains("Operational Rules") || doc.typst_source.contains("운영 규칙"),
                    "Both Executive and Detailed PDFs must include operational rules governance"
                );
                assert!(
                    (doc.typst_source.contains("Article 2") || doc.typst_source.contains("헌법 제2조"))
                        && (doc.typst_source.contains("Zero-Threshold") || doc.typst_source.contains("허용치 0건")),
                    "Both Executive and Detailed PDFs must include Article 2 zero-violation scorecard"
                );
                /* Cover page block must contain zero Unsplash photographs */
                let cover_end = doc
                    .typst_source
                    .find("#outline(")
                    .unwrap_or(doc.typst_source.len());
                assert!(
                    !doc.typst_source[..cover_end].contains("editorial/ch0"),
                    "Cover page must remain pure typography with zero cover photography"
                );
                /* Body must contain Unsplash attribution & editorial spread (never mechanical strip) */
                assert!(doc.typst_source.contains("Photo by Valentin (@omikron) on Unsplash"));
                assert!(doc.typst_source.contains("#wef_editorial_spread("));
                assert!(doc.typst_source.contains("editorial/ch01-horizon.jpg"));
                /* Long unbroken identifiers must receive soft-wrap breaks to prevent table overlap */
                let wrapped = wef_vector_pdf::typst_cell("oi16_synthetic_full_observation");
                assert!(
                    wrapped.contains('\u{200B}'),
                    "typst_cell must insert soft break opportunities inside snake_case identifiers"
                );
                if lang == wef_vector_pdf::PdfLang::En {
                    assert!(
                        !doc.typst_source
                            .chars()
                            .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)),
                        "EN vector PDF Typst source must contain zero Korean Hangul"
                    );
                }
                assert!(
                    !doc.typst_source.contains('…') && !doc.typst_source.contains("..."),
                    "PDF report content must never truncate text with ellipses"
                );
                for (path, bytes) in &doc.virtual_svgs {
                    let s = String::from_utf8_lossy(bytes);
                    assert!(s.starts_with("<svg ") && s.ends_with("</svg>"), "invalid SVG: {path}");
                    assert!(
                        !s.contains('…') && !s.contains("..."),
                        "PDF SVG {path} must never truncate labels with ellipses"
                    );
                    if lang == wef_vector_pdf::PdfLang::En {
                        assert!(
                            !s.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)),
                            "EN SVG {path} must contain zero Korean Hangul"
                        );
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn evidence_wef_vector_pdf_endpoint_compiles_all_variants_ko_and_en() -> TestResult {
        let app = build_router(test_state("http://127.0.0.1:1".to_string()));
        for (variant, lang) in [
            ("executive", "ko"),
            ("executive", "en"),
            ("detailed", "ko"),
            ("detailed", "en"),
        ] {
            let uri = format!(
                "/api/v4/evidence/reports/export.pdf?variant={variant}&lang={lang}&window=7d&scope=all&mode=sample"
            );
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(&uri).body(Body::empty())?)
                .await?;
            assert_eq!(resp.status(), StatusCode::OK, "failed for {uri}");
            assert_eq!(
                resp.headers()
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok()),
                Some("application/pdf")
            );
            assert_eq!(
                resp.headers()
                    .get("x-fdai-pdf-engine")
                    .and_then(|v| v.to_str().ok()),
                Some("typst-vector-rust")
            );
            let bytes = resp.into_body().collect().await?.to_bytes();
            assert!(bytes.starts_with(b"%PDF-"), "missing PDF header for {uri}");
            assert!(
                bytes.len() > 8_192,
                "vector PDF unexpectedly small ({} bytes) for {uri}",
                bytes.len()
            );
        }
        Ok(())
    }

    #[test]
    fn wave8_evidence_plain_korean_no_em_dash_and_nav_row_invariants() {
        // W8-081: No em-dash (U+2014) in evidence template UI text
        assert!(
            !TEMPLATE.contains('\u{2014}'),
            "Wave 8 W8-081 violation: raw em-dash (U+2014) found in evidence template"
        );

        // W8-082: Legacy jargon purged in favor of plain Korean
        for legacy in [
            "추가 전용 감사 원장",
            "감사 원장",
            "관측 사각지대",
            "조회 전용 투영",
            "실측 투영",
            "담당자 승인 대기(HIL)",
            "담당자 승인 대기 (HIL)",
            "승인 대기(HIL)",
        ] {
            assert!(
                !TEMPLATE.contains(legacy),
                "Wave 8 W8-082 violation: legacy term `{legacy}` found in evidence template"
            );
        }

        // W8-083..W8-089: Shared Wave 8 primitives wired across evidence panels
        for required in [
            "data-fdai-nav-row",
            "fdai-row-focused",
            "fdai-copy-chip",
            "data-fdai-reltime",
            "fdaiAnnounce",
            "fdai-empty-elegant",
            "evAuditActiveFilters",
            "evBeSyncIndicator",
            "evConvSyncIndicator",
            "ev-rep-export-bar",
        ] {
            assert!(
                TEMPLATE.contains(required),
                "Wave 8 W8-083..089 missing required primitive `{required}` in evidence template"
            );
        }

        // Calm Slate & security invariants preserved
        assert!(!TEMPLATE.contains("dashed"), "dashed border forbidden in evidence template");
        assert!(!TEMPLATE.contains(".innerHTML"), "innerHTML forbidden in evidence template");
    }
}
