// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Mandatory monitoring definitions: catalog contract, API and Rules screen wiring.

use super::mandatory_catalog::{mandatory_definitions, Tier};
use super::part1_ruleslistcacheentry::TEMPLATE;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    mandatory_control_ids, mandatory_control_tier, MandatoryControlTier,
};
use serde_json::Value;
use tower::ServiceExt;

#[test]
fn catalog_matches_the_engine_controls_order_and_tiers() -> Result<(), String> {
    let definitions = mandatory_definitions()?;
    let ids: Vec<&str> = definitions.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, mandatory_control_ids());
    assert_eq!(ids.len(), 50);
    let core = definitions.iter().filter(|d| d.tier == Tier::Core).count();
    assert_eq!((core, ids.len() - core), (35, 15));
    for d in definitions {
        let engine = mandatory_control_tier(&d.id).ok_or("control unknown to the engine")?;
        assert_eq!(
            d.tier == Tier::Core,
            engine == MandatoryControlTier::Core,
            "{}",
            d.id
        );
    }
    Ok(())
}

#[test]
fn every_definition_is_complete_in_both_languages() -> Result<(), String> {
    for d in mandatory_definitions()? {
        for (name, value) in [
            ("title_en", &d.title_en),
            ("title_ko", &d.title_ko),
            ("criteria_en", &d.criteria_en),
            ("criteria_ko", &d.criteria_ko),
            ("risk_en", &d.risk_en),
            ("risk_ko", &d.risk_ko),
            ("priority", &d.priority),
            ("rollout_mode", &d.rollout_mode),
        ] {
            assert!(!value.trim().is_empty(), "{} has no {name}", d.id);
        }
        for text in [&d.title_en, &d.criteria_en, &d.risk_en] {
            assert!(text.is_ascii(), "{} is not English: {text}", d.id);
        }
        // The Rules screen groups the controls by exactly these subjects.
        assert!(
            ["account", "secret", "net", "ai", "app", "guard"].contains(&d.group.as_str()),
            "{} has an unknown subject",
            d.id
        );
        assert!(!d.data_sources.is_empty(), "{} has no data source", d.id);
        assert_eq!(
            d.detections.len(),
            d.existing_det_refs.len(),
            "{} refers to a detection without a name",
            d.id
        );
        assert!(d
            .detections
            .iter()
            .all(|x| x.rule_id.starts_with("sub-shield.") && !x.title_ko.is_empty()));
        // The Rules screen has a label and a filter for exactly these areas.
        assert!(
            ["activity_log", "periodic_query", "extended"].contains(&d.section.as_str()),
            "{} has an unknown section",
            d.id
        );
    }
    Ok(())
}

#[tokio::test]
async fn definitions_api_derives_counts_and_stays_out_of_the_rule_list() -> Result<(), String> {
    let mut state = crate::AppState::from_repo_root(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."),
        String::from("http://127.0.0.1:1"),
    );
    state.db = crate::db::DbHandle::from_dsn_opt(None, false);
    let request = Request::builder()
        .uri("/api/v1/governance/mandatory-controls")
        .body(Body::empty())
        .map_err(|e| e.to_string())?;
    let Ok(response) = super::router().with_state(state).oneshot(request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .map_err(|e| e.to_string())?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    assert_eq!(body["total"], 50);
    assert_eq!(
        body["tiers"],
        serde_json::json!({ "core": 35, "extended": 15 })
    );
    let al24 = body["controls"]
        .as_array()
        .and_then(|list| list.iter().find(|c| c["id"] == "fdai.mon.al-24"))
        .ok_or("al-24 missing")?;
    assert_eq!(al24["tier"], "extended");
    assert_eq!(al24["section"], "activity_log");
    assert_eq!(al24["detections"][0]["id"], "DET-075");
    assert!(al24.get("total_rules").is_none());
    Ok(())
}

#[test]
fn rules_screen_has_a_separate_mandatory_view_with_a_deep_link() {
    for token in [
        "[\"watch\", [\"필수 관제\", \"Mandatory monitoring\"]]",
        "function watchTab()",
        "`${GOV}mandatory-controls`",
        // The links that other screens and older messages hold.
        "standard === \"mandatory-monitoring\" || get(\"view\") === \"mandatory\"",
        "get(\"control\")",
        "window.fdaiMandatoryMonitoring = (() =>",
    ] {
        assert!(
            TEMPLATE.contains(token),
            "governance template is missing {token}"
        );
    }
}
