// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Fail-closed Axum middleware enforcing `FDAI_STENCIL_*` edition/panel boundaries on Operator Service.

use fdai_contracts::console_menu_catalog::{
    all_catalog_panel_ids, locked_catalog_panel_ids, normalize_edition_id, panel_ids_for_edition,
};
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::axum::extract::{Request, State};
use fdai_http_runtime::axum::http::header::{self, HeaderName};
use fdai_http_runtime::axum::http::{Method, StatusCode};
use fdai_http_runtime::axum::middleware::Next;
use fdai_http_runtime::axum::response::{IntoResponse, Response};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Exact paths every edition serves although a longer sibling path belongs to a panel.
const SHARED_PATHS: &[&str] = &[
    "",
    "/healthz",
    "/readyz",
    "/metrics",
    "/iam/self",
    // A signed-in user without a role can ask for Reader access whatever the edition includes.
    "/iam/access-requests/self",
    "/ontology/instances",
    "/ontology/instances/states",
    "/ontology/instances/stream",
    "/runtime/settings",
];

const SHARED_PREFIXES: &[&str] = &[
    "/internal/integrations/slack",
    "/licensing",
    "/audit",
    "/dashboard",
    "/incidents",
    "/alerts",
    "/resources",
    "/settings",
    "/notifications",
];

/// First matching prefix wins, so a longer prefix precedes the shorter one it overlaps.
const PANEL_BY_PREFIX: &[(&str, &str)] = &[
    // Standard SRE / Governed Execution routes
    ("/approvals", "hil-queue"),
    ("/hil", "hil-queue"),
    ("/changes/calendar", "change-calendar"),
    ("/changes", "change-requests"),
    ("/change-requests", "change-requests"),
    ("/change-calendar", "change-calendar"),
    ("/change-policies", "change-policies"),
    ("/rca", "rca"),
    ("/blast-radius", "blast-radius"),
    ("/promotion-gates", "promotion-gates"),
    ("/kpi/promotion-gates", "promotion-gates"),
    ("/workflows", "workflow-builder"),
    ("/workflow-builder", "workflow-builder"),
    ("/views/workflow-apps", "workflow-apps"),
    ("/scheduled-continuations", "workflow-apps"),
    ("/processes", "processes"),
    ("/remediation", "processes"),
    ("/scheduler", "scheduler-runs"),
    ("/background-tasks", "background-tasks"),
    ("/handover", "handover"),
    ("/ontology", "ontology"),
    ("/iam", "settings-iam"),
    ("/access-grants", "settings-iam"),
    // Full Enterprise / Role-specific routes
    ("/security/subscription-shield", "vulnerability-risk"),
    ("/code-security", "code-security"),
    ("/vulnerability-risk", "vulnerability-risk"),
    ("/cost", "cost-governance"),
    ("/finops", "cost-governance"),
    ("/llm-cost", "llm-cost"),
    ("/kpi/llm-cost", "llm-cost"),
    ("/browser-evidence", "browser-evidence"),
    ("/documents", "documents"),
    ("/ingestion", "documents"),
    ("/ocr", "documents"),
    ("/knowledge", "knowledge"),
    ("/policy/revisions", "settings-runtime"),
    ("/gpu", "gpu"),
    ("/change-history", "change-history"),
    ("/labs", "labs"),
    ("/chaos", "labs"),
];

#[derive(Clone, Debug)]
pub struct OperatorStencilGuard {
    pub active: bool,
    pub fail_closed_fallback: bool,
    pub edition: Option<String>,
    pub enabled_panels: BTreeSet<String>,
}

impl OperatorStencilGuard {
    #[must_use]
    pub fn unscoped() -> Self {
        Self {
            active: false,
            fail_closed_fallback: false,
            edition: None,
            enabled_panels: all_catalog_panel_ids()
                .into_iter()
                .map(String::from)
                .collect(),
        }
    }

    #[must_use]
    pub fn from_env_values(
        raw_edition: Option<&str>,
        raw_stencil_id: Option<&str>,
        raw_enabled_panels: Option<&str>,
    ) -> Self {
        let valid: BTreeSet<&str> = all_catalog_panel_ids().into_iter().collect();
        let locked: BTreeSet<String> = locked_catalog_panel_ids()
            .into_iter()
            .map(String::from)
            .collect();

        let ed_token = raw_edition
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| raw_stencil_id.map(str::trim).filter(|s| !s.is_empty()));
        let panels_csv = raw_enabled_panels.map(str::trim).filter(|s| !s.is_empty());

        if ed_token.is_none() && panels_csv.is_none() {
            return Self::unscoped();
        }

        let mut enabled: BTreeSet<String> = valid.iter().map(|s| String::from(*s)).collect();
        let mut resolved_ed: Option<String> = None;

        if let Some(tok) = ed_token {
            if let Some(canon) = normalize_edition_id(tok) {
                resolved_ed = Some(String::from(canon));
                if let Some(ed_panels) = panel_ids_for_edition(canon) {
                    let set: BTreeSet<String> = ed_panels.into_iter().map(String::from).collect();
                    enabled = enabled.intersection(&set).cloned().collect();
                }
            } else if panels_csv.is_none() {
                // Unknown edition without explicit panel allowlist fails closed to locked panels only.
                return Self {
                    active: true,
                    fail_closed_fallback: true,
                    edition: Some(String::from("fail-closed-unknown-edition")),
                    enabled_panels: locked,
                };
            } else {
                resolved_ed = Some(tok.to_string());
            }
        }

        if let Some(csv) = panels_csv {
            let mut chosen = BTreeSet::new();
            for item in csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if valid.contains(item) {
                    chosen.insert(item.to_string());
                } else {
                    return Self {
                        active: true,
                        fail_closed_fallback: true,
                        edition: resolved_ed.or_else(|| Some(String::from("fail-closed-invalid-panels"))),
                        enabled_panels: locked,
                    };
                }
            }
            if chosen.is_empty() {
                return Self {
                    active: true,
                    fail_closed_fallback: true,
                    edition: resolved_ed,
                    enabled_panels: locked,
                };
            }
            enabled = enabled.intersection(&chosen).cloned().collect();
        }

        for req in locked {
            enabled.insert(req);
        }

        Self {
            active: true,
            fail_closed_fallback: false,
            edition: resolved_ed,
            enabled_panels: enabled,
        }
    }

    #[must_use]
    pub fn from_current_env() -> Self {
        let ed = std::env::var("FDAI_STENCIL_EDITION").ok();
        let id = std::env::var("FDAI_STENCIL_ID").ok();
        let panels = std::env::var("FDAI_STENCIL_ENABLED_PANELS").ok();
        Self::from_env_values(ed.as_deref(), id.as_deref(), panels.as_deref())
    }

    /// Maps an Operator API path to its owning Console panel ID when gated by an edition/stencil.
    /// Normalizes `/api/v1/operator/...`, `/api/v1/...`, `/v1/...`, and `/api/...` prefixes plus
    /// repeated slashes, matching how the runtime dispatcher resolves the path.
    /// Returns `None` for operational, licensing, and sign-in endpoints and for sources that
    /// observation-only (Lite) pages share.
    #[must_use]
    pub fn required_panel_for_path(path: &str) -> Option<&'static str> {
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let normalized = format!("/{}", segments.join("/"));
        if normalized.starts_with("/internal/document-ingestion") {
            return Some("documents");
        }
        let is_operator_api = normalized.starts_with("/api/v1/operator/");
        let sub = ["/api/v1/operator", "/api/v1", "/v1", "/api"]
            .iter()
            .find_map(|prefix| {
                normalized
                    .strip_prefix(prefix)
                    .filter(|rest| rest.is_empty() || rest.starts_with('/'))
            })
            .unwrap_or(&normalized);
        if SHARED_PATHS.contains(&sub) || SHARED_PREFIXES.iter().any(|p| sub.starts_with(p)) {
            return None;
        }
        PANEL_BY_PREFIX
            .iter()
            .find(|(prefix, _)| sub.starts_with(prefix))
            .map(|(_, panel)| *panel)
            // Fail-closed for any unmapped `/api/v1/operator/*` endpoints under Lite scope.
            .or(is_operator_api.then_some("hil-queue"))
    }

    pub fn check_path(&self, path: &str) -> Result<(), &'static str> {
        self.check(Self::required_panel_for_path(path))
    }

    /// Method-aware check: several Lite settings pages read `/runtime/settings`, but only the
    /// runtime settings panel may change it.
    pub fn check_request(&self, method: &Method, path: &str) -> Result<(), &'static str> {
        let is_read = matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS);
        if !is_read && path.trim_matches('/').ends_with("runtime/settings") {
            return self.check(Some("settings-runtime"));
        }
        self.check_path(path)
    }

    fn check(&self, required: Option<&'static str>) -> Result<(), &'static str> {
        match required {
            Some(panel) if self.active && !self.enabled_panels.contains(panel) => Err(panel),
            _ => Ok(()),
        }
    }

    /// Returns the fail-closed 403 when this edition excludes the panel that owns the request.
    #[must_use]
    pub fn refusal(&self, method: &Method, path: &str) -> Option<Response> {
        let panel = self.check_request(method, path).err()?;
        let edition = self.edition.as_deref().unwrap_or("stencil");
        let body = format!(
            "{{\"error\":\"stencil_panel_disabled\",\"panel\":\"{panel}\",\"edition\":\"{edition}\"}}"
        );
        Some(
            Response::builder()
                .status(StatusCode::FORBIDDEN)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::CACHE_CONTROL, "no-store")
                .header(HeaderName::from_static("x-content-type-options"), "nosniff")
                .header(HeaderName::from_static("x-fdai-stencil-enforcement"), "fail-closed")
                .body(Body::from(body))
                .unwrap_or_else(|_| StatusCode::FORBIDDEN.into_response()),
        )
    }

    /// Returns `true` iff this Operator instance actively enforces a strictly-Lite
    /// (`lite-observe-alert` or a strict subset of its canonical panel allowlist)
    /// stencil guard, excluding fail-closed invalid-config fallbacks.
    #[must_use]
    pub fn is_watermark_free_lite(&self) -> bool {
        self.active
            && !self.fail_closed_fallback
            && fdai_contracts::console_menu_catalog::is_panel_set_within_lite(&self.enabled_panels)
    }
}

pub async fn stencil_guard_middleware(
    State(guard): State<Arc<OperatorStencilGuard>>,
    req: Request,
    next: Next,
) -> Response {
    // fdai-ignore: fdai-ql/hot-causal-zero-shot-cmdi reason=method and path only choose whether to refuse, and the service starts no commands
    if let Some(refused) = guard.refusal(req.method(), req.uri().path()) {
        return refused;
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lite_blocks_enterprise_and_standard_routes_while_allowing_core_and_licensing() {
        let lite = OperatorStencilGuard::from_env_values(Some("lite-observe-alert"), None, None);
        assert!(lite.active);
        assert_eq!(lite.check_path("/healthz"), Ok(()));
        assert_eq!(lite.check_path("/v1/licensing/notice"), Ok(()));
        assert_eq!(lite.check_path("/v1/incidents"), Ok(()));
        assert_eq!(lite.check_path("/v1/cost/summary"), Err("cost-governance"));
        assert_eq!(lite.check_path("/v1/documents/upload"), Err("documents"));
        assert_eq!(lite.check_path("/v1/approvals/pending"), Err("hil-queue"));
        assert_eq!(
            lite.check_path("/api/v1/operator/security/subscription-shield/overview"),
            Ok(())
        );
        assert_eq!(
            lite.check_path("/api/v1/operator/code-security/scans"),
            Err("code-security")
        );
        assert_eq!(
            lite.check_path("/internal/document-ingestion/channel-attachments/v1/admissions"),
            Err("documents")
        );
        assert_eq!(
            lite.check_path("/api/v1/operator/unmapped-enterprise-feature"),
            Err("hil-queue")
        );
        assert_eq!(
            lite.check_path("/internal/integrations/slack/alerts/dispatch"),
            Ok(())
        );
    }

    #[test]
    fn full_enterprise_and_unscoped_allow_all_routes() {
        let ent = OperatorStencilGuard::from_env_values(Some("full-enterprise"), None, None);
        assert!(ent.active);
        assert_eq!(ent.check_path("/v1/cost/summary"), Ok(()));
        assert_eq!(ent.check_path("/v1/documents/upload"), Ok(()));
        assert_eq!(ent.check_path("/v1/approvals/pending"), Ok(()));
        assert_eq!(
            ent.check_path("/api/v1/operator/security/subscription-shield/overview"),
            Ok(())
        );
        assert_eq!(
            ent.check_path("/internal/document-ingestion/channel-attachments/v1/admissions"),
            Ok(())
        );

        let unscoped = OperatorStencilGuard::from_env_values(None, None, None);
        assert!(!unscoped.active);
        assert_eq!(unscoped.check_path("/v1/cost/summary"), Ok(()));
    }

    #[test]
    fn every_mapped_panel_exists_in_the_menu_catalog() {
        let known = all_catalog_panel_ids();
        for (prefix, panel) in PANEL_BY_PREFIX {
            assert!(known.contains(panel), "{prefix} maps to unknown panel {panel}");
        }
        assert!(known.contains(&"settings-runtime"));
    }

    #[test]
    fn equivalent_spellings_of_a_path_share_one_decision() {
        let lite = OperatorStencilGuard::from_env_values(Some("lite-observe-alert"), None, None);
        for path in ["/hil-queue", "/api/hil-queue", "/api//hil-queue", "//hil-queue/", "/v1/hil-queue"] {
            assert_eq!(lite.check_path(path), Err("hil-queue"), "{path}");
        }
    }

    #[test]
    fn lite_reads_runtime_settings_but_cannot_change_them() {
        let lite = OperatorStencilGuard::from_env_values(Some("lite-observe-alert"), None, None);
        assert_eq!(lite.check_request(&Method::GET, "/runtime/settings"), Ok(()));
        for path in ["/runtime/settings", "/api/runtime/settings", "/api//runtime/settings/"] {
            assert_eq!(lite.check_request(&Method::PUT, path), Err("settings-runtime"), "{path}");
        }
    }

    #[test]
    fn lite_serves_the_same_access_administration_as_enterprise() {
        let lite = OperatorStencilGuard::from_env_values(Some("lite-observe-alert"), None, None);
        let enterprise = OperatorStencilGuard::from_env_values(Some("full-enterprise"), None, None);
        for (method, path) in [
            (Method::GET, "/iam"),
            (Method::GET, "/iam/self"),
            (Method::GET, "/iam/directory/users"),
            (Method::GET, "/iam/directory/roster"),
            (Method::GET, "/iam/assignments"),
            (Method::POST, "/iam/assignment-cases"),
            (Method::POST, "/iam/assignment-cases/case-1/review"),
            (Method::POST, "/iam/access-requests"),
            (Method::POST, "/iam/access-requests/self"),
            (Method::POST, "/iam/access-requests/req-1/decision"),
            (Method::POST, "/access-grants/req-1/decision"),
        ] {
            assert_eq!(lite.check_request(&method, path), Ok(()), "{method} {path}");
            assert_eq!(enterprise.check_request(&method, path), Ok(()), "{method} {path}");
        }
        assert_eq!(lite.check_path("/approvals/pending"), Err("hil-queue"));
        assert!(lite.is_watermark_free_lite());
    }

    #[test]
    fn a_stencil_without_iam_still_accepts_a_first_access_request() {
        let custom = OperatorStencilGuard::from_env_values(
            None,
            Some("custom-ops"),
            Some("audit,dashboard,settings-general"),
        );
        assert_eq!(custom.check_path("/iam"), Err("settings-iam"));
        assert_eq!(custom.check_path("/iam/access-requests"), Err("settings-iam"));
        assert_eq!(custom.check_path("/iam/access-requests/self"), Ok(()));
    }

    #[test]
    fn unknown_edition_fails_closed() {
        let bad = OperatorStencilGuard::from_env_values(Some("spoofed-edition"), None, None);
        assert!(bad.active);
        assert_eq!(bad.check_path("/v1/cost/summary"), Err("cost-governance"));
        assert_eq!(bad.check_path("/v1/licensing/notice"), Ok(()));
        assert!(!bad.is_watermark_free_lite());
    }

    #[test]
    fn watermark_free_lite_holds_only_for_active_strictly_lite_stencils() {
        let lite = OperatorStencilGuard::from_env_values(Some("lite-observe-alert"), None, None);
        assert!(lite.is_watermark_free_lite());

        let custom_lite = OperatorStencilGuard::from_env_values(
            None,
            Some("custom-lite"),
            Some("dashboard,audit,settings-general,incidents"),
        );
        assert!(custom_lite.is_watermark_free_lite());

        let custom_elevated = OperatorStencilGuard::from_env_values(
            None,
            Some("custom-elevated"),
            Some("dashboard,audit,settings-general,hil-queue"),
        );
        assert!(!custom_elevated.is_watermark_free_lite());

        let ent = OperatorStencilGuard::from_env_values(Some("full-enterprise"), None, None);
        assert!(!ent.is_watermark_free_lite());

        let std_sre = OperatorStencilGuard::from_env_values(Some("standard-sre"), None, None);
        assert!(!std_sre.is_watermark_free_lite());

        let unscoped = OperatorStencilGuard::unscoped();
        assert!(!unscoped.is_watermark_free_lite());

        let invalid_panels = OperatorStencilGuard::from_env_values(
            None,
            Some("custom-bad"),
            Some("nonexistent-panel"),
        );
        assert!(!invalid_panels.is_watermark_free_lite());
    }
}
