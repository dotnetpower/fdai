// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::super::install_roles::tests::{installation, licensed, AGENT_ID, INSTALLER, STRANGER, SUB};
use super::*;
use crate::mandatory_monitoring_observer::collectors::format_iso_utc;
use fdai_http_runtime::serde_json::json;

const HERE: &str = "192.0.2.1";
const THERE: &str = "198.51.100.7";
/// Long after the installation.
const LATER: i64 = 6 * 60;

/// One request that ended well. `minute` counts from the first step of the database.
#[derive(Clone)]
struct Request {
    operation: &'static str,
    path: String,
    minute: i64,
    by: &'static str,
    ip: &'static str,
    is_new: bool,
    end: &'static str,
}

fn request(operation: &'static str, path: String, minute: i64) -> Request {
    Request { operation, path, minute, by: INSTALLER, ip: HERE, is_new: false, end: "Succeeded" }
}

fn own(kind: &str, name: &str) -> String {
    format!("/subscriptions/{SUB}/resourceGroups/rg-fdai/providers/{kind}/{name}")
}

fn reading(minute: i64) -> Request {
    request(APP_SECRETS, own("Microsoft.App/containerApps", "fdai-ca-web"), minute)
}

fn write(minute: i64) -> Request {
    request(APP_WRITE, own("Microsoft.App/containerApps", "fdai-ca-web"), minute)
}

fn job(minute: i64) -> Request {
    Request { is_new: true, ..request(JOB_WRITE, own("Microsoft.App/jobs", UPDATE_JOBS[0]), minute) }
}

impl Request {
    fn records(&self) -> Vec<InstallRecord> {
        let at = installation().database_since_ms + self.minute * MINUTE_MS;
        let mut steps = vec![("Started", "", 0), (self.end, "", 1_000)];
        if self.operation != APP_SECRETS {
            steps.insert(1, ("Accepted", if self.is_new { "Created" } else { "" }, 500));
        }
        steps
            .iter()
            .filter_map(|(status, detail, ms)| {
                InstallRecord::read(&json!({
                    "operationName": { "value": self.operation }, "status": { "value": status }, "subStatus": { "value": detail },
                    "eventTimestamp": format_iso_utc(at + ms), "resourceId": self.path, "correlationId": format!("c{}-{}", self.minute, self.path),
                    "httpRequest": { "clientIpAddress": self.ip },
                    "claims": { "http://schemas.microsoft.com/identity/claims/objectidentifier": self.by }
                }))
                .map(|record| *record)
            })
            .collect()
    }
}

fn at(minute: i64) -> i64 {
    installation().database_since_ms + minute * MINUTE_MS
}

/// How many acts are proven, and how many readings wait at `now`.
fn found(requests: &[Request], now: i64) -> (usize, usize) {
    let records: Vec<InstallRecord> = requests.iter().flat_map(Request::records).collect();
    let mut ordered: Vec<&InstallRecord> = records.iter().collect();
    ordered.sort_by_key(|record| record.at_ms);
    let installation = installation();
    (installation.confirm(&ordered).len(), installation.waiting(&ordered, at(now)).len())
}

#[test]
fn what_an_installation_creates_for_itself_is_its_own() {
    for (operation, kind, _) in SETUP {
        let good = request(operation, own(kind, "one"), -30);
        assert_eq!(found(std::slice::from_ref(&good), 0), (1, 0), "{operation}");
        let elsewhere = good.path.replace("rg-fdai", "rg-shop");
        for (what, bad) in [
            ("another account", Request { by: STRANGER, ..good.clone() }),
            ("another group", Request { path: elsewhere, ..good.clone() }),
            ("long after the installation", Request { minute: 31, ..good.clone() }),
            ("long before it", Request { minute: -121, ..good.clone() }),
            ("a failure", Request { end: "Failed", ..good.clone() }),
        ] {
            assert_eq!(found(&[bad], 0), (0, 0), "{operation}: {what}");
        }
        let touched = Request { by: STRANGER, minute: -20, ..good.clone() };
        assert_eq!(found(&[good, touched], 0), (0, 0), "{operation}: somebody else wrote it too");
    }
}

#[test]
fn a_request_whose_end_is_logged_twice_is_its_own_both_times() {
    let mut records = request(STORAGE, own("Microsoft.Storage/storageAccounts", "one"), -30).records();
    let mut again = records[2].clone();
    again.at_ms = at(-20);
    records.push(again);
    let ordered: Vec<&InstallRecord> = records.iter().collect();
    assert_eq!(installation().confirm(&ordered).len(), 2);
}

#[test]
fn a_reading_right_after_the_app_was_written_belongs_to_the_installation() {
    assert_eq!(found(&[write(5), reading(6)], 7), (1, 0));
    assert_eq!(found(&[reading(6)], 7), (0, 1), "it can still be the start of an update");
    for (what, requests) in [
        ("no write before", vec![reading(6), write(7)]),
        ("another app", vec![Request { path: own("Microsoft.App/containerApps", "fdai-ca-core"), ..write(5) }, reading(6)]),
        ("written long before", vec![write(-5), reading(6)]),
        ("written from another address", vec![Request { ip: THERE, ..write(5) }, reading(6)]),
        ("written by somebody else", vec![Request { by: STRANGER, ..write(5) }, reading(6)]),
        ("after the installation", vec![write(32), reading(33)]),
    ] {
        assert_eq!(found(&requests, 60).0, 0, "{what}");
    }
}

#[test]
fn a_reading_belongs_to_an_update_only_from_its_address_and_in_its_time() {
    let update = [job(LATER), write(LATER + 4)];
    let with = |requests: &[Request]| found(&[update.to_vec(), requests.to_vec()].concat(), LATER + 60);
    assert_eq!(with(&[reading(LATER - 4), reading(LATER + 4)]), (2, 0));
    let good = reading(LATER - 4);
    for (what, bad) in [
        ("another account", Request { by: STRANGER, ..good.clone() }),
        ("another address", Request { ip: THERE, ..good.clone() }),
        ("no address", Request { ip: "", ..good.clone() }),
        ("another group", Request { path: good.path.replace("rg-fdai", "rg-shop"), ..good.clone() }),
        ("long before", reading(LATER - 11)),
        ("after the last step", reading(LATER + 5)),
        ("a failure", Request { end: "Failed", ..good.clone() }),
    ] {
        assert_eq!(with(&[bad]), (0, 0), "{what}");
    }
}

#[test]
fn only_a_new_job_of_the_installer_starts_an_update() {
    let good = job(LATER);
    let read = |job: Request| found(&[job, reading(LATER - 4)], LATER + 60).0;
    assert_eq!(read(good.clone()), 1);
    for (what, bad) in [
        ("a job that was there", Request { is_new: false, ..good.clone() }),
        ("a job with another name", Request { path: own("Microsoft.App/jobs", "job-one"), ..good.clone() }),
        ("a job of somebody else", Request { by: STRANGER, ..good.clone() }),
        ("a job in another group", Request { path: good.path.replace("rg-fdai", "rg-shop"), ..good.clone() }),
        ("a job from another address", Request { ip: THERE, ..good.clone() }),
    ] {
        assert_eq!(read(bad), 0, "{what}");
    }
    // The jobs of an FDAI that was there before belong to no update of this one.
    assert_eq!(found(&[job(-1), reading(-4)], 60).0, 0);
}

#[test]
fn a_reading_waits_for_its_update_and_not_for_long() {
    let alone = [reading(LATER)];
    assert_eq!(found(&alone, LATER + 14), (0, 1));
    assert_eq!(found(&alone, LATER + 15), (0, 0));
    assert_eq!(found(&[Request { by: STRANGER, ..reading(LATER) }], LATER + 1), (0, 0), "nobody else's reading waits");
}

/// An update by the agent, as Azure recorded one: a reading, its job right after it, then the apps.
fn by_agent(requests: &[Request]) -> Vec<Request> {
    requests.iter().map(|one| Request { by: AGENT_ID, ip: THERE, ..one.clone() }).collect()
}

fn database_job(minute: i64) -> Request {
    Request { path: own("Microsoft.App/jobs", UPDATE_JOBS[1]), ..job(minute) }
}

#[test]
fn a_reading_of_the_update_agent_belongs_to_its_update() {
    let core = || Request { path: own("Microsoft.App/containerApps", "fdai-ca-core"), ..reading(LATER) };
    let update = by_agent(&[core(), database_job(LATER), write(LATER + 1)]);
    assert_eq!(found(&update, LATER + 60), (1, 0));
    assert_eq!(found(&update[..1], LATER + 1), (0, 1), "it waits for its job");
    assert_eq!(found(&update[..1], LATER + 15), (0, 0), "and is told when no job comes");

    let job = update[1].clone();
    let read = |reading: Request, job: Request| found(&[reading, job], LATER + 60).0;
    let good = update[0].clone();
    for (what, reading, job) in [
        ("another account beside the update", Request { by: STRANGER, ..good.clone() }, job.clone()),
        ("an update by another account", Request { by: STRANGER, ..good.clone() }, Request { by: STRANGER, ..job.clone() }),
        ("the job of the agent, the reading of the installer", Request { by: INSTALLER, ..good.clone() }, job.clone()),
        ("another address", Request { ip: HERE, ..good.clone() }, job.clone()),
        ("minutes before its job", Request { minute: LATER - 2, ..good.clone() }, job.clone()),
        ("after its last step", Request { minute: LATER + 5, ..good.clone() }, job.clone()),
        ("an app that is not of FDAI", Request { path: good.path.replace("rg-fdai", "rg-shop"), ..good.clone() }, job.clone()),
        ("a job that was there", good.clone(), Request { is_new: false, ..job.clone() }),
        ("a job that the agent never creates", good.clone(), Request { path: own("Microsoft.App/jobs", UPDATE_JOBS[0]), ..job }),
    ] {
        assert_eq!(read(reading, job), 0, "{what}");
    }
}

#[test]
fn a_reading_of_the_agent_belongs_to_the_license_that_core_accepted() {
    let core = own("Microsoft.App/containerApps", "fdai-ca-core");
    let good = by_agent(&[Request { path: core.clone(), ..reading(LATER) }, Request { path: core, ..write(LATER) }]);
    let proven = |requests: &[Request], app: &str, accepted: Option<i64>| {
        let records: Vec<InstallRecord> = requests.iter().flat_map(Request::records).collect();
        licensed(app, accepted.map(at)).confirm(&records.iter().collect::<Vec<_>>()).len()
    };
    let soon = Some(LATER + 2);
    assert_eq!(proven(&good, "fdai-ca-core", soon), 1);

    for (what, app, accepted) in [
        ("no license was accepted", "fdai-ca-core", None),
        ("it was accepted before", "fdai-ca-core", Some(LATER - 1)),
        ("it was accepted much later", "fdai-ca-core", Some(LATER + 11)),
        ("another app than Core", "fdai-ca-web", soon),
    ] {
        assert_eq!(proven(&good, app, accepted), 0, "{what}");
    }
    let with = |reading: Request, write: Request| proven(&[reading, write], "fdai-ca-core", soon);
    let (reading, write) = (good[0].clone(), good[1].clone());
    for (what, reading, write) in [
        ("another account reads", Request { by: STRANGER, ..reading.clone() }, write.clone()),
        ("another account writes", reading.clone(), Request { by: STRANGER, ..write.clone() }),
        ("another account does both", Request { by: STRANGER, ..reading.clone() }, Request { by: STRANGER, ..write.clone() }),
        ("the installer does both", Request { by: INSTALLER, ..reading.clone() }, Request { by: INSTALLER, ..write.clone() }),
        ("another address", Request { ip: HERE, ..reading.clone() }, write.clone()),
        ("a minute before the write", Request { minute: LATER - 1, ..reading.clone() }, write.clone()),
        ("after the write", Request { minute: LATER + 1, ..reading }, write),
    ] {
        assert_eq!(with(reading, write), 0, "{what}");
    }
}
