// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Teams: an Adaptive Card for a Workflows webhook. The details unfold inside the card.

use super::group::Items;
use super::{ChatAlert, Level, Reach};
use serde_json::{json, Value};

/// Teams reads Markdown in a card, so a name with marks must not turn into a link or a format.
fn esc(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if matches!(c, '*' | '[' | ']' | '`' | '\\' | '~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn text(raw: &str) -> Value {
    json!({ "type": "TextBlock", "text": raw, "wrap": true })
}

fn facts(rows: &[(&'static str, String)]) -> Value {
    let rows: Vec<Value> = rows.iter().map(|(label, value)| json!({ "title": label, "value": esc(value) })).collect();
    json!({ "type": "FactSet", "facts": rows })
}

/// Rows of columns. A real table needs a newer card than some Teams apps show.
fn table(items: &Items, rows: &[Vec<String>], with_head: bool) -> Vec<Value> {
    let row = |cells: Vec<String>, is_head: bool| {
        let columns: Vec<Value> = cells
            .into_iter()
            .enumerate()
            .map(|(at, cell)| {
                let (name, below) = cell.split_once('\n').unwrap_or((if cell.is_empty() { "-" } else { &cell }, ""));
                let small = |text: &str| json!({ "type": "TextBlock", "text": text, "wrap": true, "isSubtle": true, "size": "Small", "spacing": "None" });
                let mut blocks = vec![if is_head { small(name) } else { text(name) }];
                if !below.is_empty() {
                    blocks.push(small(below));
                }
                json!({ "type": "Column", "width": if at == 0 { 3 } else { 2 }, "items": blocks })
            })
            .collect();
        json!({ "type": "ColumnSet", "spacing": "Small", "separator": !is_head, "columns": columns })
    };
    let head = with_head.then(|| row(items.columns.iter().map(|name| (*name).to_string()).collect(), true));
    head.into_iter().chain(rows.iter().map(|cells| row(cells.iter().map(|cell| esc(cell)).collect(), false))).collect()
}

#[must_use]
pub fn teams_card(alert: &ChatAlert) -> Value {
    let (style, color) = match alert.level {
        Level::Critical => ("attention", "Attention"),
        Level::High | Level::Medium => ("warning", "Warning"),
        Level::Low => ("accent", "Accent"),
        Level::Resolved => ("good", "Good"),
    };
    let mut body = vec![json!({
        "type": "Container", "style": style, "bleed": true,
        "items": [
            { "type": "TextBlock", "text": format!("{} · {}", alert.level.label(alert.lang), alert.area), "color": color, "weight": "Bolder", "size": "Small" },
            { "type": "TextBlock", "text": esc(&alert.title), "weight": "Bolder", "size": "Large", "wrap": true, "spacing": "None" },
        ],
    })];
    if !alert.lead.is_empty() {
        body.push(text(&esc(&alert.lead)));
    }
    if !alert.facts.is_empty() {
        body.push(facts(&alert.facts));
    }
    // The whole message may take 28 KB.
    let items = alert.items.as_ref().map(|items| items.fit(17_000, 125));
    let mut unfold = None;
    if let Some(items) = &items {
        let (first, rest) = items.split();
        body.extend(table(items, first, true));
        if !rest.is_empty() {
            body.push(json!({ "type": "Container", "id": "items", "isVisible": false, "spacing": "Small", "items": table(items, rest, false) }));
            unfold = Some(json!({ "type": "Action.ToggleVisibility", "title": items.rest_label(alert.lang), "targetElements": ["items"] }));
        }
        if let Some(more) = items.more_text(alert.lang) {
            body.push(json!({ "type": "TextBlock", "text": more, "wrap": true, "isSubtle": true, "size": "Small" }));
        }
    }
    if let Some(note) = alert.note() {
        body.push(json!({ "type": "TextBlock", "text": note, "wrap": true, "isSubtle": true, "size": "Small" }));
    }
    let mut more = Vec::new();
    if alert.brings_details() {
        let head = |label: &str| json!({ "type": "TextBlock", "text": label, "weight": "Bolder", "wrap": true });
        more.extend([head(alert.todo_label()), text(&esc(&alert.todo))]);
        if !alert.points.is_empty() {
            let points = alert.points.iter().map(|point| format!("- {}", esc(point))).collect::<Vec<_>>().join("\n");
            more.extend([head(alert.points_label()), text(&points)]);
        }
    }
    if !alert.trace.is_empty() {
        more.push(facts(&alert.trace));
    }
    let open = alert.link.as_ref().map(|url| json!({ "type": "Action.OpenUrl", "title": alert.button(), "url": url }));
    let mut actions: Vec<Value> = unfold.into_iter().collect();
    if !more.is_empty() {
        body.push(json!({ "type": "Container", "id": "more", "isVisible": false, "separator": true, "items": more }));
        let label = if alert.brings_details() { alert.more_label() } else { alert.trace_label() };
        actions.push(json!({ "type": "Action.ToggleVisibility", "title": label, "targetElements": ["more"] }));
    }
    match open {
        Some(open) if alert.reach == Reach::Anywhere => actions.insert(0, open),
        Some(open) => actions.push(open),
        None => {}
    }
    json!({
        "type": "message",
        "summary": format!("{} {}", alert.level.mark(), alert.title),
        "attachments": [{
            "contentType": "application/vnd.microsoft.card.adaptive",
            "contentUrl": Value::Null,
            "content": {
                "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                "type": "AdaptiveCard",
                "version": "1.4",
                "msteams": { "width": "Full" },
                "body": body,
                "actions": actions,
            },
        }],
        "execution_authority": false,
    })
}
