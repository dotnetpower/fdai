// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Embedded deploy-asset tree materialization and private runtime directories for Bootstrap.
//!
//! The deploy scripts resolve `ROOT="$(dirname "$0")/../../.."`, so running a lone script from a
//! flat temp dir makes `ROOT=/` and breaks AKS manifests (`deploy_rs/k8s-*.yaml`) and the
//! non-prebuilt migrator path (`migrations/`). This module materializes the build-time asset
//! table (`build.rs` -> `BOOTSTRAP_ASSET_SPECS`) into a private, owner-verified `0700` root laid
//! out exactly like the repository, cleans it up after each run, and exposes a preflight that
//! refuses runs whose script root lacks the required assets.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// One embedded repository asset (repo-relative path, raw bytes, Unix mode).
#[derive(Clone, Copy, Debug)]
pub struct EmbeddedBootstrapAsset {
    pub rel_path: &'static str,
    pub bytes: &'static [u8],
    pub mode: u32,
}

include!(concat!(env!("OUT_DIR"), "/bootstrap_assets.rs"));

pub const DEPLOY_CONSOLE_SCRIPT_REL: &str = "scripts/deployment/azure/deploy-console-azure.sh";
pub const DEPLOY_LIFECYCLE_HUB_SCRIPT_REL: &str =
    "scripts/deployment/azure/deploy-lifecycle-hub-azure.sh";

pub(crate) const EMBEDDED_DEPLOY_SCRIPT: &str =
    include_str!("../../../scripts/deployment/azure/deploy-console-azure.sh");
pub(crate) const EMBEDDED_LIFECYCLE_HUB_DEPLOY_SCRIPT: &str =
    include_str!("../../../scripts/deployment/azure/deploy-lifecycle-hub-azure.sh");

const EMBEDDED_NETWORK_CHECK_SCRIPT: &str =
    include_str!("../../../scripts/deployment/azure/check-network-egress.sh");

/// Assets every Console deploy run needs beside the script.
pub const CONSOLE_REQUIRED_ASSETS: &[&str] = &[
    DEPLOY_CONSOLE_SCRIPT_REL,
    "scripts/deployment/azure/console-installation-licensing.sh",
    crate::hub_bootstrap_egress::NETWORK_EGRESS_LIB_REL,
    "scripts/deployment/azure/lib/key-vault.sh",
    crate::hub_bootstrap_egress::NETWORK_CHECK_SCRIPT_REL,
];
/// Kubernetes manifests applied by the AKS runtime path.
pub const AKS_REQUIRED_ASSETS: &[&str] = &[
    "deploy_rs/k8s-postgres-statefulset.yaml",
    "deploy_rs/k8s-core-deployment.yaml",
    "deploy_rs/k8s-operator-deployment.yaml",
    "deploy_rs/k8s-console-v1-deployment.yaml",
];
/// Ordered SQL tree consumed when no prebuilt `fdai-pg-migrator` image is available.
pub const MIGRATION_REQUIRED_ASSETS: &[&str] = &["migrations/0000_execution_order.json"];

/// Private per-run asset root; removed recursively on drop.
#[derive(Debug)]
pub struct MaterializedAssetRoot {
    root: PathBuf,
}

impl MaterializedAssetRoot {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.root
    }
}

impl PartialEq for MaterializedAssetRoot {
    fn eq(&self, other: &Self) -> bool {
        self.root == other.root
    }
}
impl Eq for MaterializedAssetRoot {}

impl Drop for MaterializedAssetRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A resolved deploy script plus the (optional) private asset root that must outlive the run.
#[derive(Clone, Debug)]
pub struct ResolvedDeployScript {
    pub path: PathBuf,
    pub asset_root: Option<Arc<MaterializedAssetRoot>>,
}

/// Effective uid of this process (Linux `/proc/self`, else `id -u`).
#[must_use]
pub fn current_euid() -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if let Ok(meta) = fs::metadata("/proc/self") {
            return Some(meta.uid());
        }
        static CACHED: OnceLock<Option<u32>> = OnceLock::new();
        *CACHED.get_or_init(|| {
            std::process::Command::new("id")
                .arg("-u")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()
                .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok())
        })
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// True when `p` is a real (non-symlink) directory owned by this uid with no group/other bits.
#[must_use]
pub fn is_private_owned_dir(p: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(p) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        if (meta.permissions().mode() & 0o077) != 0 {
            return false;
        }
        if let Some(uid) = current_euid() {
            if meta.uid() != uid {
                return false;
            }
        }
    }
    true
}

fn random_suffix() -> String {
    let mut bytes = [0u8; 12];
    if fdai_http_runtime::ring::rand::SecureRandom::fill(
        &fdai_http_runtime::ring::rand::SystemRandom::new(),
        &mut bytes,
    )
    .is_err()
    {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        bytes[..8].copy_from_slice(&(nanos as u64).to_le_bytes());
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn create_private_dir(p: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(p)
}

/// mkdtemp-like: creates `<parent>/<prefix>-<random>` with `0700`, then verifies ownership.
pub fn create_private_unique_dir(parent: &Path, prefix: &str) -> Result<PathBuf, &'static str> {
    for _ in 0..8 {
        let candidate = parent.join(format!("{prefix}-{}", random_suffix()));
        match create_private_dir(&candidate) {
            Ok(()) if is_private_owned_dir(&candidate) => return Ok(candidate),
            Ok(()) => {
                let _ = fs::remove_dir(&candidate);
                return Err("deploy_script_materialize_failed");
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("deploy_script_materialize_failed"),
        }
    }
    Err("deploy_script_materialize_failed")
}

fn runtime_parent_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_RUNTIME_DIR") {
        let p = PathBuf::from(xdg);
        if p.is_absolute() && is_private_owned_dir(&p) {
            return p;
        }
    }
    std::env::temp_dir()
}

/// Per-process private base dir (`$XDG_RUNTIME_DIR` when private, else `$TMPDIR`) with an
/// unpredictable name; owner uid and `0700` are re-verified on every call.
pub fn private_bootstrap_base_dir() -> Result<PathBuf, &'static str> {
    static BASE: OnceLock<std::sync::Mutex<Option<PathBuf>>> = OnceLock::new();
    let cell = BASE.get_or_init(|| std::sync::Mutex::new(None));
    let mut guard = cell.lock().map_err(|_| "deploy_script_materialize_failed")?;
    if let Some(ref existing) = *guard {
        if is_private_owned_dir(existing) {
            return Ok(existing.clone());
        }
    }
    let created = create_private_unique_dir(&runtime_parent_dir(), "fdai-hub-bootstrap")?;
    *guard = Some(created.clone());
    Ok(created)
}

/// Removes the per-process private base dir (best effort; used on shutdown).
pub fn cleanup_private_bootstrap_base_dir() {
    if let Ok(base) = private_bootstrap_base_dir() {
        let _ = fs::remove_dir_all(base);
    }
}

fn write_private_file(path: &Path, bytes: &[u8], mode: u32) -> Result<(), &'static str> {
    use std::io::Write as _;
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = opts.open(path).map_err(|_| "deploy_script_materialize_failed")?;
    if file.write_all(bytes).is_err() || file.sync_all().is_err() {
        let _ = fs::remove_file(path);
        return Err("deploy_script_materialize_failed");
    }
    Ok(())
}

fn is_safe_rel_path(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.contains('\\')
        && rel.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// Materializes an asset table into a fresh private root laid out like the repository.
pub fn materialize_assets_into_new_root(
    assets: &[EmbeddedBootstrapAsset],
) -> Result<Arc<MaterializedAssetRoot>, &'static str> {
    let base = private_bootstrap_base_dir()?;
    let root = create_private_unique_dir(&base, "run")?;
    let guard = Arc::new(MaterializedAssetRoot { root: root.clone() });
    for asset in assets {
        if !is_safe_rel_path(asset.rel_path) {
            continue;
        }
        let target = root.join(asset.rel_path);
        if let Some(parent) = target.parent() {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                builder.mode(0o700);
            }
            builder
                .create(parent)
                .map_err(|_| "deploy_script_materialize_failed")?;
        }
        write_private_file(&target, asset.bytes, asset.mode)?;
    }
    Ok(guard)
}

/// Materializes the full embedded deploy tree (`EMBEDDED_BOOTSTRAP_ASSETS`).
pub fn materialize_embedded_deploy_tree() -> Result<Arc<MaterializedAssetRoot>, &'static str> {
    materialize_assets_into_new_root(EMBEDDED_BOOTSTRAP_ASSETS)
}

fn validate_script_file(path: &Path) -> Result<PathBuf, &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "deploy_script_not_found")?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("deploy_script_must_be_regular_file");
    }
    fs::canonicalize(path).map_err(|_| "deploy_script_not_found")
}

pub(crate) fn local_script_matches_embedded(path: &Path, embedded: &str) -> bool {
    fs::read_to_string(path)
        .map(|content| content == embedded)
        .unwrap_or(false)
}

fn use_local_scripts_override() -> bool {
    std::env::var("FDAI_BOOTSTRAP_USE_LOCAL_SCRIPTS")
        .ok()
        .as_deref()
        .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
}

fn resolve_script_with_embedded_fallback(
    explicit_env_var: &str,
    script_rel: &str,
    embedded: &str,
) -> Result<ResolvedDeployScript, &'static str> {
    if let Ok(explicit) = std::env::var(explicit_env_var) {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return Ok(ResolvedDeployScript {
                path: validate_script_file(&PathBuf::from(trimmed))?,
                asset_root: None,
            });
        }
    }
    let allow_drifted_local = use_local_scripts_override();
    for prefix in ["", "../", "../../"] {
        let candidate = PathBuf::from(format!("{prefix}{script_rel}"));
        if let Ok(valid) = validate_script_file(&candidate) {
            if allow_drifted_local || local_script_matches_embedded(&valid, embedded) {
                return Ok(ResolvedDeployScript {
                    path: valid,
                    asset_root: None,
                });
            }
        }
    }
    let root = materialize_embedded_deploy_tree()?;
    let path = validate_script_file(&root.path().join(script_rel))?;
    Ok(ResolvedDeployScript {
        path,
        asset_root: Some(root),
    })
}

pub fn resolve_deploy_script() -> Result<ResolvedDeployScript, &'static str> {
    resolve_script_with_embedded_fallback(
        "FDAI_BOOTSTRAP_DEPLOY_SCRIPT",
        DEPLOY_CONSOLE_SCRIPT_REL,
        EMBEDDED_DEPLOY_SCRIPT,
    )
}

pub fn resolve_lifecycle_hub_deploy_script() -> Result<ResolvedDeployScript, &'static str> {
    resolve_script_with_embedded_fallback(
        "FDAI_BOOTSTRAP_LIFECYCLE_HUB_DEPLOY_SCRIPT",
        DEPLOY_LIFECYCLE_HUB_SCRIPT_REL,
        EMBEDDED_LIFECYCLE_HUB_DEPLOY_SCRIPT,
    )
}

/// Resolves the read-only network check that runs before a plan is approved.
pub fn resolve_network_check_script() -> Result<ResolvedDeployScript, &'static str> {
    resolve_script_with_embedded_fallback(
        "FDAI_BOOTSTRAP_NETWORK_CHECK_SCRIPT",
        crate::hub_bootstrap_egress::NETWORK_CHECK_SCRIPT_REL,
        EMBEDDED_NETWORK_CHECK_SCRIPT,
    )
}

fn leak_root(resolved: ResolvedDeployScript) -> PathBuf {
    if let Some(root) = resolved.asset_root {
        std::mem::forget(root);
    }
    resolved.path
}

/// Compatibility helper: resolves the Console deploy script; a materialized root is retained for
/// the process lifetime. Prefer [`resolve_deploy_script`] so the root is cleaned up after a run.
pub fn resolve_deploy_script_path() -> Result<PathBuf, &'static str> {
    resolve_deploy_script().map(leak_root)
}

/// Compatibility helper for the Lifecycle Hub deploy script (see [`resolve_deploy_script_path`]).
pub fn resolve_lifecycle_hub_deploy_script_path() -> Result<PathBuf, &'static str> {
    resolve_lifecycle_hub_deploy_script().map(leak_root)
}

/// Repository root implied by a script at `<root>/scripts/deployment/azure/<script>.sh`.
#[must_use]
pub fn script_repo_root(script_path: &Path) -> Option<PathBuf> {
    script_path.ancestors().nth(4).map(Path::to_path_buf)
}

fn assume_prebuilt_migrator() -> bool {
    std::env::var("FDAI_BOOTSTRAP_ASSUME_PREBUILT_MIGRATOR")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

/// Repo-relative assets a Console run needs for the given runtime flag (`aca` / `aks`).
#[must_use]
pub fn required_console_assets(runtime_flag: &str, assume_prebuilt: bool) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = CONSOLE_REQUIRED_ASSETS.to_vec();
    if runtime_flag == "aks" {
        out.extend_from_slice(AKS_REQUIRED_ASSETS);
    }
    if runtime_flag == "aks" || !assume_prebuilt {
        out.extend_from_slice(MIGRATION_REQUIRED_ASSETS);
    }
    out
}

/// Lists required assets missing under the script's implied repository root.
#[must_use]
pub fn missing_assets_for_script(script_path: &Path, required: &[&str]) -> Vec<String> {
    let Some(root) = script_repo_root(script_path) else {
        return required.iter().map(|s| (*s).to_string()).collect();
    };
    required
        .iter()
        .filter(|rel| {
            fs::symlink_metadata(root.join(rel))
                .map(|m| !m.is_file() || m.file_type().is_symlink())
                .unwrap_or(true)
        })
        .map(|s| (*s).to_string())
        .collect()
}

/// Preflight: refuses AKS / no-prebuilt-migrator Console runs whose script root lacks assets.
pub fn preflight_console_assets(script_path: &Path, runtime_flag: &str) -> Result<(), &'static str> {
    let required = required_console_assets(runtime_flag, assume_prebuilt_migrator());
    if missing_assets_for_script(script_path, &required).is_empty() {
        Ok(())
    } else {
        Err("deploy_assets_missing")
    }
}

/// Human-readable EN/KO explanation for `deploy_assets_missing`.
#[must_use]
pub fn describe_missing_console_assets(script_path: &Path, runtime_flag: &str) -> (String, String) {
    let required = required_console_assets(runtime_flag, assume_prebuilt_migrator());
    let missing = missing_assets_for_script(script_path, &required).join(", ");
    let root = script_repo_root(script_path)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| String::from("/"));
    (
        format!(
            "Required deployment assets are missing under script root '{root}': {missing}. AKS needs deploy_rs/k8s-*.yaml manifests and runs without a prebuilt migrator need migrations/. Unset FDAI_BOOTSTRAP_DEPLOY_SCRIPT (to use the embedded tree) or point it at a full checkout; set FDAI_BOOTSTRAP_ASSUME_PREBUILT_MIGRATOR=1 only when the release registry ships fdai-pg-migrator."
        ),
        format!(
            "스크립트 루트 '{root}'에 필수 배포 자산이 없습니다: {missing}. AKS는 deploy_rs/k8s-*.yaml 매니페스트가, prebuilt migrator가 없는 실행은 migrations/가 필요합니다. FDAI_BOOTSTRAP_DEPLOY_SCRIPT를 해제(내장 트리 사용)하거나 전체 체크아웃을 지정하세요. 릴리스 레지스트리가 fdai-pg-migrator를 제공할 때만 FDAI_BOOTSTRAP_ASSUME_PREBUILT_MIGRATOR=1을 설정하세요."
        ),
    )
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The Hub image copies single scripts. One that the Hub embeds but the image does not copy breaks only
    /// the image build, so every embedded script is compared with the Dockerfile here.
    #[test]
    fn the_hub_image_copies_every_embedded_script() {
        let hub = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let dockerfile = std::fs::read_to_string(hub.join("../../deploy_rs/Dockerfile.hubs.rust")).expect("Dockerfile");
        let copied: Vec<&str> = dockerfile
            .lines()
            .filter_map(|line| line.strip_prefix("COPY scripts/"))
            .filter_map(|rest| rest.split(' ').next())
            .collect();
        let mut embedded = 0;
        for entry in std::fs::read_dir(hub.join("src")).expect("sources").flatten() {
            let Ok(source) = std::fs::read_to_string(entry.path()) else { continue };
            for part in source.split("\"../../../scripts/").skip(1) {
                let script = part.split('"').next().unwrap_or_default();
                if !script.ends_with(".sh") {
                    continue;
                }
                embedded += 1;
                assert!(
                    copied.iter().any(|copy| script == *copy || script.starts_with(&format!("{copy}/"))),
                    "deploy_rs/Dockerfile.hubs.rust does not copy scripts/{script}"
                );
            }
        }
        assert!(embedded > 10, "found only {embedded} embedded scripts");
    }

    #[test]
    fn embedded_tree_materializes_repo_layout_so_script_root_resolves_and_is_cleaned_up() {
        for rel in AKS_REQUIRED_ASSETS
            .iter()
            .chain(CONSOLE_REQUIRED_ASSETS)
            .chain(MIGRATION_REQUIRED_ASSETS)
            .chain([&DEPLOY_LIFECYCLE_HUB_SCRIPT_REL])
        {
            assert!(
                EMBEDDED_BOOTSTRAP_ASSETS.iter().any(|a| a.rel_path == *rel),
                "embedded asset table must contain {rel}"
            );
        }
        assert!(EMBEDDED_BOOTSTRAP_ASSETS
            .iter()
            .any(|a| a.rel_path.starts_with("migrations/") && a.rel_path.ends_with(".sql")));

        let root = materialize_embedded_deploy_tree().expect("materialize");
        let root_path = root.path().to_path_buf();
        assert!(is_private_owned_dir(&root_path));
        // AKS applies the migrations from this tree, so no file of the execution order may be missing.
        let order: serde_json::Value = serde_json::from_slice(
            &fs::read(root_path.join("migrations/0000_execution_order.json")).unwrap(),
        )
        .unwrap();
        let files = order["files"].as_array().unwrap();
        assert!(files.iter().any(|f| f.as_str().unwrap().contains('/')));
        for file in files {
            let rel = file.as_str().unwrap();
            assert!(root_path.join("migrations").join(rel).is_file(), "missing migration {rel}");
        }
        let script = root_path.join(DEPLOY_CONSOLE_SCRIPT_REL);
        assert!(script.is_file());
        assert_eq!(script_repo_root(&script).as_deref(), Some(root_path.as_path()));
        assert!(preflight_console_assets(&script, "aks").is_ok());
        assert!(preflight_console_assets(&script, "aca").is_ok());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&script).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
        drop(root);
        assert!(!root_path.exists(), "per-run asset root must be removed after the run");
    }

    #[test]
    fn preflight_refuses_aks_and_no_migrator_runs_when_assets_missing() {
        let lone = materialize_assets_into_new_root(&[EmbeddedBootstrapAsset {
            rel_path: DEPLOY_CONSOLE_SCRIPT_REL,
            bytes: b"#!/bin/sh\n",
            mode: 0o700,
        }])
        .expect("lone");
        let script = lone.path().join(DEPLOY_CONSOLE_SCRIPT_REL);
        assert_eq!(preflight_console_assets(&script, "aks"), Err("deploy_assets_missing"));
        let missing = missing_assets_for_script(&script, &required_console_assets("aks", false));
        assert!(missing.iter().any(|m| m == "deploy_rs/k8s-core-deployment.yaml"));
        assert!(missing.iter().any(|m| m == "migrations/0000_execution_order.json"));
        let aca_prebuilt = required_console_assets("aca", true);
        assert!(!aca_prebuilt.iter().any(|m| m.starts_with("migrations/")));
        let (en, ko) = describe_missing_console_assets(&script, "aks");
        assert!(en.contains("deploy_rs/k8s-postgres-statefulset.yaml"), "{en}");
        assert!(ko.contains("필수 배포 자산"));
        assert!(!is_safe_rel_path("../etc/passwd"));
        assert!(!is_safe_rel_path("/abs"));
    }
}
