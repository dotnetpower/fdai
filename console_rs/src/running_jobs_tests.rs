// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::repos::test_graph::TestGraph;

#[test]
fn a_job_without_its_console_is_interrupted_and_a_finished_one_stays() {
    let saved = || json!({ "job_id": "a", "status": "running", "steps": [{ "status": "completed" }, { "status": "running" }] });
    let gone = now(String::new(), saved(), &Value::Null).job;
    assert_eq!((gone["status"].as_str(), gone["steps"][1]["status"].as_str()), (Some("interrupted"), Some("interrupted")));
    assert_eq!(gone["steps"][0]["status"], "completed");
    let done = json!({ "job_id": "a", "status": "failed" });
    assert_eq!(now(String::new(), done.clone(), &Value::Null).job, done);
    // A prepared bundle is no job.
    let bundle = json!({ "status": "bundle_ready_to_apply" });
    assert_eq!(now(String::new(), bundle.clone(), &Value::Null).job, bundle);

    let working = json!({ "job_id": "a", "progress": { "job_id": "a", "status": "running", "succeeded_count": 2 }, "stop": "a" });
    let shown = now(String::new(), saved(), &working);
    assert_eq!((shown.job["succeeded_count"].as_i64(), shown.stopping), (Some(2), true));
    let earlier = json!({ "job_id": "a", "stop": "earlier" });
    assert!(!now(String::new(), saved(), &earlier).stopping);
}

/// Each start has its own handle, as each Console has. Run it with `scripts/automation/with-local-test-database.sh`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a disposable PostgreSQL server"]
async fn one_job_works_on_a_target_and_any_console_sees_and_stops_it() {
    let graph = TestGraph::create("running_jobs", &[], &[]).await;
    graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())").await;
    let (one, two) = (graph.writable(), graph.writable());
    graph.run("INSERT INTO state_kv (key, value) VALUES ('job:a_b', '{\"job_id\": \"j1\", \"status\": \"running\"}'), ('job:aXb', '{}')").await;

    let running = RunningJob::start(&one, "aks:a_b", "j1").await.unwrap().unwrap();
    assert!(RunningJob::start(&two, "aks:a_b", "j2").await.unwrap().is_none(), "the same target");
    assert!(RunningJob::start(&one, "aks:a_b", "j2").await.unwrap().is_none(), "the same Console");
    assert!(RunningJob::start(&one, "aks:a_b", "j1").await.unwrap().is_none(), "two clicks in one second");
    let other = RunningJob::start(&two, "aks:a_bc", "j3").await.unwrap().unwrap();

    running.show(json!({ "job_id": "j1", "status": "running", "succeeded_count": 1 }));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let seen = saved_jobs(&two, "job:a_b", 5).await.unwrap();
    assert_eq!((seen.len(), seen[0].job["succeeded_count"].as_i64(), seen[0].stopping), (1, Some(1), false));

    assert!(ask_to_stop(&two, Which::Target("aks:a_b")).await.unwrap());
    assert!(!ask_to_stop(&two, Which::Job("unknown")).await.unwrap());
    assert!(saved_jobs(&two, "job:a_b", 5).await.unwrap()[0].stopping);
    tokio::time::sleep(SIGN_EVERY + Duration::from_millis(500)).await;
    assert!(running.stop_flag().load(Ordering::SeqCst));
    assert!(!other.stop_flag().load(Ordering::SeqCst), "only the one that was meant");

    drop(running);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(saved_jobs(&two, "job:a_b", 5).await.unwrap()[0].job["status"], "interrupted");
    let next = RunningJob::start(&two, "aks:a_b", "j2").await.unwrap().expect("free at once");
    tokio::time::sleep(SIGN_EVERY + Duration::from_millis(500)).await;
    assert!(!next.stop_flag().load(Ordering::SeqCst), "the earlier request is not for this job");

    // Its Console gives no sign for two minutes, and another job takes the target.
    graph.run("UPDATE state_kv SET updated_at = now() - interval '121 seconds' WHERE key = 'runtime:job:aks:a_b'").await;
    let later = RunningJob::start(&one, "aks:a_b", "j4").await.unwrap().expect("nobody works on it");
    tokio::time::sleep(SIGN_EVERY + Duration::from_millis(500)).await;
    assert!(next.stop_flag().load(Ordering::SeqCst), "the one that lost it stops");
    drop((next, later, other));
    tokio::time::sleep(Duration::from_millis(300)).await;
    graph.remove().await;
}
