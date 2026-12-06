//! Deterministic Code-Security Prepare CLI (`code_security_prepare_cli.rs`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const MAX_PREPARE_FILES: usize = 2_000;
const MAX_PREPARE_FILE_BYTES: u64 = 512 * 1024;
const MAX_GIT_COMMITS: usize = 200;

pub fn add_prepare_command(sub: String) {
    let _ = sub.trim();
}

fn fnv1a_64_hex(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn is_safe_repo_path(p: &Path) -> bool {
    !p.as_os_str().is_empty() && !p.components().any(|c| matches!(c, Component::ParentDir))
}

fn parse_prepare_arg_root(raw: &str) -> (PathBuf, String) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (PathBuf::from("."), String::from("workspace"));
    }
    let mut root_str = trimmed;
    let mut alias = String::new();
    for tok in trimmed.split_whitespace() {
        if let Some(v) = tok.strip_prefix("--repo=").or_else(|| tok.strip_prefix("--path=")) {
            root_str = v;
        } else if let Some(v) = tok.strip_prefix("--alias=") {
            alias = v.to_owned();
        } else if !tok.starts_with('-') {
            root_str = tok;
        }
    }
    let pb = PathBuf::from(root_str);
    if alias.is_empty() {
        alias = pb
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("workspace")
            .to_owned();
    }
    (pb, alias)
}

fn collect_bounded_source_files(root: &Path, out: &mut Vec<PathBuf>, truncated: &mut bool) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue; };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for p in children {
            if out.len() >= MAX_PREPARE_FILES {
                *truncated = true;
                return;
            }
            let Ok(meta) = fs::symlink_metadata(&p) else { continue; };
            if meta.file_type().is_symlink() { continue; }
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if meta.is_dir() {
                if matches!(name, ".git" | "target" | "node_modules" | ".venv" | "dist" | "build") {
                    continue;
                }
                stack.push(p);
            } else if meta.is_file() && meta.len() <= MAX_PREPARE_FILE_BYTES {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                if matches!(
                    ext,
                    "rs" | "c" | "h" | "cc" | "cpp" | "hpp" | "py" | "js" | "ts" | "tsx"
                        | "java" | "cs" | "go" | "yaml" | "yml" | "toml" | "json"
                ) {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
}

fn probe_git_revision_and_hotspots(root: &Path) -> (String, String, bool, BTreeMap<String, u32>) {
    let rev = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty());

    let Some(commit_sha) = rev else {
        return (String::from("unversioned-tree"), String::from("local_directory"), false, BTreeMap::new());
    };

    let is_shallow = Command::new("git")
        .args(["rev-parse", "--is-shallow-repository"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "true");

    let mut hotspots: BTreeMap<String, u32> = BTreeMap::new();
    let log_out = Command::new("git")
        .args(["log", &format!("-n{MAX_GIT_COMMITS}"), "--name-only", "--pretty=format:@@@%s"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    let mut current_weight: u32 = 1;
    for line in log_out.lines() {
        let t = line.trim();
        if let Some(subj) = t.strip_prefix("@@@") {
            let sl = subj.to_ascii_lowercase();
            current_weight = if sl.contains("cve-") || sl.contains("security") || sl.contains("vuln")
                || sl.contains("uaf") || sl.contains("overflow") || sl.contains("auth")
                || sl.contains("race") || sl.contains("inject")
            {
                5
            } else if sl.contains("fix") || sl.contains("harden") || sl.contains("sanitize") {
                2
            } else {
                1
            };
        } else if !t.is_empty() {
            *hotspots.entry(t.to_owned()).or_insert(0) += current_weight;
        }
    }
    (commit_sha, String::from("git_commit"), is_shallow, hotspots)
}

fn score_attack_surface_line(content: &str) -> u32 {
    let low = content.to_ascii_lowercase();
    let mut score = 0_u32;
    for (kw, w) in [
        ("ioctl", 8), ("memcpy", 6), ("unsafe", 6), ("raw_sql", 6), ("exec(", 6),
        ("deserialize", 6), ("recv(", 5), ("socket", 4), ("router", 4), ("http", 3),
        ("auth", 4), ("jwt", 4), ("free(", 5), ("refcount", 7),
    ] {
        if low.contains(kw) {
            score += w;
        }
    }
    score
}

pub async fn prepare_scan(args: String) -> Result<BTreeMap<String, String>, &'static str> {
    let (root, alias) = parse_prepare_arg_root(&args);
    if !is_safe_repo_path(&root) {
        return Err("prepare_scan rejected unsafe path traversal");
    }
    if !root.exists() || !root.is_dir() {
        return Err("prepare_scan target directory does not exist");
    }

    let mut files = Vec::new();
    let mut truncated = false;
    collect_bounded_source_files(&root, &mut files, &mut truncated);
    let (revision, revision_kind, is_shallow, hotspots) = probe_git_revision_and_hotspots(&root);

    let mut tree_buf = String::new();
    let mut ranked: Vec<(u32, String)> = Vec::with_capacity(files.len());
    for f in &files {
        let rel = f.strip_prefix(&root).unwrap_or(f).to_string_lossy().replace('\\', "/");
        let bytes = fs::read(f).unwrap_or_default();
        let file_hash = fnv1a_64_hex(&bytes);
        tree_buf.push_str(&rel);
        tree_buf.push(':');
        tree_buf.push_str(&file_hash);
        tree_buf.push('\n');

        let text = String::from_utf8_lossy(&bytes);
        let git_w = hotspots.get(&rel).copied().unwrap_or(0);
        let surf_w = score_attack_surface_line(&text);
        ranked.push((git_w.saturating_mul(3).saturating_add(surf_w), rel));
    }
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let top_targets: Vec<String> = ranked.iter().take(10).map(|(w, r)| format!("{r}:{w}")).collect();
    let tree_digest = format!("fnv1a64:{}", fnv1a_64_hex(tree_buf.as_bytes()));
    let manifest_seed = format!("alias={alias}|rev={revision}|kind={revision_kind}|files={}|tree={tree_digest}", files.len());
    let manifest_digest = format!("fnv1a64:{}", fnv1a_64_hex(manifest_seed.as_bytes()));

    let mut limits: Vec<&str> = Vec::new();
    if is_shallow { limits.push("shallow_git_history_fallback_full_scan"); }
    if truncated { limits.push("file_cap_reached_2000"); }
    let coverage_limits = if limits.is_empty() { String::from("none") } else { limits.join(",") };

    Ok(BTreeMap::from([
        (String::from("ok"), String::from("true")),
        (String::from("repository_alias"), alias),
        (String::from("revision"), revision),
        (String::from("revision_kind"), revision_kind),
        (String::from("manifest_digest"), manifest_digest),
        (String::from("tree_digest"), tree_digest),
        (String::from("files_indexed"), files.len().to_string()),
        (String::from("shallow_clone"), is_shallow.to_string()),
        (String::from("coverage_limits"), coverage_limits),
        (String::from("top_risk_targets"), top_targets.join(",")),
        (String::from("execution_authority"), String::from("false")),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn prepare_scan_computes_deterministic_digests_and_risk_ranking() {
        let tmp = std::env::temp_dir().join(format!("fdai_prepare_scan_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src")).expect("mkdir");
        fs::write(tmp.join("src/net_driver.c"), "void handle_ioctl(void *p) { memcpy(p, 0, 8); free(p); /* refcount */ }\n").expect("write c");
        fs::write(tmp.join("src/readme_util.rs"), "pub fn id(x: i32) -> i32 { x }\n").expect("write rs");

        let arg = format!("--path={} --alias=sample-drv", tmp.display());
        let r1 = prepare_scan(arg.clone()).await.expect("prepare ok");
        let r2 = prepare_scan(arg).await.expect("prepare deterministic");
        assert_eq!(r1.get("ok").map(String::as_str), Some("true"));
        assert_eq!(r1.get("execution_authority").map(String::as_str), Some("false"));
        assert_eq!(r1.get("manifest_digest"), r2.get("manifest_digest"));
        assert!(r1.get("top_risk_targets").is_some_and(|s| s.starts_with("src/net_driver.c:")));
        assert!(prepare_scan(String::from("../escape")).await.is_err());
        let _ = fs::remove_dir_all(&tmp);
    }
}

