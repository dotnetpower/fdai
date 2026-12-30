// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Component Catalog domain (`/components` v1 catalog, `/components-v2` component studio).

use axum::{extract::State, response::Response, routing::get, Router};
use serde_json::json;

use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/components", get(page_components))
        .route("/components-v2", get(page_components_v2))
}

async fn page_components(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("components");
    let html = crate::shell::finalize_v1_html_with_stencil(
        &tpl,
        "components",
        "components",
        &state.operator_url,
        json!({ "catalog": true }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

/// Serves the v2 editorial component studio. The v1 catalog stays untouched at `/components`
/// so both versions can be compared side by side.
async fn page_components_v2(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("components_v2");
    let html = crate::shell::finalize_v1_html_with_stencil(
        &tpl,
        "components_v2",
        "components-v2",
        &state.operator_url,
        json!({ "catalog": true, "catalogVersion": 2 }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use crate::{build_router, db::DbHandle, template_loader::embedded_domain_html, AppState};

    fn offline_state() -> AppState {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut state = AppState::from_repo_root(root, "http://127.0.0.1:1".to_string());
        state.db = DbHandle::from_dsn_opt(None, false);
        state
    }

    #[tokio::test]
    async fn components_v2_route_serves_studio_and_preserves_v1_route(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let app = build_router(offline_state());

        let v1_resp = app
            .clone()
            .oneshot(Request::builder().uri("/components").body(Body::empty())?)
            .await?;
        assert_eq!(v1_resp.status(), StatusCode::OK);
        let v1_html = String::from_utf8(v1_resp.into_body().collect().await?.to_bytes().to_vec())?;
        assert!(v1_html.contains("컴포넌트 카탈로그"));
        assert!(v1_html.contains("\"canonicalPath\":\"/components\""));
        assert!(!v1_html.contains("컴포넌트 스튜디오"));

        let v2_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/components-v2")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(v2_resp.status(), StatusCode::OK);
        let v2_html = String::from_utf8(v2_resp.into_body().collect().await?.to_bytes().to_vec())?;

        // Header contract: v1 comparison link, dashboard return link, theme, search, density.
        assert!(v2_html.contains("컴포넌트 스튜디오"));
        assert!(v2_html.contains("class=\"v2-link-btn\" href=\"/components\""));
        assert!(v2_html.contains("class=\"v2-back\" href=\"/overview/dashboard\""));
        assert!(v2_html.contains("id=\"v2ThemeBtn\""));
        assert!(v2_html.contains("id=\"v2Search\""));
        assert!(v2_html.contains("data-density-set=\"comfortable\""));
        assert!(v2_html.contains("data-density-set=\"compact\""));

        // finalize_v1_html injection contract: bootstrap + i18n right before the single </body>.
        assert!(v2_html.contains("window.__FDAI_V1_BOOTSTRAP__="));
        assert!(v2_html.contains("\"canonicalPath\":\"/components-v2\""));
        assert!(v2_html.contains("\"catalogVersion\":2"));
        assert!(v2_html.contains("data-locale"));
        assert_eq!(v2_html.matches("</body>").count(), 1);
        let i18n_at = v2_html.rfind("/assets/fdai-console-i18n.js");
        let body_end = v2_html.rfind("</body>");
        assert!(i18n_at.is_some() && body_end.is_some());
        assert!(
            i18n_at < body_end,
            "i18n runtime must be injected before </body>"
        );
        Ok(())
    }

    #[test]
    fn components_templates_use_pure_rust_inventory_and_webgl_specimens() {
        let v1 = embedded_domain_html("components");
        assert_eq!(
            v1.matches(".tsx").count(),
            0,
            "v1 catalog must have zero legacy .tsx references"
        );
        assert!(v1.contains("PURE_RUST_INV_TOTAL = 198"));
        assert!(v1.contains("catLinWebglCanvas"));
        assert!(v1.contains("catKgCanvas"));
        assert!(v1.contains("catScatterWebglCanvas"));
        assert!(v1.contains("catThreatMapWebglCanvas"));
        assert!(v1.contains("catRuntimeMissingRoot"));
        assert!(v1.contains("catChatStudioRoot"));
        assert!(v1.contains("catLiveMonitoringRoot"));
        assert!(v1.contains("catTablesCatalogRoot"));
        assert!(v1.contains("catCardsCatalogRoot"));
        assert!(v1.contains("/agent-icons/odin.svg"));

        let tpl = embedded_domain_html("components_v2");
        assert_eq!(tpl.matches("<section class=\"v2-sec\"").count(), 23);
        assert_eq!(tpl.matches("class=\"v2-toc-link\"").count(), 23);
        assert_eq!(
            tpl.matches(".tsx").count(),
            0,
            "v2 studio must have zero legacy .tsx references"
        );
        assert!(tpl.contains("PURE_RUST_INV_TOTAL = 198"));
        assert!(tpl.contains("catLinWebglCanvas"));
        assert!(tpl.contains("catKgCanvas"));
        assert!(tpl.contains("catScatterWebglCanvas"));
        assert!(tpl.contains("catThreatMapWebglCanvas"));
        assert!(tpl.contains("catRuntimeMissingRoot"));
        assert!(tpl.contains("catChatStudioRoot"));
        assert!(tpl.contains("catLiveMonitoringRoot"));
        assert!(tpl.contains("catTablesCatalogRoot"));
        assert!(tpl.contains("catCardsCatalogRoot"));
        assert!(tpl.contains("/agent-icons/odin.svg"));
        for section_id in [
            "sec-summary",
            "sec-forms",
            "sec-deck",
            "sec-chat-studio",
            "sec-tokens",
            "sec-shell",
            "sec-primitives",
            "sec-tables",
            "sec-cards",
            "sec-states",
            "sec-charts",
            "sec-webgl",
            "sec-live-monitoring",
            "sec-attention",
            "sec-workbench",
            "sec-tooltip",
            "sec-advisor",
            "sec-change",
            "sec-calm",
            "sec-canvas",
            "sec-runtime",
            "sec-inventory",
            "sec-control-plane-v3",
        ] {
            assert!(
                tpl.contains(&format!("id=\"{section_id}\"")),
                "missing section {section_id}"
            );
            assert!(
                tpl.contains(&format!("href=\"#{section_id}\"")),
                "missing TOC link for {section_id}"
            );
        }
        // Command Deck mini preview vocabulary.
        for needle in [
            "실시간 참조 리본",
            "참조 중인 내용",
            "참조한 내용",
            "Run record",
            "IQL",
            "출처 · 참고 자료",
            "확인 자료",
        ] {
            assert!(tpl.contains(needle), "missing Command Deck term {needle}");
        }
    }

    #[test]
    fn components_v2_template_keeps_quality_motion_and_security_invariants() {
        let tpl = embedded_domain_html("components_v2");

        // Typography floor: every declared font size is in px and at least 12px.
        let mut sizes = 0_usize;
        for part in tpl.split("font-size:").skip(1) {
            let value = part.trim_start();
            let digits: String = value
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let px: f32 = digits.parse().unwrap_or(0.0);
            assert!(
                value[digits.len()..].starts_with("px"),
                "font-size must use px"
            );
            assert!(px >= 12.0, "font-size below the 12px floor: {px}");
            sizes += 1;
        }
        assert!(sizes > 50);
        assert!(tpl.contains("font-size: 14px; line-height: 1.6;"));

        // Motion: no frame loop, no unbounded animation, reduced motion and background-tab guards.
        assert!(!tpl.contains("requestAnimationFrame"));
        assert!(!tpl.contains("infinite"));
        assert!(!tpl.contains("setInterval"));
        assert!(tpl.contains("@media (prefers-reduced-motion: reduce)"));
        assert!(tpl.contains(":root[data-fx-paused] *"));
        assert!(tpl.contains("animation: none !important"));
        assert!(tpl.contains("visibilitychange"));
        assert!(tpl.contains("scrollbar-width: thin"));
        assert!(tpl.contains("overflow-x: clip"));

        // Security: self-contained, DOM APIs only for dynamic text.
        assert!(!tpl.contains("https://"));
        assert_eq!(
            tpl.matches("http://").count(),
            tpl.matches("http://www.w3.org/2000/svg").count()
        );
        assert!(!tpl.contains(".innerHTML ="));
        assert!(!tpl.contains("insertAdjacentHTML"));
        assert!(!tpl.contains("document.write"));
        assert!(tpl.contains("/brand/fdai-favicon.svg"));

        // The live pulse pill mounts next to the shared data-mode group; the studio keeps only
        // a labelled specimen so no live indicator or frame loop is attached to this page.
        assert!(!tpl.contains("aria-label=\"데이터 모드\""));
        assert_eq!(tpl.matches("</body>").count(), 1);
    }

    #[test]
    fn components_templates_have_valid_thead_and_wave8_section() {
        let tpl = embedded_domain_html("components");
        let tpl_v2 = embedded_domain_html("components_v2");
        assert!(
            !tpl.contains("<th scope=\"col\"ead>"),
            "components.html must not contain malformed thead tag"
        );
        assert!(
            !tpl_v2.contains("<th scope=\"col\"ead>"),
            "components_v2.html must not contain malformed thead tag"
        );
        assert!(
            tpl.contains("id=\"sec-wave8-elegance\""),
            "components.html must document Wave 8 primitives"
        );
        assert!(
            tpl.contains("fdai-skip-link"),
            "components.html must expose accessible skip link"
        );
    }
}
