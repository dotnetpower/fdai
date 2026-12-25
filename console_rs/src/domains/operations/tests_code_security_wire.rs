//! SRP split of code-security HTTP wire contract & Wave 8 UX invariant tests (`operations`).

use super::*;
use crate::build_router;
use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use std::path::PathBuf;
use tower::ServiceExt;

fn offline_state() -> AppState {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    AppState::from_repo_root(root, "http://127.0.0.1:1".to_string())
}

async fn send_oneshot(app: Router, req: Request<Body>) -> Response {
    match app.oneshot(req).await {
        Ok(resp) => resp,
        Err(never) => match never {},
    }
}

async fn read_json(resp: Response) -> Result<Value, String> {
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map_err(|e| format!("body collect failed: {e}"))?
        .to_bytes();
    serde_json::from_slice::<Value>(&bytes).map_err(|e| format!("json parse failed: {e}"))
}

#[test]
fn operations_wave8_ux_and_invariants_contract() {
    assert!(
        !TEMPLATE.contains('\u{2014}'),
        "Wave 8 W8-048 invariant: operations template must not contain raw em-dash (U+2014)"
    );

    for legacy_term in [
        "감사 원장",
        "관측 사각지대",
        "조회 전용 투영",
        "실측 투영",
        "Var HIL",
        "DB 직접 HIL",
        "철통방어",
    ] {
        assert!(
            !TEMPLATE.contains(legacy_term),
            "Wave 8 W8-049 invariant: legacy/forbidden term found in template: {legacy_term}"
        );
    }

    for required_hook in [
        "font-variant-numeric: tabular-nums",
        "data-fdai-nav-row",
        "fdai-row-focused",
        "FdaiUrlState.set",
        "fdaiAnnounce",
        "fdai-copy-chip",
        "ops-hil-copy-chips",
        "data-fdai-reltime",
        "fdai-empty-elegant",
        ":root[data-contrast=\"high\"]",
        "fdaiIsChatOpen",
        "fdaiIsDeepLinkInspectorSuppressed",
        "pagehide",
    ] {
        assert!(
            TEMPLATE.contains(required_hook),
            "Wave 8 invariant: missing required hook: {required_hook}"
        );
    }

    assert!(
        !TEMPLATE.contains("border: 1px dashed") && !TEMPLATE.contains("border-style: dashed"),
        "Wave 8 W8-056 invariant: dashed borders are prohibited"
    );
    assert!(
        TEMPLATE.contains("fdaiSetInlineInspectorContent"),
        "Wave 8 W8-053 invariant: inline inspector must preserve .cs-float-inline-head"
    );
}

#[tokio::test]
async fn code_security_hot_causal_http_wire_contracts() -> Result<(), String> {
    let app = build_router(offline_state());

    let r_hot = send_oneshot(
        app.clone(),
        Request::builder()
            .uri("/api/v1/operations/code-security/hot-attack-paths")
            .body(Body::empty())
            .map_err(|e| e.to_string())?,
    )
    .await;
    assert_eq!(r_hot.status(), StatusCode::OK);
    assert_eq!(
        r_hot
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let j_hot = read_json(r_hot).await?;
    let d_hot = &j_hot["data"];
    assert_eq!(d_hot["execution_authority"], Value::Bool(false));
    assert_eq!(d_hot["self_reward"].as_f64(), Some(0.0));
    assert_eq!(d_hot["phenomenal_consciousness_proven"], Value::Bool(false));
    assert!(d_hot["joint_counterfactual_bundles"].is_array());
    assert!(d_hot["crown_jewel_dnf_risk"].is_array());
    assert!(d_hot["readonly_probe_plans"].is_array());
    assert!(d_hot["policy_gate"]["verdict"].is_string());

    let r_ap = send_oneshot(
        app.clone(),
        Request::builder()
            .uri("/api/v1/operations/code-security/attack-paths")
            .body(Body::empty())
            .map_err(|e| e.to_string())?,
    )
    .await;
    assert_eq!(r_ap.status(), StatusCode::OK);
    let j_ap = read_json(r_ap).await?;
    assert_eq!(
        j_ap["data"]["policy_gate"]["verdict"], d_hot["policy_gate"]["verdict"],
        "policy_gate verdict must match SSOT across /attack-paths and /hot-attack-paths"
    );

    let r_pg = send_oneshot(
        app.clone(),
        Request::builder()
            .uri("/api/v1/operations/code-security/policy-gate")
            .body(Body::empty())
            .map_err(|e| e.to_string())?,
    )
    .await;
    assert_eq!(r_pg.status(), StatusCode::OK);
    let j_pg = read_json(r_pg).await?;
    assert_eq!(
        j_pg["data"]["policy_gate"]["verdict"], d_hot["policy_gate"]["verdict"],
        "policy_gate verdict must match SSOT across /policy-gate and /hot-attack-paths"
    );

    let r_cal = send_oneshot(
        app.clone(),
        Request::builder()
            .uri("/api/v1/operations/code-security/hot-calibration")
            .body(Body::empty())
            .map_err(|e| e.to_string())?,
    )
    .await;
    assert_eq!(r_cal.status(), StatusCode::OK);
    let j_cal = read_json(r_cal).await?;
    assert_eq!(j_cal["data"]["execution_authority"], Value::Bool(false));

    let r_cf = send_oneshot(
        app.clone(),
        Request::builder()
            .method("POST")
            .uri("/api/v1/operations/code-security/counterfactual-remediation")
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .map_err(|e| e.to_string())?,
    )
    .await;
    assert_eq!(r_cf.status(), StatusCode::OK);
    let j_cf = read_json(r_cf).await?;
    assert_eq!(j_cf["data"]["execution_authority"], Value::Bool(false));

    let too_many = serde_json::json!({ "attack_paths": vec![serde_json::json!({}); 201] });
    let r_big = send_oneshot(
        app.clone(),
        Request::builder()
            .method("POST")
            .uri("/api/v1/operations/code-security/counterfactual-remediation")
            .header("content-type", "application/json")
            .body(Body::from(too_many.to_string()))
            .map_err(|e| e.to_string())?,
    )
    .await;
    let j_big = read_json(r_big).await?;
    assert_eq!(j_big["data"]["error"], "attack_paths_too_large");

    let r_dr = send_oneshot(
        app.clone(),
        Request::builder()
            .method("POST")
            .uri("/api/v1/operations/code-security/hot-attack-path-drift")
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .map_err(|e| e.to_string())?,
    )
    .await;
    assert_eq!(r_dr.status(), StatusCode::OK);
    let j_dr = read_json(r_dr).await?;
    assert_eq!(j_dr["data"]["execution_authority"], Value::Bool(false));

    let r_pr = send_oneshot(
        app,
        Request::builder()
            .uri("/api/v1/operations/code-security/pipeline-readiness")
            .body(Body::empty())
            .map_err(|e| e.to_string())?,
    )
    .await;
    assert_eq!(r_pr.status(), StatusCode::OK);
    assert_eq!(
        r_pr.headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let j_pr = read_json(r_pr).await?;
    assert!(
        j_pr["data"]["specialist_auditors_total"]
            .as_u64()
            .unwrap_or(0)
            >= 100
    );
    assert!(j_pr["data"]["findings_hints_fed"].is_u64());
    assert_eq!(
        j_pr["data"]["stages_wired"].as_array().map(Vec::len),
        Some(7)
    );
    assert!(j_pr["data"]["live_pipeline"]["stage7_ab_verdict"].is_string());
    assert!(j_pr["data"]["live_pipeline"]["stage4_output_clusters"].is_u64());
    assert!(j_pr["data"]["live_pipeline"]["proof_contracts_emitted"].is_u64());
    assert!(j_pr["data"]["live_pipeline"]["ullah_gate_passed_count"].is_u64());
    assert!(j_pr["data"]["live_pipeline"]["ontology_entities_distilled"].is_u64());
    assert!(j_pr["data"]["live_pipeline"]["multilayer_rung3_baseline_risk"].is_number());
    assert!(j_pr["data"]["live_pipeline"]["stage7_brier_delta"].is_number());
    assert!(j_pr["data"]["live_pipeline"]["stage7_recall_delta_pct"].is_number());
    let active_panel = j_pr["data"]["live_pipeline"]["stage7_active_panel_id"]
        .as_str()
        .unwrap_or("");
    assert!(
        active_panel == "live-console-baseline-champion"
            || active_panel == "live-console-live-challenger",
        "SSOT A/B gate must compare distinct baseline champion vs live challenger, got {active_panel}"
    );
    assert_eq!(j_pr["data"]["execution_authority"], Value::Bool(false));
    assert_eq!(j_pr["data"]["self_reward"].as_f64(), Some(0.0));
    Ok(())
}
