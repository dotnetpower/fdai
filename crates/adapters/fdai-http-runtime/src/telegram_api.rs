// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Calls to the Telegram Bot API, shared by the Console (setup) and the Operator (questions).
//!
//! The bot token is part of every address, so no address and no transport error reaches a log or an answer.

use crate::http_body_util::{BodyExt, Full, Limited};
use crate::hyper::{body::Bytes, Method, Request};
use fdai_contracts::telegram;
use serde_json::{json, Value};
use std::sync::OnceLock;
use tokio::time::{timeout, Duration};

/// A far away or busy network loses the first packet now and then. A short try that is repeated gets
/// through sooner than one long wait.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(1200);
const READ_TIMEOUT: Duration = Duration::from_secs(4);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_TRIES: usize = 5;
const MAX_BODY_BYTES: usize = 512 * 1024;

/// Why a call failed: a code for the screen and, when Telegram answered, its status and sentence.
#[derive(Debug, Clone)]
pub struct Refusal {
    pub http_status: Option<u16>,
    pub code: String,
    pub detail: String,
}

impl Refusal {
    #[must_use]
    pub fn new(code: &str) -> Self {
        Self { http_status: None, code: code.to_string(), detail: String::new() }
    }
}

type Client = crate::hyper_util::client::legacy::Client<crate::ServiceHttpConnector, Full<Bytes>>;

fn new_client() -> Client {
    crate::build_service_http_client(CONNECT_TIMEOUT, 2, Duration::from_secs(45))
}

/// Reads share one client, so that the next one does not have to connect again. A message gets a new
/// connection: on a kept one that broke, nobody could tell whether the message arrived.
fn client_for(reads: bool) -> Client {
    static READER: OnceLock<Client> = OnceLock::new();
    if reads { READER.get_or_init(new_client).clone() } else { new_client() }
}

/// Calls the Bot API and returns its `result`. A call that only reads is repeated when no answer comes. A
/// message is repeated only when the connection failed, because then Telegram cannot have it yet.
///
/// # Errors
/// The [`Refusal`] of the last try.
pub async fn call(token: &str, method: &str, body: &Value) -> Result<Value, Refusal> {
    run(token, method, body, READ_TIMEOUT, TOTAL_TIMEOUT).await
}

/// Waits up to `wait` for something new. Telegram answers at once when there is something. Telegram keeps
/// the list of kinds of the last request, so they are always named.
///
/// # Errors
/// The [`Refusal`] of the last try. `http_409` says that something else reads the messages of this bot.
pub async fn updates(token: &str, offset: i64, wait: Duration) -> Result<Value, Refusal> {
    let mut ask = json!({ "timeout": wait.as_secs(), "limit": 100, "allowed_updates": ["message", "channel_post", "my_chat_member", "callback_query"] });
    if offset > 0 {
        ask["offset"] = json!(offset);
    }
    run(token, "getUpdates", &ask, wait + READ_TIMEOUT, wait + TOTAL_TIMEOUT).await
}

async fn run(token: &str, method: &str, body: &Value, one: Duration, all: Duration) -> Result<Value, Refusal> {
    let url = telegram::method_url(token, method).ok_or_else(|| Refusal::new("telegram_token_missing"))?;
    let reads = method.starts_with("get") || method == "sendChatAction";
    let client = client_for(reads);
    let tries = async {
        let mut last = Refusal::new("telegram_unreachable");
        for _ in 0..MAX_TRIES {
            let once = exchange(&client, &url, body);
            let outcome = if reads {
                timeout(one, once).await.unwrap_or_else(|_| Err((true, Refusal::new("telegram_timeout"))))
            } else {
                once.await
            };
            match outcome {
                Ok(result) => return Ok(result),
                Err((unsent, refusal)) if unsent || (reads && refusal.http_status.is_none()) => last = refusal,
                Err((_, refusal)) => return Err(refusal),
            }
        }
        Err(last)
    };
    timeout(all, tries).await.unwrap_or_else(|_| Err(Refusal::new("telegram_timeout")))
}

/// One request. The flag of an error says that nothing reached Telegram, so it can be sent again.
async fn exchange(client: &Client, url: &str, body: &Value) -> Result<Value, (bool, Refusal)> {
    let request = Request::builder()
        .method(Method::POST)
        .uri(url)
        .header("content-type", "application/json; charset=utf-8")
        .header("user-agent", "fdai/1.0")
        .body(Full::new(Bytes::from(body.to_string())))
        .map_err(|_| (false, Refusal::new("telegram_unreachable")))?;
    // The text of a transport error may hold the address, so it is dropped.
    let answer = client.request(request).await.map_err(|e| (e.is_connect(), Refusal::new("telegram_unreachable")))?;
    let status = answer.status();
    let unreadable = || (false, Refusal::new("telegram_unreadable"));
    let bytes = Limited::new(answer.into_body(), MAX_BODY_BYTES).collect().await.map_err(|_| unreadable())?.to_bytes();
    let text = String::from_utf8_lossy(&bytes);
    if !status.is_success() {
        let (code, detail) = telegram::failure(status.as_u16(), &text)
            .unwrap_or_else(|| (format!("http_{}", status.as_u16()), String::new()));
        return Err((false, Refusal { http_status: Some(status.as_u16()), code, detail }));
    }
    serde_json::from_str::<Value>(&text)
        .ok()
        .filter(|v| v["ok"] == true)
        .map(|mut v| v["result"].take())
        .ok_or_else(unreadable)
}

/// The number of the bot, the part of the token that is no secret.
#[must_use]
pub fn bot_number(token: &str) -> &str {
    token.split(':').next().unwrap_or_default()
}

/// The name that people see in Telegram, for example `fdai_alert_bot`. It becomes part of a link.
#[must_use]
pub fn bot_name(bot: &Value) -> Option<String> {
    let name = bot["username"].as_str()?;
    ((4..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).then(|| name.to_string())
}

/// The code of a link such as `t.me/bot?start=<code>`. It arrives when somebody opens the link and presses
/// Start, so it proves that the chat belongs to the person who has the link.
#[must_use]
pub fn start_code(text: &str) -> Option<&str> {
    let mut words = text.split_whitespace();
    let command = words.next()?;
    (command == "/start" || command.starts_with("/start@")).then(|| words.next()).flatten().filter(|code| {
        code.len() <= 64 && code.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

/// The chats that wrote to the bot or that it was added to, the latest one first.
#[must_use]
pub fn chats_of(updates: &Value) -> Vec<Value> {
    let mut chats: Vec<Value> = Vec::new();
    for update in updates.as_array().into_iter().flatten().rev() {
        let Some((kind, event)) = ["message", "channel_post", "my_chat_member", "edited_message", "edited_channel_post"]
            .into_iter()
            .find_map(|kind| Some((kind, update.get(kind)?)))
        else {
            continue;
        };
        let chat = &event["chat"];
        let Some(id) = chat["id"].as_i64().map(|id| id.to_string()) else { continue };
        let code = event["text"].as_str().and_then(start_code);
        if let Some(known) = chats.iter_mut().find(|known| known["id"] == id.as_str()) {
            if known["code"].is_null() {
                known["code"] = json!(code);
            }
            continue;
        }
        let left = kind == "my_chat_member"
            && matches!(event.pointer("/new_chat_member/status").and_then(Value::as_str), Some("left" | "kicked"));
        let person = ["first_name", "last_name"].iter().filter_map(|k| chat[*k].as_str()).collect::<Vec<_>>().join(" ");
        let name = chat["title"].as_str().map_or(person, ToString::to_string);
        chats.push(json!({ "id": id, "name": clean_name(&name), "kind": chat["type"], "code": code, "left": left }));
    }
    chats
}

#[must_use]
pub fn clean_name(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_control()).take(128).collect::<String>().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chats_are_offered_once_with_the_code_of_the_link_that_opened_them() {
        let updates = json!([
            { "message": { "text": "/start Ab12", "chat": { "id": 7, "type": "private", "first_name": "Kim", "last_name": "Ops" } } },
            { "my_chat_member": { "chat": { "id": -1001, "type": "supergroup", "title": "On call\n" }, "new_chat_member": { "status": "member" } } },
            { "my_chat_member": { "chat": { "id": -1002, "type": "group", "title": "Old" }, "new_chat_member": { "status": "member" } } },
            { "my_chat_member": { "chat": { "id": -1002, "type": "group", "title": "Old" }, "new_chat_member": { "status": "kicked" } } },
            { "message": { "text": "hello", "chat": { "id": 7, "type": "private", "first_name": "Kim", "last_name": "Ops" } } },
            { "poll": {} }
        ]);
        let chats = chats_of(&updates);
        let seen: Vec<_> = chats.iter().map(|c| (c["id"].as_str(), c["name"].as_str(), c["code"].as_str(), c["left"] == true)).collect();
        assert_eq!(seen, [
            (Some("7"), Some("Kim Ops"), Some("Ab12"), false),
            (Some("-1002"), Some("Old"), None, true),
            (Some("-1001"), Some("On call"), None, false),
        ]);
        assert!(chats_of(&json!(null)).is_empty());
    }

    #[test]
    fn only_the_code_of_a_start_link_is_taken() {
        assert_eq!(start_code("/start@ops_bot aB-_9"), Some("aB-_9"));
        for none in ["", "/start", "start x", "/started x", "/start a/b", "hello /start x"] {
            assert_eq!(start_code(none), None, "{none}");
        }
    }

    #[test]
    fn a_bot_name_is_only_taken_when_it_is_safe_in_a_link() {
        assert_eq!(bot_name(&json!({ "username": "ops_bot" })).as_deref(), Some("ops_bot"));
        for bad in [json!({}), json!({ "username": "a/b?c" }), json!({ "username": "" })] {
            assert!(bot_name(&bad).is_none(), "{bad}");
        }
    }
}
