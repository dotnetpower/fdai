pub mod access_grants;
pub mod assignments;
pub mod governance;
pub mod handover;
pub mod hil_callback;
pub mod hil_operator_decision;
pub mod hil_teams_callback;
pub mod iam_routes;
pub mod policy_administration;
pub mod report_line_contact;
pub mod report_lines;
pub mod scoped_duties;
pub mod settings;
pub mod slack_handoff;

#[must_use]
pub fn build_migrated_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
        .merge(access_grants::build_axum_router())
        .merge(assignments::build_axum_router())
        .merge(governance::build_axum_router())
        .merge(handover::build_axum_router())
        .merge(hil_callback::build_axum_router())
        .merge(hil_operator_decision::build_axum_router())
        .merge(hil_teams_callback::build_axum_router())
        .merge(iam_routes::build_axum_router())
        .merge(policy_administration::build_axum_router())
        .merge(report_line_contact::build_axum_router())
        .merge(report_lines::build_axum_router())
        .merge(scoped_duties::build_axum_router())
        .merge(settings::build_axum_router())
        .merge(slack_handoff::build_axum_router())
}
