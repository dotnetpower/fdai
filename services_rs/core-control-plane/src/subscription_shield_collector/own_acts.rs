// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Acts of the installation of FDAI in the Activity Log that the shield reads.
//!
//! The shield looks for chains: somebody gives roles, creates an AI account, and touches the network within
//! minutes. An installation of FDAI does exactly this. `install_roles` proves such an act from its own
//! records, one by one, and only then the shield leaves the act out. All other acts of the same account at the
//! same time still count, and other parts of Core tell about the installation in low alerts.

use std::sync::{Mutex, PoisonError};

use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::Value;

use crate::azure_log_observer::defender_protection::{prove, ProtectionWrite};
use crate::azure_log_observer::install_roles::{confirm, installed, Done, InstallRecord, Installed};
use crate::mandatory_monitoring_observer::persistence::MandatoryObserverPersistence;
use crate::mandatory_monitoring_observer::telemetry_source::SourceFuture;

const MOST_ACTS: usize = 200;
/// The end of an act can show this much later than its start.
const LOG_IS_LATE_MS: i64 = 10 * 60_000;

/// The window of a later read can begin between the start and the end of an act.
static PROVEN: Mutex<Vec<Done>> = Mutex::new(Vec::new());

pub(super) async fn leave_out(events: &mut Vec<Value>, now_ms: i64) {
    let records: Vec<InstallRecord> = events.iter().filter_map(|event| InstallRecord::read(event).map(|record| *record)).collect();
    if records.is_empty() {
        return;
    }
    let persistence = MandatoryObserverPersistence::from_env();
    let Some(config) = persistence.pg_config() else { return };
    let installed = installed(config).await;
    let (new, waiting) = confirm(config, &records, now_ms).await;
    let mut proven = PROVEN.lock().unwrap_or_else(PoisonError::into_inner);
    for act in new {
        if proven.len() < MOST_ACTS && !proven.contains(&act) {
            proven.push(act);
        }
    }
    let kept = without_own(std::mem::take(events), &[proven.as_slice(), &waiting].concat(), &installed.as_ref().map_or_else(Vec::new, |installed| open_acts(&records, installed, now_ms)));
    *events = kept;
}

/// Leaves out the protection of an AI account that Microsoft Defender for Cloud provably turned on.
pub(super) async fn leave_out_protection(events: &mut Vec<Value>, arm_base: &str, token: &str) {
    let writes: Vec<ProtectionWrite> = events.iter().filter_map(ProtectionWrite::read).collect();
    if writes.is_empty() {
        return;
    }
    let get = |path: String| -> SourceFuture<'_, Value> {
        Box::pin(async move { super::send_arm_json(Method::GET, &format!("{arm_base}{path}"), token, None).await })
    };
    prove(&get, &writes).await;
    events.retain(|event| !ProtectionWrite::read(event).is_some_and(|write| write.is_proven()));
}

/// Correlations of acts of the installation that did not end yet. The next read shows whether they are proven.
fn open_acts<'a>(records: &'a [InstallRecord], installed: &Installed, now_ms: i64) -> Vec<&'a str> {
    let is_step = |record: &&InstallRecord| matches!(record.status.as_str(), "started" | "accepted");
    let ends = |step: &InstallRecord| records.iter().any(|one| one.correlation == step.correlation && one.path == step.path && !is_step(&one));
    records
        .iter()
        .filter(|record| record.is_act() && is_step(record) && record.by == installed.by && installed.span_ms.contains(&record.at_ms))
        .filter(|record| now_ms - record.at_ms < LOG_IS_LATE_MS && !record.correlation.is_empty() && !ends(record))
        .map(|record| record.correlation.as_str())
        .collect()
}

fn without_own(events: Vec<Value>, proven: &[Done], open: &[&str]) -> Vec<Value> {
    let is_own = |event: &Value| {
        InstallRecord::read(event).is_some_and(|record| {
            open.contains(&record.correlation.as_str())
                || proven.iter().any(|act| act.operation == record.operation && act.path == record.path && act.times.contains(&record.at_ms))
        })
    };
    events.into_iter().filter(|event| !is_own(event)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::azure_log_observer::install_roles::Own;
    use crate::mandatory_monitoring_observer::collectors::format_iso_utc;
    use fdai_http_runtime::serde_json::json;

    const T0: i64 = 1_767_225_600_000;
    const ROLE: &str = "microsoft.authorization/roleassignments/write";

    fn role(id: &str, status: &str, at_ms: i64, by: &str) -> Value {
        json!({ "operationName": { "value": ROLE }, "status": { "value": status }, "eventTimestamp": format_iso_utc(at_ms),
                "resourceId": format!("/x/{id}"), "correlationId": format!("c-{id}"), "caller": by,
                "claims": { "http://schemas.microsoft.com/identity/claims/objectidentifier": by } })
    }

    #[test]
    fn only_proven_acts_are_left_out_of_the_chains() {
        let proven = [Done::for_test(Own::Role("AcrPull"), ROLE, "/x/a", &[T0, T0 + 2_000])];
        let other = json!({ "operationName": { "value": "Microsoft.Authorization/locks/delete" }, "eventTimestamp": format_iso_utc(T0), "resourceId": "/x/a" });
        let events = vec![
            role("a", "Started", T0, "installer"),
            role("a", "Succeeded", T0 + 2_000, "installer"),
            // The same assignment again, another one, and an act that no installation does.
            role("a", "Succeeded", T0 + 60_000, "installer"),
            role("b", "Succeeded", T0, "installer"),
            other.clone(),
        ];
        let left = without_own(events.clone(), &proven, &[]);
        assert_eq!(left, events[2..]);
        assert_eq!(without_own(events, &[], &["c-b"]).len(), 4);
    }

    #[test]
    fn an_act_that_did_not_end_waits_ten_minutes_at_most() {
        let installed = Installed { by: "installer".into(), group: "/g".into(), span_ms: T0 - 1_000..=T0 + 3_600_000, database_since_ms: T0 };
        let read = |events: &[Value]| events.iter().filter_map(|e| InstallRecord::read(e).map(|r| *r)).collect::<Vec<_>>();
        let started = read(&[role("a", "Started", T0, "installer"), role("b", "Started", T0, "stranger")]);
        assert_eq!(open_acts(&started, &installed, T0 + 60_000), ["c-a"]);
        assert!(open_acts(&started, &installed, T0 + LOG_IS_LATE_MS).is_empty());
        let ended = read(&[role("a", "Started", T0, "installer"), role("a", "Failed", T0 + 1_000, "installer")]);
        assert!(open_acts(&ended, &installed, T0 + 60_000).is_empty());
        let later = Installed { span_ms: 0..=1, ..installed };
        assert!(open_acts(&started, &later, T0 + 60_000).is_empty());
    }
}
