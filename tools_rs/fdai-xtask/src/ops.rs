// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use ring::digest::{digest, SHA256};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_MANIFEST_REL: &str = "security/integrity/manifest.json";
const SURFACE_LIST_REL: &str = "scripts/lib/framework-surface.txt";

fn sha256_bytes(bytes: &[u8]) -> String {
    let d = digest(&SHA256, bytes);
    let mut out = String::with_capacity(64);
    for b in d.as_ref() {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    Ok(sha256_bytes(&bytes))
}

fn worker_thread_count(work_items: usize) -> usize {
    if work_items < 32 {
        return 1;
    }
    let cpus = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4);
    cpus.clamp(1, 16).min(work_items)
}

fn hash_worktree_files_parallel(
    workspace_root: &Path,
    rels: &[String],
) -> Result<BTreeMap<String, String>, String> {
    let threads = worker_thread_count(rels.len());
    if threads <= 1 {
        let mut out = BTreeMap::new();
        for rel in rels {
            let full = workspace_root.join(rel);
            if !full.is_file() {
                return Err(format!("tracked framework-surface file missing on disk: {rel}"));
            }
            out.insert(rel.clone(), sha256_file(&full)?);
        }
        return Ok(out);
    }

    let chunk_size = rels.len().div_ceil(threads);
    let partial: Result<Vec<Vec<(String, String)>>, String> = std::thread::scope(|s| {
        let handles: Vec<_> = rels
            .chunks(chunk_size)
            .map(|chunk| {
                s.spawn(move || -> Result<Vec<(String, String)>, String> {
                    let mut local = Vec::with_capacity(chunk.len());
                    for rel in chunk {
                        let full = workspace_root.join(rel);
                        if !full.is_file() {
                            return Err(format!(
                                "tracked framework-surface file missing on disk: {rel}"
                            ));
                        }
                        local.push((rel.clone(), sha256_file(&full)?));
                    }
                    Ok(local)
                })
            })
            .collect();

        let mut collected = Vec::with_capacity(handles.len());
        for handle in handles {
            let res = handle
                .join()
                .map_err(|_| String::from("integrity-manifest worker thread panicked"))??;
            collected.push(res);
        }
        Ok(collected)
    });

    let mut out = BTreeMap::new();
    for group in partial? {
        for (rel, digest_hex) in group {
            out.insert(rel, digest_hex);
        }
    }
    Ok(out)
}

fn sha256_git_index(workspace_root: &Path, rel: &str) -> Result<String, String> {
    let spec = format!(":{rel}");
    let out = Command::new("git")
        .args(["show", &spec])
        .current_dir(workspace_root)
        .output()
        .map_err(|e| format!("git show {spec} failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("git show {spec} exited non-zero"));
    }
    Ok(sha256_bytes(&out.stdout))
}

fn hash_git_index_batch(
    workspace_root: &Path,
    rels: &[String],
) -> Result<BTreeMap<String, String>, String> {
    let mut batch_rels = Vec::with_capacity(rels.len());
    let mut fallback_rels = Vec::new();
    for rel in rels {
        if rel.contains('\n') || rel.contains('\r') {
            fallback_rels.push(rel.clone());
        } else {
            batch_rels.push(rel.as_str());
        }
    }

    let mut out = BTreeMap::new();
    for rel in fallback_rels {
        let digest_hex = sha256_git_index(workspace_root, &rel)?;
        out.insert(rel, digest_hex);
    }
    if batch_rels.is_empty() {
        return Ok(out);
    }

    let mut child = Command::new("git")
        .args(["cat-file", "--batch"])
        .current_dir(workspace_root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn git cat-file --batch failed: {e}"))?;

    let mut child_stdin = child
        .stdin
        .take()
        .ok_or_else(|| String::from("git cat-file --batch missing stdin pipe"))?;
    let child_stdout = child
        .stdout
        .take()
        .ok_or_else(|| String::from("git cat-file --batch missing stdout pipe"))?;

    let batch_slice: &[&str] = &batch_rels;
    let batch_result: Result<Vec<(String, String)>, String> = std::thread::scope(|s| {
        let writer = s.spawn(move || -> Result<(), String> {
            let mut buf = String::with_capacity(16 * 1024);
            for rel in batch_slice {
                buf.push(':');
                buf.push_str(rel);
                buf.push('\n');
                if buf.len() >= 16 * 1024 {
                    child_stdin
                        .write_all(buf.as_bytes())
                        .map_err(|e| format!("write git cat-file stdin failed: {e}"))?;
                    buf.clear();
                }
            }
            if !buf.is_empty() {
                child_stdin
                    .write_all(buf.as_bytes())
                    .map_err(|e| format!("write git cat-file stdin failed: {e}"))?;
            }
            child_stdin
                .flush()
                .map_err(|e| format!("flush git cat-file stdin failed: {e}"))?;
            drop(child_stdin);
            Ok(())
        });

        let mut reader = BufReader::with_capacity(128 * 1024, child_stdout);
        let mut header = String::new();
        let mut content_buf = Vec::new();
        let mut trailing_nl = [0_u8; 1];
        let mut results = Vec::with_capacity(batch_slice.len());

        for rel in batch_slice {
            header.clear();
            let n = reader
                .read_line(&mut header)
                .map_err(|e| format!("read git cat-file header for {rel} failed: {e}"))?;
            if n == 0 {
                return Err(format!("unexpected EOF from git cat-file --batch for {rel}"));
            }
            let trimmed = header.trim_end_matches(['\r', '\n']);
            if trimmed.ends_with(" missing") {
                return Err(format!("git index object missing for :{rel}"));
            }
            let mut parts = trimmed.split_whitespace();
            let (_oid, _obj_type, size_str) = (parts.next(), parts.next(), parts.next());
            let size: usize = size_str
                .ok_or_else(|| format!("malformed git cat-file header for {rel}: {trimmed}"))?
                .parse()
                .map_err(|e| format!("invalid git cat-file size for {rel}: {e}"))?;
            content_buf.resize(size, 0);
            reader
                .read_exact(&mut content_buf)
                .map_err(|e| format!("read git cat-file body for {rel} failed: {e}"))?;
            reader
                .read_exact(&mut trailing_nl)
                .map_err(|e| format!("read git cat-file newline for {rel} failed: {e}"))?;
            results.push(((*rel).to_string(), sha256_bytes(&content_buf)));
        }

        writer
            .join()
            .map_err(|_| String::from("git cat-file writer thread panicked"))??;
        Ok(results)
    });

    let status = child
        .wait()
        .map_err(|e| format!("wait git cat-file --batch failed: {e}"))?;
    let pairs = batch_result?;
    if !status.success() {
        return Err(format!("git cat-file --batch exited with status {status}"));
    }
    for (rel, digest_hex) in pairs {
        out.insert(rel, digest_hex);
    }
    Ok(out)
}

fn utc_now_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    // Howard Hinnant civil-from-days algorithm (UTC)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

fn load_surface_entries(workspace_root: &Path) -> Result<Vec<String>, String> {
    let surface_path = workspace_root.join(SURFACE_LIST_REL);
    let raw = fs::read_to_string(&surface_path)
        .map_err(|e| format!("missing {SURFACE_LIST_REL}: {e}"))?;
    let mut entries = Vec::new();
    for line in raw.lines() {
        let stripped = line.split('#').next().unwrap_or("").trim();
        if !stripped.is_empty() {
            entries.push(stripped.to_string());
        }
    }
    if entries.is_empty() {
        return Err(format!("{SURFACE_LIST_REL} is empty"));
    }
    Ok(entries)
}

fn matches_surface(rel: &str, entries: &[String]) -> bool {
    entries.iter().any(|entry| {
        if entry.ends_with('/') {
            rel.starts_with(entry.as_str())
        } else {
            rel == entry.as_str()
        }
    })
}

pub(crate) fn list_git_tracked_files(workspace_root: &Path) -> Result<Vec<String>, String> {
    let out = Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(workspace_root)
        .output()
        .map_err(|e| format!("git ls-files failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git ls-files exited non-zero: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let files = out
        .stdout
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    Ok(files)
}

fn collect_disk_sql_files(base: &Path, dir: &Path, out: &mut BTreeSet<String>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if ft.is_dir() {
            collect_disk_sql_files(base, &p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("sql") {
            if let Ok(rel) = p.strip_prefix(base) {
                out.insert(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

pub fn check_migrations_integrity(workspace_root: &Path) -> Result<usize, String> {
    let mig_root = workspace_root.join("migrations");
    let order_path = mig_root.join("0000_execution_order.json");
    let raw = fs::read_to_string(&order_path)
        .map_err(|e| format!("missing migrations/0000_execution_order.json: {e}"))?;
    let parsed: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("invalid migrations/0000_execution_order.json: {e}"))?;
    let files = parsed
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("migrations/0000_execution_order.json missing files array"))?;
    if files.is_empty() {
        return Err(String::from("migrations/0000_execution_order.json has 0 files"));
    }

    let mut order_set: BTreeSet<String> = BTreeSet::new();
    let mut verified = 0_usize;
    for item in files {
        let rel = item
            .as_str()
            .ok_or_else(|| String::from("non-string migration file entry"))?;
        if rel.contains("..") || rel.starts_with('/') {
            return Err(format!("invalid migration path: {rel}"));
        }
        let full = mig_root.join(rel);
        let sql = fs::read_to_string(&full)
            .map_err(|e| format!("missing migration {}: {e}", full.display()))?;
        if sql.trim().is_empty() {
            return Err(format!("empty SQL migration: {rel}"));
        }
        if sql.contains("VALUES (:name,") || sql.contains("VALUES (:digest,") {
            return Err(format!("unresolved SQL bind placeholder in {rel}"));
        }
        order_set.insert(rel.to_string());
        verified += 1;
    }

    // Symmetric parity check: disk .sql files == execution_order.json == 0000_migration_manifest.json
    let mut disk_sql_files: BTreeSet<String> = BTreeSet::new();
    collect_disk_sql_files(&mig_root, &mig_root, &mut disk_sql_files);
    if disk_sql_files != order_set {
        let missing: Vec<&String> = order_set.difference(&disk_sql_files).collect();
        let orphaned: Vec<&String> = disk_sql_files.difference(&order_set).collect();
        return Err(format!(
            "SQL migration set mismatch: missing_on_disk={missing:?}, orphaned_on_disk={orphaned:?}"
        ));
    }
    let manifest_raw = fs::read_to_string(mig_root.join("0000_migration_manifest.json"))
        .map_err(|e| format!("missing migrations/0000_migration_manifest.json: {e}"))?;
    let manifest_val: Value = serde_json::from_str(&manifest_raw)
        .map_err(|e| format!("invalid 0000_migration_manifest.json: {e}"))?;
    let man_total = manifest_val
        .get("total_sql_files")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    if man_total != verified {
        return Err(format!(
            "0000_migration_manifest.json total_sql_files ({man_total}) != execution_order ({verified})"
        ));
    }
    Ok(verified)
}

pub fn validate_manifest_shape(manifest: &Value) -> Result<(), String> {
    let obj = manifest
        .as_object()
        .ok_or_else(|| String::from("manifest root is not a JSON object"))?;
    for req in ["version", "algorithm", "file_count", "files", "generated_at", "surface"] {
        if !obj.contains_key(req) {
            return Err(format!("manifest missing required field '{req}'"));
        }
    }
    if obj.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(String::from("manifest version must be 1"));
    }
    if obj.get("algorithm").and_then(Value::as_str) != Some("sha256") {
        return Err(String::from("manifest algorithm must be sha256"));
    }
    let surface = obj
        .get("surface")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("manifest surface must be an array"))?;
    let surface_strs: Vec<String> = surface
        .iter()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    if surface_strs.is_empty() || surface_strs.len() != surface.len() {
        return Err(String::from("manifest surface contains empty or non-string entries"));
    }
    let files = obj
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| String::from("manifest files must be an object"))?;
    let declared_count = obj.get("file_count").and_then(Value::as_u64).unwrap_or(0) as usize;
    if files.is_empty() || files.len() != declared_count {
        return Err(format!(
            "manifest file_count ({declared_count}) != files.len() ({})",
            files.len()
        ));
    }
    for (rel, digest_v) in files {
        let digest = digest_v
            .as_str()
            .ok_or_else(|| format!("non-string digest for {rel}"))?;
        let valid_hex = digest.len() == 64 && digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !valid_hex || !matches_surface(rel, &surface_strs) {
            return Err(format!("invalid digest or out-of-surface path in manifest: {rel}"));
        }
    }
    Ok(())
}

pub fn run_integrity_manifest(
    workspace_root: &Path,
    check_only: bool,
    out_rel: Option<&str>,
    source: &str,
) -> Result<usize, String> {
    if source != "worktree" && source != "index" {
        return Err(format!(
            "invalid --source '{source}': expected 'worktree' or 'index'"
        ));
    }
    let entries = load_surface_entries(workspace_root)?;
    let tracked = list_git_tracked_files(workspace_root)?;
    let matched: Vec<String> = tracked
        .into_iter()
        .filter(|rel| matches_surface(rel, &entries))
        .collect();
    let files_map: BTreeMap<String, String> = if source == "index" {
        hash_git_index_batch(workspace_root, &matched)?
    } else {
        hash_worktree_files_parallel(workspace_root, &matched)?
    };
    if files_map.is_empty() {
        return Err(String::from(
            "no tracked files matched framework-surface.txt; refusing empty manifest",
        ));
    }

    let target_rel = out_rel.unwrap_or(DEFAULT_MANIFEST_REL);
    let target_path = workspace_root.join(target_rel);

    if check_only {
        let existing_raw = fs::read_to_string(&target_path)
            .map_err(|e| format!("cannot read {target_rel}: {e}"))?;
        let existing: Value = serde_json::from_str(&existing_raw)
            .map_err(|e| format!("invalid JSON in {target_rel}: {e}"))?;
        validate_manifest_shape(&existing)?;
        let existing_files = existing
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| format!("{target_rel} missing files object"))?;
        if existing_files.len() != files_map.len() {
            return Err(format!(
                "integrity manifest stale: expected {} files, manifest has {}",
                files_map.len(),
                existing_files.len()
            ));
        }
        for (k, v) in &files_map {
            if existing_files.get(k).and_then(Value::as_str) != Some(v.as_str()) {
                return Err(format!("integrity manifest hash mismatch for {k}"));
            }
        }
        return Ok(files_map.len());
    }

    let mut json_files = Map::new();
    for (k, v) in &files_map {
        json_files.insert(k.clone(), Value::String(v.clone()));
    }
    let surface_arr: Vec<Value> = entries.into_iter().map(Value::String).collect();
    let mut doc = Map::new();
    doc.insert(String::from("algorithm"), Value::String(String::from("sha256")));
    doc.insert(String::from("file_count"), Value::from(files_map.len() as u64));
    doc.insert(String::from("files"), Value::Object(json_files));
    doc.insert(String::from("generated_at"), Value::String(utc_now_iso8601()));
    doc.insert(String::from("surface"), Value::Array(surface_arr));
    doc.insert(String::from("version"), Value::from(1_u64));
    let rendered = serde_json::to_string_pretty(&Value::Object(doc))
        .map_err(|e| format!("serialize manifest: {e}"))?;
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    fs::write(&target_path, format!("{rendered}\n"))
        .map_err(|e| format!("write {}: {e}", target_path.display()))?;
    Ok(files_map.len())
}

pub fn check_repo_hygiene(workspace_root: &Path) -> Result<usize, String> {
    let mut scanned = 0_usize;
    let roots: Vec<PathBuf> = [
        "crates",
        "services_rs",
        "lifecycle_rs",
        "extensions_rs",
        "benchmarks_rs",
        "tools_rs",
        "console_rs",
        "deploy_rs",
    ]
    .iter()
    .map(|r| workspace_root.join(r))
    .filter(|p| p.is_dir())
    .collect();

    fn walk_hygiene(dir: &Path, scanned: &mut usize) -> Result<(), String> {
        let Ok(rd) = fs::read_dir(dir) else { return Ok(()) };
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let p = entry.path();
            let nm = entry.file_name();
            let ns = nm.to_string_lossy();
            if ft.is_dir() {
                if !matches!(ns.as_ref(), "target" | "node_modules" | "dist" | ".git") {
                    walk_hygiene(&p, scanned)?;
                }
                continue;
            }
            if matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("rs" | "toml" | "sh" | "yaml" | "yml")
            ) {
                if let Ok(raw) = fs::read_to_string(&p) {
                    // Reject smart/curly quotes in Rust source & config manifests
                    if matches!(p.extension().and_then(|e| e.to_str()), Some("toml" | "sh"))
                        && (raw.contains('\u{201c}')
                            || raw.contains('\u{201d}')
                            || raw.contains('\u{2018}')
                            || raw.contains('\u{2019}'))
                    {
                        return Err(format!("Curly punctuation detected in {}", p.display()));
                    }
                    *scanned += 1;
                }
            }
        }
        Ok(())
    }

    for r in roots {
        walk_hygiene(&r, &mut scanned)?;
    }
    Ok(scanned)
}

pub fn check_staged_zero_python(workspace_root: &Path) -> Result<usize, String> {
    let out = Command::new("git")
        .args(["diff", "--cached", "--name-only", "--diff-filter=A"])
        .current_dir(workspace_root)
        .output()
        .map_err(|e| format!("git diff --cached failed: {e}"))?;
    if !out.status.success() {
        return Err(String::from("git diff --cached returned non-zero"));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut checked = 0_usize;
    for rel in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
        checked += 1;
        let is_py = rel.ends_with(".py")
            || rel == "pyproject.toml"
            || rel.ends_with("/pyproject.toml")
            || rel == "uv.lock"
            || rel.ends_with("/uv.lock")
            || rel == "Pipfile"
            || rel.ends_with("/Pipfile")
            || rel.ends_with("requirements.txt");
        if is_py {
            return Err(format!(
                "BLOCKED [Zero-Python Gate]: adding Python file/manifest outside _archive is prohibited: {rel}"
            ));
        }
    }
    Ok(checked)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceCrateInfo {
    pub name: String,
    pub rel_dir: String,
    pub internal_deps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AffectedScope {
    All,
    None,
    Crates(Vec<String>),
}

fn is_derived_integrity_manifest(path: &str) -> bool {
    matches!(
        path,
        "security/integrity/manifest.json" | "security/integrity/manifest.json.sig"
    )
}

fn is_global_ci_path(path: &str) -> bool {
    matches!(
        path,
        "Cargo.toml"
            | "Cargo.lock"
            | "deny.toml"
            | "rust_cutover_manifest.json"
            | "rust-toolchain"
            | "rust-toolchain.toml"
            | ".github/workflows/ci.yml"
    ) || path.starts_with(".cargo/")
        || path.starts_with(".github/actions/setup-rust-ci/")
        || path.starts_with("config/")
        || path.starts_with("migrations/")
        || path.starts_with("policies/")
        || path.starts_with("rule-catalog/")
        || path.starts_with("provider-schema-catalog/")
        || (path.starts_with("security/") && !is_derived_integrity_manifest(path))
}

/// Non-crate repository paths that a workspace crate embeds (`include_str!`/`include_bytes!`)
/// or reads from its tests. A change under one of these paths must re-run the owning crate's
/// tests (and its transitive reverse dependents) even though the file lives outside the crate
/// directory. Entries ending in `/` are prefixes; `*` matches any run of non-`/` characters.
const EXTERNAL_CRATE_INPUTS: &[(&str, &[&str])] = &[
    // fdai-hub embeds the Azure bootstrap/update scripts via include_str! and its resume and
    // diagnostics tests read the sibling scripts from disk.
    ("scripts/deployment/azure/", &["fdai-hub", "fdai-deployment-cli"]),
    // Hub bootstrap validation references the AKS manifests; console E2E reads its own manifests.
    ("deploy_rs/k8s-*.yaml", &["fdai-hub"]),
    ("deploy_rs/k8s-console-v1-deployment.yaml", &["fdai-console-v1"]),
    ("deploy_rs/k8s-easm-visual-probe-kata.yaml", &["fdai-console-v1"]),
    ("deploy_rs/easm-visual-probe-egress-check.sh", &["fdai-console-v1"]),
];

/// Sources of other crates that a crate's own tests read: path prefixes, file suffix, crate.
/// Only the tests of that crate run again, because nothing in the crate itself changed.
const SOURCES_READ_BY_TESTS: &[(&[&str], &str, &str)] = &[
    // The settings registry test looks for environment variables that nobody registered.
    (
        &["console_rs/src/", "services_rs/", "crates/", "tools/fdai-code-analyzer/"],
        ".rs",
        "fdai-contracts",
    ),
    // The panel list of the Release Hub must match the Console.
    (
        &["console_rs/src/domains/", "console_rs/assets/js/", "console_rs/templates/"],
        "",
        "fdai-release-hub",
    ),
];

fn external_input_matches(pattern: &str, path: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix('/') {
        return path.starts_with(prefix) && path.as_bytes().get(prefix.len()) == Some(&b'/');
    }
    match pattern.split_once('*') {
        Some((head, tail)) => {
            path.len() >= head.len() + tail.len()
                && path.starts_with(head)
                && path.ends_with(tail)
                && !path[head.len()..path.len() - tail.len()].contains('/')
        }
        None => path == pattern,
    }
}

fn external_input_owners(path: &str) -> impl Iterator<Item = &'static str> + '_ {
    EXTERNAL_CRATE_INPUTS
        .iter()
        .filter(move |(pattern, _)| external_input_matches(pattern, path))
        .flat_map(|(_, owners)| owners.iter().copied())
}

pub fn resolve_affected_crates(
    crates: &[WorkspaceCrateInfo],
    changed_paths: &[String],
) -> AffectedScope {
    if changed_paths.is_empty() {
        return AffectedScope::None;
    }

    let mut sorted_crates: Vec<&WorkspaceCrateInfo> = crates.iter().collect();
    sorted_crates.sort_by(|a, b| {
        b.rel_dir
            .len()
            .cmp(&a.rel_dir.len())
            .then_with(|| a.name.cmp(&b.name))
    });

    let mut direct_only: BTreeSet<String> = BTreeSet::new();
    let mut transitive_roots: BTreeSet<String> = BTreeSet::new();
    for raw in changed_paths {
        let p = raw.trim().replace('\\', "/");
        if p.is_empty() {
            continue;
        }
        if is_global_ci_path(&p) {
            return AffectedScope::All;
        }
        for owner in external_input_owners(&p) {
            if crates.iter().any(|c| c.name == owner) {
                transitive_roots.insert(String::from(owner));
            }
        }
        for (prefixes, suffix, reader) in SOURCES_READ_BY_TESTS {
            if p.ends_with(suffix)
                && prefixes.iter().any(|prefix| p.starts_with(prefix))
                && crates.iter().any(|c| c.name == *reader)
            {
                direct_only.insert(String::from(*reader));
            }
        }
        for c in &sorted_crates {
            if c.rel_dir.is_empty() {
                continue;
            }
            if p == c.rel_dir {
                transitive_roots.insert(c.name.clone());
                break;
            }
            if p.starts_with(c.rel_dir.as_str())
                && p.as_bytes().get(c.rel_dir.len()) == Some(&b'/')
            {
                let sub = &p[c.rel_dir.len() + 1..];
                if sub == "tests" || sub.starts_with("tests/") {
                    direct_only.insert(c.name.clone());
                } else {
                    transitive_roots.insert(c.name.clone());
                }
                break;
            }
        }
    }

    if direct_only.is_empty() && transitive_roots.is_empty() {
        return AffectedScope::None;
    }

    let mut rev_deps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in crates {
        for dep in &c.internal_deps {
            rev_deps.entry(dep.clone()).or_default().push(c.name.clone());
        }
    }

    let mut visited: BTreeSet<String> = direct_only;
    let mut queue: std::collections::VecDeque<String> = transitive_roots.iter().cloned().collect();
    for root_crate in transitive_roots {
        visited.insert(root_crate);
    }
    while let Some(cur) = queue.pop_front() {
        if let Some(dependents) = rev_deps.get(&cur) {
            for dependent in dependents {
                if visited.insert(dependent.clone()) {
                    queue.push_back(dependent.clone());
                }
            }
        }
    }

    AffectedScope::Crates(visited.into_iter().collect())
}

fn load_workspace_crate_graph(workspace_root: &Path) -> Result<Vec<WorkspaceCrateInfo>, String> {
    let out = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(workspace_root)
        .output()
        .map_err(|e| format!("cargo metadata failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo metadata exited non-zero: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let parsed: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("invalid cargo metadata json: {e}"))?;
    let ws_root_str = parsed
        .get("workspace_root")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("cargo metadata missing workspace_root"))?;
    let ws_root_norm = ws_root_str.replace('\\', "/");
    let ws_root_prefix = format!("{}/", ws_root_norm.trim_end_matches('/'));
    let packages = parsed
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("cargo metadata missing packages"))?;

    let member_names: BTreeSet<String> = packages
        .iter()
        .filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from))
        .collect();

    let mut result = Vec::with_capacity(packages.len());
    for pkg in packages {
        let Some(name) = pkg.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(manifest_path) = pkg.get("manifest_path").and_then(Value::as_str) else {
            continue;
        };
        let manifest_norm = manifest_path.replace('\\', "/");
        let dir_norm = manifest_norm
            .rsplit_once('/')
            .map_or("", |(dir, _)| dir);
        let rel_dir = dir_norm
            .strip_prefix(ws_root_prefix.as_str())
            .unwrap_or("")
            .to_string();

        let mut internal_deps = Vec::new();
        if let Some(deps) = pkg.get("dependencies").and_then(Value::as_array) {
            for dep in deps {
                let has_path = dep.get("path").and_then(Value::as_str).is_some();
                if let Some(dep_name) = dep.get("name").and_then(Value::as_str) {
                    if has_path && member_names.contains(dep_name) {
                        internal_deps.push(dep_name.to_string());
                    }
                }
            }
        }
        result.push(WorkspaceCrateInfo {
            name: name.to_string(),
            rel_dir,
            internal_deps,
        });
    }
    Ok(result)
}

pub fn run_affected_crates(workspace_root: &Path, base_ref: &str) -> Result<AffectedScope, String> {
    run_affected_crates_range(workspace_root, base_ref, "HEAD")
}

pub fn run_affected_crates_range(
    workspace_root: &Path,
    base_ref: &str,
    head_ref: &str,
) -> Result<AffectedScope, String> {
    for r in [base_ref, head_ref] {
        let verify = Command::new("git")
            .args(["rev-parse", "--verify", "--quiet", "--end-of-options", r])
            .current_dir(workspace_root)
            .output();
        let Ok(verify_out) = verify else {
            return Ok(AffectedScope::All);
        };
        if !verify_out.status.success() {
            return Ok(AffectedScope::All);
        }
    }

    let diff = Command::new("git")
        .args(["diff", "--name-only", "--end-of-options", base_ref, head_ref, "--"])
        .current_dir(workspace_root)
        .output()
        .map_err(|e| format!("git diff failed: {e}"))?;
    if !diff.status.success() {
        return Ok(AffectedScope::All);
    }
    let changed_paths: Vec<String> = String::from_utf8_lossy(&diff.stdout)
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let crates = load_workspace_crate_graph(workspace_root)?;
    Ok(resolve_affected_crates(&crates, &changed_paths))
}

fn is_cargo_tracked_source(rel: &str) -> bool {
    rel == "Cargo.toml"
        || rel == "Cargo.lock"
        || rel.ends_with(".rs")
        || rel.ends_with(".toml")
        || rel.ends_with(".html")
        || rel.ends_with(".js")
        || rel.ends_with(".css")
        || rel.ends_with(".svg")
        || rel.ends_with(".json")
        || rel.ends_with(".sql")
        || rel.ends_with(".yaml")
        || rel.ends_with(".yml")
}

pub fn save_source_mtimes(workspace_root: &Path, manifest_path: &Path) -> Result<usize, String> {
    let tracked: Vec<String> = list_git_tracked_files(workspace_root)?
        .into_iter()
        .filter(|rel| is_cargo_tracked_source(rel))
        .collect();
    let threads = worker_thread_count(tracked.len());
    let lines: Vec<String> = if threads <= 1 {
        let mut out = Vec::with_capacity(tracked.len());
        for rel in &tracked {
            if let Some(line) = format_mtime_line(workspace_root, rel) {
                out.push(line);
            }
        }
        out
    } else {
        let chunk_size = tracked.len().div_ceil(threads);
        std::thread::scope(|s| {
            let handles: Vec<_> = tracked
                .chunks(chunk_size)
                .map(|chunk| {
                    s.spawn(move || {
                        let mut local = Vec::with_capacity(chunk.len());
                        for rel in chunk {
                            if let Some(line) = format_mtime_line(workspace_root, rel) {
                                local.push(line);
                            }
                        }
                        local
                    })
                })
                .collect();
            let mut out = Vec::with_capacity(tracked.len());
            for handle in handles {
                if let Ok(group) = handle.join() {
                    out.extend(group);
                }
            }
            out
        })
    };
    if let Some(parent) = manifest_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
    }
    let body = if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    };
    fs::write(manifest_path, body)
        .map_err(|e| format!("write {}: {e}", manifest_path.display()))?;
    Ok(lines.len())
}

fn format_mtime_line(workspace_root: &Path, rel: &str) -> Option<String> {
    let abs = workspace_root.join(rel);
    let meta = fs::symlink_metadata(&abs).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let mtime = meta.modified().ok()?;
    let dur = mtime.duration_since(UNIX_EPOCH).ok()?;
    let bytes = fs::read(&abs).ok()?;
    let digest = sha256_bytes(&bytes);
    Some(format!(
        "{}\t{}\t{}\t{}",
        dur.as_secs(),
        dur.subsec_nanos(),
        digest,
        rel
    ))
}

pub fn restore_source_mtimes(
    workspace_root: &Path,
    manifest_path: &Path,
) -> Result<(usize, usize), String> {
    if !manifest_path.is_file() {
        return Ok((0, 0));
    }
    let raw = fs::read_to_string(manifest_path)
        .map_err(|e| format!("read {}: {e}", manifest_path.display()))?;
    let entries: Vec<(u64, u32, &str, &str)> = raw
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\t');
            let (Some(secs_s), Some(nanos_s), Some(expected_sha), Some(rel)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return None;
            };
            let (Ok(secs), Ok(nanos)) = (secs_s.parse::<u64>(), nanos_s.parse::<u32>()) else {
                return None;
            };
            Some((secs, nanos, expected_sha, rel))
        })
        .collect();

    let restore_one = |&(secs, nanos, expected_sha, rel): &(u64, u32, &str, &str)| -> (usize, usize) {
        let abs = workspace_root.join(rel);
        let Ok(meta) = fs::symlink_metadata(&abs) else {
            return (0, 1);
        };
        if !meta.file_type().is_file() {
            return (0, 1);
        }
        let Ok(bytes) = fs::read(&abs) else {
            return (0, 1);
        };
        if sha256_bytes(&bytes) != expected_sha {
            return (0, 1);
        }
        let target_time = UNIX_EPOCH + std::time::Duration::new(secs, nanos);
        if let Ok(file) = fs::File::options().write(true).open(&abs) {
            if file.set_modified(target_time).is_ok() {
                return (1, 0);
            }
        }
        (0, 0)
    };

    let threads = worker_thread_count(entries.len());
    if threads <= 1 {
        let mut restored = 0_usize;
        let mut changed = 0_usize;
        for entry in &entries {
            let (r, c) = restore_one(entry);
            restored += r;
            changed += c;
        }
        return Ok((restored, changed));
    }

    let chunk_size = entries.len().div_ceil(threads);
    let (restored, changed) = std::thread::scope(|s| {
        let handles: Vec<_> = entries
            .chunks(chunk_size)
            .map(|chunk| {
                s.spawn(move || {
                    let mut r_sum = 0_usize;
                    let mut c_sum = 0_usize;
                    for entry in chunk {
                        let (r, c) = restore_one(entry);
                        r_sum += r;
                        c_sum += c;
                    }
                    (r_sum, c_sum)
                })
            })
            .collect();
        let mut total_r = 0_usize;
        let mut total_c = 0_usize;
        for handle in handles {
            if let Ok((r, c)) = handle.join() {
                total_r += r;
                total_c += c;
            }
        }
        (total_r, total_c)
    });
    Ok((restored, changed))
}


