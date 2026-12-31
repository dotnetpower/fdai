// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Tests may stop on the first broken assumption; production code keeps the workspace deny rules.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod customer_enrollment;
pub mod customer_installation_release;
pub mod issuer_carrier;
pub mod hub_bootstrap;
pub mod hub_bootstrap_assets;
pub mod hub_bootstrap_cloud;
pub mod hub_bootstrap_egress;
pub mod hub_azure_update;
pub mod hub_azure_update_progress;
pub mod hub_azure_update_lock;
pub mod hub_azure_update_edition;
pub mod hub_azure_update_report;
pub mod hub_azure_update_return;
pub mod hub_restore_drill;
pub mod hub_azure_running_images;
pub mod hub_azure_update_resources;
mod hub_vulnerability_data;
pub mod hub_bootstrap_exec;
pub mod hub_update_exec;
pub mod hub_bootstrap_identity;
pub mod hub_bootstrap_naming;
pub mod hub_bootstrap_ai_model;
pub mod hub_bootstrap_observe;
mod hub_bootstrap_firewall_plan;
pub mod hub_bootstrap_permissions;
pub mod hub_bootstrap_run_report;
pub mod hub_bootstrap_policy_inspector;
pub mod hub_bootstrap_tags;
pub mod hub_bootstrap_whitelist;
pub mod hub_bootstrap_validation;
pub mod hub_catalog;
pub mod hub_catalog_routes;
pub mod hub_edition_routes;
pub mod hub_routes;
pub mod hub_security_helpers;
pub mod hub_route_policy;
pub mod hub_lifecycle_commands;
pub mod hub_installation_admin;
pub mod hub_catalog_tuf;
pub mod hub_rate_limit;
pub mod hub_outbound_http;
pub mod hub_state;
pub mod hub_audit;
pub mod hub_planner;
pub mod hub_state_model;
pub mod hub_state_util;
pub mod hub_store;
pub use fdai_contracts::sse_guard;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubBuildInfo {
    pub version: &'static str,
    pub git_sha: Option<&'static str>,
    pub built_at: &'static str,
    pub revision: Option<String>,
    pub build_label: String,
}

#[must_use]
pub fn format_hub_build_label(version: &str, git_sha: Option<&str>, built_at: &str) -> String {
    if let Some(sha) = git_sha.filter(|s| !s.is_empty()) {
        return format!("v{version} ({sha})");
    }
    if built_at.len() >= 16 {
        let compact = built_at
            .get(..16)
            .map(|s| format!("{}Z", s.replace('T', " ")))
            .unwrap_or_else(|| built_at.to_string());
        return format!("v{version} ({compact})");
    }
    format!("v{version}")
}

#[must_use]
pub fn hub_build_info() -> HubBuildInfo {
    let version = option_env!("FDAI_HUB_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
    let git_sha = option_env!("FDAI_HUB_GIT_SHA").filter(|s| !s.is_empty());
    let built_at = option_env!("FDAI_HUB_BUILD_TIME").unwrap_or("");
    let revision = std::env::var("CONTAINER_APP_REVISION")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let build_label = format_hub_build_label(version, git_sha, built_at);
    HubBuildInfo {
        version,
        git_sha,
        built_at,
        revision,
        build_label,
    }
}

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("hub"),
        entrypoint: String::from("fdai-hub"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    build_service_axum_routes_with_bootstrap(hub_bootstrap::BootstrapDefaults::from_env())
}

pub fn build_service_axum_routes_with_bootstrap(
    defaults: hub_bootstrap::BootstrapDefaults,
) -> fdai_http_runtime::axum::Router {
    hub_routes::build_lifecycle_hub_router_with_bootstrap(defaults)
}

pub fn build_service_axum_routes_with_state_and_bootstrap(
    state: std::sync::Arc<hub_state::LifecycleHubState>,
    defaults: hub_bootstrap::BootstrapDefaults,
) -> fdai_http_runtime::axum::Router {
    let _ = hub_routes::spawn_catalog_update_poller(std::sync::Arc::clone(&state));
    hub_routes::build_lifecycle_hub_router_with_state_and_bootstrap(state, defaults)
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("hub") }
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    #[test]
    fn descriptor_and_sse_drop_cancellation_safety_hold() {
        assert_eq!(build_service_descriptor().validate(), Ok(()));
        let leases = Arc::new(AtomicUsize::new(0));
        { let _g = sse_guard::SseLeaseDropGuard::acquire(Arc::clone(&leases)); assert_eq!(leases.load(Ordering::SeqCst), 1); }
        assert_eq!(leases.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn hub_build_label_formats_sha_or_timestamp_cleanly() {
        assert_eq!(
            format_hub_build_label("0.1.0", Some("1e38e20f"), "2026-12-22T07:10:00Z"),
            "v0.1.0 (1e38e20f)"
        );
        assert_eq!(
            format_hub_build_label("0.1.0", None, "2026-12-22T07:10:00Z"),
            "v0.1.0 (2026-12-22 07:10Z)"
        );
        assert_eq!(format_hub_build_label("0.1.0", None, ""), "v0.1.0");
        let info = hub_build_info();
        assert!(!info.version.is_empty());
        assert!(info.build_label.starts_with('v'));
    }
}
