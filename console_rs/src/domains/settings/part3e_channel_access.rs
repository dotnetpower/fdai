// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a removed person can still reach outside the Console, and what an Owner has to end there.
//!
//! The Operator refuses the questions of a removed person in Slack and Telegram when it can tell who that is.
//! It cannot take anybody out of a channel, and alerts and reports go to addresses. This list names them.

use super::part5c_teams_setup::lookup_teams_env_var;
use super::A1_BIDIRECTIONAL_KV_KEY;
use crate::{repos, AppState};
use fdai_contracts::telegram::{self, CHAT_ID_SETTING};
use serde_json::{json, Map, Value};
use std::path::Path;

/// Who connected a Telegram chat, as the Operator reads it (`chat_access::connected_by`).
pub(super) const TELEGRAM_BY_KEY: &str = "telegram_connected_by";

/// The settings of the channels, as they are now.
#[derive(Debug, Default)]
struct Channels {
    /// Slack posts alerts or answers questions.
    slack: bool,
    /// The FDAI people behind the Slack accounts that may ask.
    slack_people: Vec<String>,
    teams: bool,
    telegram_chat: Option<String>,
    telegram_by: Vec<String>,
    alert_mail: Vec<String>,
    report_mail: Vec<String>,
}

/// Every name in lower case, without empty ones.
fn clean(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut names: Vec<String> = names.into_iter().map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()).collect();
    names.sort_unstable();
    names.dedup();
    names
}

fn addresses(raw: &str) -> Vec<String> {
    clean(raw.split([',', ';', ' ', '\n']).filter(|a| a.contains('@')).map(str::to_string))
}

/// Whether one of the names is in the list. `None` when the list knows people by a kind of name, an email or
/// an ID, that is not known of this person. Then nobody can tell.
fn is_listed(names: &[String], list: &[String]) -> Option<bool> {
    if list.iter().any(|entry| names.contains(entry)) {
        return Some(true);
    }
    let is_mail = |name: &String| name.contains('@');
    let comparable = |entry: &String| names.iter().any(|name| is_mail(name) == is_mail(entry));
    list.iter().all(comparable).then_some(false)
}

/// The places that an Owner has to look at. `questions` says what happens to questions there:
/// `blocked`, `unknown` when the person cannot be told, or `none` when the person could not ask before.
fn left_over(channels: &Channels, names: &[String]) -> Vec<Value> {
    let questions = |list: &[String]| match is_listed(names, list) {
        Some(true) => "blocked",
        Some(false) => "none",
        None => "unknown",
    };
    let mut places = Vec::new();
    if channels.slack || !channels.slack_people.is_empty() {
        places.push(json!({ "channel": "slack", "questions": questions(&channels.slack_people), "sees": "alerts" }));
    }
    if channels.teams {
        places.push(json!({ "channel": "teams", "questions": "none", "sees": "alerts" }));
    }
    if let Some(chat) = &channels.telegram_chat {
        if !chat.bytes().all(|b| b.is_ascii_digit()) {
            places.push(json!({ "channel": "telegram_group", "questions": "none", "sees": "alerts" }));
        } else {
            let asked = if channels.telegram_by.is_empty() { "unknown" } else { questions(&channels.telegram_by) };
            // The private chat of somebody else has nothing to do with this person.
            if asked != "none" {
                places.push(json!({ "channel": "telegram", "questions": asked, "sees": "alerts" }));
            }
        }
    }
    for (channel, list) in [("alert_mail", &channels.alert_mail), ("report_mail", &channels.report_mail)] {
        match is_listed(names, list) {
            Some(false) => {}
            found => places.push(json!({
                "channel": channel, "questions": "none", "sees": if found.is_some() { "mail" } else { "unknown" },
            })),
        }
    }
    places
}

fn slack_people(root: &Path) -> Vec<String> {
    let raw = lookup_teams_env_var(Some(root), "FDAI_SLACK_PRINCIPAL_MAP_JSON").unwrap_or_default();
    let map = super::part5_slack_oauth_and_webhooks::principal_map_entries(&raw);
    clean(map.values().filter_map(Value::as_str).map(str::to_string))
}

/// The people that the saved record names for this Telegram chat.
fn telegram_people(record: Option<&Value>, chat: Option<&str>) -> Vec<String> {
    let Some(by) = record.and_then(|r| r.get(TELEGRAM_BY_KEY)).filter(|by| by["chat_id"].as_str() == chat) else {
        return Vec::new();
    };
    clean(by["names"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string))
}

/// Remembers who connected the chat, so that the end of that person's access also ends the answers there.
pub(super) fn remember_telegram_owner(record: &mut Map<String, Value>, chat: &str, names: [&str; 2]) {
    let names = clean(names.map(str::to_string));
    record.insert(TELEGRAM_BY_KEY.to_string(), json!({ "chat_id": chat, "names": names }));
}

/// The other names of a person whose role is saved. A chat knows people by one name only.
pub(super) async fn names_of(state: &AppState, subject: &str, already: Option<&Value>) -> Vec<String> {
    let before = already.and_then(|r| r["names"].as_array()).into_iter().flatten().filter_map(Value::as_str).map(str::to_string);
    let found = crate::directory_search::other_names(state, subject).await;
    clean(before.chain(found).chain([subject.to_string()]))
}

/// What a removed person can still reach. An answer that is missing here never stops the removal.
pub(super) async fn after_removal(state: &AppState, names: &[String]) -> Vec<Value> {
    let root = state.workspace_root.as_path();
    let set = |name: &str| lookup_teams_env_var(Some(root), name).is_some();
    let (channel_record, mail_record, (schedules, _)) = tokio::join!(
        repos::settings::fetch_kv_exact(&state.db, A1_BIDIRECTIONAL_KV_KEY),
        repos::settings::fetch_kv_exact(&state.db, "settings:integrations:v1"),
        repos::evidence::report_schedules::load_schedules(&state.db),
    );
    let record = |found: Result<Option<(Value, String)>, String>| found.ok().flatten().map(|(value, _)| value);
    let (channel_record, mail_record) = (record(channel_record), record(mail_record));
    let chat = lookup_teams_env_var(Some(root), CHAT_ID_SETTING).filter(|c| telegram::is_chat_id(c));
    let mut alert_mail = addresses(&lookup_teams_env_var(Some(root), "FDAI_ALERT_EMAIL_TO").unwrap_or_default());
    if alert_mail.is_empty() {
        alert_mail = addresses(mail_record.as_ref().and_then(|r| r["custom_email"].as_str()).unwrap_or_default());
    }
    let channels = Channels {
        slack: ["FDAI_SLACK_OPS_WEBHOOK_URL", "FDAI_SLACK_WEBHOOK_URL", "FDAI_SLACK_BOT_TOKEN"].into_iter().any(set),
        slack_people: slack_people(root),
        teams: set("FDAI_TEAMS_OPS_ENDPOINT"),
        telegram_by: telegram_people(channel_record.as_ref(), chat.as_deref()),
        telegram_chat: chat,
        alert_mail,
        report_mail: clean(schedules.into_iter().filter(|s| s.enabled).flat_map(|s| s.recipients)),
    };
    left_over(&channels, names)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "00000000-0000-4000-8000-000000000001";

    fn names(all: &[&str]) -> Vec<String> {
        clean(all.iter().map(|n| (*n).to_string()))
    }

    fn told(channels: &Channels, person: &[&str]) -> Vec<(String, String, String)> {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        left_over(channels, &names(person)).iter().map(|p| (text(&p["channel"]), text(&p["questions"]), text(&p["sees"]))).collect()
    }

    fn row(channel: &str, questions: &str, sees: &str) -> (String, String, String) {
        (channel.into(), questions.into(), sees.into())
    }

    #[test]
    fn a_known_person_is_blocked_and_the_places_with_alerts_are_named() {
        let channels = Channels {
            slack: true,
            slack_people: names(&["Kim@example.com", ID]),
            teams: true,
            telegram_chat: Some("42".into()),
            telegram_by: names(&[ID]),
            alert_mail: names(&["kim@example.com"]),
            report_mail: names(&["other@example.com"]),
        };
        assert_eq!(
            told(&channels, &[ID, "kim@example.com"]),
            [
                row("slack", "blocked", "alerts"),
                row("teams", "none", "alerts"),
                row("telegram", "blocked", "alerts"),
                row("alert_mail", "none", "mail"),
            ]
        );
        // Somebody else, of whom everything is known, only has to leave the shared channels.
        let other = told(&channels, &["00000000-0000-4000-8000-000000000002", "lee@example.com"]);
        assert_eq!(other, [row("slack", "none", "alerts"), row("teams", "none", "alerts")]);
    }

    #[test]
    fn a_person_who_cannot_be_told_is_never_called_blocked() {
        // Only the ID is known, and the lists hold emails.
        let channels = Channels {
            slack_people: names(&["kim@example.com"]),
            telegram_chat: Some("42".into()),
            alert_mail: names(&["kim@example.com"]),
            ..Channels::default()
        };
        let unknown = [row("slack", "unknown", "alerts"), row("telegram", "unknown", "alerts"), row("alert_mail", "none", "unknown")];
        assert_eq!(told(&channels, &[ID]), unknown);
        assert_eq!(told(&Channels::default(), &[ID]), []);
        let group = Channels { telegram_chat: Some("-100123".into()), ..Channels::default() };
        assert_eq!(told(&group, &[ID]), [row("telegram_group", "none", "alerts")]);
    }

    #[test]
    fn the_person_of_a_chat_counts_only_for_that_chat() {
        let mut record = Map::new();
        remember_telegram_owner(&mut record, "42", ["ID-1", "Kim@Example.com"]);
        let record = Value::Object(record);
        assert_eq!(telegram_people(Some(&record), Some("42")), ["id-1", "kim@example.com"]);
        assert!(telegram_people(Some(&record), Some("43")).is_empty());
        assert!(telegram_people(None, None).is_empty());
        assert_eq!(addresses("a@example.com; B@example.com,x"), ["a@example.com", "b@example.com"]);
    }
}
