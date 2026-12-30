// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Uses the CISA and NVIDIA lists of a vulnerability data package.
//!
//! Each list is judged by itself: the package replaces only what is older here, so a source that a firewall
//! lets through keeps its fresher answer.

use super::cve_feed_sources::{FeedSourceData, KEV_SOURCE_FEED};
use super::live_cve_feed::{
    baseline_max_release_date, bump_live_sync_generation, live_snapshot_lock, parse_cisa_kev_catalog,
    save_live_cve_cache_atomic, sync_singleflight_lock, LiveCveDeltaEntry, LiveCveFeedSnapshot,
};
use super::nvidia_gpu_cve_feed::parse_nvd_nvidia_gpu_page;
use super::*;

struct PackagedList {
    source: &'static str,
    /// The version of the CISA list. Other lists have none.
    catalog_version: String,
    entries: Vec<LiveCveDeltaEntry>,
    data: FeedSourceData,
}

fn packaged(source: &'static str, entries: Vec<LiveCveDeltaEntry>, data_as_of: String, version: &str, as_of_unix: u64) -> PackagedList {
    let data = FeedSourceData { received_unix: as_of_unix, data_as_of, count: entries.len(), package: Some(version.to_owned()) };
    PackagedList { source, catalog_version: String::new(), entries, data }
}

fn read_lists(kev: &str, nvidia_pages: &[String], version: &str, as_of_unix: u64) -> Result<Vec<PackagedList>, String> {
    let (catalog_version, entries) = parse_cisa_kev_catalog(kev)?;
    let mut exploited = packaged(KEV_SOURCE_FEED, entries, catalog_version.replace('.', "-"), version, as_of_unix);
    exploited.catalog_version = catalog_version;
    let mut gpu = Vec::new();
    for page in nvidia_pages {
        gpu.extend(parse_nvd_nvidia_gpu_page(page)?.entries);
    }
    let newest = gpu.iter().filter_map(|entry| entry.release_date.get(..10)).max().unwrap_or_default().to_owned();
    let gpu = packaged(NVIDIA_GPU_SOURCE_FEED, gpu, newest, version, as_of_unix);
    Ok([exploited, gpu].into_iter().filter(|list| !list.entries.is_empty()).collect())
}

/// Puts the packaged lists into `held` where they are newer, and names the sources that changed.
fn take_newer(held: &mut LiveCveFeedSnapshot, lists: Vec<PackagedList>) -> Vec<&'static str> {
    let mut taken = Vec::new();
    for list in lists {
        if held.sources.get(list.source).is_some_and(|own| own.package == list.data.package) {
            taken.push(list.source); // Read before the service restarted.
            continue;
        }
        let newer = held.sources.get(list.source).is_none_or(|own| {
            own.received_unix < list.data.received_unix && own.data_as_of <= list.data.data_as_of
        });
        if !newer {
            continue;
        }
        held.entries.retain(|entry| entry.source_feed != list.source);
        for entry in &list.entries {
            if entry.release_date > held.msrc_latest_release_date {
                held.msrc_latest_release_date.clone_from(&entry.release_date);
            }
        }
        held.entries.extend(list.entries);
        if list.source == KEV_SOURCE_FEED {
            held.cisa_kev_count = list.data.count;
            held.cisa_kev_catalog_version = list.catalog_version;
        } else {
            held.nvidia_gpu_count = list.data.count;
        }
        held.synced_at_unix = held.synced_at_unix.max(list.data.received_unix);
        held.sources.insert(list.source.to_owned(), list.data);
        taken.push(list.source);
    }
    if !taken.is_empty() && matches!(held.status.as_str(), "" | "failed") {
        held.status = String::from("cached");
    }
    taken
}

/// Uses the lists of a checked package. Returns the sources that changed, which may be none.
pub async fn use_packaged_lists(workspace_root: &Path, kev: &str, nvidia_pages: &[String], version: &str, as_of_unix: u64) -> Result<Vec<&'static str>, String> {
    let lists = read_lists(kev, nvidia_pages, version, as_of_unix)?;
    // A download that runs at the same time would write its older view over this one.
    let _guard = sync_singleflight_lock().lock().await;
    let mut held = match super::live_cve_feed::held_snapshot() {
        Some(held) => held,
        None => LiveCveFeedSnapshot {
            schema_version: String::from("1.0.0"),
            msrc_cutoff_iso: baseline_max_release_date(load_msrc_csaf_catalog_async().await),
            ..LiveCveFeedSnapshot::default()
        },
    };
    let taken = take_newer(&mut held, lists);
    if !taken.is_empty() {
        let _ = save_live_cve_cache_atomic(workspace_root, &held);
        if let Ok(mut slot) = live_snapshot_lock().write() {
            *slot = Some(held);
        }
        bump_live_sync_generation();
    }
    Ok(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEV: &str = r#"{"catalogVersion":"2026.12.28","vulnerabilities":[
        {"cveID":"CVE-2026-10001","vendorProject":"Example","product":"Server","vulnerabilityName":"Example","dateAdded":"2026-12-28","dueDate":"2027-01-18"}]}"#;

    fn lists(at: u64) -> Vec<PackagedList> {
        read_lists(KEV, &[], "2026.12.29", at).expect("lists")
    }

    #[test]
    fn a_package_fills_what_is_missing_and_never_replaces_newer_data() {
        let mut held = LiveCveFeedSnapshot::default();
        assert_eq!(take_newer(&mut held, lists(200)), [KEV_SOURCE_FEED]);
        assert_eq!((held.cisa_kev_count, held.status.as_str(), held.entries.len()), (1, "cached", 1));
        assert_eq!(held.sources[KEV_SOURCE_FEED].package.as_deref(), Some("2026.12.29"));

        assert_eq!(take_newer(&mut held, lists(200)).len(), 1, "the same package is still in use");
        assert_eq!(held.entries.len(), 1);
        held.sources.get_mut(KEV_SOURCE_FEED).expect("kev").package = Some(String::from("2026.12.30"));
        assert!(take_newer(&mut held, lists(100)).is_empty(), "an older package");
        assert_eq!(take_newer(&mut held, lists(300)).len(), 1);
        assert_eq!(held.entries.len(), 1, "the earlier entries are gone");

        let own = held.sources.get_mut(KEV_SOURCE_FEED).expect("kev");
        own.package = None;
        own.data_as_of = String::from("2026-12-30");
        assert!(take_newer(&mut held, lists(400)).is_empty(), "the list here has a later date of its own");
    }

    #[test]
    fn an_unreadable_list_changes_nothing() {
        assert!(read_lists("{}", &[], "2026.12.29", 1).is_err());
        assert!(read_lists(KEV, &[String::from("no json")], "2026.12.29", 1).is_err());
    }
}
