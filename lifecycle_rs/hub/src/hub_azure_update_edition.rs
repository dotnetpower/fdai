// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The edition of an installation: which menus its Console and Operator API offer.
//!
//! `lib/edition.sh` of the update script reads and changes it. This file reads the same settings during discovery
//! and keeps what the script reports.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const EDITION_PREFIX: &str = "FDAI_EDITION_JSON=";
const MAX_REPORT_BYTES: usize = 1024;

/// What a run says about the edition.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AzureUpdateEdition {
    /// Edition before the run, or `custom` for an own selection of menus.
    pub current: String,
    pub target: String,
    /// `kept`, `planned`, `changed` or `failed`.
    pub result: String,
}

impl AzureUpdateEdition {
    /// Reads an `FDAI_EDITION_JSON=` line.
    #[must_use]
    pub fn from_line(line: &str) -> Option<Self> {
        let raw = line.trim().strip_prefix(EDITION_PREFIX).filter(|raw| raw.len() <= MAX_REPORT_BYTES)?;
        serde_json::from_str::<Self>(raw).ok().filter(|edition| !edition.current.is_empty())
    }

    /// The edition that is installed when this was reported.
    #[must_use]
    pub fn installed(&self) -> Option<String> {
        let name = if self.result == "changed" { &self.target } else { &self.current };
        (!name.is_empty()).then(|| name.clone())
    }
}

/// Full name of an edition, or nothing for an unknown one.
#[must_use]
pub fn edition_id(raw: &str) -> Option<&'static str> {
    Some(match raw.trim().to_ascii_lowercase().as_str() {
        "lite" | "lite-observe-alert" => "lite-observe-alert",
        "standard" | "standard-sre" => "standard-sre",
        "enterprise" | "full" | "full-enterprise" => "full-enterprise",
        _ => return None,
    })
}

/// The edition in the settings of a Console app from `az containerapp list`. Nothing when a secret holds it.
#[must_use]
pub fn edition_of_app(app: &Value) -> Option<String> {
    let env = app.pointer("/properties/template/containers/0/env").and_then(Value::as_array)?;
    let setting = |name: &str| env.iter().rev().find(|e| e.get("name").and_then(Value::as_str) == Some(name));
    let value = |name: &str| {
        setting(name).and_then(|e| e.get("value")).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty())
    };
    let names = ["FDAI_STENCIL_EDITION", "FDAI_STENCIL_ID", "FDAI_STENCIL_ENABLED_PANELS", "FDAI_STENCIL_PROFILE_FILE"];
    if names.iter().any(|n| setting(n).and_then(|e| e.get("secretRef")).is_some_and(|r| r.as_str().is_some_and(|r| !r.is_empty()))) {
        return None;
    }
    if value(names[2]).is_some() || value(names[3]).is_some() {
        return Some(String::from("custom"));
    }
    let found = value(names[0]).or_else(|| value(names[1])).map_or(Some("full-enterprise"), edition_id);
    Some(String::from(found.unwrap_or("custom")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(env: Value) -> Value {
        json!({"properties": {"template": {"containers": [{"env": env}]}}})
    }

    #[test]
    fn reads_the_edition_from_the_settings_of_the_console() {
        let edition = |env: Value| edition_of_app(&app(env));
        assert_eq!(edition(json!([{"name": "FDAI_STENCIL_EDITION", "value": "lite"}])).as_deref(), Some("lite-observe-alert"));
        assert_eq!(edition(json!([{"name": "FDAI_STENCIL_ID", "value": "standard-sre"}])).as_deref(), Some("standard-sre"));
        assert_eq!(edition(json!([])).as_deref(), Some("full-enterprise"), "nothing limits the menus");
        assert_eq!(
            edition(json!([{"name": "FDAI_STENCIL_EDITION", "value": "lite"}, {"name": "FDAI_STENCIL_ENABLED_PANELS", "value": "a,b"}])).as_deref(),
            Some("custom")
        );
        assert_eq!(edition(json!([{"name": "FDAI_STENCIL_EDITION", "secretRef": "x"}])), None);
        assert_eq!(edition_of_app(&json!({})), None);
    }

    #[test]
    fn keeps_what_the_script_reports() {
        let read = |raw: &str| AzureUpdateEdition::from_line(raw);
        let changed = read(r#"FDAI_EDITION_JSON={"current":"lite-observe-alert","target":"standard-sre","result":"changed"}"#).expect("a report");
        assert_eq!(changed.installed().as_deref(), Some("standard-sre"));
        for result in ["planned", "failed", "kept"] {
            let kept = AzureUpdateEdition { result: String::from(result), ..changed.clone() };
            assert_eq!(kept.installed().as_deref(), Some("lite-observe-alert"), "{result}");
        }
        assert_eq!(read(r#"FDAI_EDITION_JSON={"current":"","target":"","result":"kept"}"#), None);
        assert_eq!(read("FDAI_EDITION_JSON=broken"), None);
    }

    #[test]
    fn knows_the_three_editions() {
        assert_eq!(edition_id(" Enterprise "), Some("full-enterprise"));
        assert_eq!(edition_id("premium"), None);
    }
}
