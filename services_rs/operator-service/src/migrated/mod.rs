pub mod families;
pub mod analyzer_lifecycle_projection;
pub mod assignment_notice;
pub mod postgres_iam_access_projection;
pub mod routes;

#[must_use]
pub fn build_migrated_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
        .merge(routes::build_axum_router())
        .merge(families::build_migrated_router())
}
