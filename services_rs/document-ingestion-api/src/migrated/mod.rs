pub mod cloud_knowledge;
pub mod channel_attachment_http;
pub mod http;

#[must_use]
pub fn build_migrated_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
        .merge(channel_attachment_http::build_axum_router())
        .merge(http::build_axum_router())
        .merge(cloud_knowledge::build_migrated_router())
}
