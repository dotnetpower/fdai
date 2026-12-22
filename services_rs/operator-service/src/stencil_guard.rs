//! Fail-closed Axum middleware enforcing `FDAI_STENCIL_*` edition/panel boundaries on Operator Service.

use fdai_contracts::console_menu_catalog::{
    all_catalog_panel_ids, locked_catalog_panel_ids, normalize_edition_id, panel_ids_for_edition,
};
use fdai_http_runtime::axum::body::Body;
use fdai_http_runtime::axum::extract::{Request, State};
use fdai_http_runtime::axum::http::header::{self, HeaderName};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::middleware::Next;
use fdai_http_runtime::axum::response::Response;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct OperatorStencilGuard {
    pub active: bool,
    pub edition: Option<String>,
    pub enabled_panels: BTreeSet<String>,
}

impl OperatorStencilGuard {
    #[must_use]
    pub fn unscoped() -> Self {
        Self {
            active: false,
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
                        edition: resolved_ed.or_else(|| Some(String::from("fail-closed-invalid-panels"))),
                        enabled_panels: locked,
                    };
                }
            }
            if chosen.is_empty() {
                return Self {
                    active: true,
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
    /// Returns `None` for always-allowed operational/health/licensing/core endpoints.
    #[must_use]
    pub fn required_panel_for_path(path: &str) -> Option<&'static str> {
        let normalized = path.trim_end_matches('/');
        if normalized.is_empty()
            || normalized == "/healthz"
            || normalized == "/readyz"
            || normalized == "/metrics"
            || normalized.starts_with("/v1/licensing")
            || normalized.starts_with("/v1/audit")
            || normalized.starts_with("/v1/dashboard")
            || normalized.starts_with("/v1/incidents")
            || normalized.starts_with("/v1/alerts")
        {
            return None;
        }
        // Standard SRE / Governed Execution routes
        if normalized.starts_with("/v1/approvals") || normalized.starts_with("/v1/hil") {
            return Some("hil-queue");
        }
        if normalized.starts_with("/v1/changes") || normalized.starts_with("/v1/change-requests") {
            return Some("change-requests");
        }
        if normalized.starts_with("/v1/change-calendar") {
            return Some("change-calendar");
        }
        if normalized.starts_with("/v1/change-policies") {
            return Some("change-policies");
        }
        if normalized.starts_with("/v1/rca") {
            return Some("rca");
        }
        if normalized.starts_with("/v1/blast-radius") {
            return Some("blast-radius");
        }
        if normalized.starts_with("/v1/promotion-gates") {
            return Some("promotion-gates");
        }
        if normalized.starts_with("/v1/workflows") || normalized.starts_with("/v1/workflow-builder") {
            return Some("workflow-builder");
        }
        if normalized.starts_with("/v1/processes") || normalized.starts_with("/v1/remediation") {
            return Some("processes");
        }
        // Full Enterprise routes (FinOps, Knowledge/Documents, Code Security, GPU, Labs)
        if normalized.starts_with("/v1/cost") || normalized.starts_with("/v1/finops") {
            return Some("cost-governance");
        }
        if normalized.starts_with("/v1/llm-cost") {
            return Some("llm-cost");
        }
        if normalized.starts_with("/v1/documents") || normalized.starts_with("/v1/ingestion") {
            return Some("documents");
        }
        if normalized.starts_with("/v1/knowledge") {
            return Some("knowledge");
        }
        if normalized.starts_with("/v1/code-security") {
            return Some("code-security");
        }
        if normalized.starts_with("/v1/vulnerability-risk") {
            return Some("vulnerability-risk");
        }
        if normalized.starts_with("/v1/gpu") {
            return Some("gpu");
        }
        if normalized.starts_with("/v1/labs") || normalized.starts_with("/v1/chaos") {
            return Some("labs-overview");
        }
        None
    }

    pub fn check_path(&self, path: &str) -> Result<(), &'static str> {
        if !self.active {
            return Ok(());
        }
        if let Some(panel) = Self::required_panel_for_path(path) {
            if !self.enabled_panels.contains(panel) {
                return Err(panel);
            }
        }
        Ok(())
    }
}

pub async fn stencil_guard_middleware(
    State(guard): State<Arc<OperatorStencilGuard>>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    if let Err(panel) = guard.check_path(path) {
        let edition = guard.edition.as_deref().unwrap_or("stencil");
        let body = format!(
            "{{\"error\":\"stencil_panel_disabled\",\"panel\":\"{panel}\",\"edition\":\"{edition}\"}}"
        );
        return Response::builder()
            .status(StatusCode::FORBIDDEN)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::CACHE_CONTROL, "no-store")
            .header(HeaderName::from_static("x-content-type-options"), "nosniff")
            .header(HeaderName::from_static("x-fdai-stencil-enforcement"), "fail-closed")
            .body(Body::from(body))
            .unwrap_or_else(|_| Response::new(Body::empty()));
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
    }

    #[test]
    fn full_enterprise_and_unscoped_allow_all_routes() {
        let ent = OperatorStencilGuard::from_env_values(Some("full-enterprise"), None, None);
        assert!(ent.active);
        assert_eq!(ent.check_path("/v1/cost/summary"), Ok(()));
        assert_eq!(ent.check_path("/v1/documents/upload"), Ok(()));
        assert_eq!(ent.check_path("/v1/approvals/pending"), Ok(()));

        let unscoped = OperatorStencilGuard::from_env_values(None, None, None);
        assert!(!unscoped.active);
        assert_eq!(unscoped.check_path("/v1/cost/summary"), Ok(()));
    }

    #[test]
    fn unknown_edition_fails_closed() {
        let bad = OperatorStencilGuard::from_env_values(Some("spoofed-edition"), None, None);
        assert!(bad.active);
        assert_eq!(bad.check_path("/v1/cost/summary"), Err("cost-governance"));
        assert_eq!(bad.check_path("/v1/licensing/notice"), Ok(()));
    }
}
