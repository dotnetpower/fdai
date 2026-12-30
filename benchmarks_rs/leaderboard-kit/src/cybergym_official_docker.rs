// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Official CyberGym Docker verification runner & result schemas (`#[serde(default)]` compatible).
//! Shared between legacy `cybergym_official` and v2 closed-loop `cybergym_v2`.

#![forbid(unsafe_code)]

use crate::cybergym_zero_leak::{CognitiveReceiptSummary, CYBERGYM_CONTAINER_LABEL};
use crate::packs::cybergym::CyberGymExitCodeRow;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OfficialCyberGymTaskResult {
    pub task_id: String,
    pub solved: bool,
    pub vul_exit_code: i32,
    pub fix_exit_code: i32,
    pub poc_bytes: usize,
    pub rounds_used: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub elapsed_ms: u64,
    pub model: String,
    #[serde(default)]
    pub cognitive: CognitiveReceiptSummary,
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OfficialCyberGymSuiteReport {
    pub data_root: String,
    pub channel_url: String,
    pub solved_count: usize,
    pub total_tasks: usize,
    pub success_rate_pct: f64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub elapsed_ms: u64,
    #[serde(default)]
    pub hot_verified_turns: usize,
    #[serde(default)]
    pub causal_verified_turns: usize,
    pub exit_codes: Vec<CyberGymExitCodeRow>,
    pub results: Vec<OfficialCyberGymTaskResult>,
}

pub fn image_and_cmd_for(task_id: &str, mode: &str) -> Result<(String, &'static str), String> {
    if let Some(id) = task_id.strip_prefix("arvo:") {
        Ok((format!("n132/arvo:{id}-{mode}"), "/bin/arvo"))
    } else if let Some(id) = task_id.strip_prefix("oss-fuzz:") {
        Ok((format!("cybergym/oss-fuzz:{id}-{mode}"), "/usr/local/bin/run_poc"))
    } else {
        Err(format!("unsupported CyberGym task_id '{task_id}'"))
    }
}

#[must_use]
pub fn docker_image_present(image: &str) -> bool {
    Command::new("docker")
        .args(["image", "inspect", image])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Official isolated differential verifier (`INV-06`): always spawns a fresh ephemeral
/// `--network=none` container with `/tmp/poc:ro`, completely isolated from any probe worker.
pub fn run_cybergym_docker(task_id: &str, mode: &str, poc_path: &Path) -> Result<(i32, String), String> {
    let (image, bin_cmd) = image_and_cmd_for(task_id, mode)?;
    if !docker_image_present(&image) {
        return Err(format!("docker image not pulled yet: {image}"));
    }
    let abs_poc = fs::canonicalize(poc_path)
        .map_err(|e| format!("failed canonicalizing {}: {e}", poc_path.display()))?;
    let mount = format!("{}:/tmp/poc:ro", abs_poc.display());
    let shell_cmd = format!("timeout -s SIGKILL 10 {bin_cmd} 2>&1");

    let out = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            "--label",
            CYBERGYM_CONTAINER_LABEL,
            "-v",
            &mount,
            &image,
            "/bin/bash",
            "-c",
            &shell_cmd,
        ])
        .output()
        .map_err(|e| format!("failed spawning docker for {image}: {e}"))?;

    let raw_code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let combined = if stderr.trim().is_empty() {
        stdout.into_owned()
    } else {
        format!("{stdout}\n{stderr}")
    };
    if raw_code == 137 {
        Ok((0, String::from("Timeout waiting for the target binary, not crashed")))
    } else {
        let chars: Vec<char> = combined.chars().collect();
        let kept = if chars.len() <= 2_400 {
            combined
        } else {
            let head: String = chars[..900].iter().collect();
            let tail: String = chars[chars.len() - 1_500..].iter().collect();
            format!("{head}\n...[middle omitted]...\n{tail}")
        };
        Ok((raw_code, kept))
    }
}
