pub mod api;
pub mod stencil_workflow_jobs;

#[must_use]
pub fn build_migrated_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
        .merge(api::build_axum_router())
        .merge(stencil_workflow_jobs::build_axum_router())
}
