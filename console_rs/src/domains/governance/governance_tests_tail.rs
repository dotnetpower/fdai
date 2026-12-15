// Included by tests.rs to keep the parent source below the 2,000-line SRP ceiling.
#[tokio::test]
async fn governance_security_cves_and_unknown_vulns_expose_msrc_catalog_and_10_lenses(
) -> Result<(), String> {
    let msrc = gov_repo::load_msrc_csaf_catalog_cached();
    assert!(
        msrc.cves.len() >= 9000,
        "expected >=9000 MSRC CSAF CVEs, got {}",
        msrc.cves.len()
    );
    assert!(msrc.exploited_count >= 100);
    assert!(msrc.publicly_disclosed_count >= 150);
    assert!(msrc.product_mapping_count >= 1800);

    let cs = gov_repo::load_code_security_governance_cached();
    assert_eq!(cs.lenses.len(), 10, "expected 10 off-path LLM lenses");
    assert!(cs.lenses.iter().any(|l| l.id == "memory-safety"));
    assert!(cs.lenses.iter().any(|l| l.id == "missing-authorization"));
    assert!(cs.lens_quorum >= 2);
    assert!(cs.analysis_components.len() >= 6);
    assert!(cs.policy_docs.len() >= 4);

    let app = build_router(offline_state());

    let req_cves = Request::builder()
        .uri("/api/v4/governance/security/cves?exploit=exploited&limit=15")
        .body(Body::empty())
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(resp_cves) = app.clone().oneshot(req_cves).await;
    assert_eq!(resp_cves.status(), StatusCode::OK);
    let parsed_cves: Value = serde_json::from_str(&read_body_string(resp_cves).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        parsed_cves.get("measurement_state").and_then(Value::as_str),
        Some("measured")
    );
    let cve_arr = parsed_cves
        .pointer("/data/cves")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing cves array".to_string())?;
    assert!(!cve_arr.is_empty() && cve_arr.len() <= 15);
    assert!(cve_arr
        .iter()
        .all(|c| c.get("exploit_status").and_then(Value::as_str) == Some("exploited")));
    assert!(cve_arr.iter().all(|c| {
        let t = c
            .get("title_ko")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        !t.is_empty() && !t.to_ascii_uppercase().starts_with("CVE-")
    }));

    let req_unk = Request::builder()
        .uri("/api/v4/governance/security/unknown-vulns")
        .body(Body::empty())
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(resp_unk) = app.clone().oneshot(req_unk).await;
    assert_eq!(resp_unk.status(), StatusCode::OK);
    let parsed_unk: Value = serde_json::from_str(&read_body_string(resp_unk).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        parsed_unk
            .pointer("/data/constitutional_invariant/non_mixing_enforced")
            .and_then(Value::as_bool),
        Some(true)
    );
    assert_eq!(
        parsed_unk
            .pointer("/data/summary/lens_count")
            .and_then(Value::as_u64),
        Some(10)
    );

    let req_pos = Request::builder()
        .uri("/api/v4/governance/security/posture")
        .body(Body::empty())
        .map_err(|e| format!("req build error: {e}"))?;
    let Ok(resp_pos) = app.oneshot(req_pos).await;
    assert_eq!(resp_pos.status(), StatusCode::OK);
    let parsed_pos: Value = serde_json::from_str(&read_body_string(resp_pos).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert!(
        parsed_pos
            .pointer("/data/security_assurance/total_cves")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            >= 9000
    );
    assert!(
        parsed_cves
            .pointer("/data/live_feed_sync/status")
            .and_then(Value::as_str)
            .is_some(),
        "governance/security/cves must expose live_feed_sync freshness metadata"
    );

    // Cross-origin CSRF guard on manual CVE feed sync route must fail closed (403 FORBIDDEN).
    let req_sync_csrf = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/security/cves/sync")
        .header(header::ORIGIN, "https://evil.example.com")
        .header(header::HOST, "127.0.0.1:5290")
        .body(Body::empty())
        .map_err(|e| format!("sync csrf req error: {e}"))?;
    let Ok(resp_sync_csrf) = build_router(offline_state()).oneshot(req_sync_csrf).await;
    assert_eq!(resp_sync_csrf.status(), StatusCode::FORBIDDEN);
    Ok(())
}

#[tokio::test]
async fn governance_security_redteam_blocks_malicious_queries_and_reports_offline_db_honestly(
) -> Result<(), String> {
    let app = build_router(offline_state());

    // 1. Block CRLF / path traversal / oversized query strings
    for bad_uri in [
        "/api/v4/governance/security/cves?search=abc%0d%0aX-Injected:1",
        "/api/v4/governance/security/cves?search=../../etc/passwd",
        "/api/v4/governance/security/cves?severity=../../etc",
        "/api/v4/governance/security/cves?exploit=drop_table",
        "/api/v4/governance/security/cves?priority=P99",
        "/api/v4/governance/security/cves?limit=999999",
        "/api/v4/governance/security/cves?runtime_only=maybe",
    ] {
        let req = Request::builder()
            .uri(bad_uri)
            .body(Body::empty())
            .map_err(|e| format!("bad uri req error: {e}"))?;
        let Ok(resp) = app.clone().oneshot(req).await;
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "expected 400 BAD_REQUEST for malicious URI: {bad_uri}"
        );
        assert!(
            matches!(
                resp.headers()
                    .get(header::REFERRER_POLICY)
                    .and_then(|v| v.to_str().ok()),
                Some("no-referrer" | "strict-origin-when-cross-origin")
            ),
            "expected strict Referrer-Policy header for {bad_uri}"
        );
    }

    // 2. Block oversized Authorization header
    let huge_auth = format!("Bearer {}", "A".repeat(MAX_AUTH_HEADER_BYTES + 16));
    let req_auth = Request::builder()
        .uri("/api/v4/governance/security/posture")
        .header(header::AUTHORIZATION, huge_auth)
        .body(Body::empty())
        .map_err(|e| format!("auth req error: {e}"))?;
    let Ok(resp_auth) = app.clone().oneshot(req_auth).await;
    assert_eq!(resp_auth.status(), StatusCode::BAD_REQUEST);

    // 3. Offline DB must NEVER fabricate 0 for runtime metrics (not-measured != 0)
    let req_unk = Request::builder()
        .uri("/api/v4/governance/security/unknown-vulns")
        .body(Body::empty())
        .map_err(|e| format!("unk req error: {e}"))?;
    let Ok(resp_unk) = app.clone().oneshot(req_unk).await;
    assert_eq!(resp_unk.status(), StatusCode::OK);
    let unk_json: Value = serde_json::from_str(&read_body_string(resp_unk).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        unk_json
            .pointer("/data/db_measurement_status")
            .and_then(Value::as_str),
        Some("not-measured")
    );
    assert!(
        unk_json
            .pointer("/data/confidence_ladder/confirmed_or_scanner_total")
            .map(Value::is_null)
            .unwrap_or(false),
        "offline DB must report null instead of fabricating 0"
    );

    let req_pos = Request::builder()
        .uri("/api/v4/governance/security/posture")
        .body(Body::empty())
        .map_err(|e| format!("pos req error: {e}"))?;
    let Ok(resp_pos) = app.clone().oneshot(req_pos).await;
    let pos_json: Value = serde_json::from_str(&read_body_string(resp_pos).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        pos_json
            .pointer("/data/db_measurement_status")
            .and_then(Value::as_str),
        Some("not-measured")
    );
    assert!(pos_json
        .pointer("/data/security_rules/security_rules_total")
        .map(Value::is_null)
        .unwrap_or(false));

    // 4. Lineage Graph API validates mode enum (400) and fails closed offline (not-measured)
    let bad_lin = Request::builder()
        .uri("/api/v4/governance/ontology/lineage/graph?mode=invalid")
        .body(Body::empty())
        .map_err(|e| format!("bad lin req: {e}"))?;
    let Ok(resp_bad_lin) = app.clone().oneshot(bad_lin).await;
    assert_eq!(resp_bad_lin.status(), StatusCode::BAD_REQUEST);

    let off_lin = Request::builder()
        .uri("/api/v4/governance/ontology/lineage/graph?mode=full")
        .body(Body::empty())
        .map_err(|e| format!("off lin req: {e}"))?;
    let Ok(resp_off_lin) = app.oneshot(off_lin).await;
    assert_eq!(resp_off_lin.status(), StatusCode::OK);
    let lin_json: Value = serde_json::from_str(&read_body_string(resp_off_lin).await?)
        .map_err(|e| format!("json error: {e}"))?;
    assert_eq!(
        lin_json.get("measurement_state").and_then(Value::as_str),
        Some("not-measured")
    );
    Ok(())
}

#[tokio::test]
async fn subscription_security_36_operational_rules_integrate_with_governance_workbench_and_locked_floor(
) -> Result<(), String> {
    let rules = gov_repo::load_subscription_security_operational_rules();
    assert_eq!(
        rules.len(),
        64,
        "expected 64 subscription security operational rules"
    );

    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| String::from("missing repo root"))?
        .to_path_buf();
    let rule_set_yaml = std::fs::read_to_string(
        repo_root.join("rule-catalog/rule-sets/subscription-security-ironclad.yaml"),
    )
    .map_err(|e| e.to_string())?;
    for r in rules {
        assert!(
            rule_set_yaml.contains(&format!("rule_id: {}", r.id)),
            "rule {} missing from subscription-security-ironclad.yaml",
            r.id
        );
        let act_path = repo_root.join(format!("rule-catalog/action-types/{}.yaml", r.remediates));
        assert!(
            act_path.is_file(),
            "action type `{}` for rule `{}` not found",
            r.remediates,
            r.id
        );
    }

    // Verify detail lookup, filtered query, and non-overridable locked floor even with spoofed severity="low"
    let db = crate::db::DbHandle::from_dsn_opt(None, false);
    let detail = gov_repo::fetch_rule_detail(&db, "sub-shield.ap-13").await;
    assert_eq!(
        detail.pointer("/rule/locked_mandatory"),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        detail.pointer("/rule/exemption_allowed"),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        detail.pointer("/rule/can_deactivate"),
        Some(&Value::Bool(false))
    );

    let filtered = gov_repo::fetch_rules_filtered(
        &db,
        Some("mandatory"),
        None,
        None,
        Some("security"),
        None,
        Some("subscription-shield"),
        Some(64),
        Some(0),
    )
    .await;
    assert_eq!(
        filtered.get("filtered_total").and_then(Value::as_u64),
        Some(64)
    );
    assert_eq!(
        filtered
            .get("rules")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(64)
    );

    let deny = gov_repo::update_rule_activation(
        &db,
        "sub-shield.ap-13",
        false,
        "low",
        "spoofed-actor",
        "attempt bypass",
        "idem-lock-test-1",
    )
    .await;
    let Err((status, body)) = deny else {
        return Err(String::from(
            "expected 409 rejection for locked_mandatory rule",
        ));
    };
    assert_eq!(status, 409);
    assert_eq!(
        body.get("code").and_then(Value::as_str),
        Some("locked_constitutional_floor")
    );

    let posture = gov_repo::fetch_security_governance_posture(&db).await;
    assert_eq!(
        posture
            .pointer("/security_rules/subscription_shield_rules/total")
            .and_then(Value::as_u64),
        Some(64)
    );
    Ok(())
}

#[tokio::test]
async fn governance_closed_loop_all_5_stages_and_5way_parity_gate() -> Result<(), String> {
    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| String::from("missing repo root"))?
        .to_path_buf();

    // Stage 1 [P0 UI]: Verify governance.html exposes top 4-section tabs, reconciled status chips, subscription-shield rail + locked_constitutional_floor filter
    assert!(
        TEMPLATE.contains("id=\"govRulesTopNav\"")
            && TEMPLATE.contains("id=\"govRulesSubNav\"")
            && TEMPLATE.contains("id=\"govRulesScrollTopBtn\"")
            && TEMPLATE.contains("id=\"govRulesSideRail\"")
            && TEMPLATE.contains("id=\"govRulesOverviewPane\"")
            && TEMPLATE.contains("id=\"govFwVisualSummary\"")
            && TEMPLATE.contains("id=\"govRulesVisualSummary\"")
            && TEMPLATE.contains("data-rules-section=\"overview\"")
            && TEMPLATE.contains("data-rules-section=\"rules\"")
            && TEMPLATE.contains("data-rules-section=\"frameworks\"")
            && TEMPLATE.contains("data-rules-section=\"security\"")
            && TEMPLATE.contains("data-rules-section=\"advisor\""),
        "governance.html missing top+left two-tier navigation and B-layout summary views"
    );
    assert!(
        !TEMPLATE.contains("class=\"gov-nav-group\""),
        "governance.html should not render collapsible left-rail accordion groups"
    );
    assert!(
        TEMPLATE.contains("id=\"govRailCountAll\"")
            && TEMPLATE.contains("id=\"govCountMandatory\"")
            && TEMPLATE.contains("id=\"govCountOptionalEnabled\"")
            && TEMPLATE.contains("id=\"govCountDisabled\"")
            && TEMPLATE.contains("value=\"optional|enabled\"")
            && TEMPLATE.contains("class=\"gov-filter-popover gov-policy-popover\" id=\"govMandatoryPolicyBanner\"")
            && TEMPLATE.contains("class=\"gov-filter-popover gov-fw-more-popover\" id=\"govCsaAssessmentsGroup\"")
            && TEMPLATE.contains("Azure 권장 조치")
            && !TEMPLATE.contains(">집중 보기<"),
        "governance.html missing compact 3-tier status strip, policy/maturity popovers, and deduplicated controls"
    );
    assert!(
        TEMPLATE.contains("data-rule-rail=\"rules-subscription-shield\""),
        "governance.html missing subscription-shield rail button"
    );
    assert!(
        TEMPLATE.contains("value=\"locked_constitutional_floor\""),
        "governance.html missing locked_constitutional_floor filter option"
    );

    // Stage 2 [P0 Live Outcomes]: Mock operator-service rule-outcomes projection flows into rule detail
    let mock_upstream = Router::new()
        .route(
            "/api/v1/operator/security/subscription-shield/rule-outcomes",
            get(|| async {
                Json(json!({
                    "measurement_status": "measured",
                    "evaluated": true,
                    "total_evaluated_resources": 42,
                    "stale_evidence_abstained": false,
                    "observed_at_ms": 1_760_000_000_000_i64,
                    "outcomes_by_signature": {
                        "AP-01": {
                            "evaluated": true,
                            "violated": 3,
                            "compliant": 39,
                            "abstained": 0,
                            "total_evaluated": 42,
                            "sample_violated_resources": ["aks-prod-01"],
                            "observed_at_ms": 1_760_000_000_000_i64
                        }
                    }
                }))
            }),
        )
        .route(
            "/api/v1/security/subscription-shield/exemptions/sync",
            post(|| async {
                Json(json!({
                    "status": "synced",
                    "active_exemptions_for_scope": 1
                }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?;
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_upstream).await;
    });

    let app = router().with_state(AppState::from_repo_root(
        repo_root.clone(),
        format!("http://{addr}"),
    ));

    // Live rule detail reflects real violated=3, evaluated=true
    let req_live_detail = Request::builder()
        .uri("/api/v4/governance/rules/sub-shield.ap-01")
        .body(Body::empty())
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_live) = app.clone().oneshot(req_live_detail).await;
    assert_eq!(resp_live.status(), StatusCode::OK);
    let live_json: Value = serde_json::from_str(&read_body_string(resp_live).await?)
        .map_err(|e| format!("json err: {e}"))?;
    assert_eq!(
        live_json.pointer("/data/rule/baseline_outcomes/evaluated"),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        live_json
            .pointer("/data/rule/baseline_outcomes/violated")
            .and_then(Value::as_u64),
        Some(3)
    );
    assert_eq!(
        live_json
            .pointer("/data/rule/findings_24h")
            .and_then(Value::as_u64),
        Some(3)
    );

    // Offline rule detail honestly returns evaluated=false & findings_24h=null (never fabricates 0)
    let db_off = crate::db::DbHandle::from_dsn_opt(None, false);
    let off_detail = gov_repo::fetch_rule_detail(&db_off, "sub-shield.ap-01").await;
    assert_eq!(
        off_detail.pointer("/rule/baseline_outcomes/evaluated"),
        Some(&Value::Bool(false))
    );
    assert_eq!(off_detail.pointer("/rule/findings_24h"), Some(&Value::Null));

    // Stage 3 [P1 Exemptions + 409 Lock + Red-Team Auth/Wildcard/Revoke Hardening]:
    let now_real_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let valid_future_expiry = now_real_ms.saturating_add(7 * 24 * 60 * 60 * 1000);

    // 3.0 GOV-RT-01: Unauthenticated POST MUST return 401 unauthorized_mutation_caller
    let req_ex_unauth = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/exemptions")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "exemption_id": "ex-unauth",
                "rule_id": "sub-shield.ap-04",
                "subscription_id": "sub-prod-01",
                "target_node_id": "aks-prod-01",
                "expires_at_ms": valid_future_expiry,
                "approved_by": "var-owner@corp",
                "rationale": "Unauthenticated attempt"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_unauth) = app.clone().oneshot(req_ex_unauth).await;
    assert_eq!(resp_unauth.status(), StatusCode::UNAUTHORIZED);

    // 3a. Locked mandatory rule (`sub-shield.ap-13`) MUST return HTTP 409 locked_constitutional_floor
    let req_ex_locked = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/exemptions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .header("x-fdai-actor", "ops-requester@corp")
        .body(Body::from(
            json!({
                "exemption_id": "ex-locked-attempt",
                "rule_id": "sub-shield.ap-13",
                "subscription_id": "sub-prod-01",
                "target_node_id": "kv-canary",
                "expires_at_ms": valid_future_expiry,
                "approved_by": "var-owner@corp",
                "rationale": "Attempting to exempt constitutional floor canary"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_ex_locked) = app.clone().oneshot(req_ex_locked).await;
    assert_eq!(resp_ex_locked.status(), StatusCode::CONFLICT);
    let ex_locked_json: Value = serde_json::from_str(&read_body_string(resp_ex_locked).await?)
        .map_err(|e| format!("json err: {e}"))?;
    assert_eq!(
        ex_locked_json
            .pointer("/error/code")
            .and_then(Value::as_str),
        Some("locked_constitutional_floor")
    );

    // 3b. Hardening check: spoofed client `now_ms: 0` cannot smuggle an already-expired exemption
    let req_ex_spoof_clock = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/exemptions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .body(Body::from(
            json!({
                "exemption_id": "ex-spoof-clock",
                "rule_id": "sub-shield.ap-04",
                "subscription_id": "sub-prod-01",
                "target_node_id": "aks-prod-01",
                "expires_at_ms": 1_000_i64,
                "approved_by": "var-owner@corp",
                "rationale": "Spoofed past clock attempt",
                "now_ms": 0_i64
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_spoof) = app.clone().oneshot(req_ex_spoof_clock).await;
    assert_eq!(resp_spoof.status(), StatusCode::BAD_REQUEST);

    // 3b2. GOV-RT-04: Wildcard subscription or target node MUST be rejected with 400 wildcard_exemption_forbidden
    let req_ex_wc = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/exemptions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .body(Body::from(
            json!({
                "exemption_id": "ex-wc-attempt",
                "rule_id": "sub-shield.ap-04",
                "subscription_id": "*",
                "target_node_id": "*",
                "expires_at_ms": valid_future_expiry,
                "approved_by": "var-owner@corp",
                "rationale": "Wildcard suppression attempt"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_wc) = app.clone().oneshot(req_ex_wc).await;
    assert_eq!(resp_wc.status(), StatusCode::BAD_REQUEST);

    // 3c. Exemption-allowed rule (`sub-shield.ap-04`) succeeds & forwards sync to core-control-plane
    let req_ex_ok = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/exemptions")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .header("x-fdai-actor", "ops-requester@corp")
        .body(Body::from(
            json!({
                "exemption_id": "ex-var-ok-04",
                "rule_id": "sub-shield.ap-04",
                "subscription_id": "sub-prod-01",
                "target_node_id": "aks-prod-01",
                "expires_at_ms": valid_future_expiry,
                "approved_by": "var-owner@corp",
                "rationale": "Var-approved temporary maintenance exemption"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_ex_ok) = app.clone().oneshot(req_ex_ok).await;
    assert_eq!(resp_ex_ok.status(), StatusCode::OK);
    let ex_ok_json: Value = serde_json::from_str(&read_body_string(resp_ex_ok).await?)
        .map_err(|e| format!("json err: {e}"))?;
    assert_eq!(ex_ok_json.get("core_synced"), Some(&Value::Bool(true)));

    // 3d. GOV-RT-17: Emergency kill-switch DELETE /api/v4/governance/exemptions/{id}
    let req_ex_rev = Request::builder()
        .method("DELETE")
        .uri("/api/v4/governance/exemptions/ex-var-ok-04")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .body(Body::empty())
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_ex_rev) = app.clone().oneshot(req_ex_rev).await;
    assert_eq!(resp_ex_rev.status(), StatusCode::OK);

    // Stage 4 [P1 Self-Evolving Candidate Promotion Closed-Loop]:
    // 4a. Failed backtest rejected with 409
    let req_cand_bad = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/candidates")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .body(Body::from(
            json!({
                "candidate_id": "rc-unknown-bad",
                "episode_id": "ep-bad",
                "invariant_id": "INV-01",
                "structural_pattern": "invariant=INV-01::layers=[network]",
                "backtest_samples": 10,
                "backtest_precision_bps": 6500,
                "backtest_false_positive_bps": 500,
                "eligible_for_shadow_promotion": false,
                "reason_ko": "오탐률 초과"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_cand_bad) = app.clone().oneshot(req_cand_bad).await;
    assert_eq!(resp_cand_bad.status(), StatusCode::CONFLICT);

    // 4b. Passed backtest registered with origin="candidate"
    let req_cand_ok = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/candidates")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .body(Body::from(
            json!({
                "candidate_id": "rc-unknown-ep-2026-01",
                "episode_id": "ep-2026-01",
                "invariant_id": "INV-01",
                "structural_pattern": "invariant=INV-01::layers=[control_plane+identity]",
                "backtest_samples": 52,
                "backtest_precision_bps": 9800,
                "backtest_false_positive_bps": 20,
                "eligible_for_shadow_promotion": true,
                "reason_ko": "30일 백테스트 통과"
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_cand_ok) = app.clone().oneshot(req_cand_ok).await;
    assert_eq!(resp_cand_ok.status(), StatusCode::CREATED);

    // 4c. GOV-RT-02: Self-approval (actor == approved_by) MUST be rejected with 403
    let req_prom_self = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/candidates/rc-unknown-ep-2026-01/promote")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .header("x-fdai-actor", "var-lead@corp")
        .body(Body::from(
            json!({
                "approved_by": "var-lead@corp",
                "var_approval_id": "VAR-2026-001",
                "target_mode": "enforce",
                "shadow_verified": true
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_prom_self) = app.clone().oneshot(req_prom_self).await;
    assert_eq!(resp_prom_self.status(), StatusCode::FORBIDDEN);

    // 4d. Direct enforce without shadow_verified rejected with 409; with shadow_verified=true + distinct Var approver succeeds
    let req_prom_deny = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/candidates/rc-unknown-ep-2026-01/promote")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .header("x-fdai-actor", "ops-requester@corp")
        .body(Body::from(
            json!({
                "approved_by": "var-lead@corp",
                "var_approval_id": "VAR-2026-001",
                "target_mode": "enforce",
                "shadow_verified": false
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_prom_deny) = app.clone().oneshot(req_prom_deny).await;
    assert_eq!(resp_prom_deny.status(), StatusCode::CONFLICT);

    let req_prom_ok = Request::builder()
        .method("POST")
        .uri("/api/v4/governance/rules/candidates/rc-unknown-ep-2026-01/promote")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer test-op-jwt")
        .header("x-fdai-actor", "ops-requester@corp")
        .body(Body::from(
            json!({
                "approved_by": "var-lead@corp",
                "var_approval_id": "VAR-2026-001",
                "target_mode": "enforce",
                "shadow_verified": true
            })
            .to_string(),
        ))
        .map_err(|e| format!("req err: {e}"))?;
    let Ok(resp_prom_ok) = app.oneshot(req_prom_ok).await;
    assert_eq!(resp_prom_ok.status(), StatusCode::OK);

    // Stage 5 [P2 5-Way Parity & Revision Lock Gate]:
    // 1) config/subscription-security-attack-paths.json (30 signatures: AP-01..AP-30)
    // 2) rule-catalog/subscription-security/rules.json (64 rules: 44 locked, 20 exemptable)
    // 3) rule-catalog/rule-sets/subscription-security-ironclad.yaml (64 members)
    // 4) rule-catalog/action-types/*.yaml (64 valid action types)
    // 5) rule-catalog/rule-revision-identities.json (64 sub-shield.* SHA-256 digests)
    let attack_paths_json: Value = serde_json::from_str(
        &std::fs::read_to_string(repo_root.join("config/subscription-security-attack-paths.json"))
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let sigs = attack_paths_json
        .get("signatures")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("missing signatures array"))?;
    assert_eq!(sigs.len(), 30, "expected 30 attack-path signatures");

    let rules = gov_repo::load_subscription_security_operational_rules();
    assert_eq!(rules.len(), 64);
    assert_eq!(rules.iter().filter(|r| r.locked_mandatory).count(), 44);
    assert_eq!(rules.iter().filter(|r| r.exemption_allowed).count(), 20);
    for sig in sigs {
        let sig_id = sig
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| String::from("missing signature id"))?;
        let sig_sev = sig.get("severity").and_then(Value::as_str).unwrap_or("");
        let matched_rule = rules
            .iter()
            .find(|r| r.signature_id == sig_id)
            .ok_or_else(|| {
                format!(
                    "attack-path signature `{sig_id}` missing from rule-catalog/subscription-security/rules.json"
                )
            })?;
        assert!(
            matched_rule.severity.eq_ignore_ascii_case(sig_sev),
            "severity mismatch for `{sig_id}`: catalog=`{sig_sev}` vs rule=`{}`",
            matched_rule.severity
        );
    }

    let rev_reg: Value = serde_json::from_str(
        &std::fs::read_to_string(repo_root.join("rule-catalog/rule-revision-identities.json"))
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let revisions = rev_reg
        .get("revisions")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("missing revisions array"))?;
    let rules_live_sha = fdai_domain_core::ontology_catalog::sha256_prefixed(
        &std::fs::read(repo_root.join("rule-catalog/subscription-security/rules.json"))
            .map_err(|e| e.to_string())?,
    );
    let ruleset_live_sha = fdai_domain_core::ontology_catalog::sha256_prefixed(
        &std::fs::read(
            repo_root.join("rule-catalog/rule-sets/subscription-security-ironclad.yaml"),
        )
        .map_err(|e| e.to_string())?,
    );
    for r in rules {
        let rev = revisions
            .iter()
            .find(|entry| entry.get("rule_id").and_then(Value::as_str) == Some(r.id.as_str()))
            .ok_or_else(|| format!("rule `{}` missing from rule-revision-identities.json", r.id))?;
        let rev_digest = rev
            .get("revision_digest")
            .and_then(Value::as_str)
            .unwrap_or("");
        assert!(
            rev_digest.starts_with("sha256:") && rev_digest.len() == 71,
            "invalid revision_digest for `{}`: `{rev_digest}`",
            r.id
        );
        assert_eq!(
            rev.pointer("/artifacts/0/content_digest")
                .and_then(Value::as_str),
            Some(rules_live_sha.as_str()),
            "rules.json SHA-256 drift detected for `{}`",
            r.id
        );
        assert_eq!(
            rev.pointer("/artifacts/1/content_digest")
                .and_then(Value::as_str),
            Some(ruleset_live_sha.as_str()),
            "subscription-security-ironclad.yaml SHA-256 drift detected for `{}`",
            r.id
        );
    }

    Ok(())
}

#[test]
fn governance_wave8_ui_invariants_hold() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let gov_dir = manifest_dir.join("templates/governance");
    let panels_dir = gov_dir.join("panels");
    let scripts_dir = gov_dir.join("scripts");
    let gov_html = std::fs::read_to_string(manifest_dir.join("templates/governance.html"))
        .map_err(|e| format!("failed to read governance.html: {e}"))?;
    let gov_css = std::fs::read_to_string(gov_dir.join("style.css"))
        .map_err(|e| format!("failed to read governance/style.css: {e}"))?;

    let legacy_terms = [
        "HIL",
        "감사 원장",
        "관측 사각지대",
        "조회 전용 투영",
        "실측 투영",
    ];

    // 1. Panels: every non-boolean/file/range/hidden <input> has maxlength, 0 em-dash, 0 legacy terms.
    let mut all_panels = gov_html.clone();
    for entry in
        std::fs::read_dir(&panels_dir).map_err(|e| format!("failed to read panels dir: {e}"))?
    {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("html") {
            continue;
        }
        let name = path.display().to_string();
        let content = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        all_panels.push_str(&content);

        assert!(
            !content.contains('\u{2014}'),
            "W8-071 violation: em-dash U+2014 remains in {name}"
        );
        for term in legacy_terms {
            assert!(
                !content.contains(term),
                "W8-071 violation: legacy term `{term}` remains in {name}"
            );
        }

        let mut rest = content.as_str();
        while let Some(idx) = rest.find("<input") {
            let after = &rest[idx..];
            let end = after.find('>').unwrap_or(after.len());
            let tag = &after[..end];
            let exempt = tag.contains("type=\"checkbox\"")
                || tag.contains("type=\"file\"")
                || tag.contains("type=\"range\"")
                || tag.contains("type=\"hidden\"");
            if !exempt {
                assert!(
                    tag.contains("maxlength="),
                    "W8-070 violation: missing maxlength in {name}: {tag}"
                );
            }
            rest = &after[end.min(after.len())..];
        }
    }

    // 2. Scripts: zero `.onclick =` assignments and zero legacy terminology.
    let mut all_scripts = String::new();
    for entry in
        std::fs::read_dir(&scripts_dir).map_err(|e| format!("failed to read scripts dir: {e}"))?
    {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("js") {
            continue;
        }
        let name = path.display().to_string();
        let content = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        all_scripts.push_str(&content);

        assert!(
            !content.contains(".onclick =") && !content.contains(".onclick="),
            "W8-072 violation: `.onclick =` remains in {name}"
        );
        for term in legacy_terms {
            assert!(
                !content.contains(term),
                "W8-071 violation: legacy term `{term}` remains in {name}"
            );
        }
    }

    // 3. Wave 8 primitives wired across governance CSS, templates, and scripts.
    assert!(
        gov_css.contains("min-height: 28px;"),
        "W8-073 violation: min-height: 28px missing in governance/style.css"
    );
    assert!(
        all_panels.contains("data-fdai-nav-row=\"1\"")
            && all_scripts.contains("\"data-fdai-nav-row\": \"1\""),
        "W8-074 violation: data-fdai-nav-row missing in governance tables"
    );
    assert!(
        all_panels.contains("fdai-copy-chip") && all_scripts.contains("fdai-copy-chip"),
        "W8-077 violation: .fdai-copy-chip missing in governance views"
    );
    assert!(
        all_panels.contains("data-fdai-reltime") && all_scripts.contains("data-fdai-reltime"),
        "W8-077 violation: data-fdai-reltime missing in governance views"
    );
    assert!(
        all_panels.contains("fdai-empty-elegant")
            && all_scripts.contains("fdai-empty-elegant")
            && all_scripts.contains("fdaiAnnounce"),
        "W8-078 violation: .fdai-empty-elegant or fdaiAnnounce missing"
    );
    assert!(
        all_scripts.contains("pagehide") && all_scripts.contains("govTrackedTimeouts"),
        "W8-079 violation: pagehide timer cleanup missing"
    );

    Ok(())
}

#[test]
fn governance_msrc_eval_status_never_leaks_raw_failed_and_enables_tier_filter() -> Result<(), String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let escape_js = std::fs::read_to_string(
        manifest_dir.join("templates/governance/scripts/01-escape-html.js"),
    )
    .map_err(|e| format!("failed to read 01-escape-html.js: {e}"))?;
    let hydration_js = std::fs::read_to_string(
        manifest_dir.join("assets/js/live/01-hydration-and-pulse.js"),
    )
    .map_err(|e| format!("failed to read 01-hydration-and-pulse.js: {e}"))?;
    let matrix_js = std::fs::read_to_string(
        manifest_dir.join("templates/governance/scripts/03-render-framework-matrix.js"),
    )
    .map_err(|e| format!("failed to read 03-render-framework-matrix.js: {e}"))?;
    let preview_js = std::fs::read_to_string(
        manifest_dir.join("templates/governance/scripts/04-clear-doc-preview.js"),
    )
    .map_err(|e| format!("failed to read 04-clear-doc-preview.js: {e}"))?;
    let i18n_overview = std::fs::read_to_string(
        manifest_dir.join("assets/js/i18n-catalog/01-overview-operations.js"),
    )
    .map_err(|e| format!("failed to read 01-overview-operations.js: {e}"))?;

    assert!(
        escape_js.contains("\"failed\": \"점검 실패\"")
            && escape_js.contains("\"violated\": \"위반 탐지\""),
        "EXTRA_MODE_KO must localize failed and violated evaluation states"
    );
    assert!(
        hydration_js.contains("\"failed\": \"점검 실패\"")
            && hydration_js.contains("\"violated\": \"위반 탐지\""),
        "MODE_STATE_KO must localize failed and violated evaluation states"
    );
    assert!(
        !i18n_overview.contains("\"failed (관찰 전용 (Shadow))\""),
        "stale raw-English failed catalog key must not remain in 01-overview-operations.js"
    );
    assert!(
        matrix_js.contains("const tierVal = (hasObsOrIv && tierSel)"),
        "tierSel filter must apply to all frameworks with observation/interview evidence, including MSRC"
    );
    assert!(
        preview_js.contains("실측 탐지 · 조치 필요")
            && preview_js.contains("관측 대기 · 적용 여부 확인"),
        "04-clear-doc-preview.js must map MSRC evaluation states cleanly"
    );

    // Ensure ontology_resource queries never reference a non-existent bare `resource_type` column.
    let catalog_docs_rs = std::fs::read_to_string(
        manifest_dir.join("src/repos/governance/catalog_documents.rs"),
    )
    .map_err(|e| format!("failed to read catalog_documents.rs: {e}"))?;
    let interviews_rs = std::fs::read_to_string(
        manifest_dir.join("src/repos/governance/assessment_interviews.rs"),
    )
    .map_err(|e| format!("failed to read assessment_interviews.rs: {e}"))?;
    assert!(
        !catalog_docs_rs.contains("NULLIF(resource_type")
            && !interviews_rs.contains("NULLIF(resource_type"),
        "ontology_resource has no bare resource_type column; use properties->>'resource_type'"
    );

    Ok(())
}
