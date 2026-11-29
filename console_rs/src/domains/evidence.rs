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
    shell::{finalize_v4_html, html_response},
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
}

async fn page_evidence(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("evidence");
    let html = finalize_v4_html(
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
    );
    html_response(html)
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

    let mut upstream_audit_fallback_payload: Option<(Value, Value, Value, bool)> = None;
    if is_measured(&up) {
        if let Some(mut payload) = up.payload.take() {
            let audit_integrity = extract_audit_integrity(&payload);
            let (integrity_verified, integrity_alert) = audit_integrity_flags(&audit_integrity);
            if !integrity_alert && payload_is_empty_items_or_stub(&payload) && state.db.is_configured() {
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
            let prefer_db = upstream_audit_fallback_payload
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
        let db_payload = crate::repos::evidence::fetch_reports(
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

async fn api_evidence_reports_detailed(
    State(state): State<AppState>,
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

    let db_payload = crate::repos::evidence::fetch_reports_detailed(
        &state.db,
        find_query(&pairs, "window"),
        find_query(&pairs, "scope"),
        find_query(&pairs, "report_id"),
    )
    .await;

    if is_db_measured(&db_payload) {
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
}
