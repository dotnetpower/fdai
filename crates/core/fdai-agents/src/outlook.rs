// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What happens to the actions that the executor cannot carry out: whether they come later, whether
//! another screen already does the work, or whether a person does it. The catalog keeps the
//! declarations, because rules and old records name them.

use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::OnceLock;

const LIST: &str = include_str!("action_outlook.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plan {
    /// Something has to exist first, and the text says what.
    Planned,
    /// FDAI does it on the named screen.
    Elsewhere,
    /// A person does it. FDAI only proposes.
    ByHand,
    /// The reason for the action is gone.
    NotNeeded,
}

impl Plan {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Elsewhere => "elsewhere",
            Self::ByHand => "by_hand",
            Self::NotNeeded => "not_needed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outlook {
    pub action: String,
    pub plan: Plan,
    /// The Console path where the work is done or explained.
    #[serde(default)]
    pub screen: String,
    pub ko: String,
    pub en: String,
}

#[must_use]
pub fn list() -> &'static [Outlook] {
    static KNOWN: OnceLock<Vec<Outlook>> = OnceLock::new();
    KNOWN.get_or_init(|| serde_json::from_str(LIST).unwrap_or_default())
}

/// The entry of this action for a screen, or null for an action that can be carried out.
#[must_use]
pub fn of(action: &str) -> Value {
    list().iter().find(|known| known.action == action).map_or(Value::Null, |known| {
        json!({"plan": known.plan.code(), "screen": known.screen, "ko": known.ko, "en": known.en})
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::EXECUTABLE_ACTIONS;
    use std::collections::BTreeSet;

    #[test]
    fn every_action_without_an_executor_says_what_happens_to_it() {
        let listed: BTreeSet<&str> = list().iter().map(|known| known.action.as_str()).collect();
        assert!(!listed.is_empty() && listed.len() == list().len(), "readable, and one entry for each action");
        for known in list() {
            assert!(!EXECUTABLE_ACTIONS.contains(&known.action.as_str()), "{} can be carried out", known.action);
            assert!(!known.ko.is_empty() && !known.en.is_empty(), "{}", known.action);
            assert!(known.plan != Plan::Elsewhere || known.screen.starts_with('/'), "{} names no screen", known.action);
        }
        assert_eq!(of("governance.retire-rule")["plan"], "elsewhere");
        assert_eq!(of(EXECUTABLE_ACTIONS[0]), Value::Null);
    }
}
