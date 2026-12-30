// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

pub mod doc_anchors;
pub mod doc_paths;
pub mod external_addresses;
pub mod issue_ops;
pub mod license_headers;
pub mod ops;
pub mod plain_terms;
pub mod public_ids;
pub mod repo_contracts;
pub mod repo_ops;

use std::fs;
use std::path::Path;

const FORBIDDEN_CORE_IO: [&str; 8] = [
    "axum", "reqwest", "sqlx", "rdkafka", "azure_", "tokio", "std::net", "std::process::Command",
];
const FORBIDDEN_INTERPRETER_TOKENS: [&str; 11] = [
    "\"python\"", "\"python3\"", "/bin/python", "\"uv\"", "\"pytest\"",
    "\"uvicorn\"", "\"gunicorn\"", "\"alembic\"", "\"poetry\"", "\"pip\"", "\"pip3\"",
];
const ATTRIBUTION_TOKEN_A: [u8; 4] = [98, 111, 114, 105];
const ATTRIBUTION_TOKEN_B: [u8; 9] = [97, 103, 101, 110, 116, 45, 115, 97, 110];
const ATTRIBUTION_TOKEN_C: [u8; 9] = [97, 103, 101, 110, 116, 95, 115, 97, 110];
const ATTRIBUTION_TOKEN_D: [u8; 6] = [0xeb, 0xb3, 0xb4, 0xeb, 0xa6, 0xac];

#[inline]
fn eq_ascii_lower_bytes(slice: &[u8], lower: &[u8]) -> bool {
    if slice.len() != lower.len() {
        return false;
    }
    let mut j = 0;
    while j < lower.len() {
        if slice[j].to_ascii_lowercase() != lower[j] {
            return false;
        }
        j += 1;
    }
    true
}

fn check_no_forbidden_attribution(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        if b == ATTRIBUTION_TOKEN_D[0] {
            let end = i + ATTRIBUTION_TOKEN_D.len();
            if end <= len && bytes[i..end] == ATTRIBUTION_TOKEN_D {
                return Err(format!("Zero-Attribution violation in {}", path.display()));
            }
        } else {
            let lower = b | 0x20;
            if lower == ATTRIBUTION_TOKEN_A[0] {
                let end = i + ATTRIBUTION_TOKEN_A.len();
                if end <= len {
                    let prev_alpha = i > 0 && bytes[i - 1].is_ascii_alphabetic();
                    let next_alpha = end < len && bytes[end].is_ascii_alphabetic();
                    if !prev_alpha
                        && !next_alpha
                        && eq_ascii_lower_bytes(&bytes[i..end], &ATTRIBUTION_TOKEN_A)
                    {
                        return Err(format!("Zero-Attribution violation in {}", path.display()));
                    }
                }
            } else if lower == ATTRIBUTION_TOKEN_B[0] {
                let end = i + ATTRIBUTION_TOKEN_B.len();
                if end <= len {
                    let seg = &bytes[i..end];
                    if eq_ascii_lower_bytes(seg, &ATTRIBUTION_TOKEN_B)
                        || eq_ascii_lower_bytes(seg, &ATTRIBUTION_TOKEN_C)
                    {
                        return Err(format!("Zero-Attribution violation in {}", path.display()));
                    }
                }
            }
        }
        i += 1;
    }
    Ok(())
}

pub fn verify_workspace_zero_python_and_core_isolation(workspace_root: &Path) -> Result<usize, String> {
    let deny = fs::read_to_string(workspace_root.join("deny.toml")).map_err(|e| e.to_string())?;
    for banned in ["pyo3", "rustpython", "inline-python"] {
        if !deny.contains(banned) {
            return Err(format!("deny.toml missing ban for {banned}"));
        }
    }
    for root_cfg in ["Cargo.toml", "deny.toml", "rust_cutover_manifest.json", ".githooks/zero-python-pre-commit.sh"] {
        let p = workspace_root.join(root_cfg);
        if p.is_file() {
            let bytes = fs::read(&p).map_err(|e| e.to_string())?;
            check_no_forbidden_attribution(&p, &bytes)?;
        }
    }
    let manifest_raw = fs::read_to_string(workspace_root.join("rust_cutover_manifest.json")).unwrap_or_default();
    let enforce_zero_py_all = manifest_raw.contains("\"mode\": \"greenfield\"")
        || manifest_raw.contains("\"cutover_complete\": true");
    let crates_dir = "crates";
    let mut checked = 0_usize;
    check_core_layer_isolation(&workspace_root.join(format!("{crates_dir}/core")), &mut checked)?;
    check_real_infra_adapters_and_ops(workspace_root, crates_dir, &mut checked)?;
    if enforce_zero_py_all {
        scan_tree_for_bypasses_and_py(workspace_root, true, false, &mut checked)?;
    } else {
        for rdir in ["crates", "services_rs", "lifecycle_rs", "extensions_rs", "benchmarks_rs", "tools_rs", "migrations", "deploy_rs"] {
            let rp = workspace_root.join(rdir);
            if let Ok(meta) = fs::symlink_metadata(&rp) {
                if meta.file_type().is_symlink() {
                    return Err(format!("Forbidden symlink inside workspace: {}", rp.display()));
                }
                if meta.is_dir() {
                    scan_tree_for_bypasses_and_py(&rp, true, false, &mut checked)?;
                }
            }
        }
        for fallback_dir in ["services", "lifecycle", "extensions", "benchmarks", "tools"] {
            let rs_alt = workspace_root.join(format!("{fallback_dir}_rs"));
            let plain = workspace_root.join(fallback_dir);
            if !rs_alt.exists() && plain.is_dir() {
                scan_tree_for_bypasses_and_py(&plain, false, false, &mut checked)?;
            }
        }
    }
    Ok(checked)
}

fn check_real_infra_adapters_and_ops(workspace_root: &Path, crates_dir: &str, checked: &mut usize) -> Result<(), String> {
    let adapters_root = workspace_root.join(format!("{crates_dir}/adapters"));
    if let Ok(rd) = fs::read_dir(&adapters_root) {
        for entry in rd.filter_map(Result::ok) {
            let p = entry.path();
            if !entry.file_type().is_ok_and(|t| !t.is_symlink() && t.is_dir()) {
                continue;
            }
            let toml = fs::read_to_string(p.join("Cargo.toml")).unwrap_or_default();
            let has_driver = toml.contains("tokio")
                || toml.contains("hyper-rustls")
                || toml.contains("axum")
                || toml.contains("candle-core")
                || toml.contains("flate2");
            if !has_driver {
                return Err(format!("Adapter stub detected without async network or local compute driver in {}", p.display()));
            }
            *checked += 1;
        }
    }
    let mig_manifest = workspace_root.join("migrations/0000_migration_manifest.json");
    if mig_manifest.is_file() {
        let raw = fs::read(&mig_manifest).map_err(|e| e.to_string())?;
        check_no_forbidden_attribution(&mig_manifest, &raw)?;
        *checked += 1;
    }
    let dockerfile = workspace_root.join("deploy_rs/Dockerfile.distroless");
    if dockerfile.is_file() {
        let raw = fs::read(&dockerfile).map_err(|e| e.to_string())?;
        check_no_forbidden_attribution(&dockerfile, &raw)?;
        *checked += 1;
    }
    check_k8s_yaml_indentation(workspace_root, checked)?;
    check_azure_iam_permission_groups_catalog(workspace_root, checked)?;
    check_azure_identity_manifest_catalog(workspace_root, checked)?;
    check_microsoft_caf_resource_naming(workspace_root, checked)?;
    check_promoted_rust_assets(workspace_root, checked)?;
    check_hollow_fn_ratchet(workspace_root, checked)?;
    Ok(())
}

fn check_promoted_rust_assets(workspace_root: &Path, checked: &mut usize) -> Result<(), String> {
    let required_assets = [
        "services_rs/core-control-plane/assets/fdai/delivery/trust/upstream-signing-key.pub",
        "tools_rs/fdai-deployment-cli/assets/trust/deployment-bundle-root.pub",
        "tools_rs/fdai-deployment-cli/assets/trust/deployment-release-root.pub",
        "tools_rs/fdai-deployment-cli/assets/trust/upstream-signing-key.pub",
        "services_rs/core-control-plane/assets/fdai/core/notifications/messages.en.json",
        "services_rs/core-control-plane/assets/fdai/core/notifications/messages.ko.json",
        "console_rs/assets/agent-icons/odin.svg",
        "lifecycle_rs/hub/ui/dist/index.html",
        "lifecycle_rs/release-hub/ui/dist/index.html",
    ];
    for rel in required_assets {
        let p = workspace_root.join(rel);
        if !p.is_file() {
            return Err(format!("Missing promoted Rust runtime asset: {rel}"));
        }
        *checked += 1;
    }
    Ok(())
}

fn check_azure_iam_permission_groups_catalog(
    workspace_root: &Path,
    checked: &mut usize,
) -> Result<(), String> {
    let catalog_path = workspace_root.join("config/azure-iam-permission-groups.json");
    if !catalog_path.is_file() {
        return Err(format!(
            "Missing canonical Azure IAM permission groups catalog: {}",
            catalog_path.display()
        ));
    }
    let raw = fs::read_to_string(&catalog_path).map_err(|e| e.to_string())?;
    check_no_forbidden_attribution(&catalog_path, raw.as_bytes())?;
    let catalog = fdai_contracts::azure_iam_groups::parse_azure_iam_catalog_json(&raw)?;
    fdai_domain_core::azure_iam_catalog::validate_azure_iam_catalog(&catalog)
        .map_err(|errs| format!("Azure IAM catalog validation failed: {}", errs.join("; ")))?;
    *checked += 1;
    Ok(())
}

fn check_azure_identity_manifest_catalog(
    workspace_root: &Path,
    checked: &mut usize,
) -> Result<(), String> {
    let manifest_path = workspace_root.join("config/azure-identity-manifest.json");
    if !manifest_path.is_file() {
        return Err(format!(
            "Missing canonical Azure identity manifest: {}",
            manifest_path.display()
        ));
    }
    let raw = fs::read_to_string(&manifest_path).map_err(|e| e.to_string())?;
    check_no_forbidden_attribution(&manifest_path, raw.as_bytes())?;
    let manifest =
        fdai_contracts::azure_identity_manifest::parse_azure_identity_manifest_json(&raw)?;
    fdai_contracts::azure_identity_manifest::validate_azure_identity_manifest(&manifest)
        .map_err(|errs| format!("Azure identity manifest validation failed: {}", errs.join("; ")))?;
    for entry in &manifest.identities {
        let tf_path = workspace_root.join(&entry.terraform_module);
        if !tf_path.is_file() {
            return Err(format!(
                "Azure identity manifest '{}' references missing Terraform file: {}",
                entry.id,
                tf_path.display()
            ));
        }
    }
    let main_tf = workspace_root.join("infra/main.tf");
    if main_tf.is_file() {
        let tf_src = fs::read_to_string(&main_tf).map_err(|e| e.to_string())?;
        let needle = "\"id-${var.workload}${local.full_suffix}-";
        for line in tf_src.lines() {
            if let Some(pos) = line.find(needle) {
                let rest = &line[pos + needle.len()..];
                if let Some(end) = rest.find('"') {
                    let suffix = format!("-{}", &rest[..end]);
                    let covered = manifest.identities.iter().any(|entry| {
                        entry.all_match_suffixes().iter().any(|s| {
                            s.trim_end_matches('-')
                                .eq_ignore_ascii_case(suffix.trim_end_matches('-'))
                        })
                    });
                    if !covered {
                        return Err(format!(
                            "Terraform MI suffix '{suffix}' in infra/main.tf is missing from config/azure-identity-manifest.json"
                        ));
                    }
                }
            }
        }
    }
    *checked += 1;
    Ok(())
}

fn check_microsoft_caf_resource_naming(
    workspace_root: &Path,
    checked: &mut usize,
) -> Result<(), String> {
    let infra_root = workspace_root.join("infra");
    if infra_root.is_dir() {
        scan_terraform_tree_for_caf_naming(&infra_root, checked)?;
    }

    let script_guards: &[(&str, &[&str])] = &[
        (
            "scripts/deployment/azure/deploy-console-azure.sh",
            &["job-fdai-pg-migrate", "\"pe-${STORAGE_ACCOUNT}-file\"", "law-fdai-console-"],
        ),
        (
            "scripts/deployment/azure/deploy-lifecycle-hub-azure.sh",
            &["law-fdai-hub-", "pg-fdai-hub-", "acrfdaihub"],
        ),
        (
            "deploy_rs/azure-eventgrid-50sub-onboarding.sh",
            &[
                "EVENT_SUB_NAME=\"fdai-realtime-resource-events\"",
                "ACTION_GROUP_NAME=\"fdai-realtime-monitor-ag\"",
                "ACTION_GROUP_RG=\"fdai-observability-rg\"",
            ],
        ),
        (
            "infra/bootstrap/create-state-account.sh",
            &["openssl rand"],
        ),
    ];
    for (rel, forbidden_literals) in script_guards {
        let p = workspace_root.join(rel);
        if !p.is_file() {
            continue;
        }
        let raw = fs::read_to_string(&p).map_err(|e| e.to_string())?;
        for needle in *forbidden_literals {
            if raw.contains(needle) {
                return Err(format!(
                    "Microsoft CAF naming violation in {}: forbidden legacy pattern '{}'",
                    p.display(),
                    needle
                ));
            }
        }
        *checked += 1;
    }
    Ok(())
}

fn scan_terraform_tree_for_caf_naming(dir: &Path, checked: &mut usize) -> Result<(), String> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in rd.filter_map(Result::ok) {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if ft.is_dir() {
            let nm = entry.file_name();
            if !matches!(nm.to_str(), Some("target" | ".git" | ".terraform")) {
                scan_terraform_tree_for_caf_naming(&p, checked)?;
            }
        } else if p.extension().and_then(|e| e.to_str()) == Some("tf") {
            let src = fs::read_to_string(&p).map_err(|e| e.to_string())?;
            validate_terraform_source_caf_naming(&p, &src)?;
            *checked += 1;
        }
    }
    Ok(())
}

fn extract_quoted_token(s: &str) -> Option<(&str, &str)> {
    let start = s.find('"')?;
    let rest = &s[start + 1..];
    let end = rest.find('"')?;
    Some((&rest[..end], &rest[end + 1..]))
}

fn validate_terraform_source_caf_naming(path: &Path, src: &str) -> Result<(), String> {
    use fdai_contracts::azure_naming::{
        caf_kind_for_terraform_type, caf_spec, CafResourceKind, AZURE_MANDATORY_SUBNET_NAMES,
    };

    const LEGACY_NON_CAF_PREFIXES: &[&str] = &[
        "pe-", "nat-", "natgw-", "job-", "ec-", "sb-", "cosmos-", "evgst-",
    ];

    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0_usize;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if let Some(after_res) = trimmed.strip_prefix("resource ") {
            if let Some((rtype, rest)) = extract_quoted_token(after_res) {
                if let Some((_rlabel, tail)) = extract_quoted_token(rest) {
                    if tail.contains('{') {
                        let mut depth: isize = 0;
                        depth += lines[i].chars().filter(|&c| c == '{').count() as isize;
                        depth -= lines[i].chars().filter(|&c| c == '}').count() as isize;
                        let mut j = i + 1;
                        let mut checked_name = false;
                        while j < lines.len() && depth > 0 {
                            let line = lines[j];
                            if depth == 1 && !checked_name {
                                let t = line.trim();
                                if let Some(rhs) = t.strip_prefix("name") {
                                    let rhs_trim = rhs.trim_start();
                                    if let Some(eq_rest) = rhs_trim.strip_prefix('=') {
                                        let val = eq_rest.trim();
                                        if let Some(inner) = val.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
                                            checked_name = true;
                                            if !inner.starts_with("${") {
                                                if let Some(kind) = caf_kind_for_terraform_type(rtype) {
                                                    let spec = caf_spec(kind);
                                                    let mandatory_ok = (kind == CafResourceKind::Subnet
                                                        && AZURE_MANDATORY_SUBNET_NAMES.contains(&inner))
                                                        || (kind == CafResourceKind::DataCollectionRule
                                                            && inner.starts_with("MSCI-"));
                                                    let lower = inner.to_ascii_lowercase();
                                                    let prefix_ok = spec
                                                        .accepted_prefixes
                                                        .iter()
                                                        .any(|p| lower.starts_with(p));
                                                    if !mandatory_ok && !prefix_ok {
                                                        return Err(format!(
                                                            "Microsoft CAF naming violation at {}:{} ({rtype}): name \"{inner}\" must start with {}",
                                                            path.display(),
                                                            j + 1,
                                                            spec.accepted_prefixes.join(" or ")
                                                        ));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            depth += line.chars().filter(|&c| c == '{').count() as isize;
                            depth -= line.chars().filter(|&c| c == '}').count() as isize;
                            j += 1;
                        }
                        i = j;
                        continue;
                    }
                }
            }
        }

        // Also forbid legacy non-CAF prefixes passed into module *name = "..." arguments.
        if let Some((lhs, rhs)) = trimmed.split_once('=') {
            let key = lhs.trim();
            if key == "name" || key.ends_with("_name") {
                let val = rhs.trim();
                if let Some(inner) = val.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
                    if let Some(bad) = LEGACY_NON_CAF_PREFIXES.iter().find(|p| inner.starts_with(*p)) {
                        return Err(format!(
                            "Microsoft CAF naming violation at {}:{}: {key} = \"{inner}\" uses retired non-CAF prefix '{bad}'",
                            path.display(),
                            i + 1
                        ));
                    }
                }
            }
        }
        i += 1;
    }
    Ok(())
}

const MAX_ALLOWED_HOLLOW_FNS: usize = 0;

fn check_k8s_yaml_indentation(workspace_root: &Path, checked: &mut usize) -> Result<(), String> {
    let k8s = workspace_root.join("deploy_rs/k8s-operator-deployment.yaml");
    if k8s.is_file() {
        let raw = fs::read_to_string(&k8s).map_err(|e| e.to_string())?;
        if !raw.contains("\n  name:") || !raw.contains("\n      containers:") {
            return Err(format!("K8s Deployment YAML indentation broken in {}", k8s.display()));
        }
        *checked += 1;
    }
    Ok(())
}

fn check_hollow_fn_ratchet(workspace_root: &Path, checked: &mut usize) -> Result<(), String> {
    let mut hollow_est = 0_usize;
    for rdir in ["services_rs", "lifecycle_rs", "extensions_rs", "benchmarks_rs", "tools_rs", "crates"] {
        let root = workspace_root.join(rdir);
        if root.is_dir() {
            count_hollow_markers(&root, &mut hollow_est);
        }
    }
    if hollow_est > MAX_ALLOWED_HOLLOW_FNS {
        return Err(format!("Hollow function ratchet exceeded: {hollow_est} > {MAX_ALLOWED_HOLLOW_FNS}"));
    }
    *checked += 1;
    Ok(())
}

fn count_hollow_markers(dir: &Path, count: &mut usize) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.filter_map(Result::ok) {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() { continue; }
        let p = entry.path();
        if ft.is_dir() {
            let nm = entry.file_name();
            if !matches!(nm.to_str(), Some("target" | ".git")) {
                count_hollow_markers(&p, count);
            }
        } else if p.to_string_lossy().contains("/migrated/")
            && p.extension().and_then(|e| e.to_str()) == Some("rs")
        {
            if let Ok(src) = fs::read_to_string(&p) {
                for marker in [
                    "Ok(Default::default())",
                    "self.initialized && false",
                    "let _guard_checked = true;",
                    "let resolved = Default::default();",
                    "let result = Default::default();",
                    "let result = String::new();",
                    "let result = Vec::new();",
                    "let result = None;",
                    "let result = false;",
                ] {
                    *count += src.matches(marker).count();
                }
            }
        }
    }
}

fn check_core_layer_isolation(core_root: &Path, checked: &mut usize) -> Result<(), String> {
    let Ok(rd) = fs::read_dir(core_root) else { return Ok(()) };
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        if let Ok(toml) = fs::read_to_string(p.join("Cargo.toml")) {
            for io_dep in FORBIDDEN_CORE_IO {
                if toml.contains(io_dep) {
                    return Err(format!("Hexagonal violation in {}: depends on {io_dep}", p.display()));
                }
            }
            *checked += 1;
        }
        scan_core_rs_sources(&p.join("src"), checked)?;
    }
    Ok(())
}

fn scan_core_rs_sources(dir: &Path, checked: &mut usize) -> Result<(), String> {
    const CORE_IMPORT_BANS: [&str; 14] = [
        "use axum", "axum::", "use reqwest", "reqwest::", "use sqlx", "sqlx::",
        "use rdkafka", "rdkafka::", "use azure_", "azure_identity::", "use tokio", "tokio::",
        "std::net::", "process::Command",
    ];
    let Ok(rd) = fs::read_dir(dir) else { return Ok(()) };
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            scan_core_rs_sources(&p, checked)?;
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            let src = fs::read_to_string(&p).map_err(|e| e.to_string())?;
            for io_tok in CORE_IMPORT_BANS {
                if src.contains(io_tok) {
                    return Err(format!("Hexagonal core source violation in {}: uses {io_tok}", p.display()));
                }
            }
            *checked += 1;
        }
    }
    Ok(())
}

fn has_direct_interpreter_command(src: &str) -> bool {
    const DIRECT_BINS: [&str; 10] = [
        "\"python\"", "\"python3\"", "\"uv\"", "\"pytest\"",
        "\"uvicorn\"", "\"gunicorn\"", "\"alembic\"", "\"poetry\"", "\"pip\"", "\"pip3\"",
    ];
    for bin in DIRECT_BINS {
        if src.contains(&format!("Command::new({bin})"))
            || src.contains(&format!("Command::new( {bin}"))
        {
            return true;
        }
    }
    src.contains("Command::new(\"/usr/bin/python")
        || src.contains("Command::new(\"/bin/python")
}

fn scan_tree_for_bypasses_and_py(dir: &Path, enforce_zero_py: bool, in_xtask: bool, count: &mut usize) -> Result<(), String> {
    let Ok(rd) = fs::read_dir(dir) else { return Ok(()) };
    for entry in rd.filter_map(Result::ok) {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            let p_str = entry.path().to_string_lossy().replace('\\', "/");
            if p_str.contains("/site/src/content/docs/") && p_str.ends_with(".md") {
                continue;
            }
            return Err(format!("Forbidden symlink inside workspace: {}", entry.path().display()));
        }
        let p = entry.path();
        let nm = entry.file_name();
        let Some(ns) = nm.to_str() else { continue };
        if ft.is_dir() {
            if !ns.starts_with('.')
                && ns != "target"
                && ns != "node_modules"
                && ns != "_archive"
            {
                scan_tree_for_bypasses_and_py(&p, enforce_zero_py, in_xtask || ns.ends_with("-xtask"), count)?;
            }
            continue;
        }
        let is_legacy_py_artifact = [
            ".py", ".pyi", ".pyx", ".pxd", ".pyc", ".pyo", ".pyw", ".whl", ".pth", ".ipynb",
        ]
        .iter()
        .any(|ext| ns.ends_with(ext))
            || matches!(
                ns,
                "pyproject.toml"
                    | "uv.lock"
                    | "Pipfile"
                    | "Pipfile.lock"
                    | "poetry.lock"
                    | "setup.cfg"
                    | ".python-version"
            )
            || (ns.starts_with("requirements") && ns.ends_with(".txt"));
        if enforce_zero_py && is_legacy_py_artifact {
            return Err(format!("Zero-Python violation: legacy file remains at {}", p.display()));
        }
        let cached_bytes = if [".rs", ".toml", ".sql", ".sh", ".json", ".md", ".yaml", ".yml", ".js", ".ts", ".tsx", ".html", ".css"]
            .iter()
            .any(|ext| ns.ends_with(ext))
        {
            let bytes = fs::read(&p).map_err(|e| e.to_string())?;
            check_no_forbidden_attribution(&p, &bytes)?;
            Some(bytes)
        } else {
            None
        };
        if ns == "Cargo.toml" {
            let owned_toml;
            let toml = match cached_bytes.as_deref().and_then(|b| std::str::from_utf8(b).ok()) {
                Some(s) => s,
                None => {
                    owned_toml = fs::read_to_string(&p).map_err(|e| e.to_string())?;
                    &owned_toml
                }
            };
            for ffi_ban in ["pyo3", "cpython", "libpython", "numpy"] {
                if toml.contains(ffi_ban) {
                    return Err(format!("Zero-Python FFI dependency violation ({ffi_ban}) in {}", p.display()));
                }
            }
        }
        if ns.ends_with(".rs") {
            let owned_src;
            let src = match cached_bytes.as_deref().and_then(|b| std::str::from_utf8(b).ok()) {
                Some(s) => s,
                None => {
                    owned_src = fs::read_to_string(&p).map_err(|e| e.to_string())?;
                    &owned_src
                }
            };
            if !in_xtask {
                let p_norm = p.to_string_lossy().replace('\\', "/");
                let is_external_bench_driver = p_norm.contains("/benchmarks_rs/");
                let spawns_proc = src.contains("Command::new") || src.contains("process::Command");
                let violated = if is_external_bench_driver {
                    has_direct_interpreter_command(src)
                } else {
                    spawns_proc && FORBIDDEN_INTERPRETER_TOKENS.iter().any(|tok| src.contains(tok))
                };
                if violated {
                    return Err(format!("Zero-Python subprocess/env bypass detected in {}", p.display()));
                }
            }
            check_srp_and_i18n_hygiene(&p, src)?;
            *count += 1;
        }
    }
    Ok(())
}

/// SRP file-size ceiling (<= 2000 lines, exempting `/generated/`) and zero hardcoded Korean
/// inside Rust production `Err(...)` / `errors.push(...)` / `warnings.push(...)`.
const SRP_MAX_LINES: usize = 2000;

fn contains_hangul_char(s: &str) -> bool {
    s.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
}

fn check_srp_and_i18n_hygiene(path: &Path, src: &str) -> Result<(), String> {
    let rel = path.to_string_lossy().replace('\\', "/");
    if rel.contains("/generated/") {
        return Ok(());
    }
    let line_count = license_headers::lines_without_header(src);
    if line_count > SRP_MAX_LINES {
        return Err(format!(
            "SRP 2000-line ceiling violated ({line_count} > {SRP_MAX_LINES}) in {}",
            path.display()
        ));
    }
    let low = rel.to_ascii_lowercase();
    if low.contains("test") || low.contains("i18n") || low.contains("korean_text") || low.contains("typo_normalizer") {
        return Ok(());
    }
    let mut in_test = false;
    for (idx, line) in src.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.contains("#[cfg(test)]") {
            in_test = true;
        }
        if in_test || trimmed.starts_with("//") {
            continue;
        }
        if contains_hangul_char(line)
            && (line.contains("return Err(")
                || line.contains("Err(")
                || line.contains("errors.push(")
                || line.contains("warnings.push(")
                || line.contains("map_err(")
                || line.contains("ok_or(")
                || line.contains("ok_or_else("))
            && !line.contains("is_en")
            && !line.contains("i18n::")
        {
            return Err(format!(
                "Hardcoded Korean runtime error/warning (Hangul in Err/errors/warnings) at {}:{}",
                path.display(),
                idx + 1
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enforces_zero_python_zero_attribution_and_hexagonal_core_isolation() {
        let mdir = std::env::var_os("CARGO_MANIFEST_DIR")
            .map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from);
        let ws_root = mdir.join("../..");
        assert_eq!(verify_workspace_zero_python_and_core_isolation(&ws_root).err(), None);
        assert!(check_no_forbidden_attribution(Path::new("x.md"), &ATTRIBUTION_TOKEN_A).is_err());
        assert!(check_no_forbidden_attribution(Path::new("x.md"), &ATTRIBUTION_TOKEN_B).is_err());
        assert!(check_no_forbidden_attribution(Path::new("x.md"), &ATTRIBUTION_TOKEN_C).is_err());
        assert!(check_no_forbidden_attribution(Path::new("x.md"), &ATTRIBUTION_TOKEN_D).is_err());
        // Uppercase/mixed-case and punctuation boundaries must match, while embedded ASCII words must not.
        let upper_a: Vec<u8> = ATTRIBUTION_TOKEN_A.iter().map(u8::to_ascii_uppercase).collect();
        assert!(check_no_forbidden_attribution(Path::new("x.md"), &upper_a).is_err());
        let mut embedded = vec![b'a'];
        embedded.extend_from_slice(&ATTRIBUTION_TOKEN_A);
        embedded.push(b'z');
        assert!(check_no_forbidden_attribution(Path::new("x.md"), &embedded).is_ok());
        let mut bounded = vec![b'/'];
        bounded.extend_from_slice(&ATTRIBUTION_TOKEN_A);
        bounded.push(b'-');
        assert!(check_no_forbidden_attribution(Path::new("x.md"), &bounded).is_err());
        let upper_b: Vec<u8> = ATTRIBUTION_TOKEN_B.iter().map(u8::to_ascii_uppercase).collect();
        assert!(check_no_forbidden_attribution(Path::new("x.md"), &upper_b).is_err());
    }

    #[test]
    fn enforces_microsoft_caf_naming_in_terraform_resources_and_module_args() {
        let valid_tf = r#"
resource "azurerm_private_endpoint" "kv" {
  name = "pep-kv-fdai-dev-krc"
}
resource "azurerm_container_app_job" "migrate" {
  name = "caj-fdai-migrate"
}
resource "azurerm_subnet" "bastion" {
  name = "AzureBastionSubnet"
}
resource "azurerm_nat_gateway" "egress" {
  name = "ng-fdai-dev-krc"
}
"#;
        assert!(validate_terraform_source_caf_naming(Path::new("ok.tf"), valid_tf).is_ok());

        let bad_job = "resource \"azurerm_container_app_job\" \"m\" {\n  name = \"job-fdai-migrate\"\n}\n";
        assert!(validate_terraform_source_caf_naming(Path::new("bad_job.tf"), bad_job).is_err());

        let bad_pe = "resource \"azurerm_private_endpoint\" \"p\" {\n  name = \"pe-kv-fdai\"\n}\n";
        assert!(validate_terraform_source_caf_naming(Path::new("bad_pe.tf"), bad_pe).is_err());

        let bad_subnet = "resource \"azurerm_subnet\" \"s\" {\n  name = \"apps\"\n}\n";
        assert!(validate_terraform_source_caf_naming(Path::new("bad_snet.tf"), bad_subnet).is_err());

        let bad_mod = "module \"kv_pe\" {\n  name = \"pe-kv-fdai\"\n}\n";
        assert!(validate_terraform_source_caf_naming(Path::new("bad_mod.tf"), bad_mod).is_err());
    }
}
