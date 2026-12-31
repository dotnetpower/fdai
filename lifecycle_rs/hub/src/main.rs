// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_hub::hub_bootstrap::{
    validate_azure_resource_group, validate_bootstrap_edition, validate_bootstrap_lang,
    validate_bootstrap_matrix, validate_release_hub_url, BootstrapDefaults,
    EgressProfile,
};
use fdai_http_runtime::hub_jobs::{run_hub_bootstrap, run_hub_migration, HubMigration};
use std::path::PathBuf;

const PUBLIC_RELEASE_HUB_URL: &str = "https://hub.msfdai.com";

include!(concat!(env!("OUT_DIR"), "/embedded_spa.rs"));

struct TempSpaDirGuard {
    path: PathBuf,
}

impl Drop for TempSpaDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The first page opens in the language that the Hub was started with (`--lang`), until the
/// operator picks another one in the browser.
fn index_html_in_language(html: &str, lang: &str) -> String {
    html.replacen("<html lang=\"en\"", &format!("<html lang=\"{lang}\""), 1)
}

fn materialize_embedded_spa_dir(lang: &str) -> Option<TempSpaDirGuard> {
    if EMBEDDED_SPA_FILES.is_empty() {
        return None;
    }
    let root = fdai_hub::hub_security_helpers::create_secure_temp_dir("fdai-hub-spa").ok()?;
    let guard = TempSpaDirGuard { path: root.clone() };
    for (rel, bytes) in EMBEDDED_SPA_FILES {
        if rel.is_empty() || rel.starts_with('/') || rel.contains("..") {
            continue;
        }
        let target = root.join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).ok()?;
        }
        match std::str::from_utf8(bytes) {
            Ok(html) if *rel == "index.html" => {
                std::fs::write(&target, index_html_in_language(html, lang)).ok()?;
            }
            _ => std::fs::write(&target, bytes).ok()?,
        }
    }
    if root.join("index.html").is_file() {
        Some(guard)
    } else {
        None
    }
}

fn command_on_path(bin: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(bin).is_file())
}

fn print_bootstrap_banner(host: &str, port: u16, defaults: &BootstrapDefaults) {
    let ui_url = format!("http://{host}:{port}/");
    let setup_url = format!("http://{host}:{port}/setup");
    let az_installed = command_on_path("az");
    let build = fdai_hub::hub_build_info();
    if defaults.default_lang == "ko" {
        println!();
        println!("FDAI Lifecycle Hub 실행 중 ({})", build.build_label);
        println!("  Lifecycle Hub UI      : {ui_url}");
        println!("  FDAI 설치 마법사      : {setup_url}");
        println!("  Release Hub           : {}", defaults.release_hub_url);
        if !az_installed {
            println!("  참고: Azure 배포를 진행하려면 Azure CLI(az) 설치 및 'az login'이 필요합니다.");
        }
        println!("  브라우저에서 위 주소를 열어 진행하세요. 종료하려면 Ctrl+C를 누르세요.");
        println!();
    } else {
        println!();
        println!("FDAI Lifecycle Hub running ({})", build.build_label);
        println!("  Lifecycle Hub UI      : {ui_url}");
        println!("  FDAI Setup Wizard     : {setup_url}");
        println!("  Release Hub           : {}", defaults.release_hub_url);
        if !az_installed {
            println!("  Tip: Install Azure CLI ('az') and run 'az login' to deploy into Azure.");
        }
        println!("  Open the URL above in your browser. Press Ctrl+C to stop.");
        println!();
    }
}

fn print_hub_help() {
    println!(
        "fdai-hub {}\n\nUsage:\n  fdai-hub [start] [--runtime aks|aca] [--database managed|self-hosted] [--region <azure-region>] [--resource-group <name>] [--network-mode public|private-backends|full-private]\n           [--egress-mode udr|nat] [--hub-vnet-id <vnet-resource-id>] [--egress-next-hop-ip <private-ip>] [--edition <lite|standard|enterprise|role-*>] [--lang en|ko]\n           [--mode production|test] [--release-hub <url>] [--host <ip>] [--port <port>] [--check]\n           With --egress-mode udr you can leave out the hub VNet and the next hop, and select them in Step 2.\n  fdai-hub enroll-serial <tenant-id> <subscription-id> [release-hub-origin]\n           Read the customer serial from standard input. Enrollment isn't license activation.\n  fdai-hub update-console --resource-group <name> [--version <release>] [--dry-run|--yes]\n           Update an installed Console. Run fdai-hub update-console --help for every option.\n  fdai-hub verify-image-signatures <release> <registry> <repository@sha256:digest>...\n           Check who signed the images of a release. The installer and the updater do this for you.\n  fdai-hub migrate\n           Create the Hub tables in the configured PostgreSQL database.\n  fdai-hub bootstrap\n           Prepare a new Azure PostgreSQL server and Key Vault. Only the Terraform bootstrap Job runs this.",
        fdai_hub::hub_build_info().version
    );
}

async fn run_bootstrap_job() -> Result<(), String> {
    run_hub_bootstrap()
        .await
        .map_err(|reason| format!("Hub bootstrap rejected: {reason}"))
}

async fn run_migration_job() -> Result<(), String> {
    match run_hub_migration("hub").await {
        Ok(HubMigration::Database) => println!("Lifecycle Hub schema is ready."),
        Ok(HubMigration::File) => {
            println!("Lifecycle Hub uses a state file; there is no schema to migrate.");
        }
        Err(e) => return Err(format!("Lifecycle Hub schema migration was not confirmed: {e}")),
    }
    Ok(())
}

/// `start` options that the shared HTTP runtime reads.
const SERVER_OPTIONS: &[&str] = &["--host", "--port", "--static-dir"];

#[tokio::main]
async fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    // The update script has its own --help and --version, so they belong to it, not to the Hub.
    let hub_options: &[String] = match raw_args.first() {
        Some(verb) if verb == "update-console" => &[],
        _ => &raw_args,
    };
    if hub_options.iter().any(|a| a == "-h" || a == "--help") {
        print_hub_help();
        return;
    }
    if hub_options.iter().any(|a| a == "-V" || a == "--version") {
        let build = fdai_hub::hub_build_info();
        if build.built_at.is_empty() {
            println!("fdai-hub {}", build.build_label);
        } else {
            println!("fdai-hub {} [built {}]", build.build_label, build.built_at);
        }
        return;
    }
    // The manual Container Apps Jobs pass one of these as their only argument.
    let job = match raw_args.as_slice() {
        [verb] if verb == "bootstrap" => Some(run_bootstrap_job().await),
        [verb] if verb == "migrate" => Some(run_migration_job().await),
        _ => None,
    };
    if let Some(result) = job {
        if let Err(message) = result {
            eprintln!("{message}");
            std::process::exit(1);
        }
        return;
    }
    if raw_args.first().is_some_and(|verb| verb == "enroll-serial") {
        let (tenant, subscription, origin) = match &raw_args[1..] {
            [tenant, subscription] => (tenant, subscription, None),
            [tenant, subscription, origin] => (tenant, subscription, Some(origin.as_str())),
            _ => {
                eprintln!("Usage: fdai-hub enroll-serial <tenant-id> <subscription-id> [release-hub-origin]");
                std::process::exit(2);
            }
        };
        match fdai_hub::customer_enrollment::enroll_from_stdin(tenant, subscription, origin).await {
            Ok(receipt) => println!("{}", serde_json::json!(receipt)),
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        }
        return;
    }
    if raw_args.first().is_some_and(|verb| verb == "seal-installation-entitlement") {
        let [recipient] = &raw_args[1..] else {
            eprintln!("Usage: fdai-hub seal-installation-entitlement <public-recipient-receipt>");
            std::process::exit(2);
        };
        if let Err(message) = fdai_hub::issuer_carrier::seal_for_recipient(std::path::Path::new(recipient)) {
            eprintln!("{message}");
            std::process::exit(1);
        }
        return;
    }
    if raw_args.first().is_some_and(|verb| verb == "verify-installation-release") {
        let [origin, channel, version] = &raw_args[1..] else {
            eprintln!("Usage: fdai-hub verify-installation-release <origin> <channel> <version-or-empty>");
            std::process::exit(2);
        };
        let version = (!version.is_empty()).then_some(version.as_str());
        match fdai_hub::customer_installation_release::verified_install_release(origin, channel, version).await {
            Ok(release) => println!("{}", serde_json::json!(release)),
            Err(error) => {
                eprintln!("ERROR: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if raw_args.first().is_some_and(|verb| verb == "verify-image-signatures") {
        let code = fdai_http_runtime::image_signature::run_check_command("fdai-hub", &raw_args[1..]).await;
        std::process::exit(code);
    }
    if raw_args.first().is_some_and(|verb| verb == "update-console") {
        let script = match fdai_hub::hub_update_exec::resolve_update_script() {
            Ok(resolved) => resolved,
            Err(error) => {
                eprintln!("ERROR: failed to locate embedded update-console-azure.sh ({error})");
                std::process::exit(1);
            }
        };
        let mut cmd = std::process::Command::new("bash");
        cmd.arg(script.path()).args(&raw_args[1..]);
        if std::env::var_os("FDAI_ENROLLMENT_HELPER").is_none() {
            if let Ok(exe) = fdai_hub::hub_update_exec::hub_program() {
                cmd.env("FDAI_ENROLLMENT_HELPER", exe);
            }
        }
        let code = match cmd.status() {
            Ok(status) => status.code().unwrap_or(1),
            Err(error) => {
                eprintln!("ERROR: failed to execute bash for update-console: {error}");
                1
            }
        };
        drop(script);
        std::process::exit(code);
    }
    if raw_args.first().is_some_and(|verb| verb == "report-installation-readback") {
        let [origin, installation, tenant, subscription, release, digest] = &raw_args[1..] else {
            eprintln!("Usage: fdai-hub report-installation-readback <origin> <installation> <tenant> <subscription> <release> <digest>");
            std::process::exit(2);
        };
        if let Err(error) = fdai_hub::customer_enrollment::report_install_readback(
            origin, installation, tenant, subscription, release, digest,
        ).await {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    let desc = fdai_hub::build_service_descriptor();
    if desc.validate().is_err() {
        std::process::exit(1);
    }
    let health = fdai_hub::probe_healthz();
    if raw_args.iter().any(|a| a == "--check" || a == "--self-test") {
        let auth_mode = fdai_http_runtime::OperatorAuthenticator::from_env()
            .map(|a| a.mode_label())
            .unwrap_or("config-error");
        println!(
            "SERVICE_READY service={} runtime=axum-0.8 auth={} health_bytes={} routes={}",
            desc.service_id,
            auth_mode,
            health.len(),
            fdai_hub::hub_route_policy::hub_route_method_bindings()
        );
        return;
    }

    let is_bootstrap_start = raw_args.first().map(String::as_str) == Some("start");
    let mut defaults = BootstrapDefaults::from_env();
    let mut runtime_arg = defaults.runtime_platform.clone();
    let mut db_arg = defaults.database_placement.clone();
    let mut mode_arg = defaults.deployment_mode.clone();
    let mut region_arg = defaults.region.clone();
    let mut resource_group_arg = defaults.resource_group.clone();
    let mut network_mode_arg = defaults.network_access_mode.clone();
    let mut egress_args: [Option<String>; 3] = [
        defaults.egress.egress_mode.clone(),
        defaults.egress.hub_vnet_id.clone(),
        defaults.egress.egress_next_hop_ip.clone(),
    ];
    let mut release_hub_arg = if is_bootstrap_start && std::env::var("FDAI_RELEASE_HUB_URL").is_err()
    {
        String::from(PUBLIC_RELEASE_HUB_URL)
    } else {
        defaults.release_hub_url.clone()
    };
    let mut edition_arg = defaults.edition.clone();
    let mut lang_arg = defaults.default_lang.clone();
    let mut args: Vec<String> = Vec::new();
    let mut print_launch_url = is_bootstrap_start;
    let mut idx = usize::from(is_bootstrap_start);
    while idx < raw_args.len() {
        match raw_args[idx].as_str() {
            "--region" if idx + 1 < raw_args.len() => {
                region_arg = raw_args[idx + 1].clone();
                idx += 2;
            }
            "--database" if idx + 1 < raw_args.len() => {
                db_arg = raw_args[idx + 1].clone();
                idx += 2;
            }
            "--runtime" if idx + 1 < raw_args.len() => {
                runtime_arg = raw_args[idx + 1].clone();
                idx += 2;
            }
            "--mode" if idx + 1 < raw_args.len() => {
                mode_arg = raw_args[idx + 1].clone();
                idx += 2;
            }
            "--release-hub" if idx + 1 < raw_args.len() => {
                release_hub_arg = raw_args[idx + 1].clone();
                idx += 2;
            }
            "--edition" if idx + 1 < raw_args.len() => {
                edition_arg = raw_args[idx + 1].clone();
                idx += 2;
            }
            "--lang" if idx + 1 < raw_args.len() => {
                lang_arg = raw_args[idx + 1].clone();
                idx += 2;
            }
            "--resource-group" if idx + 1 < raw_args.len() => {
                resource_group_arg = Some(raw_args[idx + 1].clone());
                idx += 2;
            }
            "--network-mode" if idx + 1 < raw_args.len() => {
                network_mode_arg = raw_args[idx + 1].clone();
                idx += 2;
            }
            "--egress-mode" if idx + 1 < raw_args.len() => {
                egress_args[0] = Some(raw_args[idx + 1].clone());
                idx += 2;
            }
            "--hub-vnet-id" if idx + 1 < raw_args.len() => {
                egress_args[1] = Some(raw_args[idx + 1].clone());
                idx += 2;
            }
            "--egress-next-hop-ip" if idx + 1 < raw_args.len() => {
                egress_args[2] = Some(raw_args[idx + 1].clone());
                idx += 2;
            }
            "--print-launch-url" => {
                print_launch_url = true;
                idx += 1;
            }
            "--region" | "--database" | "--runtime" | "--mode" | "--release-hub" | "--edition" | "--lang" | "--resource-group" | "--network-mode" | "--egress-mode" | "--hub-vnet-id" | "--egress-next-hop-ip" => {
                eprintln!("fdai-hub: missing value for option '{}'", raw_args[idx]);
                std::process::exit(2);
            }
            other => {
                // An ignored typo in `--network-mode` would plan another network mode than the operator asked for.
                if is_bootstrap_start && other.starts_with('-') && !SERVER_OPTIONS.contains(&other) {
                    eprintln!("fdai-hub: unknown option '{other}'. Run 'fdai-hub --help' for the supported options.");
                    std::process::exit(2);
                }
                args.push(other.to_string());
                idx += 1;
            }
        }
    }

    match validate_bootstrap_matrix(&runtime_arg, &db_arg, &mode_arg, &region_arg) {
        Ok(sel) => {
            defaults.runtime_platform = sel.runtime_platform;
            defaults.database_placement = sel.database_placement;
            defaults.deployment_mode = sel.deployment_mode;
            defaults.region = sel.region;
        }
        Err(code) => {
            eprintln!("fdai-hub: invalid bootstrap configuration ({code})");
            std::process::exit(2);
        }
    }
    match fdai_hub::hub_bootstrap::validate_network_access_mode(&network_mode_arg) {
        Ok(mode) => defaults.network_access_mode = mode,
        Err(code) => {
            eprintln!("fdai-hub: invalid --network-mode ({code})");
            std::process::exit(2);
        }
    }
    let [egress_mode, hub_vnet_id, next_hop] = &egress_args;
    match EgressProfile::parse_launcher(egress_mode.as_deref(), hub_vnet_id.as_deref(), next_hop.as_deref()) {
        Ok(egress) if defaults.network_access_mode == "public" && egress != EgressProfile::default() => {
            eprintln!("fdai-hub: egress options need --network-mode private-backends or full-private");
            std::process::exit(2);
        }
        Ok(egress) => defaults.egress = egress,
        Err(code) => {
            eprintln!("fdai-hub: invalid egress options ({code})");
            std::process::exit(2);
        }
    }
    match validate_release_hub_url(&release_hub_arg) {
        Ok(url) => defaults.release_hub_url = url,
        Err(code) => {
            eprintln!("fdai-hub: invalid --release-hub URL ({code})");
            std::process::exit(2);
        }
    }
    match validate_bootstrap_edition(&edition_arg) {
        Ok(ed) => defaults.edition = ed,
        Err(code) => {
            eprintln!("fdai-hub: invalid --edition value ({code})");
            std::process::exit(2);
        }
    }
    match validate_bootstrap_lang(&lang_arg) {
        Ok(lang) => defaults.default_lang = lang,
        Err(code) => {
            eprintln!("fdai-hub: invalid --lang value ({code}, expected en|ko)");
            std::process::exit(2);
        }
    }
    if let Some(raw_rg) = resource_group_arg {
        match validate_azure_resource_group(&raw_rg) {
            Ok(valid) => {
                defaults.resource_group = if valid.is_empty() { None } else { Some(valid) };
            }
            Err(code) => {
                eprintln!("fdai-hub: invalid --resource-group value ({code})");
                std::process::exit(2);
            }
        }
    }

    let mut cfg = fdai_http_runtime::ServerRuntimeConfig::from_env_and_args(
        "hub",
        8021,
        true,
        &args,
    );
    let explicit_static_dir = args.iter().any(|a| a == "--static-dir")
        || std::env::var("FDAI_LIFECYCLE_HUB_STATIC_DIR")
            .ok()
            .is_some_and(|v| !v.trim().is_empty());
    let mut _spa_guard: Option<TempSpaDirGuard> = None;
    if !explicit_static_dir || cfg.static_dir.is_none() {
        if let Some(embedded_guard) = materialize_embedded_spa_dir(&defaults.default_lang) {
            cfg.static_dir = Some(embedded_guard.path.clone());
            _spa_guard = Some(embedded_guard);
        }
    }
    if print_launch_url {
        print_bootstrap_banner(&cfg.host, cfg.port, &defaults);
    }
    let state = match fdai_hub::hub_state::LifecycleHubState::try_open_from_env() {
        Ok(st) => st,
        Err(err) => {
            eprintln!("fdai-hub: Lifecycle Hub failed closed during startup: {err}");
            std::process::exit(1);
        }
    };
    if !defaults.release_hub_url.trim().is_empty() {
        if let Ok(mut guard) = state.data.write() {
            if guard.release_connection.source == "local-default" {
                guard.release_connection.endpoint = defaults.release_hub_url.clone();
            }
        }
    }
    fdai_hub::hub_restore_drill::spawn_leftover_cleanup(std::sync::Arc::clone(&state));
    let service_routes = fdai_hub::build_service_axum_routes_with_state_and_bootstrap(
        std::sync::Arc::clone(&state),
        defaults,
    );
    let serve_res = fdai_http_runtime::serve_axum_http_with_routes(cfg, service_routes).await;
    drop(_spa_guard);
    if let Err(err) = serve_res {
        eprintln!("axum server error ({}): {err}", desc.service_id);
        std::process::exit(1);
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn embedded_first_page_opens_in_the_start_language() {
        let guard = materialize_embedded_spa_dir("ko").expect("embedded UI");
        let html = std::fs::read_to_string(guard.path.join("index.html")).expect("index.html");
        assert!(html.contains("<html lang=\"ko\""));
        assert_eq!(index_html_in_language("<html lang=\"en\"><p>", "en"), "<html lang=\"en\"><p>");
    }
}
