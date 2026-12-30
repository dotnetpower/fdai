// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::super::telemetry_source::{KuduGetRequest, SourceFuture};
use super::*;

const NET: &str = "/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.network/virtualnetworks/app";
pub(crate) const LOG: &str = "/subscriptions/sub-1/resourcegroups/networkwatcherrg/providers/microsoft.network/networkwatchers/nw_we/flowlogs/fl";
/// 2026-06-01T00:00:00Z.
const T0: i64 = 1_780_272_000_000;

fn record(at_ms: i64, tuples: &[String]) -> String {
    json!({
        "time": format_iso_utc(at_ms), "flowLogVersion": 4, "targetResourceID": NET.to_ascii_uppercase(),
        "flowRecords": { "flows": [{ "aclID": "/x", "flowGroups": [{ "rule": "a \"{]\\ rule", "flowTuples": tuples }] }] }
    })
    .to_string()
}

pub(crate) fn tuple(at_ms: i64, from: &str, to: &str, way: &str, bytes: u64) -> String {
    format!("{at_ms},{from},{to},50000,443,6,{way},NX,9,{bytes},8,777")
}

/// A storage account with files that grow as Azure writes them.
#[derive(Default)]
pub(crate) struct Storage {
    files: Mutex<BTreeMap<String, Vec<String>>>,
    read_bytes: Mutex<u64>,
    broken: Mutex<Option<String>>,
}

impl Storage {
    fn path(at_ms: i64, card: &str) -> String {
        format!("{}macAddress={card}/PT1H.json", hour_folder("flowLogResourceID=/SUB-1_NETWORKWATCHERRG/NW_WE_FL/", at_ms))
    }
    pub(crate) fn write(&self, at_ms: i64, card: &str, tuples: &[String]) {
        self.files.lock().expect("files").entry(Self::path(at_ms, card)).or_default().push(record(at_ms, tuples));
    }
    fn text(records: &[String]) -> Vec<u8> {
        format!("{{\"records\":[{}]}}", records.join(",")).into_bytes()
    }
}

impl MandatoryTelemetrySource for Storage {
    fn query_resource_graph<'a>(&'a self, _s: &'a [String], _kql: &'a str) -> SourceFuture<'a, Vec<Value>> {
        Box::pin(async { Ok(vec![json!({"prefixes": ["10.0.0.0/8", "203.0.0.0/24"]})]) })
    }
    fn query_log_analytics<'a>(&'a self, _w: &'a str, _k: &'a str, _t: &'a str) -> SourceFuture<'a, Vec<Value>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn arm_get<'a>(&'a self, _p: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async { Ok(Value::Null) })
    }
    fn arm_list_appsettings<'a>(&'a self, _r: &'a str) -> SourceFuture<'a, Value> {
        Box::pin(async { Ok(Value::Null) })
    }
    fn kudu_get<'a>(&'a self, _r: &'a KuduGetRequest) -> SourceFuture<'a, Value> {
        Box::pin(async { Ok(Value::Null) })
    }
    fn microsoft_addresses<'a>(&'a self, _s: &'a str, _l: &'a str) -> SourceFuture<'a, AddressRanges> {
        Box::pin(async { Ok(AddressRanges::new(["20.0.0.0/8", "2603:1000::/24"].into_iter())) })
    }
    fn storage_get<'a>(&'a self, account: &'a str, path: &'a str, range: Option<(u64, u64)>) -> SourceFuture<'a, Vec<u8>> {
        Box::pin(async move {
            assert_eq!(account, "logs");
            let path = path.replace("%3D", "=").replace("%2F", "/");
            let files = self.files.lock().expect("files");
            if let Some(broken) = self.broken.lock().expect("broken").clone().filter(|b| path.contains(b.as_str())) {
                return Err(format!("no {broken}"));
            }
            let Some((first, last)) = range else {
                let prefix = path.split("prefix=").nth(1).unwrap_or("").split('&').next().unwrap_or("").to_string();
                let found = files.iter().filter(|(name, _)| name.starts_with(&prefix));
                let body: String = if path.contains("delimiter=/") {
                    let folders: BTreeSet<String> =
                        found.map(|(name, _)| format!("{prefix}{}/", name[prefix.len()..].split('/').next().unwrap_or(""))).collect();
                    folders.iter().map(|f| format!("<BlobPrefix><Name>{f}</Name></BlobPrefix>")).collect()
                } else {
                    found
                        .map(|(name, r)| format!("<Blob><Name>{name}</Name><Properties><Content-Length>{}</Content-Length></Properties></Blob>", Self::text(r).len()))
                        .collect()
                };
                return Ok(format!("<EnumerationResults><Blobs>{body}</Blobs><NextMarker /></EnumerationResults>").into_bytes());
            };
            let text = Self::text(&files[path.trim_start_matches(&format!("/{CONTAINER}/"))]);
            *self.read_bytes.lock().expect("bytes") += last - first + 1;
            Ok(text[usize::try_from(first).expect("first")..=usize::try_from(last).expect("last")].to_vec())
        })
    }
}

fn log() -> FlowLog {
    let row = json!({"id": LOG, "target": NET, "storage": "/subscriptions/sub-1/x/logs", "location": "westeurope", "analytics": false});
    FlowLog::from_row(&row).expect("log")
}

async fn cycle(state: &MandatoryMonitoringObserverState, src: &Storage, now_ms: i64, saved: bool) -> (LaneRun, FlowRows) {
    let mut run = LaneRun::new_for_api();
    let rows = state.read_flow_logs(src, &mut run, (&[String::from("sub-1")], &[log()]), now_ms).await.expect("rows");
    if saved {
        state.flow_logs.commit();
        let mut positions = state.source_positions.write().await;
        run.advances.iter().for_each(|(s, k, at)| positions.advance(s, k, *at));
    }
    (run, rows)
}

fn sums(rows: &[Value]) -> Vec<(String, String, u64)> {
    let mut out: Vec<_> = rows.iter().map(|r| (s(r, "Source"), s(r, "Destination"), r["Bytes"].as_u64().unwrap_or(0))).collect();
    out.sort();
    out
}

fn state() -> MandatoryMonitoringObserverState {
    MandatoryMonitoringObserverState::new(super::super::MandatoryMonitoringObserverConfig::from_env())
}

const MIN: i64 = 60_000;

#[tokio::test]
async fn only_what_was_added_is_read_and_a_failed_save_reads_it_again() {
    let (state, src) = (state(), Storage::default());
    let to = |ip: &str, bytes: u64| tuple(T0, "10.0.0.4", ip, "O,C", bytes);
    src.write(T0 + MIN, "AA", &[to("198.51.100.7", 100), to("20.1.1.1", 5_000_000), to("20.1.1.2", 10), to("10.9.9.9", 9), to("203.0.0.8", 9),
        to("168.63.129.16", 9), tuple(T0, "10.0.0.4", "198.51.100.8", "O,D", 0), tuple(T0, "198.51.100.9", "10.0.0.4", "I,C", 5)]);
    let (run, rows) = cycle(&state, &src, T0 + 5 * MIN, true).await;
    assert_eq!(sums(&rows.internet), [(String::from("10.0.0.4"), String::from("198.51.100.7"), 100)]);
    assert_eq!(sums(&rows.microsoft), [(String::from("10.0.0.4"), String::from("20.1.1.1"), 5_000_000)]);
    assert_eq!((rows.networks, run.gap_of(SOURCE_FLOW_STORAGE)), (BTreeSet::from([String::from(NET)]), None));

    // A record that Azure wrote late and a new network card count too.
    src.write(T0 + 6 * MIN, "AA", &[to("198.51.100.7", 1)]);
    src.write(T0 + 6 * MIN, "BB", &[tuple(T0, "10.0.0.5", "2001:db8::1", "O,B", 0), tuple(T0, "10.0.0.5", "2603:1000::1", "O,E", 0)]);
    let before = *src.read_bytes.lock().expect("bytes");
    for saved in [false, true] {
        let (_, rows) = cycle(&state, &src, T0 + 20 * MIN, saved).await;
        assert_eq!(sums(&rows.internet), [(String::from("10.0.0.4"), String::from("198.51.100.7"), 1), (String::from("10.0.0.5"), String::from("2001:db8::1"), 0)]);
    }
    let added = 2 * (record(T0, &[to("198.51.100.7", 1)]).len() + 700) as u64;
    assert!(*src.read_bytes.lock().expect("bytes") - before < added, "the first record is not read again");
    let (_, rows) = cycle(&state, &src, T0 + 35 * MIN, true).await;
    assert!(rows.internet.is_empty() && rows.networks.is_empty());
}

#[tokio::test]
async fn a_restart_and_a_changed_hour_leave_no_hole() {
    let (first, src) = (state(), Storage::default());
    src.write(T0 + 50 * MIN, "AA", &[tuple(T0, "10.0.0.4", "198.51.100.1", "O,C", 1)]);
    cycle(&first, &src, T0 + 55 * MIN, true).await;
    src.write(T0 + 59 * MIN, "AA", &[tuple(T0, "10.0.0.4", "198.51.100.2", "O,C", 1)]);
    src.write(T0 + 61 * MIN, "AA", &[tuple(T0, "10.0.0.4", "198.51.100.3", "O,C", 1)]);
    let (_, rows) = cycle(&first, &src, T0 + 70 * MIN, false).await;
    assert_eq!(sums(&rows.internet).len(), 2);
    // A new process has the times only. It reads the last twenty minutes twice rather than not at all.
    let second = state();
    *second.source_positions.write().await = first.source_positions.read().await.clone();
    let (_, rows) = cycle(&second, &src, T0 + 70 * MIN, true).await;
    assert_eq!(sums(&rows.internet).len(), 3);
}

#[tokio::test]
async fn an_unreadable_file_is_told_and_read_later() {
    let (state, src) = (state(), Storage::default());
    for card in ["AA", "BB"] {
        src.write(T0 + MIN, card, &[tuple(T0, "10.0.0.4", &format!("198.51.100.{}", card.as_bytes()[0]), "O,C", 1)]);
    }
    *src.broken.lock().expect("broken") = Some(String::from("macAddress=BB"));
    let (run, rows) = cycle(&state, &src, T0 + 5 * MIN, true).await;
    assert_eq!((rows.internet.len(), run.gap_of(SOURCE_FLOW_STORAGE).is_some(), run.advances.len()), (1, true, 0));
    *src.broken.lock().expect("broken") = None;
    let (run, rows) = cycle(&state, &src, T0 + 20 * MIN, true).await;
    assert_eq!((rows.internet.len(), run.gap_of(SOURCE_FLOW_STORAGE).is_some(), run.advances.len()), (1, false, 1));
}

#[test]
fn a_file_is_read_in_any_parts_without_losing_a_record() {
    let records: Vec<String> = (0..3).map(|n| record(T0 + n * MIN, &[tuple(T0, "10.0.0.4", "198.51.100.7", "O,C", 1)])).collect();
    let text = Storage::text(&records);
    for cut in 0..=text.len() {
        let (first, used) = complete_records(&text[..cut], true);
        let (rest, _) = complete_records(&text[used..], used == 0);
        let all: Vec<&[u8]> = first.into_iter().chain(rest).collect();
        assert_eq!(all, records.iter().map(String::as_bytes).collect::<Vec<_>>(), "cut at {cut}");
    }
}

#[test]
fn addresses_are_told_apart() {
    let ranges = AddressRanges::new(["4.144.0.0/12", "4.150.0.0/16", "13.0.0.1", "0.0.0.0/0", "2603::/16", "bad"].into_iter());
    for (ip, inside) in [("4.144.0.0", true), ("4.159.255.255", true), ("4.160.0.0", false), ("13.0.0.1", true), ("13.0.0.2", false), ("2603::9", true), ("2604::", false)] {
        assert_eq!(ranges.contains(ip.parse().expect("ip")), inside, "{ip}");
    }
    for (ip, public) in [("8.8.8.8", true), ("172.20.0.1", false), ("169.254.169.254", false), ("100.64.1.1", false), ("224.0.0.1", false), ("fe80::1", false), ("fd00::1", false), ("2001:db8::1", true), ("::ffff:10.0.0.1", false)] {
        assert_eq!(is_public(ip.parse().expect("ip")), public, "{ip}");
    }
    let row = |analytics: bool, target: &str| json!({"id": LOG, "target": target, "storage": "/x/logs", "location": "we", "analytics": analytics});
    assert!(FlowLog::from_row(&row(true, NET)).is_none(), "the workspace has it already");
    assert!(FlowLog::from_row(&row(false, "/x/microsoft.network/networksecuritygroups/n")).is_none());
}
