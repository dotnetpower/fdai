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
    /// Normalizes `/api/v1/operator/...`, `/api/v1/...`, `/v1/...`, and `/internal/...` prefixes.
    /// Returns `None` for always-allowed operational/health/licensing/Lite-core endpoints.
    #[must_use]
    pub fn required_panel_for_path(path: &str) -> Option<&'static str> {
        let normalized = path.trim_end_matches('/');
        if normalized.is_empty()
            || normalized == "/healthz"
            || normalized == "/readyz"
            || normalized == "/metrics"
            || normalized.starts_with("/v1/licensing")
            || normalized.starts_with("/api/v1/licensing")
            || normalized.starts_with("/internal/integrations/slack")
        {
            return None;
        }
        if normalized.starts_with("/internal/document-ingestion") {
            return Some("documents");
        }
        let is_operator_api = normalized.starts_with("/api/v1/operator/");
        let sub = normalized
            .strip_prefix("/api/v1/operator")
            .or_else(|| normalized.strip_prefix("/api/v1"))
            .or_else(|| normalized.strip_prefix("/v1"))
            .unwrap_or(normalized);
        if sub.starts_with("/audit")
            || sub.starts_with("/dashboard")
            || sub.starts_with("/incidents")
            || sub.starts_with("/alerts")
            || sub.starts_with("/resources")
            || sub.starts_with("/settings")
            || sub.starts_with("/notifications")
            || sub.starts_with("/licensing")
        {
            return None;
        }
        // Standard SRE / Governed Execution routes
        if sub.starts_with("/approvals") || sub.starts_with("/hil") {
            return Some("hil-queue");
        }
        if sub.starts_with("/changes") || sub.starts_with("/change-requests") {
            return Some("change-requests");
        }
        if sub.starts_with("/change-calendar") {
            return Some("change-calendar");
        }
        if sub.starts_with("/change-policies") {
            return Some("change-policies");
        }
        if sub.starts_with("/rca") {
            return Some("rca");
        }
        if sub.starts_with("/blast-radius") {
            return Some("blast-radius");
        }
        if sub.starts_with("/promotion-gates") {
            return Some("promotion-gates");
        }
        if sub.starts_with("/workflows") || sub.starts_with("/workflow-builder") {
            return Some("workflow-builder");
        }
        if sub.starts_with("/processes") || sub.starts_with("/remediation") {
            return Some("processes");
        }
        // Full Enterprise / Role-specific routes (Security Shield, FinOps, Knowledge/Documents, GPU, Labs)
        if sub.starts_with("/security/subscription-shield")
            || sub.starts_with("/code-security")
        {
            return Some("code-security");
        }
        if sub.starts_with("/vulnerability-risk") {
            return Some("vulnerability-risk");
        }
        if sub.starts_with("/cost") || sub.starts_with("/finops") {
            return Some("cost-governance");
        }
        if sub.starts_with("/llm-cost") {
            return Some("llm-cost");
        }
        if sub.starts_with("/documents") || sub.starts_with("/ingestion") {
            return Some("documents");
        }
        if sub.starts_with("/knowledge") {
            return Some("knowledge");
        }
        if sub.starts_with("/gpu") {
            return Some("gpu");
        }
        if sub.starts_with("/labs") || sub.starts_with("/chaos") {
            return Some("labs-overview");
        }
        // Fail-closed for any unmapped `/api/v1/operator/*` endpoints under Lite scope.
        if is_operator_api {
            return Some("hil-queue");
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

    /// Returns `true` iff this Operator instance actively enforces a strictly-Lite
    /// (`lite-observe-alert` or a strict subset of its canonical observation-only panels)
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
        assert_eq!(
            lite.check_path("/api/v1/operator/security/subscription-shield/overview"),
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
