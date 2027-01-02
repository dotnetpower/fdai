// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps alerts the same in FDAI and where people already handle them: PagerDuty, ServiceNow and the alerts of
//! Azure Monitor.
//!
//! A new high or critical alert is told once. Its check and its end follow, and what people do over there comes
//! back as a check here. One row in `state_kv` for each alert and place holds what was told, so a restart or a
//! second Core tells nothing twice. An end over there is taken as a check: only the condition itself ends an alert.

use super::alert_mutes::{documents, named, texts};
use super::graph_mail::recent_mail_settings;
use super::{current_unix_secs, pg_quote_literal, OPERATIONAL_ALERT_NOTIFY_CHANNEL};
use crate::observation_campaign_collectors::acquire_arm_token;
use crate::pantheon_control_loop::{append_chained_audit_entry, new_audit_event_id};
use fdai_adapter_cloud::alert_mail::chat::{ChatAlert, Reach};
use fdai_adapter_cloud::alert_mail::{AlertMail, MailLang};
use fdai_http_runtime::alert_desks::{self, Desk, Said, Seen, Stage};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use std::time::Duration;

const TICK: Duration = Duration::from_secs(30);
/// One row for each alert and place, and one for each place.
const ROW: &str = "runtime:alert-desk:";
const PLACE: &str = "runtime:alert-desk-state:";
const AZURE: &str = "azure";
const AZURE_SETTING: &str = "FDAI_ALERT_AZURE_STATE";
const API: &str = "2019-03-01";
/// Alerts that are told, followed or read in one round.
const BATCH: usize = 10;
/// A connection that was away for long does not tell of old alerts.
const LOOK_BACK: i64 = 48 * 3600;
/// After so many refusals of its content an alert is left out.
const TRIES: i64 = 5;
/// After so many alerts that could not be reached at all, the next step of the round begins. They come last next time.
const KEPT: usize = 3;
/// A round takes less than this. Another Core waits for it.
const CLAIM: i64 = 240;

#[derive(Clone)]
enum Place {
    Outside(Desk),
    Azure { arm: String, token: Result<String, String> },
}

/// How much a refusal stops.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stops {
    /// Only this alert. It is left out after some tries, because its content will not change.
    Alert,
    /// This alert, until a right is given or the service is well again. The others go on, and the screen shows it.
    AlertForNow,
    /// Every alert of the place. The round ends.
    Place,
}

fn stops(code: &str, status: Option<u16>) -> Stops {
    match code {
        "desk_refused_content" | "desk_not_found" | "desk_unreadable" => Stops::Alert,
        // One subscription or one record may be refused while the others are not.
        "desk_not_allowed" => Stops::AlertForNow,
        "desk_failed" if status.is_some() => Stops::AlertForNow,
        _ => Stops::Place,
    }
}

/// Why a step did not work: a code for the screen, and how much it stops.
struct Trouble {
    code: &'static str,
    status: Option<u16>,
    stops: Stops,
    /// The subscription of an alert that could not be changed.
    scope: Option<String>,
}

impl From<alert_desks::Problem> for Trouble {
    fn from(problem: alert_desks::Problem) -> Self {
        Self::of(problem.code, problem.status)
    }
}

impl Trouble {
    fn of(code: &'static str, status: Option<u16>) -> Self {
        Self { code, status, stops: stops(code, status), scope: None }
    }
}

/// What one step of a round met that leaves the other alerts alone.
#[derive(Default)]
struct Kept {
    first: Option<Trouble>,
    count: usize,
    /// Subscriptions without the right. Their other alerts are not asked about again in this step.
    scopes: Vec<String>,
}

impl Kept {
    fn add(&mut self, trouble: Trouble) {
        self.count += 1;
        if trouble.code == "desk_not_allowed" {
            self.scopes.extend(trouble.scope.clone());
        }
        self.first.get_or_insert(trouble);
    }

    fn holds(&self, place: &Place, alert: &Value) -> bool {
        matches!(place, Place::Azure { .. }) && scope_of(text(alert, "azure_alert")).is_some_and(|scope| self.scopes.contains(&scope))
    }
}

fn scope_of(azure_alert: &str) -> Option<String> {
    azure_alert.split('/').nth(2).map(|id| format!("/subscriptions/{}", id.to_ascii_lowercase()))
}

const fn name_of(stage: Stage) -> &'static str {
    match stage {
        Stage::Open => "open",
        Stage::Acknowledged => "acknowledged",
        Stage::Ended => "resolved",
    }
}

fn stage_of(name: &str) -> Stage {
    match name {
        "acknowledged" => Stage::Acknowledged,
        "resolved" => Stage::Ended,
        _ => Stage::Open,
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

/// Whether this is the address of one alert of Azure Monitor. It becomes part of a request that changes it.
pub(crate) fn is_azure_alert(id: &str) -> bool {
    let parts: Vec<&str> = id.split('/').collect();
    let is_guid = |part: &str| part.len() == 36 && part.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    let Some((alert, before)) = parts.split_last() else { return false };
    // An alert of a resource stands below that resource in some answers.
    is_guid(alert) && parts.len() <= 16 && id.len() <= 600 && parts.first() == Some(&"")
        && parts.get(1).is_some_and(|part| part.eq_ignore_ascii_case("subscriptions")) && parts.get(2).is_some_and(|part| is_guid(part))
        && before.len() >= 2 && before[before.len() - 2].eq_ignore_ascii_case("microsoft.alertsmanagement") && before[before.len() - 1].eq_ignore_ascii_case("alerts")
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'(' | b')'))
}

/// Notes which alert of Azure Monitor a stored alert came from.
pub(crate) async fn remember_azure_alert(client: &mut PgWireClient, alert_id: &str, azure_alert: &str) {
    if !is_azure_alert(azure_alert) {
        return;
    }
    let sql = format!(
        "UPDATE state_kv SET value = value || {}::jsonb WHERE key = {}",
        pg_quote_literal(&json!({ "azure_alert": azure_alert }).to_string()),
        pg_quote_literal(&format!("runtime:operational-alert:{alert_id}")),
    );
    if client.simple_query(&sql).await.is_err() {
        eprintln!("[alert-desks] alert={alert_id} code=azure_alert_not_stored");
    }
}

impl Place {
    const fn id(&self) -> &'static str {
        match self {
            Self::Outside(desk) => desk.id(),
            Self::Azure { .. } => AZURE,
        }
    }

    async fn open(&self, key: &str, said: &Said<'_>) -> Result<String, Trouble> {
        match self {
            Self::Outside(desk) => Ok(desk.open(key, said).await?),
            // Azure made this alert itself.
            Self::Azure { .. } => Ok(key.to_string()),
        }
    }

    async fn follow(&self, key: &str, record: &str, stage: Stage, note: &str) -> Result<(), Trouble> {
        match self {
            Self::Outside(desk) => Ok(desk.follow(key, record, stage, note).await?),
            Self::Azure { .. } => {
                let state = match stage {
                    Stage::Open => "New",
                    Stage::Acknowledged => "Acknowledged",
                    Stage::Ended => "Closed",
                };
                if self.azure(Method::GET, record, "").await?["properties"]["essentials"]["alertState"] == state {
                    return Ok(());
                }
                self.azure(Method::POST, record, &format!("/changestate?newState={state}")).await.map(|_| ())
            }
        }
    }

    async fn seen(&self, key: &str, record: &str) -> Result<Option<Seen>, Trouble> {
        match self {
            Self::Outside(desk) => Ok(desk.seen(key, record).await?),
            Self::Azure { .. } => {
                let essentials = self.azure(Method::GET, record, "").await?["properties"]["essentials"].take();
                let stage = match text(&essentials, "alertState") {
                    "Acknowledged" => Stage::Acknowledged,
                    "Closed" => Stage::Ended,
                    "New" => Stage::Open,
                    _ => return Ok(None),
                };
                let who = text(&essentials, "lastModifiedUserName");
                let link = format!("https://portal.azure.com/#view/Microsoft_Azure_Monitoring_Alerts/AlertDetails.ReactView/alertId/{}", super::incident_shares::in_path(record));
                Ok(Some(Seen { stage, who: if who.eq_ignore_ascii_case("System") { String::new() } else { who.chars().take(80).collect() }, note: String::new(), number: String::new(), link }))
            }
        }
    }

    async fn azure(&self, method: Method, record: &str, rest: &str) -> Result<Value, Trouble> {
        let Self::Azure { arm, token } = self else { return Err(Trouble::of("desk_failed", None)) };
        let Ok(token) = token else { return Err(Trouble::of("desk_sign_in_refused", None)) };
        if !is_azure_alert(record) {
            return Err(Trouble::of("desk_not_found", None));
        }
        let join = if rest.contains('?') { "&" } else { "?" };
        let asked = crate::azure_inventory_observer::send_arm_json(method, &format!("{arm}{record}{rest}{join}api-version={API}"), token, None).await;
        asked.map_err(|why| {
            let status = why.strip_prefix("ARM HTTP ").and_then(|rest| rest.get(..3)).and_then(|code| code.parse::<u16>().ok());
            let code = match status {
                Some(400 | 409) => "desk_refused_content",
                Some(401) => "desk_sign_in_refused",
                Some(403) => "desk_not_allowed",
                Some(404) => "desk_not_found",
                Some(429) => "desk_busy",
                Some(_) => "desk_failed",
                None => "desk_unreachable",
            };
            Trouble { scope: scope_of(record), ..Trouble::of(code, status) }
        })
    }
}

pub(super) async fn run_worker(cfg: PgConnectionConfig) {
    let mut ticks = tokio::time::interval(TICK);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let mut places: Vec<Place> = alert_desks::connected().into_iter().map(Place::Outside).collect();
        if fdai_contracts::runtime_settings::var(AZURE_SETTING).is_ok_and(|v| v.trim().eq_ignore_ascii_case("true")) {
            places.push(Place::Azure { arm: String::from("https://management.azure.com"), token: acquire_arm_token().await });
        }
        if places.is_empty() {
            continue;
        }
        let Ok(mut pg) = PgWireClient::checkout_pooled(&cfg).await else {
            eprintln!("[alert-desks] code=database_unavailable");
            continue;
        };
        let lang = recent_mail_settings().await.lang;
        let mut is_sound = true;
        for place in &places {
            if let Err(code) = round(&mut pg, place, current_unix_secs() as i64, lang).await {
                eprintln!("[alert-desks] place={} code={code}", place.id());
                is_sound = false;
            }
        }
        if is_sound {
            PgWireClient::checkin_pooled(&cfg, pg).await;
        }
    }
}

/// One round for one place. Another Core that is at it leaves this one out.
async fn round(client: &mut PgWireClient, place: &Place, now: i64, lang: MailLang) -> Result<(), &'static str> {
    let key = pg_quote_literal(&format!("{PLACE}{}", place.id()));
    let begin = pg_quote_literal(&json!({ "since": now }).to_string());
    let claim = format!(
        "INSERT INTO state_kv (key, value) VALUES ({key}, {begin}::jsonb || '{{\"claimed\": {until}}}') \
         ON CONFLICT (key) DO UPDATE SET value = state_kv.value || '{{\"claimed\": {until}}}', updated_at = now() \
         WHERE COALESCE((state_kv.value->>'claimed')::bigint, 0) < {now} RETURNING value::text",
        until = now + CLAIM
    );
    let Some(state) = documents(client, &claim).await?.pop() else { return Ok(()) };
    let since = state["since"].as_i64().unwrap_or(now).max(now - LOOK_BACK);
    let done = steps(client, place, since, now, lang).await?;
    let result = match done {
        Ok(()) => json!({ "claimed": 0, "ok_at": now, "problem": null, "status": null, "principal": null, "scope": null }),
        Err(trouble) => json!({
            "claimed": 0, "problem": trouble.code, "status": trouble.status, "scope": trouble.scope, "problem_at": now,
            "principal": match place { Place::Azure { token: Ok(token), .. } if trouble.code == "desk_not_allowed" => json!(crate::denied_reads::account_of(token).0), _ => Value::Null },
        }),
    };
    texts(client, &format!("UPDATE state_kv SET value = value || {}::jsonb, updated_at = now() WHERE key = {key} RETURNING '1'", pg_quote_literal(&result.to_string()))).await?;
    texts(client, &format!("DELETE FROM state_kv WHERE key LIKE '{ROW}{}:%' AND COALESCE(value->>'stage', 'resolved') = 'resolved' AND updated_at < now() - interval '14 days' RETURNING '1'", place.id())).await.map(|_| ())
}

/// The alerts of this place with their row. `news` is when the alert became news.
fn alerts_where(place: &'static str, condition: &str, order: &str) -> String {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the place is one of the fixed names in this program, and the conditions hold only numbers and constant text
    format!(
        "SELECT (alert.value || jsonb_build_object('news', alert.news, 'told', own.value))::text \
         FROM (SELECT value, COALESCE((value->>'told_at')::bigint, 0) AS news, COALESCE(value->>'state', 'open') AS state \
               FROM state_kv WHERE key LIKE 'runtime:operational-alert:%') alert \
         LEFT JOIN state_kv own ON own.key = '{ROW}{place}:' || (alert.value->>'alert_id') \
         WHERE {condition} ORDER BY {order} LIMIT {BATCH}"
    )
}

/// The inner error is for the screen. The outer one is about the database.
async fn steps(client: &mut PgWireClient, place: &Place, since: i64, now: i64, lang: MailLang) -> Result<Result<(), Trouble>, &'static str> {
    const LATER: &str = "COALESCE((own.value->>'kept_at')::bigint, 0)";
    let only_azure = if matches!(place, Place::Azure { .. }) { " AND alert.value->>'azure_alert' IS NOT NULL" } else { "" };
    let new = format!(
        "alert.state = 'open' AND alert.news >= {since} AND alert.value->>'severity' IN ('high', 'critical') \
         AND COALESCE(alert.value->>'notification', '') NOT IN ('muted', 'together') AND COALESCE(alert.value->>'synthetic', 'false') <> 'true' \
         AND (own.key IS NULL OR alert.news > COALESCE((own.value->>'news')::bigint, 0)) AND COALESCE((own.value->>'tries')::int, 0) < {TRIES}{only_azure}"
    );
    let moved = format!("own.key IS NOT NULL AND own.value->>'stage' NOT IN ('resolved', 'failed') AND own.value->>'stage' <> alert.state AND COALESCE((own.value->>'tries')::int, 0) < {TRIES}");
    let going = "own.key IS NOT NULL AND own.value->>'stage' IN ('open', 'acknowledged') AND own.value->>'stage' = alert.state";
    let all = [
        (Step::Tell, alerts_where(place.id(), &new, &format!("{LATER}, alert.news"))),
        (Step::Follow, alerts_where(place.id(), &moved, &format!("{LATER}, own.updated_at"))),
        (Step::Look, alerts_where(place.id(), going, "COALESCE((own.value->>'read_at')::bigint, 0)")),
    ];
    let mut first = None;
    for (step, sql) in all {
        if step == Step::Look && matches!(place, Place::Outside(desk) if !desk.can_read()) {
            continue;
        }
        let mut kept = Kept::default();
        for alert in documents(client, &sql).await? {
            if kept.count >= KEPT {
                break;
            }
            if !kept.holds(place, &alert) {
                let done = match step {
                    Step::Tell => tell(client, place, &alert, now, lang).await?,
                    Step::Follow => follow(client, place, &alert, now, lang).await?,
                    Step::Look => look(client, place, &alert, now).await?,
                };
                match done {
                    Ok(()) => continue,
                    Err(trouble) if trouble.stops == Stops::Place => return Ok(Err(trouble)),
                    Err(trouble) => kept.add(trouble),
                }
            }
            // It comes after the others next time, and is tried for as long as it is needed.
            let seen = if step == Step::Look { json!({ "read_at": now }) } else { json!({ "kept_at": now, "problem": kept.first.as_ref().map(|one| one.code) }) };
            note(client, place.id(), text(&alert, "alert_id"), &seen).await?;
        }
        first = first.or(kept.first);
    }
    Ok(first.map_or(Ok(()), Err))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Tell,
    Follow,
    Look,
}

async fn note(client: &mut PgWireClient, place: &str, alert_id: &str, change: &Value) -> Result<(), &'static str> {
    let key = pg_quote_literal(&format!("{ROW}{place}:{alert_id}"));
    let change = pg_quote_literal(&change.to_string());
    texts(client, &format!(
        "INSERT INTO state_kv (key, value) VALUES ({key}, {change}::jsonb) \
         ON CONFLICT (key) DO UPDATE SET value = state_kv.value || EXCLUDED.value, updated_at = now() RETURNING '1'"
    )).await.map(|_| ())
}

/// Notes a refusal of the content of this alert. Every other refusal is for the round.
async fn refused(client: &mut PgWireClient, place: &Place, alert: &Value, trouble: Trouble) -> Result<Result<(), Trouble>, &'static str> {
    if trouble.stops != Stops::Alert {
        return Ok(Err(trouble));
    }
    let tries = alert["told"]["tries"].as_i64().unwrap_or(0) + 1;
    note(client, place.id(), text(alert, "alert_id"), &json!({ "tries": tries, "problem": trouble.code })).await?;
    Ok(Ok(()))
}

async fn tell(client: &mut PgWireClient, place: &Place, alert: &Value, now: i64, lang: MailLang) -> Result<Result<(), Trouble>, &'static str> {
    let (id, told) = (text(alert, "alert_id"), &alert["told"]);
    // A worse turn of an alert that is still told of belongs to the same record there.
    let goes_on = matches!(text(told, "stage"), "open" | "acknowledged");
    let key = match place {
        Place::Azure { .. } => text(alert, "azure_alert").to_string(),
        Place::Outside(_) if goes_on => text(told, "key").to_string(),
        Place::Outside(_) => format!("fdai-{id}-{}", alert["news"]),
    };
    let link = text(alert, "console_url");
    let shown = ChatAlert::of_alert(&AlertMail::from_record(alert, lang, link), None, Reach::Unknown);
    let resource = named(alert, lang);
    let said = Said { title: shown.title(), text: &shown.plain(), severity: text(alert, "severity"), resource: &resource, link };
    let record = match place.open(&key, &said).await {
        Ok(record) => record,
        Err(trouble) => return refused(client, place, alert, trouble).await,
    };
    if goes_on && !matches!(place, Place::Azure { .. }) {
        if let Err(trouble) = place.follow(&key, &record, Stage::Open, own_note(Stage::Open, lang)).await {
            return refused(client, place, alert, trouble).await;
        }
    }
    let outside = if goes_on && matches!(place, Place::Outside(_)) { told["outside"].as_str().unwrap_or("open") } else { "open" };
    note(client, place.id(), id, &json!({ "key": key, "record": record, "stage": "open", "outside": outside, "news": alert["news"], "told_at": now, "tries": 0, "kept_at": null, "problem": null })).await?;
    Ok(Ok(()))
}

/// The name of the person who checked it stays in FDAI.
const fn own_note(stage: Stage, lang: MailLang) -> &'static str {
    match (stage, lang) {
        (Stage::Open, MailLang::Ko) => "FDAI: 더 심각해졌거나 다시 열렸습니다.",
        (Stage::Open, MailLang::En) => "FDAI: It became worse or was opened again.",
        (Stage::Acknowledged, MailLang::Ko) => "FDAI: 담당자가 FDAI에서 확인했습니다.",
        (Stage::Acknowledged, MailLang::En) => "FDAI: Somebody acknowledged it in FDAI.",
        (Stage::Ended, MailLang::Ko) => "FDAI: 문제가 더는 감지되지 않습니다. 확인한 뒤 이 인시던트를 닫으세요.",
        (Stage::Ended, MailLang::En) => "FDAI: The problem is no longer detected. Close this incident after a check.",
    }
}

async fn follow(client: &mut PgWireClient, place: &Place, alert: &Value, now: i64, lang: MailLang) -> Result<Result<(), Trouble>, &'static str> {
    let (told, stage) = (&alert["told"], stage_of(text(alert, "state")));
    // The one who opened it again sees it here. PagerDuty has no way back from a check.
    let is_back = stage == Stage::Open && matches!(place, Place::Outside(Desk::PagerDuty { .. }));
    if !is_back {
        if let Err(trouble) = place.follow(text(told, "key"), text(told, "record"), stage, own_note(stage, lang)).await {
            // A record that was closed there may take no more notes. Nothing is left to tell it.
            let is_closed = trouble.code == "desk_not_allowed" && matches!(place, Place::Outside(Desk::ServiceNow { .. }))
                && matches!(place.seen(text(told, "key"), text(told, "record")).await, Ok(Some(Seen { stage: Stage::Ended, .. })));
            if !is_closed {
                return refused(client, place, alert, trouble).await;
            }
            note(client, place.id(), text(alert, "alert_id"), &json!({ "stage": "resolved", "outside": "resolved", "moved_at": now, "tries": 0, "kept_at": null, "problem": null })).await?;
            return Ok(Ok(()));
        }
    }
    let mut change = json!({ "stage": name_of(stage), "moved_at": now, "tries": 0, "kept_at": null, "problem": null });
    // ServiceNow only gets a note when an alert ends or opens again, so its own state stays what was read last.
    let is_only_noted = stage != Stage::Acknowledged && matches!(place, Place::Outside(Desk::ServiceNow { .. }));
    if !is_back && !is_only_noted {
        change["outside"] = json!(name_of(stage));
    }
    note(client, place.id(), text(alert, "alert_id"), &change).await?;
    Ok(Ok(()))
}

async fn look(client: &mut PgWireClient, place: &Place, alert: &Value, now: i64) -> Result<Result<(), Trouble>, &'static str> {
    let (id, told) = (text(alert, "alert_id"), &alert["told"]);
    let seen = match place.seen(text(told, "key"), text(told, "record")).await {
        Ok(seen) => seen,
        Err(trouble) if trouble.stops != Stops::Alert => return Ok(Err(trouble)),
        Err(_) => None,
    };
    let mut change = json!({ "read_at": now });
    if let Some(seen) = seen {
        for (field, value) in [("who", &seen.who), ("note", &seen.note), ("number", &seen.number), ("link", &seen.link)] {
            change[field] = json!(value);
        }
        let was = stage_of(text(told, "outside"));
        if seen.stage != was {
            change["outside"] = json!(name_of(seen.stage));
        }
        if seen.stage == Stage::Ended {
            change["stage"] = json!("resolved");
        }
        // Only a step forward over there is a deed of somebody. A check that was taken back here stays back.
        if seen.stage != Stage::Open && seen.stage != was && text(alert, "state") == "open" {
            check_here(client, place.id(), id, &seen).await?;
            if seen.stage == Stage::Acknowledged {
                change["stage"] = json!("acknowledged");
            }
        }
    }
    note(client, place.id(), id, &change).await?;
    Ok(Ok(()))
}

/// Takes the check of a person over there as a check of the alert, with an entry in the audit log.
async fn check_here(client: &mut PgWireClient, place: &str, alert_id: &str, seen: &Seen) -> Result<(), &'static str> {
    let service = match place {
        alert_desks::PAGERDUTY => "PagerDuty",
        alert_desks::SERVICENOW => "ServiceNow",
        _ => "Azure Monitor",
    };
    let who = if seen.who.is_empty() { service.to_string() } else { format!("{} ({service})", seen.who) };
    let at = format_utc_rfc3339_now();
    let change = json!({ "state": "acknowledged", "acknowledged_by": who, "acknowledged_at": at });
    texts(client, "BEGIN").await?;
    let taken = async {
        let sql = format!(
            "UPDATE state_kv SET value = value || {}::jsonb, updated_at = now() WHERE key = {} AND COALESCE(value->>'state', 'open') = 'open' RETURNING '1'",
            pg_quote_literal(&change.to_string()),
            pg_quote_literal(&format!("runtime:operational-alert:{alert_id}")),
        );
        if texts(client, &sql).await?.is_empty() {
            return Ok(());
        }
        let entry = json!({ "alert_id": alert_id, "place": place, "outside_state": name_of(seen.stage), "outside_number": seen.number });
        append_chained_audit_entry(client, &new_audit_event_id(), &format!("alert:{alert_id}"), &who, "operations.alert.acknowledge", "enforce", &entry.to_string())
            .await.map_err(|_| "alert_desk_audit_failed")?;
        let told = json!({ "alert_id": alert_id, "state": "acknowledged", "acknowledged_at": at }).to_string();
        texts(client, &format!("SELECT pg_notify({}, {})", pg_quote_literal(OPERATIONAL_ALERT_NOTIFY_CHANNEL), pg_quote_literal(&told))).await.map(|_| ())
    }.await;
    texts(client, if taken.is_ok() { "COMMIT" } else { "ROLLBACK" }).await?;
    taken
}

#[cfg(test)]
#[path = "alert_desks_tests.rs"]
mod tests;
