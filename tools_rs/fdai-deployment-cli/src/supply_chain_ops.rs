// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust container supply-chain image target selection and artifact-only
//! service image build override commands.
//! Replaces `select_changed_images.py` and `apply_image_build_override.py`.
#![forbid(unsafe_code)]

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageTarget {
    pub target: &'static str,
    pub service: &'static str,
    pub dockerfile: &'static str,
    pub image: &'static str,
    /// `--target` stage in `dockerfile`. Without it Docker builds the last stage, the Console.
    pub stage: &'static str,
}

pub const IMAGE_TARGETS: &[ImageTarget] = &[
    ImageTarget {
        target: "core-control-plane",
        service: "core-control-plane",
        dockerfile: "deploy_rs/Dockerfile.distroless",
        image: "fdai-core-control-plane",
        stage: "core",
    },
    ImageTarget {
        target: "cost-governance",
        service: "core-control-plane",
        dockerfile: "deploy_rs/Dockerfile.distroless",
        image: "fdai-cost-governance",
        stage: "core",
    },
    ImageTarget {
        target: "operator-service",
        service: "operator-service",
        dockerfile: "deploy_rs/Dockerfile.distroless",
        image: "fdai-operator-service",
        stage: "operator",
    },
    ImageTarget {
        target: "document-ingestion-api",
        service: "document-ingestion-api",
        dockerfile: "deploy_rs/Dockerfile.distroless",
        image: "fdai-document-ingestion-api",
        stage: "document-ingestion-api",
    },
    ImageTarget {
        target: "document-processing-worker",
        service: "document-processing-worker",
        dockerfile: "deploy_rs/Dockerfile.distroless",
        image: "fdai-document-processing-worker",
        stage: "document-processing-worker",
    },
    ImageTarget {
        target: "isolated-executor",
        service: "isolated-executor",
        dockerfile: "deploy_rs/Dockerfile.distroless",
        image: "fdai-isolated-executor",
        stage: "isolated-executor",
    },
    ImageTarget {
        target: "system-knowledge-service",
        service: "system-knowledge-service",
        dockerfile: "deploy_rs/Dockerfile.distroless",
        image: "fdai-system-knowledge-service",
        stage: "system-knowledge-service",
    },
];

const ALL_TARGET_EXACT_PATHS: &[&str] = &[
    ".dockerignore",
    ".github/workflows/container-supply-chain.yml",
    ".trivyignore.yaml",
    "Cargo.toml",
    "Cargo.lock",
    "deny.toml",
    "config/service-image-build-override.json",
    "deploy_rs/Dockerfile.distroless",
    "LICENSE",
    "README.md",
];

const ALL_TARGET_PREFIXES: &[&str] = &[
    "crates/contracts/",
    "crates/core/",
    "crates/ports/",
    "crates/adapters/",
    "crates/domain/",
    "tools_rs/fdai-deployment-cli/",
];

const CORE_EXACT_PATHS: &[&str] = &[
    "docs/internals/sregym-absorption-ledger.json",
    "migrations/0000_execution_order.json",
];

const CORE_PREFIXES: &[&str] = &[
    "migrations/",
    "config/",
    "policies/",
    "provider-schema-catalog/",
    "rule-catalog/",
];

const OVERRIDE_SERVICE_IDS: &[(&str, &str)] = &[
    ("core-control-plane", "fdai-core-control-plane"),
    ("operator-service", "fdai-operator-service"),
    ("document-ingestion-api", "fdai-document-ingestion-api"),
    ("document-processing-worker", "fdai-document-processing-worker"),
    ("isolated-executor", "fdai-isolated-executor"),
];

pub fn select_requested_images(selection: &str) -> Result<Vec<ImageTarget>, String> {
    let names: Vec<&str> = selection.split(',').map(str::trim).collect();
    if names == ["all"] {
        return Ok(IMAGE_TARGETS.to_vec());
    }
    let mut selected = BTreeSet::new();
    for name in names {
        let Some(found) = IMAGE_TARGETS
            .iter()
            .find(|t| t.target == name || t.image == name)
        else {
            return Err(String::from(
                "images must name known targets or image names, or only 'all'",
            ));
        };
        if !selected.insert(found.target) {
            return Err(String::from(
                "images must not repeat a target or its image alias",
            ));
        }
    }
    Ok(IMAGE_TARGETS
        .iter()
        .copied()
        .filter(|t| selected.contains(t.target))
        .collect())
}

fn is_packaging_input(path: &str) -> bool {
    if path == "README.md" {
        return false;
    }
    for prefix in [
        "services_rs/",
        "extensions_rs/cost-governance/",
        "crates/",
    ] {
        if let Some(rel) = path.strip_prefix(prefix) {
            if rel.contains("/tests/") || rel.starts_with("docs/") || rel.contains("/docs/") {
                return false;
            }
            if rel.contains("/src/") && rel.ends_with(".rs") {
                return false;
            }
            return true;
        }
    }
    true
}

#[must_use]
pub fn select_image_targets(changed_paths: &[String], packaging_only: bool) -> Vec<ImageTarget> {
    let mut paths: Vec<&str> = changed_paths
        .iter()
        .map(|p| p.strip_prefix("./").unwrap_or(p.as_str()))
        .filter(|p| !p.is_empty())
        .collect();
    if packaging_only {
        paths.retain(|p| is_packaging_input(p));
    }
    if paths.iter().any(|p| {
        ALL_TARGET_EXACT_PATHS.contains(p)
            || ALL_TARGET_PREFIXES.iter().any(|pref| p.starts_with(pref))
    }) {
        return IMAGE_TARGETS.to_vec();
    }

    let mut selected = BTreeSet::new();
    for path in paths {
        if path.starts_with("extensions_rs/cost-governance/")
            || path.starts_with("extensions/cost-governance/")
        {
            selected.insert("cost-governance");
            continue;
        }
        if CORE_EXACT_PATHS.contains(&path) || CORE_PREFIXES.iter().any(|pref| path.starts_with(pref))
        {
            selected.insert("core-control-plane");
            selected.insert("cost-governance");
        }
        if path == "config/agent-stewardship.yaml" {
            selected.insert("document-ingestion-api");
        }
        for root_pref in ["services_rs/", "services/"] {
            if let Some(rest) = path.strip_prefix(root_pref) {
                let mut matched = false;
                for t in IMAGE_TARGETS {
                    if rest.starts_with(&format!("{}/", t.service)) {
                        selected.insert(t.target);
                        matched = true;
                    }
                }
                if !matched {
                    return IMAGE_TARGETS.to_vec();
                }
            }
        }
    }
    IMAGE_TARGETS
        .iter()
        .copied()
        .filter(|t| selected.contains(t.target))
        .collect()
}

#[must_use]
pub fn matrix_json(targets: &[ImageTarget]) -> String {
    let items: Vec<Value> = targets
        .iter()
        .map(|t| {
            json!({
                "dockerfile": t.dockerfile,
                "image": t.image,
                "service": t.service,
                "stage": t.stage,
                "target": t.target,
            })
        })
        .collect();
    serde_json::to_string(&json!({ "include": items })).unwrap_or_else(|_| String::from("{\"include\":[]}"))
}

pub fn run_select_changed_images_cli(args: &[String]) -> Result<String, String> {
    let select_all = args.iter().any(|a| a == "--all");
    let packaging_only = args.iter().any(|a| a == "--packaging-only");
    let nul_sep = args.iter().any(|a| a == "--nul");
    let explicit_images = args
        .windows(2)
        .find(|w| w[0] == "--images")
        .map(|w| w[1].as_str());

    let mode_count = usize::from(select_all)
        + usize::from(explicit_images.is_some())
        + usize::from(packaging_only);
    if mode_count > 1 {
        return Err(String::from(
            "--all, --images, and --packaging-only are mutually exclusive",
        ));
    }

    let targets = if select_all {
        IMAGE_TARGETS.to_vec()
    } else if let Some(sel) = explicit_images {
        select_requested_images(sel)?
    } else {
        let mut buf = Vec::new();
        std::io::stdin()
            .read_to_end(&mut buf)
            .map_err(|e| format!("read stdin failed: {e}"))?;
        let sep = if nul_sep { b'\0' } else { b'\n' };
        let paths: Vec<String> = buf
            .split(|&b| b == sep)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        select_image_targets(&paths, packaging_only)
    };
    let has = if targets.is_empty() { "false" } else { "true" };
    Ok(format!("matrix={}\nhas_images={has}", matrix_json(&targets)))
}

fn is_valid_override_version(v: &str) -> bool {
    let Some(rest) = v.strip_prefix("0.1.") else {
        return false;
    };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
}

fn replace_first_version_line(text: &str, version: &str) -> Option<String> {
    let mut replaced = false;
    let mut out = String::with_capacity(text.len() + 16);
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if !replaced && trimmed.starts_with("version = \"0.1.") && trimmed.ends_with('"') {
            let inner = &trimmed["version = \"".len()..trimmed.len() - 1];
            if is_valid_override_version(inner) {
                let nl = &line[trimmed.len()..];
                out.push_str(&format!("version = \"{version}\"{nl}"));
                replaced = true;
                continue;
            }
        }
        out.push_str(line);
    }
    replaced.then_some(out)
}

fn replace_cargo_lock_version(text: &str, pkg_name: &str, version: &str) -> Option<String> {
    let needle = format!("name = \"{pkg_name}\"\nversion = \"");
    let pos = text.find(&needle)?;
    let ver_start = pos + needle.len();
    let rest = &text[ver_start..];
    let ver_end_rel = rest.find('"')?;
    let current = &rest[..ver_end_rel];
    if !is_valid_override_version(current) {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 16);
    out.push_str(&text[..ver_start]);
    out.push_str(version);
    out.push_str(&rest[ver_end_rel..]);
    Some(out)
}

pub fn apply_image_build_override(repo_root: &Path) -> Result<Option<String>, String> {
    let cfg_path = repo_root.join("config/service-image-build-override.json");
    let raw = fs::read_to_string(&cfg_path)
        .map_err(|e| format!("read {}: {e}", cfg_path.display()))?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", cfg_path.display()))?;
    let Some(obj) = val.as_object() else {
        return Err(String::from("service image build override must be an object"));
    };
    let expected_keys: BTreeSet<&str> = [
        "schema_version",
        "state",
        "distribution_version",
        "services",
        "purpose",
    ]
    .into_iter()
    .collect();
    let actual_keys: BTreeSet<&str> = obj.keys().map(String::as_str).collect();
    if actual_keys != expected_keys {
        return Err(String::from("service image build override fields are invalid"));
    }
    let state = obj.get("state").and_then(Value::as_str).unwrap_or("");
    if obj.get("schema_version").and_then(Value::as_i64) != Some(1)
        || !matches!(state, "active" | "inactive")
    {
        return Err(String::from("service image build override state is invalid"));
    }
    let expected_services: Vec<&str> = OVERRIDE_SERVICE_IDS.iter().map(|(s, _)| *s).collect();
    let actual_services: Vec<&str> = obj
        .get("services")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if actual_services != expected_services {
        return Err(String::from(
            "service image build override service order is invalid",
        ));
    }
    if obj.get("purpose").and_then(Value::as_str)
        != Some("corrected-n-minus-one-transition-artifacts")
    {
        return Err(String::from(
            "service image build override purpose is invalid",
        ));
    }
    let version = obj
        .get("distribution_version")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !is_valid_override_version(version) {
        return Err(String::from(
            "service image build override version is invalid",
        ));
    }
    if state == "inactive" {
        return Ok(None);
    }

    let lock_path = repo_root.join("Cargo.lock");
    let mut lock_text = fs::read_to_string(&lock_path)
        .map_err(|e| format!("read {}: {e}", lock_path.display()))?;
    for (svc_id, crate_name) in OVERRIDE_SERVICE_IDS {
        let cargo_toml = repo_root.join("services_rs").join(svc_id).join("Cargo.toml");
        let cur = fs::read_to_string(&cargo_toml)
            .map_err(|e| format!("read {}: {e}", cargo_toml.display()))?;
        let next = replace_first_version_line(&cur, version)
            .ok_or_else(|| format!("cannot replace one project version: {}", cargo_toml.display()))?;
        fs::write(&cargo_toml, next)
            .map_err(|e| format!("write {}: {e}", cargo_toml.display()))?;
        lock_text = replace_cargo_lock_version(&lock_text, crate_name, version)
            .ok_or_else(|| format!("cannot replace one lock version: {crate_name}"))?;
    }
    fs::write(&lock_path, lock_text)
        .map_err(|e| format!("write {}: {e}", lock_path.display()))?;
    Ok(Some(version.to_string()))
}

pub fn run_apply_image_build_override_cli(args: &[String]) -> Result<String, String> {
    let root = args
        .windows(2)
        .find(|w| w[0] == "--repository-root")
        .map(|w| std::path::PathBuf::from(&w[1]))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")));
    let ver = apply_image_build_override(&root)?;
    Ok(format!(
        "service-image-build-override: {}",
        ver.as_deref().unwrap_or("inactive")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_service_targets_for_rust_paths_and_global_manifests() {
        let single = select_image_targets(&[String::from("services_rs/operator-service/src/main.rs")], false);
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].target, "operator-service");

        let all = select_image_targets(&[String::from("Cargo.toml")], false);
        assert_eq!(all.len(), IMAGE_TARGETS.len());

        let pkg_only = select_image_targets(&[String::from("services_rs/operator-service/src/main.rs")], true);
        assert!(pkg_only.is_empty());
    }

    fn repo_file(relative: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(relative);
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    /// The program that the stage named `stage` starts, or `None` when there is no such stage.
    fn stage_program(dockerfile: &str, stage: &str) -> Option<String> {
        let mut lines = dockerfile.lines().skip_while(|line| {
            !(line.starts_with("FROM ") && line.split_whitespace().last() == Some(stage))
        });
        lines.next()?;
        let entrypoint = lines
            .take_while(|line| !line.starts_with("FROM "))
            .find_map(|line| line.strip_prefix("ENTRYPOINT "))
            .unwrap_or_else(|| panic!("stage '{stage}' has no ENTRYPOINT"));
        let argv: Vec<String> = serde_json::from_str(entrypoint).unwrap();
        argv[0].rsplit('/').next().map(String::from)
    }

    #[test]
    fn every_published_image_starts_its_own_service() {
        let matrix: Value = serde_json::from_str(&matrix_json(IMAGE_TARGETS)).unwrap();
        let mut published = matrix["include"].as_array().unwrap().clone();
        let workflow = repo_file(".github/workflows/container-supply-chain.yml");
        let hubs = workflow.split_once("HUB_IMAGE_TARGETS_JSON: >-").unwrap().1;
        let hubs = &hubs[..=hubs.find(']').unwrap()];
        published.extend(serde_json::from_str::<Vec<Value>>(hubs).unwrap());
        assert_eq!(published.len(), IMAGE_TARGETS.len() + 3);

        for item in &published {
            let text = |key: &str| item[key].as_str().unwrap_or_default().to_string();
            let (service, stage) = (text("service"), text("stage"));
            let program = match service.as_str() {
                "lifecycle-hub" => String::from("fdai-hub"),
                "lifecycle-agent" => String::from("fdai-agent"),
                other => format!("fdai-{other}"),
            };
            assert_eq!(
                stage_program(&repo_file(&text("dockerfile")), &stage),
                Some(program),
                "image {} builds stage '{stage}'",
                text("image")
            );
        }
        assert!(workflow.contains("          target: ${{ matrix.stage }}\n"));
        assert!(!workflow.contains("matrix.stage ||"));
    }

    #[test]
    fn console_manifest_does_not_start_without_sign_in_settings() {
        let manifest = repo_file("deploy_rs/k8s-console-v1-deployment.yaml");
        for key in ["FDAI_ENTRA_TENANT_ID", "FDAI_API_AUDIENCE"] {
            let required = format!(
                "            - name: {key}\n              valueFrom:\n                configMapKeyRef:\n                  name: fdai-console-sign-in\n                  key: {key}\n            - name:"
            );
            assert!(manifest.contains(&required), "{key} is not a required setting");
        }
    }

    #[test]
    fn validates_inactive_workspace_override_file() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let res = apply_image_build_override(&root);
        assert_eq!(res, Ok(None));
    }
}
