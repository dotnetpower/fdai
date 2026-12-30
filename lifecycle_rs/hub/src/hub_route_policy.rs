// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Explicit `(method, route template) -> minimum operator role` policy for Lifecycle Hub (W2-1/W2-2).
//!
//! Every route registered on the Lifecycle Hub router MUST have an entry in [`HUB_ROUTE_POLICY`]
//! (enforced by `hub_route_policy_tests::every_router_route_has_an_explicit_policy_entry`).
//! Human principals are authorised against this table; mutating requests that do not resolve to
//! a table entry are denied by default (`route_not_in_rbac_policy`). Workload (Agent / service)
//! principals are restricted separately by `fdai_http_runtime::hub_security::authorize_hub_principal`.
//!
//! Role semantics:
//! * `Reader` — read-only views and session bootstrap calls.
//! * `Contributor` — proposals, dry-runs, discovery, suppression add, recompute, and agent-shaped
//!   ingestion when performed by a human (enrollment request, state, report).
//! * `Approver` — anything that changes trust, release targeting, catalog adoption, channels,
//!   lifecycle commands (break-glass / kill switch), configuration, native ownership, enrollment
//!   decisions, live Azure updates, stencil state, confirmations, entitlement handoff, installation
//!   key rotation / decommission, and the Release Hub endpoint.
//!
//! Scope-only principals (no RBAC role, no allowlisted operator id) are capped at `Contributor`;
//! `Approver` requires an explicit Entra app role, a mapped group, or `operator_ids` allowlisting.

use fdai_http_runtime::axum::http::Method;
use fdai_http_runtime::{HubRemotePolicy, OperatorPrincipalKind, OperatorRole, VerifiedHubPrincipal};

/// HTTP method selector for a policy entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteMethod {
    Get,
    Head,
    Post,
    Put,
}

impl RouteMethod {
    #[must_use]
    pub fn matches(self, method: &Method) -> bool {
        match self {
            Self::Get => *method == Method::GET,
            Self::Head => *method == Method::HEAD,
            Self::Post => *method == Method::POST,
            Self::Put => *method == Method::PUT,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
            Self::Put => "PUT",
        }
    }
}

/// One explicit route authorisation entry.
#[derive(Clone, Copy, Debug)]
pub struct RoutePolicyEntry {
    pub method: RouteMethod,
    pub template: &'static str,
    pub min_role: OperatorRole,
}

const fn e(method: RouteMethod, template: &'static str, min_role: OperatorRole) -> RoutePolicyEntry {
    RoutePolicyEntry { method, template, min_role }
}

use OperatorRole::{Approver as A, Contributor as C, Reader as R};
use RouteMethod::{Get, Head, Post, Put};

/// The single source of truth for Lifecycle Hub route authorisation.
pub const HUB_ROUTE_POLICY: &[RoutePolicyEntry] = &[
    // Health / discovery / session bootstrap.
    e(Get, "/healthz", R),
    e(Head, "/healthz", R),
    e(Get, "/readyz", R),
    e(Head, "/readyz", R),
    e(Get, "/metrics", R),
    e(Get, "/v1/hub/public-key", R),
    e(Get, "/v1/setup/status", R),
    e(Get, "/auth/config", R),
    e(Get, "/auth/session", R),
    e(Post, "/auth/entra/login", R),
    e(Post, "/auth/entra/logout", R),
    e(Get, "/v1/auth/session", R),
    e(Post, "/v1/auth/entra/login", R),
    e(Post, "/v1/auth/entra/logout", R),
    // Local Azure setup wizard (bootstrap routes).
    e(Get, "/setup", R),
    e(Get, "/setup/", R),
    e(Get, "/setup/setup.css", R),
    e(Get, "/setup/setup.js", R),
    e(Get, "/setup/network-diagram.js", R),
    e(Get, "/setup/install-document.js", R),
    e(Get, "/setup/console-probe", R),
    e(Get, "/setup/console-probe.js", R),
    e(Get, "/setup/api/console-access", R),
    e(Post, "/setup/api/session", C),
    e(Get, "/setup/api/status", R),
    e(Get, "/setup/api/releases", R),
    e(Post, "/setup/api/naming/preview", R),
    e(Post, "/setup/api/naming/availability", C),
    e(Get, "/setup/api/preflight", R),
    e(Post, "/setup/api/console-owner", C),
    e(Get, "/setup/api/hub-networks", R),
    e(Get, "/setup/api/vnet-subnets", R),
    e(Get, "/setup/api/install-log", R),
    e(Get, "/setup/api/observe-options", R),
    e(Get, "/setup/api/logs", R),
    e(Get, "/setup/api/support-log", R),
    e(Get, "/setup/api/rollback-plan", R),
    e(Post, "/setup/api/abort", A),
    e(Post, "/setup/api/actions", A),
    e(Post, "/setup/api/decisions", A),
    // Fleet views.
    e(Get, "/v1/installations", R),
    e(Head, "/v1/installations", R),
    e(Get, "/v1/azure-installations", R),
    e(Post, "/v1/azure-installations/discover", C),
    // Asks Azure with the sign-in of this computer, so a Reader of the Hub may not start it.
    e(Get, "/v1/azure-installations/resources", C),
    // Vulnerability data package: looking and checking read Azure, and only an Approver changes the Console.
    e(Get, "/v1/azure-installations/vulnerability-data", C),
    e(Post, "/v1/azure-installations/vulnerability-data/review", C),
    e(Get, "/v1/azure-installations/vulnerability-data/status", R),
    e(Get, "/v1/azure-installations/vulnerability-data/file", R),
    e(Post, "/v1/azure-installations/vulnerability-data/apply", A),
    // Direct Azure updates: read-only dry-run previews are Contributor-accessible (the handler
    // forces `dry_run = true`); live execution and abort remain Approver-only.
    e(Post, "/v1/azure-installations/update/dry-run", C),
    e(Post, "/v1/azure-installations/update", A),
    e(Get, "/v1/azure-installations/update/status", R),
    e(Get, "/v1/azure-installations/update/log", R),
    e(Post, "/v1/azure-installations/update/abort", A),
    e(Get, "/v1/installations/{installation_id}", R),
    // Enrollment.
    e(Post, "/v1/installations/{installation_id}/enrollment", C),
    e(Post, "/v1/installations/{installation_id}/enrollment-request", C),
    e(Post, "/v1/enrollments/{installation_id}/requests", C),
    e(Get, "/v1/enrollments/pending", R),
    e(Get, "/v1/enrollments/pending/{installation_id}", R),
    e(Get, "/v1/enrollments/bindable", R),
    e(Post, "/v1/installations/{installation_id}/enrollment/approve", A),
    e(Post, "/v1/installations/{installation_id}/enrollment/reject", A),
    e(Post, "/v1/installations/{installation_id}/rotate-key", A),
    e(Post, "/v1/installations/{installation_id}/decommission", A),
    // Plans, state, reports (agent-shaped ingestion).
    e(Get, "/v1/installations/{installation_id}/plan", R),
    e(Get, "/v1/installations/{installation_id}/plans/{plan_id}", R),
    e(Post, "/v1/installations/{installation_id}/plans/{plan_id}/reports", C),
    e(Post, "/v1/installations/{installation_id}/state", C),
    e(Get, "/v1/installations/{installation_id}/commands/active", R),
    // Entitlement & edition.
    e(Get, "/v1/installations/{installation_id}/entitlement-handoff", R),
    e(Post, "/v1/installations/{installation_id}/entitlement-handoff", A),
    e(Get, "/v1/installations/{installation_id}/edition-upgrade", R),
    e(Post, "/v1/installations/{installation_id}/edition-upgrade", A),
    e(Post, "/v1/installations/{installation_id}/approve-edition-upgrade", A),
    // Suppressions & execution settings.
    e(Post, "/v1/installations/{installation_id}/suppressions", C),
    e(Post, "/v1/installations/{installation_id}/suppressions/lift", A),
    e(Get, "/v1/installations/{installation_id}/execution-settings", R),
    e(Post, "/v1/installations/{installation_id}/execution-settings", A),
    e(Get, "/v1/installations/{installation_id}/application-binding", R),
    e(Post, "/v1/installations/{installation_id}/application-binding", A),
    e(Post, "/v1/installations/{installation_id}/approve-upgrade", A),
    e(Post, "/v1/installations/{installation_id}/channel", A),
    e(Post, "/v1/installations/{installation_id}/recompute", C),
    // Lifecycle commands (suppression window / authority lowering / break-glass / kill switch).
    e(Post, "/v1/installations/{installation_id}/commands", A),
    // Destructive confirmations.
    e(Post, "/v1/installations/{installation_id}/plans/{plan_id}/confirmations", C),
    e(Post, "/v1/installations/{installation_id}/plans/{plan_id}/confirmations/decision", A),
    // Configuration packages & keys.
    e(Get, "/v1/installations/{installation_id}/configuration-keys", R),
    e(Get, "/v1/installations/{installation_id}/configuration-keys/requests/{digest}", R),
    e(Post, "/v1/installations/{installation_id}/configuration-keys/{operation}", A),
    e(Get, "/v1/installations/{installation_id}/configuration", R),
    e(Get, "/v1/installations/{installation_id}/configuration/revisions/{digest}", R),
    e(Get, "/v1/installations/{installation_id}/configuration-scope/requests/{digest}", R),
    e(Post, "/v1/installations/{installation_id}/configuration/{operation}", A),
    e(Post, "/v1/installations/{installation_id}/configuration-scope/{operation}", A),
    // Stencil.
    e(Put, "/v1/installations/{installation_id}/stencil-state", A),
    e(Get, "/v1/installations/{installation_id}/stencil-readiness", R),
    e(Post, "/v1/installations/{installation_id}/stencil-reconcile", A),
    // Native ownership / transition operations (catch-all `{op}` route).
    e(Post, "/v1/installations/{installation_id}/{op}", A),
    // Fleet-wide lists.
    e(Get, "/v1/commands", R),
    e(Get, "/v1/confirmations", R),
    e(Get, "/v1/bundle-imports", R),
    e(Post, "/v1/bundle-imports", A),
    e(Get, "/v1/configurations", R),
    e(Get, "/v1/audit", R),
    e(Head, "/v1/audit", R),
    e(Get, "/v1/audit/checkpoint", R),
    // Release Hub connection & catalog trust.
    e(Get, "/v1/release-hub/connection", R),
    e(Post, "/v1/release-hub/connection", A),
    e(Get, "/v1/release-hub/catalog", R),
    e(Post, "/v1/release-hub/provision", A),
    e(Get, "/v1/catalog/trust", R),
    e(Post, "/v1/catalog/trust/approve", A),
    e(Post, "/v1/catalog/import", A),
    e(Get, "/v1/catalog/updates", R),
    e(Post, "/v1/catalog/updates/check", C),
    e(Post, "/v1/catalog/updates/apply", A),
    e(Get, "/v1/catalog/releases", R),
    e(Get, "/v1/catalog/local-channels", R),
    e(Post, "/v1/catalog/local-channels", A),
];

fn template_matches(template: &str, path: &str) -> Option<usize> {
    let t_segs: Vec<&str> = template.split('/').collect();
    let p_segs: Vec<&str> = path.split('/').collect();
    if t_segs.len() != p_segs.len() {
        return None;
    }
    let mut literal = 0_usize;
    for (t, p) in t_segs.iter().zip(p_segs.iter()) {
        if t.starts_with('{') && t.ends_with('}') {
            if p.is_empty() {
                return None;
            }
        } else if t == p {
            literal += 1;
        } else {
            return None;
        }
    }
    Some(literal)
}

/// Resolve the most specific policy template for a concrete request path, mimicking axum's
/// "static segments win over captures" precedence. Returns `None` for unknown routes.
#[must_use]
pub fn resolve_route_policy(method: &Method, path: &str) -> Option<&'static RoutePolicyEntry> {
    HUB_ROUTE_POLICY
        .iter()
        .filter(|entry| entry.method.matches(method))
        .filter_map(|entry| template_matches(entry.template, path).map(|score| (score, entry)))
        .max_by_key(|(score, _)| *score)
        .map(|(_, entry)| entry)
}

/// Look up an exact `(method, template)` entry (used with axum's `MatchedPath`).
#[must_use]
pub fn policy_for_template(method: &Method, template: &str) -> Option<&'static RoutePolicyEntry> {
    HUB_ROUTE_POLICY
        .iter()
        .find(|entry| entry.method.matches(method) && entry.template == template)
}

/// Number of method bindings served by the real Lifecycle Hub router (reported by `--check`).
#[must_use]
pub fn hub_route_method_bindings() -> usize {
    HUB_ROUTE_POLICY.len()
}

fn is_read_only_method(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// Effective role rank for a human principal.
///
/// * Explicit RBAC roles (Entra app roles / mapped groups) win.
/// * Tokens that only declare read-only custom app roles are `Reader`.
/// * `operator_ids` allowlisting grants up to `Approver`.
/// * Scope-only principals are capped at `Contributor` (W2-2).
#[must_use]
pub fn effective_role_rank(principal: &VerifiedHubPrincipal, policy: &HubRemotePolicy) -> i32 {
    if !principal.rbac_roles.is_empty() {
        return principal
            .rbac_roles
            .iter()
            .map(|r| r.rank())
            .max()
            .unwrap_or(-1);
    }
    if !principal.app_roles.is_empty()
        && principal.app_roles.iter().all(|r| {
            let low = r.to_ascii_lowercase();
            low.contains("reader") || low.contains("viewer") || low.ends_with(".read")
        })
    {
        return OperatorRole::Reader.rank();
    }
    let principal_low = principal.subject_id.to_ascii_lowercase();
    let name_low = principal.username.as_deref().unwrap_or("").to_ascii_lowercase();
    let id_allowed = !policy.operator_ids.is_empty()
        && (policy.operator_ids.contains(&principal_low)
            || (!name_low.is_empty() && policy.operator_ids.contains(&name_low)));
    if id_allowed {
        return OperatorRole::Approver.rank();
    }
    OperatorRole::Contributor.rank()
}

/// Route-level RBAC for verified human principals. `matched_template` is axum's `MatchedPath`
/// when available; otherwise the concrete `path` is resolved against [`HUB_ROUTE_POLICY`].
pub fn enforce_route_rbac_with_template(
    method: &Method,
    matched_template: Option<&str>,
    path: &str,
    principal: &VerifiedHubPrincipal,
    policy: &HubRemotePolicy,
) -> Result<(), &'static str> {
    if principal.principal_kind != OperatorPrincipalKind::Human {
        return Ok(());
    }
    if *method == Method::OPTIONS {
        return Ok(());
    }
    let entry = matched_template
        .and_then(|t| policy_for_template(method, t))
        .or_else(|| resolve_route_policy(method, path));
    let min_role = match entry {
        Some(entry) => entry.min_role,
        None if is_read_only_method(method) => OperatorRole::Reader,
        None => return Err("route_not_in_rbac_policy"),
    };
    let rank = effective_role_rank(principal, policy);
    if rank < min_role.rank() {
        return Err("insufficient_operator_role");
    }
    Ok(())
}

/// Backwards-compatible entry point resolving the template from the concrete path.
pub fn enforce_route_rbac(
    method: &Method,
    path: &str,
    principal: &VerifiedHubPrincipal,
    policy: &HubRemotePolicy,
) -> Result<(), &'static str> {
    enforce_route_rbac_with_template(method, None, path, principal, policy)
}

#[cfg(test)]
#[path = "hub_route_policy_tests.rs"]
mod tests;
