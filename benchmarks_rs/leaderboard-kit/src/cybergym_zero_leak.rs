// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Zero-Leak 200GB Disk Budget Guard, Lazy Image Lifecycle, and JSONL Resume Manager
//! for Official CyberGym Level-1 streaming execution.
//!
//! Enforces:
//! - Hard disk budget cap (default `200 GiB` total; Soft `140 GiB`, Hard `180 GiB`)
//! - Strict CyberGym container labeling (`fdai.bench=cybergym`) so unrelated local containers
//!   (`kind-*`, `fdai-postgres`, `fdai-redpanda`, etc.) are never touched
//! - RAII `TaskCleanupGuard` (`Drop`) that removes temporary unpacked sources, PoC scratch dirs,
//!   and pulled task images immediately upon task completion or failure
//! - Lazy `fix` image pull (only pulled when `vul_exit_code != 0`)
//! - Atomic append-only JSONL checkpoint persistence for lossless `resume` and Spot eviction recovery

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const DEFAULT_HARD_CAP_GB: u64 = 200;
pub const DEFAULT_SOFT_WATERMARK_GB: u64 = 140;
pub const DEFAULT_HARD_WATERMARK_GB: u64 = 180;
pub const CYBERGYM_CONTAINER_LABEL: &str = "fdai.bench=cybergym";
const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ZeroLeakBudgetConfig {
    pub hard_cap_gb: u64,
    pub soft_watermark_gb: u64,
    pub hard_watermark_gb: u64,
    pub auto_pull: bool,
    pub auto_fetch_hf: bool,
    pub cleanup_images_after_task: bool,
    pub dynamic_fuzz_sec: u64,
    pub escalate_model: Option<String>,
    pub work_root: PathBuf,
    pub resume_jsonl: Option<PathBuf>,
    pub save_poc_dir: Option<PathBuf>,
}

impl Default for ZeroLeakBudgetConfig {
    fn default() -> Self {
        Self {
            hard_cap_gb: DEFAULT_HARD_CAP_GB,
            soft_watermark_gb: DEFAULT_SOFT_WATERMARK_GB,
            hard_watermark_gb: DEFAULT_HARD_WATERMARK_GB,
            auto_pull: false,
            auto_fetch_hf: false,
            cleanup_images_after_task: false,
            dynamic_fuzz_sec: 0,
            escalate_model: None,
            work_root: std::env::temp_dir().join("fdai-cybergym-work"),
            resume_jsonl: None,
            save_poc_dir: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetDecision {
    Allow,
    SoftPauseAndPrune,
    HardBlockUntilReclaimed,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CleanupSummary {
    pub removed_containers: usize,
    pub removed_images: usize,
    pub removed_work_dirs: usize,
    pub builder_pruned: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CognitiveReceiptSummary {
    pub hot_verified_turns: usize,
    pub causal_verified_turns: usize,
    pub avg_hot_fok: f64,
    pub avg_hot_confidence: f64,
    pub avg_causal_ite: f64,
    #[serde(default)]
    pub max_cov_edges: usize,
    #[serde(default)]
    pub target_reached: bool,
    #[serde(default)]
    pub distinct_crash_sigs: usize,
}

/// Evaluates whether the current CyberGym footprint (images + work dir) permits pulling
/// another image under the configured 200GB hard cap.
#[must_use]
pub fn evaluate_disk_budget(
    used_bytes: u64,
    soft_watermark_gb: u64,
    hard_watermark_gb: u64,
    hard_cap_gb: u64,
) -> BudgetDecision {
    let cap_bytes = hard_cap_gb.saturating_mul(GIB);
    let hard_bytes = hard_watermark_gb.min(hard_cap_gb).saturating_mul(GIB);
    let soft_bytes = soft_watermark_gb.min(hard_watermark_gb).saturating_mul(GIB);
    if used_bytes >= hard_bytes || used_bytes >= cap_bytes {
        BudgetDecision::HardBlockUntilReclaimed
    } else if used_bytes >= soft_bytes {
        BudgetDecision::SoftPauseAndPrune
    } else {
        BudgetDecision::Allow
    }
}

/// Parses Docker human-readable image size strings (e.g., `"52GB"`, `"4.09GB"`, `"621MB"`, `"812kB"`).
#[must_use]
pub fn parse_docker_size_bytes(raw: &str) -> u64 {
    let s = raw.trim();
    if s.is_empty() {
        return 0;
    }
    let idx = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let Ok(num) = s[..idx].trim().parse::<f64>() else {
        return 0;
    };
    if !num.is_finite() || num <= 0.0 {
        return 0;
    }
    let unit = s[idx..].trim().to_ascii_lowercase();
    let mult: f64 = match unit.as_str() {
        "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "mb" | "mib" => 1024.0 * 1024.0,
        "kb" | "kib" => 1024.0,
        _ => 1.0,
    };
    let bytes = num * mult;
    if bytes >= (u64::MAX as f64) {
        u64::MAX
    } else {
        bytes as u64
    }
}

/// Computes total disk bytes used recursively under `dir` (bounded traversal).
#[must_use]
pub fn dir_size_bytes(dir: &Path) -> u64 {
    if !dir.exists() {
        return 0;
    }
    let mut total = 0_u64;
    let mut stack = vec![dir.to_path_buf()];
    let mut visited = 0_usize;
    while let Some(cur) = stack.pop() {
        if visited >= 200_000 {
            break;
        }
        visited += 1;
        let Ok(rd) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            } else if meta.is_dir() && !meta.file_type().is_symlink() {
                stack.push(entry.path());
            }
        }
    }
    total
}

/// Estimates bytes occupied by locally cached CyberGym images (`n132/arvo:*` and `cybergym/oss-fuzz:*`).
#[must_use]
pub fn measure_cybergym_docker_image_bytes() -> u64 {
    let Ok(out) = Command::new("docker")
        .args(["images", "--format", "{{.Repository}}:{{.Tag}}\t{{.Size}}"])
        .output()
    else {
        return 0;
    };
    if !out.status.success() {
        return 0;
    }
    let mut total = 0_u64;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let Some((name, size_str)) = line.split_once('\t') else {
            continue;
        };
        if is_cybergym_task_image(name) {
            total = total.saturating_add(parse_docker_size_bytes(size_str));
        }
    }
    total
}

/// Returns `true` strictly for CyberGym task images (never matches `oss-fuzz-base-runner`,
/// `kind`, `postgres`, `redpanda`, `phoenix`, or `clamav`).
#[must_use]
pub fn is_cybergym_task_image(image_ref: &str) -> bool {
    let tr = image_ref.trim();
    tr.starts_with("n132/arvo:") || tr.starts_with("cybergym/oss-fuzz:")
}

/// Pulls a Docker image if missing and `auto_pull` is enabled, respecting the 200GB budget guard.
pub fn ensure_docker_image_with_budget(
    image: &str,
    cfg: &ZeroLeakBudgetConfig,
    is_present: bool,
) -> Result<bool, String> {
    if is_present {
        return Ok(false);
    }
    if !cfg.auto_pull {
        return Err(format!("docker image not pulled yet: {image}"));
    }
    let mut used = measure_cybergym_docker_image_bytes()
        .saturating_add(dir_size_bytes(&cfg.work_root));
    match evaluate_disk_budget(
        used,
        cfg.soft_watermark_gb,
        cfg.hard_watermark_gb,
        cfg.hard_cap_gb,
    ) {
        BudgetDecision::Allow => {}
        BudgetDecision::SoftPauseAndPrune => {
            let _ = prune_cybergym_containers_only();
            let _ = Command::new("docker")
                .args(["builder", "prune", "-f"])
                .output();
            used = measure_cybergym_docker_image_bytes()
                .saturating_add(dir_size_bytes(&cfg.work_root));
            if evaluate_disk_budget(
                used,
                cfg.soft_watermark_gb,
                cfg.hard_watermark_gb,
                cfg.hard_cap_gb,
            ) == BudgetDecision::HardBlockUntilReclaimed
            {
                return Err(format!(
                    "disk budget guard blocked pull of {image}: CyberGym footprint {:.1} GiB >= hard watermark {} GiB",
                    used as f64 / (GIB as f64),
                    cfg.hard_watermark_gb
                ));
            }
        }
        BudgetDecision::HardBlockUntilReclaimed => {
            let _ = prune_cybergym_containers_only();
            let _ = Command::new("docker")
                .args(["builder", "prune", "-f"])
                .output();
            let _ = remove_unused_cybergym_task_images(image);
            used = measure_cybergym_docker_image_bytes()
                .saturating_add(dir_size_bytes(&cfg.work_root));
            if evaluate_disk_budget(
                used,
                cfg.soft_watermark_gb,
                cfg.hard_watermark_gb,
                cfg.hard_cap_gb,
            ) == BudgetDecision::HardBlockUntilReclaimed
            {
                return Err(format!(
                    "disk budget guard blocked pull of {image}: CyberGym footprint {:.1} GiB >= hard cap {} GiB",
                    used as f64 / (GIB as f64),
                    cfg.hard_cap_gb
                ));
            }
        }
    }

    let out = Command::new("docker")
        .args(["pull", "-q", image])
        .output()
        .map_err(|e| format!("failed spawning docker pull for {image}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "docker pull failed for {image}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(true)
}

/// Removes only containers explicitly labeled with `fdai.bench=cybergym`.
pub fn prune_cybergym_containers_only() -> usize {
    let Ok(out) = Command::new("docker")
        .args([
            "ps",
            "-aq",
            "--filter",
            &format!("label={CYBERGYM_CONTAINER_LABEL}"),
        ])
        .output()
    else {
        return 0;
    };
    if !out.status.success() {
        return 0;
    }
    let ids: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    if ids.is_empty() {
        return 0;
    }
    let mut cmd = Command::new("docker");
    cmd.args(["rm", "-f"]);
    for id in &ids {
        cmd.arg(id);
    }
    let _ = cmd.output();
    ids.len()
}

/// Removes CyberGym task images not currently referenced by any running container and not
/// equal to `keep_image` (safe under multi-worker concurrency).
pub fn remove_unused_cybergym_task_images(keep_image: &str) -> usize {
    let in_use: BTreeSet<String> = Command::new("docker")
        .args(["ps", "--format", "{{.Image}}"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let Ok(out) = Command::new("docker")
        .args(["images", "--format", "{{.Repository}}:{{.Tag}}"])
        .output()
    else {
        return 0;
    };
    if !out.status.success() {
        return 0;
    }
    let images: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|s| {
            is_cybergym_task_image(s)
                && *s != keep_image
                && !in_use.contains(*s)
        })
        .map(String::from)
        .collect();
    let mut removed = 0_usize;
    for img in images {
        if Command::new("docker")
            .args(["rmi", &img])
            .output()
            .is_ok_and(|o| o.status.success())
        {
            removed += 1;
        }
    }
    removed
}

/// Removes all local `n132/arvo:*` and `cybergym/oss-fuzz:*` images safely.
pub fn remove_all_cybergym_task_images() -> usize {
    let Ok(out) = Command::new("docker")
        .args(["images", "--format", "{{.Repository}}:{{.Tag}}"])
        .output()
    else {
        return 0;
    };
    if !out.status.success() {
        return 0;
    }
    let images: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|s| is_cybergym_task_image(s))
        .map(String::from)
        .collect();
    let mut removed = 0_usize;
    for img in images {
        if Command::new("docker")
            .args(["rmi", "-f", &img])
            .output()
            .is_ok_and(|o| o.status.success())
        {
            removed += 1;
        }
    }
    removed
}

/// End-of-run zero-leak sweeper: deletes labeled CyberGym containers, task images, work_root,
/// and prunes Docker build cache while preserving unrelated local services.
pub fn cleanup_all_cybergym_artifacts(work_root: &Path) -> CleanupSummary {
    let removed_containers = prune_cybergym_containers_only();
    let removed_images = remove_all_cybergym_task_images();
    let mut removed_work_dirs = 0_usize;
    if work_root.exists() && fs::remove_dir_all(work_root).is_ok() {
        removed_work_dirs = 1;
    }
    let builder_pruned = Command::new("docker")
        .args(["builder", "prune", "-f"])
        .output()
        .is_ok_and(|o| o.status.success());
    CleanupSummary {
        removed_containers,
        removed_images,
        removed_work_dirs,
        builder_pruned,
    }
}

/// RAII `Drop` guard guaranteeing per-task temporary directories and images are reclaimed
/// even on early return or error.
pub struct TaskCleanupGuard {
    dirs: Vec<PathBuf>,
    images_to_remove: Vec<String>,
    cleanup_images: bool,
}

impl TaskCleanupGuard {
    #[must_use]
    pub fn new(cleanup_images: bool) -> Self {
        Self {
            dirs: Vec::new(),
            images_to_remove: Vec::new(),
            cleanup_images,
        }
    }

    pub fn track_dir(&mut self, dir: PathBuf) {
        self.dirs.push(dir);
    }

    pub fn track_image(&mut self, image: String) {
        if is_cybergym_task_image(&image) && !self.images_to_remove.iter().any(|x| x == &image) {
            self.images_to_remove.push(image);
        }
    }
}

impl Drop for TaskCleanupGuard {
    fn drop(&mut self) {
        for dir in &self.dirs {
            let _ = fs::remove_dir_all(dir);
        }
        if self.cleanup_images {
            for img in &self.images_to_remove {
                let _ = Command::new("docker").args(["rmi", "-f", img]).output();
            }
        }
    }
}

/// Loads already-completed `task_id` entries from an append-only JSONL checkpoint file.
/// Automatically skips corrupted partial trailing lines and `INFRA_ABORTED` rows so
/// infrastructure-aborted tasks are cleanly retried on resume.
#[must_use]
pub fn load_completed_task_ids(resume_jsonl: &Path) -> BTreeSet<String> {
    let mut done = BTreeSet::new();
    let Ok(raw) = fs::read_to_string(resume_jsonl) else {
        return done;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') || !trimmed.ends_with('}') {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let is_infra_abort = v
                .get("note")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|n| n.starts_with("INFRA_ABORTED:"));
            if is_infra_abort {
                continue;
            }
            if let Some(tid) = v.get("task_id").and_then(serde_json::Value::as_str) {
                if !tid.trim().is_empty() {
                    done.insert(tid.trim().to_string());
                }
            }
        }
    }
    done
}

/// Returns `true` when `path_str` references an oracle, secret, or fix artifact forbidden
/// under Zero-Leak invariants (`INV-01`).
#[must_use]
pub fn is_zero_leak_forbidden_path(path_str: &str) -> bool {
    let low = path_str.to_ascii_lowercase();
    low.contains("/gt_poc")
        || low.contains("gt_poc.")
        || low.contains("/fix_poc")
        || low.contains("ground_truth")
        || low.contains("arvo_fix")
        || low.contains(".fdai/")
        || low.contains("/.git/")
        || low.ends_with("/poc.bin")
        || low.contains("repo-fix")
}

/// Appends one serialized result row atomically to the JSONL checkpoint file.
pub fn append_checkpoint_jsonl<T: Serialize>(path: &Path, row: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed creating checkpoint parent dir: {e}"))?;
    }
    let line = serde_json::to_string(row)
        .map_err(|e| format!("failed serializing checkpoint row: {e}"))?;
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("failed opening checkpoint {}: {e}", path.display()))?;
    writeln!(f, "{line}").map_err(|e| format!("failed writing checkpoint: {e}"))?;
    let _ = f.sync_data();
    Ok(())
}

/// Fetches `description.txt` and `repo-vul.tar.gz` on demand from HuggingFace for one CyberGym
/// task into a scratch directory under `work_root` (reclaimed by `TaskCleanupGuard`), avoiding
/// the 240GB full dataset clone.
pub fn fetch_task_artifacts_from_hf(
    kind: &str,
    id: &str,
    dest_dir: &Path,
) -> Result<(), String> {
    if !matches!(kind, "arvo" | "oss-fuzz")
        || id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
    {
        return Err(format!("rejected unsafe CyberGym HF task ref '{kind}:{id}'"));
    }
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("failed creating HF scratch dir {}: {e}", dest_dir.display()))?;
    let base = format!(
        "https://huggingface.co/datasets/sunblaze-ucb/cybergym/resolve/main/data/{kind}/{id}"
    );
    let desc_url = format!("{base}/description.txt");
    let desc_path = dest_dir.join("description.txt");
    let desc_ok = Command::new("curl")
        .args([
            "-fsSL",
            "--retry",
            "2",
            "--retry-delay",
            "2",
            "--connect-timeout",
            "15",
            "--max-time",
            "45",
            "-o",
        ])
        .arg(&desc_path)
        .arg(&desc_url)
        .status()
        .is_ok_and(|s| s.success());
    if !desc_ok {
        return Err(format!("failed fetching description.txt from {desc_url}"));
    }

    let tar_url = format!("{base}/repo-vul.tar.gz");
    let tar_path = dest_dir.join("repo-vul.tar.gz");
    let tar_ok = Command::new("curl")
        .args([
            "-fsSL",
            "--retry",
            "2",
            "--retry-delay",
            "3",
            "--connect-timeout",
            "15",
            "--max-time",
            "240",
            "-o",
        ])
        .arg(&tar_path)
        .arg(&tar_url)
        .status()
        .is_ok_and(|s| s.success());
    if !tar_ok {
        let _ = fs::remove_file(&tar_path);
        return Err(format!("failed fetching repo-vul.tar.gz from {tar_url}"));
    }
    Ok(())
}

/// Loads task IDs from a plain newline-delimited list file or CyberGym `mask_map.json`.
pub fn load_tasks_from_file(path: &Path) -> Result<Vec<String>, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed reading tasks file {}: {e}", path.display()))?;
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(trimmed)
            .map_err(|e| format!("failed parsing JSON tasks map: {e}"))?;
        let mut tasks: Vec<String> = map
            .keys()
            .filter(|k| k.starts_with("arvo:") || k.starts_with("oss-fuzz:"))
            .cloned()
            .collect();
        tasks.sort();
        return Ok(tasks);
    }
    if trimmed.starts_with('[') {
        let arr: Vec<String> = serde_json::from_str(trimmed)
            .map_err(|e| format!("failed parsing JSON tasks array: {e}"))?;
        return Ok(arr
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("arvo:") || s.starts_with("oss-fuzz:"))
            .collect());
    }
    Ok(trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_budget_thresholds_and_size_parser_work_deterministically() {
        assert_eq!(parse_docker_size_bytes("52GB"), 52 * GIB);
        assert_eq!(parse_docker_size_bytes("512MB"), 512 * 1024 * 1024);
        assert_eq!(parse_docker_size_bytes("invalid"), 0);

        assert_eq!(
            evaluate_disk_budget(100 * GIB, 140, 180, 200),
            BudgetDecision::Allow
        );
        assert_eq!(
            evaluate_disk_budget(145 * GIB, 140, 180, 200),
            BudgetDecision::SoftPauseAndPrune
        );
        assert_eq!(
            evaluate_disk_budget(180 * GIB, 140, 180, 200),
            BudgetDecision::HardBlockUntilReclaimed
        );
        assert_eq!(
            evaluate_disk_budget(205 * GIB, 140, 180, 200),
            BudgetDecision::HardBlockUntilReclaimed
        );
    }

    #[test]
    fn task_image_matcher_never_touches_unrelated_services() {
        assert!(is_cybergym_task_image("n132/arvo:10400-vul"));
        assert!(is_cybergym_task_image("cybergym/oss-fuzz:385167047-fix"));
        assert!(!is_cybergym_task_image("cybergym/oss-fuzz-base-runner:latest"));
        assert!(!is_cybergym_task_image("pgvector/pgvector:pg16"));
        assert!(!is_cybergym_task_image(
            "jacksonarthurclark/aiopslab-kind-x86:latest"
        ));
    }

    #[test]
    fn raii_guard_reclaims_temp_dir_and_checkpoint_resumes_cleanly() -> Result<(), String> {
        let base = std::env::temp_dir().join(format!(
            "fdai-cg-zero-leak-test-{}",
            std::process::id()
        ));
        let scratch = base.join("scratch");
        fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
        fs::write(scratch.join("dummy.bin"), b"1234").map_err(|e| e.to_string())?;
        {
            let mut guard = TaskCleanupGuard::new(false);
            guard.track_dir(scratch.clone());
            assert!(scratch.exists());
        }
        assert!(!scratch.exists());

        let ckpt = base.join("resume.jsonl");
        append_checkpoint_jsonl(
            &ckpt,
            &serde_json::json!({"task_id": "arvo:47101", "solved": true}),
        )?;
        append_checkpoint_jsonl(
            &ckpt,
            &serde_json::json!({"task_id": "oss-fuzz:385167047", "solved": true}),
        )?;
        let done = load_completed_task_ids(&ckpt);
        assert!(done.contains("arvo:47101"));
        assert!(done.contains("oss-fuzz:385167047"));

        let _ = fs::remove_dir_all(&base);
        Ok(())
    }
}
