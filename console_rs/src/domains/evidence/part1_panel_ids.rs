//! SRP submodule `part1_panel_ids` split from `evidence`.

#[allow(unused_imports)]
use super::*;

#[cfg(test)]
pub(super) const TEMPLATE: &str = crate::template_loader::EMBEDDED_EVIDENCE;

pub(super) const PANELS: [&str; 6] = [
    "audit",
    "trace",
    "rca",
    "browser-evidence",
    "conversation-search",
    "reports",
];

pub(super) const SCHEMA_VERSION: &str = "v4";
pub(super) const MAX_QUERY_BYTES: usize = 2048;
pub(super) const MAX_QUERY_PARAMS: usize = 32;
pub(super) const MAX_SEARCH_QUERY_BYTES: usize = 256;
pub(super) const MAX_AUTH_HEADER_BYTES: usize = 4096;
pub(super) const MIN_LIMIT: u64 = 1;
pub(super) const MAX_LIMIT: u64 = 100;

pub(super) const AUDIT_QUERY_KEYS: [&str; 17] = [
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
    "severity",
];

pub(super) const AUDIT_ALLOWED_MODES: [&str; 4] = ["shadow", "enforce", "auto", "all"];
pub(super) const AUDIT_ALLOWED_CATEGORIES: [&str; 5] =
    ["all", "approval", "action", "observe", "shadow"];
pub(super) const AUDIT_ALLOWED_SEVERITIES: [&str; 4] = ["all", "critical", "attention", "normal"];
pub(super) const AUDIT_ALLOWED_WINDOWS: [&str; 5] = ["24h", "7d", "30d", "90d", "all"];
pub(super) const RCA_QUERY_KEYS: [&str; 2] = ["correlation_id", "case_id"];
pub(super) const BROWSER_QUERY_KEYS: [&str; 5] = ["retention", "finding", "cursor", "limit", "q"];
pub(super) const BROWSER_ALLOWED_RETENTION: [&str; 5] = [
    "all",
    "retained",
    "held",
    "expiring",
    "expired_pending_purge",
];
pub(super) const BROWSER_ALLOWED_FINDING: [&str; 3] = ["all", "present", "clear"];
pub(super) const CONVERSATION_QUERY_KEYS: [&str; 6] =
    ["q", "mode", "role", "channel", "cursor", "limit"];
pub(super) const CONVERSATION_ALLOWED_MODES: [&str; 3] = ["terms", "phrase", "prefix"];
pub(super) const CONVERSATION_ALLOWED_ROLES: [&str; 5] =
    ["all", "operator", "assistant", "tool", "system"];
pub(super) const REPORT_QUERY_KEYS: [&str; 3] = ["report_id", "window", "scope"];
pub(super) const REPORT_ALLOWED_WINDOWS: [&str; 4] = ["24h", "7d", "30d", "90d"];

pub(super) const SENSITIVE_BROWSER_KEYS: [&str; 24] = [
    "raw_html",
    "raw_body",
    "raw_dom",
    "raw_content",
    "raw_text",
    "raw_screenshot",
    "dom_snapshot_raw",
    "script_source",
    "cookie",
    "cookies",
    "set_cookie",
    "authorization",
    "proxy_authorization",
    "session_token",
    "access_token",
    "refresh_token",
    "id_token",
    "api_key",
    "x_api_key",
    "private_key",
    "client_secret",
    "storage_state",
    "local_storage",
    "session_storage",
];

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/evidence", get(page_evidence))
        .route("/api/v1/evidence/summary", get(api_evidence_summary))
        .route("/api/v1/evidence/audit", get(api_evidence_audit))
        .route("/api/v1/evidence/trace", get(api_evidence_trace))
        .route("/api/v1/evidence/rca", get(api_evidence_rca))
        .route(
            "/api/v1/evidence/browser-evidence",
            get(api_evidence_browser_evidence),
        )
        .route(
            "/api/v1/evidence/conversations",
            get(api_evidence_conversations),
        )
        .route("/api/v1/evidence/reports", get(api_evidence_reports))
        .route(
            "/api/v1/evidence/reports/detailed",
            get(api_evidence_reports_detailed),
        )
        .route(
            "/api/v1/evidence/reports/export.pdf",
            get(api_evidence_reports_export_pdf),
        )
        .route(
            "/api/v1/evidence/reports/export.xlsx",
            get(api_evidence_reports_export_xlsx),
        )
        .route(
            "/api/v1/evidence/reports/schedules",
            get(api_evidence_report_schedules_list).post(api_evidence_report_schedules_create),
        )
        .route(
            "/api/v1/evidence/reports/schedules/acs-activate",
            post(api_evidence_report_schedules_acs_activate),
        )
        .route(
            "/api/v1/evidence/reports/schedules/{schedule_id}",
            patch(api_evidence_report_schedules_patch)
                .delete(api_evidence_report_schedules_delete),
        )
        .route(
            "/api/v1/evidence/reports/schedules/{schedule_id}/run-now",
            post(api_evidence_report_schedules_run_now),
        )
        .route(
            "/api/v1/evidence/site-login-captures",
            get(api_evidence_site_login_captures),
        )
        .route(
            "/api/v1/evidence/site-login-captures/scan",
            post(api_evidence_site_login_captures_scan),
        )
        .route(
            "/api/v1/evidence/site-login-captures/{site_id}/screenshot.png",
            get(api_evidence_site_login_screenshot),
        )
}

pub(super) async fn page_evidence(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("evidence");
    let html = crate::shell::finalize_v1_html_with_stencil(
        &tpl,
        "evidence",
        "audit",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "api_endpoints": {
                "summary": "/api/v1/evidence/summary",
                "audit": "/api/v1/evidence/audit",
                "trace": "/api/v1/evidence/trace",
                "rca": "/api/v1/evidence/rca",
                "browser_evidence": "/api/v1/evidence/browser-evidence",
                "conversations": "/api/v1/evidence/conversations",
                "reports": "/api/v1/evidence/reports",
                "reports_detailed": "/api/v1/evidence/reports/detailed",
                "reports_export_pdf": "/api/v1/evidence/reports/export.pdf",
                "reports_export_xlsx": "/api/v1/evidence/reports/export.xlsx"
            }
        }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

pub(super) async fn api_evidence_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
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
                    "endpoint": "/api/v1/evidence/summary",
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

    let mut audit_data = if audit_measured {
        audit_up.payload.take()
    } else {
        None
    };
    let mut sanitized_browser = if browser_measured {
        browser_up
            .payload
            .take()
            .map(|p| scrub_browser_evidence_payload(p).0)
    } else {
        None
    };
    let mut rca_data = if rca_measured {
        rca_up.payload.take()
    } else {
        None
    };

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
                let upstream_stub_or_missing_summary =
                    sanitized_browser.as_ref().map_or(true, |p| {
                        is_migrated_stub_payload(p) || p.get("summary").is_none()
                    });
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
                    || payload_has_non_empty_array(
                        &db_rca,
                        &["cases", "transitions", "recent_hypotheses"],
                    )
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
            "source": if final_any_measured { "operator-service" } else { "console-v1-rust" },
            "domain": "evidence",
            "domain_panels_count": PANELS.len(),
            "endpoint": "/api/v1/evidence/summary",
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

pub(super) async fn api_evidence_audit(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let mut pairs = parse_query_pairs(uri.query());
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
    if let Err(err) = validate_enum_param(&pairs, "severity", &AUDIT_ALLOWED_SEVERITIES) {
        return err.into_response();
    }
    if let Err(err) = validate_search_query(&pairs, "q") {
        return err.into_response();
    }
    if let Err(err) = validate_search_query(&pairs, "search") {
        return err.into_response();
    }
    if let Err(err) =
        validate_optional_identifier(&pairs, "correlation_id", "invalid_correlation_id")
    {
        return err.into_response();
    }
    for key in [
        "cursor",
        "action_kind",
        "agent",
        "outcome",
        "tier",
        "vertical",
    ] {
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

    // The operator service names the same position `cursor` and ignores `before_seq`.
    if let (Some(seq), None) = (before_seq, find_query(&pairs, "cursor")) {
        pairs.push((String::from("cursor"), seq.to_string()));
    }

    let auth = extract_auth(&headers);
    let path = build_forwarded_path("/audit", &pairs, &AUDIT_QUERY_KEYS);
    let mut up = state.upstream.get_json(&path, auth).await;

    let has_rich_db_filter = find_query(&pairs, "search").is_some_and(|s| !s.trim().is_empty())
        || find_query(&pairs, "q").is_some_and(|s| !s.trim().is_empty())
        || find_query(&pairs, "agent").is_some_and(|s| !s.trim().is_empty())
        || find_query(&pairs, "category").is_some_and(|s| !s.trim().is_empty())
        || find_query(&pairs, "mode").is_some_and(|s| !s.trim().is_empty())
        || find_query(&pairs, "window").is_some_and(|s| !s.trim().is_empty())
        || find_query(&pairs, "severity").is_some_and(|s| !s.trim().is_empty())
        || from_seq.is_some()
        || through_seq.is_some()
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
                upstream_audit_fallback_payload = Some((
                    payload,
                    audit_integrity,
                    integrity_verified,
                    integrity_alert,
                ));
            } else {
                if state.db.is_configured() {
                    crate::repos::evidence::enrich_upstream_audit_payload(&state.db, &mut payload)
                        .await;
                } else {
                    normalize_upstream_audit_payload(&mut payload);
                }
                let audit_integrity = extract_audit_integrity(&payload);
                let (integrity_verified, integrity_alert) = audit_integrity_flags(&audit_integrity);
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
            severity: find_query(&pairs, "severity"),
            from_seq: from_seq.and_then(|v| i64::try_from(v).ok()),
            through_seq: through_seq.and_then(|v| i64::try_from(v).ok()),
            before_seq: effective_before,
            limit: limit_val,
        };
        let db_payload =
            crate::repos::evidence::fetch_audit_chain_filtered(&state.db, &filter).await;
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
            "source": "console-v1-rust",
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

pub(super) async fn api_evidence_trace(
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
                upstream_trace_fallback_payload = Some((
                    payload,
                    audit_integrity,
                    integrity_verified,
                    integrity_alert,
                ));
            } else {
                normalize_upstream_trace_timestamps(&mut payload);
                enrich_trace_payload_from_audit_items_if_needed(
                    &mut payload,
                    corr,
                    &audit_integrity,
                );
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
            let prefer_db =
                upstream_trace_fallback_payload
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
            "source": "console-v1-rust",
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

pub(super) async fn api_evidence_rca(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let pairs = parse_query_pairs(uri.query());
    if let Err(err) =
        validate_optional_identifier(&pairs, "correlation_id", "invalid_correlation_id")
    {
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
                payload_has_non_empty_array(
                    &db_payload,
                    &["cases", "transitions", "recent_hypotheses"],
                ) || is_migrated_stub_payload(up_p)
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
            "source": "console-v1-rust",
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

pub(super) async fn api_evidence_browser_evidence(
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
            "source": "console-v1-rust",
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

pub(super) async fn api_evidence_conversations(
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
    let search_path =
        build_forwarded_path("/conversations/search", &pairs, &CONVERSATION_QUERY_KEYS);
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
            let measured = !payload["unmeasured_sections"]
                .as_array()
                .is_some_and(|names| names.iter().any(|name| name == "conversations"));
            if let Some(conversations) = payload.get("conversations").filter(|_| measured) {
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
        let viewer = crate::access_gate::private_data_viewer(&state, &headers).await;
        let db_payload = crate::repos::evidence::fetch_conversations(
            &state.db,
            &viewer,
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
            "source": "console-v1-rust",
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

pub(super) async fn api_evidence_reports(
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
                let (effective_integrity, effective_verified, effective_alert) = if integrity_alert
                {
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
            "source": "console-v1-rust",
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

pub(super) fn fmt_ko_commas(n: i64) -> String {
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

pub(super) async fn enrich_reports_summary_rules_from_upstream(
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
                if r.get("item").and_then(Value::as_str) == Some("운영 규칙 카탈로그 · 평가")
                {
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

pub(super) async fn enrich_operational_rules_from_upstream(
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
                    let updated = sko
                        .replace(&old_ko, &new_ko)
                        .replace("활성 규칙 0개", &new_ko);
                    d["summary_ko"] = json!(updated);
                }
                if let Some(sen) = d.get("summary_en").and_then(Value::as_str) {
                    let old_en = format!("{cur_active} active rules");
                    let new_en = format!("{final_active} active rules");
                    let updated = sen
                        .replace(&old_en, &new_en)
                        .replace("0 active rules", &new_en);
                    d["summary_en"] = json!(updated);
                }
            }
        }
    }
}

pub(super) async fn api_evidence_reports_detailed(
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

    let endpoint = build_forwarded_path(
        "/api/v1/evidence/reports/detailed",
        &pairs,
        &REPORT_QUERY_KEYS,
    );
    if !state.db.is_configured() {
        return json_api_response(
            StatusCode::OK,
            json!({
                "schema_version": SCHEMA_VERSION,
                "source": "console-v1-rust",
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
        enrich_operational_rules_from_upstream(&state, extract_auth(&headers), &mut db_payload)
            .await;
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
            "source": "console-v1-rust",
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
