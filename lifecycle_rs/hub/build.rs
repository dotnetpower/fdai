// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use std::env;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = entries.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_files(root, &path, out);
        } else if meta.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_posix = rel.to_string_lossy().replace('\\', "/");
                out.push((rel_posix, path));
            }
        }
    }
}

fn sanitize_short_sha(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase()
}

fn resolve_git_sha(manifest_dir: &Path) -> String {
    for key in ["FDAI_BUILD_SHA", "GITHUB_SHA"] {
        if let Ok(val) = env::var(key) {
            let cleaned = sanitize_short_sha(&val);
            if !cleaned.is_empty() {
                return cleaned;
            }
        }
    }
    let output = Command::new("git")
        .args(["rev-parse", "--short=8", "HEAD"])
        .current_dir(manifest_dir)
        .output();
    if let Ok(out) = output {
        if out.status.success() {
            let cleaned = sanitize_short_sha(&String::from_utf8_lossy(&out.stdout));
            if !cleaned.is_empty() {
                return cleaned;
            }
        }
    }
    String::new()
}

/// The version for the checked-out commit, or `None` without a full git history (image builds pass
/// `FDAI_HUB_BUILD_VERSION`, and a shallow clone keeps the version of `Cargo.toml`).
fn resolve_commit_version(manifest_dir: &Path) -> Option<String> {
    let root = manifest_dir.parent()?.parent()?;
    let script = root.join("scripts/build/hub-version.sh");
    println!("cargo:rerun-if-changed={}", script.display());
    if !script.is_file() || !root.join(".git").exists() {
        return None;
    }
    let out = Command::new("bash").arg(&script).current_dir(root).output().ok()?;
    let version = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !version.is_empty()).then_some(version)
}

/// In a linked worktree `.git` is a file, so ask git where HEAD and its branch are. Only release
/// builds watch them: a debug build does not need to compile again after each commit.
fn watch_worktree_head(repo_root: &Path) {
    if env::var("PROFILE").as_deref() != Ok("release") {
        return;
    }
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).current_dir(repo_root).output().ok()?;
        let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
        (out.status.success() && !text.is_empty()).then_some(text)
    };
    let branch = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in ["HEAD", "packed-refs"].into_iter().chain(branch.as_deref()) {
        if let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", name]) {
            if Path::new(&path).is_file() {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }
}

fn watch_git_head(manifest_dir: &Path) {
    let Some(repo_root) = manifest_dir.parent().and_then(Path::parent) else {
        return;
    };
    let git_dir = repo_root.join(".git");
    if !git_dir.is_dir() {
        if git_dir.is_file() {
            watch_worktree_head(repo_root);
        }
        return;
    }
    let head_path = git_dir.join("HEAD");
    if head_path.is_file() {
        println!("cargo:rerun-if-changed={}", head_path.display());
        if let Ok(head_content) = fs::read_to_string(&head_path) {
            if let Some(ref_rel) = head_content.trim().strip_prefix("ref: ") {
                let ref_path = git_dir.join(ref_rel.trim());
                if ref_path.is_file() {
                    println!("cargo:rerun-if-changed={}", ref_path.display());
                }
            }
        }
    }
    let packed_refs = git_dir.join("packed-refs");
    if packed_refs.is_file() {
        println!("cargo:rerun-if-changed={}", packed_refs.display());
    }
}

fn format_utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let hour = sod / 3_600;
    let minute = (sod % 3_600) / 60;
    let second = sod % 60;

    // Howard Hinnant's civil-from-days algorithm (UTC Gregorian calendar).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn resolve_build_time() -> String {
    if let Ok(val) = env::var("FDAI_BUILD_TIME") {
        let trimmed = val.trim();
        if !trimmed.is_empty() && trimmed.len() <= 32 && trimmed.is_ascii() {
            return trimmed.to_string();
        }
    }
    format_utc_now()
}

fn emit_build_metadata(manifest_dir: &Path) {
    for key in [
        "FDAI_HUB_BUILD_VERSION",
        "FDAI_BUILD_SHA",
        "GITHUB_SHA",
        "FDAI_BUILD_TIME",
    ] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    watch_git_head(manifest_dir);

    let version = env::var("FDAI_HUB_BUILD_VERSION")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 64 && s.is_ascii())
        .or_else(|| {
            let found = resolve_commit_version(manifest_dir);
            if found.is_none() && env::var("PROFILE").as_deref() == Ok("release") {
                println!("cargo:warning=No git history: set FDAI_HUB_BUILD_VERSION to the output of scripts/build/hub-version.sh");
            }
            found
        })
        .unwrap_or_else(|| env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| String::from("0.0.0")));
    let git_sha = resolve_git_sha(manifest_dir);
    let build_time = resolve_build_time();

    println!("cargo:rustc-env=FDAI_HUB_VERSION={version}");
    println!("cargo:rustc-env=FDAI_HUB_GIT_SHA={git_sha}");
    println!("cargo:rustc-env=FDAI_HUB_BUILD_TIME={build_time}");
}

/// Data-driven table of repository assets embedded into `fdai-hub` and materialized into a
/// private per-run root (`<root>/scripts/deployment/azure/...`, `<root>/deploy_rs/...`,
/// `<root>/migrations/...`) so the deploy scripts' `ROOT="$(dirname "$0")/../../.."` resolves
/// to a complete tree. Patterns: exact repo-relative file, `dir/*.ext` (single level), or
/// `dir/**` (recursive). Unix file mode is applied on materialization. Extend by appending rows.
const BOOTSTRAP_ASSET_SPECS: &[(&str, u32)] = &[
    ("scripts/deployment/azure/deploy-console-azure.sh", 0o700),
    ("scripts/deployment/azure/deploy-lifecycle-hub-azure.sh", 0o700),
    ("scripts/deployment/azure/check-network-egress.sh", 0o700),
    ("scripts/deployment/azure/console-installation-licensing.sh", 0o600),
    ("scripts/deployment/azure/lib/*.sh", 0o600),
    ("deploy_rs/k8s-postgres-statefulset.yaml", 0o600),
    ("deploy_rs/k8s-core-deployment.yaml", 0o600),
    ("deploy_rs/k8s-operator-deployment.yaml", 0o600),
    ("deploy_rs/k8s-console-v1-deployment.yaml", 0o600),
    ("migrations/*.json", 0o600),
    ("migrations/*.sql", 0o600),
    // The execution order names files in these folders too. AKS applies them from this tree.
    ("migrations/alembic/*.sql", 0o600),
    ("migrations/services/*.sql", 0o600),
];

fn expand_bootstrap_asset_spec(repo_root: &Path, pattern: &str) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Some(dir_rel) = pattern.strip_suffix("/**") {
        let dir = repo_root.join(dir_rel);
        println!("cargo:rerun-if-changed={}", dir.display());
        let mut files = Vec::new();
        collect_files(&dir, &dir, &mut files);
        for (rel, abs) in files {
            out.push((format!("{dir_rel}/{rel}"), abs));
        }
    } else if let Some((dir_rel, file_glob)) = pattern.rsplit_once('/').filter(|(_, f)| f.starts_with('*')) {
        let suffix = &file_glob[1..];
        let dir = repo_root.join(dir_rel);
        println!("cargo:rerun-if-changed={}", dir.display());
        if let Ok(entries) = fs::read_dir(&dir) {
            let mut items: Vec<_> = entries.flatten().collect();
            items.sort_by_key(|e| e.file_name());
            for entry in items {
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                let name = entry.file_name().to_string_lossy().into_owned();
                if meta.is_file() && !meta.file_type().is_symlink() && name.ends_with(suffix) {
                    out.push((format!("{dir_rel}/{name}"), path));
                }
            }
        }
    } else {
        let abs = repo_root.join(pattern);
        println!("cargo:rerun-if-changed={}", abs.display());
        if abs.is_file() {
            out.push((pattern.to_string(), abs));
        } else {
            println!("cargo:warning=bootstrap asset '{pattern}' not found; it will be missing from the embedded deploy tree");
        }
    }
    out
}

fn emit_bootstrap_assets(manifest_dir: &Path, out_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let repo_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let dest = out_dir.join("bootstrap_assets.rs");
    let mut f = fs::File::create(&dest)?;
    writeln!(f, "pub const EMBEDDED_BOOTSTRAP_ASSETS: &[EmbeddedBootstrapAsset] = &[")?;
    let mut seen = std::collections::BTreeSet::new();
    for (pattern, mode) in BOOTSTRAP_ASSET_SPECS {
        for (rel, abs) in expand_bootstrap_asset_spec(&repo_root, pattern) {
            if rel.contains("..") || rel.starts_with('/') || !seen.insert(rel.clone()) {
                continue;
            }
            let abs_str = abs.to_string_lossy();
            writeln!(
                f,
                "    EmbeddedBootstrapAsset {{ rel_path: {rel:?}, bytes: include_bytes!({abs_str:?}), mode: 0o{mode:o} }},"
            )?;
        }
    }
    writeln!(f, "];")?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    emit_build_metadata(&manifest_dir);
    let dist_dir = manifest_dir.join("ui").join("dist");
    println!("cargo:rerun-if-changed={}", dist_dir.display());
    println!("cargo:rerun-if-changed=../../scripts/deployment/azure/deploy-console-azure.sh");
    println!("cargo:rerun-if-changed=../../scripts/deployment/azure/deploy-lifecycle-hub-azure.sh");
    println!("cargo:rerun-if-changed=../../scripts/deployment/azure/console-installation-licensing.sh");

    let mut files = Vec::new();
    if dist_dir.is_dir() {
        collect_files(&dist_dir, &dist_dir, &mut files);
        for (_, abs) in &files {
            println!("cargo:rerun-if-changed={}", abs.display());
        }
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    emit_bootstrap_assets(&manifest_dir, &out_dir)?;
    let dest = out_dir.join("embedded_spa.rs");
    let mut f = fs::File::create(&dest)?;
    writeln!(f, "pub const EMBEDDED_SPA_FILES: &[(&str, &[u8])] = &[")?;
    for (rel, abs) in &files {
        let abs_str = abs.to_string_lossy();
        writeln!(f, "    ({rel:?}, include_bytes!({abs_str:?})),")?;
    }
    writeln!(f, "];")?;
    Ok(())
}
