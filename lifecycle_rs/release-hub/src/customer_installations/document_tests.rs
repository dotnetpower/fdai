use super::*;
use crate::installation_reports::tests::{blob_store, Blobs};
use std::sync::Arc;

const PERSON: &str = "11111111-2222-3333-4444-555555555555";
const TENANT: &str = "22222222-2222-3333-4444-555555555555";
const SUBSCRIPTION: &str = "33333333-2222-3333-4444-555555555555";

fn memory() -> DocumentRegistry {
    DocumentRegistry::beside_catalog(&Ok(None), None)
}

fn target(credential_digest: &str) -> Target<'_> {
    Target { credential_digest, tenant_id: TENANT, subscription_id: SUBSCRIPTION }
}

async fn issue(registry: &DocumentRegistry, id: &str) -> RegistryResult<Value> {
    let digest = format!("digest-{id}");
    let new = NewSerial {
        installation_id: id,
        customer_name: "Example customer",
        label: "Production",
        serial: "ABCD-EFGH-JKLM-WXYZ",
        serial_digest: &digest,
        serial_suffix: "WXYZ",
    };
    registry.issue(&new, PERSON).await
}

async fn audit(registry: &DocumentRegistry) -> Vec<(String, String, String)> {
    let rows = registry.read(|document| Ok(document.audit)).await.unwrap();
    rows.into_iter().map(|e| (e.action, e.actor, e.installation_id)).collect()
}

fn status<T: std::fmt::Debug>(result: RegistryResult<T>) -> u16 {
    result.unwrap_err().status
}

#[tokio::test]
async fn a_serial_is_issued_claimed_once_reported_and_revoked() {
    let registry = memory();
    issue(&registry, "ins-1").await.unwrap();
    let listed = registry.list(0).await.unwrap();
    assert_eq!((&listed[0]["claimed_at"], &listed[0]["serial"]), (&Value::Null, &json!("ABCD-EFGH-JKLM-WXYZ")));
    assert_eq!(status(registry.claim("digest-unknown", &target("cred")).await), 401);

    let claimed = registry.claim("digest-ins-1", &target("cred")).await.unwrap();
    assert_eq!(claimed, json!({"installation_id": "ins-1", "enrolled": true}));
    assert_eq!(registry.claim("digest-ins-1", &target("cred")).await.unwrap(), claimed, "an exact retry");
    let moved = Target { subscription_id: PERSON, ..target("cred") };
    assert_eq!(status(registry.claim("digest-ins-1", &moved).await), 401, "another subscription");
    assert_eq!(status(registry.claim("digest-ins-1", &target("other")).await), 401, "another installation");
    issue(&registry, "ins-2").await.unwrap();
    assert_eq!(status(registry.claim("digest-ins-2", &target("cred")).await), 409, "one serial for one credential");

    registry.observe("ins-1", &target("cred"), "1.0.0", "sha256:a", 1_800_000_000).await.unwrap();
    assert_eq!(status(registry.observe("ins-1", &target("other"), "1.0.0", "sha256:a", 1).await), 403);
    assert_eq!(status(registry.observe("ins-2", &target("cred"), "1.0.0", "sha256:a", 1).await), 403);
    let rows = registry.list(0).await.unwrap();
    let row = rows.as_array().unwrap().iter().find(|row| row["installation_id"] == "ins-1").unwrap();
    assert_eq!((&row["release_version"], &row["subscription_id"]), (&json!("1.0.0"), &json!(SUBSCRIPTION)));

    let first = registry.revoke("ins-1", PERSON).await.unwrap();
    assert_eq!(registry.revoke("ins-1", PERSON).await.unwrap(), first, "revoking again changes nothing");
    assert_eq!(status(registry.revoke("ins-9", PERSON).await), 404);
    assert_eq!(status(registry.claim("digest-ins-1", &target("cred")).await), 401);
    assert_eq!(status(registry.observe("ins-1", &target("cred"), "1.0.1", "sha256:b", 1).await), 403);
    assert_eq!(status(registry.delivery("cred").await), 403);
    assert_eq!(registry.installation("cred").await.unwrap(), json!({"installation": null}));
    assert_eq!(registry.history("ins-1", 0).await.unwrap().as_array().unwrap().len(), 1, "history stays");

    let entry = |action: &str, actor: &str, id: &str| (action.into(), actor.into(), id.into());
    assert_eq!(
        audit(&registry).await,
        [
            entry("issue", PERSON, "ins-1"),
            entry("claim", INSTALLATION_ACTOR, "ins-1"),
            entry("issue", PERSON, "ins-2"),
            entry("revoke", PERSON, "ins-1"),
        ]
    );
}

#[tokio::test]
async fn an_expired_serial_is_refused_but_a_claimed_one_can_be_retried() {
    let registry = memory();
    issue(&registry, "ins-1").await.unwrap();
    issue(&registry, "ins-2").await.unwrap();
    registry.claim("digest-ins-1", &target("cred")).await.unwrap();
    registry
        .change(PERSON, |document, _| {
            for row in document.installations.values_mut() {
                row.expires_at = String::from("2020-01-01T00:00:00Z");
            }
            Ok((Value::Null, Some("observe"), String::new()))
        })
        .await
        .unwrap();
    registry.claim("digest-ins-1", &target("cred")).await.unwrap();
    assert_eq!(status(registry.claim("digest-ins-2", &target("other")).await), 401);
}

#[test]
fn the_history_shows_version_changes_in_the_order_of_their_time() {
    let at = |version: &str, second: u32| Observed {
        release_version: String::from(version),
        image_digest: format!("sha256:{version}"),
        observed_at: format!("2026-12-30T00:00:{second:02}Z"),
        received_at: format!("received-{second}"),
    };
    let mut row = Installation::default();
    row.observe(at("1", 10)).unwrap();
    row.observe(at("1", 20)).unwrap();
    row.observe(at("2", 30)).unwrap();
    // A repeated and a late request change nothing that is known already.
    assert_eq!(row.observe(at("2", 30)).unwrap(), (String::from("received-30"), false));
    assert!(!row.observe(at("1", 15)).unwrap().1);
    assert_eq!(status(row.observe(at("3", 30))), 409);
    let seen: Vec<_> = row.observations.iter().map(|o| (o.release_version.as_str(), &o.observed_at[17..19])).collect();
    assert_eq!(seen, [("1", "20"), ("2", "30")]);

    let mut row = Installation::default();
    for index in 0..59 {
        row.observe(at(&index.to_string(), index)).unwrap();
    }
    assert_eq!(row.observations.len(), MAX_OBSERVATIONS);
    assert_eq!(row.observations.last().unwrap().release_version, "58");
}

#[tokio::test]
async fn an_entitlement_reaches_only_its_recipient_and_stays_after_reservation() {
    let registry = memory();
    issue(&registry, "ins-1").await.unwrap();
    registry.claim("digest-ins-1", &target("cred")).await.unwrap();
    assert_eq!(registry.delivery("cred").await.unwrap(), json!({"carrier": null}));
    assert_eq!(status(registry.recipient("ins-1").await), 404);
    let recipient = Recipient {
        installation_binding: String::from("i"),
        deployment_binding: String::from("d"),
        fingerprint: String::from("f"),
        public_key: String::from("k"),
    };
    let binding = ("i", "d", "f");
    assert_eq!(status(registry.stage("ins-1", PERSON, binding, ("one", "1"), None).await), 409);
    for _ in 0..2 {
        registry.register_recipient("ins-1", &target("cred"), &recipient).await.unwrap();
    }
    let other = Recipient { public_key: String::from("x"), ..recipient.clone() };
    assert_eq!(status(registry.register_recipient("ins-1", &target("cred"), &other).await), 409);

    assert_eq!(status(registry.stage("ins-1", PERSON, ("i", "d", "x"), ("one", "1"), None).await), 409);
    registry.stage("ins-1", PERSON, binding, ("one", "1"), None).await.unwrap();
    assert_eq!(status(registry.stage("ins-1", PERSON, binding, ("two", "2"), None).await), 409);
    registry.stage("ins-1", PERSON, binding, ("two", "2"), Some("1")).await.unwrap();
    assert_eq!(registry.delivery("cred").await.unwrap(), json!({"carrier": "two"}));
    assert_eq!(status(registry.reserve("cred", "1").await), 409);
    for _ in 0..2 {
        registry.reserve("cred", "2").await.unwrap();
    }
    assert_eq!(status(registry.stage("ins-1", PERSON, binding, ("three", "3"), Some("2")).await), 409);
    let receipt = registry.recipient("ins-1").await.unwrap();
    assert_eq!((&receipt["staged_carrier_digest"], &receipt["delivery_reserved"]), (&json!("2"), &json!(true)));
    let actions: Vec<_> = audit(&registry).await.into_iter().map(|(action, ..)| action).collect();
    assert_eq!(
        actions,
        ["issue", "claim", "register-recipient", "stage-entitlement", "stage-entitlement", "reserve-entitlement"]
    );
}

/// Three replicas of the Hub, as on Azure, that issue, claim and revoke at the same time.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replicas_that_write_at_the_same_time_lose_nothing() {
    let blobs = Arc::new(Blobs::default());
    let (store, server) = blob_store(&blobs).await;
    let replica = || Arc::new(DocumentRegistry::beside_catalog(&Ok(Some(store.clone())), None));
    let replicas = [replica(), replica(), replica()];
    let mut tasks = tokio::task::JoinSet::new();
    for (index, registry) in replicas.iter().enumerate() {
        let registry = Arc::clone(registry);
        tasks.spawn(async move {
            for round in 0..4 {
                let id = format!("ins-{index}-{round}");
                issue(&registry, &id).await.unwrap();
                registry.claim(&format!("digest-{id}"), &target(&format!("cred-{id}"))).await.unwrap();
                registry.revoke(&id, PERSON).await.unwrap();
            }
        });
    }
    while let Some(done) = tasks.join_next().await {
        done.unwrap();
    }
    let rows = replicas[0].list(0).await.unwrap();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 12);
    assert!(rows.iter().all(|row| row["claimed_at"].is_string() && row["revoked_at"].is_string()));
    assert_eq!(audit(&replicas[1]).await.len(), 36, "every change is in the audit record");

    // Only one of the replicas can redeem the same serial for its installation.
    issue(&replicas[0], "ins-race").await.unwrap();
    let (a, b, c) = (target("a"), target("b"), target("c"));
    let results = tokio::join!(
        replicas[0].claim("digest-ins-race", &a),
        replicas[1].claim("digest-ins-race", &b),
        replicas[2].claim("digest-ins-race", &c),
    );
    let accepted = [results.0, results.1, results.2].into_iter().filter(Result::is_ok).count();
    assert_eq!(accepted, 1);
    server.abort();
}

#[tokio::test]
async fn requests_without_an_account_are_limited_for_each_minute() {
    let registry = memory();
    let minute = now_unix_secs() / 60;
    for _ in 0..MAX_CLAIMS_PER_MINUTE {
        registry.admit(true).await.unwrap();
    }
    let refused = registry.admit(true).await;
    if now_unix_secs() / 60 == minute {
        assert_eq!(status(refused), 429);
        registry.admit(false).await.unwrap();
    }
}
