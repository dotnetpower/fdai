// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Azure deployment and guarded teardown dispatcher for `fdaictl` / `fdai-deployment-cli`.
//! Preserves strict fail-closed artifact-source boundaries:
//! - `--source <checkout>`: executes the repository's Zero-Python Azure deployment workflow.
//! - `--hub <checkout>`: requires `--hub-public-key <pem>` and deploys the verified signed Release
//!   (`hub_provision`); it never silently falls back to `--source`.
//! - `--offline-kit <archive>`: always refused, because no kit can be built or installed.
//! - `teardown azure`: requires explicit `--confirm-delete-rg <rg>` matching `--resource-group <rg>`.
#![forbid(unsafe_code)]

use crate::hub_provision;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const CLI_VERSION: &str = env!("CARGO_PKG_VERSION");

const GENERAL_HELP: &str = "\
fdaictl — FDAI Pure-Rust deployment CLI

Usage:
  fdaictl [--help | --version | version [--output json]]
  fdaictl provision [azure | aks-observer] [OPTIONS]
  fdaictl teardown azure --resource-group <rg> --confirm-delete-rg <rg> [--entra-app-id <app-id>]
  fdaictl log [inspect | analyze | interactive] <paths...> [OPTIONS]
  fdaictl entitlement status [--output text|json]
  fdaictl copilot status [--output text|json]
  fdaictl report [sample | render | analyze] [OPTIONS]
  fdaictl analyze <input.csv|tsv|json|jsonl|-> --out <path.xlsx> [OPTIONS]

Examples:
  fdaictl log inspect ./logs/
  fdaictl log analyze ./logs/ --date 2026-10-01 --report-html ./report.html --report-xlsx ./report.xlsx --copilot auto
  fdaictl entitlement status --output json
  fdaictl copilot status
  scripts/deployment/azure/fdai-up.sh --source . --region koreacentral
  fdaictl provision azure --source . --region koreacentral --dry-run
  fdaictl provision azure --hub . --hub-public-key /trusted/release-hub-public.pem --region koreacentral
";

const PROVISION_HELP: &str = "\
fdaictl provision — Provision FDAI infrastructure and runtime components

Subcommands:
  azure          Deploy FDAI to Azure using --hub (default via fdai-up.sh) or --source
  aks-observer   Recommend, configure, verify, or export an AKS observer plan

Run `fdaictl provision azure --help` for Azure deployment options.
";

const PROVISION_AZURE_HELP: &str = "\
fdaictl provision azure — Deploy FDAI to Azure from a Release Hub or a local checkout

Artifact source (select exactly one):
  --hub <checkout>             Deploy signed Release Hub images (requires --hub-public-key)
  --source <checkout>          Deploy from a local checkout (builds Pure-Rust images in your ACR)

Release Hub options (only with --hub):
  --hub-public-key <pem>       Independently trusted Release Hub Ed25519 public key PEM
                               (or set FDAI_HUB_PUBLIC_KEY)
  --hub-channel <channel>      RELEASE (default), RELEASE_CANDIDATE, or DEV
  --hub-release <version>      Exact Release version (default: latest in the channel)
  --hub-url <https-origin>     Release Hub (default: https://hub.msfdai.com)

Source options (only with --source):
  --image-tag <tag>            Container image tag (default: latest)
  --skip-build                 Reuse existing ACR images instead of rebuilding

Common options:
  --region <azure-region>      Target Azure region (e.g. koreacentral, westus3)
  --runtime <aca|aks>          Compute runtime (default: aca)
  --database <managed|self-hosted>
                               PostgreSQL mode (default: managed)
  --resource-group <rg>        Target Azure resource group name
  --acr-name <name>            Azure Container Registry name
  --entra-app-name <name>      Custom Entra ID app display name (isolates test deployments)
  --installation-report <on|off>
                               With --hub: tell the Release Hub the subscription ID, version, and region of
                               this installation at the end (default: on). off sends nothing.
  --dry-run                    Print the deployment plan without changing Azure
  --help, -h                   Show this help text without contacting Azure

Offline installation isn't available in this version: --offline-kit is refused.
";

const OFFLINE_KIT_UNAVAILABLE: &str = "\
offline installation isn't available in this version: no FDAI command builds or installs an offline kit. Nothing was changed.
Supported commands, on a machine with internet access:
  scripts/deployment/azure/fdai-up.sh --hub-public-key <trusted-public.pem> --region <region>
  scripts/deployment/azure/fdai-up.sh --source . --region <region>
For a private network, use Lifecycle Hub: docs/user-guide/lifecycle-hub-get-started.md";

const TEARDOWN_AZURE_HELP: &str = "\
fdaictl teardown azure — Guarded deletion of an isolated FDAI deployment resource group

Required options:
  --resource-group <rg>        Azure resource group to delete
  --confirm-delete-rg <rg>     Must exactly match --resource-group (fail-closed confirmation)

Optional:
  --entra-app-id <app-id>      Also delete the isolated test Entra ID app registration by appId
  --no-wait                    Do not wait for Azure resource group deletion to finish
  --dry-run                    Print the teardown plan without deleting Azure resources
";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArtifactSource {
    Source(PathBuf),
    Hub(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvisionAzurePlan {
    pub source: ArtifactSource,
    pub hub_public_key: Option<PathBuf>,
    pub hub_url: Option<String>,
    pub hub_channel: Option<String>,
    pub hub_release: Option<String>,
    pub installation_report: Option<String>,
    pub region: Option<String>,
    pub runtime: Option<String>,
    pub database: Option<String>,
    pub resource_group: Option<String>,
    pub acr_name: Option<String>,
    pub entra_app_name: Option<String>,
    pub image_tag: Option<String>,
    pub edition: Option<String>,
    pub default_lang: Option<String>,
    pub custom_domain: Option<String>,
    pub dns_rg: Option<String>,
    pub dns_zone: Option<String>,
    pub pg_server: Option<String>,
    pub pg_rg: Option<String>,
    pub storage_account: Option<String>,
    pub storage_share: Option<String>,
    pub aks_cluster: Option<String>,
    pub aks_node_count: Option<String>,
    pub aks_vm_size: Option<String>,
    pub aks_service_type: Option<String>,
    pub k8s_namespace: Option<String>,
    pub no_allow_azure_services: bool,
    pub skip_build: bool,
    pub dry_run: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliError {
    pub exit_code: i32,
    pub message: String,
}

impl CliError {
    pub(crate) fn usage(msg: impl Into<String>) -> Self {
        Self {
            exit_code: 2,
            message: msg.into(),
        }
    }

    pub(crate) fn runtime(msg: impl Into<String>) -> Self {
        Self {
            exit_code: 1,
            message: msg.into(),
        }
    }
}

fn next_arg_value(args: &[String], idx: &mut usize, flag: &str) -> Result<String, CliError> {
    if let Some(rest) = args[*idx].split_once('=').map(|(_, v)| v) {
        if rest.trim().is_empty() {
            return Err(CliError::usage(format!("{flag} requires a non-empty value")));
        }
        return Ok(rest.to_string());
    }
    *idx += 1;
    let Some(val) = args.get(*idx) else {
        return Err(CliError::usage(format!("{flag} requires a value")));
    };
    if val.trim().is_empty() {
        return Err(CliError::usage(format!("{flag} requires a non-empty value")));
    }
    Ok(val.clone())
}

fn is_safe_slug(val: &str) -> bool {
    !val.is_empty()
        && val.len() <= 90
        && val
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && val.as_bytes()[0].is_ascii_alphanumeric()
}

fn is_safe_region(val: &str) -> bool {
    (3..=40).contains(&val.len())
        && val
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn is_protected_rg_name(rg: &str) -> bool {
    let low = rg.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "default-activitylogalerts"
            | "mcapsgovernance"
            | "networkwatcherrg"
            | "rg-common"
            | "rg-fdai-dev-wus3"
            | "rg-fdaiaks-dev-wus2"
            | "rg-fdairh2610-release"
            | "rg-fdai202610-ops-wus3"
    ) || low.starts_with("defaultresourcegroup-")
}

/// Parse `provision azure` CLI flags into a validated plan without touching Azure.
pub fn parse_provision_azure_args(args: &[String]) -> Result<Option<ProvisionAzurePlan>, CliError> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return Ok(None);
    }

    let mut source: Option<ArtifactSource> = None;
    let mut hub_public_key: Option<PathBuf> = std::env::var("FDAI_HUB_PUBLIC_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let mut hub_url = None;
    let mut hub_channel = None;
    let mut hub_release = None;
    let mut installation_report = None;
    let mut region = None;
    let mut runtime = None;
    let mut database = None;
    let mut resource_group = None;
    let mut acr_name = None;
    let mut entra_app_name = None;
    let mut image_tag = None;
    let mut edition = None;
    let mut default_lang = None;
    let mut custom_domain = None;
    let mut dns_rg = None;
    let mut dns_zone = None;
    let mut pg_server = None;
    let mut pg_rg = None;
    let mut storage_account = None;
    let mut storage_share = None;
    let mut aks_cluster = None;
    let mut aks_node_count = None;
    let mut aks_vm_size = None;
    let mut aks_service_type = None;
    let mut k8s_namespace = None;
    let mut no_allow_azure_services = false;
    let mut skip_build = false;
    let mut dry_run = false;

    let mut idx = 0_usize;
    while idx < args.len() {
        let raw = args[idx].as_str();
        let flag = raw.split_once('=').map_or(raw, |(k, _)| k);
        match flag {
            "--source" => {
                if source.is_some() {
                    return Err(CliError::usage(
                        "conflicting artifact sources: specify exactly one of --source or --hub",
                    ));
                }
                let val = next_arg_value(args, &mut idx, "--source")?;
                source = Some(ArtifactSource::Source(PathBuf::from(val)));
            }
            "--hub" => {
                if source.is_some() {
                    return Err(CliError::usage(
                        "conflicting artifact sources: specify exactly one of --source or --hub",
                    ));
                }
                let val = next_arg_value(args, &mut idx, "--hub")?;
                source = Some(ArtifactSource::Hub(PathBuf::from(val)));
            }
            "--offline-kit" => return Err(CliError::usage(OFFLINE_KIT_UNAVAILABLE)),
            "--hub-public-key" => {
                let val = next_arg_value(args, &mut idx, "--hub-public-key")?;
                hub_public_key = Some(PathBuf::from(val));
            }
            "--hub-url" => {
                let val = next_arg_value(args, &mut idx, "--hub-url")?;
                if !hub_provision::is_https_origin(&val) {
                    return Err(CliError::usage(format!(
                        "invalid --hub-url '{val}' (expected an HTTPS origin without path or credentials)"
                    )));
                }
                hub_url = Some(val);
            }
            "--hub-channel" => {
                let val = next_arg_value(args, &mut idx, "--hub-channel")?;
                if !matches!(val.as_str(), "DEV" | "RELEASE_CANDIDATE" | "RELEASE") {
                    return Err(CliError::usage(format!(
                        "invalid --hub-channel '{val}' (expected RELEASE, RELEASE_CANDIDATE, or DEV)"
                    )));
                }
                hub_channel = Some(val);
            }
            "--hub-release" => {
                let val = next_arg_value(args, &mut idx, "--hub-release")?;
                if !is_safe_slug(&val) {
                    return Err(CliError::usage(format!("invalid --hub-release '{val}'")));
                }
                hub_release = Some(val);
            }
            "--region" | "-l" => {
                let val = next_arg_value(args, &mut idx, "--region")?;
                if !is_safe_region(&val) {
                    return Err(CliError::usage(format!(
                        "invalid --region '{val}' (expected lowercase Azure region slug)"
                    )));
                }
                if let Err(err) = fdai_contracts::azure_naming::azure_region_short_name(&val) {
                    return Err(CliError::usage(format!("invalid --region '{val}': {err}")));
                }
                region = Some(val);
            }
            "--runtime" | "-r" => {
                let val = next_arg_value(args, &mut idx, "--runtime")?;
                if !matches!(val.as_str(), "aca" | "container-apps" | "aks") {
                    return Err(CliError::usage(format!(
                        "invalid --runtime '{val}' (expected aca or aks)"
                    )));
                }
                runtime = Some(val);
            }
            "--database" | "--db-mode" | "-d" => {
                let val = next_arg_value(args, &mut idx, "--database")?;
                if !matches!(
                    val.as_str(),
                    "managed" | "postgres-flex" | "self-hosted" | "postgres-aks" | "postgres-aca"
                ) {
                    return Err(CliError::usage(format!(
                        "invalid --database '{val}' (expected managed or self-hosted)"
                    )));
                }
                database = Some(val);
            }
            "--resource-group" | "-g" => {
                let val = next_arg_value(args, &mut idx, "--resource-group")?;
                if let Err(err) = fdai_contracts::azure_naming::validate_caf_resource_name(
                    fdai_contracts::azure_naming::CafResourceKind::ResourceGroup,
                    &val,
                ) {
                    return Err(CliError::usage(format!(
                        "invalid --resource-group '{val}': {err}"
                    )));
                }
                resource_group = Some(val);
            }
            "--acr-name" => {
                let val = next_arg_value(args, &mut idx, "--acr-name")?;
                if let Err(err) = fdai_contracts::azure_naming::validate_caf_resource_name(
                    fdai_contracts::azure_naming::CafResourceKind::ContainerRegistry,
                    &val,
                ) {
                    return Err(CliError::usage(format!("invalid --acr-name '{val}': {err}")));
                }
                acr_name = Some(val);
            }
            "--entra-app-name" => {
                let val = next_arg_value(args, &mut idx, "--entra-app-name")?;
                if !is_safe_slug(&val) {
                    return Err(CliError::usage(format!("invalid --entra-app-name '{val}'")));
                }
                entra_app_name = Some(val);
            }
            "--image-tag" => image_tag = Some(next_arg_value(args, &mut idx, "--image-tag")?),
            "--edition" => edition = Some(next_arg_value(args, &mut idx, "--edition")?),
            "--default-lang" => {
                default_lang = Some(next_arg_value(args, &mut idx, "--default-lang")?)
            }
            "--custom-domain" => {
                custom_domain = Some(next_arg_value(args, &mut idx, "--custom-domain")?)
            }
            "--dns-rg" => dns_rg = Some(next_arg_value(args, &mut idx, "--dns-rg")?),
            "--dns-zone" => dns_zone = Some(next_arg_value(args, &mut idx, "--dns-zone")?),
            "--pg-server" => pg_server = Some(next_arg_value(args, &mut idx, "--pg-server")?),
            "--pg-rg" => pg_rg = Some(next_arg_value(args, &mut idx, "--pg-rg")?),
            "--storage-account" => {
                let val = next_arg_value(args, &mut idx, "--storage-account")?;
                if let Err(err) = fdai_contracts::azure_naming::validate_caf_resource_name(
                    fdai_contracts::azure_naming::CafResourceKind::StorageAccount,
                    &val,
                ) {
                    return Err(CliError::usage(format!(
                        "invalid --storage-account '{val}': {err}"
                    )));
                }
                storage_account = Some(val);
            }
            "--storage-share" => {
                storage_share = Some(next_arg_value(args, &mut idx, "--storage-share")?)
            }
            "--aks-cluster" => {
                let val = next_arg_value(args, &mut idx, "--aks-cluster")?;
                if let Err(err) = fdai_contracts::azure_naming::validate_caf_resource_name(
                    fdai_contracts::azure_naming::CafResourceKind::AksCluster,
                    &val,
                ) {
                    return Err(CliError::usage(format!(
                        "invalid --aks-cluster '{val}': {err}"
                    )));
                }
                aks_cluster = Some(val);
            }
            "--aks-node-count" => {
                aks_node_count = Some(next_arg_value(args, &mut idx, "--aks-node-count")?)
            }
            "--aks-vm-size" => {
                aks_vm_size = Some(next_arg_value(args, &mut idx, "--aks-vm-size")?)
            }
            "--aks-service-type" => {
                aks_service_type = Some(next_arg_value(args, &mut idx, "--aks-service-type")?)
            }
            "--k8s-namespace" => {
                k8s_namespace = Some(next_arg_value(args, &mut idx, "--k8s-namespace")?)
            }
            "--installation-report" => {
                let val = next_arg_value(args, &mut idx, "--installation-report")?;
                if !matches!(val.as_str(), "on" | "off") {
                    return Err(CliError::usage("--installation-report must be on or off"));
                }
                installation_report = Some(val);
            }
            "--no-allow-azure-services" => no_allow_azure_services = true,
            "--skip-build" => skip_build = true,
            "--dry-run" => dry_run = true,
            "--progress" => {
                let _ = next_arg_value(args, &mut idx, "--progress")?;
            }
            other => {
                return Err(CliError::usage(format!(
                    "unknown option '{other}'. Run `fdaictl provision azure --help` for valid options."
                )));
            }
        }
        idx += 1;
    }

    let Some(selected_source) = source else {
        return Err(CliError::usage(
            "artifact source is required: specify --source <checkout> or --hub <checkout>. Run `fdaictl provision azure --help`.",
        ));
    };
    match &selected_source {
        ArtifactSource::Hub(_) if image_tag.is_some() || skip_build => {
            return Err(CliError::usage(
                "--image-tag and --skip-build apply only to --source; use --hub-release <version> to select a Release",
            ));
        }
        ArtifactSource::Source(_)
            if hub_url.is_some()
                || hub_channel.is_some()
                || hub_release.is_some()
                || installation_report.is_some() =>
        {
            return Err(CliError::usage(
                "--hub-url, --hub-channel, --hub-release, and --installation-report apply only to --hub",
            ));
        }
        _ => {}
    }

    Ok(Some(ProvisionAzurePlan {
        source: selected_source,
        hub_public_key,
        hub_url,
        hub_channel,
        hub_release,
        installation_report,
        region,
        runtime,
        database,
        resource_group,
        acr_name,
        entra_app_name,
        image_tag,
        edition,
        default_lang,
        custom_domain,
        dns_rg,
        dns_zone,
        pg_server,
        pg_rg,
        storage_account,
        storage_share,
        aks_cluster,
        aks_node_count,
        aks_vm_size,
        aks_service_type,
        k8s_namespace,
        no_allow_azure_services,
        skip_build,
        dry_run,
    }))
}

pub fn build_source_deploy_script_args(plan: &ProvisionAzurePlan) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_opt = |flag: &str, val: &Option<String>| {
        if let Some(v) = val {
            out.push(String::from(flag));
            out.push(v.clone());
        }
    };
    push_opt("--runtime", &plan.runtime);
    push_opt("--database", &plan.database);
    push_opt("--resource-group", &plan.resource_group);
    push_opt("--region", &plan.region);
    push_opt("--acr-name", &plan.acr_name);
    push_opt("--entra-app-name", &plan.entra_app_name);
    push_opt("--image-tag", &plan.image_tag);
    push_opt("--edition", &plan.edition);
    push_opt("--default-lang", &plan.default_lang);
    push_opt("--custom-domain", &plan.custom_domain);
    push_opt("--dns-rg", &plan.dns_rg);
    push_opt("--dns-zone", &plan.dns_zone);
    push_opt("--pg-server", &plan.pg_server);
    push_opt("--pg-rg", &plan.pg_rg);
    push_opt("--storage-account", &plan.storage_account);
    push_opt("--storage-share", &plan.storage_share);
    push_opt("--aks-cluster", &plan.aks_cluster);
    push_opt("--aks-node-count", &plan.aks_node_count);
    push_opt("--aks-vm-size", &plan.aks_vm_size);
    push_opt("--aks-service-type", &plan.aks_service_type);
    push_opt("--installation-report", &plan.installation_report);
    push_opt("--k8s-namespace", &plan.k8s_namespace);
    if plan.no_allow_azure_services {
        out.push(String::from("--no-allow-azure-services"));
    }
    if plan.skip_build {
        out.push(String::from("--skip-build"));
    }
    if plan.dry_run {
        out.push(String::from("--dry-run"));
    }
    out
}

fn verify_active_azure_session() -> Result<(), CliError> {
    let output = Command::new("az")
        .args(["account", "show", "--query", "{subscription:id,name:name}", "--output", "json"])
        .output()
        .map_err(|e| CliError::runtime(format!("failed to invoke Azure CLI (`az`): {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::runtime(format!(
            "active Azure CLI session required (run `az login` first): {}",
            stderr.trim()
        )));
    }
    Ok(())
}

/// Runs the Azure deployment script of `checkout`, after the sign-in check unless it is a dry run.
pub(crate) fn run_deploy_script(
    checkout: &Path,
    script_args: &[String],
    environment: &[(&str, &str)],
    dry_run: bool,
) -> Result<String, CliError> {
    let script = checkout.join("scripts/deployment/azure/deploy-console-azure.sh");
    if !script.is_file() {
        return Err(CliError::runtime(format!(
            "Azure deployment script not found at {}",
            script.display()
        )));
    }
    if !dry_run {
        verify_active_azure_session()?;
    }
    let status = Command::new("bash")
        .arg(&script)
        .args(script_args)
        .envs(environment.iter().copied())
        .current_dir(checkout)
        .status()
        .map_err(|e| CliError::runtime(format!("failed to launch {}: {e}", script.display())))?;
    if !status.success() {
        return Err(CliError::runtime(format!(
            "Azure deployment failed with exit status {:?}",
            status.code()
        )));
    }
    Ok(String::new())
}

fn execute_source_provision(checkout: &Path, plan: &ProvisionAzurePlan) -> Result<String, CliError> {
    run_deploy_script(
        checkout,
        &build_source_deploy_script_args(plan),
        &[],
        plan.dry_run,
    )
}

pub fn run_teardown_azure_cli(args: &[String]) -> Result<String, CliError> {
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        return Ok(String::from(TEARDOWN_AZURE_HELP));
    }
    let mut rg: Option<String> = None;
    let mut confirm_rg: Option<String> = None;
    let mut entra_app_id: Option<String> = None;
    let mut no_wait = false;
    let mut dry_run = false;

    let mut idx = 0_usize;
    while idx < args.len() {
        let raw = args[idx].as_str();
        let flag = raw.split_once('=').map_or(raw, |(k, _)| k);
        match flag {
            "--resource-group" | "-g" => {
                let val = next_arg_value(args, &mut idx, "--resource-group")?;
                if !is_safe_slug(&val) {
                    return Err(CliError::usage(format!("invalid --resource-group '{val}'")));
                }
                rg = Some(val);
            }
            "--confirm-delete-rg" => {
                confirm_rg = Some(next_arg_value(args, &mut idx, "--confirm-delete-rg")?);
            }
            "--entra-app-id" => {
                let val = next_arg_value(args, &mut idx, "--entra-app-id")?;
                if !is_safe_slug(&val) {
                    return Err(CliError::usage(format!("invalid --entra-app-id '{val}'")));
                }
                entra_app_id = Some(val);
            }
            "--no-wait" => no_wait = true,
            "--dry-run" => dry_run = true,
            other => return Err(CliError::usage(format!("unknown teardown option '{other}'"))),
        }
        idx += 1;
    }

    let Some(target_rg) = rg else {
        return Err(CliError::usage("--resource-group <rg> is required"));
    };
    if is_protected_rg_name(&target_rg) {
        return Err(CliError::usage(format!(
            "refusing to tear down protected or shared resource group '{target_rg}'"
        )));
    }
    if confirm_rg.as_deref() != Some(target_rg.as_str()) {
        return Err(CliError::usage(format!(
            "explicit confirmation required: pass --confirm-delete-rg '{target_rg}' to delete this resource group"
        )));
    }
    if dry_run {
        return Ok(format!(
            "[fdaictl] DRY-RUN teardown azure plan: resource_group={target_rg} entra_app_id={} no_wait={no_wait}",
            entra_app_id.as_deref().unwrap_or("none")
        ));
    }

    verify_active_azure_session()?;

    if let Some(app_id) = entra_app_id.as_deref() {
        let app_status = Command::new("az")
            .args(["ad", "app", "delete", "--id", app_id])
            .status()
            .map_err(|e| CliError::runtime(format!("failed to invoke az ad app delete: {e}")))?;
        if !app_status.success() {
            return Err(CliError::runtime(format!(
                "failed to delete Entra ID app registration '{app_id}'"
            )));
        }
    }

    let mut rg_cmd = Command::new("az");
    rg_cmd.args(["group", "delete", "--name", &target_rg, "--yes"]);
    if no_wait {
        rg_cmd.arg("--no-wait");
    }
    let rg_status = rg_cmd
        .status()
        .map_err(|e| CliError::runtime(format!("failed to invoke az group delete: {e}")))?;
    if !rg_status.success() {
        return Err(CliError::runtime(format!(
            "failed to delete Azure resource group '{target_rg}'"
        )));
    }
    Ok(format!(
        "[fdaictl] teardown azure completed: resource_group={target_rg} entra_app_id={}",
        entra_app_id.as_deref().unwrap_or("none")
    ))
}

/// Dispatch top-level `fdaictl` discovery, `version`, `provision`, and `teardown` commands.
/// Returns `None` when the command should continue to legacy/ops handlers in `main.rs`.
pub fn dispatch_deployment_cli(args: &[String]) -> Option<Result<String, CliError>> {
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h" | "help") {
        return Some(Ok(String::from(GENERAL_HELP)));
    }
    match args[0].as_str() {
        "--version" | "version" => {
            let wants_json = args.windows(2).any(|w| w[0] == "--output" && w[1] == "json")
                || args.iter().any(|a| a == "--output=json");
            if wants_json {
                return Some(Ok(format!(
                    "{{\"name\":\"fdaictl\",\"version\":\"{CLI_VERSION}\",\"runtime\":\"pure-rust\"}}"
                )));
            }
            return Some(Ok(format!("fdaictl {CLI_VERSION} (Pure-Rust)")));
        }
        "provision" => {
            let Some(target) = args.get(1).map(String::as_str) else {
                return Some(Ok(String::from(PROVISION_HELP)));
            };
            match target {
                "--help" | "-h" | "help" => return Some(Ok(String::from(PROVISION_HELP))),
                "azure" => {
                    let rest = &args[2..];
                    return Some(match parse_provision_azure_args(rest) {
                        Ok(None) => Ok(String::from(PROVISION_AZURE_HELP)),
                        Ok(Some(plan)) => match &plan.source {
                            ArtifactSource::Source(path) => execute_source_provision(path, &plan),
                            ArtifactSource::Hub(path) => {
                                hub_provision::execute_hub_provision(path, &plan)
                            }
                        },
                        Err(err) => Err(err),
                    });
                }
                "aks-observer" => return None,
                other => {
                    return Some(Err(CliError::usage(format!(
                        "unknown provision target '{other}'. Run `fdaictl provision --help`."
                    ))));
                }
            }
        }
        "teardown" => {
            let Some(target) = args.get(1).map(String::as_str) else {
                return Some(Ok(String::from(TEARDOWN_AZURE_HELP)));
            };
            match target {
                "--help" | "-h" | "help" => return Some(Ok(String::from(TEARDOWN_AZURE_HELP))),
                "azure" => return Some(run_teardown_azure_cli(&args[2..])),
                other => {
                    return Some(Err(CliError::usage(format!(
                        "unknown teardown target '{other}'. Expected `azure`."
                    ))));
                }
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn discovery_help_and_version_succeed_without_azure_access() {
        let help = dispatch_deployment_cli(&[]).expect("handled").expect("ok");
        assert!(help.contains("fdaictl provision"));

        let ver = dispatch_deployment_cli(&s(&["version", "--output", "json"]))
            .expect("handled")
            .expect("ok");
        assert!(ver.contains("\"name\":\"fdaictl\""));
        assert!(ver.contains("\"runtime\":\"pure-rust\""));

        let az_help = dispatch_deployment_cli(&s(&["provision", "azure", "--help"]))
            .expect("handled")
            .expect("ok");
        assert!(az_help.contains("--source <checkout>"));
        assert!(az_help.contains("--hub-public-key"));
    }

    #[test]
    fn conflicting_or_missing_sources_fail_closed_with_usage_exit_2() {
        let missing = parse_provision_azure_args(&s(&["--region", "koreacentral"]))
            .expect_err("missing source must fail closed");
        assert_eq!(missing.exit_code, 2);

        let conflict = parse_provision_azure_args(&s(&[
            "--source",
            ".",
            "--hub",
            ".",
            "--region",
            "koreacentral",
        ]))
        .expect_err("conflicting sources must fail closed");
        assert_eq!(conflict.exit_code, 2);
    }

    #[test]
    fn hub_mode_without_public_key_fails_closed_and_never_falls_back_to_source() {
        let err = dispatch_deployment_cli(&s(&["provision", "azure", "--hub", "."]))
            .expect("handled")
            .expect_err("hub mode without key must fail closed");
        assert_eq!(err.exit_code, 2);
        assert!(err.message.contains("Refusing to fall back to --source"));
    }

    #[test]
    fn offline_kit_is_refused_with_the_supported_commands_even_as_a_dry_run() {
        for dry_run in [None, Some("--dry-run")] {
            let mut args = s(&["provision", "azure", "--offline-kit", "/tmp/kit.tar.gz"]);
            args.extend(dry_run.map(String::from));
            let err = dispatch_deployment_cli(&args)
                .expect("handled")
                .expect_err("an offline kit can't be installed");
            assert_eq!(err.exit_code, 2);
            assert!(err.message.contains("isn't available"));
            assert!(err.message.contains("fdai-up.sh --source . --region <region>"));
        }
    }

    #[test]
    fn hub_and_source_options_are_not_mixed() {
        for args in [
            ["--hub", ".", "--image-tag", "latest"],
            ["--source", ".", "--hub-channel", "DEV"],
            ["--hub", ".", "--hub-channel", "NIGHTLY"],
            ["--hub", ".", "--hub-url", "http://hub.example.com"],
            ["--hub", ".", "--installation-report", "maybe"],
            ["--source", ".", "--installation-report", "off"],
        ] {
            let err = parse_provision_azure_args(&s(&args)).expect_err("must be refused");
            assert_eq!(err.exit_code, 2, "{args:?}");
        }
    }

    #[test]
    fn hub_mode_passes_the_installation_report_choice_only_when_it_is_given() {
        let mapped = |args: &[&str]| {
            let plan = parse_provision_azure_args(&s(args)).expect("valid").expect("plan");
            build_source_deploy_script_args(&plan)
        };
        assert_eq!(
            mapped(&["--hub", ".", "--installation-report", "off"]),
            s(&["--installation-report", "off"])
        );
        assert!(mapped(&["--hub", "."]).is_empty());
    }

    #[test]
    fn source_mode_maps_all_supported_flags_for_deploy_console_azure() {
        let plan = parse_provision_azure_args(&s(&[
            "--source",
            ".",
            "--region",
            "koreacentral",
            "--runtime",
            "aca",
            "--database",
            "self-hosted",
            "--resource-group",
            "rg-fdai-test-krc",
            "--entra-app-name",
            "fdai-console-test-krc",
            "--dry-run",
        ]))
        .expect("valid")
        .expect("plan");
        let mapped = build_source_deploy_script_args(&plan);
        assert_eq!(
            mapped,
            s(&[
                "--runtime",
                "aca",
                "--database",
                "self-hosted",
                "--resource-group",
                "rg-fdai-test-krc",
                "--region",
                "koreacentral",
                "--entra-app-name",
                "fdai-console-test-krc",
                "--dry-run",
            ])
        );
    }

    #[test]
    fn teardown_azure_enforces_exact_confirmation_and_blocks_protected_rgs() {
        let mismatch = run_teardown_azure_cli(&s(&[
            "--resource-group",
            "rg-fdai-test-1",
            "--confirm-delete-rg",
            "rg-other",
        ]))
        .expect_err("mismatched confirmation must fail closed");
        assert_eq!(mismatch.exit_code, 2);

        let protected = run_teardown_azure_cli(&s(&[
            "--resource-group",
            "rg-fdaiaks-dev-wus2",
            "--confirm-delete-rg",
            "rg-fdaiaks-dev-wus2",
            "--dry-run",
        ]))
        .expect_err("protected RG must be refused");
        assert_eq!(protected.exit_code, 2);

        let dry = run_teardown_azure_cli(&s(&[
            "--resource-group",
            "rg-fdai-e2e-verify-01",
            "--confirm-delete-rg",
            "rg-fdai-e2e-verify-01",
            "--dry-run",
        ]))
        .expect("dry-run must succeed");
        assert!(dry.contains("DRY-RUN teardown azure plan"));
    }

    #[test]
    fn provision_azure_enforces_microsoft_caf_naming_and_reviewed_regions() {
        let bad_rg = parse_provision_azure_args(&s(&[
            "--source",
            ".",
            "--resource-group",
            "fdai-non-caf-rg",
        ]))
        .expect_err("non-CAF RG must fail");
        assert_eq!(bad_rg.exit_code, 2);

        let bad_acr = parse_provision_azure_args(&s(&[
            "--source",
            ".",
            "--acr-name",
            "cr-with-hyphen",
        ]))
        .expect_err("hyphenated ACR must fail");
        assert_eq!(bad_acr.exit_code, 2);

        let bad_sa = parse_provision_azure_args(&s(&[
            "--source",
            ".",
            "--storage-account",
            "sa123456invalid",
        ]))
        .expect_err("non-st storage account must fail");
        assert_eq!(bad_sa.exit_code, 2);

        let bad_aks = parse_provision_azure_args(&s(&[
            "--source",
            ".",
            "--aks-cluster",
            "k8s-cluster-01",
        ]))
        .expect_err("non-aks cluster name must fail");
        assert_eq!(bad_aks.exit_code, 2);

        let bad_region = parse_provision_azure_args(&s(&[
            "--source",
            ".",
            "--region",
            "unknownmarsregion",
        ]))
        .expect_err("unreviewed region must fail");
        assert_eq!(bad_region.exit_code, 2);

        let ok_plan = parse_provision_azure_args(&s(&[
            "--source",
            ".",
            "--region",
            "koreacentral",
            "--resource-group",
            "rg-fdai-aca-krc-123456",
            "--acr-name",
            "crfdaiconsole123456",
            "--storage-account",
            "stfdaipgnfs123456",
            "--aks-cluster",
            "aks-fdai-console-krc-123456",
            "--dry-run",
        ]))
        .expect("CAF-compliant flags must succeed")
        .expect("plan");
        assert_eq!(ok_plan.resource_group.as_deref(), Some("rg-fdai-aca-krc-123456"));
    }
}
