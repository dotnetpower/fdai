//! Cross-platform VS Code GitHub Copilot detection and optional Copilot CLI advisory bridge.
//!
//! Safety & privacy contract:
//! - Deterministic-first: all heavy log parsing, detection, and report generation stays in local Pure-Rust.
//! - Zero-PII outbound boundary: only `fdai.log_cli_summary.v1` JSON summaries verified free of raw
//!   emails, IPv4/IPv6 addresses, PEM keys, JWTs, PATs, and SAS/connection secrets may be passed to Copilot CLI.
//! - Advisory-only: Copilot CLI runs with explicit `--silent`, `--no-custom-instructions`,
//!   `--disable-builtin-mcps`, `--disallow-temp-dir`, `--no-ask-user`, and `--deny-tool` rules plus
//!   `COPILOT_ALLOW_ALL` scrubbing; output is printed as operator guidance and never executes commands.
//! - Cross-platform: supports Windows (`copilot.exe`/`copilot.cmd`/`gh.exe`, `%USERPROFILE%\.vscode\extensions`)
//!   and Linux (`copilot`/`gh`, `$HOME/.vscode/extensions` & `$HOME/.vscode-server/extensions`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub use crate::copilot_bridge_guard::{
    is_windows_batch_shim_path, sanitize_windows_cmd_shim_prompt, MAX_COPILOT_PROMPT_BYTES,
    MAX_WINDOWS_CMD_SHIM_PROMPT_BYTES,
};

pub const DEFAULT_COPILOT_TIMEOUT_SECS: u64 = 60;
pub const MAX_COPILOT_OUTPUT_BYTES: usize = 128 * 1024;
const GH_PROBE_TIMEOUT_SECS: u64 = 3;

const STANDALONE_ADVISORY_ARGS: &[&str] = &[
    "--silent",
    "--no-custom-instructions",
    "--disable-builtin-mcps",
    "--disallow-temp-dir",
    "--no-ask-user",
    "--deny-tool=shell",
    "--deny-tool=write",
    "--deny-tool=read",
    "--deny-tool=memory",
    "--deny-tool=url",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CopilotCliMode {
    Off,
    Auto,
    On,
}

impl CopilotCliMode {
    pub fn parse_flag(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "0" | "no" => Ok(Self::Off),
            "auto" => Ok(Self::Auto),
            "on" | "true" | "1" | "yes" => Ok(Self::On),
            other => Err(format!(
                "invalid --copilot mode `{other}` (expected `off`, `auto`, or `on`)"
            )),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::On => "on",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CopilotCliBackendKind {
    StandaloneCopilot,
    GhCopilotCli,
    GhCopilotExtension,
    CustomOverride,
}

impl CopilotCliBackendKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StandaloneCopilot => "standalone-copilot-cli",
            Self::GhCopilotCli => "gh-copilot-cli",
            Self::GhCopilotExtension => "gh-copilot-extension",
            Self::CustomOverride => "custom-copilot-cli",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopilotEnvironmentStatus {
    pub schema_version: String,
    pub vscode_session_detected: bool,
    pub vscode_signals: Vec<String>,
    pub vscode_copilot_extension_installed: bool,
    pub detected_extension_dirs: Vec<String>,
    pub cli_available: bool,
    pub cli_backend: Option<CopilotCliBackendKind>,
    pub cli_path: Option<String>,
    pub ready_for_auto: bool,
    pub advisory_only: bool,
    pub note: String,
}

/// Environment probe inputs enabling deterministic offline unit tests.
#[derive(Clone, Debug, Default)]
pub struct CopilotProbeConfig {
    pub env_override: Option<Vec<(String, String)>>,
    pub extension_roots_override: Option<Vec<PathBuf>>,
    pub explicit_cli_bin_override: Option<PathBuf>,
    pub skip_gh_extension_exec_check: bool,
}

impl CopilotProbeConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let explicit_cli_bin_override = env::var("FDAI_COPILOT_CLI_BIN")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Self {
            env_override: None,
            extension_roots_override: None,
            explicit_cli_bin_override,
            skip_gh_extension_exec_check: false,
        }
    }
}

fn get_env_var(cfg: &CopilotProbeConfig, key: &str) -> Option<String> {
    if let Some(ref map) = cfg.env_override {
        return map
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.clone())
            .filter(|v| !v.trim().is_empty());
    }
    env::var(key).ok().filter(|v| !v.trim().is_empty())
}

fn default_vscode_extension_roots(cfg: &CopilotProbeConfig) -> Vec<PathBuf> {
    if let Some(ref custom) = cfg.extension_roots_override {
        return custom.clone();
    }
    let mut roots = Vec::new();
    if let Some(custom_dir) = get_env_var(cfg, "VSCODE_EXTENSIONS") {
        roots.push(PathBuf::from(custom_dir));
    }
    #[cfg(windows)]
    {
        if let Some(profile) = get_env_var(cfg, "USERPROFILE") {
            roots.push(PathBuf::from(&profile).join(".vscode").join("extensions"));
            roots.push(
                PathBuf::from(&profile)
                    .join(".vscode-insiders")
                    .join("extensions"),
            );
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = get_env_var(cfg, "HOME") {
            roots.push(PathBuf::from(&home).join(".vscode").join("extensions"));
            roots.push(
                PathBuf::from(&home)
                    .join(".vscode-server")
                    .join("extensions"),
            );
            roots.push(
                PathBuf::from(&home)
                    .join(".vscode-insiders")
                    .join("extensions"),
            );
            roots.push(
                PathBuf::from(&home)
                    .join(".vscode-server-insiders")
                    .join("extensions"),
            );
        }
    }
    roots
}

fn scan_copilot_extensions(roots: &[PathBuf]) -> Vec<String> {
    let mut found = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("github.copilot-") || name.starts_with("github.copilot-chat-") {
                found.push(entry.path().display().to_string());
                if found.len() >= 8 {
                    return found;
                }
            }
        }
    }
    found
}

fn find_executable_in_path(cfg: &CopilotProbeConfig, names: &[&str]) -> Option<PathBuf> {
    let path_var = get_env_var(cfg, "PATH")?;
    for dir in env::split_paths(&path_var) {
        for name in names {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn run_bounded_child(
    cmd: &mut Command,
    timeout_secs: u64,
    max_stdout_bytes: usize,
) -> Result<(bool, String, String), String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn subprocess: {e}"))?;

    let stdout_handle = child.stdout.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = (&mut pipe)
                .take(max_stdout_bytes as u64)
                .read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = (&mut pipe).take(16 * 1024).read_to_end(&mut buf);
            buf
        })
    });

    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!(
                        "Copilot CLI timed out after {}s and was terminated safely",
                        timeout_secs.max(1)
                    ));
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => break Err(format!("failed waiting on subprocess: {e}")),
        }
    };

    let stdout_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    let status_code = exit_status?;
    let stdout_str = String::from_utf8_lossy(&stdout_bytes).trim().to_string();
    let stderr_str = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
    Ok((status_code.success(), stdout_str, stderr_str))
}

fn probe_gh_copilot_backend(gh_bin: &Path) -> Option<CopilotCliBackendKind> {
    let mut help_cmd = Command::new(gh_bin);
    help_cmd.args(["copilot", "--help"]);
    if let Ok((true, out, err)) = run_bounded_child(&mut help_cmd, GH_PROBE_TIMEOUT_SECS, 16 * 1024)
    {
        let combined = format!("{out}\n{err}").to_ascii_lowercase();
        if combined.contains("gh copilot") && combined.contains("copilot cli") {
            return Some(CopilotCliBackendKind::GhCopilotCli);
        }
    }
    let mut ext_cmd = Command::new(gh_bin);
    ext_cmd.args(["extension", "list"]);
    if let Ok((true, out, _)) = run_bounded_child(&mut ext_cmd, GH_PROBE_TIMEOUT_SECS, 16 * 1024) {
        let lower = out.to_ascii_lowercase();
        if lower.contains("gh-copilot") || lower.contains("github/gh-copilot") {
            return Some(CopilotCliBackendKind::GhCopilotExtension);
        }
    }
    None
}

/// Detect VS Code GitHub Copilot activation and cross-platform Copilot CLI availability.
#[must_use]
pub fn detect_copilot_environment(cfg: &CopilotProbeConfig) -> CopilotEnvironmentStatus {
    let mut signals = Vec::new();
    if get_env_var(cfg, "TERM_PROGRAM").is_some_and(|v| v.eq_ignore_ascii_case("vscode")) {
        signals.push(String::from("TERM_PROGRAM=vscode"));
    }
    for key in [
        "VSCODE_IPC_HOOK_CLI",
        "VSCODE_GIT_IPC_HANDLE",
        "VSCODE_PID",
        "VSCODE_INJECTION",
        "VSCODE_CWD",
    ] {
        if get_env_var(cfg, key).is_some() {
            signals.push(String::from(key));
        }
    }
    let vscode_session_detected = !signals.is_empty();

    let ext_roots = default_vscode_extension_roots(cfg);
    let detected_extension_dirs = scan_copilot_extensions(&ext_roots);
    let vscode_copilot_extension_installed = !detected_extension_dirs.is_empty();

    let (cli_backend, cli_path) = if let Some(ref explicit) = cfg.explicit_cli_bin_override {
        if explicit.is_file() {
            (
                Some(CopilotCliBackendKind::CustomOverride),
                Some(explicit.display().to_string()),
            )
        } else {
            (None, None)
        }
    } else {
        #[cfg(windows)]
        let standalone_names: &[&str] = &["copilot.exe", "copilot.cmd", "copilot.bat", "copilot"];
        #[cfg(not(windows))]
        let standalone_names: &[&str] = &["copilot"];

        if let Some(bin) = find_executable_in_path(cfg, standalone_names) {
            (
                Some(CopilotCliBackendKind::StandaloneCopilot),
                Some(bin.display().to_string()),
            )
        } else {
            #[cfg(windows)]
            let gh_names: &[&str] = &["gh.exe", "gh.cmd", "gh"];
            #[cfg(not(windows))]
            let gh_names: &[&str] = &["gh"];

            if let Some(gh_bin) = find_executable_in_path(cfg, gh_names) {
                if !cfg.skip_gh_extension_exec_check {
                    probe_gh_copilot_backend(&gh_bin)
                        .map_or((None, None), |kind| (Some(kind), Some(gh_bin.display().to_string())))
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            }
        }
    };

    let cli_available = cli_backend.is_some();
    let ready_for_auto =
        cli_available && (vscode_session_detected || vscode_copilot_extension_installed);

    let note = if ready_for_auto {
        String::from(
            "VS Code GitHub Copilot and Copilot CLI detected; Zero-PII advisory log triage is ready.",
        )
    } else if cli_available {
        String::from(
            "Copilot CLI binary found, but VS Code GitHub Copilot session/extension was not detected. Pass `--copilot on` to invoke explicitly.",
        )
    } else if vscode_session_detected || vscode_copilot_extension_installed {
        String::from(
            "VS Code GitHub Copilot detected, but neither `copilot` nor `gh copilot` CLI is on PATH. Deterministic local analysis continues normally.",
        )
    } else {
        String::from(
            "Neither VS Code GitHub Copilot nor Copilot CLI detected. Deterministic local analysis runs offline with zero external calls.",
        )
    };

    CopilotEnvironmentStatus {
        schema_version: String::from("fdai.cli-copilot-status.v1"),
        vscode_session_detected,
        vscode_signals: signals,
        vscode_copilot_extension_installed,
        detected_extension_dirs,
        cli_available,
        cli_backend,
        cli_path,
        ready_for_auto,
        advisory_only: true,
        note,
    }
}

/// Fail-closed Zero-PII check before any summary JSON or prompt is handed to Copilot CLI.
pub fn enforce_zero_pii_payload(summary_json: &str, user_prompt: &str) -> Result<(), String> {
    let parsed: serde_json::Value = serde_json::from_str(summary_json)
        .map_err(|e| format!("invalid summary JSON for Copilot bridge: {e}"))?;
    let schema = parsed
        .get("schema")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if schema != "fdai.log_cli_summary.v1" {
        return Err(format!(
            "Copilot bridge only accepts `fdai.log_cli_summary.v1` Zero-PII summaries (got `{schema}`)"
        ));
    }
    crate::copilot_bridge_guard::check_zero_pii_text("summary JSON", summary_json)?;
    crate::copilot_bridge_guard::check_zero_pii_text("prompt", user_prompt)?;
    Ok(())
}

#[must_use]
pub fn prompt_budget_for_cli_path(cli_path: &str) -> usize {
    if is_windows_batch_shim_path(cli_path) {
        MAX_WINDOWS_CMD_SHIM_PROMPT_BYTES
    } else {
        MAX_COPILOT_PROMPT_BYTES
    }
}

#[must_use]
pub fn build_advisory_prompt(summary_json: &str, user_question: Option<&str>) -> String {
    build_advisory_prompt_with_budget(summary_json, user_question, MAX_COPILOT_PROMPT_BYTES)
}

#[must_use]
pub fn build_advisory_prompt_with_budget(
    summary_json: &str,
    user_question: Option<&str>,
    max_bytes: usize,
) -> String {
    let question = user_question
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .unwrap_or(
            "Summarize the highest-risk security findings, probable attack progression, and prioritized containment checklist based strictly on this Zero-PII log summary.",
        );
    let mut prompt = format!(
        "You are assisting an SRE/Security operator in ADVISORY-ONLY mode (do NOT execute commands or modify files).\n\
         Analyze the following Zero-PII FDAI security log summary (`fdai.log_cli_summary.v1`) and answer concisely in the operator's language.\n\n\
         Operator question:\n{question}\n\n\
         Zero-PII Log Summary JSON:\n{summary_json}\n"
    );
    let trailer = "\n[summary truncated to prompt budget]\n";
    if prompt.len() > max_bytes {
        let mut end = max_bytes.saturating_sub(trailer.len());
        while end > 0 && !prompt.is_char_boundary(end) {
            end -= 1;
        }
        prompt.truncate(end);
        prompt.push_str(trailer);
    }
    prompt
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopilotAdvisoryResult {
    pub invoked: bool,
    pub backend: Option<CopilotCliBackendKind>,
    pub output: String,
    pub fallback_notice: Option<String>,
}

/// Deterministic argument vector preview used by both command construction and unit tests.
#[must_use]
pub fn build_backend_argv_preview(
    backend: CopilotCliBackendKind,
    cli_path: &str,
    prompt: &str,
) -> Vec<String> {
    let effective_prompt = if is_windows_batch_shim_path(cli_path) {
        sanitize_windows_cmd_shim_prompt(prompt)
    } else {
        prompt.to_string()
    };
    let mut args = Vec::new();
    match backend {
        CopilotCliBackendKind::StandaloneCopilot => {
            args.extend(STANDALONE_ADVISORY_ARGS.iter().map(|s| (*s).to_string()));
            args.push(String::from("-p"));
            args.push(effective_prompt);
        }
        CopilotCliBackendKind::GhCopilotCli => {
            args.push(String::from("copilot"));
            args.push(String::from("--"));
            args.extend(STANDALONE_ADVISORY_ARGS.iter().map(|s| (*s).to_string()));
            args.push(String::from("-p"));
            args.push(effective_prompt);
        }
        CopilotCliBackendKind::GhCopilotExtension => {
            args.push(String::from("copilot"));
            args.push(String::from("explain"));
            args.push(effective_prompt);
        }
        CopilotCliBackendKind::CustomOverride => {
            args.push(String::from("-p"));
            args.push(effective_prompt);
        }
    }
    args
}

fn build_backend_command(backend: CopilotCliBackendKind, cli_path: &str, prompt: &str) -> Command {
    #[cfg(windows)]
    let mut cmd = {
        if is_windows_batch_shim_path(cli_path) {
            let mut c = Command::new("cmd");
            c.args(["/D", "/C", cli_path]);
            c
        } else {
            Command::new(cli_path)
        }
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new(cli_path);

    // Scrub permissive approval env vars so Copilot CLI stays strictly advisory-only.
    cmd.env_remove("COPILOT_ALLOW_ALL");
    cmd.env_remove("COPILOT_ASSISTED_APPROVAL");
    cmd.args(build_backend_argv_preview(backend, cli_path, prompt));
    cmd
}

/// Invoke detected Copilot CLI in bounded, non-interactive, advisory-only mode over a Zero-PII summary.
pub fn run_copilot_advisory(
    mode: CopilotCliMode,
    summary_json: &str,
    user_question: Option<&str>,
    cfg: &CopilotProbeConfig,
    timeout_secs: u64,
) -> Result<CopilotAdvisoryResult, String> {
    if mode == CopilotCliMode::Off {
        return Ok(CopilotAdvisoryResult {
            invoked: false,
            backend: None,
            output: String::new(),
            fallback_notice: None,
        });
    }

    let status = detect_copilot_environment(cfg);
    match mode {
        CopilotCliMode::Auto if !status.ready_for_auto => {
            return Ok(CopilotAdvisoryResult {
                invoked: false,
                backend: status.cli_backend,
                output: String::new(),
                fallback_notice: Some(status.note),
            });
        }
        CopilotCliMode::On if !status.cli_available => {
            return Err(format!(
                "`--copilot on` requested but Copilot CLI is unavailable: {}",
                status.note
            ));
        }
        _ => {}
    }

    let question = user_question.unwrap_or_default();
    enforce_zero_pii_payload(summary_json, question)?;

    let Some(backend) = status.cli_backend else {
        return Err(String::from("Copilot CLI backend unexpectedly missing"));
    };
    let Some(cli_path) = status.cli_path.as_deref() else {
        return Err(String::from("Copilot CLI executable path missing"));
    };
    let prompt = build_advisory_prompt_with_budget(
        summary_json,
        user_question,
        prompt_budget_for_cli_path(cli_path),
    );

    let mut cmd = build_backend_command(backend, cli_path, &prompt);
    let (ok, stdout_str, stderr_str) =
        run_bounded_child(&mut cmd, timeout_secs, MAX_COPILOT_OUTPUT_BYTES)?;

    if !ok {
        return Err(format!(
            "Copilot CLI exited with error: {}",
            if stderr_str.is_empty() {
                stdout_str
            } else {
                stderr_str
            }
        ));
    }

    Ok(CopilotAdvisoryResult {
        invoked: true,
        backend: Some(backend),
        output: stdout_str,
        fallback_notice: None,
    })
}

const COPILOT_HELP: &str = "\
fdaictl copilot - Inspect VS Code GitHub Copilot & Copilot CLI advisory integration

Usage:
  fdaictl copilot status [--output text|json]
  fdaictl copilot --help
";

pub fn run_copilot_cli(args: &[String]) -> Result<String, String> {
    if args.is_empty() || args.iter().any(|a| matches!(a.as_str(), "--help" | "-h" | "help")) {
        return Ok(String::from(COPILOT_HELP));
    }
    let rest = if args[0] == "status" {
        &args[1..]
    } else if args[0].starts_with('-') {
        args
    } else {
        return Err(format!(
            "unknown copilot subcommand `{}` (expected `status`)",
            args[0]
        ));
    };
    let mut json_out = false;
    let mut i = 0_usize;
    while i < rest.len() {
        let arg = rest[i].as_str();
        if let Some(fmt) = arg.strip_prefix("--output=") {
            match fmt {
                "json" => json_out = true,
                "text" => json_out = false,
                other => {
                    return Err(format!(
                        "invalid --output value `{other}` (expected `text` or `json`)"
                    ))
                }
            }
            i += 1;
            continue;
        }
        match arg {
            "--output" => {
                i += 1;
                let Some(fmt) = rest.get(i).map(String::as_str) else {
                    return Err(String::from("--output requires `text` or `json`"));
                };
                match fmt {
                    "json" => json_out = true,
                    "text" => json_out = false,
                    other => {
                        return Err(format!(
                            "invalid --output value `{other}` (expected `text` or `json`)"
                        ))
                    }
                }
            }
            "--json" => json_out = true,
            other => {
                return Err(format!(
                    "unknown option `{other}` for `fdaictl copilot status`"
                ))
            }
        }
        i += 1;
    }

    let status = detect_copilot_environment(&CopilotProbeConfig::from_env());
    if json_out {
        serde_json::to_string_pretty(&status)
            .map_err(|e| format!("failed to serialize copilot status: {e}"))
    } else {
        let mut lines = vec![
            format!("VS Code Session     : {}", status.vscode_session_detected),
            format!(
                "Copilot Extension   : {}",
                status.vscode_copilot_extension_installed
            ),
            format!("Copilot CLI Found   : {}", status.cli_available),
            format!(
                "CLI Backend         : {}",
                status
                    .cli_backend
                    .map_or("none", CopilotCliBackendKind::as_str)
            ),
            format!(
                "CLI Path            : {}",
                status.cli_path.as_deref().unwrap_or("none")
            ),
            format!("Ready for --copilot auto : {}", status.ready_for_auto),
            String::from("Authority Boundary  : advisory-only (Zero-PII)"),
            format!("Note                : {}", status.note),
        ];
        if !status.vscode_signals.is_empty() {
            lines.push(format!(
                "VS Code Signals     : {}",
                status.vscode_signals.join(", ")
            ));
        }
        Ok(lines.join("\n"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn valid_zero_pii_summary() -> &'static str {
        r#"{"schema":"fdai.log_cli_summary.v1","signals_emitted":2,"max_score_x100":8700,"category_counts":{"impossible_travel":1,"oauth_consent_spike":1}}"#
    }

    #[test]
    fn zero_pii_guard_blocks_punctuation_email_short_zone_mapped_ipv6_and_secrets() {
        enforce_zero_pii_payload(valid_zero_pii_summary(), "Explain top threats")
            .expect("clean Zero-PII summary must pass");

        assert!(enforce_zero_pii_payload(valid_zero_pii_summary(), "Check alice@contoso.com.").is_err());
        assert!(enforce_zero_pii_payload(valid_zero_pii_summary(), "mailto:bob@example.org?").is_err());

        assert!(enforce_zero_pii_payload(valid_zero_pii_summary(), "src 203.0.113.42").is_err());
        assert!(enforce_zero_pii_payload(valid_zero_pii_summary(), "loopback ::1").is_err());
        assert!(enforce_zero_pii_payload(valid_zero_pii_summary(), "link fe80::1%eth0").is_err());
        assert!(enforce_zero_pii_payload(valid_zero_pii_summary(), "mapped ::ffff:192.0.2.1").is_err());

        let lower_pem = ["-----", "begin rsa ", "private ", "key-----"].concat();
        assert!(enforce_zero_pii_payload(valid_zero_pii_summary(), &lower_pem).is_err());
        assert!(enforce_zero_pii_payload(
            valid_zero_pii_summary(),
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijk123456"
        )
        .is_err());
        assert!(enforce_zero_pii_payload(
            valid_zero_pii_summary(),
            "token ghp_1234567890abcdef123456"
        )
        .is_err());
        assert!(enforce_zero_pii_payload(
            valid_zero_pii_summary(),
            "https://acct.blob.core.windows.net/c?sv=2024&se=2026&sig=abc123"
        )
        .is_err());
        assert!(enforce_zero_pii_payload(
            valid_zero_pii_summary(),
            "Authorization: Bearer abcdefghijklmnopqrstuvwxyz12345"
        )
        .is_err());

        let with_ts = r#"{"schema":"fdai.log_cli_summary.v1","generated_at_utc":"2026-10-01T12:34:56Z"}"#;
        enforce_zero_pii_payload(with_ts, "").expect("ISO timestamp must not trip IPv6 guard");

        assert!(enforce_zero_pii_payload(r#"{"schema":"raw.logs.v1"}"#, "").is_err());
    }

    #[test]
    fn windows_cmd_shim_sanitizer_and_advisory_only_backend_argv_hold() {
        assert_eq!(
            prompt_budget_for_cli_path("C:\\tools\\copilot.cmd"),
            MAX_WINDOWS_CMD_SHIM_PROMPT_BYTES
        );
        let hostile = "line1\nline2 & calc.exe | echo %PATH% > out.txt ^ !SECRET! \"quoted\"";
        let clean = sanitize_windows_cmd_shim_prompt(hostile);
        assert!(!clean.contains('\n'));
        assert!(!clean.contains('\r'));
        assert!(!clean.contains('&'));
        assert!(!clean.contains('|'));
        assert!(!clean.contains('%'));
        assert!(!clean.contains('>'));
        assert!(!clean.contains('<'));
        assert!(!clean.contains('^'));
        assert!(!clean.contains('!'));
        assert!(!clean.contains('"'));

        let standalone = build_backend_argv_preview(
            CopilotCliBackendKind::StandaloneCopilot,
            "/usr/local/bin/copilot",
            "hello",
        );
        assert!(standalone.iter().any(|a| a == "--silent"));
        assert!(standalone.iter().any(|a| a == "--disable-builtin-mcps"));
        assert!(standalone.iter().any(|a| a == "--deny-tool=shell"));
        assert!(standalone.iter().any(|a| a == "--deny-tool=write"));
        assert!(standalone.iter().any(|a| a == "--deny-tool=read"));
        assert!(standalone.iter().any(|a| a == "--deny-tool=memory"));
        assert!(standalone.iter().any(|a| a == "--deny-tool=url"));

        let gh_modern = build_backend_argv_preview(
            CopilotCliBackendKind::GhCopilotCli,
            "C:\\Program Files\\GitHub CLI\\gh.cmd",
            hostile,
        );
        assert_eq!(gh_modern[0], "copilot");
        assert_eq!(gh_modern[1], "--");
        assert!(gh_modern.iter().any(|a| a == "--silent"));
        let last = gh_modern.last().unwrap();
        assert!(!last.contains('&') && !last.contains('\n'));
    }

    #[test]
    fn detects_vscode_extension_and_handles_auto_fallback_and_cli_options() {
        let tmp = env::temp_dir().join(format!("fdai_copilot_ext_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("github.copilot-chat-0.25.0")).unwrap();

        let cfg = CopilotProbeConfig {
            env_override: Some(vec![
                (String::from("VSCODE_CWD"), String::from("/workspace")),
                (String::from("VSCODE_EXTENSIONS"), tmp.display().to_string()),
                (String::from("PATH"), String::from("/nonexistent-empty-path")),
            ]),
            extension_roots_override: None,
            explicit_cli_bin_override: None,
            skip_gh_extension_exec_check: true,
        };
        let status = detect_copilot_environment(&cfg);
        assert!(status.vscode_session_detected);
        assert!(status.vscode_copilot_extension_installed);
        assert!(!status.cli_available);
        assert!(!status.ready_for_auto);

        let auto_res = run_copilot_advisory(
            CopilotCliMode::Auto,
            valid_zero_pii_summary(),
            None,
            &cfg,
            5,
        )
        .expect("auto mode must degrade gracefully when CLI absent");
        assert!(!auto_res.invoked);
        assert!(auto_res.fallback_notice.is_some());

        let on_err = run_copilot_advisory(
            CopilotCliMode::On,
            valid_zero_pii_summary(),
            None,
            &cfg,
            5,
        )
        .expect_err("explicit --copilot on must error when CLI absent");
        assert!(on_err.contains("unavailable"));

        let out_json = run_copilot_cli(&[String::from("status"), String::from("--output=json")])
            .expect("status --output=json must succeed");
        assert!(out_json.contains("fdai.cli-copilot-status.v1"));
        assert!(run_copilot_cli(&[String::from("bogus")]).is_err());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn invokes_mock_copilot_cli_in_advisory_mode_and_enforces_timeout() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = env::temp_dir().join(format!("fdai_copilot_mock_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let mock_ok = tmp.join("mock-copilot.sh");
        fs::write(&mock_ok, "#!/bin/sh\necho \"ADVISORY_OK: $2\"\n").unwrap();
        fs::set_permissions(&mock_ok, fs::Permissions::from_mode(0o755)).unwrap();

        let cfg = CopilotProbeConfig {
            env_override: Some(vec![(String::from("TERM_PROGRAM"), String::from("vscode"))]),
            extension_roots_override: Some(vec![]),
            explicit_cli_bin_override: Some(mock_ok.clone()),
            skip_gh_extension_exec_check: true,
        };
        let res = run_copilot_advisory(
            CopilotCliMode::Auto,
            valid_zero_pii_summary(),
            Some("Give 2 priorities"),
            &cfg,
            5,
        )
        .expect("mock Copilot CLI invocation should succeed");
        assert!(res.invoked);
        assert!(res.output.contains("ADVISORY_OK"));
        assert!(res.output.contains("ADVISORY-ONLY"));

        let mock_slow = tmp.join("mock-slow.sh");
        fs::write(&mock_slow, "#!/bin/sh\nsleep 5\n").unwrap();
        fs::set_permissions(&mock_slow, fs::Permissions::from_mode(0o755)).unwrap();
        let slow_cfg = CopilotProbeConfig {
            explicit_cli_bin_override: Some(mock_slow),
            ..cfg
        };
        let err = run_copilot_advisory(
            CopilotCliMode::On,
            valid_zero_pii_summary(),
            None,
            &slow_cfg,
            1,
        )
        .expect_err("slow mock CLI must time out and be killed");
        assert!(err.contains("timed out"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
