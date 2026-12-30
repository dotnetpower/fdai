// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[tokio::main]
async fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.first().map(String::as_str) == Some("enroll") {
        let code = fdai_agent::enroll_cli::run_enroll_cli(&raw_args[1..]).await;
        std::process::exit(code);
    }
    if raw_args.first().map(String::as_str) == Some("reconcile") {
        let code = fdai_agent::reconciler::run_reconcile_cli(&raw_args[1..], false).await;
        std::process::exit(code);
    }
    if raw_args.first().map(String::as_str) == Some("daemon") {
        let code = fdai_agent::reconciler::run_reconcile_cli(&raw_args[1..], true).await;
        std::process::exit(code);
    }
    if raw_args.first().map(String::as_str) == Some("verify-image-signatures") {
        let code = fdai_http_runtime::image_signature::run_check_command("fdai-agent", &raw_args[1..]).await;
        std::process::exit(code);
    }
    if raw_args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "fdai-agent {}\n\n\
             Usage:\n  \
             fdai-agent enroll --hub-url <url> --installation-id <id> [--channel DEV|RELEASE_CANDIDATE|RELEASE] [--region <region>] [--dry-run]\n  \
             fdai-agent reconcile --hub-url <url> --installation-id <id> --namespace <ns> --hub-key-id <kid> --hub-public-key-b64 <b64> [--dry-run]\n  \
             fdai-agent daemon --hub-url <url> --installation-id <id> --namespace <ns> --hub-key-id <kid> --hub-public-key-b64 <b64> [--poll-interval-secs <n>]\n  \
             fdai-agent verify-image-signatures <release> <registry> <repository@sha256:digest>...\n  \
             fdai-agent [--host <ip>] [--port <port>] [--check]\n",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }
    fdai_http_runtime::run_standard_service_main(
        fdai_agent::build_service_descriptor(),
        fdai_agent::probe_healthz(),
        fdai_agent::build_service_axum_routes(),
        "agent",
        8024,
        false,
    )
    .await;
}
