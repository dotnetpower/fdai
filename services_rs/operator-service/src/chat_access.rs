// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether a person of a chat channel may still use FDAI.
//!
//! A chat has no sign-in. Slack people are mapped to FDAI people, and a Telegram chat belongs to the person who
//! connected it. When an Owner removed the access of that person, or lowered the role, it counts here as well.

use crate::chat_alerts::rows;
use fdai_http_runtime::access_limits::chat_allows;
use fdai_http_runtime::serde_json::{self, Value};
use fdai_http_runtime::OperatorRole;

/// Why a Slack person gets no answer or cannot press a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Denied {
    /// Nobody told FDAI who this is.
    Unmapped,
    /// An Owner removed the access, or the saved role allows less.
    Role,
}

impl Denied {
    pub(crate) const fn decision(self) -> &'static str {
        match self {
            Self::Unmapped => "denied_unmapped_principal",
            Self::Role => "denied_saved_role",
        }
    }

    pub(crate) const fn error(self) -> &'static str {
        match self {
            Self::Unmapped => "unmapped_slack_principal",
            Self::Role => "saved_role_too_low",
        }
    }

    pub(crate) const fn reply(self) -> &'static str {
        match self {
            Self::Unmapped => "FDAI에 연결되지 않은 Slack 계정이라 답변할 수 없습니다. 관리자에게 `FDAI_SLACK_PRINCIPAL_MAP_JSON` 등록을 요청하세요.",
            Self::Role => "FDAI에서 회수되었거나 낮아진 역할로는 할 수 없습니다. 필요하면 FDAI 소유자에게 요청하세요.",
        }
    }
}

/// Whether the mapped FDAI person may do what needs `needed`.
pub(crate) fn check(principal: Option<&String>, needed: OperatorRole) -> Result<&String, Denied> {
    let principal = principal.ok_or(Denied::Unmapped)?;
    if chat_allows(&[principal], needed) { Ok(principal) } else { Err(Denied::Role) }
}

/// The names of the person who connected this Telegram chat. Chats of an older version have none.
fn connected_by(record: &Value, chat: &str) -> Vec<String> {
    let by = &record["telegram_connected_by"];
    if by["chat_id"].as_str() != Some(chat) {
        return Vec::new();
    }
    let names = by["names"].as_array().into_iter().flatten();
    names.filter_map(Value::as_str).filter(|name| !name.is_empty()).map(str::to_string).collect()
}

/// Whether the person who connected this Telegram chat may still ask. `None` when the database did not say.
pub(crate) async fn telegram_may_ask(chat: &str) -> Option<bool> {
    if !crate::chat_alerts::has_database() {
        return Some(true);
    }
    let found = rows("SELECT value::text FROM state_kv WHERE key = 'settings:integrations:a1-bidirectional:v1'").await?;
    let record = found.first().and_then(|row| serde_json::from_str::<Value>(row.first()?.as_deref()?).ok()).unwrap_or_default();
    let names = connected_by(&record, chat);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    Some(names.is_empty() || chat_allows(&names, OperatorRole::Reader))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    #[test]
    fn the_person_belongs_to_the_chat_that_was_connected() {
        let record = json!({"telegram_connected_by": {"chat_id": "42", "names": ["id-1", "kim@example.com", ""]}});
        assert_eq!(connected_by(&record, "42"), ["id-1", "kim@example.com"]);
        assert!(connected_by(&record, "43").is_empty(), "the chat was changed on another screen");
        assert!(connected_by(&json!({}), "42").is_empty());
    }

    #[test]
    fn a_stranger_is_told_apart_from_a_removed_person() {
        assert_eq!(check(None, OperatorRole::Reader), Err(Denied::Unmapped));
        let person = String::from("id-1");
        assert_eq!(check(Some(&person), OperatorRole::Contributor), Ok(&person));
    }
}
