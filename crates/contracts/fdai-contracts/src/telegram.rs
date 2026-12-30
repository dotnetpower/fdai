// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the Console and Core both know about sending to Telegram.
//!
//! The bot token is part of every address, so an address must never be logged or shown.

use crate::runtime_settings;
use serde_json::{json, Value};

pub const BOT_TOKEN_SETTING: &str = "FDAI_TELEGRAM_BOT_TOKEN";
pub const CHAT_ID_SETTING: &str = "FDAI_TELEGRAM_CHAT_ID";
pub const API_BASE: &str = "https://api.telegram.org/bot";

/// Telegram refuses a longer message. It counts UTF-16 units.
const MAX_MESSAGE_UNITS: usize = 4096;

/// The token that BotFather gives: the number of the bot, a colon, and the secret part.
#[must_use]
pub fn is_bot_token(raw: &str) -> bool {
    raw.split_once(':').is_some_and(|(bot, secret)| {
        (5..=16).contains(&bot.len())
            && bot.bytes().all(|b| b.is_ascii_digit())
            && (30..=64).contains(&secret.len())
            && secret.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

/// The number of a chat (negative for a group or channel) or the `@name` of a public channel.
#[must_use]
pub fn is_chat_id(raw: &str) -> bool {
    if let Some(name) = raw.strip_prefix('@') {
        return (4..=32).contains(&name.len())
            && name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    }
    let digits = raw.strip_prefix('-').unwrap_or(raw);
    (1..=19).contains(&digits.len())
        && !digits.starts_with('0')
        && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Address of a Bot API method, or `None` for text that is no bot token.
#[must_use]
pub fn method_url(token: &str, method: &str) -> Option<String> {
    let token = token.trim();
    is_bot_token(token).then(|| format!("{API_BASE}{token}/{method}"))
}

/// The address and the chat that alerts of this process go to, when both are set.
#[must_use]
pub fn alert_destination() -> Option<(String, String)> {
    destination(|name| runtime_settings::var(name).ok())
}

#[must_use]
pub fn destination(setting: impl Fn(&str) -> Option<String>) -> Option<(String, String)> {
    let url = method_url(&setting(BOT_TOKEN_SETTING)?, "sendMessage")?;
    let chat = setting(CHAT_ID_SETTING)?.trim().to_owned();
    is_chat_id(&chat).then_some((url, chat))
}

/// Body of `sendMessage`. The text is sent without a format, so a resource name cannot change how the
/// message reads. A text that is too long loses its middle, because the link stands at the end.
#[must_use]
pub fn message(chat_id: &str, text: &str) -> Value {
    json!({
        "chat_id": chat_id,
        "text": fit(text.trim()),
        "link_preview_options": { "is_disabled": true },
    })
}

fn fit(text: &str) -> String {
    let units = |s: &str| s.encode_utf16().count();
    if units(text) <= MAX_MESSAGE_UNITS {
        return text.to_owned();
    }
    let tail = text.rsplit("\n\n").next().filter(|t| units(t) <= MAX_MESSAGE_UNITS / 2).unwrap_or("");
    let mut room = MAX_MESSAGE_UNITS - units(tail) - 3;
    let mut head = String::new();
    for c in text.chars() {
        let Some(left) = room.checked_sub(c.len_utf16()) else { break };
        room = left;
        head.push(c);
    }
    format!("{head}…\n\n{tail}").trim_end().to_owned()
}

/// Why Telegram refused a call: a code for the delivery record and the sentence of Telegram. `None` when
/// the answer did not come from the Bot API, for example from a proxy.
#[must_use]
pub fn failure(status: u16, body: &str) -> Option<(String, String)> {
    let answer = serde_json::from_str::<Value>(body.trim()).ok()?;
    let detail: String = answer.get("description")?.as_str()?.chars().filter(|c| !c.is_control()).take(220).collect();
    let said = detail.to_ascii_lowercase();
    let code = match status {
        401 | 404 => "telegram_token_rejected".to_owned(),
        _ if answer.pointer("/parameters/migrate_to_chat_id").is_some() => "telegram_chat_moved".to_owned(),
        400 if said.contains("chat not found") => "telegram_chat_not_found".to_owned(),
        400 if said.contains("not enough rights") || said.contains("write forbidden") => "telegram_chat_forbidden".to_owned(),
        403 => "telegram_chat_forbidden".to_owned(),
        _ => format!("http_{status}"),
    };
    Some((code, detail))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn token() -> String {
        format!("123456789:{}", "A".repeat(35))
    }

    #[test]
    fn only_a_token_and_a_chat_in_the_shape_of_telegram_are_taken() {
        assert!(is_bot_token(&token()));
        for bad in ["", "123456789", ":AAAA", "123456789:short", "https://api.telegram.org/bot1", &format!("{}/../x", token())] {
            assert!(!is_bot_token(bad), "{bad}");
        }
        for good in ["42", "-1001234567890", "@ops_alerts"] {
            assert!(is_chat_id(good), "{good}");
        }
        for bad in ["", "-", "0", "ops", "@1ops", "@ab", "12 34", "--1", "t.me/ops"] {
            assert!(!is_chat_id(bad), "{bad}");
        }
    }

    #[test]
    fn alerts_need_both_the_token_and_the_chat() {
        let both = |name: &str| Some(if name == BOT_TOKEN_SETTING { token() } else { "-100123".into() });
        let (url, chat) = destination(both).expect("destination");
        assert!(url.starts_with("https://api.telegram.org/bot123456789:") && url.ends_with("/sendMessage"));
        assert_eq!(chat, "-100123");
        assert_eq!(destination(|name| (name == BOT_TOKEN_SETTING).then(token)), None);
        assert_eq!(destination(|name| (name == CHAT_ID_SETTING).then(|| "1".into())), None);
    }

    #[test]
    fn a_long_message_fits_and_keeps_its_link() {
        let link = "Open: https://console.example.com/operations/live?alert=1";
        let sent = message("1", &format!("{}\n\n{link}\n", "가😀".repeat(4000)));
        let text = sent["text"].as_str().expect("text");
        assert!(text.encode_utf16().count() <= MAX_MESSAGE_UNITS);
        assert!(text.ends_with(link));
        assert_eq!(message("1", " short ")["text"], "short");
        let one_block = message("1", &"a".repeat(9000));
        assert!(one_block["text"].as_str().expect("text").len() <= MAX_MESSAGE_UNITS);
    }

    #[test]
    fn a_refusal_names_what_to_change() {
        let code = |status, body: &str| failure(status, body).map(|(code, _)| code);
        let is = |code: &str| Some(code.to_owned());
        assert_eq!(code(401, r#"{"ok":false,"error_code":401,"description":"Unauthorized"}"#), is("telegram_token_rejected"));
        assert_eq!(code(400, r#"{"ok":false,"description":"Bad Request: chat not found"}"#), is("telegram_chat_not_found"));
        assert_eq!(code(403, r#"{"ok":false,"description":"Forbidden: bot was kicked from the group chat"}"#), is("telegram_chat_forbidden"));
        assert_eq!(
            code(400, r#"{"ok":false,"description":"Bad Request: group chat was upgraded","parameters":{"migrate_to_chat_id":-1001}}"#),
            is("telegram_chat_moved")
        );
        assert_eq!(code(429, r#"{"ok":false,"description":"Too Many Requests: retry after 5"}"#), is("http_429"));
        assert_eq!(code(403, "<html>blocked by proxy</html>"), None);
    }
}
