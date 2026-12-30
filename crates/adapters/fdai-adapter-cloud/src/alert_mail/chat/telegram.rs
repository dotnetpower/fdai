// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Telegram: a rich message with a table, or the basic format for apps that do not show rich messages.

use super::group::Items;
use super::{ChatAlert, Reach, MAX_ITEM_TEXT};
use fdai_contracts::telegram;
use serde_json::{json, Value};

/// The start of the button data that asks for the details of a stored alert.
pub const DETAIL_PREFIX: &str = "detail:";
/// Under this key a body carries what to send when Telegram refuses it. It never leaves FDAI.
pub const FALLBACKS: &str = "_fallbacks";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TelegramStyle {
    Rich,
    Basic,
}

impl TelegramStyle {
    /// An old app shows a rich message as "not supported" and Telegram reports no error. In a private chat
    /// one person sees and can change that. A group has many apps, so it gets the basic format.
    #[must_use]
    pub fn of(choice: &str, chat: &str) -> Self {
        match choice.trim() {
            "rich" => Self::Rich,
            "basic" => Self::Basic,
            _ if is_private(chat) => Self::Rich,
            _ => Self::Basic,
        }
    }
}

/// The number of a person's chat has no sign and no name.
fn is_private(chat: &str) -> bool {
    !chat.is_empty() && chat.bytes().all(|b| b.is_ascii_digit())
}

fn esc(raw: &str) -> String {
    raw.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn list(rows: &[(&'static str, String)], mark: &str) -> String {
    rows.iter().map(|(label, value)| format!("<{mark}>{label}</{mark}> {}", esc(value))).collect::<Vec<_>>().join("\n")
}

fn details(alert: &ChatAlert) -> String {
    let points = alert.points.iter().map(|point| format!("• {}", esc(point))).collect::<Vec<_>>().join("\n");
    let todo = format!("<b>{}</b>\n{}", alert.todo_label(), esc(&alert.todo));
    if points.is_empty() { todo } else { format!("{todo}\n\n<b>{}</b>\n{points}", alert.points_label()) }
}

/// The reply to "show details", in the basic format that every app shows.
#[must_use]
pub fn telegram_detail(alert: &ChatAlert) -> String {
    format!("<b>{}</b>\n\n{}", esc(&alert.title), details(alert))
}

/// The method and the body for one alert.
#[must_use]
pub fn telegram_message(alert: &ChatAlert, chat: &str, style: TelegramStyle) -> (&'static str, Value) {
    // Only the connected person can ask back. A group gets the details with the message.
    let ask = alert.stored_id.as_ref().filter(|id| alert.brings_details() && is_private(chat) && DETAIL_PREFIX.len() + id.len() <= 64);
    let folded = alert.brings_details() && ask.is_none();
    let mut buttons = Vec::new();
    if let Some(id) = ask {
        let label = alert.lang.pick("여기서 자세히 보기", "Show details here");
        buttons.push(json!([{ "text": label, "callback_data": format!("{DETAIL_PREFIX}{id}"), "style": "primary" }]));
    }
    if let Some(url) = &alert.link {
        let mut button = json!({ "text": alert.button(), "url": url });
        if alert.reach == Reach::Anywhere {
            button["style"] = json!("primary");
        }
        buttons.push(json!([button]));
    }

    let last = telegram::message(chat, &alert.plain());
    let mut basic = telegram::message(chat, &basic_text(alert, folded));
    basic["parse_mode"] = json!("HTML");
    if !buttons.is_empty() {
        basic["reply_markup"] = json!({ "inline_keyboard": buttons });
    }
    if style == TelegramStyle::Basic {
        basic[FALLBACKS] = json!([last]);
        return ("sendMessage", basic);
    }
    let mut rich = json!({
        "chat_id": chat,
        "rich_message": { "html": rich_html(alert, folded), "skip_entity_detection": true },
        FALLBACKS: [basic.clone(), last],
    });
    if let Some(markup) = basic.get("reply_markup") {
        rich["reply_markup"] = markup.clone();
    }
    ("sendRichMessage", rich)
}

fn basic_text(alert: &ChatAlert, folded: bool) -> String {
    let mut parts = vec![format!("<b>{}\n{}</b>", alert.heading(), esc(&alert.title))];
    if !alert.lead.is_empty() {
        parts.push(esc(&alert.lead));
    }
    if !alert.facts.is_empty() {
        parts.push(list(&alert.facts, "b"));
    }
    if let Some(items) = alert.items.as_ref().map(|items| items.fit(MAX_ITEM_TEXT, 3)) {
        let lines = |rows: &[Vec<String>]| rows.iter().map(|row| format!("• {}", esc(&Items::line(row)))).collect::<Vec<_>>().join("\n");
        let (first, rest) = items.split();
        parts.push(lines(first));
        if !rest.is_empty() {
            parts.push(format!("<blockquote expandable><b>{}</b>\n{}</blockquote>", items.rest_label(alert.lang), lines(rest)));
        }
        parts.extend(items.more_text(alert.lang).map(|more| format!("<i>{more}</i>")));
    }
    if folded {
        parts.push(format!("<blockquote expandable>{}</blockquote>", details(alert)));
    }
    if !alert.trace.is_empty() {
        parts.push(format!("<blockquote expandable><b>{}</b>\n{}</blockquote>", alert.trace_label(), list(&alert.trace, "i")));
    }
    if let Some(note) = alert.note() {
        parts.push(format!("<i>{note}</i>"));
    }
    parts.join("\n\n")
}

fn rich_html(alert: &ChatAlert, folded: bool) -> String {
    let lines = |text: &str| text.replace('\n', "<br>");
    let mut out = format!("<p>{}</p><h3>{}</h3>", alert.heading(), esc(&alert.title));
    if !alert.lead.is_empty() {
        out.push_str(&format!("<p>{}</p>", esc(&alert.lead)));
    }
    if !alert.facts.is_empty() {
        let rows: String = alert.facts.iter().map(|(label, value)| format!("<tr><td><b>{label}</b></td><td>{}</td></tr>", esc(value))).collect();
        out.push_str(&format!("<table bordered compact>{rows}</table>"));
    }
    // 32,768 characters and 500 rows and blocks fit into one message.
    if let Some(items) = alert.items.as_ref().map(|items| items.fit(12_000, 9)) {
        let td = |cell: &String| match cell.split_once('\n') {
            Some((name, below)) => format!("<td>{}<br><i>{}</i></td>", esc(name), esc(below)),
            None => format!("<td>{}</td>", esc(cell)),
        };
        let table = |rows: &[Vec<String>]| {
            let head: String = items.columns.iter().map(|name| format!("<th>{name}</th>")).collect();
            let rows: String = rows.iter().map(|row| format!("<tr>{}</tr>", row.iter().map(td).collect::<String>())).collect();
            format!("<table bordered striped compact><tr>{head}</tr>{rows}</table>")
        };
        let (first, rest) = items.split();
        out.push_str(&table(first));
        if !rest.is_empty() {
            out.push_str(&format!("<details><summary>{}</summary>{}</details>", items.rest_label(alert.lang), table(rest)));
        }
        if let Some(more) = items.more_text(alert.lang) {
            out.push_str(&format!("<p>{more}</p>"));
        }
    }
    if folded {
        out.push_str(&format!("<details><summary>{}</summary><p>{}</p></details>", alert.more_label(), lines(&details(alert))));
    }
    if !alert.trace.is_empty() {
        out.push_str(&format!("<details><summary>{}</summary><p>{}</p></details>", alert.trace_label(), lines(&list(&alert.trace, "b"))));
    }
    if let Some(note) = alert.note() {
        out.push_str(&format!("<footer>{note}</footer>"));
    }
    out
}
