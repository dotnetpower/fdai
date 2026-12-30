// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[tokio::main]
async fn main() {
    fdai_http_runtime::run_standard_service_main(
        fdai_system_knowledge_service::build_service_descriptor(),
        fdai_system_knowledge_service::probe_healthz(),
        fdai_system_knowledge_service::build_service_axum_routes(),
        "system-knowledge-service",
        8016,
        false,
    )
    .await;
}
