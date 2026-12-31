// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::super::persistence::MandatoryObserverPersistence;
use super::super::MandatoryMonitoringObserverConfig;
use super::*;
use crate::test_database::with_test_database;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryControlFinding;
use fdai_http_runtime::serde_json::{from_value, json};

const T0: i64 = 1_767_225_600_000;
const GROUP: &str = "/subscriptions/sub-1/resourcegroups/rg-fdai";

fn account() -> String {
    format!("{GROUP}/providers/microsoft.cognitiveservices/accounts/oai-fdai")
}

fn finding(control: &str, target: &str, at: i64) -> MandatoryControlFinding {
    from_value(json!({
        "control_id": format!("fdai.mon.{control}"), "priority": "high", "severity": "critical", "channel": "teams_only",
        "direct_azure_alert_sms": false, "status": "violated", "actor": "installer@example.com", "source_ip": "", "target_resource": target,
        "subscription_id": "sub-1", "event_time_ms": at, "title_en": "x", "title_ko": "x", "evidence": [], "governance_proposal_hint": null
    }))
    .expect("a finding")
}

fn state_on(cfg: fdai_http_runtime::pg_adapter::PgConnectionConfig) -> MandatoryMonitoringObserverState {
    MandatoryMonitoringObserverState::new_with_persistence(MandatoryMonitoringObserverConfig::from_env(), MandatoryObserverPersistence::for_test(cfg))
}

fn done() -> Vec<Done> {
    vec![
        Done::for_test(Own::Act("ai-account"), operation_of("al-08"), &account(), &[T0, T0 + 1_000, T0 + 50_000]),
        Done::for_test(Own::Role("Reader"), operation_of("al-06"), "/x", &[T0]),
    ]
}

#[test]
fn only_the_same_act_at_the_same_time_belongs_to_the_installation() {
    let own = |f: &MandatoryControlFinding| own_act(f, &done()).is_some();
    let target = account().replace("oai-fdai", "OAI-FDAI/");
    assert!(own(&finding("al-08", &target, T0 + 50_000)) && own(&finding("al-08", &target, T0 + 1_000)));
    assert!(!own(&finding("al-08", &target, T0 + 20_000)), "somebody else during the act");
    assert!(!own(&finding("al-08", &account().replace("oai-fdai", "oai-other"), T0)));
    for other in ["al-20", "al-06", "al-10", "ex-03", ""] {
        assert!(!own(&finding(other, &account(), T0)), "{other}");
    }
    let mut calm = finding("al-08", &account(), T0);
    calm.status = MandatoryEvaluationStatus::Compliant;
    assert!(!own(&calm));
}

#[tokio::test]
async fn without_a_database_every_alert_stays() {
    let state = MandatoryMonitoringObserverState::new(MandatoryMonitoringObserverConfig::from_env());
    *state.installation.write().await = done();
    state.enqueue_findings(&[finding("al-08", &account(), T0)]).await;
    assert_eq!(state.dispatch_log.lock().await.pending.len(), 1);
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_acts_of_the_installation_are_one_low_alert_and_the_rest_is_critical() {
    with_test_database(|db| async move {
        let state = state_on(db.cfg.clone());
        *state.installation.write().await = done();
        let own = [finding("al-08", &account(), T0 + 50_000), finding("al-06", "/x", T0)];
        let other = finding("al-08", &account(), T0 + 20_000);
        state.enqueue_findings(&[own.to_vec(), vec![other.clone()]].concat()).await;
        assert_eq!(state.dispatch_log.lock().await.pending, [other]);
        let alerts = "SELECT coalesce(string_agg(concat_ws('|', value->>'category', lower(value->>'severity'), substring(value->>'observation' from '\\[acts.*')), ' '), '') \
                      FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
        assert_eq!(db.scalar(alerts).await, "fdai_installation_acts|low|[acts_done=2; acts=ai-account:1,strong-role:1]");

        // A later read no longer has the start of the act, also after a restart.
        let restarted = state_on(db.cfg.clone());
        assert!(restarted.hydrate_from_persistence().await);
        restarted.dispatch_log.lock().await.pending.clear();
        restarted.enqueue_findings(&own).await;
        assert!(restarted.dispatch_log.lock().await.pending.is_empty());
        assert_eq!(db.scalar(alerts).await, "fdai_installation_acts|low|[acts_done=2; acts=ai-account:1,strong-role:1]");
    })
    .await;
}
