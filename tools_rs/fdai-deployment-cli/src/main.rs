#[tokio::main]
async fn main() {
    let desc = fdai_deployment_cli::build_service_descriptor();
    if desc.validate().is_err() {
        std::process::exit(1);
    }
    let health = fdai_deployment_cli::probe_healthz();
    let router = fdai_deployment_cli::build_service_http_router();
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--check" || a == "status") {
        println!(
            "CLI_CHECK_OK service={} health_bytes={} routes={}",
            desc.service_id,
            health.len(),
            router.total_method_bindings()
        );
        return;
    }

    if args.iter().any(|a| a == "verify-assets") {
        let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/trust");
        let required = [
            "capabilities.json",
            "deployment-bundle-root.pub",
            "deployment-release-root.pub",
            "upstream-signing-key.pub",
        ];
        for f in required {
            let p = base.join(f);
            if !p.is_file() {
                eprintln!("missing deployment trust asset: {}", p.display());
                std::process::exit(1);
            }
        }
        println!("DEPLOY_ASSETS_OK count={} dir={}", required.len(), base.display());
        return;
    }

    if args.len() >= 2 && args[0] == "provision" && args[1] == "azure" {
        match fdai_deployment_cli::provision_azure::run_provision_azure_cli(&args[2..]) {
            Ok(out) => {
                println!("{out}");
                return;
            }
            Err(err) => {
                eprintln!("fdai-deployment-cli provision azure error: {err}");
                std::process::exit(1);
            }
        }
    }

    if args.len() >= 2 && args[0] == "provision" && args[1] == "aks-observer" {
        match fdai_deployment_cli::aks_observer_provisioning::run_provision_aks_observer_cli(
            &args[2..],
        ) {
            Ok(out) => {
                println!("{out}");
                return;
            }
            Err(err) => {
                eprintln!("fdai-deployment-cli provision aks-observer error: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(subcmd) = args.first().map(String::as_str) {
        let rest = &args[1..];
        let cli_result = match subcmd {
            "select-changed-images" => {
                Some(fdai_deployment_cli::supply_chain_ops::run_select_changed_images_cli(rest))
            }
            "apply-image-build-override" => {
                Some(fdai_deployment_cli::supply_chain_ops::run_apply_image_build_override_cli(rest))
            }
            "verify-github-environment" => {
                Some(fdai_deployment_cli::azure_verify_ops::run_verify_github_environment_cli(rest))
            }
            "verify-active-core-revision" => {
                Some(fdai_deployment_cli::azure_verify_ops::run_verify_active_core_revision_cli(rest))
            }
            "verify-active-model-attestation" => Some(
                fdai_deployment_cli::azure_verify_ops::run_verify_active_model_attestation_cli(rest),
            ),
            "verify-scenario-state-closure" => Some(
                fdai_deployment_cli::azure_verify_ops::run_verify_scenario_state_closure_cli(rest),
            ),
            "cleanup-deployment-plans" => {
                Some(fdai_deployment_cli::azure_verify_ops::run_cleanup_deployment_plans_cli(rest))
            }
            "build-design-mocks-artifact" => Some(
                fdai_deployment_cli::azure_verify_ops::run_build_design_mocks_artifact_cli(rest),
            ),
            "verify-toolchain" => {
                Some(fdai_deployment_cli::azure_verify_ops::run_verify_toolchain_cli(rest))
            }
            other => fdai_deployment_cli::ops::dispatch_ops_subcommand(other, rest),
        };
        if let Some(res) = cli_result {
            match res {
                Ok(out) => {
                    if !out.is_empty() {
                        println!("{out}");
                    }
                    return;
                }
                Err(err) => {
                    eprintln!("fdai-deployment-cli {subcmd} failed: {err}");
                    std::process::exit(1);
                }
            }
        }
    }

    if args.iter().any(|a| a == "--serve") {
        let cfg = fdai_http_runtime::ServerRuntimeConfig::from_env_and_args(
            "fdai-deployment-cli",
            8031,
            false,
            &args,
        );
        let service_routes = fdai_deployment_cli::build_service_axum_routes();
        if let Err(err) =
            fdai_http_runtime::serve_axum_http_with_routes(cfg, router, service_routes).await
        {
            eprintln!("axum server error ({}): {err}", desc.service_id);
            std::process::exit(1);
        }
        return;
    }
    println!(
        "CLI_READY service={} health_bytes={} routes={}",
        desc.service_id,
        health.len(),
        router.total_method_bindings()
    );
}
