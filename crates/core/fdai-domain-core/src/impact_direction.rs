// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which end of an ontology link a change or a failure reaches.

/// Links whose `from` end refers to, runs on, or sends to the `to` end. A change of the `to` end
/// affects the `from` end, and not the reverse: a workload does not affect the registry it uses.
pub const IMPACT_TO_HOLDER: &[&str] = &[
    "attached_to",
    "depends_on",
    "emits_to",
    "kubernetes_backed_by",
    "kubernetes_owned_by",
    "kubernetes_scheduled_on",
    "routes_to",
    "runtime_calls",
    "workload_depends_on",
    "workload_runs_on",
];

/// Whether a change of the `to` end of the link affects its `from` end only.
#[must_use]
pub fn impact_runs_to_holder(link_type: &str) -> bool {
    IMPACT_TO_HOLDER.iter().any(|known| link_type.trim().eq_ignore_ascii_case(known))
}
