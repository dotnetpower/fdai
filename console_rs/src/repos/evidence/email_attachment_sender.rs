//! Pure-Rust enterprise email sender supporting `.xlsx` and `.pdf` Base64 attachments
//! with zero static secrets for Azure transports.
//!
//! Transport priority:
//! 1. `acs_email`: Azure Communication Services Email via Keyless Managed Identity (`https://communication.azure.com/.default`)
//! 2. `graph_mail`: Microsoft Graph Mail via Keyless Managed Identity (`https://graph.microsoft.com/.default`)
//! 3. `smtp`: Pure-Rust SMTP relay (`tokio::net::TcpStream`, `EHLO`/`AUTH PLAIN`/`MAIL FROM`/`RCPT TO`/`DATA`/`QUIT`)
//! 4. `unconfigured`: Honest `dry_run_unconfigured` outcome with exact attachment byte counts & SHA-256 digests.
//!
//! Security & Privacy invariants:
//! - Never logs, returns, or echoes secret values (`FDAI_SMTP_PASSWORD` or bearer tokens).
//! - Rejects CR/LF/NUL header injection in sender, recipients, subject, attachment filename, and content type.
//! - Enforces `https://` for ACS Email endpoints and blocks redirects on outbound API calls.

use crate::db::{cell_str, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use fdai_http_runtime::base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full as HrFull, Limited as HrLimited};
use fdai_http_runtime::hyper::{body::Bytes as HrBytes, Method as HrMethod, Request as HrRequest};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{
    client::legacy::Client as HrClient, rt::TokioExecutor as HrTokioExecutor,
};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::KeylessAzureAdapter;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

const MAIL_IO_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_HTTP_RESPONSE_BYTES: usize = 256 * 1024;
pub const ACS_MAIL_CONFIG_KV_KEY: &str = "settings:evidence:acs-mail-config:v1";

/// Non-secret Azure Communication Services Email configuration persisted in PostgreSQL `state_kv`
/// and cached in memory so one-click activation takes effect immediately without server restart.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedAcsMailConfig {
    pub endpoint: String,
    pub sender: String,
    #[serde(default)]
    pub resource_group: String,
    #[serde(default)]
    pub acs_name: String,
    #[serde(default)]
    pub email_service_name: String,
    #[serde(default)]
    pub domain_name: String,
    #[serde(default)]
    pub subscription_id: String,
    #[serde(default)]
    pub activated_at_utc: String,
    #[serde(default)]
    pub activated_by: String,
}

static RUNTIME_ACS_CONFIG: OnceLock<RwLock<Option<PersistedAcsMailConfig>>> = OnceLock::new();

fn runtime_acs_store() -> &'static RwLock<Option<PersistedAcsMailConfig>> {
    RUNTIME_ACS_CONFIG.get_or_init(|| RwLock::new(None))
}

pub fn set_runtime_acs_config(cfg: Option<PersistedAcsMailConfig>) {
    if let Ok(mut guard) = runtime_acs_store().write() {
        *guard = cfg;
    }
}

#[must_use]
pub fn get_runtime_acs_config() -> Option<PersistedAcsMailConfig> {
    runtime_acs_store()
        .read()
        .ok()
        .and_then(|g| g.clone())
}

#[must_use]
pub fn is_valid_acs_endpoint(ep: &str) -> bool {
    let t = ep.trim();
    t.starts_with("https://")
        && t.len() <= 256
        && !has_header_control_chars(t)
        && !t.contains('?')
        && !t.contains('#')
}

#[must_use]
pub fn mask_sender_address(sender: &str) -> String {
    let trimmed = sender.trim();
    let Some((local, domain)) = trimmed.split_once('@') else {
        return String::from("***");
    };
    if let Some(sub) = domain.strip_suffix(".azurecomm.net") {
        let tail: String = sub
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return format!("{local}@***{tail}.azurecomm.net");
    }
    let local_prefix: String = local.chars().take(2).collect();
    format!("{local_prefix}***@{domain}")
}

fn parse_env_file_value(path: &Path, key: &str) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let candidate = trimmed.strip_prefix("export ").map_or(trimmed, str::trim);
        if let Some((k, v)) = candidate.split_once('=') {
            if k.trim() == key {
                let unquoted = v.trim().trim_matches('"').trim_matches('\'').trim();
                if !unquoted.is_empty() {
                    return Some(unquoted.to_string());
                }
            }
        }
    }
    None
}

fn read_local_runtime_env_pair() -> Option<(String, String)> {
    if cfg!(test) {
        return None;
    }
    let candidates = [
        Path::new(".fdai/local-runtime.env").to_path_buf(),
        Path::new("../.fdai/local-runtime.env").to_path_buf(),
    ];
    for p in candidates {
        if let (Some(ep), Some(sender)) = (
            parse_env_file_value(&p, "FDAI_ACS_EMAIL_ENDPOINT"),
            parse_env_file_value(&p, "FDAI_ACS_EMAIL_SENDER"),
        ) {
            if is_valid_acs_endpoint(&ep) && is_valid_email_addr(&sender) {
                return Some((ep, sender));
            }
        }
    }
    None
}

#[must_use]
fn resolve_effective_acs_config() -> Option<(String, String, Option<PersistedAcsMailConfig>)> {
    if let (Some(ep), Some(sender)) = (
        read_trimmed_env("FDAI_ACS_EMAIL_ENDPOINT"),
        read_trimmed_env("FDAI_ACS_EMAIL_SENDER"),
    ) {
        if is_valid_acs_endpoint(&ep) && is_valid_email_addr(&sender) {
            return Some((ep, sender, get_runtime_acs_config()));
        }
    }
    if let Some(cfg) = get_runtime_acs_config() {
        if is_valid_acs_endpoint(&cfg.endpoint) && is_valid_email_addr(&cfg.sender) {
            return Some((cfg.endpoint.clone(), cfg.sender.clone(), Some(cfg)));
        }
    }
    if let Some((ep, sender)) = read_local_runtime_env_pair() {
        return Some((ep, sender, None));
    }
    None
}

/// Hydrates persisted ACS Email configuration from PostgreSQL `state_kv` into runtime memory.
pub async fn hydrate_acs_config_from_db(db: &DbHandle) {
    if !db.is_configured() {
        return;
    }
    if get_runtime_acs_config().is_some() {
        return;
    }
    let q_key = pg_quote_literal(ACS_MAIL_CONFIG_KV_KEY);
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {q_key} LIMIT 1");
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return;
    };
    let Some(row) = res.rows.first() else {
        return;
    };
    let text = cell_str(row, 0);
    if let Ok(cfg) = serde_json::from_str::<PersistedAcsMailConfig>(&text) {
        if is_valid_acs_endpoint(&cfg.endpoint) && is_valid_email_addr(&cfg.sender) {
            set_runtime_acs_config(Some(cfg));
        }
    }
}

/// Persists non-secret ACS Email configuration to runtime memory and PostgreSQL `state_kv`.
pub async fn persist_acs_config_to_db(
    db: &DbHandle,
    cfg: &PersistedAcsMailConfig,
    actor: &str,
    idem_key: &str,
) -> Result<&'static str, String> {
    if !is_valid_acs_endpoint(&cfg.endpoint) {
        return Err(String::from("invalid_acs_endpoint"));
    }
    if !is_valid_email_addr(&cfg.sender) {
        return Err(String::from("invalid_acs_sender"));
    }
    set_runtime_acs_config(Some(cfg.clone()));
    if db.settings_mutations_allowed() {
        let serialized = serde_json::to_string(cfg).map_err(|e| format!("acs_serialize_failed: {e}"))?;
        db.execute_audited_kv_mutation(
            ACS_MAIL_CONFIG_KV_KEY,
            &serialized,
            actor,
            "evidence.acs_email.activate",
            idem_key,
        )
        .await?;
        Ok("postgres-audited")
    } else {
        Ok("memory-ephemeral")
    }
}

#[derive(Clone, Debug)]
pub struct EmailAttachment {
    pub filename: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct EmailMessage {
    pub recipients: Vec<String>,
    pub subject: String,
    pub text_body: String,
    pub html_body: String,
    pub attachments: Vec<EmailAttachment>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EmailDeliveryOutcome {
    pub status: String,
    pub transport: String,
    pub message_id: Option<String>,
    pub detail: String,
    pub attachments_summary: Vec<Value>,
}

/// Inspects mail transport configuration without ever exposing secret values.
pub fn inspect_mail_transport_status() -> Value {
    let resolved_acs = resolve_effective_acs_config();
    let acs_ready = resolved_acs.is_some();
    let acs_sender_masked = resolved_acs
        .as_ref()
        .map(|(_, sender, _)| mask_sender_address(sender));
    let acs_meta = resolved_acs.as_ref().and_then(|(_, _, meta)| meta.as_ref());

    let graph_sender = read_trimmed_env("FDAI_GRAPH_MAIL_SENDER");
    let graph_ready = graph_sender
        .as_deref()
        .is_some_and(is_valid_email_addr);

    let smtp_host = read_trimmed_env("FDAI_SMTP_HOST");
    let smtp_from = read_trimmed_env("FDAI_SMTP_FROM");
    let smtp_port = read_trimmed_env("FDAI_SMTP_PORT")
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(587);
    let smtp_tls_mode = read_trimmed_env("FDAI_SMTP_TLS_MODE")
        .map(|m| m.to_ascii_lowercase())
        .unwrap_or_else(|| {
            if smtp_host.as_deref().is_some_and(is_loopback_host) {
                String::from("plain")
            } else {
                String::from("starttls")
            }
        });
    let smtp_auth_configured = read_trimmed_env("FDAI_SMTP_USERNAME").is_some()
        && read_trimmed_env("FDAI_SMTP_PASSWORD").is_some();
    let smtp_ready = smtp_host
        .as_deref()
        .is_some_and(|h| !has_header_control_chars(h))
        && smtp_from.as_deref().is_some_and(is_valid_email_addr);

    let (active_transport, sender_masked) = if acs_ready {
        ("acs_email", acs_sender_masked.clone())
    } else if graph_ready {
        (
            "graph_mail",
            graph_sender.as_deref().map(mask_sender_address),
        )
    } else if smtp_ready {
        ("smtp", smtp_from.as_deref().map(mask_sender_address))
    } else {
        ("unconfigured", None)
    };

    json!({
        "active_transport": active_transport,
        "configured": active_transport != "unconfigured",
        "sender_masked": sender_masked,
        "acs_enabled": acs_ready,
        "acs_activation_supported": true,
        "acs_resource": acs_meta.map(|m| json!({
            "resource_group": m.resource_group,
            "acs_name": m.acs_name,
            "email_service_name": m.email_service_name,
            "domain_name": m.domain_name,
            "activated_at_utc": m.activated_at_utc,
        })),
        "transports": {
            "acs_email": {
                "configured": acs_ready,
                "auth": "keyless_managed_identity",
                "endpoint_configured": acs_ready,
                "sender_configured": acs_ready,
                "sender_masked": acs_sender_masked,
            },
            "graph_mail": {
                "configured": graph_ready,
                "auth": "keyless_managed_identity",
                "sender_configured": graph_sender.is_some(),
            },
            "smtp": {
                "configured": smtp_ready,
                "host": smtp_host,
                "port": smtp_port,
                "tls_mode": smtp_tls_mode,
                "auth_credentials_present": smtp_auth_configured,
            }
        }
    })
}

/// Builds a standards-compliant RFC 5322 / MIME `multipart/mixed` message with
/// `multipart/alternative` (`text/plain` + `text/html`), RFC 2047 UTF-8 subject encoding,
/// 76-character Base64 attachment wrapping, and SMTP DATA dot-stuffing.
pub fn build_mime_multipart_message(from: &str, msg: &EmailMessage) -> Result<Vec<u8>, String> {
    let from_clean = from.trim();
    if !is_valid_email_addr(from_clean) {
        return Err(String::from("invalid_sender_address"));
    }
    if msg.recipients.is_empty() {
        return Err(String::from("recipients_empty"));
    }
    for rcpt in &msg.recipients {
        if !is_valid_email_addr(rcpt.trim()) {
            return Err(format!(
                "invalid_recipient_address: {}",
                sanitize_err_token(rcpt)
            ));
        }
    }
    if has_header_control_chars(&msg.subject) {
        return Err(String::from("header_injection_rejected_in_subject"));
    }
    for att in &msg.attachments {
        if att.filename.trim().is_empty()
            || has_header_control_chars(&att.filename)
            || att.filename.contains('"')
            || att.filename.contains('\\')
            || att.filename.contains('/')
        {
            return Err(String::from("invalid_attachment_filename"));
        }
        if att.content_type.trim().is_empty() || has_header_control_chars(&att.content_type) {
            return Err(String::from("invalid_attachment_content_type"));
        }
    }

    let seed = sha256_hex(msg.subject.as_bytes());
    let short_seed = &seed[..16];
    let mixed_boundary = format!("fdai-mixed-{short_seed}");
    let alt_boundary = format!("fdai-alt-{short_seed}");
    let encoded_subject = encode_rfc2047_utf8(&msg.subject);
    let to_header = msg
        .recipients
        .iter()
        .map(|r| r.trim())
        .collect::<Vec<_>>()
        .join(", ");
    let msg_id = format!("<fdai-{}-{}@fdai.local>", epoch_millis(), &short_seed[..8]);

    let mut raw = String::with_capacity(
        4096 + msg
            .attachments
            .iter()
            .map(|a| a.bytes.len() * 2)
            .sum::<usize>(),
    );
    let _ = write!(
        raw,
        "From: {from_clean}\r\n\
         To: {to_header}\r\n\
         Subject: {encoded_subject}\r\n\
         Message-ID: {msg_id}\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"{mixed_boundary}\"\r\n\
         \r\n\
         --{mixed_boundary}\r\n\
         Content-Type: multipart/alternative; boundary=\"{alt_boundary}\"\r\n\
         \r\n\
         --{alt_boundary}\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n"
    );
    push_wrapped_base64(&mut raw, msg.text_body.as_bytes());

    let _ = write!(
        raw,
        "\r\n--{alt_boundary}\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n"
    );
    push_wrapped_base64(&mut raw, msg.html_body.as_bytes());
    let _ = write!(raw, "\r\n--{alt_boundary}--\r\n");

    for att in &msg.attachments {
        let filename = att.filename.trim();
        let content_type = att.content_type.trim();
        let _ = write!(
            raw,
            "\r\n--{mixed_boundary}\r\n\
             Content-Type: {content_type}; name=\"{filename}\"\r\n\
             Content-Transfer-Encoding: base64\r\n\
             Content-Disposition: attachment; filename=\"{filename}\"\r\n\
             \r\n"
        );
        push_wrapped_base64(&mut raw, &att.bytes);
    }
    let _ = write!(raw, "\r\n--{mixed_boundary}--\r\n");

    Ok(dot_stuff_smtp_body(&raw).into_bytes())
}

/// Sends an email with attachments using the highest-priority configured enterprise transport.
/// Always computes and returns exact attachment byte counts and SHA-256 digests.
pub async fn send_email_with_attachments(msg: &EmailMessage) -> EmailDeliveryOutcome {
    let attachments_summary = build_attachments_summary(&msg.attachments);

    if msg.recipients.is_empty() {
        return EmailDeliveryOutcome {
            status: String::from("error"),
            transport: String::from("validation"),
            message_id: None,
            detail: String::from("At least one valid recipient email address is required."),
            attachments_summary,
        };
    }
    for rcpt in &msg.recipients {
        if !is_valid_email_addr(rcpt.trim()) {
            return EmailDeliveryOutcome {
                status: String::from("error"),
                transport: String::from("validation"),
                message_id: None,
                detail: format!("Invalid recipient address: {}", sanitize_err_token(rcpt)),
                attachments_summary,
            };
        }
    }

    // Priority 1: Azure Communication Services Email (Keyless Managed Identity + HTTPS TLS 1.2+)
    if let Some((endpoint, sender, _)) = resolve_effective_acs_config() {
        return match send_via_acs_email(&endpoint, &sender, msg).await {
            Ok(message_id) => EmailDeliveryOutcome {
                status: String::from("sent"),
                transport: String::from("acs_email"),
                message_id,
                detail: String::from("Email accepted by Azure Communication Services Email."),
                attachments_summary,
            },
            Err(err) => EmailDeliveryOutcome {
                status: String::from("error"),
                transport: String::from("acs_email"),
                message_id: None,
                detail: err,
                attachments_summary,
            },
        };
    }

    // Priority 2: Microsoft Graph Mail (Keyless Managed Identity + HTTPS TLS 1.2+)
    if let Some(sender) = read_trimmed_env("FDAI_GRAPH_MAIL_SENDER") {
        return match send_via_graph_mail(&sender, msg).await {
            Ok(message_id) => EmailDeliveryOutcome {
                status: String::from("sent"),
                transport: String::from("graph_mail"),
                message_id,
                detail: String::from("Email dispatched via Microsoft Graph sendMail."),
                attachments_summary,
            },
            Err(err) => EmailDeliveryOutcome {
                status: String::from("error"),
                transport: String::from("graph_mail"),
                message_id: None,
                detail: err,
                attachments_summary,
            },
        };
    }

    // Priority 3: Pure-Rust SMTP relay
    if let (Some(host), Some(from)) = (
        read_trimmed_env("FDAI_SMTP_HOST"),
        read_trimmed_env("FDAI_SMTP_FROM"),
    ) {
        let port = read_trimmed_env("FDAI_SMTP_PORT")
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(587);
        let tls_mode = read_trimmed_env("FDAI_SMTP_TLS_MODE")
            .map(|m| m.to_ascii_lowercase())
            .unwrap_or_else(|| {
                if is_loopback_host(&host) {
                    String::from("plain")
                } else {
                    String::from("starttls")
                }
            });
        if tls_mode != "plain" {
            return EmailDeliveryOutcome {
                status: String::from("error"),
                transport: String::from("smtp"),
                message_id: None,
                detail: format!(
                    "SMTP TLS mode '{tls_mode}' fails closed until direct tokio-rustls TLS framing is enabled for console_rs SMTP; use FDAI_ACS_EMAIL_ENDPOINT or FDAI_GRAPH_MAIL_SENDER for native HTTPS TLS 1.2+ delivery, or FDAI_SMTP_TLS_MODE=plain for an authorized local loopback relay."
                ),
                attachments_summary,
            };
        }
        let username = read_trimmed_env("FDAI_SMTP_USERNAME");
        let password = read_trimmed_env("FDAI_SMTP_PASSWORD");
        let addr = format!("{host}:{port}");
        return match send_smtp_message_to_addr(
            &addr,
            "fdai.local",
            &from,
            username.as_deref(),
            password.as_deref(),
            msg,
        )
        .await
        {
            Ok(message_id) => EmailDeliveryOutcome {
                status: String::from("sent"),
                transport: String::from("smtp"),
                message_id: Some(message_id),
                detail: format!("Email relayed via SMTP host {host}:{port}."),
                attachments_summary,
            },
            Err(err) => EmailDeliveryOutcome {
                status: String::from("error"),
                transport: String::from("smtp"),
                message_id: None,
                detail: err,
                attachments_summary,
            },
        };
    }

    // Priority 4: Honest unconfigured dry-run
    EmailDeliveryOutcome {
        status: String::from("dry_run_unconfigured"),
        transport: String::from("unconfigured"),
        message_id: None,
        detail: String::from(
            "Azure Communication Services (ACS) Email is disabled. Attachments were generated and SHA-256 verified; activate ACS in Operational Reports to enable email delivery.",
        ),
        attachments_summary,
    }
}

/// Sends a MIME multipart email over plain TCP SMTP (`EHLO`, optional `AUTH PLAIN`,
/// `MAIL FROM`, `RCPT TO`, `DATA`, `QUIT`) with a strict 15-second I/O timeout.
pub async fn send_smtp_message_to_addr(
    addr: &str,
    helo_domain: &str,
    from: &str,
    username: Option<&str>,
    password: Option<&str>,
    msg: &EmailMessage,
) -> Result<String, String> {
    if has_header_control_chars(addr) || has_header_control_chars(helo_domain) {
        return Err(String::from("invalid_smtp_target_parameters"));
    }
    let mime_bytes = build_mime_multipart_message(from, msg)?;

    let stream = timeout(MAIL_IO_TIMEOUT, TcpStream::connect(addr))
        .await
        .map_err(|_| String::from("smtp_connect_timeout"))?
        .map_err(|e| format!("smtp_connect_failed: {e}"))?;

    let (read_half, mut writer) = stream.into_split();
    let mut reader = BufReader::new(read_half);

    let (greeting_code, _) = read_smtp_response(&mut reader).await?;
    if greeting_code != 220 {
        return Err(format!("smtp_unexpected_greeting_code_{greeting_code}"));
    }

    smtp_send_cmd(&mut writer, &format!("EHLO {helo_domain}\r\n")).await?;
    let (ehlo_code, _) = read_smtp_response(&mut reader).await?;
    if ehlo_code != 250 {
        return Err(format!("smtp_ehlo_rejected_{ehlo_code}"));
    }

    if let (Some(user), Some(pass)) = (username, password) {
        if has_header_control_chars(user) || has_header_control_chars(pass) {
            return Err(String::from("invalid_smtp_auth_credentials"));
        }
        let mut auth_raw = Vec::with_capacity(user.len() + pass.len() + 2);
        auth_raw.push(0);
        auth_raw.extend_from_slice(user.as_bytes());
        auth_raw.push(0);
        auth_raw.extend_from_slice(pass.as_bytes());
        let auth_b64 = B64.encode(auth_raw);
        smtp_send_cmd(&mut writer, &format!("AUTH PLAIN {auth_b64}\r\n")).await?;
        let (auth_code, _) = read_smtp_response(&mut reader).await?;
        if auth_code != 235 {
            return Err(format!("smtp_auth_failed_{auth_code}"));
        }
    }

    let from_clean = from.trim();
    smtp_send_cmd(&mut writer, &format!("MAIL FROM:<{from_clean}>\r\n")).await?;
    let (mail_code, _) = read_smtp_response(&mut reader).await?;
    if mail_code != 250 {
        return Err(format!("smtp_mail_from_rejected_{mail_code}"));
    }

    for rcpt in &msg.recipients {
        let rcpt_clean = rcpt.trim();
        smtp_send_cmd(&mut writer, &format!("RCPT TO:<{rcpt_clean}>\r\n")).await?;
        let (rcpt_code, _) = read_smtp_response(&mut reader).await?;
        if rcpt_code != 250 && rcpt_code != 251 {
            return Err(format!("smtp_rcpt_to_rejected_{rcpt_code}"));
        }
    }

    smtp_send_cmd(&mut writer, "DATA\r\n").await?;
    let (data_code, _) = read_smtp_response(&mut reader).await?;
    if data_code != 354 {
        return Err(format!("smtp_data_rejected_{data_code}"));
    }

    timeout(MAIL_IO_TIMEOUT, writer.write_all(&mime_bytes))
        .await
        .map_err(|_| String::from("smtp_data_write_timeout"))?
        .map_err(|e| format!("smtp_data_write_failed: {e}"))?;
    smtp_send_cmd(&mut writer, "\r\n.\r\n").await?;

    let (end_code, end_text) = read_smtp_response(&mut reader).await?;
    if end_code != 250 {
        return Err(format!("smtp_message_rejected_{end_code}"));
    }

    let _ = smtp_send_cmd(&mut writer, "QUIT\r\n").await;
    let _ = read_smtp_response(&mut reader).await;

    let message_id = if end_text.trim().is_empty() {
        format!("smtp-{}", epoch_millis())
    } else {
        end_text.trim().to_string()
    };
    Ok(message_id)
}

async fn send_via_acs_email(
    endpoint: &str,
    sender: &str,
    msg: &EmailMessage,
) -> Result<Option<String>, String> {
    if !endpoint.starts_with("https://")
        || has_header_control_chars(endpoint)
        || endpoint.contains('?')
        || endpoint.contains('#')
    {
        return Err(String::from("acs_endpoint_must_be_valid_https_origin"));
    }
    if !is_valid_email_addr(sender) {
        return Err(String::from("acs_invalid_sender_address"));
    }

    let adapter = KeylessAzureAdapter::try_new(None).map_err(|e| e.to_string())?;
    let token = adapter
        .acquire_bearer_token("https://communication.azure.com/.default", None)
        .await
        .map_err(|e| format!("acs_token_acquisition_failed: {e}"))?;

    let url = format!(
        "{}/emails:send?api-version=2023-03-31",
        endpoint.trim_end_matches('/')
    );
    let to_arr: Vec<Value> = msg
        .recipients
        .iter()
        .map(|r| json!({ "address": r.trim() }))
        .collect();
    let att_arr: Vec<Value> = msg
        .attachments
        .iter()
        .map(|a| {
            json!({
                "name": a.filename.trim(),
                "contentType": a.content_type.trim(),
                "contentInBase64": B64.encode(&a.bytes),
            })
        })
        .collect();

    let payload = json!({
        "senderAddress": sender.trim(),
        "recipients": { "to": to_arr },
        "content": {
            "subject": msg.subject,
            "plainText": msg.text_body,
            "html": msg.html_body,
        },
        "attachments": att_arr,
    });

    let (status, op_location, body_json) = post_https_json(&url, &token, &payload).await?;
    if !(200..300).contains(&status) {
        return Err(format!("acs_email_http_status_{status}"));
    }

    let msg_id = body_json
        .as_ref()
        .and_then(|v| v.get("id").and_then(Value::as_str).map(ToString::to_string))
        .or(op_location);
    Ok(msg_id)
}

async fn send_via_graph_mail(sender: &str, msg: &EmailMessage) -> Result<Option<String>, String> {
    if !is_valid_email_addr(sender) || sender.contains('/') || sender.contains("..") {
        return Err(String::from("graph_invalid_sender_address"));
    }

    let adapter = KeylessAzureAdapter::try_new(None).map_err(|e| e.to_string())?;
    let token = adapter
        .acquire_bearer_token("https://graph.microsoft.com/.default", None)
        .await
        .map_err(|e| format!("graph_token_acquisition_failed: {e}"))?;

    let encoded_sender = percent_encode_path_segment(sender.trim());
    let url = format!("https://graph.microsoft.com/v1.0/users/{encoded_sender}/sendMail");
    let to_arr: Vec<Value> = msg
        .recipients
        .iter()
        .map(|r| json!({ "emailAddress": { "address": r.trim() } }))
        .collect();
    let att_arr: Vec<Value> = msg
        .attachments
        .iter()
        .map(|a| {
            json!({
                "@odata.type": "#microsoft.graph.fileAttachment",
                "name": a.filename.trim(),
                "contentType": a.content_type.trim(),
                "contentBytes": B64.encode(&a.bytes),
            })
        })
        .collect();

    let payload = json!({
        "message": {
            "subject": msg.subject,
            "body": {
                "contentType": "HTML",
                "content": msg.html_body,
            },
            "toRecipients": to_arr,
            "attachments": att_arr,
        },
        "saveToSentItems": true
    });

    let (status, req_id, _) = post_https_json(&url, &token, &payload).await?;
    if !(200..300).contains(&status) {
        return Err(format!("graph_mail_http_status_{status}"));
    }
    Ok(req_id)
}

async fn post_https_json(
    url: &str,
    bearer_token: &str,
    payload: &Value,
) -> Result<(u16, Option<String>, Option<Value>), String> {
    let body_bytes =
        serde_json::to_vec(payload).map_err(|_| String::from("mail_payload_serialize_failed"))?;
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client: HrClient<_, HrFull<HrBytes>> =
        HrClient::builder(HrTokioExecutor::new()).build(https);

    let req = HrRequest::builder()
        .method(HrMethod::POST)
        .uri(url)
        .header("authorization", format!("Bearer {}", bearer_token.trim()))
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("user-agent", "fdai-console-mail/1.0")
        .body(HrFull::new(HrBytes::from(body_bytes)))
        .map_err(|_| String::from("mail_http_request_build_failed"))?;

    let resp = timeout(MAIL_IO_TIMEOUT, client.request(req))
        .await
        .map_err(|_| String::from("mail_http_request_timeout"))?
        .map_err(|_| String::from("mail_http_transport_error"))?;

    if resp.status().is_redirection() {
        return Err(String::from("mail_http_redirect_blocked"));
    }

    let status = resp.status().as_u16();
    let header_id = resp
        .headers()
        .get("operation-location")
        .or_else(|| resp.headers().get("request-id"))
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string);

    let limited = HrLimited::new(resp.into_body(), MAX_HTTP_RESPONSE_BYTES);
    let collected = timeout(MAIL_IO_TIMEOUT, limited.collect())
        .await
        .map_err(|_| String::from("mail_http_body_timeout"))?
        .map_err(|_| String::from("mail_http_body_read_failed"))?;
    let parsed = serde_json::from_slice::<Value>(&collected.to_bytes()).ok();

    Ok((status, header_id, parsed))
}

async fn smtp_send_cmd(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    cmd: &str,
) -> Result<(), String> {
    timeout(MAIL_IO_TIMEOUT, writer.write_all(cmd.as_bytes()))
        .await
        .map_err(|_| String::from("smtp_write_timeout"))?
        .map_err(|e| format!("smtp_write_failed: {e}"))?;
    timeout(MAIL_IO_TIMEOUT, writer.flush())
        .await
        .map_err(|_| String::from("smtp_flush_timeout"))?
        .map_err(|e| format!("smtp_flush_failed: {e}"))
}

async fn read_smtp_response(
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
) -> Result<(u16, String), String> {
    let mut text = String::new();
    for _ in 0..64 {
        let mut line = String::new();
        let n = timeout(MAIL_IO_TIMEOUT, reader.read_line(&mut line))
            .await
            .map_err(|_| String::from("smtp_read_timeout"))?
            .map_err(|e| format!("smtp_read_failed: {e}"))?;
        if n == 0 {
            return Err(String::from("smtp_unexpected_eof"));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.len() < 3 {
            return Err(String::from("smtp_malformed_response_line"));
        }
        let code = trimmed[..3]
            .parse::<u16>()
            .map_err(|_| String::from("smtp_invalid_status_code"))?;
        let rest = if trimmed.len() > 4 { &trimmed[4..] } else { "" };
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(rest);
        let cont = trimmed.as_bytes().get(3) == Some(&b'-');
        if !cont {
            return Ok((code, text));
        }
    }
    Err(String::from("smtp_response_too_many_lines"))
}

fn build_attachments_summary(attachments: &[EmailAttachment]) -> Vec<Value> {
    attachments
        .iter()
        .map(|att| {
            json!({
                "filename": att.filename,
                "content_type": att.content_type,
                "bytes": att.bytes.len(),
                "sha256": format!("sha256:{}", sha256_hex(&att.bytes)),
            })
        })
        .collect()
}

fn sha256_hex(data: &[u8]) -> String {
    let sum = digest(&SHA256, data);
    let mut out = String::with_capacity(sum.as_ref().len() * 2);
    for b in sum.as_ref() {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn encode_rfc2047_utf8(raw: &str) -> String {
    if raw.is_ascii() && !raw.contains("=?") {
        return raw.to_string();
    }
    format!("=?UTF-8?B?{}?=", B64.encode(raw.as_bytes()))
}

fn push_wrapped_base64(out: &mut String, data: &[u8]) {
    let encoded = B64.encode(data);
    let bytes = encoded.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        let end = (idx + 76).min(bytes.len());
        if let Ok(chunk) = std::str::from_utf8(&bytes[idx..end]) {
            out.push_str(chunk);
            out.push_str("\r\n");
        }
        idx = end;
    }
}

fn dot_stuff_smtp_body(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 32);
    for line in raw.split("\r\n") {
        if line.starts_with('.') {
            out.push('.');
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out
}

fn has_header_control_chars(s: &str) -> bool {
    s.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0)
}

fn is_valid_email_addr(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() < 5
        || s.len() > 254
        || has_header_control_chars(s)
        || s.chars().any(char::is_whitespace)
    {
        return false;
    }
    if s.contains('<') || s.contains('>') || s.contains(',') || s.contains(';') {
        return false;
    }
    let mut parts = s.split('@');
    let local = parts.next().unwrap_or("");
    let domain = parts.next().unwrap_or("");
    if parts.next().is_some() || local.is_empty() || domain.len() < 3 || !domain.contains('.') {
        return false;
    }
    !domain.starts_with('.') && !domain.ends_with('.')
}

fn is_loopback_host(host: &str) -> bool {
    matches!(
        host.trim().to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1" | "[::1]"
    )
}

fn percent_encode_path_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 12);
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn sanitize_err_token(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_control()).take(48).collect()
}

fn read_trimmed_env(key: &str) -> Option<String> {
    fdai_contracts::runtime_settings::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn epoch_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    fn sample_attachments() -> Vec<EmailAttachment> {
        let mut xlsx_bytes = b"PK\x03\x04".to_vec();
        xlsx_bytes.extend_from_slice(b"mock-fdai-security-workbook-payload-0123456789");
        let mut pdf_bytes = b"%PDF-1.7\n".to_vec();
        pdf_bytes.extend_from_slice(b"%mock-fdai-security-vector-report-body\n%%EOF\n");
        vec![
            EmailAttachment {
                filename: String::from("fdai-security-report-7d-ko.xlsx"),
                content_type: String::from(
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                ),
                bytes: xlsx_bytes,
            },
            EmailAttachment {
                filename: String::from("fdai-security-report-7d-ko.pdf"),
                content_type: String::from("application/pdf"),
                bytes: pdf_bytes,
            },
        ]
    }

    #[test]
    fn builds_mime_multipart_with_rfc2047_korean_subject_and_rejects_crlf_injection(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let attachments = sample_attachments();
        let msg = EmailMessage {
            recipients: vec![String::from("secops@example.com")],
            subject: String::from("FDAI 보안 · Entra 로그인 분석 보고서"),
            text_body: String::from("요약 본문\r\n.dot-stuffed line"),
            html_body: String::from("<p>FDAI 보안 보고서</p>"),
            attachments: attachments.clone(),
        };

        let raw = build_mime_multipart_message("noreply@example.com", &msg)
            .map_err(std::io::Error::other)?;
        let text = String::from_utf8(raw)?;

        assert!(text.contains("Subject: =?UTF-8?B?"));
        assert!(text.contains("Content-Type: multipart/mixed;"));
        assert!(text.contains("Content-Type: multipart/alternative;"));
        assert!(text.contains("filename=\"fdai-security-report-7d-ko.xlsx\""));
        assert!(text.contains("filename=\"fdai-security-report-7d-ko.pdf\""));

        let b64_xlsx = B64.encode(&attachments[0].bytes);
        let b64_pdf = B64.encode(&attachments[1].bytes);
        let compact = text.replace("\r\n", "");
        assert!(compact.contains(&b64_xlsx));
        assert!(compact.contains(&b64_pdf));

        // Reject CR/LF header injection in subject, sender, recipient, and filename.
        let bad_subject = EmailMessage {
            subject: String::from("Normal\r\nBcc: attacker@evil.example"),
            ..msg.clone()
        };
        assert!(build_mime_multipart_message("noreply@example.com", &bad_subject).is_err());
        assert!(build_mime_multipart_message("noreply@example.com\r\nX-Bad: 1", &msg).is_err());

        let bad_rcpt = EmailMessage {
            recipients: vec![String::from("ok@example.com\r\nBcc: evil@example.com")],
            ..msg.clone()
        };
        assert!(build_mime_multipart_message("noreply@example.com", &bad_rcpt).is_err());

        let bad_att = EmailMessage {
            attachments: vec![EmailAttachment {
                filename: String::from("bad\r\nname.pdf"),
                content_type: String::from("application/pdf"),
                bytes: vec![1, 2, 3],
            }],
            ..msg
        };
        assert!(build_mime_multipart_message("noreply@example.com", &bad_att).is_err());

        // Verify SMTP DATA dot-stuffing on leading dots.
        let stuffed = dot_stuff_smtp_body(".leading\r\nplain\r\n..double");
        assert!(stuffed.starts_with("..leading\r\nplain\r\n...double\r\n"));

        Ok(())
    }

    #[tokio::test]
    async fn relays_xlsx_and_pdf_attachments_over_loopback_mock_smtp_server(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?.to_string();

        let server_task: tokio::task::JoinHandle<Result<(Vec<String>, String), String>> =
            tokio::spawn(async move {
                let (socket, _) = listener
                    .accept()
                    .await
                    .map_err(|e| format!("accept failed: {e}"))?;
                let (rh, mut wh) = socket.into_split();
                let mut reader = BufReader::new(rh);

                wh.write_all(b"220 mock.fdai.local ESMTP ready\r\n")
                    .await
                    .map_err(|e| e.to_string())?;

                let mut commands = Vec::new();
                let mut data_buf = String::new();
                let mut in_data = false;

                loop {
                    let mut line = String::new();
                    let n = reader
                        .read_line(&mut line)
                        .await
                        .map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    if in_data {
                        if line == ".\r\n" || line == ".\n" {
                            in_data = false;
                            wh.write_all(b"250 2.0.0 Ok: queued as MOCK-MSG-42\r\n")
                                .await
                                .map_err(|e| e.to_string())?;
                        } else if let Some(rest) = line.strip_prefix("..") {
                            data_buf.push('.');
                            data_buf.push_str(rest);
                        } else {
                            data_buf.push_str(&line);
                        }
                        continue;
                    }

                    let trimmed = line.trim().to_string();
                    commands.push(trimmed.clone());
                    let upper = trimmed.to_ascii_uppercase();
                    if upper.starts_with("EHLO ") {
                        wh.write_all(b"250-mock.fdai.local\r\n250 SIZE 26214400\r\n")
                            .await
                            .map_err(|e| e.to_string())?;
                    } else if upper.starts_with("MAIL FROM:") || upper.starts_with("RCPT TO:") {
                        wh.write_all(b"250 2.1.0 Ok\r\n")
                            .await
                            .map_err(|e| e.to_string())?;
                    } else if upper == "DATA" {
                        in_data = true;
                        wh.write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                            .await
                            .map_err(|e| e.to_string())?;
                    } else if upper == "QUIT" {
                        wh.write_all(b"221 2.0.0 Bye\r\n")
                            .await
                            .map_err(|e| e.to_string())?;
                        break;
                    } else {
                        wh.write_all(b"500 Unknown command\r\n")
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                }
                Ok((commands, data_buf))
            });

        let attachments = sample_attachments();
        let expected_xlsx = attachments[0].bytes.clone();
        let expected_pdf = attachments[1].bytes.clone();

        let msg = EmailMessage {
            recipients: vec![String::from("ops-team@example.com")],
            subject: String::from("FDAI 보안 보고서 첨부 발송"),
            text_body: String::from("첨부된 Excel/PDF 보고서를 확인하세요."),
            html_body: String::from("<h1>FDAI Security Report</h1>"),
            attachments,
        };

        let queued_id =
            send_smtp_message_to_addr(&addr, "fdai.local", "reports@example.com", None, None, &msg)
                .await
                .map_err(std::io::Error::other)?;
        assert!(queued_id.contains("MOCK-MSG-42"));

        let (commands, received_mime) = server_task
            .await
            .map_err(std::io::Error::other)?
            .map_err(std::io::Error::other)?;

        assert!(commands.iter().any(|c| c.starts_with("EHLO ")));
        assert!(commands
            .iter()
            .any(|c| c == "MAIL FROM:<reports@example.com>"));
        assert!(commands
            .iter()
            .any(|c| c == "RCPT TO:<ops-team@example.com>"));
        assert!(commands.iter().any(|c| c == "DATA"));

        let decoded_xlsx =
            extract_attachment_bytes(&received_mime, "fdai-security-report-7d-ko.xlsx")?;
        let decoded_pdf =
            extract_attachment_bytes(&received_mime, "fdai-security-report-7d-ko.pdf")?;
        assert_eq!(decoded_xlsx, expected_xlsx);
        assert_eq!(decoded_pdf, expected_pdf);

        Ok(())
    }

    fn extract_attachment_bytes(
        mime: &str,
        filename: &str,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let marker = format!("filename=\"{filename}\"");
        let pos = mime
            .find(&marker)
            .ok_or_else(|| std::io::Error::other(format!("missing attachment {filename}")))?;
        let after = &mime[pos + marker.len()..];
        let body_start = after
            .find("\r\n\r\n")
            .ok_or_else(|| std::io::Error::other("missing mime part body separator"))?;
        let body = &after[body_start + 4..];
        let body_end = body
            .find("\r\n--fdai-mixed-")
            .ok_or_else(|| std::io::Error::other("missing closing mime boundary"))?;
        let b64_clean: String = body[..body_end]
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let decoded = B64.decode(b64_clean)?;
        Ok(decoded)
    }
}
