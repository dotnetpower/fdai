pub mod conversation;
pub mod iam;

#[must_use]
pub fn build_migrated_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
        .merge(conversation::build_migrated_router())
        .merge(iam::build_migrated_router())
}
