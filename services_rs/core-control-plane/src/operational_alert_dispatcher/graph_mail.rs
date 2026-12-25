//! Operational alert mail through Microsoft 365, with the connection saved in Settings > Integrations.
//!
//! `FDAI_EMAIL_WEBHOOK_URL` keeps priority: a deployment that has a relay does not change transport
//! because someone connected Microsoft 365 for reports.

use super::{
    build_email_relay_payload, extract_console_custom_email_from_json, post_webhook_bounded,
    AlertTarget, OperationalAlertEvent, WebhookDispatchOutcome, WEBHOOK_TIMEOUT_SECS,
};
use crate::effect_observation_gateway::require_internal_control_operator;
use fdai_adapter_cloud::graph_mail::{
    check_connection, effective_setting, is_mail_address, sign_in, GraphBody, GraphMail,
    GraphMailConfig, GraphMailError, GraphMailSetting, GRAPH_MAIL_CONFIG_KV_KEY,
};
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
const SIGN_IN_TIMEOUT_SECS: u64 = 10;
/// Longer than the adapter's own 10 s limit, so the adapter names the failure.
const SEND_TIMEOUT_SECS: u64 = 11;
const SETTINGS_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Default)]
pub(super) struct MailSettings {
    pub(super) custom_email: Option<String>,
    connection: Option<Value>,
}

/// The last settings read, so a short database outage does not silence alert mail.
static LAST_SETTINGS: OnceLock<RwLock<MailSettings>> = OnceLock::new();

async fn read_mail_settings() -> Option<MailSettings> {
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .ok()?;
    let cfg = PgConnectionConfig::from_dsn(dsn.trim()).ok()?;
    let mut pg = PgWireClient::connect(&cfg).await.ok()?;
    let sql = format!(
        "SELECT key, value::text FROM state_kv \
         WHERE key IN ('settings:integrations:v1', '{GRAPH_MAIL_CONFIG_KV_KEY}')"
    );
    let result = pg.simple_query(&sql).await.ok();
    let _ = pg.terminate().await;
    let mut settings = MailSettings::default();
    for row in result?.rows {
        let [Some(key), Some(raw)] = row.as_slice() else {
            continue;
        };
        if key == GRAPH_MAIL_CONFIG_KV_KEY {
            // An unreadable document stays present, so it is reported and not taken as unset.
            settings.connection = Some(serde_json::from_str(raw).unwrap_or(Value::Null));
        } else {
            settings.custom_email = extract_console_custom_email_from_json(raw);
        }
    }
    Some(settings)
}

pub(super) async fn load_mail_settings() -> MailSettings {
    let last = LAST_SETTINGS.get_or_init(RwLock::default);
    match tokio::time::timeout(SETTINGS_TIMEOUT, read_mail_settings()).await {
        Ok(Some(settings)) => {
            if let Ok(mut guard) = last.write() {
                guard.clone_from(&settings);
            }
            settings
        }
        _ => last.read().map(|guard| guard.clone()).unwrap_or_default(),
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

fn build_target(
    setting: GraphMailSetting,
    recipients: &[String],
    mail: &Value,
) -> Result<Option<AlertTarget>, &'static str> {
    let config = match setting {
        GraphMailSetting::NotConfigured => return Ok(None),
        GraphMailSetting::Invalid(code, _) => return Err(code),
        GraphMailSetting::Ready(config, _) => config,
    };
    if recipients.is_empty() {
        return Err("no_alert_recipient");
    }
    let payload = json!({
        "connection": config,
        "to": recipients,
        "subject": mail["subject"],
        "body_text": mail["body_text"],
    });
    Ok(Some((
        "email",
        "default",
        GRAPH_TARGET.to_string(),
        payload,
    )))
}

pub(super) async fn target(
    alert_id: &str,
    event: &OperationalAlertEvent,
    console_url: &str,
) -> Option<AlertTarget> {
    let settings = load_mail_settings().await;
    let recipients = usable_recipients(recipients_from_env(), settings.custom_email);
    let mail = build_email_relay_payload(alert_id, event, console_url, &recipients);
    let setting = effective_setting(settings.connection.as_ref());
    build_target(setting, &recipients, &mail).unwrap_or_else(|code| {
        eprintln!("[operational-alert-dispatcher] channel=email alert={alert_id} code={code}");
        None
    })
}

pub(super) fn send_timeout(url: &str) -> Duration {
    Duration::from_secs(if url == GRAPH_TARGET {
        SIGN_IN_TIMEOUT_SECS + SEND_TIMEOUT_SECS + 1
    } else {
        WEBHOOK_TIMEOUT_SECS + 1
    })
}

pub(super) async fn send_to_target(url: &str, payload: &Value) -> WebhookDispatchOutcome {
    if url != GRAPH_TARGET {
        return post_webhook_bounded(url, payload).await;
    }
    let started = Instant::now();
    outcome(&send(payload).await, started.elapsed().as_millis() as u64)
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
    let text: String = serde_json::from_value(field("body_text")).map_err(invalid)?;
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
        body: GraphBody::Text(&text),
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
    /// `relay`, `graph_mail`, or `none`.
    pub(super) transport: &'static str,
    pub(super) ready: bool,
    pub(super) settings_error: Option<&'static str>,
}

fn graph_status(setting: &GraphMailSetting, has_recipient: bool) -> MailStatus {
    let (transport, settings_error) = match setting {
        GraphMailSetting::NotConfigured => ("none", None),
        GraphMailSetting::Invalid(code, _) => ("graph_mail", Some(*code)),
        GraphMailSetting::Ready(..) if !has_recipient => ("graph_mail", Some("no_alert_recipient")),
        GraphMailSetting::Ready(..) => ("graph_mail", None),
    };
    MailStatus {
        transport,
        ready: transport == "graph_mail" && settings_error.is_none(),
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
    let recipients = usable_recipients(recipients_from_env(), settings.custom_email);
    graph_status(
        &effective_setting(settings.connection.as_ref()),
        !recipients.is_empty(),
    )
}

#[derive(Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", deny_unknown_fields)]
pub(super) struct MailCheckRequest {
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
    let config = GraphMailConfig::parse(
        &req.sender,
        req.tenant_id.as_deref(),
        req.client_id.as_deref(),
    );
    let mut check = check_connection(config.as_ref().map_err(|code| *code)).await;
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
        let ready = || GraphMailSetting::Ready(connection(), "saved");
        let mail = json!({ "subject": "s", "body_text": "b" });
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
            build_target(GraphMailSetting::NotConfigured, &to, &mail),
            Ok(None)
        );
        assert_eq!(build_target(ready(), &[], &mail), Err("no_alert_recipient"));
        assert_eq!(
            build_target(GraphMailSetting::Invalid("bad", "saved"), &to, &mail),
            Err("bad")
        );
        // The marker must never be posted to as a webhook.
        assert!(super::super::validate_outbound_webhook_url(GRAPH_TARGET).is_err());
    }

    #[test]
    fn status_is_ready_only_when_an_alert_would_be_sent() {
        let ready = GraphMailSetting::Ready(connection(), "saved");
        assert!(graph_status(&ready, true).ready);
        let no_recipient = graph_status(&ready, false);
        assert!(!no_recipient.ready);
        assert_eq!(no_recipient.settings_error, Some("no_alert_recipient"));
        let unset = graph_status(&GraphMailSetting::NotConfigured, true);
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
    }

    #[tokio::test]
    async fn the_check_refuses_a_caller_without_an_operator_role() {
        let req = MailCheckRequest {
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
        assert!(send_timeout(GRAPH_TARGET).as_secs() + 3 < 30);
        assert_eq!(
            send_timeout("https://example.com/hook").as_secs(),
            WEBHOOK_TIMEOUT_SECS + 1
        );
    }
}
