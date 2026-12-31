// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the Console holds of each public vulnerability list, and how the last request to it ended.
//!
//! One run asks Microsoft, CISA and NVD. A firewall often blocks only one of them, so each source is
//! judged by itself: a source that fails keeps what an earlier run received, with its own date.

use super::live_cve_feed::{held_snapshot, LiveCveFeedSnapshot, LIVE_CVE_FEED_META_KV_KEY};
use super::*;
use serde::{Deserialize, Serialize};

pub(super) const MSRC_SOURCE_FEED: &str = "msrc_sug_live";
pub(super) const KEV_SOURCE_FEED: &str = "cisa_kev";

/// The entries of one source that are in use.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeedSourceData {
    pub received_unix: u64,
    /// The date that the content itself states, or the day of its newest entry.
    pub data_as_of: String,
    pub count: usize,
    /// The package that brought the entries, when they did not come from the source itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

/// The last request to one source.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeedAttempt {
    pub at_unix: u64,
    pub error: Option<String>,
}

/// Fills `sources` from the entries of a run that just ended, and derives its status.
pub(super) fn describe_received(snapshot: &mut LiveCveFeedSnapshot) {
    for source in [MSRC_SOURCE_FEED, KEV_SOURCE_FEED, NVIDIA_GPU_SOURCE_FEED] {
        let answered = snapshot.attempts.get(source).is_some_and(|attempt| attempt.error.is_none());
        let mut data = FeedSourceData { received_unix: snapshot.synced_at_unix, ..FeedSourceData::default() };
        for entry in snapshot.entries.iter().filter(|entry| entry.source_feed == source) {
            data.count += 1;
            let day = entry.release_date.get(..10).unwrap_or_default();
            if day > data.data_as_of.as_str() {
                data.data_as_of = day.to_string();
            }
        }
        if source == KEV_SOURCE_FEED && !snapshot.cisa_kev_catalog_version.is_empty() {
            // The version of the CISA list is its date, such as 2026.12.07.
            data.data_as_of = snapshot.cisa_kev_catalog_version.replace('.', "-");
        }
        if source == MSRC_SOURCE_FEED && data.count == 0 {
            data.data_as_of = snapshot.msrc_cutoff_iso.get(..10).unwrap_or_default().to_string();
        }
        if data.count > 0 || answered {
            snapshot.sources.insert(source.to_string(), data);
        }
    }
    let failed = snapshot.attempts.values().filter(|attempt| attempt.error.is_some()).count();
    snapshot.status = String::from(match failed {
        0 => "synced",
        n if n == snapshot.attempts.len() && snapshot.entries.is_empty() => "failed",
        _ => "partial",
    });
}

/// Puts the entries of an earlier run back for every source that did not answer completely this time.
pub(super) fn keep_failed_sources(next: &mut LiveCveFeedSnapshot, previous: Option<&LiveCveFeedSnapshot>) {
    let Some(previous) = previous else { return };
    let failed: Vec<String> =
        next.attempts.iter().filter(|(_, a)| a.error.is_some()).map(|(source, _)| source.clone()).collect();
    for source in failed {
        let Some(data) = previous.sources.get(&source) else { continue };
        next.entries.retain(|entry| entry.source_feed != source);
        next.entries.extend(previous.entries.iter().filter(|entry| entry.source_feed == source).cloned());
        next.sources.insert(source.clone(), data.clone());
        match source.as_str() {
            MSRC_SOURCE_FEED => next.msrc_delta_count = data.count,
            KEV_SOURCE_FEED => {
                next.cisa_kev_count = data.count;
                next.cisa_kev_catalog_version.clone_from(&previous.cisa_kev_catalog_version);
            }
            _ => next.nvidia_gpu_count = data.count,
        }
    }
    let newest = next.entries.iter().map(|entry| entry.release_date.as_str()).max().unwrap_or_default();
    if newest > next.msrc_latest_release_date.as_str() {
        next.msrc_latest_release_date = newest.to_string();
    }
    if next.status == "failed" {
        // Nothing new arrived, so the list is as old as before.
        next.synced_at_unix = previous.synced_at_unix;
    }
}

async fn saved_meta(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return Value::Null;
    }
    let sql = format!("SELECT value::text FROM state_kv WHERE key = '{LIVE_CVE_FEED_META_KV_KEY}' LIMIT 1");
    db.query_single_readonly(&sql)
        .await
        .ok()
        .and_then(|found| serde_json::from_str(&cell_str(found.rows.first()?, 0)).ok())
        .unwrap_or(Value::Null)
}

fn received_with(saved: &Value, held: &BTreeMap<String, FeedSourceData>) -> BTreeMap<String, FeedSourceData> {
    let mut received: BTreeMap<String, FeedSourceData> =
        serde_json::from_value(saved["last_received"].clone()).unwrap_or_default();
    for (source, data) in held {
        let slot = received.entry(source.clone()).or_default();
        if data.received_unix >= slot.received_unix {
            slot.clone_from(data);
        }
    }
    received
}

/// When each source was last received, also by a container that has since been replaced.
pub(super) async fn last_received(db: &DbHandle, snapshot: &LiveCveFeedSnapshot) -> BTreeMap<String, FeedSourceData> {
    received_with(&saved_meta(db).await, &snapshot.sources)
}

/// Why a source did not answer, in the few kinds that a person can act on.
pub(super) fn error_kind(error: &str) -> &'static str {
    let is = |part: &str| error.contains(part);
    if is("feed_request_timeout") || is("feed_transport_error") || is("feed_body_timeout") {
        "unreachable"
    } else if is("feed_http_status_") {
        "refused"
    } else {
        "unreadable"
    }
}

/// The public lists for the settings screen: what is in use, what was received last, and the last request.
pub async fn public_lists(db: &DbHandle) -> Value {
    let base = load_msrc_csaf_catalog_async().await;
    let held = held_snapshot().unwrap_or_default();
    let saved = saved_meta(db).await;
    let received = received_with(&saved, &held.sources);
    let mut attempts: BTreeMap<String, FeedAttempt> =
        serde_json::from_value(saved["attempts"].clone()).unwrap_or_default();
    for (source, attempt) in held.attempts {
        let slot = attempts.entry(source).or_default();
        if attempt.at_unix >= slot.at_unix {
            *slot = attempt;
        }
    }
    let lists: Vec<Value> =
        [("microsoft", MSRC_SOURCE_FEED), ("exploited", KEV_SOURCE_FEED), ("gpu", NVIDIA_GPU_SOURCE_FEED)]
            .iter()
            .map(|(id, source)| {
                json!({
                    "id": id,
                    "in_use": held.sources.get(*source),
                    "last_received": received.get(*source),
                    "attempt": attempts.get(*source).map(|a| json!({
                        "at_unix": a.at_unix,
                        "problem": a.error.as_deref().map(error_kind),
                    })),
                })
            })
            .collect();
    json!({
        "lists": lists,
        "base": {
            "revision": base.source_revision,
            "data_as_of": base.cves.iter().filter_map(|cve| cve.release_date.get(..10)).max(),
            "count": base.cves.len(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::live_cve_feed::LiveCveDeltaEntry;
    use super::*;

    fn entry(cve: &str, source: &str, day: &str) -> LiveCveDeltaEntry {
        serde_json::from_value(json!({"cve_id": cve, "source_feed": source, "release_date": day})).expect("entry")
    }

    fn run(at: u64, kev: Result<&[&str], &str>, msrc: Result<&[&str], &str>) -> LiveCveFeedSnapshot {
        let mut snapshot = LiveCveFeedSnapshot { synced_at_unix: at, ..LiveCveFeedSnapshot::default() };
        for (source, answer) in [(KEV_SOURCE_FEED, kev), (MSRC_SOURCE_FEED, msrc)] {
            let error = answer.err().map(String::from);
            snapshot.attempts.insert(source.into(), FeedAttempt { at_unix: at, error });
            for cve in answer.unwrap_or_default() {
                snapshot.entries.push(entry(cve, source, "2026-12-01T08:00:00Z"));
            }
        }
        describe_received(&mut snapshot);
        snapshot
    }

    #[test]
    fn a_blocked_source_keeps_its_entries_and_its_own_date() {
        let first = run(100, Ok(&["CVE-1", "CVE-2"]), Ok(&["CVE-3"]));
        assert_eq!(first.status, "synced");
        let mut second = run(200, Err("cisa_kev:feed_request_timeout"), Ok(&["CVE-3", "CVE-4"]));
        keep_failed_sources(&mut second, Some(&first));
        assert_eq!(second.status, "partial");
        assert_eq!(second.entries.len(), 4);
        assert_eq!(second.cisa_kev_count, 2);
        assert_eq!(second.sources[KEV_SOURCE_FEED].received_unix, 100, "old data must not look new");
        assert_eq!(second.sources[MSRC_SOURCE_FEED].received_unix, 200);
    }

    #[test]
    fn a_run_without_any_answer_is_failed_and_leaves_the_date_of_the_list() {
        let first = run(100, Ok(&["CVE-1"]), Ok(&["CVE-3"]));
        let mut second = run(200, Err("cisa_kev:feed_transport_error:x"), Err("msrc_page_1:feed_request_timeout"));
        keep_failed_sources(&mut second, Some(&first));
        assert_eq!((second.status.as_str(), second.synced_at_unix, second.entries.len()), ("failed", 100, 2));
        let mut never = run(200, Err("a"), Err("b"));
        keep_failed_sources(&mut never, None);
        assert!(never.status == "failed" && never.sources.is_empty(), "nothing was ever received");
    }

    #[test]
    fn a_replaced_container_still_knows_when_a_list_was_received() {
        let saved = json!({"last_received": {"cisa_kev": {"received_unix": 100, "data_as_of": "2026-12-01", "count": 5}}});
        assert_eq!(received_with(&saved, &BTreeMap::new())["cisa_kev"].count, 5);
        let newer = run(200, Ok(&["CVE-1"]), Err("x"));
        assert_eq!(received_with(&saved, &newer.sources)["cisa_kev"].received_unix, 200);
        assert!(received_with(&Value::Null, &BTreeMap::new()).is_empty());
    }

    #[test]
    fn an_error_becomes_a_kind_that_a_person_can_act_on() {
        assert_eq!(error_kind("cisa_kev:feed_request_timeout"), "unreachable");
        assert_eq!(error_kind("msrc_page_1:feed_transport_error:client error (Connect)"), "unreachable");
        assert_eq!(error_kind("nvd:feed_http_status_503"), "refused");
        assert_eq!(error_kind("cisa_kev_json_invalid"), "unreadable");
    }
}
