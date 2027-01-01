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
        Done::for_test(Own::Act("ai-account"), operations_of("al-08")[0], &account(), &[T0, T0 + 1_000, T0 + 50_000]),
        Done::for_test(Own::Role("Reader"), operations_of("al-06")[0], "/x", &[T0]),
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

const ALERTS: &str = "SELECT coalesce(string_agg(concat_ws('|', lower(value->>'severity'), substring(value->>'observation' from '\\[acts.*')), ' ' ORDER BY key), '') \
                      FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";

fn reading(at: i64) -> MandatoryControlFinding {
    finding("ex-03", &format!("{GROUP}/providers/microsoft.app/containerapps/fdai-ca-web"), at)
}

fn read_by(update: Option<&str>, at: i64) -> Done {
    let mut act = Done::for_test(Own::Act("app-secrets"), APP_SECRETS, &target(&reading(at)), &[at]);
    act.update = update.map(str::to_string);
    act
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_reading_waits_for_its_update_and_is_told_when_none_comes() {
    with_test_database(|db| async move {
        let now = crate::mandatory_monitoring_observer::current_unix_ms();
        let (first, second, old, stranger) = (reading(now - 60_000), reading(now - 50_000), reading(now - WAIT_MS), reading(now - 40_000));
        let state = state_on(db.cfg.clone());
        *state.may_be_update.write().await = [&first, &second, &old].map(|f| read_by(None, f.event_time_ms)).to_vec();
        state.enqueue_findings(&[first.clone(), second.clone(), old.clone(), stranger.clone()]).await;
        {
            let log = state.dispatch_log.lock().await;
            assert_eq!((log.pending.clone(), log.held.len()), (vec![old, stranger], 2), "only what an update can still explain waits");
        }

        // The wait survives a restart. The update explains the first one, and nothing explains the second.
        let restarted = state_on(db.cfg.clone());
        assert!(restarted.hydrate_from_persistence().await);
        restarted.dispatch_log.lock().await.pending.clear();
        *restarted.may_be_update.write().await = vec![read_by(None, second.event_time_ms)];
        *restarted.installation.write().await = vec![read_by(Some("c-pull"), first.event_time_ms)];
        restarted.enqueue_findings(&[first.clone()]).await;
        assert!(restarted.dispatch_log.lock().await.pending.is_empty());
        assert_eq!(db.scalar(ALERTS).await, "low|[acts_done=1; acts=app-secrets:1]");
        restarted.may_be_update.write().await.clear();
        restarted.enqueue_findings(&[]).await;
        let log = restarted.dispatch_log.lock().await;
        assert_eq!((log.pending.clone(), log.held.len()), (vec![second], 0));
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn several_reads_of_one_work_add_to_one_alert() {
    with_test_database(|db| async move {
        let state = state_on(db.cfg.clone());
        *state.installation.write().await = [(Some("c-1"), T0), (Some("c-1"), T0 + 1_000), (Some("c-2"), T0 + 2_000)].map(|(update, at)| read_by(update, at)).to_vec();
        state.enqueue_findings(&[reading(T0)]).await;
        state.enqueue_findings(&[reading(T0 + 1_000)]).await;
        assert_eq!(db.scalar(ALERTS).await, "low|[acts_done=2; acts=app-secrets:2]");
        state.enqueue_findings(&[reading(T0 + 2_000)]).await;
        let count = "SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
        assert_eq!(db.scalar(count).await, "2", "another update has its own");
        assert!(state.dispatch_log.lock().await.pending.is_empty());
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_act_of_another_installation_joins_its_one_alert_and_an_unknown_one_stays() {
    with_test_database(|db| async move {
        let group = "/subscriptions/00000000-0000-0000-0000-0000000000bb/resourcegroups/rg-two";
        let act = |group: &str| Done::for_test(Own::Act("ai-account"), operations_of("al-08")[0], &format!("{group}/providers/microsoft.cognitiveservices/accounts/oai"), &[T0]);
        let elsewhere = group.replace("rg-two", "rg-three");
        let row = json!({ "by": "a1", "caller": "a@example.com", "group": group, "parts": [], "is_mixed": false, "acts": {},
                          "created_ms": crate::mandatory_monitoring_observer::current_unix_ms() });
        db.query(&format!("INSERT INTO state_kv (key, value) VALUES ('runtime:other-installation:' || left(encode(sha256('{group}'), 'hex'), 24), '{row}'::jsonb)")).await;
        let state = state_on(db.cfg.clone());
        *state.other_installations.write().await = vec![(group.to_string(), act(group)), (elsewhere.clone(), act(&elsewhere))];
        let found = |group: &str| finding("al-08", &act(group).path, T0);
        state.enqueue_findings(&[found(group), found(&elsewhere)]).await;
        assert_eq!(state.dispatch_log.lock().await.pending, [found(&elsewhere)], "its row is gone, so it has its own alert");
        let log = state.dispatch_log.lock().await;
        assert!(is_told(&log, &found(group)) && !is_told(&log, &found("/subscriptions/x/resourcegroups/rg-new")), "a look at the past must not tell it again");
        drop(log);
        let alerts = "SELECT string_agg(concat_ws('|', value->>'category', lower(value->>'severity'), substring(value->>'observation' from 'acts=.*')), ' ') FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
        assert_eq!(db.scalar(alerts).await, "fdai_other_installation|critical|acts=ai-account:1]");
    })
    .await;
}
