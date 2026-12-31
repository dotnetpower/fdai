// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[tokio::main]
async fn main() {
    // The routes read their configuration when they are built.
    fdai_http_runtime::runtime_settings_store::load_and_watch_from_env().await;
    fdai_http_runtime::access_limits::load_and_watch_from_env().await;
    fdai_http_runtime::run_guarded_service_main(
        fdai_operator_service::build_service_descriptor(),
        fdai_operator_service::probe_healthz(),
        fdai_operator_service::build_service_axum_routes(),
        "operator-service",
        8010,
        true,
        Some(fdai_operator_service::build_dispatcher_route_guard(
            fdai_operator_service::stencil_guard::OperatorStencilGuard::from_current_env(),
        )),
    )
    .await;
}
