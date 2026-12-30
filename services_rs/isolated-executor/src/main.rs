// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[tokio::main]
async fn main() {
    fdai_http_runtime::run_standard_service_main(
        fdai_isolated_executor::build_service_descriptor(),
        fdai_isolated_executor::probe_healthz(),
        fdai_isolated_executor::build_service_axum_routes(),
        "isolated-executor",
        8013,
        false,
    )
    .await;
}
