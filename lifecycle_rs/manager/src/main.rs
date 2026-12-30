// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[tokio::main]
async fn main() {
    fdai_http_runtime::run_standard_service_main(
        fdai_manager::build_service_descriptor(),
        fdai_manager::probe_healthz(),
        fdai_manager::build_service_axum_routes(),
        "manager",
        8023,
        false,
    )
    .await;
}
