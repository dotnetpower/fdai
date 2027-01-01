// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_http_runtime::axum::http::{HeaderMap, Method, StatusCode};
use fdai_http_runtime::state_store::{
    is_mandatory_rule_severity, RuleActivationUpdate, RuntimeStateStore,
};
use fdai_http_runtime::{enforce_hub_remote_auth, HubRemotePolicy, OperatorAuthenticator};
use std::collections::{BTreeMap, BTreeSet};

fn remote_policy(service_id: &str, public_catalog_export: bool) -> HubRemotePolicy {
    HubRemotePolicy {
        service_id: service_id.to_string(),
        remote_origin: Some(String::from("https://hub.example.com")),
        tenant_id: Some(String::from("00000000-0000-0000-0000-000000000000")),
        audience: Some(String::from("00000000-0000-4000-8000-000000000001")),
        spa_client_id: None,
        operator_scope: None,
        operator_ids: BTreeSet::new(),
        viewer_ids: BTreeSet::new(),
        serial_issuer_ids: BTreeSet::new(),
        public_catalog_export,
        allowed_hosts: BTreeSet::new(),
        redirect_hosts: BTreeSet::new(),
        metrics_bearer: None,
        agent_role: String::from("Agent.Access"),
        service_role: String::from("Catalog.Read"),
        service_object_ids: BTreeSet::new(),
        publisher_role: String::from("Release.Publish"),
        publisher_object_ids: BTreeSet::new(),
        agent_bindings: BTreeMap::new(),
    }
}

#[tokio::test]
async fn remote_auth_allows_safe_release_hub_downloads_and_blocks_traversal_and_lifecycle_setup(
) -> Result<(), String> {
    let auth = OperatorAuthenticator::from_env_map(&BTreeMap::new(), None)
        .map_err(|e| format!("{e:?}"))?;
    let headers = HeaderMap::new();
    let rh_policy = remote_policy("release-hub", true);
    let lh_policy = remote_policy("hub", true);

    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/install", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/install.sh", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/install.ps1", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::HEAD, "/install.ps1", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::HEAD, "/v1/downloads/", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/index.css", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/fdai-log-win", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/fdai-log-win/", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::HEAD, "/v1/downloads/fdai-log-win/", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/manifest", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/manifest.sig", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/checksums.txt", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/fdai-hub/linux-x86_64", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/fdaictl/windows-x86_64", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::HEAD, "/v1/downloads/fdaictl/windows-x86_64", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/fdai-log-win/windows-x86_64", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/fdai-log-win/windows-x86_64-zip", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::HEAD, "/v1/downloads/fdai-log-win/windows-x86_64-zip", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/fdai-log-win/fdai-log-win-0.1.1-windows-x86_64.exe", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, "/v1/downloads/fdai-log-win/fdai-log-win-0.1.1-windows-x86_64.zip", true).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::HEAD, "/v1/downloads/fdai-log-win/fdai-log-win-0.1.1-windows-x86_64.zip", true).await.is_ok());

    let data = "/v1/vulnerability-data/2026.12.30.2/fdai-vulnerability-data-2026.12.30.2.tar.gz";
    for path in [
        "/v1/vulnerability-data",
        "/v1/vulnerability-data/public-key",
        data,
        &format!("{data}.sha256"),
        &format!("{data}.sha256.sig"),
    ] {
        assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::GET, path, true).await.is_ok(), "{path}");
        assert!(enforce_hub_remote_auth(&auth, &rh_policy, &headers, &Method::POST, path, true).await.is_err(), "{path}");
        assert!(enforce_hub_remote_auth(&auth, &lh_policy, &headers, &Method::GET, path, false).await.is_err(), "{path}");
    }

    assert!(enforce_hub_remote_auth(&auth, &lh_policy, &headers, &Method::GET, "/setup", false).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &lh_policy, &headers, &Method::GET, "/setup/setup.js", false).await.is_ok());

    for (pol, method, path, is_rh) in [
        (&rh_policy, Method::GET, "/v1/downloads/FDAI-HUB/linux-x86_64", true),
        (&rh_policy, Method::GET, "/v1/downloads/FDAI-HUB/", true),
        (&rh_policy, Method::GET, "/v1/vulnerability-data-private", true),
        (&rh_policy, Method::GET, "/v1/vulnerability-data/2026.12.30/other.tar.gz", true),
        (&rh_policy, Method::GET, "/v1/vulnerability-data/../fdai-vulnerability-data-...tar.gz", true),
        (&rh_policy, Method::GET, "/v1/vulnerability-data/2026.12.30/fdai-vulnerability-data-2026.12.29.tar.gz", true),
        (&rh_policy, Method::GET, "/v1/downloads/fdai-hub/linux-x86_64/extra", true),
        (&rh_policy, Method::GET, "/v1/downloads/fdai-log-win/.hidden", true),
        (&rh_policy, Method::GET, "/v1/downloads/fdai-log-win/bad..name.zip", true),
        (&rh_policy, Method::GET, "/v1/downloads/fdai-log-win/trailing.", true),
        (&rh_policy, Method::GET, "/v1/downloads/fdai-log-win/UPPER.EXE", true),
        (&rh_policy, Method::GET, "/v1/downloads/..%2fetc/passwd", true),
        (&rh_policy, Method::POST, "/v1/downloads/", true),
        (&rh_policy, Method::POST, "/v1/downloads/fdai-log-win/", true),
        (&rh_policy, Method::POST, "/install", true),
        (&rh_policy, Method::POST, "/install.ps1", true),
        (&lh_policy, Method::POST, "/setup", false),
        (&lh_policy, Method::GET, "/setup/api/status", false),
        (&lh_policy, Method::POST, "/setup/api/actions", false),
    ] {
        let res = enforce_hub_remote_auth(&auth, pol, &headers, &method, path, is_rh).await;
        assert_eq!(res.err().map(|e| e.0), Some(StatusCode::UNAUTHORIZED));
    }
    Ok(())
}

#[tokio::test]
async fn a_person_turns_a_rule_of_any_severity_off_and_on() {
    for severe in ["critical", "High", "긴급", "높음"] {
        assert!(is_mandatory_rule_severity(severe));
    }
    for other in ["medium", "low", "보통"] {
        assert!(!is_mandatory_rule_severity(other));
    }

    let store = RuntimeStateStore::open(None);

    for (rule_id, severity) in [("RULE-SRE-014", "critical"), ("RULE-COST-011", "medium")] {
        for enabled in [false, true] {
            let saved = store
                .set_rule_activation(RuleActivationUpdate {
                    rule_id,
                    enabled,
                    mode: None,
                    severity,
                    actor_subject_id: "admin@corp",
                    reason: "",
                    now_iso: "2026-11-26T10:00:00Z",
                })
                .await;
            assert_eq!((saved.enabled, saved.mode.as_str()), (enabled, if enabled { "Enforce" } else { "Disabled" }));
            let listed = store.rule_activations_snapshot().await;
            assert_eq!(listed.get(rule_id).map(|r| r.enabled), Some(enabled));
        }
    }
}
