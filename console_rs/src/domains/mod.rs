// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain registry uniting all 8 top-level menus + Component Catalog.
//! Advisor (`/api/v1/advisor/*`) and Change Management (`/api/v1/changes/*`) REST APIs
//! are mounted inline across existing domains without adding a 9th top-level rail menu.

pub mod aks_observers;
pub mod advisor;
pub(crate) mod advisor_xlsx;
pub mod agent_gateway;
pub mod agents;
pub mod change_history;
pub mod change_registration;
pub mod changes;
pub mod chat;
pub mod components;
pub mod evidence;
pub mod governance;
pub mod inbox;
pub mod labs;
pub mod operations;
pub mod overview;
pub mod private_aks;
pub mod outside_documents;
pub mod repository_documents;
pub mod service_bridge;
pub mod settings;
pub mod subscription_shield;

use axum::{
    extract::{OriginalUri, State},
    response::{IntoResponse, Redirect},
    routing::get,
    Router,
};
use serde_json::{json, Value};

use crate::{
    shell::{
        canonical_panel_path, finalize_v1_html_with_stencil, html_response_with_stencil_injected,
    },
    AppState,
};

fn domain_panel_ids(domain: &str) -> &'static [&'static str] {
    match domain {
        "overview" => overview::panel_ids(),
        "operations" => operations::panel_ids(),
        "agents" => agents::panel_ids(),
        "governance" => governance::panel_ids(),
        "evidence" => evidence::panel_ids(),
        "settings" => settings::panel_ids(),
        _ => labs::panel_ids(),
    }
}

fn register_clean_panel_routes(mut router: Router<AppState>) -> Router<AppState> {
    let groups: [(&'static str, &'static [&'static str]); 7] = [
        ("overview", overview::panel_ids()),
        ("operations", operations::panel_ids()),
        ("agents", agents::panel_ids()),
        ("governance", governance::panel_ids()),
        ("evidence", evidence::panel_ids()),
        ("settings", settings::panel_ids()),
        ("labs", labs::panel_ids()),
    ];
    for (dom, ids) in groups {
        for &pid in ids {
            // Skip paths already registered as top-level domain roots
            let path = canonical_panel_path(pid);
            if matches!(path.as_str(), "/agents" | "/labs" | "/chat") {
                continue;
            }
            let handler = move |State(state): State<AppState>, OriginalUri(uri): OriginalUri| async move {
                if pid == "settings-provision" {
                    if let Some(q) = uri.query() {
                        let mut is_onboarding = false;
                        let mut remaining: Vec<&str> = Vec::new();
                        for pair in q.split('&') {
                            if pair.is_empty() {
                                continue;
                            }
                            if let Some((k, v)) = pair.split_once('=') {
                                if k.eq_ignore_ascii_case("view")
                                    && v.eq_ignore_ascii_case("onboarding")
                                {
                                    is_onboarding = true;
                                    continue;
                                }
                            }
                            remaining.push(pair);
                        }
                        if is_onboarding {
                            let dest = if remaining.is_empty() {
                                "/settings/scope?tab=setup".to_string()
                            } else {
                                format!("/settings/scope?{}", remaining.join("&"))
                            };
                            return Redirect::permanent(&dest).into_response();
                        }
                    }
                }
                let tpl = crate::template_loader::domain_html(dom);
                let all_ids = domain_panel_ids(dom);
                let html = finalize_v1_html_with_stencil(
                    &tpl,
                    dom,
                    pid,
                    &state.operator_url,
                    json!({
                        "panels": all_ids,
                        "isolatedSandbox": dom == "labs",
                        "overlaySupported": dom == "settings"
                    }),
                    state.stencil_script_tag(),
                );
                html_response_with_stencil_injected(html)
            };
            router = router.route(&path, get(handler));

            // Legacy flat aliases redirect with 308 Permanent Redirect (preserving query params)
            // so every panel resolves to exactly one unique canonical domain-scoped URL.
            let flat = format!("/{pid}");
            if flat != path
                && !matches!(
                    flat.as_str(),
                    "/overview"
                        | "/operations"
                        | "/agents"
                        | "/governance"
                        | "/evidence"
                        | "/settings"
                        | "/labs"
                        | "/chat"
                )
            {
                let target_canonical = path.clone();
                let redirect_handler = move |OriginalUri(uri): OriginalUri| {
                    let dest = match uri.query() {
                        Some(q) if !q.is_empty() => format!("{target_canonical}?{q}"),
                        _ => target_canonical.clone(),
                    };
                    async move { Redirect::permanent(&dest) }
                };
                router = router.route(&flat, get(redirect_handler));
            }
        }
    }

    // Backwards-compatible permanent redirects for panels migrated out of /operations
    // (operations 20 -> 7 hub consolidation: provision/onboarding/delivery -> settings,
    // automation-blueprints -> governance, scheduled-continuations -> workflow-apps).
    let migrated_redirects: [(&'static str, &'static str); 18] = [
        ("/overview/dashboard-v2", "/overview/resources"),
        ("/dashboard-v2", "/overview/resources"),
        ("/operations/provision", "/settings/provision"),
        ("/provision", "/settings/provision"),
        ("/operations/onboarding", "/settings/scope?tab=setup"),
        ("/onboarding", "/settings/scope?tab=setup"),
        (
            "/operations/conversation-delivery",
            "/settings/integrations?tab=delivery",
        ),
        (
            "/conversation-delivery",
            "/settings/integrations?tab=delivery",
        ),
        (
            "/operations/automation-blueprints",
            "/governance/automation-blueprints",
        ),
        (
            "/operations/scheduled-continuations",
            "/operations/workflow-apps",
        ),
        ("/scheduled-continuations", "/operations/workflow-apps"),
        ("/operations/threat-map", "/labs/threat-map"),
        ("/governance/github", "/governance/repositories?repo_service=github"),
        ("/github", "/governance/repositories?repo_service=github"),
        ("/governance/gitlab", "/governance/repositories?repo_service=gitlab"),
        ("/gitlab", "/governance/repositories?repo_service=gitlab"),
        ("/governance/azure-devops", "/governance/repositories?repo_service=azure-devops"),
        ("/azure-devops", "/governance/repositories?repo_service=azure-devops"),
    ];
    for (legacy_path, target_canonical) in migrated_redirects {
        let redirect_handler = move |OriginalUri(uri): OriginalUri| {
            let dest = match uri.query() {
                Some(q) if !q.is_empty() => {
                    let sep = if target_canonical.contains('?') {
                        '&'
                    } else {
                        '?'
                    };
                    format!("{target_canonical}{sep}{q}")
                }
                _ => target_canonical.to_string(),
            };
            async move { Redirect::permanent(&dest) }
        };
        router = router.route(legacy_path, get(redirect_handler));
    }

    router
}

pub fn router() -> Router<AppState> {
    let base = Router::new()
        .merge(overview::router())
        .merge(advisor::router())
        .merge(changes::router())
        .merge(change_history::router())
        .merge(change_registration::router())
        .merge(private_aks::router())
        .merge(aks_observers::router())
        .merge(subscription_shield::router())
        .merge(service_bridge::router())
        .merge(operations::router())
        .merge(inbox::router())
        .merge(agents::router())
        .merge(governance::router())
        .merge(repository_documents::router())
        .merge(outside_documents::router())
        .merge(evidence::router())
        .merge(settings::router())
        .merge(labs::router())
        .merge(agent_gateway::router())
        .merge(chat::router())
        .merge(components::router());
    register_clean_panel_routes(base)
}

pub fn all_panel_ids() -> Vec<&'static str> {
    let mut ids = Vec::with_capacity(68);
    ids.extend_from_slice(overview::panel_ids());
    ids.extend_from_slice(operations::panel_ids());
    ids.extend_from_slice(agents::panel_ids());
    ids.extend_from_slice(governance::panel_ids());
    ids.extend_from_slice(evidence::panel_ids());
    ids.extend_from_slice(settings::panel_ids());
    ids.extend_from_slice(labs::panel_ids());
    ids.extend_from_slice(chat::panel_ids());
    ids
}

pub fn domain_manifest() -> Vec<Value> {
    vec![
        json!({ "id": "overview", "route": "/overview", "panels": overview::panel_ids() }),
        json!({ "id": "operations", "route": "/operations", "panels": operations::panel_ids() }),
        json!({ "id": "agents", "route": "/agents", "panels": agents::panel_ids() }),
        json!({ "id": "governance", "route": "/governance", "panels": governance::panel_ids() }),
        json!({ "id": "evidence", "route": "/evidence", "panels": evidence::panel_ids() }),
        json!({ "id": "settings", "route": "/settings", "panels": settings::panel_ids() }),
        json!({ "id": "labs", "route": "/labs", "panels": labs::panel_ids() }),
        json!({ "id": "chat", "route": "/chat", "panels": chat::panel_ids() }),
    ]
}
