// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[tokio::main]
async fn main() {
    fdai_http_runtime::run_standard_service_main(
        fdai_document_ingestion_api::build_service_descriptor(),
        fdai_document_ingestion_api::probe_healthz(),
        fdai_document_ingestion_api::build_service_axum_routes(),
        "document-ingestion-api",
        8011,
        false,
    )
    .await;
}
