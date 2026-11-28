//! Component Catalog domain (`/components`).

use axum::{extract::State, response::Response, routing::get, Router};
use serde_json::json;

use crate::{
    shell::{finalize_v4_html, html_response},
    AppState,
};

const TEMPLATE: &str = crate::template_loader::EMBEDDED_COMPONENTS;

pub fn router() -> Router<AppState> {
    Router::new().route("/components", get(page_components))
}

async fn page_components(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("components");
    let html = finalize_v4_html(
        &tpl,
        "components",
        "components",
        &state.operator_url,
        json!({ "catalog": true }),
    );
    html_response(html)
}
