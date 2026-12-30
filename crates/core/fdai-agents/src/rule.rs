// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the rule catalog promises that FDAI cannot do yet.

/// The value a rule judges when no collector records it. Forseti asks for this value and abstains
/// without it, so such a rule is loaded and never decides. Remove a rule here when its value is
/// collected.
#[must_use]
pub fn uncollected_input(rule_id: &str) -> Option<&'static str> {
    match rule_id {
        "llm-endpoint.t2-proposer-unavailable" => Some("event_type"),
        "ops.change-summary" => Some("request_kind"),
        // Judges live database sessions, which the inventory does not hold.
        "postgresql-server.direct-query-tool-access" => Some("session"),
        _ => None,
    }
}
