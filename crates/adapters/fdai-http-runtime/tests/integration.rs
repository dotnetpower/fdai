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

    assert!(enforce_hub_remote_auth(&auth, &lh_policy, &headers, &Method::GET, "/setup", false).await.is_ok());
    assert!(enforce_hub_remote_auth(&auth, &lh_policy, &headers, &Method::GET, "/setup/setup.js", false).await.is_ok());

    for (pol, method, path, is_rh) in [
        (&rh_policy, Method::GET, "/v1/downloads/FDAI-HUB/linux-x86_64", true),
        (&rh_policy, Method::GET, "/v1/downloads/FDAI-HUB/", true),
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
async fn rule_activation_enforces_mandatory_critical_and_high_severities() {
    assert!(is_mandatory_rule_severity("critical"));
    assert!(is_mandatory_rule_severity("High"));
    assert!(is_mandatory_rule_severity("긴급"));
    assert!(is_mandatory_rule_severity("높음"));
    assert!(!is_mandatory_rule_severity("medium"));
    assert!(!is_mandatory_rule_severity("low"));
    assert!(!is_mandatory_rule_severity("보통"));

    let store = RuntimeStateStore::open(None);

    let denied_crit = store
        .set_rule_activation(RuleActivationUpdate {
            rule_id: "RULE-SRE-014",
            enabled: false,
            mode: Some("Disabled"),
            severity: "critical",
            actor_subject_id: "admin@corp",
            reason: "attempt disable critical",
            now_iso: "2026-11-26T10:00:00Z",
        })
        .await;
    assert_eq!(denied_crit.err(), Some("mandatory_severity_cannot_be_disabled"));

    let denied_high = store
        .set_rule_activation(RuleActivationUpdate {
            rule_id: "RULE-SEC-041",
            enabled: false,
            mode: Some("Disabled"),
            severity: "High",
            actor_subject_id: "admin@corp",
            reason: "attempt disable high",
            now_iso: "2026-11-26T10:00:01Z",
        })
        .await;
    assert_eq!(denied_high.err(), Some("mandatory_severity_cannot_be_disabled"));

    let disabled_med = store
        .set_rule_activation(RuleActivationUpdate {
            rule_id: "RULE-COST-011",
            enabled: false,
            mode: None,
            severity: "medium",
            actor_subject_id: "admin@corp",
            reason: "maintenance window",
            now_iso: "2026-11-26T10:00:02Z",
        })
        .await;
    assert!(disabled_med.is_ok());
    if let Ok(rec) = disabled_med {
        assert!(!rec.enabled);
        assert!(!rec.mandatory_active);
        assert_eq!(rec.mode, "Disabled");
    }

    let enabled_med = store
        .set_rule_activation(RuleActivationUpdate {
            rule_id: "RULE-COST-011",
            enabled: true,
            mode: Some("Enforce"),
            severity: "medium",
            actor_subject_id: "admin@corp",
            reason: "",
            now_iso: "2026-11-26T10:00:03Z",
        })
        .await;
    assert!(enabled_med.is_ok());
    if let Ok(rec) = enabled_med {
        assert!(rec.enabled);
        assert_eq!(rec.mode, "Enforce");
    }

    let enforced = store
        .enforce_mandatory_rules(
            &[
                (String::from("RULE-SRE-014"), String::from("critical")),
                (String::from("RULE-SEC-041"), String::from("high")),
                (String::from("RULE-COST-011"), String::from("medium")),
            ],
            "admin@corp",
            "2026-11-26T10:00:04Z",
        )
        .await;
    assert_eq!(enforced, 2);
    let snap = store.rule_activations_snapshot().await;
    assert!(snap.get("RULE-SRE-014").map(|r| r.enabled && r.mandatory_active).unwrap_or(false));
    assert!(snap.get("RULE-SEC-041").map(|r| r.enabled && r.mandatory_active).unwrap_or(false));
}
