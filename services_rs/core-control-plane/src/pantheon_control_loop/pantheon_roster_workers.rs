//! Reports which of the 15 Pantheon agents have a running event handler.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::*;

const AGENTS_WITH_HANDLERS: &[&str] = &["Huginn", "Forseti", "Saga"];
const AGENTS_WITHOUT_HANDLERS: &[&str] = &[
    "Odin", "Thor", "Heimdall", "Vidar", "Var", "Bragi", "Mimir", "Muninn", "Norns", "Njord",
    "Freyr", "Loki",
];

/// Counting an event is not work, so an agent appears as active only when it has a handler.
#[must_use]
pub fn roster_json() -> Value {
    json!({
        "active_agents": AGENTS_WITH_HANDLERS,
        "not_running_agents": AGENTS_WITHOUT_HANDLERS,
        "total_active_event_agents": AGENTS_WITH_HANDLERS.len(),
        "execution_authority": false,
    })
}

pub fn build_pantheon_roster_routes() -> Router {
    Router::new().route(
        "/internal/pantheon/roster",
        get(|| async { (StatusCode::OK, fdai_http_runtime::axum::Json(roster_json())) }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roster_lists_all_fifteen_agents_and_counts_only_running_ones() {
        let roster = roster_json();
        assert_eq!(roster["total_active_event_agents"], 3);
        assert_eq!(AGENTS_WITH_HANDLERS.len() + AGENTS_WITHOUT_HANDLERS.len(), 15);
    }
}
