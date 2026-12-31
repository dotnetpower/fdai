// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a mute changed, and which mute could help next.
//!
//! Both are counted from the stored alerts when somebody opens the screen, so nothing new is recorded about
//! people. A suggestion is only shown: a person opens the same form and decides. The one new record is that
//! a suggestion stays away for a while.

use super::alert_mutes::{now, refused, stored, Past, Refusal, Row};
use super::*;
use fdai_contracts::digest::sha256_hex_raw;
use fdai_domain_core::{
    alert_mute::{can_be_muted, group_name, group_path, neutral_path, recorded_account, Act, AlertMute, PRODUCTION_GROUPS_SQL},
    anti_hallucination::parse_rfc3339_epoch_secs,
};
use std::collections::{BTreeMap, BTreeSet};

const DAY: i64 = 86_400;
const WEEK: i64 = 7 * DAY;
/// Mutes stay readable for 90 days, and each is compared with the week before it.
const READ_DAYS: i64 = 97;
const READ_LIMIT: usize = 50_000;
/// Fewer alerts than this say nothing about a change.
const ENOUGH: usize = 20;
const HIDDEN_KEY_PREFIX: &str = "runtime:alert-suggestion:";
const HIDDEN_SECS: i64 = 30 * DAY;
/// Suggestions need this much history.
const HISTORY_SECS: i64 = 14 * DAY;
const WORK_ALERTS: usize = 50;
const WORK_DAYS: usize = 2;
const CHECKED_TIMES: usize = 5;
const CHECKED_DAYS: usize = 3;
/// A mute that was ended this soon covered too much.
const QUICK_END_SECS: i64 = 600;
const QUICK_ENDS: usize = 2;
/// Alerts that one person handled with one press are stored one after the other.
const SAME_PRESS_SECS: i64 = 2;
const SUGGESTED: usize = 5;

#[derive(Clone, Debug, Default)]
struct Seen {
    kind: String,
    severity: String,
    account: String,
    path: String,
    at: i64,
    mute_id: String,
    is_incident: bool,
    /// When and by whom it was checked. Closing the alerts of deleted resources is not a check.
    checked: Option<(i64, String)>,
}

impl Seen {
    fn place(&self) -> &str {
        group_path(&self.path).unwrap_or(&self.path)
    }

    /// Whether this mute would have covered the alert, whenever it came.
    fn is_in(&self, mute: &AlertMute, production: &BTreeSet<String>) -> bool {
        let act = Act {
            kind: &self.kind,
            severity: &self.severity,
            title: "",
            account: &self.account,
            path: &self.path,
            is_production: production.contains(self.place()),
        };
        mute.covers(&act, mute.from)
    }
}

struct Records {
    /// The newest first.
    alerts: Vec<Seen>,
    /// The records are complete from here on.
    since: i64,
    production: BTreeSet<String>,
    mutes: Vec<Value>,
    /// Times at which somebody took back a check.
    reopened: Vec<i64>,
    /// Suggestions that stay away now.
    hidden: BTreeSet<String>,
    now: i64,
}

async fn read(db: &DbHandle) -> Result<Records, Refusal> {
    if !db.is_configured() {
        return Err((503, "postgres_unconfigured"));
    }
    let now = now();
    // Only the account that FDAI wrote at the start of the details is certain.
    let alerts = format!(
        "SELECT substr(key, length('runtime:operational-alert:') + 1), COALESCE(value->>'category', ''), \
           lower(COALESCE(value->>'severity', '')), COALESCE(NULLIF(value->>'resource', ''), value->>'resource_ref', ''), \
           COALESCE(substring(value->>'observation' from '^[^[]*\\[actor=([^];]*)'), ''), \
           COALESCE(NULLIF(value->>'first_detected_at', ''), NULLIF(value->>'detected_at', ''), \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), \
           COALESCE(value->>'mute_id', ''), COALESCE(value->>'disposition', ''), \
           CASE WHEN value->>'state' = 'acknowledged' THEN COALESCE(value->>'acknowledged_at', '') ELSE '' END, \
           COALESCE(value->>'acknowledged_by', ''), to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND updated_at >= now() - interval '{READ_DAYS} days' \
         ORDER BY updated_at DESC, key LIMIT {}",
        READ_LIMIT + 1
    );
    let incidents = "SELECT DISTINCT jsonb_array_elements_text(CASE WHEN jsonb_typeof(history->0->'entry'->'source_alert_ids') = 'array' \
        THEN history->0->'entry'->'source_alert_ids' ELSE '[]'::jsonb END) FROM operator_incident_projection";
    let reopened = format!(
        "SELECT (value->>'recorded_epoch_s')::bigint FROM state_kv WHERE key LIKE 'console-audit:operations.alert.reopen:%' \
           AND updated_at >= now() - interval '{READ_DAYS} days' LIMIT {READ_LIMIT}"
    );
    // fdai-ignore: fdai-ql/rust-sqli-format reason=only a constant of this module and the current time are inserted, and no request value reaches the query
    let hidden = format!(
        "SELECT substr(key, length('{HIDDEN_KEY_PREFIX}') + 1) FROM state_kv WHERE key LIKE '{HIDDEN_KEY_PREFIX}%' \
           AND (value->>'until')::bigint > {now}"
    );
    let (alerts, incidents, production, reopened, hidden, mutes) = tokio::join!(
        db.query_single_readonly(&alerts),
        db.query_single_readonly(incidents),
        db.query_single_readonly(PRODUCTION_GROUPS_SQL),
        db.query_single_readonly(&reopened),
        db.query_single_readonly(&hidden),
        stored(db, "NOT value ? 'exception'", 200),
    );
    // Every part has to be read: a missing incident would look like a mute that missed nothing.
    let unread = |_| (503, "postgres_unreachable");
    let first = |rows: Vec<Vec<Option<String>>>| -> BTreeSet<String> { rows.iter().map(|row| cell_str(row, 0)).collect() };
    let incidents = first(incidents.map_err(unread)?.rows);
    let read = alerts.map_err(unread)?;
    let is_cut = read.rows.len() > READ_LIMIT;
    let mut alerts: Vec<Seen> = read
        .rows
        .iter()
        .take(READ_LIMIT)
        .filter_map(|row| {
            let account = format!("[actor={}]", cell_str(row, 4));
            Some(Seen {
                is_incident: cell_str(row, 7) == "promoted" || incidents.contains(&cell_str(row, 0)),
                kind: cell_str(row, 1),
                severity: cell_str(row, 2),
                path: neutral_path(&cell_str(row, 3)),
                account: recorded_account(&account).to_ascii_lowercase(),
                at: parse_rfc3339_epoch_secs(&cell_str(row, 5))?,
                mute_id: cell_str(row, 6),
                checked: parse_rfc3339_epoch_secs(&cell_str(row, 8)).map(|at| (at, cell_str(row, 9))),
            })
        })
        .collect();
    alerts.sort_by_key(|alert| std::cmp::Reverse(alert.at));
    let oldest = alerts.last().map_or(now, |alert| alert.at);
    // An alert that was left out was changed before every alert that was read, and is older than its change.
    let last_change = || read.rows.get(READ_LIMIT).and_then(|row| parse_rfc3339_epoch_secs(&cell_str(row, 10))).unwrap_or(now);
    let since = if is_cut { last_change() } else { oldest };
    Ok(Records {
        alerts,
        since,
        production: first(production.map_err(unread)?.rows),
        mutes: mutes?,
        reopened: reopened.map_err(unread)?.rows.iter().filter_map(|row| cell_i64(row, 0)).collect(),
        hidden: first(hidden.map_err(unread)?.rows),
        now,
    })
}

fn a_day(n: usize, secs: i64) -> f64 {
    if secs <= 0 { 0.0 } else { (n as f64 * DAY as f64 / secs as f64 * 10.0).round() / 10.0 }
}

impl Records {
    fn between(&self, from: i64, to: i64) -> impl Iterator<Item = &Seen> {
        self.alerts.iter().filter(move |alert| from <= alert.at && alert.at < to)
    }

    fn end_of(&self, stored: &Value, mute: &AlertMute) -> i64 {
        stored["ended_at"].as_i64().unwrap_or(mute.until).min(mute.until).min(self.now)
    }

    fn incidents(&self, mute: &AlertMute) -> usize {
        self.alerts.iter().filter(|alert| alert.mute_id == mute.id && alert.is_incident).count()
    }

    /// The week before a mute against the time it was on, inside its range and outside.
    fn effect(&self, stored: &Value) -> Option<Value> {
        let mute = AlertMute::read(stored)?;
        let end = self.end_of(stored, &mute);
        let kept: usize = self.alerts.iter().filter(|alert| alert.mute_id == mute.id).count();
        // Taken back at once: nothing was muted.
        if end - mute.from < 60 && mute.is_ended && kept == 0 {
            return None;
        }
        let start = (mute.from - WEEK).max(self.since);
        let probe = AlertMute { is_ended: false, ..mute.clone() };
        let count = |from: i64, to: i64| {
            let told = self.between(from, to).filter(|alert| alert.mute_id.is_empty());
            let (inside, outside): (Vec<&Seen>, Vec<&Seen>) = told.partition(|alert| alert.is_in(&probe, &self.production));
            (inside.len(), outside.len())
        };
        let ((before, before_out), (during, during_out)) = (count(start, mute.from), count(mute.from, end));
        let (before_secs, secs) = (mute.from - start, end - mute.from);
        let incidents = self.incidents(&mute);
        let verdict = if incidents > 0 {
            "missed"
        } else if before_secs < DAY || before < ENOUGH || during + kept < ENOUGH {
            "unclear"
        } else if a_day(during, secs) < a_day(before, before_secs) {
            "better"
        } else {
            "same"
        };
        Some(json!({
            "id": mute.id, "account_label": stored["account_label"], "by": stored["by"], "kinds": mute.kinds,
            "from": mute.from, "end": end, "is_on": mute.is_on(self.now),
            "before_days": (before_secs as f64 / DAY as f64 * 10.0).round() / 10.0,
            "before": { "n": before, "a_day": a_day(before, before_secs), "outside_a_day": a_day(before_out, before_secs) },
            "during": { "n": during, "a_day": a_day(during, secs), "outside_a_day": a_day(during_out, secs) },
            "kept_back": kept, "incidents": incidents, "verdict": verdict,
        }))
    }

    /// How alerts were handled in this time.
    fn handling(&self, from: i64, to: i64) -> Value {
        let secs = to - from;
        let mut checks: Vec<(&str, i64, i64)> = self
            .alerts
            .iter()
            .filter_map(|alert| alert.checked.as_ref().map(|(at, by)| (by.as_str(), *at, at - alert.at)))
            .filter(|(_, at, _)| from <= *at && *at < to)
            .collect();
        checks.sort_unstable();
        let is_next = |pair: &&[(&str, i64, i64)]| pair[0].0 == pair[1].0 && pair[1].1 - pair[0].1 <= SAME_PRESS_SECS;
        let presses = checks.len() - checks.windows(2).filter(is_next).count();
        let mut waits: Vec<i64> = checks.iter().map(|(_, _, wait)| (*wait).max(0)).collect();
        waits.sort_unstable();
        let undone = self.reopened.iter().filter(|at| from <= **at && **at < to).count()
            + self.quick_ends(from).filter(|(_, ended)| *ended < to).count();
        json!({
            "days": (secs as f64 / DAY as f64 * 10.0).round() / 10.0,
            "found_a_day": a_day(self.between(from, to).count(), secs),
            "told": self.between(from, to).filter(|alert| alert.mute_id.is_empty()).count(),
            "told_a_day": a_day(self.between(from, to).filter(|alert| alert.mute_id.is_empty()).count(), secs),
            "checked": checks.len(),
            "median_wait_secs": waits.get(waits.len() / 2),
            "alerts_a_press": (presses > 0).then(|| (checks.len() as f64 / presses as f64 * 10.0).round() / 10.0),
            "undone": undone,
            "incidents": self.between(from, to).filter(|alert| !alert.mute_id.is_empty() && alert.is_incident).count(),
        })
    }

    /// Mutes that a person ended within ten minutes, as (account, end).
    fn quick_ends(&self, since: i64) -> impl Iterator<Item = (String, i64)> + '_ {
        self.mutes.iter().filter_map(move |mute| {
            let (from, ended) = (mute["from"].as_i64()?, mute["ended_at"].as_i64()?);
            (ended >= since && ended - from < QUICK_END_SECS).then(|| (mute["account"].as_str().unwrap_or_default().to_string(), ended))
        })
    }

    /// The week before the first mute against the last week.
    fn overall(&self) -> Value {
        let first = self.mutes.iter().filter_map(|mute| mute["from"].as_i64()).min();
        let Some(first) = first.filter(|first| first - self.since >= DAY && self.now - first >= DAY) else { return Value::Null };
        json!({ "first": first, "before": self.handling((first - WEEK).max(self.since), first), "after": self.handling(first.max(self.now - WEEK), self.now) })
    }

    /// What a person could do next, the most important first.
    fn suggestions(&self) -> Vec<Value> {
        let active: Vec<AlertMute> = self.mutes.iter().filter_map(AlertMute::read).filter(|mute| mute.is_on(self.now)).collect();
        let mut found: Vec<Value> = Vec::new();
        for mute in &active {
            let incidents = self.incidents(mute);
            if incidents > 0 {
                found.push(json!({ "id": mute.id, "what": "turn_on", "account": mute.account, "kinds": mute.kinds, "incidents": incidents }));
            }
        }
        if self.now - self.since < HISTORY_SECS {
            return found;
        }
        let is_muted = |account: &str, kind: &str| active.iter().any(|mute| mute.account == account && mute.kinds.iter().any(|one| one == kind));
        let mut by_account: BTreeMap<&str, Vec<&Seen>> = BTreeMap::new();
        for alert in self.between(self.now - WEEK, self.now + 1) {
            by_account.entry(&alert.account).or_default().push(alert);
        }
        let days = |times: &mut dyn Iterator<Item = i64>| times.map(|at| (self.now - at) / DAY).collect::<BTreeSet<i64>>().len();
        let mut works = Vec::new();
        for (account, alerts) in &by_account {
            if account.is_empty() || active.iter().any(|mute| mute.account == **account) {
                continue;
            }
            let mut rows: BTreeMap<Row, usize> = BTreeMap::new();
            for alert in alerts {
                *rows.entry(Row { kind: alert.kind.clone(), severity: alert.severity.clone(), place: alert.place().to_string() }).or_default() += 1;
            }
            let past = Past { account: (*account).to_string(), only_kind: String::new(), rows, production: self.production.clone() };
            let Some((start, _)) = past.name_starts().into_iter().next() else { continue };
            let hit: Vec<&&Seen> = alerts.iter().filter(|alert| group_name(&alert.path).is_some_and(|name| name.starts_with(&start))).collect();
            let off: Vec<&&&Seen> =
                hit.iter().filter(|alert| can_be_muted(&alert.kind) && !self.production.contains(alert.place())).collect();
            let on_days = days(&mut off.iter().map(|alert| alert.at));
            if off.len() < WORK_ALERTS || on_days < WORK_DAYS {
                continue;
            }
            let is_narrow = self.quick_ends(self.now - 30 * DAY).filter(|(who, _)| who == account).count() >= QUICK_ENDS;
            works.push((off.len(), json!({
                "id": suggestion_id("work", account, &start), "what": "test_work", "account": account, "name_start": start,
                "days": on_days, "n": hit.len(), "off": off.len(), "narrow": is_narrow,
            })));
        }
        works.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
        found.extend(works.into_iter().map(|(_, work)| work));
        found.extend(self.only_checked(&by_account, &is_muted, &days));
        found.retain(|one| one["what"] == "turn_on" || !one["id"].as_str().is_some_and(|id| self.hidden.contains(id)));
        found.truncate(SUGGESTED);
        found
    }

    /// Kinds that somebody checks again and again, and that never became an incident.
    fn only_checked(
        &self,
        by_account: &BTreeMap<&str, Vec<&Seen>>,
        is_muted: &dyn Fn(&str, &str) -> bool,
        days: &dyn Fn(&mut dyn Iterator<Item = i64>) -> usize,
    ) -> Vec<Value> {
        let mut checks: BTreeMap<(&str, &str), Vec<(&str, i64)>> = BTreeMap::new();
        let mut serious: BTreeSet<(&str, &str)> = BTreeSet::new();
        for alert in self.between(self.now - 30 * DAY, self.now + 1) {
            let key = (alert.account.as_str(), alert.kind.as_str());
            if alert.is_incident {
                serious.insert(key);
            }
            if let Some((at, by)) = &alert.checked {
                checks.entry(key).or_default().push((by, *at));
            }
        }
        let mut found = Vec::new();
        for ((account, kind), mut times) in checks {
            times.sort_unstable();
            let presses: Vec<i64> = times
                .iter()
                .enumerate()
                .filter(|(i, (by, at))| *i == 0 || times[i - 1].0 != *by || at - times[i - 1].1 > SAME_PRESS_SECS)
                .map(|(_, (_, at))| *at)
                .collect();
            let recent = by_account.get(account).map_or(0, |alerts| alerts.iter().filter(|alert| alert.kind == kind).count());
            let on_days = days(&mut presses.iter().copied());
            if can_be_muted(kind) && !serious.contains(&(account, kind)) && !is_muted(account, kind) && recent > 0
                && presses.len() >= CHECKED_TIMES && on_days >= CHECKED_DAYS
            {
                found.push(json!({
                    "id": suggestion_id("checked", account, kind), "what": "only_checked", "account": account, "kind": kind,
                    "times": presses.len(), "days": on_days, "n": recent,
                }));
            }
        }
        found.sort_by_key(|one| std::cmp::Reverse(one["times"].as_u64()));
        found
    }
}

fn suggestion_id(what: &str, account: &str, about: &str) -> String {
    sha256_hex_raw(format!("{what}\n{account}\n{about}").as_bytes())[..24].to_string()
}

pub(crate) async fn fetch_alert_mute_effect(db: &DbHandle) -> Value {
    match read(db).await {
        Ok(records) => json!({
            "measurement_status": "measured",
            "since": records.since,
            "overall": records.overall(),
            "mutes": records.mutes.iter().filter_map(|mute| records.effect(mute)).collect::<Vec<_>>(),
            "suggestions": records.suggestions(),
        }),
        Err((_, reason)) => json!({ "measurement_status": "not-measured", "reason": reason, "mutes": [], "suggestions": [] }),
    }
}

/// Keeps a suggestion away for 30 days, or shows it again. The record itself names nobody.
pub(crate) async fn hide_alert_suggestion(db: &DbHandle, id: &str, is_hidden: bool, actor: &str) -> (u16, Value) {
    if !super::is_mute_id(id) {
        return refused((400, "invalid_suggestion_id"));
    }
    if db.is_configured() && !db.mutations_allowed() {
        return refused((403, "db_writes_disabled"));
    }
    let records = match read(db).await {
        Ok(records) => records,
        Err(refusal) => return refused(refusal),
    };
    let is_known = if is_hidden {
        records.suggestions().iter().any(|one| one["id"] == id && one["what"] != "turn_on")
    } else {
        records.hidden.contains(id)
    };
    if !is_known {
        return refused((409, "suggestion_changed"));
    }
    let until = if is_hidden { records.now + HIDDEN_SECS } else { 0 };
    let saved = db
        .execute_audited_kv_mutation(
            &format!("{HIDDEN_KEY_PREFIX}{id}"),
            &json!({ "until": until }).to_string(),
            actor,
            "alert.suggestion",
            &format!("{id}:{}", records.now),
        )
        .await;
    if saved.is_err() { refused((503, "not_saved")) } else { (200, json!({ "saved": true })) }
}

#[cfg(test)]
#[path = "alert_mute_effect_tests.rs"]
mod tests;
