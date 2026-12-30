// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Replaces names and identifiers for a report that leaves the team.
//!
//! The replacement happens on the facts, before any file is made, so the three files agree and a name
//! cannot stay behind in one of them. The IDs of findings, actions and records stay, because they mean
//! nothing outside FDAI and let two people talk about the same item.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::model::{Locale, ReportBundle};
use crate::StudioError;

fn letter(i: usize) -> String {
    let c = char::from(b'A' + (i % 26) as u8);
    if i < 26 { c.to_string() } else { format!("{c}{}", i / 26) }
}

/// Every name to hide with its replacement, longest first.
#[must_use]
pub fn replacements(b: &ReportBundle) -> Vec<(String, String)> {
    let l = b.meta.locale;
    let mut map = BTreeMap::<String, String>::new();
    let mut add = |raw: &str, to: String| {
        let raw = raw.trim();
        if raw.chars().count() >= 2 && raw != "-" {
            map.entry(raw.to_string()).or_insert(to);
        }
    };
    add(&b.meta.organization, l.t("Organization", "조직").to_string());
    for (i, t) in b.tenants.iter().enumerate() {
        add(&t.name, format!("{} {}", l.t("Tenant", "테넌트"), letter(i)));
    }
    for (i, s) in b.subscriptions.iter().enumerate() {
        add(&s.name, format!("{} {:02}", l.t("Subscription", "구독"), i + 1));
        add(&s.azure_id, l.t("hidden", "가림").to_string());
    }
    for (i, p) in b.principals.iter().enumerate() {
        add(&p.name, format!("{} {:02}", l.t("Account", "계정"), i + 1));
    }
    let mut n = 0;
    for k in &b.ai_keys {
        n += 1;
        add(&k.resource, format!("{} {n:02}", l.t("Resource", "리소스")));
    }
    for t in b.activities.iter().map(|a| a.target.as_str()).chain(b.actions.iter().map(|a| a.target.as_str())) {
        n += 1;
        add(t, format!("{} {n:02}", l.t("Resource", "리소스")));
    }
    let mut people = b.principals.len();
    for t in b.hidden_names.iter().filter(|t| t.contains('@')) {
        people += 1;
        add(t, format!("{} {people:02}", l.t("Account", "계정")));
    }
    for t in b.hidden_names.iter().filter(|t| !t.contains('@')) {
        n += 1;
        add(t, format!("{} {n:02}", l.t("Resource", "리소스")));
    }
    // Numbers grow with the rows; count them again so that they stay short.
    let mut out: Vec<(String, String)> = map.into_iter().collect();
    let prefix = l.t("Resource ", "리소스 ");
    let mut k = 0;
    for (_, to) in &mut out {
        if to.starts_with(prefix) {
            k += 1;
            *to = format!("{prefix}{k:02}");
        }
    }
    let mut owners = BTreeMap::new();
    for a in b.actions.iter().filter(|a| !a.owner.is_empty()) {
        let i = owners.len();
        owners.entry(a.owner.clone()).or_insert_with(|| format!("{} {}", l.t("Owner", "담당"), letter(i)));
    }
    out.extend(owners);
    out.sort_by(|a, z| z.0.len().cmp(&a.0.len()).then(a.0.cmp(&z.0)));
    out
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

fn replace_name(text: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = None;
    while let Some(i) = rest.find(from) {
        let prev = rest[..i].chars().next_back().or(before);
        let after = &rest[i + from.len()..];
        let ascii = |c: Option<char>| c.is_some_and(is_name_char);
        // `web` inside `web-01` is another name.
        let inside = from.is_ascii() && (ascii(prev) || ascii(after.chars().next()));
        out.push_str(&rest[..i]);
        out.push_str(if inside { from } else { to });
        before = from.chars().next_back();
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Hides addresses, mail addresses and GUIDs that no list knows about.
fn hide_patterns(text: &str, l: Locale) -> String {
    let token = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '@' | '_' | ':');
    let mut out = String::with_capacity(text.len());
    let mut cur = String::new();
    let flush = |cur: &mut String, out: &mut String| {
        if cur.is_empty() {
            return;
        }
        let t = cur.trim_end_matches(['.', ':']);
        let hidden = if is_ipv4(t) || is_ipv6(t) {
            l.t("[address]", "[주소]")
        } else if t.contains('@') && t.split('@').all(|p| !p.is_empty()) {
            l.t("[account]", "[계정]")
        } else if is_guid(t) {
            l.t("[identifier]", "[식별자]")
        } else {
            t
        };
        out.push_str(hidden);
        out.push_str(&cur[t.len()..]);
        cur.clear();
    };
    for c in text.chars() {
        if token(c) {
            cur.push(c);
        } else {
            flush(&mut cur, &mut out);
            out.push(c);
        }
    }
    flush(&mut cur, &mut out);
    out
}

fn is_ipv4(t: &str) -> bool {
    t.parse::<std::net::Ipv4Addr>().is_ok()
}

fn is_ipv6(t: &str) -> bool {
    t.matches(':').count() >= 2 && t.parse::<std::net::Ipv6Addr>().is_ok()
}

fn is_guid(t: &str) -> bool {
    let parts: Vec<&str> = t.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn is_code(key: &str, v: &Value) -> bool {
    matches!(key, "id" | "state" | "kind" | "verdict" | "priority" | "reach" | "locale" | "audience" | "coverage" | "author")
        && v.as_str().is_some_and(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || (key == "id" && s.contains('-') && s.len() < 12))
}

fn walk(v: &mut Value, names: &[(String, String)], l: Locale) {
    match v {
        Value::String(s) => {
            for (from, to) in names {
                if s.contains(from.as_str()) {
                    *s = replace_name(s, from, to);
                }
            }
            *s = hide_patterns(s, l);
        }
        Value::Array(a) => a.iter_mut().for_each(|v| walk(v, names, l)),
        // A resource can be called `open`; the states of the model must survive that.
        Value::Object(o) => o.iter_mut().filter(|(k, v)| !is_code(k, v)).for_each(|(_, v)| walk(v, names, l)),
        _ => {}
    }
}

/// Returns the bundle with names, addresses and identifiers replaced.
///
/// # Errors
/// Fails when the facts cannot be read back, which would mean a replaced value broke their shape.
pub fn mask(b: &ReportBundle) -> Result<ReportBundle, StudioError> {
    let names = replacements(b);
    let mut v = serde_json::to_value(b)?;
    walk(&mut v, &names, b.meta.locale);
    let mut out: ReportBundle = serde_json::from_value(v)?;
    out.meta.masked = true;
    Ok(out)
}

/// Names of the original that a finished file still shows. Empty is the only good answer.
#[must_use]
pub fn leaks(original: &ReportBundle, text: &str) -> Vec<String> {
    replacements(original)
        .into_iter()
        .filter(|(from, to)| from != to && replace_name(text, from, "\u{1}") != text)
        .map(|(from, _)| from)
        .collect()
}
