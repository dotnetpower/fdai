// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The title of a rule, of an Azure policy and of a Defender recommendation, as the screens of the Console
//! write it. Azure gives its titles in English only. `title_words.json` repeats the tables of the Console's
//! `rule-text.js`; a test keeps them equal.

use super::MailLang;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Default, Deserialize)]
pub(super) struct Tables {
    /// Korean and English name by the ID of the rule.
    pub rules: BTreeMap<String, [String; 2]>,
    /// Korean name by the number of the policy.
    pub policies: BTreeMap<String, String>,
    /// Start of the English title in lower case, and the Korean title. The first match wins.
    pub titles: Vec<(String, String)>,
}

pub(super) fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| serde_json::from_str(include_str!("../title_words.json")).unwrap_or_default())
}

fn unmet(name: &str) -> String {
    format!("{} 미준수", name.strip_suffix("준수").unwrap_or(name).trim_end())
}

/// The Korean title of an Azure policy that is stored with its number only.
#[must_use]
pub fn policy_title(number: &str, lang: MailLang) -> Option<String> {
    (lang == MailLang::Ko).then(|| tables().policies.get(&number.trim().to_ascii_lowercase()).map(|name| unmet(name))).flatten()
}

/// `None` when the screens show the recorded title too.
pub(in crate::alert_mail) fn known(title: &str, lang: MailLang) -> Option<String> {
    let title = title.trim();
    if let Some([ko, en]) = tables().rules.get(&title.to_ascii_lowercase()) {
        return Some(if lang == MailLang::Ko { unmet(ko) } else { format!("{en} not met") });
    }
    if lang != MailLang::Ko {
        return None;
    }
    let plain = title.strip_prefix("[Preview]:").unwrap_or(title).trim_start();
    let low = plain.to_ascii_lowercase();
    if let Some((_, ko)) = tables().titles.iter().find(|(start, _)| low.starts_with(start.as_str())) {
        return Some(ko.clone());
    }
    let start = "microsoft defender for ";
    let plan = plain.get(start.len()..).filter(|_| low.starts_with(start))?;
    let plan = plan.split_once(" should be enabled")?.0;
    Some(format!("{}용 Microsoft Defender 보호 플랜 비활성화", plan.strip_suffix(" plan").unwrap_or(plan)))
}
