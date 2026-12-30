// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `fdai-agent reconcile|daemon` argument/env parsing and executor selection.

use crate::aca_executor::{parse_aca_app_spec, AcaTargetConfig, AcaWorkloadExecutor};
use crate::agent_runtime::{
    resolve_heartbeat_file, spawn_health_server, AgentLiveness, DEFAULT_MAX_BACKOFF_SECS,
    ENV_HEALTH_ADDR, ENV_HEALTH_STALE_SECS,
};
use crate::azure_auth::{default_arm_token_provider, default_hub_token_provider};
use crate::executor::{KubectlExecutor, WorkloadExecutor};
use crate::journal::DEFAULT_MAX_TERMINAL_TRANSITIONS;
use crate::k8s_api::{K8sApiClient, K8sApiExecutor};
use crate::plan_verifier::{parse_trusted_hub_keyset, DEFAULT_CLOCK_SKEW_SECS};
use crate::reconciler::{AgentReconciler, ReconcileOutcome, ReconcilerConfig};
use std::collections::BTreeSet;
use std::path::PathBuf;

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn env_u64(key: &str, default: u64) -> u64 {
    env_non_empty(key).and_then(|s| s.parse().ok()).unwrap_or(default)
}

/// Native in-cluster API by default; `kubectl` only when `FDAI_AGENT_KUBECTL_BIN` is explicit.
fn build_k8s_executor(kubeconfig: Option<String>, schema_expand_bin: Option<String>) -> Result<Box<dyn WorkloadExecutor>, String> {
    if let Some(bin) = env_non_empty("FDAI_AGENT_KUBECTL_BIN") {
        return Ok(Box::new(KubectlExecutor {
            kubectl_bin: bin,
            kubeconfig,
            schema_expand_bin,
        }));
    }
    if kubeconfig.is_some() {
        eprintln!("[fdai-agent] --kubeconfig is only honored with FDAI_AGENT_KUBECTL_BIN; using in-cluster API");
    }
    let client = match env_non_empty("FDAI_AGENT_K8S_API_URL") {
        Some(url) => K8sApiClient::with_base_url(&url, env_non_empty("FDAI_AGENT_K8S_BEARER_TOKEN"))?,
        None => K8sApiClient::in_cluster()?,
    };
    Ok(Box::new(K8sApiExecutor::new(client, schema_expand_bin)))
}

pub async fn run_reconcile_cli(args: &[String], daemon_mode: bool) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "fdai-agent {} {}\n\n\
             Usage:\n  \
             fdai-agent {} --hub-url <url> --installation-id <id> [--runtime k8s|aca] \\\n    \
             --hub-key-id <kid> --hub-public-key-b64 <b64> [--hub-api-resource <uri>] \\\n    \
             [--registry <prefix>] [--allowed-entity <id>]... [--key-file <path>] [--journal-file <path>] \\\n    \
             [--namespace <ns>] [--kubeconfig <path>] \\\n    \
             [--aca-subscription-id <uuid> --aca-resource-group <rg> [--aca-app <comp=app[:container]>]... --aca-console-url <https://...>] \\\n    \
             [--hub-public-keys <kid=b64,...>] [--clock-skew-secs <n>] \\\n    \
             [--poll-interval-secs <n>] [--rollout-timeout-secs <n>] [--max-cycles <n>] [--dry-run]\n\n\
             Env: FDAI_AGENT_KUBECTL_BIN (kubectl fallback), FDAI_AGENT_KEY_PKCS8_B64, FDAI_AGENT_ALLOW_REKEY,\n  \
             FDAI_AGENT_HUB_PUBLIC_KEYS, FDAI_AGENT_CLOCK_SKEW_SECS, FDAI_AGENT_HEARTBEAT_FILE, FDAI_AGENT_HEALTH_ADDR,\n  \
             FDAI_AGENT_COMMAND_PULL (0 disables Hub lifecycle command pull)\n",
            if daemon_mode { "daemon" } else { "reconcile" },
            env!("CARGO_PKG_VERSION"),
            if daemon_mode { "daemon" } else { "reconcile" },
        );
        return 0;
    }

    let mut runtime = env_non_empty("FDAI_AGENT_RUNTIME").unwrap_or_else(|| String::from("k8s"));
    let mut hub_url = env_non_empty("FDAI_AGENT_HUB_URL").unwrap_or_default();
    let mut hub_api_resource = env_non_empty("FDAI_AGENT_HUB_API_RESOURCE");
    let mut installation_id = env_non_empty("FDAI_AGENT_INSTALLATION_ID").unwrap_or_default();
    let mut namespace = env_non_empty("FDAI_AGENT_NAMESPACE").unwrap_or_else(|| String::from("fdai"));
    let mut registry_prefix = env_non_empty("FDAI_AGENT_REGISTRY").unwrap_or_default();
    let mut hub_key_id = env_non_empty("FDAI_AGENT_HUB_KEY_ID").unwrap_or_default();
    let mut hub_public_key_b64 = env_non_empty("FDAI_AGENT_HUB_PUBLIC_KEY_B64").unwrap_or_default();
    let mut allowed_entities: BTreeSet<String> = env_non_empty("FDAI_AGENT_ALLOWED_ENTITIES")
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let mut key_file: Option<PathBuf> = env_non_empty("FDAI_AGENT_KEY_FILE").map(PathBuf::from);
    let mut journal_path: Option<PathBuf> =
        env_non_empty("FDAI_AGENT_JOURNAL_FILE").map(PathBuf::from);
    let mut kubeconfig: Option<String> = env_non_empty("FDAI_AGENT_KUBECONFIG");
    let mut schema_expand_bin: Option<String> = env_non_empty("FDAI_AGENT_SCHEMA_EXPAND_BIN");
    let mut aca_subscription_id = env_non_empty("FDAI_AGENT_ACA_SUBSCRIPTION_ID").unwrap_or_default();
    let mut aca_resource_group = env_non_empty("FDAI_AGENT_ACA_RESOURCE_GROUP").unwrap_or_default();
    let mut aca_console_url = env_non_empty("FDAI_AGENT_ACA_CONSOLE_URL");
    let mut aca_arm_base_url = env_non_empty("FDAI_AGENT_ACA_ARM_BASE_URL");
    let mut aca_app_specs: Vec<String> = env_non_empty("FDAI_AGENT_ACA_APPS")
        .map(|s| {
            s.split([';', ','])
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let mut poll_interval_secs: u64 = env_non_empty("FDAI_AGENT_POLL_INTERVAL_SECS")
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    let mut rollout_timeout_secs: u64 = env_non_empty("FDAI_AGENT_ROLLOUT_TIMEOUT_SECS")
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let mut hub_public_keys = env_non_empty("FDAI_AGENT_HUB_PUBLIC_KEYS").unwrap_or_default();
    let mut clock_skew_secs = env_u64("FDAI_AGENT_CLOCK_SKEW_SECS", DEFAULT_CLOCK_SKEW_SECS);
    let mut max_cycles: Option<u64> = if daemon_mode { None } else { Some(1) };
    let mut dry_run_only = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--runtime" if i + 1 < args.len() => { runtime = args[i + 1].clone(); i += 2; }
            "--hub-url" if i + 1 < args.len() => { hub_url = args[i + 1].clone(); i += 2; }
            "--hub-api-resource" if i + 1 < args.len() => { hub_api_resource = Some(args[i + 1].clone()); i += 2; }
            "--installation-id" if i + 1 < args.len() => { installation_id = args[i + 1].clone(); i += 2; }
            "--namespace" if i + 1 < args.len() => { namespace = args[i + 1].clone(); i += 2; }
            "--registry" if i + 1 < args.len() => { registry_prefix = args[i + 1].clone(); i += 2; }
            "--hub-key-id" if i + 1 < args.len() => { hub_key_id = args[i + 1].clone(); i += 2; }
            "--hub-public-key-b64" if i + 1 < args.len() => { hub_public_key_b64 = args[i + 1].clone(); i += 2; }
            "--allowed-entity" if i + 1 < args.len() => { allowed_entities.insert(args[i + 1].clone()); i += 2; }
            "--key-file" if i + 1 < args.len() => { key_file = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--journal-file" if i + 1 < args.len() => { journal_path = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--kubeconfig" if i + 1 < args.len() => { kubeconfig = Some(args[i + 1].clone()); i += 2; }
            "--schema-expand-bin" if i + 1 < args.len() => { schema_expand_bin = Some(args[i + 1].clone()); i += 2; }
            "--aca-subscription-id" if i + 1 < args.len() => { aca_subscription_id = args[i + 1].clone(); i += 2; }
            "--aca-resource-group" if i + 1 < args.len() => { aca_resource_group = args[i + 1].clone(); i += 2; }
            "--aca-console-url" if i + 1 < args.len() => { aca_console_url = Some(args[i + 1].clone()); i += 2; }
            "--aca-app" if i + 1 < args.len() => { aca_app_specs.push(args[i + 1].clone()); i += 2; }
            "--aca-arm-base-url" if i + 1 < args.len() => { aca_arm_base_url = Some(args[i + 1].clone()); i += 2; }
            "--poll-interval-secs" if i + 1 < args.len() => {
                let Ok(v) = args[i + 1].parse::<u64>() else { eprintln!("invalid --poll-interval-secs"); return 2; };
                poll_interval_secs = v;
                i += 2;
            }
            "--rollout-timeout-secs" if i + 1 < args.len() => {
                let Ok(v) = args[i + 1].parse::<u64>() else { eprintln!("invalid --rollout-timeout-secs"); return 2; };
                rollout_timeout_secs = v;
                i += 2;
            }
            "--max-cycles" if i + 1 < args.len() => {
                let Ok(v) = args[i + 1].parse::<u64>() else { eprintln!("invalid --max-cycles"); return 2; };
                max_cycles = Some(v);
                i += 2;
            }
            "--hub-public-keys" if i + 1 < args.len() => { hub_public_keys = args[i + 1].clone(); i += 2; }
            "--clock-skew-secs" if i + 1 < args.len() => {
                let Ok(v) = args[i + 1].parse::<u64>() else { eprintln!("invalid --clock-skew-secs"); return 2; };
                clock_skew_secs = v;
                i += 2;
            }
            "--dry-run" => { dry_run_only = true; i += 1; }
            other => {
                eprintln!("unknown argument: {other}");
                return 2;
            }
        }
    }

    if installation_id.trim().is_empty() {
        eprintln!("--installation-id is required");
        return 2;
    }
    if hub_key_id.trim().is_empty() || hub_public_key_b64.trim().is_empty() {
        eprintln!("--hub-key-id and --hub-public-key-b64 are required (fail-closed key pinning)");
        return 2;
    }
    if allowed_entities.is_empty() {
        allowed_entities.insert(format!("{installation_id}-core"));
    }
    let key_path = key_file.unwrap_or_else(|| PathBuf::from(format!(".fdai/agent-{installation_id}.pkcs8")));
    let journal_file = journal_path.unwrap_or_else(|| PathBuf::from(format!(".fdai/agent-{installation_id}-journal.json")));

    let trusted_hub_keys = match parse_trusted_hub_keyset(&hub_public_keys) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("fdai-agent configuration error: {e}");
            return 2;
        }
    };
    let cfg = ReconcilerConfig {
        hub_url,
        installation_id,
        namespace,
        registry_prefix,
        pinned_hub_key_id: hub_key_id,
        pinned_hub_public_key_b64: hub_public_key_b64,
        allowed_entities,
        journal_path: journal_file,
        key_file: key_path,
        poll_interval_secs,
        rollout_timeout_secs,
        dry_run_only,
        max_cycles,
        trusted_hub_keys,
        clock_skew_secs,
        heartbeat_file: if daemon_mode { resolve_heartbeat_file() } else { None },
        max_terminal_transitions: usize::try_from(env_u64(
            "FDAI_AGENT_JOURNAL_MAX_TRANSITIONS",
            DEFAULT_MAX_TERMINAL_TRANSITIONS as u64,
        ))
        .unwrap_or(DEFAULT_MAX_TERMINAL_TRANSITIONS),
        max_backoff_secs: env_u64("FDAI_AGENT_MAX_BACKOFF_SECS", DEFAULT_MAX_BACKOFF_SECS),
        command_pull_enabled: crate::lifecycle_commands::command_pull_enabled_from_env(),
        require_domain_tagged_signatures: env_non_empty("FDAI_AGENT_REQUIRE_SIGNATURE_V2")
            .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes")),
    };

    let reconciler = match AgentReconciler::new(cfg) {
        Ok(r) => r.with_hub_auth(default_hub_token_provider(), hub_api_resource),
        Err(err) => {
            eprintln!("fdai-agent configuration error: {err}");
            return 2;
        }
    };

    let executor: Box<dyn WorkloadExecutor> = match runtime.trim().to_ascii_lowercase().as_str() {
        "aca" | "container-apps" => {
            let mut aca_cfg = AcaTargetConfig::default_console_stack(
                aca_subscription_id,
                aca_resource_group,
                aca_console_url.clone(),
            );
            if !aca_app_specs.is_empty() {
                aca_cfg.component_apps.clear();
                for spec in &aca_app_specs {
                    match parse_aca_app_spec(spec) {
                        Ok((comp, mut target)) => {
                            if comp == "console-v1" {
                                target.health_url = aca_console_url.clone();
                            }
                            aca_cfg.component_apps.insert(comp, target);
                        }
                        Err(e) => {
                            eprintln!("fdai-agent ACA config error: {e}");
                            return 2;
                        }
                    }
                }
            }
            if let Some(base) = aca_arm_base_url {
                aca_cfg.arm_base_url = base;
            }
            aca_cfg.schema_expand_bin = schema_expand_bin;
            // Container Apps gives every container the name of its app.
            aca_cfg.agent_app = env_non_empty("CONTAINER_APP_NAME");
            match AcaWorkloadExecutor::new(aca_cfg, default_arm_token_provider()) {
                Ok(ex) => Box::new(ex),
                Err(e) => {
                    eprintln!("fdai-agent ACA executor error: {e}");
                    return 2;
                }
            }
        }
        "k8s" | "aks" => match build_k8s_executor(kubeconfig, schema_expand_bin) {
            Ok(ex) => ex,
            Err(e) => {
                eprintln!("fdai-agent k8s executor error: {e}");
                return 2;
            }
        },
        other => {
            eprintln!("unsupported --runtime '{other}' (expected k8s or aca)");
            return 2;
        }
    };

    if daemon_mode {
        let stale = env_u64(
            ENV_HEALTH_STALE_SECS,
            AgentLiveness::default_stale_after(poll_interval_secs, rollout_timeout_secs),
        );
        let liveness = AgentLiveness::new(stale);
        let reconciler = reconciler.with_liveness(std::sync::Arc::clone(&liveness));
        if let Some(addr) = env_non_empty(ENV_HEALTH_ADDR) {
            match spawn_health_server(&addr, liveness).await {
                Ok(bound) => eprintln!("[fdai-agent] health endpoint listening on http://{bound}/healthz"),
                Err(e) => {
                    eprintln!("fdai-agent health endpoint error: {e}");
                    return 2;
                }
            }
        }
        match reconciler.run_poll_loop(executor.as_ref()).await {
            Ok(_) => 0,
            Err(err) => {
                eprintln!("fdai-agent daemon error: {err}");
                1
            }
        }
    } else {
        match reconciler.reconcile_once(executor.as_ref()).await {
            Ok(outcome) => {
                println!("{outcome:?}");
                match outcome {
                    ReconcileOutcome::Failed { .. } | ReconcileOutcome::Rejected { .. } => 1,
                    _ => 0,
                }
            }
            Err(err) => {
                eprintln!("fdai-agent reconcile error: {err}");
                1
            }
        }
    }
}
