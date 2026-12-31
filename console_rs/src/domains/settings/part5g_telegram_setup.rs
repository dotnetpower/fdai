// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part5g_telegram_setup`: connecting a Telegram chat.
//!
//! A person creates a bot with BotFather, saves its token here, and picks the chat that gets the alerts.
//! The Operator reads what people write to the bot (`telegram_gateway`), so it also knows the chats that are
//! offered here. The Console only asks Telegram itself when no Operator answers.

#[allow(unused_imports)]
use super::*;

use super::part5c_teams_setup::lookup_teams_env_var;
use fdai_contracts::telegram::{self, BOT_TOKEN_SETTING, CHAT_ID_SETTING};
use fdai_http_runtime::telegram_api::{self, bot_name, bot_number, call, clean_name, Refusal};

const PANEL: &str = "settings-integrations";
const CHAT_NAME_KEY: &str = "telegram_chat_name";
const CHAT_NAME_OF_KEY: &str = "telegram_chat_name_of";
const BOT_NAME_KEY: &str = "telegram_bot_name";
const BOT_NAME_OF_KEY: &str = "telegram_bot_name_of";

fn saved_token(root: Option<&Path>) -> Option<String> {
    lookup_teams_env_var(root, BOT_TOKEN_SETTING).filter(|t| telegram::is_bot_token(t))
}

fn saved_chat(root: Option<&Path>) -> Option<String> {
    lookup_teams_env_var(root, CHAT_ID_SETTING).filter(|c| telegram::is_chat_id(c))
}

/// Only the number of the bot, which is no secret.
fn mask_token(token: &str) -> String {
    format!("{}:****", bot_number(token))
}

#[must_use]
pub(super) fn build_telegram_summary(saved_kv: Option<&Value>, root: Option<&Path>) -> Value {
    let (token, chat) = (saved_token(root), saved_chat(root));
    let saved = |key: &str| saved_kv.and_then(|v| v.get(key)).and_then(Value::as_str);
    // A name belongs to the chat it was saved with. The ID can also change on the environment screen.
    let name = saved(CHAT_NAME_KEY).filter(|_| chat.is_some() && saved(CHAT_NAME_OF_KEY) == chat.as_deref());
    let bot = saved(BOT_NAME_KEY).filter(|_| token.is_some() && saved(BOT_NAME_OF_KEY) == token.as_deref().map(bot_number));
    json!({
        "ready": token.is_some() && chat.is_some(),
        "bot_user_name": bot,
        "two_way_available": chat.as_deref().is_some_and(is_private),
        "bot_token_configured": token.is_some(),
        "bot_token_masked": token.as_deref().map(mask_token),
        "chat_id": chat,
        "chat_name": name,
        // Outside Azure, Core sends no alert from a value that was saved on a screen.
        "alerts_enabled": telegram::alert_destination().is_some(),
        "secrets_exposed": false
    })
}

fn refused(status: StatusCode, code: &str, message: &str) -> Response {
    settings_json_response(
        status,
        json!({ "ok": false, "error": code, "error_code": code, "message": message, "secrets_exposed": false }),
    )
}

fn refusal_response(refusal: &Refusal, bot_user_name: Option<&str>) -> Response {
    let status = if refusal.code == "telegram_timeout" { StatusCode::GATEWAY_TIMEOUT } else { StatusCode::BAD_GATEWAY };
    settings_json_response(
        status,
        json!({
            "ok": false,
            "error": refusal.code,
            "error_code": refusal.code,
            "http_status": refusal.http_status,
            "bot_user_name": bot_user_name,
            "message": if refusal.detail.is_empty() { &refusal.code } else { &refusal.detail },
            "secrets_exposed": false
        }),
    )
}

/// Adds what only the Operator knows: whether somebody reads the questions right now.
pub(super) async fn enrich_telegram_live(summary: &mut Value, state: &AppState, headers: &HeaderMap) {
    let Some(tg) = summary.get_mut("telegram").and_then(Value::as_object_mut) else { return };
    if tg.get("ready") != Some(&json!(true)) {
        return;
    }
    let found = state.upstream.get_json("/runtime/integrations/telegram/status", extract_auth(headers)).await;
    let answer = found.payload.filter(|_| found.reachable && found.status == 200).unwrap_or(Value::Null);
    let private = tg.get("chat_id").and_then(Value::as_str).is_some_and(is_private);
    let questions = match &answer {
        _ if !private => "group",
        Value::Null => "operator_offline",
        a if a["receiving"] == true => "on",
        a if a["problem"].is_null() => "starting",
        _ => "stopped",
    };
    tg.insert("questions".into(), json!(questions));
    tg.insert("questions_problem".into(), answer["problem"].clone());
    if tg.get("bot_user_name").is_none_or(Value::is_null) {
        tg.insert("bot_user_name".into(), answer["bot_user_name"].clone());
    }
}

/// Telegram gives people positive numbers and groups and channels negative ones.
fn is_private(chat: &str) -> bool {
    chat.bytes().all(|b| b.is_ascii_digit())
}

async fn channel_record(state: &AppState) -> Result<Option<Value>, Box<Response>> {
    if !state.db.is_configured() {
        return Ok(None);
    }
    repos::settings::fetch_kv_exact(&state.db, A1_BIDIRECTIONAL_KV_KEY)
        .await
        .map(|found| found.map(|(value, _)| value))
        .map_err(|_| Box::new(refused(StatusCode::BAD_GATEWAY, "settings_read_failed", "The saved settings could not be read.")))
}

#[derive(Debug, Deserialize)]
pub(super) struct TelegramConfigRequest {
    pub(super) bot_token: Option<String>,
    pub(super) chat_id: Option<String>,
    pub(super) chat_name: Option<String>,
}

pub(super) async fn api_settings_a1_telegram_config_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TelegramConfigRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response(PANEL, status, code),
    };
    if !state.db.settings_mutations_allowed() {
        return refused(StatusCode::FORBIDDEN, "settings_writes_disabled", "Settings cannot be changed in this Console.");
    }
    super::part5f_alert_mail::remember_console_address(&state, &headers, &actor).await;
    let given = |value: &Option<String>| value.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(ToString::to_string);
    let (token, chat) = (given(&req.bot_token), given(&req.chat_id));
    if token.is_none() && chat.is_none() {
        return refused(StatusCode::BAD_REQUEST, "telegram_nothing_to_save", "Enter a bot token or choose a chat.");
    }
    if token.as_deref().is_some_and(|t| !telegram::is_bot_token(t)) {
        return refused(StatusCode::BAD_REQUEST, "telegram_token_invalid", "A bot token looks like 123456789:AA...");
    }
    if chat.as_deref().is_some_and(|c| !telegram::is_chat_id(c)) {
        return refused(StatusCode::BAD_REQUEST, "telegram_chat_invalid", "A chat ID looks like -1001234567890 or @channelname.");
    }
    let mut record = match channel_record(&state).await {
        Ok(record) => record.and_then(|v| v.as_object().cloned()).unwrap_or_default(),
        Err(response) => return *response,
    };

    // A wrong token is told at once. When Telegram cannot be reached, the token is saved all the same.
    let bot = match &token {
        Some(token) => match call(token, "getMe", &json!({})).await {
            Ok(bot) => bot_name(&bot),
            Err(refusal) if refusal.code == "telegram_token_rejected" => return refusal_response(&refusal, None),
            Err(_) => None,
        },
        None => None,
    };

    let idem = extract_idempotency_key(&headers, "settings-a1-telegram-config");
    let changes: Vec<(&str, &str)> = [(BOT_TOKEN_SETTING, token.as_deref()), (CHAT_ID_SETTING, chat.as_deref())]
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .collect();
    for (name, value) in &changes {
        if let Err(response) = save_environment_setting(&state, name, Some(value), &actor, &idem).await {
            return *response;
        }
    }
    // This file is for the Console on a developer's computer. Core does not read it, so a token that is
    // saved for a test does not start real alerts there.
    if !fdai_contracts::runtime_settings::is_deployed_venue()
        && upsert_local_channel_edge_env_vars(&state.workspace_root, &changes).is_err()
    {
        return refused(StatusCode::INTERNAL_SERVER_ERROR, "telegram_env_write_failed", "The local settings file could not be written.");
    }
    if let Some(token) = &token {
        record.insert(BOT_NAME_KEY.to_string(), json!(bot));
        record.insert(BOT_NAME_OF_KEY.to_string(), json!(bot_number(token)));
    }
    if let Some(chat) = &chat {
        let name = req.chat_name.as_deref().map(clean_name).filter(|n| !n.is_empty());
        record.insert(CHAT_NAME_KEY.to_string(), json!(name));
        record.insert(CHAT_NAME_OF_KEY.to_string(), json!(chat));
        let person = crate::access_gate::signed_in_person(&state, &headers).await;
        super::part3e_channel_access::remember_telegram_owner(&mut record, chat, [&person.subject_id, &person.username]);
    }
    if state.db.is_configured() {
        record.insert("secrets_exposed".to_string(), json!(false));
        record.insert("execution_authority".to_string(), json!(false));
        let saved = state
            .db
            .execute_audited_kv_mutation(
                A1_BIDIRECTIONAL_KV_KEY,
                &Value::Object(record.clone()).to_string(),
                &actor,
                "settings.integrations.a1_channel.telegram_config",
                &format!("{idem}-name"),
            )
            .await;
        if let Err(code) = saved {
            return settings_persistence_failure(PANEL, &code);
        }
    }

    let record = Value::Object(record);
    let root = Some(state.workspace_root.as_path());
    let mut summary = build_a1_bidirectional_summary(&headers, Some(&record), root);
    enrich_a1_bidirectional_live(&mut summary, &state, &headers, root).await;
    settings_json_response(
        StatusCode::OK,
        json!({ "ok": true, "persisted": true, "secrets_exposed": false, "a1_bidirectional": summary }),
    )
}

/// Lists the chats that the bot can write to. Telegram only knows chats of the last day.
pub(super) async fn api_settings_a1_telegram_chats_post(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
        return settings_auth_error_response(PANEL, status, code);
    }
    let Some(token) = saved_token(Some(state.workspace_root.as_path())) else {
        return refused(StatusCode::BAD_REQUEST, "telegram_token_missing", "Save the bot token first.");
    };
    let saved = match channel_record(&state).await {
        Ok(record) => record,
        Err(response) => return *response,
    };
    let known = build_telegram_summary(saved.as_ref(), Some(state.workspace_root.as_path()))["bot_user_name"].as_str().map(ToString::to_string);
    let listed = |name: Option<String>, mut chats: Vec<Value>| {
        chats.retain(|chat| chat["left"] == false);
        settings_json_response(StatusCode::OK, json!({ "ok": true, "bot_user_name": name, "chats": chats, "secrets_exposed": false }))
    };

    // Telegram refuses two readers of one bot, so the Operator is asked first.
    let found = state.upstream.get_json("/runtime/integrations/telegram/chats", extract_auth(&headers)).await;
    if let Some(seen) = found.payload.filter(|_| found.reachable && found.status == 200) {
        let name = seen["bot_user_name"].as_str().map(ToString::to_string).or(known);
        if seen["bot_number"].as_str() != Some(bot_number(&token)) {
            return listed(name.filter(|_| seen["bot_number"].is_null()), Vec::new()); // it picks up a new token within seconds
        }
        return match seen["problem"].as_str() {
            Some(code) => refusal_response(&Refusal::new(code), name.as_deref()),
            None => listed(name, seen["chats"].as_array().cloned().unwrap_or_default()),
        };
    }

    let name = async {
        match known {
            Some(name) => Some(name),
            None => call(&token, "getMe", &json!({})).await.ok().and_then(|bot| bot_name(&bot)),
        }
    };
    static ONE_READER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let updates = async {
        let _turn = ONE_READER.lock().await;
        telegram_api::updates(&token, 0, Duration::ZERO).await
    };
    match tokio::join!(name, updates) {
        (name, Ok(updates)) => listed(name, telegram_api::chats_of(&updates)),
        // The name still helps: with it people can open the bot in the meantime.
        (name, Err(refusal)) => refusal_response(&refusal, name.as_deref()),
    }
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TelegramTestRequest {
    /// The first message after a chat was connected.
    #[serde(default)]
    pub(super) welcome: bool,
}

/// Sends a real message to the saved chat and records it with the other sent alerts.
pub(super) async fn api_settings_a1_telegram_send_test_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TelegramTestRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response(PANEL, status, code),
    };
    let root = Some(state.workspace_root.as_path());
    let (Some(token), Some(chat)) = (saved_token(root), saved_chat(root)) else {
        return refused(StatusCode::BAD_REQUEST, "telegram_not_configured", "Save the bot token and choose a chat first.");
    };
    let (method, body, simpler) = if req.welcome {
        let text = test_text(is_private(&chat), telegram::alert_destination().is_some());
        ("sendMessage", telegram::message(&chat, &text), Vec::new())
    } else {
        let saved = repos::settings::fetch_kv_exact(&state.db, "settings:integrations:v1").await.ok().flatten().map(|(value, _)| value);
        example_alert(saved.as_ref(), &chat)
    };
    let started = std::time::Instant::now();
    let mut sent = call(&token, method, &body).await;
    for body in &simpler {
        if !matches!(&sent, Err(why) if why.code == "http_400") {
            break;
        }
        sent = call(&token, "sendMessage", body).await;
    }
    record_test(&state, &actor, sent.as_ref().err(), started.elapsed().as_millis() as u64).await;
    match sent {
        Ok(_) => settings_json_response(StatusCode::OK, json!({ "ok": true, "secrets_exposed": false })),
        Err(refusal) => refusal_response(&refusal, None),
    }
}

/// An example that looks like a real alert, with the links that real ones get.
pub(super) fn example_chat_alert(saved: Option<&Value>) -> fdai_adapter_cloud::alert_mail::chat::ChatAlert {
    use fdai_adapter_cloud::alert_mail::{chat as look, MailLang};
    let setting = |name: &str| fdai_contracts::runtime_settings::var(name).unwrap_or_default();
    let text = |key: &str| saved.and_then(|v| v[key].as_str()).unwrap_or_default();
    let lang = MailLang::parse(text("email_lang"));
    // The same address that Core puts in front of the links of real alerts.
    let console_url = super::part5f_alert_mail::link_base(saved.unwrap_or(&Value::Null)).map(|base| format!("{base}/settings/integrations")).unwrap_or_default();
    let (title, body) = if lang == MailLang::Ko {
        ("테스트 알림입니다", "실제 문제가 아닙니다. 앞으로 오는 알림이 이런 모양으로 표시됩니다.")
    } else {
        ("This is a test alert", "Nothing is wrong. Alerts will look like this from now on.")
    };
    let example = look::SignalText { lang, source: "settings", severity: "resolved", title, body, console_url: &console_url, ..Default::default() };
    let reach = look::Reach::of(&setting(look::REACH_SETTING), &std::env::var("FDAI_NETWORK_MODE").unwrap_or_default(), &console_url);
    look::ChatAlert::of_signal(&example, None, reach)
}

/// The same example in the format of the connected Telegram chat.
fn example_alert(saved: Option<&Value>, chat: &str) -> (&'static str, Value, Vec<Value>) {
    use fdai_adapter_cloud::alert_mail::chat as look;
    let choice = fdai_contracts::runtime_settings::var(look::TELEGRAM_STYLE_SETTING).unwrap_or_default();
    let style = look::TelegramStyle::of(&choice, chat);
    let (method, mut body) = look::telegram_message(&example_chat_alert(saved), chat, style);
    let simpler = body.as_object_mut().and_then(|b| b.remove(look::FALLBACKS)).and_then(|rest| rest.as_array().cloned());
    (method, body, simpler.unwrap_or_default())
}

fn test_text(private: bool, alerts: bool) -> String {
    let (ko, en) = if alerts {
        ("FDAI와 연결됐습니다. 심각과 높음 등급의 알림이 이 채팅으로 옵니다.", "Connected to FDAI. Critical and high alerts arrive in this chat.")
    } else {
        ("FDAI와 연결됐습니다.", "Connected to FDAI.")
    };
    let (ask_ko, ask_en) = if private {
        ("\n궁금한 점을 여기에 그대로 물어보세요. 예: 지금 심각한 알림이 몇 건이야?", "\nAsk your questions right here. Example: How many critical alerts are open?")
    } else {
        ("", "")
    };
    format!("{ko}{ask_ko}\n\n{en}{ask_en}")
}

async fn record_test(state: &AppState, actor: &str, refusal: Option<&Refusal>, latency_ms: u64) {
    if !state.db.is_configured() || !state.db.mutations_allowed() {
        return;
    }
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let now = fdai_http_runtime::format_utc_rfc3339_now();
    let id = format!("dlv-telegram-test-{at}");
    let delivery = json!({
        "delivery_id": id,
        "channel_kind": "telegram",
        "state": if refusal.is_none() { "delivered" } else { "failed" },
        "attempt_count": 1,
        "scope_ref": "settings:integrations:test",
        "conversation_id": "test:telegram",
        "http_status": refusal.map_or(Some(200), |r| r.http_status),
        "last_error_code": refusal.map_or("", |r| r.code.as_str()),
        "error_detail": refusal.map_or("", |r| r.detail.as_str()),
        "latency_ms": latency_ms,
        "duplicate_risk": false,
        "created_at": now,
        "terminal_at": now,
        "execution_authority": false,
        "secrets_exposed": false
    });
    let breaker = json!({
        "adapter_id": "adapter:telegram-primary",
        "channel_kind": "telegram",
        "mode": if refusal.is_none() { "closed" } else { "open" },
        "reason": refusal.map_or("healthy", |r| r.code.as_str()),
        "updated_at": now,
        "execution_authority": false,
        "secrets_exposed": false
    });
    for (key, value, act) in [
        (format!("runtime:alert-delivery:{id}"), delivery, "settings.integrations.telegram_test_delivery"),
        ("runtime:alert-channel-breaker:telegram".to_string(), breaker, "settings.integrations.telegram_breaker_update"),
    ] {
        if let Err(code) = state.db.execute_audited_kv_mutation(&key, &value.to_string(), actor, act, &format!("{act}:{at}")).await {
            eprintln!("[telegram-setup] stage=test_record code={code}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_message_promises_only_what_this_chat_gets() {
        let group = test_text(false, true);
        assert!(group.contains("심각과 높음") && !group.contains("물어보세요"));
        let local = test_text(true, false);
        assert!(!local.contains("심각과 높음") && local.contains("물어보세요"));
        assert!(is_private("42") && !is_private("-1001") && !is_private("@ops_alerts"));
    }

    #[test]
    fn the_test_message_looks_like_an_alert_and_says_that_it_is_a_test() {
        let saved = json!({ "email_lang": "ko", "console_origin": "https://console.example.com" });
        let (method, body, simpler) = example_alert(Some(&saved), "42");
        assert_eq!((method, simpler.len()), ("sendRichMessage", 2));
        assert!(body.to_string().contains("테스트 알림") && !body.to_string().contains("_fallbacks"), "{body}");
        assert_eq!(example_alert(None, "-1001").0, "sendMessage");
    }

    #[test]
    fn the_summary_needs_both_values_and_never_shows_the_secret() -> Result<(), String> {
        let root = std::env::temp_dir().join(format!("fdai-telegram-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let secret = "S".repeat(35);
        let token = format!("123456789:{secret}");
        let save = |changes: &[(&str, &str)]| upsert_local_channel_edge_env_vars(&root, changes);
        save(&[(BOT_TOKEN_SETTING, &token)])?;
        let half = build_telegram_summary(None, Some(&root));
        assert_eq!((&half["ready"], &half["bot_token_configured"]), (&json!(false), &json!(true)));

        save(&[(CHAT_ID_SETTING, "-1001")])?;
        let record = json!({ CHAT_NAME_KEY: "On call", CHAT_NAME_OF_KEY: "-1001", BOT_NAME_KEY: "ops_bot", BOT_NAME_OF_KEY: "123456789" });
        let ready = build_telegram_summary(Some(&record), Some(&root));
        assert_eq!(ready["bot_user_name"], "ops_bot");
        assert_eq!((&ready["ready"], &ready["chat_name"]), (&json!(true), &json!("On call")));
        assert_eq!(ready["bot_token_masked"], "123456789:****");
        assert!(!ready.to_string().contains(&secret));

        save(&[(CHAT_ID_SETTING, "-1002"), (BOT_TOKEN_SETTING, &format!("987654321:{secret}"))])?;
        let other = build_telegram_summary(Some(&record), Some(&root));
        assert_eq!((&other["chat_name"], &other["bot_user_name"]), (&Value::Null, &Value::Null));
        let _ = std::fs::remove_dir_all(&root);
        Ok(())
    }
}
