// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_invalidate_hot_ontology_cach` split from `code_security_enterprise`.

#[allow(unused_imports)]
use super::*;

pub(super) const MAX_SBOM_COMPONENTS: usize = 20_000;
pub(crate) const MAX_SCAN_ISSUES: usize = 350;
pub(super) const MAX_SARIF_IMPORT_BYTES: usize = 2 * 1024 * 1024;
pub(super) const MAX_ANALYZER_OUTPUT_BYTES: usize = 32 * 1024 * 1024;
pub(super) const MAX_CONCURRENT_CODE_SCANS: usize = 2;

pub(super) static CODE_SCAN_SEM: OnceLock<Semaphore> = OnceLock::new();
pub(super) static OSV_REFRESH_SEM: OnceLock<Semaphore> = OnceLock::new();
pub(super) static SCANNER_INVENTORY_CACHE: OnceLock<
    std::sync::RwLock<Option<(Instant, PathBuf, Vec<Value>)>>,
> = OnceLock::new();
pub(super) static HOT_ONTOLOGY_CACHE: OnceLock<
    std::sync::RwLock<Option<(Instant, HotOntologySecurityReport)>>,
> = OnceLock::new();
pub(super) static HOT_ONTOLOGY_SINGLEFLIGHT: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
pub(super) const HOT_ONTOLOGY_CACHE_TTL_SECS: u64 = 30;

/// Invalidates the 30-second HOT × Causal Ontology security cache (called on scan, import, or adjudication).
pub fn invalidate_hot_ontology_cache() {
    if let Some(cache) = HOT_ONTOLOGY_CACHE.get() {
        if let Ok(mut guard) = cache.write() {
            *guard = None;
        }
    }
}

/// Invalidates the 60-second scanner inventory cache (called immediately after OSV DB refresh).
pub fn invalidate_scanner_inventory_cache() {
    if let Some(cache) = SCANNER_INVENTORY_CACHE.get() {
        if let Ok(mut guard) = cache.write() {
            *guard = None;
        }
    }
    invalidate_hot_ontology_cache();
}

pub(super) fn strip_yaml_inline_comment(raw: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    for (idx, ch) in raw.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single && !in_double => return raw[..idx].trim_end(),
            _ => {}
        }
    }
    raw.trim_end()
}

pub(super) fn code_scan_semaphore() -> &'static Semaphore {
    CODE_SCAN_SEM.get_or_init(|| Semaphore::new(MAX_CONCURRENT_CODE_SCANS))
}

/// Dedicated 1-permit semaphore serializing offline OSV DB downloads & shard writes.
pub(super) fn osv_refresh_semaphore() -> &'static Semaphore {
    OSV_REFRESH_SEM.get_or_init(|| Semaphore::new(1))
}

pub(super) fn short_digest_id(digest: &str) -> String {
    digest
        .strip_prefix("sha256:")
        .unwrap_or(digest)
        .chars()
        .take(10)
        .collect()
}

#[derive(Clone, Debug, Deserialize)]
pub struct RegisterRepoRequest {
    pub repo_id: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub scm_provider: Option<String>,
    #[serde(default)]
    pub remote_url: Option<String>,
    #[serde(default)]
    pub local_path: Option<String>,
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub exposure_tier: Option<String>,
    #[serde(default)]
    pub codeowners: Option<String>,
    #[serde(default)]
    pub schedule_cron: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TriggerScanRequest {
    pub repo_id: String,
    #[serde(default)]
    pub git_ref: Option<String>,
    #[serde(default)]
    pub trigger_kind: Option<String>,
    #[serde(default)]
    pub actor_oid: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AdjudicateIssueRequest {
    pub decision: String,
    #[serde(default)]
    pub rationale: String,
    #[serde(default)]
    pub actor_oid: Option<String>,
    /// The risk acceptance request that `approve_accepted_risk` approves.
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub assignee: Option<String>,
    #[serde(default)]
    pub repo_id: Option<String>,
    #[serde(default)]
    pub expires_in_days: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RemediationPackRequest {
    #[serde(default)]
    pub repo_id: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub issue_ids: Vec<String>,
    #[serde(default)]
    pub changed_paths: Vec<String>,
    #[serde(default)]
    pub actor_oid: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ImportSarifRequest {
    pub repo_id: String,
    #[serde(default)]
    pub commit_sha: Option<String>,
    pub sarif_json: String,
    #[serde(default)]
    pub actor_oid: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ScanContainerImageRequest {
    pub image_target: String,
    #[serde(default)]
    pub repo_id: Option<String>,
    #[serde(default)]
    pub acr_assessments_json: Option<Value>,
    #[serde(default)]
    pub actor_oid: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UpdatePolicyRequest {
    pub pr_gate_mode: String,
    #[serde(default = "default_true")]
    pub block_on_p0: bool,
    #[serde(default = "default_true")]
    pub block_on_kev: bool,
    #[serde(default = "default_true")]
    pub block_on_active_secret: bool,
    #[serde(default = "default_true")]
    pub block_on_forbidden_license: bool,
    #[serde(default)]
    pub sla_p0_days: Option<i32>,
    #[serde(default)]
    pub sla_p1_days: Option<i32>,
    #[serde(default)]
    pub sla_p2_days: Option<i32>,
    #[serde(default)]
    pub sla_p3_days: Option<i32>,
    #[serde(default)]
    pub forbidden_licenses: Option<Vec<String>>,
    #[serde(default)]
    pub updated_by: Option<String>,
}

pub(super) const fn default_true() -> bool {
    true
}

pub(super) fn now_epoch_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(super) fn now_epoch_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[must_use]
pub fn is_safe_identifier(raw: &str) -> bool {
    let t = raw.trim();
    (2..=128).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
        && !t.contains("..")
}

/// Strictly validates a git ref/SHA to prevent leading-hyphen argument injection (`--exec=...`).
#[must_use]
pub fn is_safe_git_ref(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() || t.len() > 128 || t.starts_with('-') || t.contains("..") || t.contains("@{") {
        return false;
    }
    t.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'^' | b'~'))
}

/// Validates optional repository remote URLs (`https://` or `ssh://` only; forbids `javascript:` / control chars).
pub fn validate_remote_url(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    if t.len() > 512 || t.chars().any(char::is_control) {
        return Err(String::from("invalid_remote_url"));
    }
    let low = t.to_ascii_lowercase();
    if !(low.starts_with("https://") || low.starts_with("ssh://") || low.starts_with("git@")) {
        return Err(String::from("invalid_remote_url_scheme"));
    }
    Ok(t.to_string())
}

pub(super) fn sanitize_local_repo_path(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    if t.len() > 512 || t.chars().any(|c| c.is_control()) || t.contains("..") {
        return Err(String::from("invalid_local_path_traversal_or_control"));
    }
    let p = Path::new(t);
    if !p.is_absolute() {
        return Err(String::from("local_path_must_be_absolute"));
    }
    if let Ok(meta) = std::fs::symlink_metadata(p) {
        if meta.file_type().is_symlink() {
            return Err(String::from("invalid_local_path_symlink_forbidden"));
        }
    }
    let canon =
        std::fs::canonicalize(p).map_err(|_| String::from("invalid_local_path_not_accessible"))?;
    let canon_str = canon.to_string_lossy().to_string();
    let forbidden_prefixes = [
        "/etc", "/proc", "/sys", "/dev", "/boot", "/root", "/var", "/usr", "/bin", "/sbin", "/lib",
    ];
    if canon_str == "/"
        || forbidden_prefixes
            .iter()
            .any(|pre| canon_str == *pre || canon_str.starts_with(&format!("{pre}/")))
    {
        return Err(String::from("invalid_local_path_system_dir_forbidden"));
    }
    let git_meta = std::fs::symlink_metadata(canon.join(".git"))
        .map_err(|_| String::from("invalid_local_path_not_a_git_repository"))?;
    if git_meta.file_type().is_symlink() {
        return Err(String::from("invalid_local_path_symlink_forbidden"));
    }
    Ok(canon_str)
}

pub(super) fn parse_json_cell(row: &[Option<String>], idx: usize) -> Value {
    let s = cell_str(row, idx);
    if s.is_empty() {
        Value::Null
    } else {
        serde_json::from_str::<Value>(&s).unwrap_or(Value::Null)
    }
}

pub(super) fn dedupe_json_string_array(val: Value) -> Value {
    match val {
        Value::Array(items) => {
            let strs: Vec<String> = items
                .into_iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            json!(crate::code_security_context::dedupe_ordered_strings(strs))
        }
        _ => json!([]),
    }
}

/// Reads `config/code-security-agent-providers.yaml` directly from disk and parses approved
/// provider IDs in fail-closed fashion (`providers: []` => empty list => export denied).
#[must_use]
pub fn load_approved_export_providers(repo_root: &Path) -> (Vec<String>, String) {
    let cfg_path = repo_root.join("config/code-security-agent-providers.yaml");
    let Ok(raw) = std::fs::read_to_string(&cfg_path) else {
        return (Vec::new(), String::from("policy_file_missing_fail_closed"));
    };
    let mut providers: Vec<String> = Vec::new();
    let mut in_providers = false;
    for line in raw.lines() {
        let trimmed = strip_yaml_inline_comment(line).trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with("providers:") {
            in_providers = true;
            let rest = trimmed.trim_start_matches("providers:").trim();
            if rest.starts_with('[') && rest.ends_with(']') {
                let inner = rest.trim_start_matches('[').trim_end_matches(']').trim();
                for item in inner.split(',') {
                    let clean = item.trim().trim_matches('"').trim_matches('\'');
                    if !clean.is_empty() {
                        providers.push(clean.to_string());
                    }
                }
                in_providers = false;
            }
            continue;
        }
        if in_providers {
            if let Some(item) = trimmed.strip_prefix("- ") {
                let clean = item.trim().trim_matches('"').trim_matches('\'');
                if !clean.is_empty() && !clean.contains(':') {
                    providers.push(clean.to_string());
                } else if let Some(val) = clean.strip_prefix("id:") {
                    let id = val.trim().trim_matches('"').trim_matches('\'');
                    if !id.is_empty() {
                        providers.push(id.to_string());
                    }
                }
            } else if !line.starts_with(' ') && !line.starts_with('\t') {
                in_providers = false;
            }
        }
    }
    let state = if providers.is_empty() {
        String::from("fail_closed_empty_allowlist")
    } else {
        String::from("allowlist_active")
    };
    (providers, state)
}

/// Resolves the standalone Pure-Rust `fdai-code-analyzer` deep semantic engine binary.
/// Checks read-only system paths first, then the verified non-symlink workspace release binary
/// inside `repo_root/tools/fdai-code-analyzer/target/release/fdai-code-analyzer`, then `$HOME/.local/bin` / `PATH`.
pub(super) fn resolve_fdai_code_analyzer_binary(repo_root: &Path) -> Option<(String, bool)> {
    for sys_path in [
        "/usr/local/bin/fdai-code-analyzer",
        "/usr/bin/fdai-code-analyzer",
    ] {
        if Path::new(sys_path).is_file() {
            return Some((sys_path.to_string(), true));
        }
    }
    let analyzer_local = repo_root
        .join("tools")
        .join("fdai-code-analyzer")
        .join("target")
        .join("release")
        .join("fdai-code-analyzer");
    if std::fs::symlink_metadata(&analyzer_local)
        .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
        && analyzer_local
            .canonicalize()
            .ok()
            .zip(repo_root.canonicalize().ok())
            .is_some_and(|(bin_c, root_c)| bin_c.starts_with(&root_c))
    {
        return Some((analyzer_local.to_string_lossy().into_owned(), true));
    }
    find_binary("fdai-code-analyzer", &[]).map(|p| (p, false))
}

/// Licenses that count as a finding until the saved policy names others.
pub(super) fn default_forbidden_licenses() -> Vec<String> {
    ["AGPL-3.0", "GPL-3.0", "SSPL-1.0"].map(String::from).to_vec()
}

/// Inspects which deterministic scanner binaries and built-in engines are available on the local host.
#[must_use]
pub fn detect_installed_scanners() -> Vec<Value> {
    detect_installed_scanners_with_root(Path::new("."))
}

/// Resolves local offline OSV.dev database directory (`$FDAI_OSV_DB_DIR`,
/// `$XDG_CACHE_HOME/fdai-code-security/osv-db`, or `$HOME/.cache/fdai-code-security/osv-db`)
/// with strict non-symlink directory verification.
pub(super) fn resolve_offline_osv_db_dir() -> Option<PathBuf> {
    let is_safe_dir = |p: &Path| {
        std::fs::symlink_metadata(p).is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir())
    };
    if let Ok(explicit) = std::env::var("FDAI_OSV_DB_DIR") {
        let p = PathBuf::from(explicit.trim());
        if is_safe_dir(&p) {
            return Some(p);
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        if !xdg.trim().is_empty() {
            let p = PathBuf::from(xdg).join("fdai-code-security").join("osv-db");
            if is_safe_dir(&p) {
                return Some(p);
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let p = PathBuf::from(home)
            .join(".cache")
            .join("fdai-code-security")
            .join("osv-db");
        if is_safe_dir(&p) {
            return Some(p);
        }
    }
    None
}

/// Reads offline OSV DB freshness metadata (`osv-index-meta.json`) without scanning heavy shards.
/// Reports `stale: true` when the DB is older than 14 days so freshness is always honest.
#[must_use]
pub fn read_osv_db_freshness() -> Value {
    let Some(dir) = resolve_offline_osv_db_dir() else {
        return json!({
            "available": false,
            "stale": true,
            "status": "missing",
            "db_dir": Value::Null,
            "built_at_unix_s": 0,
            "age_days": Value::Null,
            "ecosystems": [],
            "total_advisories": 0,
            "total_packages": 0,
            "sharded": false
        });
    };
    let meta_path = dir.join("osv-index-meta.json");
    if let Ok(m) = std::fs::symlink_metadata(&meta_path) {
        if !m.file_type().is_symlink() && m.is_file() && m.len() <= 256 * 1024 {
            if let Ok(raw) = std::fs::read(&meta_path) {
                if let Ok(v) = serde_json::from_slice::<Value>(&raw) {
                    let built_s = v
                        .get("built_at_unix_s")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let now_s = now_epoch_s();
                    let age_days = if built_s > 0 && now_s >= built_s {
                        (now_s - built_s) / 86_400
                    } else {
                        0
                    };
                    let stale = built_s <= 0 || age_days > 14;
                    return json!({
                        "available": true,
                        "stale": stale,
                        "status": if stale { "stale" } else { "fresh" },
                        "db_dir": dir.to_string_lossy(),
                        "built_at_unix_s": built_s,
                        "age_days": age_days,
                        "ecosystems": v.get("ecosystems").cloned().unwrap_or_else(|| json!([])),
                        "total_advisories": v.get("total_advisories").and_then(Value::as_u64).unwrap_or(0),
                        "total_packages": v.get("total_packages").and_then(Value::as_u64).unwrap_or(0),
                        "sharded": v.get("sharded").and_then(Value::as_bool).unwrap_or(false),
                        "package": package_of(&dir)
                    });
                }
            }
        }
    }
    json!({
        "available": true,
        "stale": true,
        "status": "unindexed",
        "db_dir": dir.to_string_lossy(),
        "built_at_unix_s": 0,
        "age_days": Value::Null,
        "ecosystems": [],
        "total_advisories": 0,
        "total_packages": 0,
        "sharded": false
    })
}

/// Refreshes the local offline OSV.dev vulnerability database via `fdai-code-analyzer update-db`
/// under dedicated 1-permit semaphore protection (bounded timeout, non-symlink verified binary).
pub async fn refresh_offline_osv_db(repo_root: &Path) -> Result<Value, String> {
    let _permit = osv_refresh_semaphore()
        .try_acquire()
        .map_err(|_| String::from("osv_refresh_already_running"))?;
    download_osv_db(repo_root, &all_lists(&read_osv_db_freshness())).await
}

/// Runs the download itself. The caller holds the permit of [`osv_refresh_semaphore`].
pub(super) async fn download_osv_db(repo_root: &Path, lists: &str) -> Result<Value, String> {
    // Every way to start a download ends here, so the choice of the installation holds for all of them.
    if fdai_contracts::outbound_addresses::public_downloads_off() {
        return Err(String::from("public_downloads_off"));
    }
    let started_s = now_epoch_s();
    let folder = resolve_offline_osv_db_dir();
    let result = match folder.filter(|dir| package_of(dir).is_some()) {
        Some(packaged) => replace_package_by_download(repo_root, &packaged, lists).await,
        None => run_osv_download(repo_root, lists, None).await,
    };
    note_download(started_s, &result);
    result
}

/// A downloaded index is built from the downloaded archives alone, and a package has none of them. So the
/// download gets its own folder with all lists, and it takes the place of the package only when it is complete.
async fn replace_package_by_download(repo_root: &Path, packaged: &Path, lists: &str) -> Result<Value, String> {
    let fresh = packaged.with_extension("download");
    let _ = std::fs::remove_dir_all(&fresh);
    let mut result = run_osv_download(repo_root, &with_all_lists(lists), Some(&fresh)).await;
    if let Ok(done) = &mut result {
        if done["update_receipt"]["ok"] == true {
            let swapped = swap_in(&fresh, packaged);
            invalidate_scanner_inventory_cache();
            done["freshness"] = read_osv_db_freshness();
            if let Err(reason) = swapped {
                result = Err(reason);
            }
        } else {
            result = Err(String::from("addresses_unreachable"));
        }
    }
    let _ = std::fs::remove_dir_all(&fresh);
    result
}

async fn run_osv_download(repo_root: &Path, lists: &str, folder: Option<&Path>) -> Result<Value, String> {
    let (bin_path, _) = resolve_fdai_code_analyzer_binary(repo_root)
        .ok_or_else(|| String::from("fdai_code_analyzer_not_installed"))?;

    let mut cmd = Command::new(&bin_path);
    cmd.arg("update-db")
        .arg("--ecosystems")
        .arg(lists)
        // The known-exploited list decides which findings come first, so it must not go stale.
        .arg("--with-kev")
        .kill_on_drop(true);
    if let Some(dir) = folder.map(Path::to_owned).or_else(resolve_offline_osv_db_dir) {
        cmd.arg("--dir").arg(dir);
    }

    // The Ubuntu list alone has 1 GB.
    let longest = if lists.contains(UBUNTU_LIST) { 900 } else { 300 };
    let out = tokio::time::timeout(Duration::from_secs(longest), cmd.output())
        .await
        .map_err(|_| String::from("osv_db_refresh_timeout"))?
        .map_err(|_| String::from("osv_db_refresh_exec_failed"))?;

    if !out.status.success() {
        let no_answer = String::from_utf8_lossy(&out.stderr).contains("all OSV ecosystem downloads failed");
        return Err(String::from(if no_answer { "addresses_unreachable" } else { "osv_db_refresh_failed" }));
    }
    invalidate_scanner_inventory_cache();
    let parsed: Value =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| json!({ "ok": true }));
    Ok(json!({
        "refreshed": true,
        "update_receipt": parsed,
        "freshness": read_osv_db_freshness()
    }))
}

/// Inspects available built-in engines, workspace-built `fdai-code-analyzer` (SAST + Reachable SCA + Container Image),
/// and optional external binaries (with 60-second in-memory TTL cache to avoid redundant `stat()` syscalls).
#[must_use]
pub fn detect_installed_scanners_with_root(repo_root: &Path) -> Vec<Value> {
    let cache = SCANNER_INVENTORY_CACHE.get_or_init(|| std::sync::RwLock::new(None));
    if let Ok(guard) = cache.read() {
        if let Some((cached_at, cached_root, cached_val)) = guard.as_ref() {
            if cached_root == repo_root && cached_at.elapsed() < Duration::from_secs(60) {
                return cached_val.clone();
            }
        }
    }
    let result = detect_installed_scanners_uncached(repo_root);
    if let Ok(mut guard) = cache.write() {
        *guard = Some((Instant::now(), repo_root.to_path_buf(), result.clone()));
    }
    result
}

pub(super) fn detect_installed_scanners_uncached(repo_root: &Path) -> Vec<Value> {
    let candidates = [
        ("fdai-code-analyzer", "FDAI Code Analyzer · CodeQL 대체 심층 의미 엔진 (IFDS · WCOJ · SMT Veto · 8-Lang AST · MaD)", &["/usr/local/bin/fdai-code-analyzer", "/usr/bin/fdai-code-analyzer"][..]),
        ("fdai-sca", "FDAI Pure-Rust SCA · Trivy FS 대체 (6-Eco 락파일 · OSV 오프라인 DB · CycloneDX SBOM · Reachable SCA)", &["/usr/local/bin/fdai-code-analyzer", "/usr/bin/fdai-code-analyzer"][..]),
        ("fdai-image-scanner", "FDAI Pure-Rust OCI/ACR 심층 이미지 스캐너 (유령 시크릿 · Distroless ELF · DT_NEEDED 도달성 · Layer Blame · SBOM 불일치)", &["/usr/local/bin/fdai-code-analyzer", "/usr/bin/fdai-code-analyzer"][..]),
        ("fdai-rust-sast", "FDAI Pure-Rust SAST Engine (CWE-78 · 79 · 89 · 95 · 295 · 328 · 502 · 918 · 22)", &[][..]),
        ("fdai-rust-secrets", "FDAI Pure-Rust Secrets Engine (Gitleaks-Style + Shannon Entropy)", &[][..]),
        ("fdai-rust-iac", "FDAI Pure-Rust IaC & CI/CD Engine (K8s · Terraform · Docker · GHA)", &[][..]),
        ("sarif-import", "SARIF 2.1.0 Importer (fdai-code-analyzer · CodeQL · GitHub Actions · CI)", &[][..]),
        ("trivy", "Trivy (선택형 컨테이너 OS 이미지 전용 · 기본 로컬 스캔 비활성)", &["/usr/local/bin/trivy", "/usr/bin/trivy"][..]),
        ("gitleaks", "Gitleaks (Optional External Secrets Binary)", &["/usr/local/bin/gitleaks", "/usr/bin/gitleaks"][..]),
        ("osv-scanner", "OSV-Scanner (Optional External SCA Binary)", &["/usr/local/bin/osv-scanner", "/usr/bin/osv-scanner"][..]),
        ("syft", "Syft (Optional External SBOM CycloneDX)", &["/usr/local/bin/syft", "/usr/bin/syft"][..]),
    ];

    candidates
        .iter()
        .map(|(id, label, paths)| {
            if *id == "fdai-code-analyzer" || *id == "fdai-sca" || *id == "fdai-image-scanner" {
                let resolved = resolve_fdai_code_analyzer_binary(repo_root);
                let found = resolved.as_ref().map(|(p, _)| p.clone());
                let is_builtin = resolved.as_ref().is_some_and(|(_, b)| *b);
                let osv_fresh = if *id == "fdai-sca" || *id == "fdai-image-scanner" {
                    Some(read_osv_db_freshness())
                } else {
                    None
                };
                let osv_ready = osv_fresh
                    .as_ref()
                    .is_none_or(|f| f.get("available").and_then(Value::as_bool).unwrap_or(false));
                let ready = found.is_some() && osv_ready;
                let engine_ver = match *id {
                    "fdai-sca" => "fdai-sca/0.1.0",
                    "fdai-image-scanner" => "fdai-image/0.1.0",
                    _ => "fdai-code-analyzer/0.1.0",
                };
                let rule_ver = match *id {
                    "fdai-sca" => "osv-offline-6eco",
                    "fdai-image-scanner" => "oci-elf-ghost-secret-osv-v1",
                    _ => "default-mad-v1",
                };
                return json!({
                    "scanner_id": id,
                    "label": label,
                    "installed": ready,
                    "built_in": is_builtin,
                    "binary_path": found,
                    "engine_version": engine_ver,
                    "rule_pack_version": rule_ver,
                    "osv_db_freshness": osv_fresh,
                    "status": if ready { "ready" } else if found.is_some() { "osv_db_missing" } else { "not_installed" }
                });
            }
            let is_builtin = matches!(
                *id,
                "fdai-rust-sast" | "fdai-rust-secrets" | "fdai-rust-iac" | "sarif-import"
            );
            let found = if is_builtin {
                Some(String::from("built-in"))
            } else {
                find_binary(id, paths)
            };
            let trivy_opt_in = fdai_contracts::runtime_settings::var("FDAI_ENABLE_EXTERNAL_TRIVY")
                .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"));
            let status_str = if *id == "trivy" && found.is_some() && !trivy_opt_in {
                "optional_disabled"
            } else if found.is_some() {
                "ready"
            } else {
                "not_installed"
            };
            json!({
                "scanner_id": id,
                "label": label,
                "installed": found.is_some(),
                "built_in": is_builtin,
                "binary_path": found,
                "engine_version": if is_builtin { "fdai-aspm-2.0" } else { "external" },
                "rule_pack_version": if is_builtin { "2026.12" } else { "catalog-synced" },
                "status": status_str
            })
        })
        .collect()
}

pub(super) fn find_binary(name: &str, explicit_paths: &[&str]) -> Option<String> {
    // Check read-only system locations FIRST to prevent user-writable `$HOME/.local/bin` hijacking.
    for p in explicit_paths {
        if Path::new(p).is_file() {
            return Some((*p).to_string());
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let user_local = Path::new(&home).join(".local").join("bin").join(name);
        if user_local.is_file() {
            return Some(user_local.to_string_lossy().to_string());
        }
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in path_env.split(':') {
            let cand = Path::new(dir).join(name);
            if cand.is_file() {
                return Some(cand.to_string_lossy().to_string());
            }
        }
    }
    None
}

/// Single SSOT adjuster applying Code-Graph Reachable SCA weights (`reachable +8`,
/// `direct_unused -2`, `transitive_only -6`) consistently across scan, corroboration, and posture views.
pub(super) fn apply_code_reachability_priority(
    prio: &PriorityDecision,
    code_reach: &str,
) -> (&'static str, u32, String, u32) {
    let (adj_score, adj_note) = match code_reach {
        "reachable" => (
            prio.risk_score_100.saturating_add(8).min(100),
            Some("code_reachability=reachable(+8)"),
        ),
        "transitive_only" => (
            prio.risk_score_100.saturating_sub(6),
            Some("code_reachability=transitive_only(-6)"),
        ),
        "direct_unused" => (
            prio.risk_score_100.saturating_sub(2),
            Some("code_reachability=direct_unused(-2)"),
        ),
        _ => (prio.risk_score_100, None),
    };
    let adj_prio: &'static str = if adj_note.is_some() {
        if adj_score >= 82 {
            "P0"
        } else if adj_score >= 62 {
            "P1"
        } else if adj_score >= 38 {
            "P2"
        } else {
            "P3"
        }
    } else {
        match prio.priority.as_str() {
            "P0" => "P0",
            "P1" => "P1",
            "P2" => "P2",
            _ => "P3",
        }
    };
    let adj_rationale = match adj_note {
        Some(note) => format!("{} + {note}", prio.rationale),
        None => prio.rationale.clone(),
    };
    let due_days = if adj_note.is_some() {
        match adj_prio {
            "P0" => 3,
            "P1" => 14,
            "P2" => 30,
            _ => 90,
        }
    } else {
        prio.sla_due_days
    };
    (adj_prio, adj_score, adj_rationale, due_days)
}

pub(super) fn recompute_corroborated_priority(
    ex_map: &mut Map<String, Value>,
    reach: &ReachabilityAssessment,
) {
    let sev = ex_map
        .get("severity")
        .and_then(Value::as_str)
        .unwrap_or("medium");
    let conf = ex_map
        .get("confidence")
        .and_then(Value::as_str)
        .unwrap_or("corroborated");
    let kev = ex_map
        .get("known_exploited")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let epss = ex_map.get("epss_score").and_then(Value::as_f64);
    let code_reach = ex_map
        .get("code_reachability")
        .and_then(Value::as_str)
        .unwrap_or("");
    let prio = compute_enterprise_priority(sev, conf, kev, epss, reach);
    let (score_tier, adj_score, adj_rationale, _) =
        apply_code_reachability_priority(&prio, code_reach);
    let (adj_prio, due_days) = super::advisory_facts::deadline(ex_map, score_tier);
    ex_map.insert("priority".to_string(), json!(adj_prio));
    ex_map.insert("enterprise_priority".to_string(), json!(adj_prio));
    ex_map.insert("sla_due_days".to_string(), json!(due_days));
    ex_map.insert("risk_score_100".to_string(), json!(adj_score));
    ex_map.insert("priority_rationale".to_string(), json!(adj_rationale));
}

/// Fetches live Azure/Kubernetes workloads from `ontology_resource` for Code-to-Cloud reachability.
pub async fn fetch_live_ontology_workloads(db: &DbHandle) -> Vec<OntologyWorkloadRef> {
    let sql = "SELECT id, COALESCE(properties->>'name', id), \
                      COALESCE(properties->>'resource_type', properties->>'type', ''), \
                      (properties->'properties')::text \
               FROM ontology_resource \
               WHERE object_type = 'Resource' \
               AND COALESCE(properties->>'resource_type', properties->>'type', '') \
                   ~* 'aks|kubernetes|container|web|function|vm|registry|frontdoor|waf|gateway' \
               AND lower(COALESCE(properties->>'type', '')) !~ 'extension|run-command|schedule' \
               ORDER BY updated_at DESC, id LIMIT 5000";
    let (res, public) = tokio::join!(
        db.query_single_readonly(sql),
        crate::repos::governance::public_exposure::load_public_resources(db),
    );
    let Ok(res) = res else {
        return Vec::new();
    };
    let public = public.unwrap_or_default();

    let mut workloads: Vec<OntologyWorkloadRef> = Vec::with_capacity(res.rows.len());
    for row in &res.rows {
        let rid = cell_str(row, 0);
        let name = cell_str(row, 1);
        let stored = parse_json_cell(row, 3);
        let arm = &stored["properties"];
        let private_only = arm
            .pointer("/apiServerAccessProfile/enablePrivateCluster")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || arm["publicNetworkAccess"].as_str().is_some_and(|v| v.eq_ignore_ascii_case("disabled"));
        let repo_hint = ["repository", "repo", "service", "app"]
            .iter()
            .find_map(|tag| stored["tags"][*tag].as_str())
            .unwrap_or(&name)
            .to_string();
        let image = arm
            .pointer("/template/containers/0/image")
            .or_else(|| arm.pointer("/containers/0/properties/image"))
            .or_else(|| stored.pointer("/tags/image_digest"))
            .or_else(|| stored.pointer("/tags/image"))
            .and_then(Value::as_str)
            .unwrap_or("");

        workloads.push(OntologyWorkloadRef {
            internet_exposed: public.contains(&rid),
            // A firewall in the same resource group does not prove that traffic passes it.
            waf_protected: false,
            private_network_only: private_only,
            image_digest: image.trim().to_string(),
            repo_hint,
            resource_id: rid,
            name,
            resource_type: cell_str(row, 2),
        });
    }
    workloads
}

/// Reads the active PR Gate & SLA policy row from PostgreSQL (or sensible defaults).
pub async fn fetch_policy(db: &DbHandle) -> (PrGatePolicy, Value) {
    let sql = "SELECT pr_gate_mode, block_on_p0, block_on_kev, block_on_active_secret, \
                      block_on_forbidden_license, sla_p0_days, sla_p1_days, sla_p2_days, \
                      sla_p3_days, forbidden_licenses::text, updated_by, \
                      to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
               FROM code_security_policy WHERE policy_id = 'default' LIMIT 1";
    if let Ok(res) = db.query_single_readonly(sql).await {
        if let Some(r) = res.rows.first() {
            let mode = cell_str(r, 0);
            let b_p0 = cell_str(r, 1) != "f";
            let b_kev = cell_str(r, 2) != "f";
            let b_sec = cell_str(r, 3) != "f";
            let b_lic = cell_str(r, 4) != "f";
            let p0 = cell_i64(r, 5).unwrap_or(3);
            let p1 = cell_i64(r, 6).unwrap_or(14);
            let p2 = cell_i64(r, 7).unwrap_or(30);
            let p3 = cell_i64(r, 8).unwrap_or(90);
            let forb = parse_json_cell(r, 9);
            let updated_by = cell_str(r, 10);
            let updated_at = cell_str(r, 11);
            let policy = PrGatePolicy {
                mode: if mode.is_empty() {
                    String::from("shadow")
                } else {
                    mode.clone()
                },
                block_on_p0: b_p0,
                block_on_kev: b_kev,
                block_on_active_secret: b_sec,
                block_on_forbidden_license: b_lic,
            };
            let json_val = json!({
                "policy_id": "default",
                "pr_gate_mode": policy.mode,
                "block_on_p0": b_p0,
                "block_on_kev": b_kev,
                "block_on_active_secret": b_sec,
                "block_on_forbidden_license": b_lic,
                "sla_p0_days": p0,
                "sla_p1_days": p1,
                "sla_p2_days": p2,
                "sla_p3_days": p3,
                "forbidden_licenses": forb,
                "updated_by": updated_by,
                "updated_at": updated_at
            });
            crate::repos::remediation_deadline::remember(&json_val);
            return (policy, json_val);
        }
    }
    let fallback = PrGatePolicy {
        mode: String::from("shadow"),
        block_on_p0: true,
        block_on_kev: true,
        block_on_active_secret: true,
        block_on_forbidden_license: true,
    };
    let json_val = json!({
        "policy_id": "default",
        "pr_gate_mode": "shadow",
        "block_on_p0": true,
        "block_on_kev": true,
        "block_on_active_secret": true,
        "block_on_forbidden_license": true,
        "sla_p0_days": 3,
        "sla_p1_days": 14,
        "sla_p2_days": 30,
        "sla_p3_days": 90,
        "forbidden_licenses": default_forbidden_licenses(),
        "updated_by": "default",
        "updated_at": ""
    });
    crate::repos::remediation_deadline::remember(&json_val);
    (fallback, json_val)
}

/// Registers or updates a repository in `code_security_repository`.
pub async fn register_repository(
    db: &DbHandle,
    req: &RegisterRepoRequest,
) -> Result<Value, String> {
    let repo_id = req.repo_id.trim();
    if !is_safe_identifier(repo_id) {
        return Err(String::from("invalid_repo_id"));
    }
    let display_name = req
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(repo_id);
    if display_name.chars().count() > 200 || display_name.chars().any(char::is_control) {
        return Err(String::from("invalid_display_name"));
    }
    let scm = req
        .scm_provider
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "github" | "gitlab" | "azure_devops" | "local"))
        .unwrap_or_else(|| String::from("local"));
    let remote_url = validate_remote_url(req.remote_url.as_deref().unwrap_or(""))?;
    let local_path = sanitize_local_repo_path(req.local_path.as_deref().unwrap_or(""))?;
    let branch = req
        .default_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("main");
    if !is_safe_git_ref(branch) {
        return Err(String::from("invalid_git_ref"));
    }
    let exposure = req
        .exposure_tier
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "internet_exposed" | "waf_protected" | "internal" | "not_deployed"
            )
        })
        .unwrap_or_else(|| String::from("internal"));
    let codeowners = req.codeowners.as_deref().unwrap_or("").trim();
    if codeowners.chars().count() > 200 || codeowners.chars().any(char::is_control) {
        return Err(String::from("invalid_codeowners"));
    }
    let cron = req
        .schedule_cron
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("0 20 * * *");
    if cron.chars().count() > 64 || !is_schedule(cron) {
        return Err(String::from("invalid_schedule_cron"));
    }

    let sql = format!(
        "INSERT INTO code_security_repository \
         (repo_id, display_name, scm_provider, remote_url, local_path, default_branch, \
          exposure_tier, codeowners, schedule_cron, enabled, updated_at) \
         VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, TRUE, NOW()) \
         ON CONFLICT (repo_id) DO UPDATE SET \
           display_name = EXCLUDED.display_name, \
           scm_provider = EXCLUDED.scm_provider, \
           remote_url = EXCLUDED.remote_url, \
           local_path = EXCLUDED.local_path, \
           default_branch = EXCLUDED.default_branch, \
           exposure_tier = EXCLUDED.exposure_tier, \
           codeowners = EXCLUDED.codeowners, \
           schedule_cron = EXCLUDED.schedule_cron, \
           updated_at = NOW();",
        pg_quote_literal(repo_id),
        pg_quote_literal(display_name),
        pg_quote_literal(&scm),
        pg_quote_literal(&remote_url),
        pg_quote_literal(&local_path),
        pg_quote_literal(branch),
        pg_quote_literal(&exposure),
        pg_quote_literal(codeowners),
        pg_quote_literal(cron),
    );
    db.execute_code_security_dml(&sql).await?;
    Ok(json!({
        "registered": true,
        "repo_id": repo_id,
        "display_name": display_name,
        "scm_provider": scm,
        "local_path": local_path,
        "default_branch": branch,
        "exposure_tier": exposure
    }))
}

/// Lists registered repositories (plus auto-discovered historical `state_kv` repos so nothing is lost).
pub async fn list_repositories(db: &DbHandle) -> Vec<Value> {
    let sql = "SELECT repo_id, display_name, scm_provider, remote_url, local_path, \
                      default_branch, exposure_tier, codeowners, schedule_cron, enabled, \
                      COALESCE(last_scan_run_id, ''), last_commit_sha, \
                      COALESCE(to_char(last_scanned_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
               FROM code_security_repository ORDER BY updated_at DESC LIMIT 100";
    let mut repos: Vec<Value> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    if let Ok(res) = db.query_single_readonly(sql).await {
        for r in &res.rows {
            let rid = cell_str(r, 0);
            seen.insert(rid.clone());
            repos.push(json!({
                "repo_id": rid,
                "display_name": cell_str(r, 1),
                "scm_provider": cell_str(r, 2),
                "remote_url": cell_str(r, 3),
                "local_path": cell_str(r, 4),
                "default_branch": cell_str(r, 5),
                "exposure_tier": cell_str(r, 6),
                "codeowners": cell_str(r, 7),
                "schedule_cron": cell_str(r, 8),
                "next_scan_at": next_scan_at(&cell_str(r, 8), cell_str(r, 9) != "f", &cell_str(r, 4)),
                "enabled": cell_str(r, 9) != "f",
                "last_scan_run_id": cell_str(r, 10),
                "last_commit_sha": cell_str(r, 11),
                "last_scanned_at": cell_str(r, 12),
                "source": "registered"
            }));
        }
    }

    // Include observed historical state_kv repos so operators see them transparently.
    let kv_sql =
        "SELECT key, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%' \
                  AND key NOT LIKE '%:artifacts%' ORDER BY updated_at DESC LIMIT 20";
    if let Ok(kv) = db.query_single_readonly(kv_sql).await {
        for r in &kv.rows {
            let key = cell_str(r, 0);
            let mut parts = key.split(':');
            let repo_name = parts.nth(2).unwrap_or("").to_string();
            let sha = parts.next().unwrap_or("").to_string();
            if !repo_name.is_empty() && seen.insert(repo_name.clone()) {
                repos.push(json!({
                    "repo_id": repo_name,
                    "display_name": repo_name,
                    "scm_provider": "github",
                    "remote_url": "",
                    "local_path": "",
                    "default_branch": "main",
                    "exposure_tier": "internet_exposed",
                    "codeowners": "",
                    // A report from outside has no source here, so nothing scans it again.
                    "schedule_cron": "",
                    "enabled": true,
                    "last_scan_run_id": format!("kv-{}", &sha.chars().take(8).collect::<String>()),
                    "last_commit_sha": sha,
                    "last_scanned_at": cell_str(r, 1),
                    "source": "observed_snapshot"
                }));
            }
        }
    }
    repos
}
