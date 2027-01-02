// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Calls to the two services where many teams already handle incidents, PagerDuty and ServiceNow, shared by
//! the Console (setup) and Core (alerts).
//!
//! Every call can be repeated. PagerDuty knows an alert by the key that it was sent with, and before a record
//! is made at ServiceNow the one with the same key is looked up. Keys and sign-ins stand in headers and bodies,
//! so no body that was sent and no transport error reaches a log or an answer.

use crate::http_body_util::{BodyExt, Full, Limited};
use crate::hyper::{body::Bytes, Method, Request};
use base64::Engine as _;
use fdai_contracts::runtime_settings::{self, is_service_address};
use serde_json::{json, Value};
use tokio::time::{timeout, Duration};

pub const PAGERDUTY: &str = "pagerduty";
pub const SERVICENOW: &str = "servicenow";
pub const PAGERDUTY_KEY: &str = "FDAI_ALERT_PAGERDUTY_KEY";
pub const PAGERDUTY_TOKEN: &str = "FDAI_ALERT_PAGERDUTY_TOKEN";
pub const PAGERDUTY_REGION: &str = "FDAI_ALERT_PAGERDUTY_REGION";
pub const SERVICENOW_URL: &str = "FDAI_ALERT_SERVICENOW_URL";
pub const SERVICENOW_SIGN_IN: &str = "FDAI_ALERT_SERVICENOW_SIGN_IN";

const TIMEOUT: Duration = Duration::from_secs(12);
const MAX_BODY_BYTES: usize = 512 * 1024;
const NOTE_LENGTH: usize = 400;

/// One connected service. The fields hold secrets, so it has no `Debug`.
#[derive(Clone)]
pub enum Desk {
    PagerDuty { events: String, api: String, key: String, token: Option<String> },
    ServiceNow { base: String, sign_in: String },
}

/// What is said about an alert.
pub struct Said<'a> {
    pub title: &'a str,
    pub text: &'a str,
    pub severity: &'a str,
    pub resource: &'a str,
    pub link: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Open,
    Acknowledged,
    Ended,
}

/// What the service shows about its own record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub stage: Stage,
    pub who: String,
    /// What people there wrote last.
    pub note: String,
    pub number: String,
    pub link: String,
}

/// A code for the screen. `status` is there when the service answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub code: &'static str,
    pub status: Option<u16>,
}

impl Problem {
    fn of(status: u16) -> Self {
        let code = match status {
            400 | 422 => "desk_refused_content",
            401 => "desk_sign_in_refused",
            403 => "desk_not_allowed",
            404 => "desk_not_found",
            429 => "desk_busy",
            _ => "desk_failed",
        };
        Self { code, status: Some(status) }
    }
    const fn local(code: &'static str) -> Self {
        Self { code, status: None }
    }
}

/// The services that are set up. Half a setting connects nothing.
#[must_use]
pub fn connected() -> Vec<Desk> {
    from(|name| runtime_settings::var(name).ok())
}

#[must_use]
pub fn from(setting: impl Fn(&str) -> Option<String>) -> Vec<Desk> {
    let get = |name: &str| setting(name).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let pagerduty = get(PAGERDUTY_KEY).filter(|key| is_integration_key(key)).map(|key| Desk::pagerduty(key, get(PAGERDUTY_TOKEN), get(PAGERDUTY_REGION).as_deref() == Some("eu")));
    let servicenow = get(SERVICENOW_URL).filter(|url| is_service_address(url)).zip(get(SERVICENOW_SIGN_IN)).map(|(base, sign_in)| Desk::ServiceNow { base: base.trim_end_matches('/').to_string(), sign_in });
    pagerduty.into_iter().chain(servicenow).collect()
}

/// PagerDuty gives every service an integration key of 32 letters and digits.
#[must_use]
pub fn is_integration_key(raw: &str) -> bool {
    raw.len() == 32 && raw.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or("").trim().to_string()
}

impl Desk {
    #[must_use]
    pub fn pagerduty(key: String, token: Option<String>, is_eu: bool) -> Self {
        let (events, api) = if is_eu { ("https://events.eu.pagerduty.com", "https://api.eu.pagerduty.com") } else { ("https://events.pagerduty.com", "https://api.pagerduty.com") };
        Self::PagerDuty { events: events.into(), api: api.into(), key, token }
    }

    #[must_use]
    pub const fn id(&self) -> &'static str {
        match self {
            Self::PagerDuty { .. } => PAGERDUTY,
            Self::ServiceNow { .. } => SERVICENOW,
        }
    }

    /// Whether changes made over there can be read. PagerDuty needs a second key for that.
    #[must_use]
    pub const fn can_read(&self) -> bool {
        !matches!(self, Self::PagerDuty { token: None, .. })
    }

    /// Asks the service whether it accepts the connection, without making anything there.
    ///
    /// # Errors
    /// The [`Problem`] that the screen explains.
    pub async fn check(&self) -> Result<(), Problem> {
        match self {
            Self::PagerDuty { events, api, token, .. } => {
                // The end of an alert that never was is accepted and changes nothing.
                self.event(events, json!({ "event_action": "resolve", "dedup_key": "fdai-connection-check" })).await?;
                match token {
                    Some(token) => call(Method::GET, &format!("{api}/incidents?limit=1"), &pagerduty_headers(token), None).await.map(|_| ()),
                    None => Ok(()),
                }
            }
            Self::ServiceNow { .. } => self.table(Method::GET, "?sysparm_limit=1&sysparm_fields=sys_id", None).await.map(|_| ()),
        }
    }

    /// Tells of an alert. Returns how the service names its record: nothing at PagerDuty, where the key does it.
    ///
    /// # Errors
    /// See [`Problem`]. The same call can be made again.
    pub async fn open(&self, key: &str, said: &Said<'_>) -> Result<String, Problem> {
        match self {
            Self::PagerDuty { events, .. } => {
                let mut event = json!({
                    "event_action": "trigger", "dedup_key": key,
                    "payload": {
                        "summary": cut(said.title, 1_000),
                        "source": if said.resource.is_empty() { "FDAI" } else { said.resource },
                        "severity": match said.severity { "critical" => "critical", "high" => "error", "medium" => "warning", _ => "info" },
                        "custom_details": { "description": cut(said.text, 8_000) },
                    },
                });
                if said.link.starts_with("https://") {
                    event["links"] = json!([{ "href": said.link, "text": "FDAI" }]);
                }
                self.event(events, event).await.map(|()| String::new())
            }
            Self::ServiceNow { .. } => {
                let known = self.table(Method::GET, &format!("?sysparm_query=correlation_id={key}&sysparm_limit=1&sysparm_fields=sys_id"), None).await?;
                if let Some(id) = known["result"][0]["sys_id"].as_str() {
                    return Ok(id.to_string());
                }
                let level = match said.severity { "critical" => "1", "high" => "2", _ => "3" };
                let body = json!({
                    "short_description": cut(said.title, 160),
                    "description": cut(&[said.text, said.link].join("\n\n"), 4_000),
                    "urgency": level, "impact": level,
                    "correlation_id": key, "correlation_display": "FDAI",
                });
                let made = self.table(Method::POST, "?sysparm_fields=sys_id,number", Some(body)).await?;
                made["result"]["sys_id"].as_str().filter(|id| is_record_id(id)).map(ToString::to_string).ok_or(Problem::local("desk_unreadable"))
            }
        }
    }

    /// Takes a later state of the alert over. A record at ServiceNow is never closed from here, because each
    /// company asks for its own closing details there: it gets a work note instead.
    ///
    /// # Errors
    /// See [`Problem`].
    pub async fn follow(&self, key: &str, record: &str, stage: Stage, note: &str) -> Result<(), Problem> {
        match self {
            Self::PagerDuty { events, .. } => match stage {
                Stage::Open => Ok(()),
                Stage::Acknowledged => self.event(events, json!({ "event_action": "acknowledge", "dedup_key": key })).await,
                Stage::Ended => self.event(events, json!({ "event_action": "resolve", "dedup_key": key })).await,
            },
            Self::ServiceNow { .. } => {
                if !is_record_id(record) {
                    return Err(Problem::local("desk_not_found"));
                }
                let mut body = json!({ "work_notes": note });
                // Only a record that nobody touched moves on.
                if stage == Stage::Acknowledged && self.seen(key, record).await?.is_none_or(|seen| seen.stage == Stage::Open) {
                    body["state"] = json!("2");
                }
                self.table(Method::PATCH, &format!("/{record}?sysparm_fields=sys_id"), Some(body)).await.map(|_| ())
            }
        }
    }

    /// The record as it stands at the service, or `None` when it is gone or cannot be read from here.
    ///
    /// # Errors
    /// See [`Problem`].
    pub async fn seen(&self, key: &str, record: &str) -> Result<Option<Seen>, Problem> {
        match self {
            Self::PagerDuty { token: None, .. } => Ok(None),
            Self::PagerDuty { api, token: Some(token), .. } => {
                let found = call(Method::GET, &format!("{api}/incidents?incident_key={key}&limit=1&date_range=all"), &pagerduty_headers(token), None).await?;
                Ok(pagerduty_record(&found["incidents"][0]))
            }
            Self::ServiceNow { base, .. } => {
                if !is_record_id(record) {
                    return Ok(None);
                }
                match self.table(Method::GET, &format!("/{record}?sysparm_display_value=all&sysparm_fields=sys_id,number,state,assigned_to,resolved_by,work_notes"), None).await {
                    Ok(found) => Ok(servicenow_record(base, &found["result"])),
                    Err(problem) if problem.status == Some(404) => Ok(None),
                    Err(problem) => Err(problem),
                }
            }
        }
    }

    async fn event(&self, events: &str, mut event: Value) -> Result<(), Problem> {
        let Self::PagerDuty { key, .. } = self else { return Err(Problem::local("desk_failed")) };
        event["routing_key"] = json!(key);
        match call(Method::POST, &format!("{events}/v2/enqueue"), &[], Some(event)).await {
            // PagerDuty answers a wrong key like wrong content.
            Err(problem) if problem.status == Some(400) => Err(Problem { code: "desk_sign_in_refused", ..problem }),
            other => other.map(|_| ()),
        }
    }

    async fn table(&self, method: Method, rest: &str, body: Option<Value>) -> Result<Value, Problem> {
        let Self::ServiceNow { base, sign_in } = self else { return Err(Problem::local("desk_failed")) };
        call(method, &format!("{base}/api/now/table/incident{rest}"), &[servicenow_header(sign_in)], body).await
    }
}

fn pagerduty_headers(token: &str) -> [(&'static str, String); 2] {
    [("authorization", format!("Token token={token}")), ("accept", String::from("application/vnd.pagerduty+json;version=2"))]
}

/// `name:password` signs in as that account, anything else is an API key.
fn servicenow_header(sign_in: &str) -> (&'static str, String) {
    if sign_in.contains(':') {
        ("authorization", format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(sign_in)))
    } else {
        ("x-sn-apikey", sign_in.to_string())
    }
}

fn is_record_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn pagerduty_record(one: &Value) -> Option<Seen> {
    let stage = match one["status"].as_str()? {
        "acknowledged" => Stage::Acknowledged,
        "resolved" => Stage::Ended,
        _ => Stage::Open,
    };
    let acknowledger = one["acknowledgements"].as_array().and_then(|all| all.last()).map(|last| &last["acknowledger"]["summary"]);
    let who = acknowledger.filter(|who| stage == Stage::Acknowledged && who.is_string()).unwrap_or(&one["last_status_change_by"]["summary"]);
    Some(Seen {
        stage,
        who: cut(&text(who), 80),
        note: String::new(),
        number: one["incident_number"].as_i64().map(|n| format!("#{n}")).unwrap_or_default(),
        link: Some(text(&one["html_url"])).filter(|link| link.starts_with("https://")).unwrap_or_default(),
    })
}

fn servicenow_record(base: &str, one: &Value) -> Option<Seen> {
    let id = one["sys_id"]["value"].as_str().filter(|id| is_record_id(id))?;
    let stage = match one["state"]["value"].as_str().unwrap_or("") {
        "6" | "7" | "8" => Stage::Ended,
        "2" | "3" => Stage::Acknowledged,
        _ => Stage::Open,
    };
    let shown = |key: &str| text(&one[key]["display_value"]);
    let who = Some(shown("resolved_by")).filter(|who| stage == Stage::Ended && !who.is_empty()).unwrap_or_else(|| shown("assigned_to"));
    Some(Seen {
        stage,
        who: cut(&who, 80),
        note: last_note(&shown("work_notes")),
        number: cut(&shown("number"), 40),
        link: format!("{base}/nav_to.do?uri=incident.do?sys_id={id}"),
    })
}

/// The newest entry of the work notes stands first, and an empty line parts it from the next:
/// `2027-01-02 10:00:00 - Name (Work notes)` and then the text. What FDAI wrote there is not news.
fn last_note(all: &str) -> String {
    let newest = all.split("\n\n").map(str::trim).find(|entry| !entry.is_empty()).unwrap_or("");
    let said = newest.split_once('\n').map_or("", |(_, said)| said.trim());
    if said.starts_with("FDAI") { String::new() } else { cut(said, NOTE_LENGTH) }
}

async fn call(method: Method, url: &str, headers: &[(&'static str, String)], body: Option<Value>) -> Result<Value, Problem> {
    let client: crate::hyper_util::client::legacy::Client<crate::ServiceHttpConnector, Full<Bytes>> = crate::build_service_http_client(Duration::from_secs(5), 0, Duration::from_secs(1));
    let mut request = Request::builder().method(method).uri(url).header("user-agent", "fdai/1.0");
    if body.is_some() {
        request = request.header("content-type", "application/json; charset=utf-8");
    }
    if !headers.iter().any(|(name, _)| *name == "accept") {
        request = request.header("accept", "application/json");
    }
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let request = request.body(Full::new(Bytes::from(body.map(|b| b.to_string()).unwrap_or_default()))).map_err(|_| Problem::local("desk_setting_invalid"))?;
    let exchange = async {
        let answer = client.request(request).await.map_err(|_| Problem::local("desk_unreachable"))?;
        let status = answer.status().as_u16();
        let bytes = Limited::new(answer.into_body(), MAX_BODY_BYTES).collect().await.map_err(|_| Problem { code: "desk_unreadable", status: Some(status) })?.to_bytes();
        if !(200..300).contains(&status) {
            return Err(Problem::of(status));
        }
        // A sign-in page comes with status 200 as well.
        serde_json::from_slice(&bytes).map_err(|_| Problem { code: "desk_unreadable", status: Some(status) })
    };
    timeout(TIMEOUT, exchange).await.unwrap_or(Err(Problem::local("desk_unreachable")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn half_a_setting_connects_nothing() {
        let all = |given: &'static [(&str, &str)]| from(move |name| given.iter().find(|(known, _)| *known == name).map(|(_, v)| (*v).to_string())).iter().map(Desk::id).collect::<Vec<_>>();
        assert!(all(&[(PAGERDUTY_KEY, "short"), (SERVICENOW_URL, "https://example.service-now.com")]).is_empty());
        assert!(all(&[(SERVICENOW_URL, "http://example.service-now.com"), (SERVICENOW_SIGN_IN, "k")]).is_empty());
        assert_eq!(all(&[(PAGERDUTY_KEY, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), (SERVICENOW_URL, "https://example.service-now.com/"), (SERVICENOW_SIGN_IN, "k")]), [PAGERDUTY, SERVICENOW]);
    }

    #[test]
    fn a_record_of_pagerduty_names_who_took_it() {
        let taken = pagerduty_record(&json!({ "status": "acknowledged", "incident_number": 7, "html_url": "https://example.pagerduty.com/incidents/A", "acknowledgements": [{ "acknowledger": { "summary": "Kim" } }], "last_status_change_by": { "summary": "Other" } })).unwrap();
        assert_eq!((taken.stage, taken.who.as_str(), taken.number.as_str()), (Stage::Acknowledged, "Kim", "#7"));
        let over = pagerduty_record(&json!({ "status": "resolved", "last_status_change_by": { "summary": "Lee" }, "html_url": "javascript:x" })).unwrap();
        assert!(over.stage == Stage::Ended && over.who == "Lee" && over.link.is_empty());
        assert_eq!(pagerduty_record(&Value::Null), None);
    }

    #[test]
    fn a_record_of_servicenow_brings_its_last_note_but_not_our_own() {
        let of = |state: &str, notes: &str| servicenow_record("https://example.service-now.com", &json!({
            "sys_id": { "value": RECORD, "display_value": RECORD }, "number": { "display_value": "INC001", "value": "INC001" }, "state": { "value": state, "display_value": "x" },
            "assigned_to": { "value": "a", "display_value": "Kim" }, "resolved_by": { "value": "", "display_value": "" }, "work_notes": { "value": "", "display_value": notes },
        })).unwrap();
        let seen = of("2", "2027-01-02 10:00:00 - Kim (Work notes)\nRestarted the server.\n\n2027-01-02 09:00:00 - Api (Work notes)\nFDAI: x\n\n");
        assert_eq!((seen.stage, seen.who.as_str(), seen.note.as_str()), (Stage::Acknowledged, "Kim", "Restarted the server."));
        assert!(seen.link.ends_with(RECORD));
        assert_eq!(of("7", "2027-01-02 09:00:00 - Api (Work notes)\nFDAI: over\n\n"), Seen { stage: Stage::Ended, note: String::new(), ..of("2", "") });
        assert_eq!(of("1", "").stage, Stage::Open);
    }

    #[test]
    fn an_account_and_an_api_key_sign_in_differently() {
        assert_eq!(servicenow_header("a:b"), ("authorization", String::from("Basic YTpi")));
        assert_eq!(servicenow_header("key").0, "x-sn-apikey");
    }
}
