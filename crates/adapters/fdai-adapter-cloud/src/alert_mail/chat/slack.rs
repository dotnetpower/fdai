// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Slack: normal layout blocks, which an incoming webhook and the bot both accept.

use super::group::Items;
use super::{ChatAlert, Reach, MAX_ITEM_TEXT};
use serde_json::{json, Value};

fn esc(raw: &str) -> String {
    raw.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn section(text: &str) -> Value {
    json!({ "type": "section", "text": { "type": "mrkdwn", "text": text } })
}

/// `text` is what a notification shows; `blocks` is the message.
#[must_use]
pub fn slack_message(alert: &ChatAlert) -> Value {
    let title = format!("{} {}", alert.level.mark(), alert.title);
    let title: String = title.chars().take(150).collect();
    let mut blocks = vec![json!({ "type": "header", "text": { "type": "plain_text", "text": title, "emoji": true } })];
    if !alert.lead.is_empty() {
        blocks.push(section(&esc(&alert.lead)));
    }
    let level = (alert.lang.pick("심각도", "Severity"), alert.level.label(alert.lang).to_string());
    let fields: Vec<Value> = std::iter::once(&level)
        .chain(&alert.facts)
        .take(10)
        .map(|(label, value)| json!({ "type": "mrkdwn", "text": format!("*{label}*\n{}", esc(value)) }))
        .collect();
    blocks.push(json!({ "type": "section", "fields": fields }));
    if let Some(items) = alert.items.as_ref().map(|items| items.fit(MAX_ITEM_TEXT, 6)) {
        // Slack folds a long text by itself and offers to show the rest.
        let line = |row: &Vec<String>| match row.split_first() {
            Some((first, rest)) => {
                let (name, below) = first.split_once('\n').unwrap_or((first, ""));
                let rest = Items::line(&[&[below.to_string()], rest].concat());
                if rest.is_empty() { format!("• *{}*", esc(name)) } else { format!("• *{}* · {}", esc(name), esc(&rest)) }
            }
            None => String::new(),
        };
        let mut lines: Vec<String> = items.rows.iter().map(line).collect();
        lines.extend(items.more_text(alert.lang).map(|more| format!("_{more}_")));
        blocks.push(section(&lines.join("\n").chars().take(2900).collect::<String>()));
    }
    if alert.brings_details() {
        let points = alert.points.iter().map(|point| format!("• {}", esc(point))).collect::<Vec<_>>().join("\n");
        let mut text = format!("*{}*\n{}", alert.todo_label(), esc(&alert.todo));
        if !points.is_empty() {
            text.push_str(&format!("\n\n*{}*\n{points}", alert.points_label()));
        }
        blocks.push(section(&text.chars().take(2900).collect::<String>()));
    }
    if let Some(url) = &alert.link {
        let mut button = json!({
            "type": "button", "action_id": "fdai_nav_link_0", "url": url,
            "text": { "type": "plain_text", "text": alert.button(), "emoji": false },
        });
        if alert.reach == Reach::Anywhere {
            button["style"] = json!("primary");
        }
        blocks.push(json!({ "type": "actions", "elements": [button] }));
    }
    let mut small: Vec<String> = alert.note().map(str::to_string).into_iter().collect();
    small.extend(alert.trace.iter().map(|(label, value)| format!("{label}: {}", esc(value))));
    if !small.is_empty() {
        let text: String = small.join(" · ").chars().take(1900).collect();
        blocks.push(json!({ "type": "context", "elements": [{ "type": "mrkdwn", "text": text }] }));
    }
    json!({ "text": format!("{} {}: {}", alert.level.mark(), alert.level.label(alert.lang), esc(&alert.title)), "blocks": blocks })
}
