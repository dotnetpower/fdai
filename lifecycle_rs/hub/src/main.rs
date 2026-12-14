use fdai_hub::hub_bootstrap::{
    validate_bootstrap_edition, validate_bootstrap_lang, validate_bootstrap_matrix,
    validate_release_hub_url, BootstrapDefaults,
};
use std::path::PathBuf;

include!(concat!(env!("OUT_DIR"), "/embedded_spa.rs"));

fn materialize_embedded_spa_dir() -> Option<PathBuf> {
    if EMBEDDED_SPA_FILES.is_empty() {
        return None;
    }
    let root = std::env::temp_dir().join(format!("fdai-hub-spa-{}", std::process::id()));
    std::fs::create_dir_all(&root).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700));
    }
    for (rel, bytes) in EMBEDDED_SPA_FILES {
        if rel.is_empty() || rel.starts_with('/') || rel.contains("..") {
            continue;
        }
        let target = root.join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).ok()?;
        }
        std::fs::write(&target, bytes).ok()?;
    }
    if root.join("index.html").is_file() {
        Some(root)
    } else {
        None
    }
}

fn print_hub_help() {
    println!(
        "fdai-hub {}\n\nUsage:\n  fdai-hub [start] [--runtime aks|aca] [--database managed|self-hosted] [--region <azure-region>] [--edition <lite|standard|enterprise|role-*>] [--lang en|ko]\n           [--mode production|test] [--release-hub <url>] [--host <ip>] [--port <port>] [--check]",
        env!("CARGO_PKG_VERSION")
    );
}

#[tokio::main]
async fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.iter().any(|a| a == "-h" || a == "--help") {
        print_hub_help();
        return;
    }
    if raw_args.iter().any(|a| a == "-V" || a == "--version") {
        println!("fdai-hub {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let desc = fdai_hub::build_service_descriptor();
    if desc.validate().is_err() {
        std::process::exit(1);
    }
    let health = fdai_hub::probe_healthz();
    let router = fdai_hub::build_service_http_router();
    if raw_args.iter().any(|a| a == "--check" || a == "--self-test") {
        let auth_mode = fdai_http_runtime::OperatorAuthenticator::from_env()
            .map(|a| a.mode_label())
            .unwrap_or("config-error");
        println!(
            "SERVICE_READY service={} runtime=axum-0.8 auth={} health_bytes={} routes={}",
            desc.service_id,
            auth_mode,
            health.len(),
            router.total_method_bindings()
        );
        return;
    }

    let is_bootstrap_start = raw_args.first().map(String::as_str) == Some("start");
    let mut defaults = BootstrapDefaults::from_env();
    let mut runtime_arg = defaults.runtime_platform.clone();
    let mut db_arg = defaults.database_placement.clone();
    let mut mode_arg = defaults.deployment_mode.clone();
    let mut region_arg = defaults.region.clone();
    let mut release_hub_arg = defaults.release_hub_url.clone();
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
            "--print-launch-url" => {
                print_launch_url = true;
                idx += 1;
            }
            "--region" | "--database" | "--runtime" | "--mode" | "--release-hub" | "--edition" | "--lang" => {
                eprintln!("fdai-hub: missing value for option '{}'", raw_args[idx]);
                std::process::exit(2);
            }
            other => {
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

    let mut cfg = fdai_http_runtime::ServerRuntimeConfig::from_env_and_args(
        "hub",
        8021,
        true,
        &args,
    );
    if cfg.static_dir.is_none() {
        cfg.static_dir = materialize_embedded_spa_dir();
    }
    if print_launch_url {
        println!(
            "FDAI Lifecycle Hub UI         : http://{}:{}/",
            cfg.host, cfg.port
        );
        println!(
            "FDAI Lifecycle Hub Bootstrap  : http://{}:{}/setup",
            cfg.host, cfg.port
        );
    }
    let service_routes = fdai_hub::build_service_axum_routes_with_bootstrap(defaults);
    if let Err(err) = fdai_http_runtime::serve_axum_http_with_routes(cfg, router, service_routes).await {
        eprintln!("axum server error ({}): {err}", desc.service_id);
        std::process::exit(1);
    }
}
