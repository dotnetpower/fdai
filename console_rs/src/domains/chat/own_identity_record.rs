// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The managed identities of FDAI itself, compared with its design: what each one holds, what is missing
//! and what is more than needed. It is the same comparison as on the screen of the deployment accounts, so
//! an answer never advises to take away what FDAI needs. This file only reads.

use super::*;
use crate::repos::chat::LookupResult;

pub(super) const SOURCE: &str = "own_identity";

const LISTED_ROLES: usize = 60;
const RULE: &str = "This comparison decides what FDAI needs. A permission that is not listed as more than needed belongs to the design, also when it reads a whole subscription or management group, because FDAI watches that scope. Never call it too wide, and never advise to take it away or to narrow it.";

pub(super) async fn record(state: &AppState, english: bool) -> LookupResult {
    compose(crate::domains::settings::own_identities_for_chat(state).await.as_ref(), english)
}

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn compose(read: Option<&Value>, english: bool) -> LookupResult {
    let mut result = LookupResult {
        source: String::from(SOURCE),
        what: String::from("the managed identities of FDAI itself, compared with its design"),
        total: Some(0),
        ..LookupResult::default()
    };
    let Some(read) = read else { return result.failed() };
    let lang = if english { "en" } else { "ko" };
    let word = |value: &Value| value[lang].as_str().unwrap_or_default().to_string();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    result.lines.push(String::from(RULE));
    result.lines.push(String::from(if english {
        "The same lists are on the screen Users & IAM, tab Deployment accounts. There an Owner gives or takes back a permission with their own Azure sign-in. Say that place."
    } else {
        "The same lists are on the screen \"사용자 · 권한\", tab \"배포 계정\". There an Owner gives or takes back a permission with their own Azure sign-in. Say that place."
    }));

    let missing: Vec<&Value> = rows(read, "missing").iter().chain(rows(read, "by_hand")).filter(|r| r["reason"] != "taken").collect();
    if read["measured"] == true {
        let extra: Vec<&Value> = rows(read, "removable").iter().filter(|r| matches!(r["reason"].as_str(), Some("extra" | "wide" | "narrow"))).collect();
        result.lines.push(format!("== More than needed: {}", extra.len()));
        for r in &extra {
            let wait = if r["blocked"] == true { " Not yet: the narrower permissions have to be given first." } else { "" };
            result.lines.push(format!("- {}: {} on {}. {}{wait}", text(&r["name"]), text(&r["role"]), word(&r["place"]), word(&r["effect"])));
            result.identifier(r["name"].as_str().unwrap_or_default());
        }
    } else {
        result.lines.push(String::from("== More than needed: not known, because the role assignments were not collected yet. That is not zero."));
    }
    result.lines.push(format!("== Not given by the installation, still missing: {}", missing.len()));
    for r in &missing {
        result.lines.push(format!("- {}: {} on {}. {}", text(&r["name"]), text(&r["role"]), word(&r["place"]), word(&r["effect"])));
        result.identifier(r["name"].as_str().unwrap_or_default());
    }

    let accounts = rows(read, "accounts");
    result.lines.push(format!("== The identities: {}", accounts.len()));
    let mut left = LISTED_ROLES;
    for a in accounts {
        let names: Vec<&str> = rows(a, "names").iter().filter_map(Value::as_str).collect();
        let held = rows(a, "roles");
        let shown: Vec<String> = held.iter().take(left).map(|r| format!("{} on {}", text(&r["role"]), word(&r["place"]))).collect();
        left -= shown.len();
        let more = if held.len() > shown.len() { format!(" and {} more", held.len() - shown.len()) } else { String::new() };
        let open: Vec<&str> = rows(a, "not_held").iter().filter_map(Value::as_str).collect();
        let open = if open.is_empty() { String::new() } else { format!(" In the design, but not held: {}.", open.join(", ")) };
        result.lines.push(format!("- {} ({}): {}{more}.{open}", names.join(", "), word(&a["part"]), if held.is_empty() { String::from("no role") } else { shown.join("; ") }));
        for name in names {
            result.identifier(name);
        }
        for role in held.iter().filter_map(|r| r["role"].as_str()) {
            result.identifier(role);
        }
    }
    result.total = Some(i64::try_from(accounts.len()).unwrap_or(0));
    result.listed = accounts.len();
    result.observed_at = text(&read["observed_at"]);
    result
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    fn read() -> Value {
        let place = json!({ "ko": "관리 그룹 root", "en": "Management group root" });
        json!({
            "measured": true, "observed_at": "2026-12-30T01:00:00Z", "by_hand": [],
            "missing": [
                { "name": "id-core", "role": "Monitoring Reader", "reason": "pending", "place": place, "effect": { "ko": "메트릭", "en": "No metrics." } },
                { "name": "id-core", "role": "Security Reader", "reason": "taken", "place": place, "effect": { "ko": "", "en": "" } }
            ],
            "removable": [
                { "name": "id-console", "role": "Reader", "reason": "extra", "blocked": false, "place": { "ko": "구독 one", "en": "Subscription one" }, "effect": { "ko": "설계에 없음", "en": "Not in the design." } },
                { "name": "id-console", "role": "Key Vault Secrets Officer", "reason": "optional", "blocked": false, "place": place, "effect": { "ko": "저장", "en": "Stops saving." } }
            ],
            "accounts": [
                { "part": { "ko": "판단 서비스", "en": "Core" }, "names": ["id-core"], "roles": [{ "role": "Reader", "place": place }], "not_held": ["Key Vault Secrets User"] }
            ]
        })
    }

    #[test]
    fn only_what_the_screen_lists_is_more_than_needed() {
        let found = compose(Some(&read()), true);
        let text = found.lines.join("\n");
        assert!(text.contains("== More than needed: 1\n- id-console: Reader on Subscription one."), "{text}");
        assert!(!text.contains("Officer"), "an optional permission is in use: {text}");
        assert!(text.contains("still missing: 1\n- id-core: Monitoring Reader"), "{text}");
        assert!(text.contains("- id-core (Core): Reader on Management group root. In the design, but not held: Key Vault Secrets User."), "{text}");
        assert!(text.contains("Never call it too wide"), "{text}");
        assert_eq!((found.total, found.observed_at.as_str()), (Some(1), "2026-12-30T01:00:00Z"));
    }

    #[test]
    fn nothing_collected_is_not_nothing_surplus() {
        let mut unread = read();
        unread["measured"] = json!(false);
        let text = compose(Some(&unread), false).lines.join("\n");
        assert!(text.contains("That is not zero") && text.contains("배포 계정"), "{text}");
        assert_eq!(compose(None, false).total, None);
    }
}
