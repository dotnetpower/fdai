//! SRP submodule `part5f_alert_mail`: shows an alert mail in Settings exactly as Core sends it, with
//! the shared template and the newest alert of this installation. It sends nothing.

use super::*;

use crate::repos::settings::fetch_kv_exact;
use fdai_adapter_cloud::alert_mail::{example_alert, render_alert_mail, AlertMail, MailLang};

const NEWEST_ALERT_SQL: &str = "SELECT value::text FROM state_kv \
     WHERE key LIKE 'runtime:operational-alert:%' ORDER BY updated_at DESC LIMIT 1";

#[derive(Debug, Default, Deserialize)]
pub(super) struct PreviewQuery {
    #[serde(default)]
    lang: Option<String>,
}

/// The address Core puts in front of a link, or nothing when its mails cannot carry one.
fn link_base(preferences: &Value) -> Option<String> {
    ["FDAI_CONSOLE_PUBLIC_URL", "FDAI_CONSOLE_ORIGIN"]
        .into_iter()
        .filter_map(|name| fdai_contracts::runtime_settings::var(name).ok())
        .chain(preferences["console_origin"].as_str().map(String::from))
        .map(|raw| raw.trim().trim_end_matches('/').to_string())
        .find(|raw| fdai_contracts::loopback::is_https_or_loopback_http_url(raw))
}

fn preview(record: Option<&Value>, preferences: &Value, lang: Option<&str>) -> Value {
    let lang = MailLang::parse(
        lang.or_else(|| preferences["email_lang"].as_str())
            .unwrap_or_default(),
    );
    let base = link_base(preferences);
    let record = record.filter(|r| r["vector"].as_str().is_some_and(|title| !title.is_empty()));
    let text = |key: &str| record.and_then(|r| r[key].as_str()).unwrap_or_default();
    // The stored link is a path or an absolute address, depending on what Core knew back then.
    let stored = text("console_url");
    let path = stored
        .split_once("://")
        .map_or(stored, |(_, rest)| rest.find('/').map_or("", |at| &rest[at..]));
    let url = base
        .as_ref()
        .map(|base| format!("{base}{}", if path.starts_with('/') { path } else { "/operations/live" }))
        .unwrap_or_default();
    let mail = render_alert_mail(&match record {
        Some(_) => AlertMail {
            lang,
            alert_id: text("alert_id"),
            severity: text("severity"),
            kind: text("category"),
            source: text("source"),
            title: text("vector"),
            summary: text("observation"),
            resource_id: text("resource"),
            rule: Some(text("recommended_guard")),
            observed_at: text("detected_at"),
            console_url: &url,
        },
        None => AlertMail { console_url: &url, ..example_alert(lang) },
    });
    json!({
        "domain": "settings",
        "panel": "settings-integrations",
        "source": if record.is_some() { "newest_alert" } else { "example" },
        "lang": lang.code(),
        "link_base": base,
        "subject": mail.subject,
        "text": mail.text,
        "html": mail.html,
        "secrets_exposed": false,
    })
}

pub(super) async fn api_settings_alert_mail_preview(
    State(state): State<AppState>,
    Query(query): Query<PreviewQuery>,
) -> Response {
    let (newest, preferences) = if state.db.is_configured() {
        tokio::join!(
            state.db.query_single_readonly(NEWEST_ALERT_SQL),
            fetch_kv_exact(&state.db, "settings:integrations:v1"),
        )
    } else {
        (Ok(Default::default()), Ok(None))
    };
    // An unreadable database must not pass for an installation without alerts.
    let (Ok(newest), Ok(preferences)) = (newest, preferences) else {
        return settings_json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "error": "database_unavailable" }),
        );
    };
    let record = newest
        .rows
        .first()
        .and_then(|row| row.first()?.as_deref())
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
    let preferences = preferences.map(|(value, _)| value).unwrap_or_default();
    settings_json_response(
        StatusCode::OK,
        preview(record.as_ref(), &preferences, query.lang.as_deref()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_uses_the_newest_alert_and_the_saved_address() {
        let record = json!({
            "alert_id": "abc", "category": "cost_anomaly_spike", "severity": "critical",
            "vector": "Cost jumped", "observation": "Up 40%", "resource": "sub-1",
            "recommended_guard": null, "detected_at": "2026-01-01T00:00:00Z",
            "console_url": "/overview/cost-governance?alert=abc",
        });
        let saved = json!({ "email_lang": "en", "console_origin": "https://console.example.com" });
        let shown = preview(Some(&record), &saved, None);
        assert_eq!(shown["source"], "newest_alert");
        assert_eq!(shown["subject"], "[FDAI Critical] Cost jumped");
        let link = "https://console.example.com/overview/cost-governance?alert=abc";
        assert!(shown["html"].as_str().is_some_and(|html| html.contains(link)));
        assert_eq!(preview(Some(&record), &saved, Some("ko"))["lang"], "ko");

        let bare = preview(None, &Value::Null, None);
        assert_eq!((&bare["source"], &bare["link_base"]), (&json!("example"), &Value::Null));
        assert!(bare["html"].as_str().is_some_and(|html| !html.contains("<a ")));
    }
}
