// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Judges real test events: reads Azure as the service does and prints what it finds.
//! Nothing is saved or sent: the test has no database and no alert address.
use std::collections::BTreeSet;
use std::time::Duration;

use super::lanes::{LANE_BASELINE, LANE_FAST};
use super::*;

/// `FDAI_LIVE_EVENTS_MINUTES` is how long to watch and `FDAI_LIVE_EVENTS_MATCH` names parts of the
/// names of the test resources, separated by commas. Subscription and workspace come from the variables of the service.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "reads a real subscription"]
async fn watch_real_test_events() {
    let Ok(part) = std::env::var("FDAI_LIVE_EVENTS_MATCH") else {
        return println!("skipped: FDAI_LIVE_EVENTS_MATCH is not set");
    };
    let part = part.to_lowercase();
    for name in ["FDAI_DATABASE_URL", "FDAI_STATE_STORE_DSN", "FDAI_MANDATORY_OBSERVER_PG_DSN", "FDAI_TEAMS_OPS_ENDPOINT"] {
        assert!(std::env::var_os(name).is_none(), "{name} must not be set");
    }
    let minutes: u64 = std::env::var("FDAI_LIVE_EVENTS_MINUTES").ok().and_then(|v| v.parse().ok()).unwrap_or(10);
    let state = MandatoryMonitoringObserverState::from_env();
    let started = std::time::Instant::now();
    let mut told = BTreeSet::new();
    let mut round = 0_u64;
    while started.elapsed() < Duration::from_secs(minutes * 60) {
        for lane in [LANE_FAST, LANE_BASELINE] {
            if lane == LANE_BASELINE && round % 2 == 1 {
                continue;
            }
            let Some(report) = state.run_lane_once(lane).await else {
                println!("{lane}: no report");
                continue;
            };
            for f in &report.findings {
                let text = format!("{} {} {}", f.target_resource, f.actor, f.evidence.join(" ")).to_lowercase();
                let ours = f.status == MandatoryEvaluationStatus::Violated && part.split(',').any(|p| text.contains(p));
                if ours && told.insert((f.control_id.clone(), f.target_resource.clone(), f.event_time_ms)) {
                    let late = (current_unix_ms() - f.event_time_ms) / 60_000;
                    println!("FOUND {} after {late} min: {} [{}]", f.control_id, f.title_en, f.target_resource);
                }
            }
            if let Some(status) = state.lane_status.read().await.get(lane) {
                println!("{lane}: {} ms, errors {:?}", status.last_duration_ms, status.source_errors);
            }
        }
        round += 1;
        tokio::time::sleep(Duration::from_secs(120)).await;
    }
}
