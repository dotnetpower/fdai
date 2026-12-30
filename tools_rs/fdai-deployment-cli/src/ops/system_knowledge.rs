// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust System Knowledge Service deployment preparation, Terraform plan guard,
//! Teams app ZIP package builder, and Graph API installer.
//! Replaces `scripts/deployment/system_knowledge/{prepare_deployment,guard_plan,build_teams_app,install_teams_app}.py`.
#![forbid(unsafe_code)]

use crate::ops::{
    canonical_json_string, https_json_request, is_hex64, is_sha40, sha256_bytes, utc_now_iso8601,
    write_deterministic_zip,
};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

const SK_PREFIX: &str = "module.system_knowledge_service[0].";

const BASE_ADDRESSES: &[&str] = &[
    "module.system_knowledge_service[0].azurerm_role_assignment.acr_pull",
    "module.system_knowledge_service[0].azurerm_role_assignment.claim_writer",
    "module.system_knowledge_service[0].azurerm_role_assignment.principal_map_reader",
    "module.system_knowledge_service[0].azurerm_storage_container.claims",
    "module.system_knowledge_service[0].azurerm_user_assigned_identity.service",
    "module.system_knowledge_service[0].module.container_app.azurerm_container_app.service",
    "module.system_knowledge_service[0].terraform_data.authority_contract",
];

const BOT_ADDRESSES: &[&str] = &[
    "module.system_knowledge_service[0].azurerm_bot_channel_ms_teams.service",
    "module.system_knowledge_service[0].azurerm_bot_service_azure_bot.service",
];

const FORBIDDEN_ENV_PARTS: &[&str] = &["EXECUTOR", "DATABASE", "KAFKA", "LLM", "AZURE_SUBSCRIPTION"];

fn is_valid_sk_image_ref(image: &str) -> bool {
    let Some((repo, digest)) = image.rsplit_once("@sha256:") else {
        return false;
    };
    if !is_hex64(digest) {
        return false;
    }
    repo.starts_with("ghcr.io/") || repo.contains(".azurecr.io/")
}

fn is_canonical_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (i, &c) in b.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if c != b'-' {
                return false;
            }
        } else if !matches!(c, b'0'..=b'9' | b'a'..=b'f') {
            return false;
        }
    }
    true
}

// =========================================================================
// 1. system-knowledge-prepare-deployment
// =========================================================================

pub fn run_prepare_deployment_cli(args: &[String]) -> Result<String, String> {
    let get_arg = |flag: &str| -> Result<String, String> {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| w[1].clone())
            .ok_or_else(|| format!("{flag} is required"))
    };
    let platform_outputs = PathBuf::from(get_arg("--platform-outputs")?);
    let subscription_id = get_arg("--subscription-id")?;
    let region = get_arg("--region")?;
    let environment = get_arg("--environment")?;
    let image_ref = get_arg("--image-ref")?;
    let previous_image_ref = get_arg("--previous-image-ref")?;
    let source_revision = get_arg("--source-revision")?;
    let transition = args
        .windows(2)
        .find(|w| w[0] == "--transition")
        .map(|w| w[1].clone())
        .unwrap_or_else(|| String::from("enable"));
    let transport = args
        .windows(2)
        .find(|w| w[0] == "--transport")
        .map(|w| w[1].clone())
        .unwrap_or_else(|| String::from("bot_framework"));
    let tfvars_output = PathBuf::from(get_arg("--tfvars-output")?);
    let context_output = PathBuf::from(get_arg("--context-output")?);

    if !matches!(environment.as_str(), "dev" | "staging" | "prod") {
        return Err(format!("invalid environment: {environment}"));
    }
    if !is_valid_sk_image_ref(&image_ref) || !is_valid_sk_image_ref(&previous_image_ref) {
        return Err(String::from("image_ref and previous_image_ref must be digest-pinned"));
    }
    if !is_sha40(&source_revision) {
        return Err(String::from("source_revision must be a 40-char git SHA"));
    }
    if !matches!(transition.as_str(), "bootstrap" | "enable" | "disable") {
        return Err(format!("invalid transition: {transition}"));
    }
    if !matches!(transport.as_str(), "bot_framework" | "outgoing_webhook") {
        return Err(format!("invalid transport: {transport}"));
    }

    let praw = fs::read_to_string(&platform_outputs)
        .map_err(|e| format!("read {}: {e}", platform_outputs.display()))?;
    let pdoc: Value = serde_json::from_str(&praw)
        .map_err(|e| format!("parse {}: {e}", platform_outputs.display()))?;
    let read_out = |key: &str| -> String {
        pdoc.get(key)
            .and_then(|v| v.get("value").or(Some(v)))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };

    let tfvars = json!({
        "enable_system_knowledge_service": transition != "disable",
        "environment": environment,
        "region": region,
        "subscription_id": subscription_id,
        "system_knowledge_image": image_ref,
        "system_knowledge_previous_image": previous_image_ref,
        "system_knowledge_source_revision": source_revision,
        "system_knowledge_teams_transport": transport,
        "resource_group_name": read_out("resource_group_name"),
        "container_apps_environment_id": read_out("container_apps_environment_id"),
        "key_vault_uri": read_out("key_vault_uri"),
        "storage_account_name": read_out("storage_account_name"),
    });

    let ctx_core = json!({
        "environment": environment,
        "image_ref": image_ref,
        "previous_image_ref": previous_image_ref,
        "region": region,
        "schema_version": "fdai.system-knowledge-deployment.v1",
        "source_revision": source_revision,
        "subscription_id": subscription_id,
        "teams_transport": transport,
        "transition": transition,
    });
    let digest = format!("sha256:{}", sha256_bytes(canonical_json_string(&ctx_core).as_bytes()));
    let mut ctx_full = ctx_core;
    if let Some(obj) = ctx_full.as_object_mut() {
        obj.insert(String::from("context_digest"), json!(digest));
        obj.insert(String::from("recorded_at"), json!(utc_now_iso8601()));
        obj.insert(
            String::from("cost_profile"),
            json!({ "schema_version": "fdai.system-knowledge-cost.v1", "scale_to_zero": true }),
        );
    }

    if let Some(p) = tfvars_output.parent() {
        fs::create_dir_all(p).map_err(|e| format!("mkdir {}: {e}", p.display()))?;
    }
    if let Some(p) = context_output.parent() {
        fs::create_dir_all(p).map_err(|e| format!("mkdir {}: {e}", p.display()))?;
    }
    fs::write(&tfvars_output, format!("{}\n", canonical_json_string(&tfvars)))
        .map_err(|e| format!("write {}: {e}", tfvars_output.display()))?;
    fs::write(&context_output, format!("{}\n", canonical_json_string(&ctx_full)))
        .map_err(|e| format!("write {}: {e}", context_output.display()))?;
    Ok(digest)
}

// =========================================================================
// 2. system-knowledge-guard-plan
// =========================================================================

pub fn validate_system_knowledge_plan(
    plan: &Value,
    transition: &str,
    transport: &str,
    image_ref: &str,
) -> Result<(), String> {
    if !matches!(transition, "bootstrap" | "enable" | "disable")
        || !matches!(transport, "bot_framework" | "outgoing_webhook")
        || (transition == "bootstrap" && transport != "outgoing_webhook")
        || !is_valid_sk_image_ref(image_ref)
    {
        return Err(String::from("transition or image reference is invalid"));
    }
    let mut allowed: BTreeSet<&str> = BASE_ADDRESSES.iter().copied().collect();
    let mut expected = allowed.clone();
    for a in BOT_ADDRESSES {
        allowed.insert(a);
        if transport == "bot_framework" {
            expected.insert(a);
        }
    }

    let changes = plan
        .get("resource_changes")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("plan resource_changes must be an array"))?;
    let mut seen: BTreeMap<String, &Value> = BTreeMap::new();
    for entry in changes {
        let Some(addr) = entry.get("address").and_then(Value::as_str) else {
            return Err(String::from("plan contains an unknown or duplicate resource"));
        };
        if !allowed.contains(addr) || seen.contains_key(addr) {
            return Err(String::from("plan contains an unknown or duplicate resource"));
        }
        let actions = entry
            .pointer("/change/actions")
            .and_then(Value::as_array)
            .ok_or_else(|| String::from("plan resource action is invalid"))?;
        let action_set: BTreeSet<&str> = actions.iter().filter_map(Value::as_str).collect();
        if action_set.len() != actions.len() {
            return Err(String::from("plan resource action is invalid"));
        }
        if transition == "disable" {
            if action_set.len() != 1 || !action_set.contains("delete") {
                return Err(String::from("disable plan may contain only deletes"));
            }
        } else if action_set.contains("delete")
            || !action_set
                .iter()
                .all(|a| matches!(*a, "create" | "read" | "update"))
        {
            return Err(String::from("enable plan may not replace or delete resources"));
        }
        if let Some(after) = entry.pointer("/change/after").and_then(Value::as_object) {
            if addr == format!("{SK_PREFIX}module.container_app.azurerm_container_app.service") {
                if let Some(containers) = after
                    .get("template")
                    .and_then(Value::as_array)
                    .and_then(|t| t.first())
                    .and_then(|t| t.get("container"))
                    .and_then(Value::as_array)
                {
                    for c in containers {
                        if let Some(img) = c.get("image").and_then(Value::as_str) {
                            if img != image_ref {
                                return Err(String::from(
                                    "planned container image does not match approved image_ref",
                                ));
                            }
                        }
                        if let Some(envs) = c.get("env").and_then(Value::as_array) {
                            for e in envs {
                                let nm = e.get("name").and_then(Value::as_str).unwrap_or("");
                                if FORBIDDEN_ENV_PARTS.iter().any(|p| nm.contains(p)) {
                                    return Err(format!(
                                        "forbidden environment variable in system knowledge container: {nm}"
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
        seen.insert(addr.to_string(), entry);
    }
    if transition == "disable" {
        let actual: BTreeSet<&str> = seen.keys().map(String::as_str).collect();
        if actual != expected {
            return Err(String::from(
                "disable plan must remove the complete service boundary",
            ));
        }
    }
    Ok(())
}

pub fn run_guard_plan_cli(args: &[String]) -> Result<String, String> {
    let get_arg = |flag: &str| -> Result<String, String> {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| w[1].clone())
            .ok_or_else(|| format!("{flag} is required"))
    };
    let plan_path = PathBuf::from(get_arg("--plan-json")?);
    let transition = get_arg("--transition")?;
    let transport = args
        .windows(2)
        .find(|w| w[0] == "--transport")
        .map(|w| w[1].clone())
        .unwrap_or_else(|| String::from("bot_framework"));
    let image_ref = get_arg("--image-ref")?;
    let raw = fs::read_to_string(&plan_path)
        .map_err(|e| format!("read {}: {e}", plan_path.display()))?;
    let plan: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("parse {}: {e}", plan_path.display()))?;
    validate_system_knowledge_plan(&plan, &transition, &transport, &image_ref)?;
    Ok(String::from("system-knowledge-plan: OK"))
}

// =========================================================================
// 3. system-knowledge-build-teams-app (PNG + deterministic ZIP)
// =========================================================================

fn png_crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut combined = Vec::with_capacity(4 + data.len());
    combined.extend_from_slice(kind);
    combined.extend_from_slice(data);
    let crc = png_crc32(&combined);
    let mut out = Vec::with_capacity(12 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&combined);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

fn render_teams_icon_png(size: u32, outline: bool) -> Result<Vec<u8>, String> {
    let mut raw_pixels = Vec::with_capacity((size as usize) * (1 + (size as usize) * 4));
    let denom = (size.saturating_sub(1)).max(1) as f64;
    for y in 0..size {
        raw_pixels.push(0);
        let ny = (y as f64) / denom;
        for x in 0..size {
            let nx = (x as f64) / denom;
            let arrow = ((0.24..=0.62).contains(&nx) && (0.42..=0.58).contains(&ny))
                || ((0.48..=0.77).contains(&nx) && (ny - 0.5).abs() <= (nx - 0.48) * 0.8);
            let rgba: [u8; 4] = if outline {
                if arrow { [255, 255, 255, 255] } else { [0, 0, 0, 0] }
            } else if arrow {
                [255, 255, 255, 255]
            } else if (nx - 0.5).powi(2) + (ny - 0.5).powi(2) <= 0.22 {
                [37, 99, 235, 255]
            } else {
                [0, 0, 0, 0]
            };
            raw_pixels.extend_from_slice(&rgba);
        }
    }
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&size.to_be_bytes());
    ihdr.extend_from_slice(&size.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);

    let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
    enc.write_all(&raw_pixels).map_err(|e| format!("zlib write: {e}"))?;
    let idat = enc.finish().map_err(|e| format!("zlib finish: {e}"))?;

    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    png.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&png_chunk(b"IDAT", &idat));
    png.extend_from_slice(&png_chunk(b"IEND", &[]));
    Ok(png)
}

pub fn run_build_teams_app_cli(args: &[String]) -> Result<String, String> {
    let get_arg = |flag: &str| -> Result<String, String> {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| w[1].clone())
            .ok_or_else(|| format!("{flag} is required"))
    };
    let app_id = get_arg("--app-id")?;
    let bot_id = get_arg("--bot-id")?;
    let output = PathBuf::from(get_arg("--output")?);
    if !is_canonical_uuid(&app_id) || !is_canonical_uuid(&bot_id) {
        return Err(String::from("app-id and bot-id MUST use canonical lowercase UUID form"));
    }

    let manifest = json!({
        "$schema": "https://developer.microsoft.com/en-us/json-schemas/teams/v1.30/MicrosoftTeams.schema.json",
        "bots": [{
            "botId": bot_id,
            "isNotificationOnly": false,
            "scopes": ["team"],
            "supportsCalling": false,
            "supportsFiles": false,
            "supportsVideo": false,
        }],
        "description": {
            "full": "Read-only FDAI System Knowledge assistant for Teams channels.",
            "short": "FDAI System Knowledge assistant",
        },
        "developer": {
            "name": "FDAI",
            "privacyUrl": "https://example.invalid/privacy",
            "termsOfUseUrl": "https://example.invalid/terms",
            "websiteUrl": "https://example.invalid",
        },
        "icons": {
            "color": "color.png",
            "outline": "outline.png",
        },
        "id": app_id,
        "manifestVersion": "1.30",
        "name": {
            "full": "FDAI System Knowledge",
            "short": "FDAI Knowledge",
        },
        "packageName": "io.fdai.system.knowledge",
        "permissions": ["identity"],
        "version": "1.0.0",
    });

    let manifest_bytes = format!(
        "{}\n",
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
    )
    .into_bytes();
    let entries = vec![
        (String::from("manifest.json"), manifest_bytes),
        (String::from("color.png"), render_teams_icon_png(192, false)?),
        (String::from("outline.png"), render_teams_icon_png(32, true)?),
    ];
    write_deterministic_zip(&entries, &output)?;
    Ok(format!("system-knowledge-teams-package: {}", output.display()))
}

// =========================================================================
// 4. system-knowledge-install-teams-app
// =========================================================================

pub fn run_install_teams_app_cli(args: &[String]) -> Result<String, String> {
    let get_arg = |flag: &str| -> Result<String, String> {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| w[1].clone())
            .ok_or_else(|| format!("{flag} is required"))
    };
    let package = PathBuf::from(get_arg("--package")?);
    let team_id = get_arg("--team-id")?;
    if !package.is_file() {
        return Err(format!("Teams package not found: {}", package.display()));
    }
    if !is_canonical_uuid(&team_id) {
        return Err(String::from("team-id must be a canonical UUID"));
    }
    let token = if let Ok(t) = env::var("GRAPH_ACCESS_TOKEN") {
        t
    } else {
        let out = Command::new("az")
            .args([
                "account",
                "get-access-token",
                "--resource",
                "https://graph.microsoft.com",
                "--query",
                "accessToken",
                "-o",
                "tsv",
            ])
            .output()
            .map_err(|e| format!("az get-access-token failed: {e}"))?;
        if !out.status.success() {
            return Err(String::from("unable to obtain Microsoft Graph access token"));
        }
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let auth = format!("Bearer {token}");
    let catalog_url = "https://graph.microsoft.com/v1.0/appCatalogs/teamsApps";
    let upload = Command::new("/usr/bin/curl")
        .args([
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--max-redirs",
            "0",
            "--max-time",
            "30",
            "-X",
            "POST",
            "-H",
            &format!("Authorization: {auth}"),
            "-H",
            "Content-Type: application/zip",
            "--data-binary",
            &format!("@{}", package.display()),
            catalog_url,
        ])
        .output()
        .map_err(|e| format!("Graph upload failed: {e}"))?;
    let uploaded = upload.status.success();
    let app_catalog_id = serde_json::from_slice::<Value>(&upload.stdout)
        .ok()
        .and_then(|v| v.get("id").and_then(Value::as_str).map(String::from))
        .unwrap_or_default();

    let mut installed = false;
    if !app_catalog_id.is_empty() {
        let install_url = format!("https://graph.microsoft.com/v1.0/teams/{team_id}/installedApps");
        let body = json!({
            "teamsApp@odata.bind": format!("https://graph.microsoft.com/v1.0/appCatalogs/teamsApps('{app_catalog_id}')")
        });
        let bstr = serde_json::to_string(&body).map_err(|e| e.to_string())?;
        installed = https_json_request(
            "POST",
            &install_url,
            &[("Authorization", auth.as_str()), ("Content-Type", "application/json")],
            Some(&bstr),
            30,
            1_000_000,
        )
        .is_ok();
    }
    Ok(canonical_json_string(&json!({
        "installed": installed,
        "team_id": team_id,
        "uploaded": uploaded,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_teams_app_zip_with_png_icons() {
        let tmp = std::env::temp_dir().join(format!("fdai_teams_app_{}.zip", std::process::id()));
        let res = run_build_teams_app_cli(&[
            String::from("--app-id"),
            String::from("11111111-1111-4111-8111-111111111111"),
            String::from("--bot-id"),
            String::from("22222222-2222-4222-8222-222222222222"),
            String::from("--output"),
            tmp.to_string_lossy().into_owned(),
        ]);
        assert!(res.is_ok(), "{res:?}");
        let bytes = fs::read(&tmp).unwrap_or_default();
        assert!(bytes.starts_with(b"PK\x03\x04"));
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn guards_system_knowledge_plan_boundaries() {
        let digest = "a".repeat(64);
        let img = format!("ghcr.io/dotnetpower/fdai/fdai-system-knowledge-service@sha256:{digest}");
        let bad_plan = json!({
            "resource_changes": [{
                "address": "azurerm_resource_group.unrelated",
                "change": {"actions": ["create"]}
            }]
        });
        assert!(validate_system_knowledge_plan(&bad_plan, "enable", "bot_framework", &img).is_err());

        let good_plan = json!({
            "resource_changes": [{
                "address": "module.system_knowledge_service[0].azurerm_storage_container.claims",
                "change": {"actions": ["create"]}
            }]
        });
        assert!(validate_system_knowledge_plan(&good_plan, "enable", "outgoing_webhook", &img).is_ok());
    }
}
