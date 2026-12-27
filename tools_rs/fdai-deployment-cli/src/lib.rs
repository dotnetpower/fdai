pub mod aks_observer_provisioning;
pub mod azure_provision;
pub mod azure_verify_ops;
pub mod copilot_bridge;
pub mod copilot_bridge_guard;
pub mod entitlement;
pub mod hub_provision;
pub mod log_cmd;
pub mod ops;
pub mod report_xlsx;
pub use fdai_contracts::sse_guard;
pub mod supply_chain_ops;
#[cfg(all(test, unix))]
mod test_script;
pub use fdai_domain_core::GateVerdict;
pub use fdai_ports::TransactionalOutboxPort;

#[must_use]
pub fn build_service_descriptor() -> fdai_contracts::ServiceDescriptor {
    fdai_contracts::ServiceDescriptor {
        service_id: String::from("fdai-deployment-cli"),
        entrypoint: String::from("fdai-deployment-cli"),
        kind: fdai_contracts::ServiceKind::HttpApi,
        executor_authority: false,
    }
}

#[must_use]
pub fn build_service_http_router() -> fdai_contracts::http_compat::Router {
    fdai_contracts::http_compat::Router::new()
}

pub fn build_service_axum_routes() -> fdai_http_runtime::axum::Router {
    let prov_state = aks_observer_provisioning::ProvisioningRouteState::from_env();
    fdai_http_runtime::build_migrated_routes_router(build_service_http_router)
        .merge(
            aks_observer_provisioning::build_provisioning_aks_observer_routes(prov_state),
        )
}

#[must_use]
pub fn probe_healthz() -> Vec<u8> { fdai_diagnostics::healthz_json("fdai-deployment-cli") }

pub async fn run_cli_main() {
    let desc = build_service_descriptor();
    if desc.validate().is_err() {
        std::process::exit(1);
    }
    let health = probe_healthz();
    let router = build_service_http_router();
    let args: Vec<String> = std::env::args().skip(1).collect();

    if matches!(args.first().map(String::as_str), Some("--check" | "status")) {
        println!(
            "CLI_CHECK_OK service={} health_bytes={} routes={}",
            desc.service_id,
            health.len(),
            router.total_method_bindings()
        );
        return;
    }

    if matches!(args.first().map(String::as_str), Some("verify-assets")) {
        match entitlement::verify_embedded_trust_assets() {
            Ok((count, bytes)) => {
                println!("DEPLOY_ASSETS_OK count={count} embedded_bytes={bytes}");
                return;
            }
            Err(err) => {
                eprintln!("deployment trust asset verification failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if args.len() >= 2 && args[0] == "provision" && args[1] == "aks-observer" {
        match aks_observer_provisioning::run_provision_aks_observer_cli(&args[2..]) {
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

    if let Some(deploy_res) = azure_provision::dispatch_deployment_cli(&args) {
        match deploy_res {
            Ok(out) => {
                if !out.is_empty() {
                    println!("{out}");
                }
                return;
            }
            Err(err) => {
                eprintln!("fdaictl: {}", err.message);
                std::process::exit(err.exit_code);
            }
        }
    }

    if let Some(subcmd) = args.first().map(String::as_str) {
        let rest = &args[1..];
        let cli_result = match subcmd {
            "log" => Some(log_cmd::run_log_cli(rest)),
            "entitlement" => Some(entitlement::run_entitlement_cli(rest)),
            "copilot" => Some(copilot_bridge::run_copilot_cli(rest)),
            "report" => Some(report_xlsx::run_report_cli(rest)),
            "analyze" => Some(report_xlsx::run_analyze_cli(rest)),
            "select-changed-images" => {
                Some(supply_chain_ops::run_select_changed_images_cli(rest))
            }
            "apply-image-build-override" => {
                Some(supply_chain_ops::run_apply_image_build_override_cli(rest))
            }
            "verify-github-environment" => {
                Some(azure_verify_ops::run_verify_github_environment_cli(rest))
            }
            "verify-active-core-revision" => {
                Some(azure_verify_ops::run_verify_active_core_revision_cli(rest))
            }
            "verify-active-model-attestation" => Some(
                azure_verify_ops::run_verify_active_model_attestation_cli(rest),
            ),
            "verify-scenario-state-closure" => Some(
                azure_verify_ops::run_verify_scenario_state_closure_cli(rest),
            ),
            "cleanup-deployment-plans" => {
                Some(azure_verify_ops::run_cleanup_deployment_plans_cli(rest))
            }
            "build-design-mocks-artifact" => Some(
                azure_verify_ops::run_build_design_mocks_artifact_cli(rest),
            ),
            "verify-toolchain" => {
                Some(azure_verify_ops::run_verify_toolchain_cli(rest))
            }
            other => ops::dispatch_ops_subcommand(other, rest),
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
        let service_routes = build_service_axum_routes();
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    #[test]
    fn descriptor_and_sse_drop_cancellation_safety_hold() {
        assert_eq!(build_service_descriptor().validate(), Ok(()));
        let _ = build_service_http_router();
        let leases = Arc::new(AtomicUsize::new(0));
        { let _g = sse_guard::SseLeaseDropGuard::acquire(Arc::clone(&leases)); assert_eq!(leases.load(Ordering::SeqCst), 1); }
        assert_eq!(leases.load(Ordering::SeqCst), 0);
    }
}
