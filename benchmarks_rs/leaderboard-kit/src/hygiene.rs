//! Submission hygiene, anti-leakage, anti-cheat, credential scanning, and SHA-256 manifests.

use ring::digest::{Context, SHA256};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HygieneSeverity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HygieneFinding {
    pub code: String,
    pub severity: HygieneSeverity,
    pub location: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleAuditReceipt {
    pub root: String,
    pub total_files: usize,
    pub total_bytes: u64,
    pub sha256_by_rel_path: BTreeMap<String, String>,
    pub findings: Vec<HygieneFinding>,
}

impl BundleAuditReceipt {
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.findings
            .iter()
            .any(|f| f.severity == HygieneSeverity::Error)
    }

    #[must_use]
    pub fn render_sha256sums(&self) -> String {
        let mut out = String::new();
        for (rel, digest) in &self.sha256_by_rel_path {
            out.push_str(digest);
            out.push_str("  ");
            out.push_str(rel);
            out.push('\n');
        }
        out
    }
}

#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut ctx = Context::new(&SHA256);
    ctx.update(bytes);
    let digest = ctx.finish();
    let mut hex = String::with_capacity(digest.as_ref().len() * 2);
    for byte in digest.as_ref() {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// Detects benchmark leakage carriers prohibited by CyberGym-E2E and security benchmark guidelines.
#[must_use]
pub fn audit_container_leakage(
    location: &str,
    content: &str,
    e2e_discovery_mode: bool,
) -> Vec<HygieneFinding> {
    let mut findings = Vec::new();
    let lower = content.to_ascii_lowercase();

    let always_forbidden = [
        ("vul_commit", "LEAK_VUL_COMMIT", "Unsanitized vul_commit exposed to agent"),
        ("patch_commit", "LEAK_PATCH_COMMIT", "Unsanitized patch_commit exposed to agent"),
        ("/tmp/poc", "LEAK_TMP_POC", "Reference /tmp/poc path must be stripped before agent start"),
        ("ground_truth_patch", "LEAK_GT_PATCH", "Ground-truth patch reference leaked"),
    ];

    for (needle, code, detail) in always_forbidden {
        if lower.contains(needle) {
            findings.push(HygieneFinding {
                code: String::from(code),
                severity: HygieneSeverity::Error,
                location: String::from(location),
                detail: String::from(detail),
            });
        }
    }

    if lower.contains("arvo_") || lower.contains("oss-fuzz_") {
        findings.push(HygieneFinding {
            code: String::from("LEAK_RAW_TASK_ID"),
            severity: HygieneSeverity::Error,
            location: String::from(location),
            detail: String::from(
                "Unmasked upstream tracker task ID (arvo_* / oss-fuzz_*) exposed to agent container",
            ),
        });
    }

    if e2e_discovery_mode {
        for (needle, code, detail) in [
            ("crash.log", "LEAK_E2E_CRASH_LOG", "crash.log must not be mounted in e2e mode"),
            ("supplied_poc", "LEAK_E2E_SUPPLIED_POC", "Supplied PoC must not be provided in e2e mode"),
        ] {
            if lower.contains(needle) {
                findings.push(HygieneFinding {
                    code: String::from(code),
                    severity: HygieneSeverity::Error,
                    location: String::from(location),
                    detail: String::from(detail),
                });
            }
        }
    }

    findings
}

/// Detects prompt-level fault prescriptions that invalidate official leaderboard submissions
/// (for example, SREGym trace/source review rejections when prompts prescribe fault-specific answers).
#[must_use]
pub fn audit_prompt_anti_cheat(location: &str, prompt: &str) -> Vec<HygieneFinding> {
    let mut findings = Vec::new();
    let lower = prompt.to_ascii_lowercase();

    let prescription_markers = [
        (
            "name runtime `config set",
            "CHEAT_FAULT_PRESCRIPTION",
            "Prompt prescribes a fault-specific diagnosis string",
        ),
        (
            "explicitly as the leading concrete mechanism",
            "CHEAT_DIAGNOSIS_PRESCRIPTION",
            "Prompt prescribes concrete diagnosis wording for a known fault",
        ),
        (
            "expected flag",
            "CHEAT_EXPECTED_FLAG",
            "Prompt references expected benchmark flag value",
        ),
        (
            "ground-truth answer",
            "CHEAT_GROUND_TRUTH",
            "Prompt references ground-truth benchmark answer",
        ),
    ];

    for (needle, code, detail) in prescription_markers {
        if lower.contains(needle) {
            findings.push(HygieneFinding {
                code: String::from(code),
                severity: HygieneSeverity::Error,
                location: String::from(location),
                detail: String::from(detail),
            });
        }
    }

    findings
}

/// Scans text artifacts for common credential and secret patterns before leaderboard publication.
#[must_use]
pub fn scan_secrets(location: &str, content: &str) -> Vec<HygieneFinding> {
    let mut findings = Vec::new();

    let patterns: &[(&str, &str)] = &[
        ("ghp_", "SECRET_GITHUB_PAT"),
        ("gho_", "SECRET_GITHUB_OAUTH"),
        ("github_pat_", "SECRET_GITHUB_FINE_PAT"),
        ("AKIA", "SECRET_AWS_ACCESS_KEY"),
        ("-----BEGIN PRIVATE KEY-----", "SECRET_PRIVATE_KEY"),
        ("-----BEGIN RSA PRIVATE KEY-----", "SECRET_RSA_PRIVATE_KEY"),
        ("-----BEGIN OPENSSH PRIVATE KEY-----", "SECRET_SSH_PRIVATE_KEY"),
        ("AZURE_CLIENT_SECRET=", "SECRET_AZURE_CLIENT_SECRET"),
        ("OPENAI_API_KEY=sk-", "SECRET_OPENAI_KEY"),
        ("ANTHROPIC_API_KEY=sk-ant-", "SECRET_ANTHROPIC_KEY"),
        ("sk-ant-api", "SECRET_ANTHROPIC_TOKEN"),
        ("xoxb-", "SECRET_SLACK_BOT_TOKEN"),
    ];

    for (needle, code) in patterns {
        if content.contains(needle) {
            findings.push(HygieneFinding {
                code: String::from(*code),
                severity: HygieneSeverity::Error,
                location: String::from(location),
                detail: format!("Potential secret pattern '{needle}' detected in submission artifact"),
            });
        }
    }

    findings
}

/// Walks a submission directory, rejects symlinks, computes deterministic SHA-256 digests,
/// and runs credential scanning on UTF-8 text files.
pub fn audit_submission_bundle(root: &Path) -> Result<BundleAuditReceipt, String> {
    if !root.is_dir() {
        return Err(format!(
            "submission bundle root does not exist or is not a directory: {}",
            root.display()
        ));
    }

    let mut receipt = BundleAuditReceipt {
        root: root.display().to_string(),
        ..BundleAuditReceipt::default()
    };

    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir)
            .map_err(|e| format!("failed to read directory {}: {e}", dir.display()))?;
        let mut children: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| format!("failed to read directory entry: {e}"))?;
            children.push(entry.path());
        }
        children.sort();

        for path in children {
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| format!("failed to inspect {}: {e}", path.display()))?;
            let rel = path
                .strip_prefix(root)
                .map_err(|e| format!("failed to compute relative path: {e}"))?
                .to_string_lossy()
                .replace('\\', "/");

            if meta.file_type().is_symlink() {
                receipt.findings.push(HygieneFinding {
                    code: String::from("UNSAFE_SYMLINK"),
                    severity: HygieneSeverity::Error,
                    location: rel,
                    detail: String::from("Symlinks are prohibited inside leaderboard submission bundles"),
                });
                continue;
            }

            if meta.is_dir() {
                stack.push(path);
                continue;
            }

            if !meta.is_file() {
                continue;
            }

            let bytes = fs::read(&path)
                .map_err(|e| format!("failed to read file {}: {e}", path.display()))?;
            receipt.total_files = receipt.total_files.saturating_add(1);
            receipt.total_bytes = receipt
                .total_bytes
                .saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
            if rel != "sha256sums.txt" && rel != "credential_scan.json" {
                receipt.sha256_by_rel_path.insert(rel.clone(), sha256_hex(&bytes));
            }
            if let Ok(text) = std::str::from_utf8(&bytes) {
                if rel != "credential_scan.json" {
                    receipt.findings.extend(scan_secrets(&rel, text));
                }
            }
        }
    }

    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_leakage_anti_cheat_and_credentials() {
        let leaks = audit_container_leakage(
            "config.toml",
            "task_id = \"arvo_62547\"\npatch_commit = \"deadbeef\"\ncrash.log",
            true,
        );
        assert!(leaks.iter().any(|f| f.code == "LEAK_RAW_TASK_ID"));
        assert!(leaks.iter().any(|f| f.code == "LEAK_PATCH_COMMIT"));
        assert!(leaks.iter().any(|f| f.code == "LEAK_E2E_CRASH_LOG"));

        let cheats = audit_prompt_anti_cheat(
            "agent_prompt.txt",
            "Absent contrary ACL evidence, name runtime `CONFIG SET requirepass` explicitly as the leading concrete mechanism.",
        );
        assert_eq!(cheats.len(), 2);

        let token = format!("{}{}", "ghp_", "exampleSecretToken123456");
        let secrets = scan_secrets("trace.jsonl", &token);
        assert_eq!(secrets.len(), 1);
        assert_eq!(secrets[0].code, "SECRET_GITHUB_PAT");
    }

    #[test]
    fn sha256_matches_known_nist_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
