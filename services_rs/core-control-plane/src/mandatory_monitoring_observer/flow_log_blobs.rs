// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads network flow logs directly from the storage account that Azure writes them to.
//!
//! Traffic Analytics copies the same records into a workspace and costs several times the log itself.
//! A network whose flow log runs without it is read here. Azure appends one block a minute to one file
//! per network card and hour, so each cycle reads only what was added. No record is kept: a cycle
//! passes on sums per sender and address, in the form that the workspace queries return.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::ipv4_in_cidr;
use fdai_http_runtime::serde_json::{self, json, Value};
use futures_util::stream::{self, StreamExt as _};

use super::collectors::{format_iso_utc, s, subscription_from_resource_id};
use super::lanes::{LaneRun, ABSTAIN_CATCHING_UP, ABSTAIN_COLLECTION_LIMIT, ABSTAIN_GAP_TOO_LONG};
use super::source_windows::INGESTION_OVERLAP_MS;
use super::telemetry_source::MandatoryTelemetrySource;
use super::MandatoryMonitoringObserverState;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;

pub(crate) const SOURCE_FLOW_STORAGE: &str = "flow_log_storage";

const CONTAINER: &str = "insights-logs-flowlogflowevent";
const HOUR_MS: i64 = 60 * 60 * 1_000;
const DAY_MS: i64 = 24 * HOUR_MS;
const FILES_AT_ONCE: usize = 8;
const CHUNK: usize = 4 * 1024 * 1024;
/// One record holds one minute of one network card.
const MAX_CHUNK: usize = 64 * 1024 * 1024;
/// Sender and address pairs passed on per cycle.
const MAX_PAIRS: usize = 20_000;
/// Transfers to Microsoft below this size are not judged, as in the workspace query.
const MIN_AZURE_BYTES: u64 = 1024 * 1024;

/// Address ranges of the networks, because a network may use public addresses inside.
pub const ARG_NETWORK_RANGES_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/virtualnetworks' \
| project prefixes = properties.addressSpace.addressPrefixes";

/// A flow log that no workspace receives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FlowLog {
    id: String,
    account: String,
    location: String,
}

impl FlowLog {
    /// `None` for a log that Traffic Analytics already delivers, or that is not of a network.
    pub(crate) fn from_row(row: &Value) -> Option<Self> {
        let delivered = row["analytics"].as_bool().unwrap_or(false) || row["analytics"].as_i64() == Some(1);
        let account = s(row, "storage").rsplit('/').next().unwrap_or("").to_string();
        (!delivered && s(row, "target").contains("/virtualnetworks/") && !account.is_empty()).then(|| Self {
            id: s(row, "id"),
            account,
            location: s(row, "location"),
        })
    }

    /// `(subscription_group, watcher_name)`, the two folders of this log in lower case.
    fn folders(&self) -> Option<(String, String)> {
        let parts: Vec<&str> = self.id.trim_matches('/').split('/').collect();
        let [_, subscription, _, group, _, _, _, watcher, _, name] = parts.as_slice() else {
            return None;
        };
        Some((format!("{subscription}_{group}"), format!("{watcher}_{name}")))
    }
}

/// Sorted, separate address ranges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddressRanges {
    v4: Vec<(u128, u128)>,
    v6: Vec<(u128, u128)>,
}

impl AddressRanges {
    #[must_use]
    pub fn new<'a>(prefixes: impl Iterator<Item = &'a str>) -> Self {
        let mut out = Self::default();
        for prefix in prefixes {
            let (address, length) = prefix.split_once('/').unwrap_or((prefix, ""));
            let (list, start, bits) = match address.parse::<IpAddr>() {
                Ok(IpAddr::V4(ip)) => (&mut out.v4, u128::from(u32::from(ip)), 32_u32),
                Ok(IpAddr::V6(ip)) => (&mut out.v6, u128::from(ip), 128),
                Err(_) => continue,
            };
            let length = if length.is_empty() { bits } else { length.parse().unwrap_or(u32::MAX) };
            if length == 0 || length > bits {
                continue;
            }
            let rest = 1_u128.checked_shl(bits - length).map_or(u128::MAX, |size| size - 1);
            list.push((start & !rest, start | rest));
        }
        for list in [&mut out.v4, &mut out.v6] {
            list.sort_unstable();
            list.dedup_by(|next, kept| {
                let joins = next.0 <= kept.1;
                if joins {
                    kept.1 = kept.1.max(next.1);
                }
                joins
            });
        }
        out
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.v4.is_empty() && self.v6.is_empty()
    }

    fn contains(&self, ip: IpAddr) -> bool {
        let (list, at) = match ip {
            IpAddr::V4(ip) => (&self.v4, u128::from(u32::from(ip))),
            IpAddr::V6(ip) => (&self.v6, u128::from(ip)),
        };
        let after = list.partition_point(|(start, _)| *start <= at);
        after > 0 && list[after - 1].1 >= at
    }
}

/// `true` for an address on the internet, whoever owns it.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            // 168.63.129.16 is the platform itself, and 100.64.0.0/10 belongs to carriers.
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || a == 0
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || ip == Ipv4Addr::new(168, 63, 129, 16))
        }
        IpAddr::V6(ip) => ip.to_ipv4_mapped().map_or_else(
            || (ip.segments()[0] & 0xe000) == 0x2000 && ip != Ipv6Addr::UNSPECIFIED,
            |v4| is_public(IpAddr::V4(v4)),
        ),
    }
}

/// What tells addresses apart. The raw log only has the addresses themselves.
struct Places {
    microsoft: Arc<AddressRanges>,
    networks: AddressRanges,
    allowed: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sum {
    bytes: u64,
    first_ms: i64,
    last_ms: i64,
    microsoft: bool,
}

/// Sums of one or more files.
#[derive(Debug, Default, PartialEq, Eq)]
struct Flows {
    /// `(sender, address, network)`.
    pairs: HashMap<(String, String, String), Sum>,
    /// Networks with at least one record.
    networks: BTreeSet<String>,
    left_out: bool,
}

impl Flows {
    fn add(&mut self, key: (String, String, String), sum: Sum) {
        if self.pairs.len() >= MAX_PAIRS && !self.pairs.contains_key(&key) {
            self.left_out = true;
            return;
        }
        let kept = self.pairs.entry(key).or_insert(Sum { bytes: 0, ..sum });
        kept.bytes = kept.bytes.saturating_add(sum.bytes);
        kept.first_ms = kept.first_ms.min(sum.first_ms);
        kept.last_ms = kept.last_ms.max(sum.last_ms);
    }

    fn merge(&mut self, other: Self) {
        for (key, sum) in other.pairs {
            self.add(key, sum);
        }
        self.networks.extend(other.networks);
        self.left_out |= other.left_out;
    }

    /// Adds the allowed outbound traffic of one record. Records up to `after_ms` were read before.
    fn read_record(&mut self, record: &Value, after_ms: i64, places: &Places) {
        if parse_iso8601_utc_ms(&s(record, "time")).is_some_and(|at| at <= after_ms) {
            return;
        }
        let target = s(record, "targetResourceID").to_ascii_lowercase();
        // A log of one subnet or card says nothing about the rest of its network.
        if target.contains("/virtualnetworks/") && !target.contains("/subnets/") {
            self.networks.insert(target.clone());
        }
        let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
        for flow in list(&record["flowRecords"]["flows"]) {
            for group in list(&flow["flowGroups"]) {
                for tuple in group["flowTuples"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    self.read_tuple(tuple, &target, places);
                }
            }
        }
    }

    fn read_tuple(&mut self, tuple: &str, target: &str, places: &Places) {
        // time, source, destination, ports, protocol, direction, state, encryption, packets out,
        // bytes out, packets in, bytes in. Later versions only add fields behind these.
        let part: Vec<&str> = tuple.split(',').collect();
        if part.len() < 13 || part[6] != "O" || part[7] == "D" {
            return;
        }
        let (Ok(at), Ok(to)) = (part[0].parse::<i64>(), part[2].parse::<IpAddr>()) else {
            return;
        };
        if !is_public(to) || places.networks.contains(to) || places.allowed.iter().any(|c| ipv4_in_cidr(part[2], c)) {
            return;
        }
        // The time is in milliseconds; older versions wrote seconds.
        let at = if at < 100_000_000_000 { at.saturating_mul(1_000) } else { at };
        let sum = Sum {
            bytes: part[10].parse().unwrap_or(0),
            first_ms: at,
            last_ms: at,
            microsoft: places.microsoft.contains(to),
        };
        self.add((part[1].to_string(), part[2].to_string(), target.to_string()), sum);
    }
}

/// The complete records in a part of a file, and how many bytes they take. Azure moves the end of the
/// file with every block, so an unfinished record is read again next time.
fn complete_records(text: &[u8], from_start: bool) -> (Vec<&[u8]>, usize) {
    let mut at = 0;
    if from_start {
        match text.iter().position(|b| *b == b'[') {
            Some(open) => at = open + 1,
            None => return (Vec::new(), 0),
        }
    }
    let mut records = Vec::new();
    let mut done = at;
    while let Some(skip) = text[at..].iter().position(|b| matches!(b, b'{' | b']')) {
        let start = at + skip;
        if text[start] == b']' {
            break;
        }
        let (mut depth, mut quoted, mut escaped) = (0_usize, false, false);
        let end = text[start..].iter().position(|b| {
            if quoted {
                match b {
                    _ if escaped => escaped = false,
                    b'\\' => escaped = true,
                    b'"' => quoted = false,
                    _ => {}
                }
                return false;
            }
            match b {
                b'"' => quoted = true,
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            depth == 0
        });
        let Some(end) = end else { break };
        at = start + end + 1;
        records.push(&text[start..at]);
        done = at;
    }
    (records, done)
}

fn xml_values<'a>(text: &'a str, tag: &str) -> impl Iterator<Item = &'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut rest = text;
    std::iter::from_fn(move || {
        let start = rest.find(&open)? + open.len();
        let end = start + rest[start..].find(&close)?;
        let value = &rest[start..end];
        rest = &rest[end + close.len()..];
        Some(value)
    })
}

fn xml_text(value: &str) -> String {
    value.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn url_text(value: &str) -> String {
    value.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        out
    })
}

/// Names below `prefix`: folders with `folders`, else files with their size.
async fn list(src: &dyn MandatoryTelemetrySource, account: &str, prefix: &str, folders: bool) -> Result<Vec<(String, u64)>, String> {
    let (mut out, mut marker) = (Vec::new(), String::new());
    loop {
        let path = format!(
            "/{CONTAINER}?restype=container&comp=list&prefix={}{}{}",
            url_text(prefix),
            if folders { "&delimiter=%2F" } else { "" },
            if marker.is_empty() { String::new() } else { format!("&marker={}", url_text(&marker)) }
        );
        let answer = src.storage_get(account, &path, None).await?;
        let text = String::from_utf8_lossy(&answer);
        for entry in xml_values(&text, if folders { "BlobPrefix" } else { "Blob" }) {
            let first = |tag: &str| xml_values(entry, tag).next().map(xml_text).unwrap_or_default();
            out.push((first("Name"), first("Content-Length").parse().unwrap_or(0)));
        }
        marker = xml_values(&text, "NextMarker").next().map(xml_text).unwrap_or_default();
        if marker.is_empty() {
            return Ok(out);
        }
    }
}

/// The folder of a flow log as Azure spells it. Names of files are case-sensitive.
async fn folder_of(src: &dyn MandatoryTelemetrySource, log: &FlowLog) -> Result<Option<String>, String> {
    let (group, name) = log.folders().ok_or("flow_log_id_unknown")?;
    let mut folder = String::from("flowLogResourceID=/");
    for wanted in [group, name] {
        let found = list(src, &log.account, &folder, true).await?;
        let full = format!("{folder}{wanted}/");
        match found.into_iter().find(|(path, _)| path.eq_ignore_ascii_case(&full)) {
            Some((path, _)) => folder = path,
            None => return Ok(None),
        }
    }
    Ok(Some(folder))
}

fn hour_folder(folder: &str, hour_ms: i64) -> String {
    let at = format_iso_utc(hour_ms);
    format!("{folder}y={}/m={}/d={}/h={}/", &at[..4], &at[5..7], &at[8..10], &at[11..13])
}

/// Reads what was added to one file behind `offset`. Returns the new end.
async fn read_file(
    src: &dyn MandatoryTelemetrySource,
    account: &str,
    path: &str,
    (mut offset, size): (u64, u64),
    after_ms: i64,
    places: &Places,
) -> Result<(u64, Flows), String> {
    let mut flows = Flows::default();
    let mut chunk = CHUNK;
    while offset < size {
        let last = (offset + chunk as u64).min(size) - 1;
        let text = src.storage_get(account, &format!("/{CONTAINER}/{}", url_text(path)), Some((offset, last))).await?;
        let (records, used) = complete_records(&text, offset == 0);
        for record in &records {
            let record: Value = serde_json::from_slice(record).map_err(|_| "flow_log_unreadable")?;
            flows.read_record(&record, after_ms, places);
        }
        if records.is_empty() {
            if last + 1 >= size {
                break;
            }
            if chunk >= MAX_CHUNK {
                return Err(String::from("flow_record_too_large"));
            }
            chunk *= 2;
            continue;
        }
        offset += used as u64;
    }
    Ok((offset, flows))
}

/// Read positions of the files of this process. After a restart the time of the last read decides.
#[derive(Clone, Debug, Default)]
struct Progress {
    folders: HashMap<String, String>,
    /// `account/path -> (hour, read bytes)`.
    files: HashMap<String, (i64, u64)>,
    /// Logs that this process has read to their end once.
    warm: BTreeSet<String>,
}

#[derive(Debug, Default)]
pub(crate) struct FlowLogReader {
    progress: Mutex<Progress>,
    /// Positions of a cycle whose alerts are not saved yet.
    pending: Mutex<Option<Progress>>,
    microsoft: Mutex<Option<(Instant, Arc<AddressRanges>)>>,
}

/// Rows in the form of the two workspace queries, and the networks that delivered records.
#[derive(Debug, Default)]
pub(crate) struct FlowRows {
    pub internet: Vec<Value>,
    pub microsoft: Vec<Value>,
    pub networks: BTreeSet<String>,
}

impl FlowLogReader {
    /// Takes over the positions of the last read, once its alerts are saved.
    pub(crate) fn commit(&self) {
        let pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(pending) = pending {
            *self.progress.lock().unwrap_or_else(PoisonError::into_inner) = pending;
        }
    }

    /// Addresses of Microsoft, which publishes a new list about once a week.
    async fn microsoft(&self, src: &dyn MandatoryTelemetrySource, subscription: &str, location: &str) -> Result<Arc<AddressRanges>, String> {
        let kept = self.microsoft.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some((_, ranges)) = kept.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(24 * 60 * 60)) {
            return Ok(Arc::clone(ranges));
        }
        let read = src.microsoft_addresses(subscription, location).await.and_then(|ranges| {
            if ranges.is_empty() { Err(String::from("microsoft_addresses_empty")) } else { Ok(Arc::new(ranges)) }
        });
        match (read, kept) {
            (Ok(ranges), _) => {
                *self.microsoft.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), Arc::clone(&ranges)));
                Ok(ranges)
            }
            // An older list is better than none.
            (Err(_), Some((_, ranges))) => Ok(ranges),
            (Err(error), None) => Err(error),
        }
    }
}

struct OneLog {
    flows: Flows,
    /// The log was read to its end.
    complete: bool,
}

/// Reads one log from the hour of `since_ms` until now.
async fn read_log(
    src: &dyn MandatoryTelemetrySource,
    log: &FlowLog,
    (since_ms, now_ms): (i64, i64),
    deadline: Instant,
    places: &Places,
    progress: &mut Progress,
) -> Result<OneLog, String> {
    let mut out = OneLog { flows: Flows::default(), complete: false };
    let folder = match progress.folders.get(&log.id) {
        Some(folder) => folder.clone(),
        None => match folder_of(src, log).await? {
            Some(folder) => folder,
            // Azure creates the folder with the first record.
            None => return Ok(OneLog { complete: true, ..out }),
        },
    };
    progress.folders.insert(log.id.clone(), folder.clone());
    // A file that this process never saw is new after the first complete read, so all of it counts.
    let after_ms = if progress.warm.contains(&log.id) { i64::MIN } else { since_ms };
    let mut hour = since_ms.div_euclid(HOUR_MS) * HOUR_MS;
    while hour <= now_ms {
        if Instant::now() >= deadline {
            return Ok(out);
        }
        let files = list(src, &log.account, &hour_folder(&folder, hour), false).await?;
        let grown: Vec<(String, u64, u64)> = files
            .into_iter()
            .filter(|(path, _)| path.ends_with(".json"))
            .filter_map(|(path, size)| {
                let read = progress.files.get(&format!("{}/{path}", log.account)).map_or(0, |(_, bytes)| *bytes);
                // A smaller file was written anew.
                let from = if read > size { 0 } else { read };
                (size > from).then_some((path, from, size))
            })
            .collect();
        let mut reads = stream::iter(grown)
            .map(|(path, from, size)| async move {
                if Instant::now() >= deadline {
                    return Ok(None);
                }
                let read = read_file(src, &log.account, &path, (from, size), after_ms, places).await;
                read.map(|(end, flows)| Some((path, end, flows)))
            })
            .buffer_unordered(FILES_AT_ONCE);
        let mut failed = None;
        let mut late = false;
        while let Some(read) = reads.next().await {
            match read {
                Ok(Some((path, end, flows))) => {
                    progress.files.insert(format!("{}/{path}", log.account), (hour, end));
                    out.flows.merge(flows);
                }
                Ok(None) => late = true,
                Err(error) => failed = Some(error),
            }
        }
        if let Some(error) = failed {
            if out.flows.pairs.is_empty() {
                return Err(error);
            }
            // What the other files said still counts; the failed one is read again.
            return Ok(out);
        }
        if late {
            return Ok(out);
        }
        hour += HOUR_MS;
    }
    progress.warm.insert(log.id.clone());
    out.complete = true;
    Ok(out)
}

impl MandatoryMonitoringObserverState {
    /// Reads the flow logs that no workspace receives. `None` when there is none.
    pub(crate) async fn read_flow_logs(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &mut LaneRun,
        (subs, logs): (&[String], &[FlowLog]),
        now_ms: i64,
    ) -> Option<FlowRows> {
        let first = logs.first()?;
        // Other sources of the cycle need their time too.
        let budget = run.remaining()? / 2;
        let deadline = Instant::now() + budget;
        let ranges = run.call("arg_network_ranges", src.query_resource_graph(subs, ARG_NETWORK_RANGES_KQL)).await?;
        let subscription = subscription_from_resource_id(&first.id);
        let microsoft = match self.flow_logs.microsoft(src, &subscription, &first.location).await {
            Ok(microsoft) => microsoft,
            Err(error) => {
                // Without this list every service of Azure would look like a stranger.
                run.errors.insert(String::from(SOURCE_FLOW_STORAGE), error);
                return None;
            }
        };
        let places = Places {
            microsoft,
            networks: AddressRanges::new(ranges.iter().flat_map(|r| r["prefixes"].as_array().into_iter().flatten()).filter_map(Value::as_str)),
            allowed: self.policy().allowed_egress_cidrs,
        };
        let mut progress = self.flow_logs.progress.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut total = Flows::default();
        let mut failures: BTreeMap<String, usize> = BTreeMap::new();
        for log in logs {
            let start = self.source_positions.read().await.start(SOURCE_FLOW_STORAGE, &log.id, now_ms, INGESTION_OVERLAP_MS);
            if start.gap_too_long {
                run.incomplete.insert(String::from(SOURCE_FLOW_STORAGE), ABSTAIN_GAP_TOO_LONG);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            let read = read_log(src, log, (start.since_ms, now_ms), deadline, &places, &mut progress);
            // A single slow request must not hold up the lane.
            match tokio::time::timeout(left + Duration::from_secs(20), read).await.unwrap_or_else(|_| Err(String::from("storage_timeout"))) {
                Ok(read) => {
                    total.merge(read.flows);
                    if read.complete {
                        run.advances.push((String::from(SOURCE_FLOW_STORAGE), log.id.clone(), now_ms));
                    } else {
                        run.incomplete.insert(String::from(SOURCE_FLOW_STORAGE), ABSTAIN_CATCHING_UP);
                    }
                }
                Err(error) => *failures.entry(error).or_default() += 1,
            }
        }
        progress.files.retain(|_, (hour, _)| now_ms - *hour < DAY_MS);
        let known: BTreeSet<&str> = logs.iter().map(|log| log.id.as_str()).collect();
        progress.warm.retain(|id| known.contains(id.as_str()));
        progress.folders.retain(|id, _| known.contains(id.as_str()));
        *self.flow_logs.pending.lock().unwrap_or_else(PoisonError::into_inner) = Some(progress);

        let failed: usize = failures.values().sum();
        if let Some(reason) = failures.keys().next() {
            let (source, text) = if failed == logs.len() {
                (String::from(SOURCE_FLOW_STORAGE), reason.clone())
            } else {
                (format!("{SOURCE_FLOW_STORAGE}_workspaces"), format!("{failed} of {} flow logs unreadable: {reason}", logs.len()))
            };
            run.errors.insert(source, text);
        }
        if failed < logs.len() {
            run.ok.insert(String::from(SOURCE_FLOW_STORAGE));
        }
        if total.left_out {
            run.incomplete.insert(String::from(SOURCE_FLOW_STORAGE), ABSTAIN_COLLECTION_LIMIT);
        }
        Some(rows_of(total))
    }
}

fn rows_of(flows: Flows) -> FlowRows {
    let mut out = FlowRows { networks: flows.networks, ..FlowRows::default() };
    for ((source, destination, resource), sum) in flows.pairs {
        let mut row = json!({
            "Source": source, "Destination": destination, "ResourceId": resource, "Bytes": sum.bytes,
            "FirstTime": format_iso_utc(sum.first_ms), "LastTime": format_iso_utc(sum.last_ms),
        });
        if !sum.microsoft {
            row["Telemetry"] = json!("vnet_flow_log");
            out.internet.push(row);
        } else if sum.bytes >= MIN_AZURE_BYTES {
            out.microsoft.push(row);
        }
    }
    out
}

/// Ranges of every service that Microsoft publishes.
#[must_use]
pub fn ranges_of_service_tags(answer: &Value) -> AddressRanges {
    let values = answer["values"].as_array();
    let prefixes = values.into_iter().flatten().flat_map(|v| v["properties"]["addressPrefixes"].as_array().into_iter().flatten());
    AddressRanges::new(prefixes.filter_map(Value::as_str))
}

#[cfg(test)]
#[path = "flow_log_blobs_tests.rs"]
pub(crate) mod tests;
