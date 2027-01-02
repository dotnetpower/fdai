// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The regular checks: questions that FDAI asks again at a set time for the person who set them up.
//!
//! What the person chose is one record (`chat:check:<id>`), and every change of it is in the audit log. What
//! happened is another one (`chat:check-state:<id>`), which the runs write. So a run never undoes an edit.

use super::*;
use crate::access_gate::PrivateDataViewer;
use crate::repos::evidence::report_schedules::{compute_next_run_epoch_s, epoch_to_utc_parts, timezone_offset_secs};
use serde::{Deserialize, Serialize};

const KEY: &str = "chat:check:";
const STATE: &str = "chat:check-state:";
/// How many checks one person and one installation may have.
pub(crate) const PER_PERSON: usize = 10;
pub(crate) const IN_TOTAL: usize = 50;
/// How many runs are kept. The answers themselves stay in the conversation of the check.
const RUNS_KEPT: usize = 30;
const MAX_ANSWER_CHARS: usize = 12_000;
/// A run that is longer under way was lost with its Console.
pub(crate) const LOST_AFTER_SECONDS: i64 = 20 * 60;
/// Nobody was in FDAI for this long, so nobody reads the results either.
const UNSEEN_AFTER_SECONDS: i64 = 60 * 86_400;
/// How often it is written down that the person was here.
const SEEN_EVERY_SECONDS: i64 = 86_400;
/// No time of its own: another system calls.
pub(crate) const CALLED: &str = "called";
pub(crate) const CADENCES: [&str; 6] = ["hourly", "daily", "weekdays", "weekly", "monthly", CALLED];

/// What the person chose.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Check {
    pub(crate) id: String,
    /// The account of the person. Empty on a Console without a sign-in check.
    pub(crate) owner: String,
    pub(crate) owner_email: String,
    pub(crate) owner_name: String,
    pub(crate) name: String,
    pub(crate) question: String,
    pub(crate) lang: String,
    pub(crate) cadence: String,
    /// 0 is Sunday.
    pub(crate) weekday: u8,
    pub(crate) day_of_month: u8,
    pub(crate) hour: u8,
    pub(crate) minute: u8,
    pub(crate) timezone: String,
    /// Tell the person only when the answer differs from the last one.
    pub(crate) only_changes: bool,
    /// The first moment after the last day, in seconds. 0 means no end.
    pub(crate) until: i64,
    /// How many runs on schedule. 0 means no end.
    pub(crate) max_runs: u32,
    pub(crate) enabled: bool,
    /// Goes up when the person asks for another signing key.
    #[serde(skip_serializing_if = "is_zero")]
    pub(crate) key_no: u32,
    pub(crate) created_at: i64,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(number: &u32) -> bool {
    *number == 0
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Run {
    pub(crate) at: i64,
    pub(crate) ended_at: i64,
    /// A person started it and not the schedule.
    pub(crate) by_hand: bool,
    /// `first`, `changed`, `same`, `answered` after a call of another system, or `failed`.
    pub(crate) status: String,
    pub(crate) summary: String,
    /// Why it failed.
    pub(crate) reason: String,
    /// Whether the inbox tells about it.
    pub(crate) told: bool,
}

/// What happened so far.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Progress {
    pub(crate) next_run: i64,
    /// 0 while nothing runs.
    pub(crate) running_since: i64,
    /// Runs on schedule since it was switched on.
    pub(crate) done: u32,
    /// Why FDAI stopped it: `finished`, `no_access` or `unseen`.
    pub(crate) paused: String,
    pub(crate) paused_at: i64,
    pub(crate) seen_at: i64,
    pub(crate) last_answer: String,
    /// The plan and the records of the last answer, so that the next run reads and compares the same.
    pub(crate) last_plan: Value,
    pub(crate) last_records: Vec<String>,
    /// The newest first.
    pub(crate) runs: Vec<Run>,
}

/// The day of the week at the place of the check. 0 is Sunday.
fn local_weekday(timezone: &str, moment: i64) -> u8 {
    epoch_to_utc_parts(moment + timezone_offset_secs(timezone)).6
}

impl Check {
    /// The next time after `after`. 0 for a check that waits for a call.
    pub(crate) fn next_after(&self, after: i64) -> i64 {
        let of = |cadence: &str, after| {
            compute_next_run_epoch_s(cadence, self.weekday, self.day_of_month, self.hour, self.minute, &self.timezone, after)
        };
        match self.cadence.as_str() {
            CALLED => 0,
            "hourly" => {
                let minute = i64::from(self.minute) * 60;
                let this_hour = after.div_euclid(3600) * 3600 + minute;
                if this_hour > after { this_hour } else { this_hour + 3600 }
            }
            "weekdays" => {
                let mut next = of("daily", after);
                while matches!(local_weekday(&self.timezone, next), 0 | 6) {
                    next = of("daily", next);
                }
                next
            }
            known => of(known, after),
        }
    }

    /// The conversation that holds all results of this check.
    pub(crate) fn session_id(&self) -> String {
        format!("check-{}", self.id)
    }

    /// Whether no run on schedule is left after `done` runs, when the next one would be at `next`.
    fn is_over(&self, done: u32, next: i64) -> bool {
        (self.max_runs > 0 && done >= self.max_runs) || (self.until > 0 && next >= self.until)
    }
}

impl Progress {
    /// A check that was just switched on or got another time.
    pub(crate) fn fresh(check: &Check, now: i64, before: Self) -> Self {
        Self { next_run: check.next_after(now), done: 0, paused: String::new(), paused_at: 0, seen_at: now, ..before }
    }

    pub(crate) fn is_running(&self, now: i64) -> bool {
        self.running_since > 0 && now - self.running_since < LOST_AFTER_SECONDS
    }

    fn pause(&mut self, reason: &str, now: i64) {
        self.paused = reason.to_string();
        self.paused_at = now;
    }

    /// Why this check must not run any more, before a run on schedule.
    pub(crate) fn must_stop(&self, may_ask: bool, now: i64) -> Option<&'static str> {
        if !may_ask {
            return Some("no_access");
        }
        (self.seen_at > 0 && now - self.seen_at > UNSEEN_AFTER_SECONDS).then_some("unseen")
    }

    /// A run that began at `since` never ended, because its Console was stopped.
    pub(crate) fn interrupted(&mut self, since: i64) {
        let run = Run { at: since, status: String::from("failed"), reason: String::from("interrupted"), ..Run::default() };
        self.runs.insert(0, run);
    }

    /// Another question is compared with nothing and read with a plan of its own.
    pub(crate) fn forget_answer(&mut self) {
        self.last_answer = String::new();
        self.last_plan = Value::Null;
        self.last_records = Vec::new();
    }

    /// Writes down how a run ended. `compared` is what differs from the last answer, and `None` after the first.
    pub(crate) fn ended(&mut self, check: &Check, by_hand: bool, outcome: Outcome, now: i64) {
        let mut run = Run { at: self.running_since.max(1), ended_at: now, by_hand, ..Run::default() };
        let failed_before = self.runs.first().is_some_and(|run| run.status == "failed");
        match outcome {
            Outcome::Answered { answer, summary, status, plan, records } => {
                self.last_plan = plan;
                self.last_records = records;
                run.status = status.to_string();
                run.summary = summary;
                run.told = !check.only_changes || status != "same";
                self.last_answer = answer.chars().take(MAX_ANSWER_CHARS).collect();
            }
            Outcome::Failed(reason) => {
                run.status = String::from("failed");
                run.reason = reason.to_string();
                // A check that fails every hour is told once.
                run.told = !failed_before;
            }
        }
        // The person who starts it by hand looks at the result anyway.
        run.told &= !by_hand;
        self.runs.insert(0, run);
        self.runs.truncate(RUNS_KEPT);
        self.running_since = 0;
        self.done += u32::from(!by_hand);
        if self.paused.is_empty() && check.is_over(self.done, self.next_run) {
            self.pause("finished", now);
        }
    }
}

pub(crate) enum Outcome {
    Answered { answer: String, summary: String, status: &'static str, plan: Value, records: Vec<String> },
    Failed(&'static str),
}

pub(crate) fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

async fn found(db: &DbHandle, condition: &str) -> Result<Vec<(Check, Progress)>, String> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every condition is constant text with quoted literals or a checked ID
    let sql = format!(
        "SELECT c.value::text, COALESCE(s.value, '{{}}'::jsonb)::text FROM state_kv c \
         LEFT JOIN state_kv s ON s.key = '{STATE}' || (c.value->>'id') \
         WHERE starts_with(c.key, '{KEY}') AND {condition} ORDER BY (c.value->>'created_at')::bigint DESC LIMIT {IN_TOTAL}"
    );
    Ok(db
        .query_single_readonly(&sql)
        .await?
        .rows
        .iter()
        .filter_map(|row| {
            let check = serde_json::from_str::<Check>(&cell_str(row, 0)).ok()?;
            Some((check, serde_json::from_str(&cell_str(row, 1)).unwrap_or_default()))
        })
        .collect())
}

pub(crate) async fn read(db: &DbHandle, id: &str) -> Result<Option<(Check, Progress)>, String> {
    if !is_id(id) {
        return Ok(None);
    }
    Ok(found(db, &format!("c.key = '{KEY}{id}'")).await?.pop())
}

/// The checks that this person may see, the newest first.
pub(crate) async fn listed(db: &DbHandle, viewer: &PrivateDataViewer) -> Result<Vec<(Check, Progress)>, String> {
    found(db, &viewer.owner_condition("(c.value->>'owner')")).await
}

/// How many checks a person and the installation have.
pub(crate) async fn counts(db: &DbHandle, owner: &str) -> Result<(usize, usize), String> {
    let all = found(db, "TRUE").await?;
    Ok((all.iter().filter(|(check, _)| check.owner == owner).count(), all.len()))
}

/// The checks that have to run now.
pub(crate) async fn due(db: &DbHandle, now: i64) -> Result<Vec<(Check, Progress)>, String> {
    let open = format!(
        "c.value->>'enabled' = 'true' AND COALESCE(s.value->>'paused', '') = '' \
         AND (s.value->>'next_run')::bigint BETWEEN 1 AND {now}"
    );
    Ok(found(db, &open).await?.into_iter().filter(|(_, progress)| !progress.is_running(now)).collect())
}

pub(crate) async fn save(db: &DbHandle, check: &Check, by: &str) -> Result<(), String> {
    let value = serde_json::to_string(check).map_err(|e| e.to_string())?;
    let once = format!("{}:{}", check.id, fdai_contracts::digest::sha256_hex_raw(format!("{value}{}", now_nanos()).as_bytes()));
    db.execute_audited_kv_mutation(&format!("{KEY}{}", check.id), &value, by, "chat_regular_check", &once).await.map(|_| ())
}

fn now_nanos() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos())
}

/// The end of a check is in the audit log too. The conversation with its results stays.
pub(crate) async fn delete(db: &DbHandle, check: &Check, by: &str) -> Result<(), String> {
    save(db, &Check { enabled: false, ..check.clone() }, by).await?;
    let sql = format!("DELETE FROM state_kv WHERE key IN ({}, {})", pg_quote_literal(&format!("{KEY}{}", check.id)), pg_quote_literal(&format!("{STATE}{}", check.id)));
    db.change_shared_chat_state(&sql).await.map(|_| ())
}

pub(crate) async fn save_progress(db: &DbHandle, id: &str, progress: &Progress) -> Result<(), String> {
    let value = serde_json::to_string(progress).map_err(|e| e.to_string())?;
    // A check that was deleted meanwhile does not come back.
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) SELECT {state}, {}::jsonb, now() \
         WHERE EXISTS (SELECT 1 FROM state_kv WHERE key = {}) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
        pg_quote_literal(&value),
        pg_quote_literal(&format!("{KEY}{id}")),
        state = pg_quote_literal(&format!("{STATE}{id}")),
    );
    db.change_shared_chat_state(&sql).await.map(|_| ())
}

/// Starts a run, when no other Console did. A run on schedule sets the next time before it begins, so a
/// Console that stops in the middle does not make another one repeat it.
pub(crate) async fn claim(db: &DbHandle, check: &Check, before: &Progress, by_hand: bool, now: i64) -> Result<bool, String> {
    let next = if by_hand { before.next_run } else { check.next_after(now) };
    let patch = json!({ "running_since": now, "next_run": next }).to_string();
    let sql = format!(
        "UPDATE state_kv SET value = value || {}::jsonb, updated_at = now() WHERE key = {} \
         AND (value->>'next_run')::bigint = {} AND COALESCE((value->>'running_since')::bigint, 0) < {} RETURNING key",
        pg_quote_literal(&patch),
        pg_quote_literal(&format!("{STATE}{}", check.id)),
        before.next_run,
        now - LOST_AFTER_SECONDS,
    );
    Ok(!db.change_shared_chat_state(&sql).await?.rows.is_empty())
}

/// Stops a check that must not go on, and says why.
pub(crate) async fn stop(db: &DbHandle, check: &Check, mut progress: Progress, reason: &str, now: i64) -> Result<(), String> {
    progress.pause(reason, now);
    save_progress(db, &check.id, &progress).await
}

/// Notes once a day that the person of these checks is still here.
pub(crate) async fn note_seen(db: &DbHandle, checks: &[(Check, Progress)], now: i64) {
    let old: Vec<String> = checks
        .iter()
        .filter(|(_, progress)| now - progress.seen_at > SEEN_EVERY_SECONDS)
        .map(|(check, _)| pg_quote_literal(&format!("{STATE}{}", check.id)))
        .collect();
    if old.is_empty() || !db.mutations_allowed() {
        return;
    }
    let sql = format!("UPDATE state_kv SET value = value || '{{\"seen_at\": {now}}}'::jsonb WHERE key IN ({})", old.join(", "));
    if let Err(reason) = db.change_shared_chat_state(&sql).await {
        // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
        eprintln!("[fdai-console] the last visit for the regular checks was not saved: {}", reason.escape_debug());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    /// 2026-12-18 08:30 in Seoul, a Friday.
    const FRIDAY: i64 = 1_797_550_200;

    fn check(cadence: &str) -> Check {
        Check {
            id: "0".repeat(32),
            cadence: cadence.to_string(),
            weekday: 1,
            day_of_month: 1,
            hour: 9,
            timezone: String::from("Asia/Seoul"),
            enabled: true,
            ..Check::default()
        }
    }

    #[test]
    fn every_rhythm_has_its_next_time() {
        let hour = 3600;
        let nine = FRIDAY + hour / 2;
        assert_eq!(local_weekday("Asia/Seoul", FRIDAY), 5);
        assert_eq!(check("daily").next_after(FRIDAY), nine);
        assert_eq!(check("weekdays").next_after(FRIDAY), nine);
        assert_eq!(check("weekdays").next_after(nine), nine + 3 * 24 * hour, "no run on the weekend");
        assert_eq!(check("weekly").next_after(FRIDAY), nine + 3 * 24 * hour);
        let hourly = Check { minute: 15, ..check("hourly") };
        assert_eq!(hourly.next_after(FRIDAY), FRIDAY + 45 * 60);
        assert_eq!(hourly.next_after(FRIDAY + 45 * 60), FRIDAY + 105 * 60);
    }

    fn answered(status: &'static str) -> Outcome {
        Outcome::Answered { answer: String::from("a"), summary: String::from("s"), status, plan: Value::Null, records: Vec::new() }
    }

    #[test]
    fn only_a_change_is_told_and_a_failure_is_told_once() {
        let quiet = Check { only_changes: true, ..check("daily") };
        let mut progress = Progress::fresh(&quiet, FRIDAY, Progress::default());
        for outcome in [answered("first"), answered("same"), answered("changed"), Outcome::Failed("no_model"), Outcome::Failed("no_model"), answered("same")] {
            progress.ended(&quiet, false, outcome, FRIDAY);
        }
        progress.ended(&quiet, true, answered("changed"), FRIDAY);
        let told: Vec<bool> = progress.runs.iter().rev().map(|run| run.told).collect();
        assert_eq!(told, [true, false, true, true, false, false, false]);
        assert_eq!(progress.done, 6, "a run by hand does not count");

        let loud = check("daily");
        let mut progress = Progress::fresh(&loud, FRIDAY, Progress::default());
        progress.ended(&loud, false, answered("same"), FRIDAY);
        assert!(progress.runs[0].told);
    }

    #[test]
    fn it_stops_at_its_end_without_access_and_without_a_reader() {
        let twice = Check { max_runs: 2, ..check("daily") };
        let mut progress = Progress::fresh(&twice, FRIDAY, Progress::default());
        progress.ended(&twice, false, answered("first"), FRIDAY);
        assert_eq!(progress.paused, "");
        progress.ended(&twice, false, answered("same"), FRIDAY);
        assert_eq!(progress.paused, "finished");
        assert_eq!(Progress::fresh(&twice, FRIDAY, progress).paused, "", "switched on again");

        let dated = Check { until: FRIDAY + 3600, ..check("daily") };
        let mut progress = Progress::fresh(&dated, FRIDAY, Progress::default());
        progress.next_run = dated.next_after(progress.next_run);
        progress.ended(&dated, false, answered("first"), FRIDAY);
        assert_eq!(progress.paused, "finished");

        let here = Progress { seen_at: FRIDAY, ..Progress::default() };
        assert_eq!(here.must_stop(true, FRIDAY + 86_400), None);
        assert_eq!(here.must_stop(false, FRIDAY), Some("no_access"));
        assert_eq!(here.must_stop(true, FRIDAY + 61 * 86_400), Some("unseen"));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn one_console_runs_it_and_an_edit_survives() {
        let graph = TestGraph::create("regular_checks", &[], &[]).await;
        graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now())").await;
        let db = graph.writable();
        let ann = Check { owner: String::from("ann"), name: String::from("it's"), ..check("daily") };
        let bob = Check { id: "1".repeat(32), owner: String::from("bob"), enabled: false, ..check("daily") };
        let first = Progress::fresh(&ann, FRIDAY, Progress::default());
        save_progress(&db, &ann.id, &first).await.expect("nothing to write");
        let none = read(&db, &ann.id).await.expect("read").is_none();
        for check in [&ann, &bob] {
            save(&db, check, "ann").await.expect("saved");
            save_progress(&db, &check.id, &first).await.expect("saved");
        }
        let early = due(&db, FRIDAY).await.expect("due").len();
        let now = first.next_run + 5;
        let due_now = due(&db, now).await.expect("due");
        let (one, two) = tokio::join!(claim(&db, &ann, &first, false, now), claim(&db, &ann, &first, false, now));
        let later = due(&db, now + 1).await.expect("due").len();

        // The person renames it while it runs.
        save(&db, &Check { name: String::from("new"), ..ann.clone() }, "ann").await.expect("saved");
        let (_, mut running) = read(&db, &ann.id).await.expect("read").expect("stored");
        let was_running = running.is_running(now);
        running.ended(&ann, false, answered("first"), now + 9);
        save_progress(&db, &ann.id, &running).await.expect("saved");
        let (after, progress) = read(&db, &ann.id).await.expect("read").expect("stored");
        let all = [PrivateDataViewer::signed_in("ann", false), PrivateDataViewer::signed_in("bob", false), PrivateDataViewer::default()];
        let mut seen = Vec::new();
        for viewer in &all {
            seen.push(listed(&db, viewer).await.expect("list").len());
        }
        let counted = counts(&db, "ann").await;
        note_seen(&db, &[(after.clone(), progress.clone())], now + 90_000).await;
        let (_, noted) = read(&db, &ann.id).await.expect("read").expect("stored");
        delete(&db, &after, "ann").await.expect("deleted");
        save_progress(&db, &ann.id, &progress).await.expect("nothing to write");
        let gone = db.query_single_readonly("SELECT count(*) FROM state_kv WHERE key LIKE '%000000'").await.expect("count");
        let gone = cell_i64(&gone.rows[0], 0);
        drop(db);
        graph.remove().await;

        assert!(none);
        assert_eq!((early, due_now.len(), later), (0, 1, 0));
        assert_eq!(due_now[0].0, ann);
        assert_ne!(one.expect("claim"), two.expect("claim"), "only one Console runs it");
        assert!(was_running);
        assert_eq!(after.name, "new");
        assert_eq!((progress.running_since, progress.runs.len(), progress.next_run), (0, 1, first.next_run + 86_400));
        assert_eq!(seen, [1, 1, 2]);
        assert_eq!(counted, Ok((1, 2)));
        assert_eq!(noted.seen_at, now + 90_000);
        assert_eq!(gone, Some(0));
    }
}
