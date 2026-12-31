// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Operational alert mail through Microsoft 365, with the connection saved in Settings > Integrations:
//! a sender account signed in to the deployment's Logic App, or Microsoft Graph.
//!
//! `FDAI_EMAIL_WEBHOOK_URL` keeps priority: a deployment that has a relay does not change transport
//! because someone connected Microsoft 365 for reports.

use super::{
    email_payload, extract_console_custom_email_from_json, AlertTarget,
    WebhookDispatchOutcome, WEBHOOK_TIMEOUT_SECS,
};
use crate::effect_observation_gateway::require_internal_control_operator;
use super::chat_channels::post_with_fallbacks;
use fdai_adapter_cloud::alert_mail::chat::{SubscriptionNames, SUBSCRIPTIONS_SQL};
use fdai_adapter_cloud::alert_mail::{DailySummary, MailLang, MailLevels, RenderedMail};
use fdai_adapter_cloud::graph_mail::{
    check_connection, effective_setting, is_mail_address, sign_in, GraphBody, GraphMail,
    GraphMailConfig, GraphMailError, GraphMailSetting, GRAPH_MAIL_CONFIG_KV_KEY,
};
use fdai_adapter_cloud::mail_logic_app::{
    check_mail_sign_in, sign_in_setting, MailLogicApp, MailLogicAppError, MailSignInSetting,
    MAIL_SIGN_IN_KV_KEY,
};
use fdai_domain_core::change_freeze::{covering, PLANNED_WORK_SQL};
use fdai_domain_core::on_call::{OnCall, ON_CALL_KEY};
use fdai_http_runtime::axum::{
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::Deserialize;
use fdai_http_runtime::serde_json::{self, json, Value};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

/// Stands in for a webhook URL in an `AlertTarget`; it can never be a valid outbound URL.
const GRAPH_TARGET: &str = "graph-mail";
/// The same for the Logic App that holds the sender account's sign-in.
const SIGN_IN_TARGET: &str = "mail-sign-in";
const SIGN_IN_TIMEOUT_SECS: u64 = 10;
/// The Logic App answers only after Outlook did.
const LOGIC_APP_TIMEOUT_SECS: u64 = 15;
/// Longer than the adapter's own 10 s limit, so the adapter names the failure.
const SEND_TIMEOUT_SECS: u64 = 11;
const SETTINGS_TIMEOUT: Duration = Duration::from_secs(2);
/// Many alerts arrive together, and each one needs the settings.
const SETTINGS_FRESH: Duration = Duration::from_secs(10);

#[derive(Clone, Default)]
pub(super) struct MailSettings {
    pub(super) custom_email: Option<String>,
    /// The address of the Console that saved the recipient.
    pub(super) console_origin: Option<String>,
    pub(super) lang: MailLang,
    pub(super) levels: MailLevels,
    pub(super) daily_summary: DailySummary,
    pub(super) subscriptions: SubscriptionNames,
    /// The maintenance periods and the work of people that are in progress, as the database lists them.
    planned_work: Vec<Vec<Option<String>>>,
    connection: Option<Value>,
    sign_in: Option<Value>,
    /// Who takes care of alerts. Without it nobody gets a message of their own.
    pub(super) on_call: Option<OnCall>,
}

impl MailSettings {
    /// The planned work that this alert may come from.
    pub(super) fn planned_work(&self, resource: &str) -> Value {
        json!(covering(&self.planned_work, resource))
    }

    #[cfg(test)]
    pub(super) fn speaking(lang: MailLang) -> Self {
        Self { lang, ..Self::default() }
    }
}

/// The last settings read, so a short database outage does not silence alert mail.
static LAST_SETTINGS: OnceLock<RwLock<(Option<Instant>, MailSettings)>> = OnceLock::new();

async fn read_mail_settings() -> Option<MailSettings> {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .ok()?;
    let cfg = PgConnectionConfig::from_dsn(dsn.trim()).ok()?;
    let mut pg = PgWireClient::connect(&cfg).await.ok()?;
    let sql = format!(
        "SELECT key, value::text FROM state_kv \
         WHERE key IN ('settings:integrations:v1', '{GRAPH_MAIL_CONFIG_KV_KEY}', '{MAIL_SIGN_IN_KV_KEY}', '{ON_CALL_KEY}')"
    );
    let result = pg.simple_query(&sql).await.ok();
    let names = pg.simple_query(SUBSCRIPTIONS_SQL).await.map(|names| names.rows).unwrap_or_default();
    let planned_work = pg.simple_query(PLANNED_WORK_SQL).await.map(|work| work.rows).unwrap_or_default();
    let _ = pg.terminate().await;
    let mut settings =
        MailSettings { subscriptions: SubscriptionNames::from_rows(&names), planned_work, ..MailSettings::default() };
    for row in result?.rows {
        let [Some(key), Some(raw)] = row.as_slice() else {
            continue;
        };
        if key == GRAPH_MAIL_CONFIG_KV_KEY {
            // An unreadable document stays present, so it is reported and not taken as unset.
            settings.connection = Some(serde_json::from_str(raw).unwrap_or(Value::Null));
        } else if key == MAIL_SIGN_IN_KV_KEY {
            settings.sign_in = Some(serde_json::from_str(raw).unwrap_or(Value::Null));
        } else if key == ON_CALL_KEY {
            settings.on_call = serde_json::from_str(raw).ok().filter(|schedule: &OnCall| schedule.check().is_ok());
        } else {
            settings.custom_email = extract_console_custom_email_from_json(raw);
            let saved: Value = serde_json::from_str(raw).unwrap_or_default();
            settings.console_origin = saved["console_origin"].as_str().map(String::from);
            settings.lang = MailLang::parse(saved["email_lang"].as_str().unwrap_or_default());
            settings.levels = MailLevels::from_settings(&saved);
            settings.daily_summary = DailySummary::from_settings(&saved);
        }
    }
    Some(settings)
}

pub(super) async fn load_mail_settings() -> MailSettings {
    let last = LAST_SETTINGS.get_or_init(RwLock::default);
    match tokio::time::timeout(SETTINGS_TIMEOUT, read_mail_settings()).await {
        Ok(Some(settings)) => {
            if let Ok(mut guard) = last.write() {
                *guard = (Some(Instant::now()), settings.clone());
            }
            settings
        }
        _ => last.read().map(|guard| guard.1.clone()).unwrap_or_default(),
    }
}

/// The settings for sending one alert, at most a few seconds old.
pub(super) async fn recent_mail_settings() -> MailSettings {
    let recent = LAST_SETTINGS.get_or_init(RwLock::default).read().ok().and_then(|guard| {
        let fresh = guard.0.is_some_and(|read| read.elapsed() < SETTINGS_FRESH);
        fresh.then(|| guard.1.clone())
    });
    match recent {
        Some(settings) => settings,
        None => load_mail_settings().await,
    }
}

pub(super) fn relay_configured() -> bool {
    fdai_contracts::runtime_settings::var("FDAI_EMAIL_WEBHOOK_URL").is_ok_and(|url| !url.trim().is_empty())
}

pub(super) fn recipients_from_env() -> Vec<String> {
    fdai_contracts::runtime_settings::var("FDAI_ALERT_EMAIL_TO")
        .unwrap_or_default()
        .split([',', ';'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.contains('@'))
        .collect()
}

/// Graph refuses the whole mail for one bad address, so only usable ones are kept.
fn usable_recipients(from_env: Vec<String>, custom_email: Option<String>) -> Vec<String> {
    let mut recipients = from_env;
    if recipients.is_empty() {
        recipients.extend(custom_email);
    }
    recipients.retain(|address| is_mail_address(address));
    recipients
}

/// The Microsoft 365 connection in effect. A confirmed sign-in goes before Microsoft Graph, and an
/// unusable one is reported instead of moving to the other path.
#[derive(Debug, PartialEq, Eq)]
enum MailRoute {
    None,
    SignIn,
    Graph(GraphMailConfig),
    Invalid(&'static str, &'static str),
}

fn choose_route(sign_in: MailSignInSetting, graph: GraphMailSetting) -> MailRoute {
    match (sign_in, graph) {
        (MailSignInSetting::Ready(_), _) => MailRoute::SignIn,
        (MailSignInSetting::Invalid(code), _) => MailRoute::Invalid("mail_sign_in", code),
        (_, GraphMailSetting::Ready(config, _)) => MailRoute::Graph(config),
        (_, GraphMailSetting::Invalid(code, _)) => MailRoute::Invalid("graph_mail", code),
        (_, GraphMailSetting::NotConfigured) => MailRoute::None,
    }
}

fn route(settings: &MailSettings) -> MailRoute {
    choose_route(
        sign_in_setting(settings.sign_in.as_ref(), MailLogicApp::from_env().is_some()),
        effective_setting(settings.connection.as_ref()),
    )
}

fn build_target(
    route: MailRoute,
    recipients: &[String],
    mail: &Value,
) -> Result<Option<AlertTarget>, &'static str> {
    let (marker, config) = match route {
        MailRoute::None => return Ok(None),
        MailRoute::Invalid(_, code) => return Err(code),
        MailRoute::SignIn => (SIGN_IN_TARGET, None),
        MailRoute::Graph(config) => (GRAPH_TARGET, Some(config)),
    };
    if recipients.is_empty() {
        return Err("no_alert_recipient");
    }
    let payload = json!({
        "connection": config,
        "to": recipients,
        "subject": mail["subject"],
        "body_html": mail["body_html"],
    });
    Ok(Some((
        "email",
        "default",
        marker.to_string(),
        payload,
    )))
}

/// Where a finished mail goes: the operator's relay if there is one, or else Microsoft 365. `None` when
/// no way to send is set up.
pub(super) fn email_target(
    alert_id: &str,
    severity: &str,
    mail: &RenderedMail,
    console_url: &str,
    settings: &MailSettings,
) -> Result<Option<AlertTarget>, &'static str> {
    mail_target(alert_id, severity, mail, console_url, settings, None)
}

/// The same for one person instead of the usual recipients.
pub(super) fn mail_target(
    alert_id: &str,
    severity: &str,
    mail: &RenderedMail,
    console_url: &str,
    settings: &MailSettings,
    person: Option<&str>,
) -> Result<Option<AlertTarget>, &'static str> {
    let payload = |to: &[String]| email_payload(alert_id, severity, mail, console_url, to);
    let (listed, custom) = match person {
        Some(address) => (vec![address.to_string()], None),
        None => (recipients_from_env(), settings.custom_email.clone()),
    };
    // An operator who set up a relay keeps it.
    let relay_url = fdai_contracts::runtime_settings::var("FDAI_EMAIL_WEBHOOK_URL")
        .map(|url| url.trim().to_string())
        .unwrap_or_default();
    if !relay_url.is_empty() {
        let mut recipients = listed;
        if recipients.is_empty() {
            recipients.extend(custom);
        }
        return Ok(Some(("email", "default", relay_url, payload(&recipients))));
    }
    let recipients = usable_recipients(listed, custom);
    build_target(route(settings), &recipients, &payload(&recipients))
}

pub(super) fn send_timeout(url: &str) -> Duration {
    Duration::from_secs(match url {
        GRAPH_TARGET => SIGN_IN_TIMEOUT_SECS + SEND_TIMEOUT_SECS + 1,
        SIGN_IN_TARGET => SIGN_IN_TIMEOUT_SECS + LOGIC_APP_TIMEOUT_SECS + 1,
        _ => WEBHOOK_TIMEOUT_SECS + 1,
    })
}

pub(super) async fn send_to_target(url: &str, payload: &Value) -> WebhookDispatchOutcome {
    let started = Instant::now();
    match url {
        GRAPH_TARGET => outcome(&send(payload).await, started.elapsed().as_millis() as u64),
        SIGN_IN_TARGET => {
            let result = send_through_logic_app(payload).await;
            logic_app_outcome(&result, started.elapsed().as_millis() as u64)
        }
        _ => post_with_fallbacks(url, payload).await,
    }
}

async fn send_through_logic_app(payload: &Value) -> Result<(), MailLogicAppError> {
    let text = |key: &str| payload[key].as_str().unwrap_or_default();
    let to: Vec<String> = serde_json::from_value(payload["to"].clone()).unwrap_or_default();
    let app = MailLogicApp::from_env().ok_or(MailLogicAppError::NotPrepared)?;
    let session = tokio::time::timeout(Duration::from_secs(SIGN_IN_TIMEOUT_SECS), app.connect())
        .await
        .map_err(|_| MailLogicAppError::NoIdentity)??;
    let mail = GraphMail {
        to: &to,
        subject: text("subject"),
        body: GraphBody::Html(text("body_html")),
        attachments: Vec::new(),
    };
    session
        .send(&mail, Duration::from_secs(LOGIC_APP_TIMEOUT_SECS))
        .await
}

fn logic_app_outcome(
    result: &Result<(), MailLogicAppError>,
    latency_ms: u64,
) -> WebhookDispatchOutcome {
    let failure = result.as_ref().err();
    let code = failure.map(ToString::to_string);
    WebhookDispatchOutcome {
        ok: failure.is_none(),
        http_status: failure.map_or(Some(202), MailLogicAppError::http_status),
        error_code: code.clone(),
        error_detail: code,
        latency_ms,
        permanent_client_error: failure.is_some_and(MailLogicAppError::permanent),
        not_sent: failure.is_some_and(MailLogicAppError::not_sent),
    }
}

async fn send(payload: &Value) -> Result<(), GraphMailError> {
    let field = |key: &str| payload.get(key).cloned().unwrap_or_default();
    let invalid = |_| GraphMailError::SignIn {
        step: "settings",
        code: String::from("invalid_alert_mail"),
        transient: false,
    };
    let config: GraphMailConfig = serde_json::from_value(field("connection")).map_err(invalid)?;
    let to: Vec<String> = serde_json::from_value(field("to")).map_err(invalid)?;
    let subject: String = serde_json::from_value(field("subject")).map_err(invalid)?;
    let html: String = serde_json::from_value(field("body_html")).map_err(invalid)?;
    let session = tokio::time::timeout(Duration::from_secs(SIGN_IN_TIMEOUT_SECS), sign_in(&config))
        .await
        .unwrap_or_else(|_| {
            Err(GraphMailError::SignIn {
                step: "m365_sign_in",
                code: String::from("timeout"),
                transient: true,
            })
        })?;
    let mail = GraphMail {
        to: &to,
        subject: &subject,
        body: GraphBody::Html(&html),
        attachments: Vec::new(),
    };
    tokio::time::timeout(Duration::from_secs(SEND_TIMEOUT_SECS), session.send(&mail))
        .await
        .unwrap_or(Err(GraphMailError::Unconfirmed("timeout")))
        .map(|_| ())
}

fn outcome(result: &Result<(), GraphMailError>, latency_ms: u64) -> WebhookDispatchOutcome {
    let (http_status, not_sent, permanent) = match result {
        Ok(()) => (Some(202), false, false),
        Err(GraphMailError::SignIn { transient, .. }) => (None, true, !transient),
        Err(GraphMailError::AttachmentsTooLarge) => (None, true, true),
        Err(GraphMailError::Unreachable) => (None, true, false),
        Err(GraphMailError::Rejected { http_status, .. }) => (
            Some(*http_status),
            false,
            matches!(http_status, 400 | 401 | 403 | 404 | 405 | 410 | 422),
        ),
        Err(GraphMailError::Unconfirmed(_)) => (None, false, false),
    };
    let code = result.as_ref().err().map(ToString::to_string);
    WebhookDispatchOutcome {
        ok: result.is_ok(),
        http_status,
        error_code: code.clone(),
        error_detail: code,
        latency_ms,
        permanent_client_error: permanent,
        not_sent,
    }
}

pub(super) struct MailStatus {
    /// `relay`, `mail_sign_in`, `graph_mail`, or `none`.
    pub(super) transport: &'static str,
    pub(super) ready: bool,
    pub(super) settings_error: Option<&'static str>,
}

fn route_status(route: &MailRoute, has_recipient: bool) -> MailStatus {
    let (transport, settings_error) = match route {
        MailRoute::None => ("none", None),
        MailRoute::Invalid(transport, code) => (*transport, Some(*code)),
        MailRoute::SignIn => ("mail_sign_in", None),
        MailRoute::Graph(_) => ("graph_mail", None),
    };
    let settings_error = settings_error
        .or((transport != "none" && !has_recipient).then_some("no_alert_recipient"));
    MailStatus {
        transport,
        ready: transport != "none" && settings_error.is_none(),
        settings_error,
    }
}

pub(super) async fn status() -> MailStatus {
    if relay_configured() {
        return MailStatus {
            transport: "relay",
            ready: true,
            settings_error: None,
        };
    }
    let settings = load_mail_settings().await;
    let route = route(&settings);
    let recipients = usable_recipients(recipients_from_env(), settings.custom_email);
    route_status(&route, !recipients.is_empty())
}

#[derive(Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", deny_unknown_fields)]
pub(super) struct MailCheckRequest {
    /// `sign_in` checks the Logic App; without it the Microsoft Graph values are checked.
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    sender: String,
    tenant_id: Option<String>,
    client_id: Option<String>,
}

/// Checks a connection with Core's own managed identity, which can differ from the Console's.
/// Signs in but sends nothing.
pub(super) async fn check_route(headers: HeaderMap, Json(req): Json<MailCheckRequest>) -> Response {
    static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);
    // A deployed Console checks the operator's role itself and calls with the shared control token:
    // Core has no key to verify the identity that Console signs.
    if let Err(denied) = require_internal_control_operator(&headers).await {
        return denied;
    }
    let Ok(_permit) = ONE_AT_A_TIME.try_acquire() else {
        let busy = json!({ "error": "check_busy", "execution_authority": false });
        return (StatusCode::TOO_MANY_REQUESTS, Json(busy)).into_response();
    };
    let mut check = if req.method.as_deref() == Some("sign_in") {
        // Core has no right to read the sign-in itself; the Console checks that part.
        check_mail_sign_in(None).await
    } else {
        let config = GraphMailConfig::parse(
            &req.sender,
            req.tenant_id.as_deref(),
            req.client_id.as_deref(),
        );
        check_connection(config.as_ref().map_err(|code| *code)).await
    };
    let has_recipient = !usable_recipients(
        recipients_from_env(),
        load_mail_settings().await.custom_email,
    )
    .is_empty();
    check["uses_relay"] = json!(relay_configured());
    check["has_recipient"] = json!(has_recipient);
    check["execution_authority"] = json!(false);
    (StatusCode::OK, Json(check)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::axum::http::HeaderValue;

    fn connection() -> GraphMailConfig {
        GraphMailConfig {
            sender: String::from("fdai@example.com"),
            tenant_id: None,
            client_id: None,
        }
    }

    #[test]
    fn alert_mail_needs_a_usable_connection_and_recipient() {
        let ready = || MailRoute::Graph(connection());
        let mail = json!({ "subject": "s", "body_html": "b" });
        let to = usable_recipients(
            vec![String::from("ops@example.com"), String::from("bad @x.com")],
            Some(String::from("ignored@example.com")),
        );
        assert_eq!(to, ["ops@example.com"]);
        assert_eq!(
            usable_recipients(Vec::new(), Some(String::from("custom@example.com"))),
            ["custom@example.com"]
        );

        let target = build_target(ready(), &to, &mail);
        assert!(matches!(
            &target,
            Ok(Some(("email", "default", url, payload)))
                if url == GRAPH_TARGET && payload["to"][0] == "ops@example.com"
                    && payload["connection"]["sender"] == "fdai@example.com"
        ));
        assert_eq!(
            build_target(MailRoute::None, &to, &mail),
            Ok(None)
        );
        assert_eq!(build_target(ready(), &[], &mail), Err("no_alert_recipient"));
        assert_eq!(
            build_target(MailRoute::Invalid("graph_mail", "bad"), &to, &mail),
            Err("bad")
        );
        let signed_in = build_target(MailRoute::SignIn, &to, &mail);
        assert!(matches!(&signed_in, Ok(Some((_, _, url, _))) if url == SIGN_IN_TARGET));
        // A marker must never be posted to as a webhook.
        for marker in [GRAPH_TARGET, SIGN_IN_TARGET] {
            assert!(super::super::validate_outbound_webhook_url(marker).is_err());
        }
    }

    #[test]
    fn a_confirmed_sign_in_goes_before_graph() {
        let account = fdai_adapter_cloud::mail_logic_app::MailSignIn {
            sender: String::from("fdai@example.com"),
            tenant_id: None,
        };
        let graph = || GraphMailSetting::Ready(connection(), "saved");
        assert_eq!(
            choose_route(MailSignInSetting::Ready(account), graph()),
            MailRoute::SignIn
        );
        assert_eq!(
            choose_route(MailSignInSetting::Invalid("bad"), graph()),
            MailRoute::Invalid("mail_sign_in", "bad")
        );
        assert_eq!(
            choose_route(MailSignInSetting::NotConfigured, graph()),
            MailRoute::Graph(connection())
        );
    }

    #[test]
    fn status_is_ready_only_when_an_alert_would_be_sent() {
        let ready = MailRoute::Graph(connection());
        assert!(route_status(&ready, true).ready);
        assert!(route_status(&MailRoute::SignIn, true).ready);
        let no_recipient = route_status(&ready, false);
        assert!(!no_recipient.ready);
        assert_eq!(no_recipient.settings_error, Some("no_alert_recipient"));
        let unset = route_status(&MailRoute::None, true);
        assert_eq!((unset.transport, unset.ready), ("none", false));
    }

    #[test]
    fn only_a_mail_that_never_left_may_be_sent_again() {
        let sign_in = |transient| {
            Err(GraphMailError::SignIn {
                step: "m365_sign_in",
                code: String::from("aadsts_700213"),
                transient,
            })
        };
        let accepted = outcome(&Ok(()), 1);
        assert!(accepted.ok && !accepted.not_sent);

        let wrong_setup = outcome(&sign_in(false), 1);
        assert!(wrong_setup.not_sent && wrong_setup.permanent_client_error);
        assert_eq!(
            wrong_setup.error_code.as_deref(),
            Some("graph_m365_sign_in_failed:aadsts_700213")
        );
        let blip = outcome(&sign_in(true), 1);
        assert!(blip.not_sent && !blip.permanent_client_error);

        let refused = outcome(
            &Err(GraphMailError::Rejected {
                http_status: 403,
                code: None,
            }),
            1,
        );
        assert!(refused.permanent_client_error && !refused.not_sent);
        assert_eq!(refused.http_status, Some(403));
        assert!(!outcome(&Err(GraphMailError::Unconfirmed("timeout")), 1).not_sent);

        let through_app = |failure| logic_app_outcome(&Err(failure), 1);
        assert!(logic_app_outcome(&Ok(()), 1).ok);
        let denied = through_app(MailLogicAppError::NotStarted(401));
        assert!(denied.not_sent && denied.permanent_client_error);
        let unclear = through_app(MailLogicAppError::Unconfirmed("timeout"));
        assert!(!unclear.not_sent && !unclear.permanent_client_error);
    }

    #[tokio::test]
    async fn the_check_refuses_a_caller_without_an_operator_role() {
        let req = MailCheckRequest {
            method: None,
            sender: String::from("fdai@example.com"),
            tenant_id: None,
            client_id: None,
        };
        let refused = check_route(HeaderMap::new(), Json(req)).await.status();
        assert!(refused.is_client_error() || refused.is_server_error());
    }

    #[tokio::test]
    async fn the_check_answers_a_console_that_sends_the_control_token() {
        // The same value as the other test that sets this variable, since tests share the process.
        std::env::set_var("FDAI_OPERATOR_CONTROL_TOKEN", "llm-guard-test-tok");
        let ask = |token: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert("x-fdai-operator-token", HeaderValue::from_static(token));
            // A deployed Console also forwards an identity that only it can verify.
            headers.insert("authorization", HeaderValue::from_static("Bearer a.b.c"));
            // No usable sender, so the check never leaves this process for Microsoft 365.
            let req = MailCheckRequest {
                method: None,
                sender: String::new(),
                tenant_id: None,
                client_id: None,
            };
            check_route(headers, Json(req))
        };
        assert_eq!(ask("llm-guard-test-tok").await.status(), StatusCode::OK);
        assert_eq!(ask("another-token").await.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn the_worker_lease_outlasts_a_graph_send() {
        // The worker holds a 30 s lease and spends up to 3 s on finding the target.
        for target in [GRAPH_TARGET, SIGN_IN_TARGET] {
            assert!(send_timeout(target).as_secs() + 3 < 30);
        }
        assert_eq!(
            send_timeout("https://example.com/hook").as_secs(),
            WEBHOOK_TIMEOUT_SECS + 1
        );
    }
}
