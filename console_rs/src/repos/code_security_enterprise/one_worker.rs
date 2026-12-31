// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One Console keeps the vulnerability lists and compares with them, also when several run.
//!
//! The lists lie on the disk of each container. Without this, a container that has just started would compare
//! with fewer lists, and every container would replace the results of the others. The Console that works says
//! in the database which lists it has, so that every screen shows the same.

use super::*;
use fdai_contracts::digest::sha256_hex_raw;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

const KEY: &str = "runtime:vulnerability-list:worker:v1";
/// A person asked for a download. Every Console can take the request, and the one that works carries it out.
pub const REFRESH_REQUEST_KEY: &str = "operator-state:vulnerability-data:packages:request";
const SIGN_EVERY: Duration = Duration::from_secs(15);
/// Another Console takes over after this time without a sign.
const HELD_FOR_S: i64 = 120;
/// This Console stops a little earlier than another one starts.
const SURE_FOR_S: i64 = 90;
/// An older result says too little, so a comparison with fewer lists is better then.
const OLD_AFTER_S: i64 = 14 * 86_400;
/// Set before a stored value when the packages changed since that comparison.
const AGAIN: char = '!';

static STARTED: AtomicBool = AtomicBool::new(false);
static SURE_UNTIL_S: AtomicI64 = AtomicI64::new(0);

/// Whether this Console compares and downloads. A Console without the worker does its own work.
pub(super) fn works_here() -> bool {
    !STARTED.load(Ordering::Relaxed) || now_epoch_s() < SURE_UNTIL_S.load(Ordering::Relaxed)
}

fn own_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let started = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let host = std::env::var("HOSTNAME").unwrap_or_default();
        sha256_hex_raw(format!("{host}\n{}\n{started}", std::process::id()).as_bytes())[..24].to_owned()
    })
}

/// Shows what this Console has, and keeps or takes the work.
async fn sign(db: &DbHandle) {
    let schedule = package_list_schedule();
    let state = json!({ "holder": own_name(), "lists": without_folder(read_osv_db_freshness()), "running": schedule.running, "next_run_unix": schedule.next_run_unix });
    match db.hold_shared_job(KEY, &state, HELD_FOR_S).await {
        Ok(true) => SURE_UNTIL_S.store(now_epoch_s() + SURE_FOR_S, Ordering::Relaxed),
        Ok(false) => SURE_UNTIL_S.store(0, Ordering::Relaxed),
        // The time runs out by itself when the database stays away.
        Err(reason) => eprintln!("vulnerability lists: the working Console is not known: {reason}"),
    }
}

fn without_folder(mut lists: Value) -> Value {
    if let Some(lists) = lists.as_object_mut() {
        lists.remove("db_dir");
    }
    lists
}

pub(super) fn spawn(db: DbHandle) {
    STARTED.store(true, Ordering::Relaxed);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(SIGN_EVERY);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            sign(&db).await;
        }
    });
}

/// What the working Console last said: `{lists, running, next_run_unix}`. This Console alone when there is none.
pub(super) async fn shared(db: &DbHandle) -> Value {
    let said = if db.is_configured() { db.query_single_readonly(&format!("SELECT value::text FROM state_kv WHERE key = '{KEY}'")).await.ok() } else { None };
    let said = said.and_then(|found| found.rows.first().map(|row| parse_json_cell(row, 0))).filter(|said| said["lists"].is_object());
    said.unwrap_or_else(|| {
        let schedule = package_list_schedule();
        json!({ "lists": read_osv_db_freshness(), "running": schedule.running, "next_run_unix": schedule.next_run_unix })
    })
}

/// The lists of a comparison: a digest of their content, when they were built, and their names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Lists {
    digest: String,
    built_s: i64,
    pub(super) kinds: BTreeSet<String>,
}

impl Lists {
    /// The lists that this Console has now, or `None` without any.
    pub(super) fn here(repo_root: &Path) -> Option<Self> {
        let freshness = read_osv_db_freshness();
        if freshness["total_advisories"].as_u64().unwrap_or(0) == 0 {
            return None;
        }
        let dir = resolve_offline_osv_db_dir()?;
        let meta: Value = serde_json::from_slice(&std::fs::read(dir.join("osv-index-meta.json")).ok()?).ok()?;
        // Another analyzer can find more with the same lists.
        let analyzer = resolve_fdai_code_analyzer_binary(repo_root).and_then(|(path, _)| std::fs::metadata(path).ok()).map_or(0, |file| file.len());
        let exploited = std::fs::read(dir.join("kev-catalog.json")).unwrap_or_default();
        Some(Self::of(&meta, &exploited, analyzer))
    }

    fn of(meta: &Value, exploited: &[u8], analyzer: u64) -> Self {
        // The files name the time of their making. Their tables hold only the content, one digest for each package.
        let mut parts: Vec<String> = meta["shard_sha256"].as_object().into_iter().flatten().filter(|(name, _)| name.ends_with(".off")).map(|(name, digest)| format!("{name}={digest}")).collect();
        if parts.is_empty() {
            parts.push(meta["built_at_unix_s"].to_string());
        }
        parts.push(sha256_hex_raw(exploited));
        parts.push(analyzer.to_string());
        Self {
            digest: sha256_hex_raw(parts.join("\n").as_bytes())[..16].to_owned(),
            built_s: meta["built_at_unix_s"].as_i64().unwrap_or(0),
            kinds: meta["ecosystems"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
        }
    }

    pub(super) fn text(&self) -> String {
        format!("{}|{}|{}", self.digest, self.built_s, self.kinds.iter().map(String::as_str).collect::<Vec<_>>().join(","))
    }

    /// `None` for what an earlier version stored, which did not name the lists.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim_start_matches(AGAIN).splitn(3, '|');
        let (digest, built_s, kinds) = (parts.next()?.to_owned(), parts.next()?.parse().ok()?, parts.next()?);
        Some(Self { digest, built_s, kinds: kinds.split(',').filter(|kind| !kind.is_empty()).map(str::to_owned).collect() })
    }
}

/// SQL: the stored value after the packages changed. The earlier lists stay known, so that fewer never replace them.
pub(super) fn compare_again_sql(column: &str) -> String {
    format!("CASE WHEN {column} = '' OR {column} LIKE '{AGAIN}%' THEN {column} ELSE '{AGAIN}' || {column} END")
}

/// Whether the stored result belongs to the packages that are stored now.
pub(super) fn is_compared(stored: &str) -> bool {
    !stored.is_empty() && !stored.starts_with(AGAIN)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    Nothing,
    Compare,
    /// The stored result used more or newer lists. The names are the ones that are missing here.
    Wait(BTreeSet<String>),
}

pub(super) fn next(own: &Lists, stored: &str, now_s: i64) -> Next {
    let Some(used) = Lists::parse(stored) else { return Next::Compare };
    if used.digest == own.digest {
        return if is_compared(stored) { Next::Nothing } else { Next::Compare };
    }
    let missing: BTreeSet<String> = used.kinds.difference(&own.kinds).cloned().collect();
    // More lists say more than a few newer ones, and changed packages need a comparison in any case.
    let better = own.built_s >= used.built_s || own.kinds.len() > used.kinds.len() || !is_compared(stored);
    if now_s - used.built_s > OLD_AFTER_S || (missing.is_empty() && better) {
        Next::Compare
    } else {
        Next::Wait(missing)
    }
}

/// The lists that recent results used, so that a new Console gets all of them at once.
pub(super) async fn lists_in_results(db: &DbHandle) -> BTreeSet<String> {
    let found = db.query_single_readonly("SELECT DISTINCT compared_with FROM code_security_software_inventory WHERE compared_with <> '' LIMIT 1000").await;
    let used = found.map(|found| found.rows).unwrap_or_default().into_iter().filter_map(|row| Lists::parse(&cell_str(&row, 0)));
    used.filter(|used| now_epoch_s() - used.built_s <= OLD_AFTER_S).flat_map(|used| used.kinds).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn meta(built: i64, content: &str, kinds: &[&str]) -> Value {
        json!({ "built_at_unix_s": built, "ecosystems": kinds, "shard_sha256": { "osv-index-npm.json": format!("{built}"), "osv-index-npm.json.off": content } })
    }

    fn lists(built: i64, content: &str, kinds: &[&str]) -> Lists {
        Lists::of(&meta(built, content, kinds), b"kev", 1)
    }

    #[test]
    fn the_same_content_is_the_same_list_whenever_it_was_received() {
        let (a, b) = (lists(NOW, "x", &["npm"]), lists(NOW + 90, "x", &["npm"]));
        assert_eq!(a.digest, b.digest);
        assert_eq!(next(&b, &a.text(), NOW), Next::Nothing);
        assert_ne!(a.digest, Lists::of(&meta(NOW, "x", &["npm"]), b"newer", 1).digest, "the exploited ones count too");
        assert_ne!(a.digest, Lists::of(&meta(NOW, "x", &["npm"]), b"kev", 2).digest, "another analyzer finds more");
        assert_eq!(Lists::parse(&a.text()), Some(a));
    }

    #[test]
    fn fewer_or_older_lists_never_replace_a_result() {
        let wide = lists(NOW, "x", &["Ubuntu", "npm"]).text();
        let narrow = lists(NOW + 60, "y", &["npm"]);
        assert_eq!(next(&narrow, &wide, NOW), Next::Wait(BTreeSet::from([String::from("Ubuntu")])));
        assert_eq!(next(&narrow, &format!("!{wide}"), NOW), Next::Wait(BTreeSet::from([String::from("Ubuntu")])), "also after a new reading");
        assert_eq!(next(&lists(NOW - 60, "y", &["Ubuntu", "npm"]), &wide, NOW), Next::Wait(BTreeSet::new()), "older");
        assert_eq!(next(&lists(NOW - 60, "y", &["Ubuntu", "npm"]), &format!("!{wide}"), NOW), Next::Compare, "the packages changed");
        assert_eq!(next(&lists(NOW - 60, "y", &["Go", "Ubuntu", "npm"]), &wide, NOW), Next::Compare, "older, but more of them");
        assert_eq!(next(&lists(NOW + 60, "y", &["Ubuntu", "npm"]), &wide, NOW), Next::Compare);
        assert_eq!(next(&narrow, &wide, NOW + 15 * 86_400), Next::Compare, "an old result is worth less");
        assert_eq!(next(&narrow, "", NOW), Next::Compare);
        assert_eq!(next(&narrow, "1798243200:638568", NOW), Next::Compare, "stored by an earlier version");
    }

    #[test]
    fn a_new_reading_is_compared_again_with_the_same_lists() {
        let own = lists(NOW, "x", &["npm"]);
        assert_eq!(next(&own, &format!("!{}", own.text()), NOW), Next::Compare);
        assert!(is_compared(&own.text()) && !is_compared("") && !is_compared("!a|1|npm"));
    }

    /// Run it with `scripts/automation/with-local-test-database.sh`.
    #[tokio::test]
    #[ignore = "needs a disposable PostgreSQL server"]
    async fn one_of_several_consoles_works_and_another_takes_over() {
        let graph = crate::repos::test_graph::TestGraph::create("one_worker", &[], &[]).await;
        graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())").await;
        let db = graph.writable();
        let of = |holder: &str| json!({ "holder": holder, "lists": { "total_advisories": holder.len() } });
        // All start in the same moment.
        let (a, bb, ccc) = (of("a"), of("bb"), of("ccc"));
        let (x, y, z) = tokio::join!(db.hold_shared_job(KEY, &a, 120), db.hold_shared_job(KEY, &bb, 120), db.hold_shared_job(KEY, &ccc, 120));
        let first = [x, y, z].map(|held| held.expect("saved"));
        let holder = shared(&db).await["holder"].as_str().unwrap_or("").to_owned();
        let again = db.hold_shared_job(KEY, &of(&holder), 120).await;
        let other = db.hold_shared_job(KEY, &of("dddd"), 120).await;
        let shown = shared(&db).await["holder"].clone();
        graph.run("UPDATE state_kv SET updated_at = now() - interval '121 seconds'").await;
        let taken = db.hold_shared_job(KEY, &of("dddd"), 120).await;
        let lost = db.hold_shared_job(KEY, &of(&holder), 120).await;
        graph.remove().await;
        assert_eq!(first.iter().filter(|held| **held).count(), 1, "one works");
        assert_eq!((again, other, shown), (Ok(true), Ok(false), json!(holder)));
        assert_eq!((taken, lost), (Ok(true), Ok(false)), "after a time without a sign");
    }
}
