// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Axum binary for FDAI Console v1 (`fdai-console-v1`).
//! Default bind: 127.0.0.1:5290 (keeps existing console/ untouched on :5273).

use fdai_console_v1::serve::{serve_until, OPEN_REQUEST_GRACE};
use fdai_console_v1::{build_router, domains, AppState};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

fn detect_repo_root() -> PathBuf {
    if let Ok(env_root) = std::env::var("FDAI_REPO_ROOT") {
        let p = PathBuf::from(env_root);
        if p.is_dir() {
            return p;
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for anc in cwd.ancestors() {
            if anc.join("Cargo.toml").is_file() && anc.join("console_rs").is_dir() {
                return anc.to_path_buf();
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Some screens join several large queries in one request. The 2 MiB default overflowed there, and a
/// stack overflow ends the whole process, not just the request. Unused stack costs no memory.
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

/// Time that background work gets to finish once the server has ended.
const BACKGROUND_WORK_GRACE: Duration = Duration::from_secs(2);

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // The closed process of a calculation. It starts nothing else of the Console.
    if std::env::args().nth(1).is_some_and(|argument| argument == fdai_calculation::ARGUMENT) {
        let ended = fdai_calculation::inside();
        return if ended == std::process::ExitCode::SUCCESS { Ok(()) } else { Err("the calculation has no result".into()) };
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(WORKER_STACK_BYTES)
        .build()?;
    // Spawned so that startup code also runs on a worker with the larger stack.
    let ended = runtime.block_on(async { tokio::spawn(run()).await });
    // Dropping the runtime would wait for background work, such as a code scan, however long it takes.
    runtime.shutdown_timeout(BACKGROUND_WORK_GRACE);
    ended?
}

/// `--check-code [--base <commit>]`: the pull request check. It needs no database and no server.
async fn check_code(args: &[String]) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let base = match args {
        [] => None,
        [flag, base] if flag == "--base" => Some(base.as_str()),
        _ => return Err("usage: --check-code [--base <commit>]".into()),
    };
    let check = fdai_console_v1::repos::code_security_enterprise::check_code_tree(
        &detect_repo_root(),
        base,
    )
    .await?;
    for (label, lines) in
        [("finding", &check.findings), ("not checked", &check.gaps), ("known", &check.known)]
    {
        lines.iter().for_each(|line| println!("{label}: {line}"));
    }
    if !check.passed() {
        return Err(format!(
            "code security check: {} finding(s), {} gap(s)",
            check.findings.len(),
            check.gaps.len()
        )
        .into());
    }
    println!("code security check ok");
    Ok(())
}

async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut host = fdai_console_v1::env_var_console("FDAI_CONSOLE_V1_HOST")
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let mut port: u16 = fdai_console_v1::env_var_console("FDAI_CONSOLE_V1_PORT")
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(5290);
    let mut operator_url =
        std::env::var("FDAI_OPERATOR_URL").unwrap_or_else(|_| "http://127.0.0.1:8010".to_string());
    let mut check_only = false;

    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|arg| arg == "--check-code") {
        return check_code(&args[2..]).await;
    }
    let mut i = 1_usize;
    while i < args.len() {
        match args[i].as_str() {
            "--host" if i + 1 < args.len() => {
                host = args[i + 1].clone();
                i += 2;
            }
            "--port" if i + 1 < args.len() => {
                if let Ok(p) = args[i + 1].parse::<u16>() {
                    port = p;
                }
                i += 2;
            }
            "--operator-url" if i + 1 < args.len() => {
                operator_url = args[i + 1].clone();
                i += 2;
            }
            "--check" => {
                check_only = true;
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    let repo_root = detect_repo_root();
    let stencil_policy = fdai_console_v1::stencil::StencilPolicy::from_current_env_checked()
        .map_err(|err| format!("invalid Stencil configuration (fail-closed): {err}"))?;
    let mut state = AppState::from_repo_root_with_local_db(repo_root, operator_url.clone())
        .with_stencil(stencil_policy);
    state.db.enable_loopback_settings_writes();

    if check_only {
        println!(
            "fdai-console-v1 --check ok: domains=8 panels={} enabled_panels={} stencil_source={} db_configured={} settings_writes_allowed={} operator_url={}",
            domains::all_panel_ids().len(),
            state.stencil.enabled_panels.len(),
            state.stencil.source,
            state.db.is_configured(),
            state.db.settings_mutations_allowed(),
            operator_url
        );
        return Ok(());
    }

    // Workers read their configuration when they start, so load the saved settings first.
    state.db.load_and_watch_saved_settings().await;
    state.db.load_and_watch_saved_roles().await;

    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    if !addr.ip().is_loopback() && !fdai_console_v1::access_gate::is_console_access_gate_enforced(&state) {
        eprintln!(
            "WARNING: fdai-console-v1 listens on {addr} without a sign-in check, so anyone who can reach the address can read its data. Set FDAI_ENTRA_TENANT_ID and FDAI_API_AUDIENCE, or bind to 127.0.0.1."
        );
    }
    state.db.start_self_observation(addr);
    let db_configured = state.db.is_configured();
    let settings_writes_allowed = state.db.settings_mutations_allowed();
    fdai_console_v1::domains::settings::spawn_status_code_log(state.clone());
    fdai_console_v1::shared_work::spawn(state.db.clone());
    if db_configured {
        fdai_console_v1::spawn_live_pulse_recorder(state.db.clone());
        fdai_console_v1::resource_index::spawn_warmup(state.db.clone());
        fdai_console_v1::repos::chat::spawn_conversation_retention(state.db.clone());
        fdai_console_v1::repos::governance::spawn_rule_catalog_warmup(state.db.clone());
        fdai_console_v1::repos::governance::spawn_document_projection_reconciler(state.db.clone());
    }
    fdai_console_v1::repos::model_provision_executor::spawn_t1_latency_probe_worker(
        state.workspace_root.clone(),
        state.db.clone(),
    );
    fdai_console_v1::repos::governance::spawn_live_cve_feed_sync_worker(
        state.workspace_root.clone(),
        state.db.clone(),
    );
    fdai_console_v1::repos::vulnerability_package::spawn_package_reader(state.workspace_root.clone(), state.db.clone());
    fdai_console_v1::repos::operations::easm_live_poller::spawn_easm_live_poller_worker(state.db.clone());
    fdai_console_v1::repos::operations::entra_log_monitor::spawn_entra_log_monitor_worker(
        state.db.clone(),
    );
    fdai_console_v1::repos::code_security_enterprise::spawn_code_scan_schedule_worker(
        state.workspace_root.clone(),
        state.db.clone(),
    );
    fdai_console_v1::repos::code_security_enterprise::spawn_package_list_worker(
        state.workspace_root.clone(),
        state.db.clone(),
    );
    fdai_console_v1::repos::repository_documents::spawn_repository_reader(state.db.clone());
    fdai_console_v1::repos::outside_documents::spawn_document_reader(state.db.clone());
    fdai_console_v1::repos::evidence::report_schedules::spawn_report_schedule_worker(
        state.db.clone(),
        state.operator_url.clone(),
        state.trust_easy_auth,
    );
    fdai_console_v1::domains::chat::spawn_regular_checks(state.clone());
    fdai_console_v1::domains::chat::spawn_after_changes(state.clone());
    fdai_console_v1::domains::chat::spawn_incident_studies(state.clone());
    fdai_console_v1::domains::settings::spawn_outside_tool_watch(state.clone());
    fdai_console_v1::repos::operations::job_record::spawn_job_record(state.db.clone());
    let app = if addr.ip().is_loopback() {
        // A page can re-point its own DNS name at 127.0.0.1; only the Host header reveals it.
        build_router(state).layer(axum::middleware::from_fn(
            fdai_http_runtime::host_guard::enforce_loopback_host,
        ))
    } else {
        build_router(state)
    };
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("fdai-console-v1 listening on http://{addr} (db_configured={db_configured} settings_writes_allowed={settings_writes_allowed} operator_url={operator_url})");
    serve_until(listener, app, shutdown_signal(), OPEN_REQUEST_GRACE).await?;
    fdai_http_runtime::service_log::finish().await;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}
