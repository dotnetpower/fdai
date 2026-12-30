// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use std::collections::BTreeSet;

/// Extract `(METHOD, template)` pairs from every `.route("...", ...)` registration in a router
/// builder source file. Handles chained method routers like `get(a).head(a).post(b)`.
fn extract_routes(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in src.lines() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix(".route(\"") else { continue };
        let Some(end) = rest.find('"') else { continue };
        let path = &rest[..end];
        let tail = &rest[end..];
        for (token, method) in [
            ("get(", "GET"),
            ("head(", "HEAD"),
            ("post(", "POST"),
            ("put(", "PUT"),
            ("delete(", "DELETE"),
            ("patch(", "PATCH"),
        ] {
            let mut search = tail;
            while let Some(idx) = search.find(token) {
                let prev = search[..idx].chars().last();
                if matches!(prev, Some(' ' | '.' | ',' | '(')) {
                    out.push((method.to_string(), path.to_string()));
                    break;
                }
                search = &search[idx + token.len()..];
            }
        }
    }
    out
}

fn router_sources() -> Vec<(String, String)> {
    let mut all = extract_routes(include_str!("hub_routes.rs"));
    all.extend(extract_routes(include_str!("hub_bootstrap.rs")));
    all.extend(extract_routes(include_str!("hub_vulnerability_data.rs")));
    all
}

#[test]
fn every_router_route_has_an_explicit_policy_entry() {
    let routes = router_sources();
    assert!(routes.len() > 60, "route extraction looks broken: {}", routes.len());
    let mut missing = Vec::new();
    for (method, template) in &routes {
        let found = HUB_ROUTE_POLICY
            .iter()
            .any(|e| e.method.as_str() == method && e.template == template);
        if !found {
            missing.push(format!("{method} {template}"));
        }
    }
    assert!(missing.is_empty(), "routes without an explicit RBAC policy entry: {missing:?}");
}

#[test]
fn every_policy_entry_maps_to_a_registered_route_and_is_unique() {
    let routes: BTreeSet<(String, String)> = router_sources().into_iter().collect();
    let mut seen = BTreeSet::new();
    for entry in HUB_ROUTE_POLICY {
        let key = (entry.method.as_str().to_string(), entry.template.to_string());
        assert!(routes.contains(&key), "stale policy entry without router route: {key:?}");
        assert!(seen.insert(key.clone()), "duplicate policy entry: {key:?}");
    }
    assert_eq!(hub_route_method_bindings(), routes.len());
}

#[test]
fn every_mutating_route_requires_at_least_contributor_except_session_and_preview() {
    for entry in HUB_ROUTE_POLICY {
        if matches!(entry.method, RouteMethod::Get | RouteMethod::Head) {
            continue;
        }
        let reader_ok = matches!(
            entry.template,
            "/auth/entra/login"
                | "/auth/entra/logout"
                | "/v1/auth/entra/login"
                | "/v1/auth/entra/logout"
                | "/setup/api/naming/preview"
        );
        if !reader_ok {
            assert!(
                entry.min_role.rank() >= OperatorRole::Contributor.rank(),
                "{} {} must not be Reader",
                entry.method.as_str(),
                entry.template
            );
        }
    }
}

fn human(roles: &[OperatorRole], scopes: &[&str]) -> VerifiedHubPrincipal {
    VerifiedHubPrincipal {
        subject_id: String::from("oid-1"),
        principal_kind: OperatorPrincipalKind::Human,
        username: Some(String::from("op@contoso.com")),
        authorized_party: Some(String::from("spa")),
        app_roles: std::collections::BTreeSet::new(),
        scopes: scopes.iter().map(|s| (*s).to_string()).collect(),
        groups: std::collections::BTreeSet::new(),
        rbac_roles: roles.iter().copied().collect(),
        authenticated_via_credential: true,
    }
}

#[test]
fn high_privilege_routes_require_approver_and_unknown_mutations_are_denied() {
    let policy = HubRemotePolicy::default();
    let contributor = human(&[OperatorRole::Contributor], &[]);
    let approver = human(&[OperatorRole::Approver], &[]);
    let approver_paths = [
        (Method::POST, "/v1/release-hub/provision"),
        (Method::POST, "/v1/installations/i1/commands"),
        (Method::POST, "/v1/installations/i1/channel"),
        (Method::POST, "/v1/installations/i1/suppressions/lift"),
        (Method::POST, "/v1/catalog/trust/approve"),
        (Method::POST, "/v1/catalog/import"),
        (Method::POST, "/v1/catalog/updates/apply"),
        (Method::POST, "/v1/installations/i1/configuration/import"),
        (Method::POST, "/v1/installations/i1/configuration-keys/rotate"),
        (Method::POST, "/v1/installations/i1/native-ownership"),
        (Method::POST, "/v1/installations/i1/enrollment/approve"),
        (Method::POST, "/v1/installations/i1/enrollment/reject"),
        (Method::POST, "/v1/azure-installations/update"),
        (Method::POST, "/v1/azure-installations/update/abort"),
        (Method::POST, "/v1/azure-installations/vulnerability-data/apply"),
        (Method::PUT, "/v1/installations/i1/stencil-state"),
        (Method::POST, "/v1/installations/i1/stencil-reconcile"),
        (Method::POST, "/v1/installations/i1/plans/p1/confirmations/decision"),
        (Method::POST, "/v1/installations/i1/entitlement-handoff"),
        (Method::POST, "/v1/release-hub/connection"),
        (Method::POST, "/v1/installations/i1/rotate-key"),
        (Method::POST, "/v1/installations/i1/decommission"),
        (Method::POST, "/v1/catalog/local-channels"),
    ];
    for (m, p) in &approver_paths {
        assert_eq!(enforce_route_rbac(m, p, &contributor, &policy), Err("insufficient_operator_role"), "{m} {p}");
        assert!(enforce_route_rbac(m, p, &approver, &policy).is_ok(), "{m} {p}");
    }
    for (m, p) in [
        (Method::POST, "/v1/installations/i1/recompute"),
        (Method::POST, "/v1/installations/i1/suppressions"),
        (Method::POST, "/v1/installations/i1/plans/p1/confirmations"),
        (Method::POST, "/v1/catalog/updates/check"),
        (Method::POST, "/v1/azure-installations/update/dry-run"),
        (Method::GET, "/v1/azure-installations/resources"),
        (Method::POST, "/v1/azure-installations/vulnerability-data/review"),
    ] {
        assert!(enforce_route_rbac(&m, p, &contributor, &policy).is_ok(), "{m} {p}");
    }
    // Static segments win over the native-op catch-all.
    assert_eq!(
        resolve_route_policy(&Method::POST, "/v1/installations/i1/recompute").map(|e| e.template),
        Some("/v1/installations/{installation_id}/recompute")
    );
    assert_eq!(
        resolve_route_policy(&Method::POST, "/v1/installations/i1/native-proofs").map(|e| e.template),
        Some("/v1/installations/{installation_id}/{op}")
    );
    // Unknown mutating routes are denied by default even for Approvers.
    assert_eq!(
        enforce_route_rbac(&Method::POST, "/runtime/settings", &approver, &policy),
        Err("route_not_in_rbac_policy")
    );
    assert_eq!(
        enforce_route_rbac(&Method::PUT, "/v1/installations/i1/commands", &approver, &policy),
        Err("route_not_in_rbac_policy")
    );
    assert_eq!(
        enforce_route_rbac(&Method::DELETE, "/v1/installations/i1", &approver, &policy),
        Err("route_not_in_rbac_policy")
    );
    // MatchedPath template lookups are exact.
    assert!(enforce_route_rbac_with_template(
        &Method::POST,
        Some("/v1/installations/{installation_id}/recompute"),
        "/v1/installations/i1/recompute",
        &contributor,
        &policy
    )
    .is_ok());
}

#[test]
fn scope_only_principals_are_capped_at_contributor_and_operator_ids_grant_approver() {
    let mut policy = HubRemotePolicy {
        operator_scope: Some(String::from("api://app/Hub.Access")),
        ..Default::default()
    };
    let scoped = human(&[], &["Hub.Access"]);
    assert!(enforce_route_rbac(&Method::POST, "/v1/installations/i1/recompute", &scoped, &policy).is_ok());
    assert_eq!(
        enforce_route_rbac(&Method::POST, "/v1/catalog/trust/approve", &scoped, &policy),
        Err("insufficient_operator_role")
    );
    assert_eq!(
        enforce_route_rbac(&Method::POST, "/v1/installations/i1/commands", &scoped, &policy),
        Err("insufficient_operator_role")
    );
    policy.operator_ids.insert(String::from("op@contoso.com"));
    assert!(enforce_route_rbac(&Method::POST, "/v1/catalog/trust/approve", &scoped, &policy).is_ok());

    let mut viewer = human(&[], &["Hub.Access"]);
    viewer.app_roles.insert(String::from("Hub.Reader"));
    assert_eq!(
        enforce_route_rbac(&Method::POST, "/v1/installations/i1/recompute", &viewer, &HubRemotePolicy::default()),
        Err("insufficient_operator_role")
    );
    assert!(enforce_route_rbac(&Method::GET, "/v1/installations", &viewer, &HubRemotePolicy::default()).is_ok());
}
