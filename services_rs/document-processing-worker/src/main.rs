#[tokio::main]
async fn main() {
    fdai_http_runtime::run_standard_service_main(
        fdai_document_processing_worker::build_service_descriptor(),
        fdai_document_processing_worker::probe_healthz(),
        fdai_document_processing_worker::build_service_http_router(),
        fdai_document_processing_worker::build_service_axum_routes(),
        "document-processing-worker",
        8012,
        false,
    )
    .await;
}
