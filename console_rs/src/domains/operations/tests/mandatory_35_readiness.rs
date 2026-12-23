use super::*;

#[tokio::test]
async fn mandatory_monitoring_readiness_endpoint_surfaces_policy_caveats_offline() -> Result<(), String> {
    let mut state = state_for_url(String::from("http://127.0.0.1:1"));
    state.db = crate::db::DbHandle::from_dsn_opt(None, false);
    let app = build_router(state);
    let req = Request::builder()
        .uri("/api/v1/operations/mandatory-monitoring-readiness")
        .body(Body::empty())
        .map_err(|e| e.to_string())?;
    let resp = send_oneshot(app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = read_json(resp).await?;
    assert_eq!(body["false_healthy_blocked"], true);
    assert_eq!(body["live_observer_connected"], false);
    assert_eq!(body["overall_status"], "offline_catalog_only");
    assert_eq!(body["total_controls_registered"], 35);
    let controls = body["controls"].as_array().ok_or("missing controls array")?;
    assert_eq!(controls.len(), 35);
    let advisories = body["advisories"].as_array().ok_or("missing advisories array")?;
    assert!(
        advisories
            .iter()
            .any(|a| a["code"] == "kudu_artifact_probe_disabled_by_policy"),
        "expected kudu_artifact_probe_disabled_by_policy advisory"
    );
    assert!(
        advisories
            .iter()
            .any(|a| a["code"] == "prereq_entra_p2_identity_protection"),
        "expected Entra P2 prerequisite advisory"
    );
    for token in [
        "mandatory35ReadinessCard",
        "mandatory35AdvisoriesList",
        "mandatory35ControlsBody",
        "/api/v1/operations/mandatory-monitoring-readiness",
    ] {
        assert!(
            TEMPLATE.contains(token),
            "operations template missing mandatory 35 readiness UI token: {token}"
        );
    }
    Ok(())
}
