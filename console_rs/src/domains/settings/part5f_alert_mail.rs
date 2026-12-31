// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part5f_alert_mail`: shows an alert mail in Settings exactly as Core sends it, with
//! the shared template and the newest alert of this installation. It sends nothing.

use super::*;

use crate::repos::settings::fetch_kv_exact;
use fdai_adapter_cloud::alert_mail::{
    example_alert, example_digest_alerts, render_alert_mail, render_digest_mail, AlertMail,
    DailySummary, DigestMail, MailLang, MailLevels, RenderedMail, RECENT_COUNTS_SQL,
};

/// As many as Core reads for one digest.
const MAX_DIGEST_ALERTS: usize = 1000;
const NEWEST_ALERT_SQL: &str = "SELECT value::text FROM state_kv \
     WHERE key LIKE 'runtime:operational-alert:%' ORDER BY updated_at DESC LIMIT 1";

#[derive(Debug, Default, Deserialize)]
pub(super) struct PreviewQuery {
    #[serde(default)]
    lang: Option<String>,
    /// `digest` shows the mail that collects alerts; anything else shows the mail for one alert.
    #[serde(default)]
    kind: Option<String>,
}

/// What the database knows for the preview.
#[derive(Default)]
struct Found {
    newest: Option<Value>,
    digest: Vec<Value>,
    /// Alerts per severity in the last 24 hours.
    counts: Value,
}

/// The address Core puts in front of a link, or nothing when its mails cannot carry one.
pub(super) fn link_base(preferences: &Value) -> Option<String> {
    ["FDAI_CONSOLE_PUBLIC_URL", "FDAI_CONSOLE_ORIGIN"]
        .into_iter()
        .filter_map(|name| fdai_contracts::runtime_settings::var(name).ok())
        .chain(preferences["console_origin"].as_str().map(String::from))
        .map(|raw| raw.trim().trim_end_matches('/').to_string())
        .find(|raw| fdai_contracts::loopback::is_https_or_loopback_http_url(raw))
}

/// A path of the Console with its address, or nothing without an address.
fn link(base: Option<&str>, stored: &str) -> String {
    // The stored link is a path or an absolute address, depending on what Core knew back then.
    let path = stored
        .split_once("://")
        .map_or(stored, |(_, rest)| rest.find('/').map_or("", |at| &rest[at..]));
    base.map(|base| format!("{base}{}", if path.starts_with('/') { path } else { "/operations/live" }))
        .unwrap_or_default()
}

fn one_mail(record: Option<&Value>, lang: MailLang, base: Option<&str>) -> RenderedMail {
    let url = link(base, record.and_then(|r| r["console_url"].as_str()).unwrap_or_default());
    render_alert_mail(&match record {
        Some(record) => AlertMail::from_record(record, lang, &url),
        None => AlertMail { console_url: &url, ..example_alert(lang) },
    })
}

fn digest_mail(
    records: &[Value],
    levels: &MailLevels,
    lang: MailLang,
    base: Option<&str>,
    now: i64,
) -> RenderedMail {
    let mut alerts: Vec<AlertMail<'_>> = records
        .iter()
        .map(|record| AlertMail::from_record(record, lang, ""))
        .collect();
    if alerts.is_empty() {
        alerts = example_digest_alerts(lang);
    }
    render_digest_mail(&DigestMail {
        lang,
        alerts: &alerts,
        standing: &[],
        more: records.len() >= MAX_DIGEST_ALERTS,
        since: now.saturating_sub(i64::try_from(levels.digest_hours).unwrap_or(24).saturating_mul(3600)),
        until: now,
        console_url: &link(base, ""),
    })
}

fn preview(found: &Found, preferences: &Value, query: &PreviewQuery, now: i64) -> Value {
    let lang = MailLang::parse(
        query
            .lang
            .as_deref()
            .or_else(|| preferences["email_lang"].as_str())
            .unwrap_or_default(),
    );
    let base = link_base(preferences);
    let levels = MailLevels::from_settings(preferences);
    let newest = found
        .newest
        .as_ref()
        .filter(|r| r["vector"].as_str().is_some_and(|title| !title.is_empty()));
    let digest = query.kind.as_deref() == Some("digest");
    let (mail, real) = if digest {
        let mail = digest_mail(&found.digest, &levels, lang, base.as_deref(), now);
        (mail, !found.digest.is_empty())
    } else {
        (one_mail(newest, lang, base.as_deref()), newest.is_some())
    };
    let recipient_from_env = ["FDAI_ALERT_EMAIL_TO", "FDAI_EMAIL_WEBHOOK_URL"]
        .iter()
        .any(|name| {
            fdai_contracts::runtime_settings::var(name).is_ok_and(|value| !value.trim().is_empty())
        });
    json!({
        "domain": "settings",
        "panel": "settings-integrations",
        "kind": if digest { "digest" } else { "alert" },
        "source": match (real, digest) {
            (false, _) => "example",
            (true, false) => "newest_alert",
            (true, true) => "recent_alerts",
        },
        "lang": lang.code(),
        "link_base": base,
        "subject": mail.subject,
        "text": mail.text,
        "html": mail.html,
        "recent_counts": found.counts,
        // A recipient or relay that the deployment sets works without a recipient in these settings.
        "recipient_from_env": recipient_from_env,
        "secrets_exposed": false,
    })
}

fn json_rows(rows: &[Vec<Option<String>>]) -> Vec<Value> {
    rows.iter()
        .filter_map(|row| serde_json::from_str(row.first()?.as_deref()?).ok())
        .collect()
}

async fn find(state: &AppState, preferences: &Value, digest: bool, now: i64) -> Result<Found, ()> {
    let levels = MailLevels::from_settings(preferences);
    let since = now - levels.digest_hours as i64 * 3600;
    let digest_sql = levels.digest_sql(since, MAX_DIGEST_ALERTS).filter(|_| digest);
    let alerts_sql = digest_sql.as_deref().unwrap_or(NEWEST_ALERT_SQL);
    let (alerts, counts) = tokio::join!(
        state.db.query_single_readonly(alerts_sql),
        state.db.query_single_readonly(RECENT_COUNTS_SQL),
    );
    let mut alerts = json_rows(&alerts.map_err(|_| ())?.rows);
    let counts: serde_json::Map<String, Value> = counts
        .map_err(|_| ())?
        .rows
        .iter()
        .filter_map(|row| match row.as_slice() {
            [Some(severity), Some(count)] => Some((severity.clone(), json!(count.parse::<u64>().ok()?))),
            _ => None,
        })
        .collect();
    Ok(Found {
        newest: if digest { None } else { alerts.pop() },
        digest: if digest_sql.is_some() { alerts } else { Vec::new() },
        counts: Value::Object(counts),
    })
}

pub(super) async fn api_settings_alert_mail_preview(
    State(state): State<AppState>,
    Query(query): Query<PreviewQuery>,
) -> Response {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
    // An unreadable database must not pass for an installation without alerts.
    let unavailable = || {
        settings_json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "error": "database_unavailable" }),
        )
    };
    if !state.db.is_configured() {
        let shown = preview(&Found::default(), &Value::Null, &query, now);
        return settings_json_response(StatusCode::OK, shown);
    }
    let Ok(preferences) = fetch_kv_exact(&state.db, "settings:integrations:v1").await else {
        return unavailable();
    };
    let preferences = preferences.map(|(value, _)| value).unwrap_or_default();
    let digest = query.kind.as_deref() == Some("digest");
    let Ok(found) = find(&state, &preferences, digest, now).await else {
        return unavailable();
    };
    settings_json_response(StatusCode::OK, preview(&found, &preferences, &query, now))
}

/// The saved settings with the validated changes of `req`. What `req` leaves out keeps its saved value.
pub(super) fn merged_integrations(
    saved: &Value,
    req: &IntegrationsPatchRequest,
    ocr_provider: Option<&str>,
    console_origin: Value,
) -> Value {
    let kept = |key: &str, default: &'static str| {
        let saved = saved[key].as_str().filter(|value| !value.is_empty());
        saved.unwrap_or(default).to_string()
    };
    let (email_mode, custom_email) = match req.email_mode.as_deref().map(str::trim) {
        Some("custom") => (String::from("custom"), json!(req.custom_email.as_deref().map(str::trim))),
        Some(mode) => (mode.to_string(), Value::Null),
        None => (kept("email_mode", "login"), saved["custom_email"].clone()),
    };
    let mut levels = MailLevels::from_settings(saved).to_value();
    if let (Some(levels), Some(changed)) =
        (levels.as_object_mut(), req.email_levels.as_ref().and_then(Value::as_object))
    {
        levels.extend(changed.clone());
    }
    let summary = req.daily_summary_hour.as_deref().and_then(DailySummary::parse);
    let hours = req.email_digest_hours.unwrap_or(MailLevels::from_settings(saved).digest_hours);
    json!({
        "email_mode": email_mode,
        "custom_email": custom_email,
        "email_lang": req.email_lang.clone().unwrap_or_else(|| kept("email_lang", "ko")),
        "email_levels": levels,
        "email_digest_hours": hours,
        DailySummary::KEY: summary.unwrap_or_else(|| DailySummary::from_settings(saved)).code(),
        // Core has no other way to know which address opens this Console.
        "console_origin": if console_origin.is_null() { saved["console_origin"].clone() } else { console_origin },
        "ocr_provider": ocr_provider.map_or_else(|| kept("ocr_provider", "local_rust"), String::from),
        "secrets_exposed": false,
        "execution_authority": false
    })
}

/// The saved settings with the address of this Console, or nothing when an address is already known.
fn with_console_address(saved: &Value, origin: Option<String>) -> Option<Value> {
    let known = saved["console_origin"].as_str().is_some_and(|address| !address.is_empty());
    let origin = origin.filter(|_| !known)?;
    Some(merged_integrations(saved, &IntegrationsPatchRequest::default(), None, json!(origin)))
}

/// Keeps the address of this Console when a chat channel is connected or tested. Core takes it for the links in
/// alerts, and an installation without mail had no other place where it was saved. A failure keeps the channel.
pub(super) async fn remember_console_address(state: &AppState, headers: &HeaderMap, actor: &str) {
    const KEY: &str = "settings:integrations:v1";
    if !state.db.settings_mutations_allowed() {
        return;
    }
    // Settings that cannot be read must not be replaced.
    let Ok(saved) = fetch_kv_exact(&state.db, KEY).await else { return };
    let saved = saved.map(|(value, _)| value).unwrap_or_default();
    let Some(next) = with_console_address(&saved, console_origin(headers)) else { return };
    let idem = extract_idempotency_key(headers, "settings-console-address");
    let stored = state
        .db
        .execute_audited_kv_mutation(KEY, &next.to_string(), actor, "settings.integrations.console_address", &format!("{idem}:console-address"))
        .await;
    if let Err(error) = stored {
        eprintln!("console: the address of this Console was not saved, so alerts may have no link: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connected_channel_saves_the_address_for_the_links_in_alerts() {
        let own = || Some(String::from("https://console.example.com"));
        let first = with_console_address(&Value::Null, own()).expect("saved");
        assert_eq!(link_base(&first).as_deref(), Some("https://console.example.com"));
        assert_eq!(first["email_mode"], "login");

        let kept = with_console_address(&json!({ "email_mode": "custom", "custom_email": "ops@example.com", "email_lang": "en" }), own()).expect("saved");
        assert_eq!((&kept["custom_email"], &kept["email_lang"]), (&json!("ops@example.com"), &json!("en")));

        assert_eq!(with_console_address(&first, Some(String::from("https://other.example.com"))), None);
        assert_eq!(with_console_address(&Value::Null, None), None);
    }

    fn asked(lang: Option<&str>, kind: Option<&str>) -> PreviewQuery {
        PreviewQuery { lang: lang.map(String::from), kind: kind.map(String::from) }
    }

    #[test]
    fn preview_uses_the_newest_alert_and_the_saved_address() {
        let record = json!({
            "alert_id": "abc", "category": "cost_anomaly_spike", "severity": "critical",
            "vector": "Cost jumped", "observation": "Up 40%", "resource": "sub-1",
            "recommended_guard": null, "detected_at": "2026-01-01T00:00:00Z",
            "console_url": "/overview/cost-governance?alert=abc",
            "source_table": "observation_campaign_collectors",
        });
        let saved = json!({ "email_lang": "en", "console_origin": "https://console.example.com" });
        let found = Found { newest: Some(record.clone()), digest: vec![record], ..Found::default() };
        let shown = preview(&found, &saved, &asked(None, None), 0);
        assert_eq!(shown["source"], "newest_alert");
        assert_eq!(shown["subject"], "[FDAI Critical] Cost jumped");
        let link = "https://console.example.com/overview/cost-governance?alert=abc";
        let html = shown["html"].as_str().unwrap_or_default();
        assert!(html.contains(link) && html.contains("FDAI scheduled checks"));
        assert_eq!(preview(&found, &saved, &asked(Some("ko"), None), 0)["lang"], "ko");

        let digest = preview(&found, &saved, &asked(None, Some("digest")), 0);
        assert_eq!((&digest["kind"], &digest["source"]), (&json!("digest"), &json!("recent_alerts")));
        assert_eq!(digest["subject"], "[FDAI digest] 1 new alert - Critical 1");

        for kind in [None, Some("digest")] {
            let bare = preview(&Found::default(), &Value::Null, &asked(None, kind), 0);
            assert_eq!((&bare["source"], &bare["link_base"]), (&json!("example"), &Value::Null));
            assert!(bare["html"].as_str().is_some_and(|html| !html.contains("<a ")));
        }
    }

    #[test]
    #[allow(clippy::panic)]
    fn a_change_keeps_every_setting_it_does_not_name() {
        let patch = |body: Value| serde_json::from_value::<IntegrationsPatchRequest>(body);
        let saved = json!({
            "email_mode": "custom", "custom_email": "ops@example.com", "email_lang": "en",
            "email_levels": { "critical": "now", "high": "now", "medium": "digest", "low": "off" },
            "email_digest_hours": 4, "daily_summary_hour": "off", "ocr_provider": "azure_doc_intel",
        });
        let Ok(one) = patch(json!({ "email_levels": { "high": "off" } })) else { panic!("valid") };
        let next = merged_integrations(&saved, &one, None, json!("https://console.example.com"));
        let mut expected = saved.clone();
        expected["email_levels"]["high"] = json!("off");
        for key in ["email_mode", "custom_email", "email_lang", "email_levels", "email_digest_hours", "daily_summary_hour", "ocr_provider"] {
            assert_eq!(next[key], expected[key], "{key}");
        }
        assert_eq!(next["console_origin"], "https://console.example.com");

        let Ok(login) = patch(json!({ "email_mode": "login" })) else { panic!("valid") };
        let next = merged_integrations(&saved, &login, None, Value::Null);
        assert_eq!((&next["email_mode"], &next["custom_email"]), (&json!("login"), &Value::Null));
        let first = merged_integrations(&Value::Null, &login, Some("local_rust"), Value::Null);
        assert_eq!(first["daily_summary_hour"], "0");
        let Ok(later) = patch(json!({ "daily_summary_hour": "7" })) else { panic!("valid") };
        assert_eq!(merged_integrations(&saved, &later, None, Value::Null)["daily_summary_hour"], "7");
        assert_eq!((&first["email_lang"], &first["email_digest_hours"]), (&json!("ko"), &json!(1)));
    }
}
