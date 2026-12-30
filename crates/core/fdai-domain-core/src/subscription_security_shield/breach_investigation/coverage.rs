// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which questions the connected records can answer, and what to switch on for the others.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverageState {
    /// Read completely for the time that the report covers.
    Observed,
    /// Read, but with a hole: some subscriptions, some resources, or some of the time.
    Partial,
    NotConnected,
    /// FDAI has not tried yet.
    #[default]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceCoverage {
    pub source: String,
    pub state: CoverageState,
    /// Questions that stay open while the source is not fully read.
    pub open_questions: Vec<String>,
    /// What to switch on. Empty when the source is read.
    pub enable: Vec<String>,
    /// What this source cannot show even when it is read completely.
    pub never_shows: Vec<String>,
    /// The latest reads. Empty: nothing was read yet.
    #[serde(default)]
    pub collections: Vec<super::Collection>,
}

/// State of each source in the latest cycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoverageInput {
    pub activity_log: CoverageState,
    pub management_group_log: CoverageState,
    pub tenant_log: CoverageState,
    pub entra_sign_ins: CoverageState,
    pub entra_changes: CoverageState,
    pub ai_requests: CoverageState,
    pub storage_requests: CoverageState,
    pub key_vault: CoverageState,
    pub publishing: CoverageState,
    pub roles: CoverageState,
}

struct Source {
    code: &'static str,
    questions: &'static [&'static str],
    enable: &'static [&'static str],
    never: &'static [&'static str],
}

const SOURCES: [Source; 10] = [
    Source {
        code: "activity_log",
        questions: &["who_asked_for_a_secret", "who_issued_a_disk_link", "who_ran_a_command", "was_a_key_replaced"],
        enable: &["reader_on_subscription"],
        never: &["plain_get_requests", "content_of_the_answer", "user_agent", "commands_inside_the_cluster"],
    },
    Source {
        code: "management_group_log",
        questions: &["policy_changes_above_the_subscription", "roles_given_above_the_subscription"],
        enable: &["reader_on_management_group"],
        never: &[],
    },
    Source {
        code: "tenant_log",
        questions: &["who_elevated_their_access"],
        enable: &["monitoring_reader_at_root"],
        never: &[],
    },
    Source {
        code: "entra_sign_ins",
        questions: &["was_the_account_taken_over", "which_network_did_the_user_come_from"],
        enable: &["entra_logs_to_log_analytics"],
        never: &["who_held_a_stolen_token"],
    },
    Source {
        code: "entra_changes",
        questions: &["who_added_an_app_secret", "was_an_app_secret_replaced"],
        enable: &["entra_logs_to_log_analytics"],
        never: &[],
    },
    Source {
        code: "ai_requests",
        questions: &["who_used_an_ai_key", "do_calls_go_on"],
        enable: &["ai_request_logs"],
        never: &["which_key_was_used", "text_of_the_request"],
    },
    Source {
        code: "storage_requests",
        questions: &["was_a_storage_key_used"],
        enable: &["storage_request_logs"],
        never: &["use_of_a_disk_link"],
    },
    Source {
        code: "key_vault",
        questions: &["who_read_a_vault_secret"],
        enable: &["key_vault_logs"],
        never: &[],
    },
    Source {
        code: "publishing",
        questions: &["who_reached_the_management_site"],
        enable: &["app_service_audit_logs"],
        never: &["commands_in_the_management_site"],
    },
    Source {
        code: "roles",
        questions: &["why_was_it_allowed", "does_the_role_still_exist"],
        enable: &["reader_on_subscription"],
        never: &["roles_at_the_time_of_the_act"],
    },
];

#[must_use]
pub fn source_coverage(input: &CoverageInput) -> Vec<SourceCoverage> {
    let states = [
        input.activity_log, input.management_group_log, input.tenant_log, input.entra_sign_ins, input.entra_changes,
        input.ai_requests, input.storage_requests, input.key_vault, input.publishing, input.roles,
    ];
    let own = |list: &[&str]| -> Vec<String> { list.iter().map(|s| (*s).to_string()).collect() };
    SOURCES
        .iter()
        .zip(states)
        .map(|(s, state)| {
            let is_read = state == CoverageState::Observed;
            SourceCoverage {
                source: s.code.to_string(),
                state,
                open_questions: if is_read { Vec::new() } else { own(s.questions) },
                enable: if is_read { Vec::new() } else { own(s.enable) },
                never_shows: own(s.never),
                collections: Vec::new(),
            }
        })
        .collect()
}
