// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Process-group lifecycle for Bootstrap deploy scripts: bounded streaming execution with
//! per-stage + overall timeouts, graceful `SIGTERM -> grace -> SIGKILL` termination off the
//! async runtime, child identity capture (pgid + start token) for restart-safe checkpoints, and a
//! process-wide registry so Hub shutdown (`SIGTERM`/`SIGINT`) never orphans a running script.

use super::{parse_stage_marker, redact_log_secrets, ExecCommandSpec, StageProgressEvent};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::process::Command;

const MAX_STREAM_LINE_BYTES: usize = 16 * 1024;
const MAX_COMBINED_LOG_BYTES: usize = 256 * 1024;
/// Grace period between `SIGTERM` and `SIGKILL` for deploy script process groups.
pub const TERMINATE_GRACE_SECS: u64 = 15;
/// Default overall wall-clock budget for one deploy run. The database change alone may take four hours.
pub const DEFAULT_OVERALL_TIMEOUT_SECS: u64 = 19_800;
/// Default budget without any `FDAI_STAGE_*` progress marker (30 min per stage).
pub const DEFAULT_STAGE_TIMEOUT_SECS: u64 = 1800;
const MAX_TIMEOUT_SECS: u64 = 48 * 3600;

/// Bounded execution budgets. `stage_secs` resets on every `FDAI_STAGE_*` marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExecTimeouts {
    pub overall_secs: u64,
    pub stage_secs: Option<u64>,
    pub grace_secs: u64,
}

impl ExecTimeouts {
    /// Single fixed wall-clock budget (no per-stage reset), legacy behaviour.
    #[must_use]
    pub fn fixed(secs: u64) -> Self {
        Self {
            overall_secs: secs.clamp(5, MAX_TIMEOUT_SECS),
            stage_secs: None,
            grace_secs: TERMINATE_GRACE_SECS,
        }
    }

    /// Parses `FDAI_BOOTSTRAP_TIMEOUT_SECS` (overall) and `FDAI_BOOTSTRAP_STAGE_TIMEOUT_SECS`.
    #[must_use]
    pub fn from_env_values(overall: Option<&str>, stage: Option<&str>) -> Self {
        let parse = |v: Option<&str>| {
            v.map(str::trim)
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|n| *n > 0)
        };
        let overall_secs = parse(overall)
            .unwrap_or(DEFAULT_OVERALL_TIMEOUT_SECS)
            .clamp(60, MAX_TIMEOUT_SECS);
        let stage_secs = parse(stage)
            .unwrap_or(DEFAULT_STAGE_TIMEOUT_SECS)
            .clamp(30, MAX_TIMEOUT_SECS)
            .min(overall_secs);
        Self {
            overall_secs,
            stage_secs: Some(stage_secs),
            grace_secs: TERMINATE_GRACE_SECS,
        }
    }

    #[must_use]
    pub fn from_env() -> Self {
        Self::from_env_values(
            std::env::var("FDAI_BOOTSTRAP_TIMEOUT_SECS").ok().as_deref(),
            std::env::var("FDAI_BOOTSTRAP_STAGE_TIMEOUT_SECS").ok().as_deref(),
        )
    }
}

/// Identity of a spawned deploy script process group, persisted in the checkpoint.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildProcessInfo {
    pub pid: u32,
    pub pgid: u32,
    #[serde(default)]
    pub start_token: Option<String>,
    #[serde(default)]
    pub hub_pid: u32,
    #[serde(default)]
    pub started_at: Option<String>,
}

fn registry() -> &'static Mutex<BTreeSet<u32>> {
    static REG: OnceLock<Mutex<BTreeSet<u32>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(BTreeSet::new()))
}

fn register_group(pgid: u32) {
    if let Ok(mut g) = registry().lock() {
        g.insert(pgid);
    }
}

fn unregister_group(pgid: u32) {
    if let Ok(mut g) = registry().lock() {
        g.remove(&pgid);
    }
}

/// Process groups of deploy scripts currently owned by this Hub process.
#[must_use]
pub fn registered_process_groups() -> Vec<u32> {
    registry().lock().map(|g| g.iter().copied().collect()).unwrap_or_default()
}

fn run_kill(args: &[&str]) -> bool {
    std::process::Command::new("kill")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn valid_target_pid(pid: u32) -> Option<i32> {
    if pid <= 1 || pid == std::process::id() {
        return None;
    }
    i32::try_from(pid).ok().filter(|p| *p > 1)
}

/// Sends `sig_name` (`TERM`/`KILL`/`-TERM`) to process group `pgid` (never self / init).
pub fn send_signal_to_pgid(pgid: u32, sig_name: &str) {
    #[cfg(unix)]
    if let Some(p) = valid_target_pid(pgid) {
        let target = format!("-{p}");
        let sig = sig_name.trim_start_matches('-');
        let _ = run_kill(&["-s", sig, "--", &target]);
    }
    #[cfg(not(unix))]
    let _ = (pgid, sig_name);
}

/// True if any process in group `pgid` is still alive.
#[must_use]
pub fn process_group_alive(pgid: u32) -> bool {
    #[cfg(unix)]
    {
        valid_target_pid(pgid).is_some_and(|p| run_kill(&["-0", "--", &format!("-{p}")]))
    }
    #[cfg(not(unix))]
    {
        let _ = pgid;
        false
    }
}

/// True if process `pid` is alive (signal-0 probe).
#[must_use]
pub fn process_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        if pid == std::process::id() {
            return true;
        }
        valid_target_pid(pid).is_some_and(|p| run_kill(&["-0", &p.to_string()]))
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

/// Stable per-boot process start token (`/proc/<pid>/stat` starttime, else `ps -o lstart=`).
#[must_use]
pub fn process_start_token(pid: u32) -> Option<String> {
    if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        let after = stat.rsplit_once(')').map(|(_, rest)| rest)?;
        return after
            .split_whitespace()
            .nth(19)
            .map(|t| format!("proc:{t}"));
    }
    let out = std::process::Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then(|| format!("ps:{text}"))
}

/// Whether a persisted child group is still running (pid reuse is rejected via start token).
#[must_use]
pub fn persisted_child_still_running(info: &ChildProcessInfo) -> bool {
    if info.pgid == 0 || !process_group_alive(info.pgid) {
        return false;
    }
    match (info.start_token.as_deref(), process_start_token(info.pid)) {
        (Some(saved), Some(now)) => saved == now,
        // Leader exited but other group members remain: the pgid cannot be reused yet.
        (_, None) => true,
        (None, Some(_)) => true,
    }
}

/// `SIGTERM`, wait up to `grace`, then `SIGKILL` (blocking; call off the async runtime).
pub fn terminate_group_with_grace_blocking(pgid: u32, grace: Duration) {
    send_signal_to_pgid(pgid, "TERM");
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        if !process_group_alive(pgid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    send_signal_to_pgid(pgid, "KILL");
}

/// Non-blocking graceful termination on a dedicated OS thread.
pub fn spawn_terminate_group_detached(pgid: u32, grace: Duration) {
    let spawned = std::thread::Builder::new()
        .name(format!("fdai-term-{pgid}"))
        .spawn(move || {
            terminate_group_with_grace_blocking(pgid, grace);
            unregister_group(pgid);
        });
    if spawned.is_err() {
        send_signal_to_pgid(pgid, "TERM");
        send_signal_to_pgid(pgid, "KILL");
        unregister_group(pgid);
    }
}

/// Terminates every registered group: `SIGTERM` all, wait up to `grace`, `SIGKILL` survivors.
pub fn terminate_all_registered_groups_blocking(grace: Duration) {
    let groups = registered_process_groups();
    if groups.is_empty() {
        return;
    }
    for g in &groups {
        send_signal_to_pgid(*g, "TERM");
    }
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline && groups.iter().any(|g| process_group_alive(*g)) {
        std::thread::sleep(Duration::from_millis(250));
    }
    for g in &groups {
        if process_group_alive(*g) {
            send_signal_to_pgid(*g, "KILL");
        }
        unregister_group(*g);
    }
}

struct ProcessGroupGuard {
    pgid: Option<u32>,
    grace: Duration,
    stdout_task: Option<tokio::task::JoinHandle<()>>,
    stderr_task: Option<tokio::task::JoinHandle<()>>,
    disarmed: bool,
}

impl ProcessGroupGuard {
    fn new(pid: Option<u32>, grace: Duration) -> Self {
        let pgid = if cfg!(unix) { pid } else { None };
        if let Some(p) = pgid {
            register_group(p);
        }
        Self {
            pgid,
            grace,
            stdout_task: None,
            stderr_task: None,
            disarmed: false,
        }
    }

    fn abort_readers(&mut self) {
        if let Some(t) = self.stdout_task.take() {
            t.abort();
        }
        if let Some(t) = self.stderr_task.take() {
            t.abort();
        }
    }

    fn signal_group(&self, signal: &str) {
        if let Some(pgid) = self.pgid {
            send_signal_to_pgid(pgid, signal);
        }
    }

    /// Graceful, non-blocking termination (used on cancel/abort/drop and reader stalls).
    fn terminate_gracefully(&mut self) {
        self.abort_readers();
        if let Some(pgid) = self.pgid {
            spawn_terminate_group_detached(pgid, self.grace);
        }
        self.disarmed = true;
    }

    fn disarm(&mut self) {
        if let Some(pgid) = self.pgid {
            unregister_group(pgid);
        }
        self.disarmed = true;
    }
}

impl Drop for ProcessGroupGuard {
    fn drop(&mut self) {
        if !self.disarmed {
            self.terminate_gracefully();
        }
    }
}

struct BoundedTailBuffer {
    lines: VecDeque<String>,
    total_bytes: usize,
    max_bytes: usize,
}

impl BoundedTailBuffer {
    fn new(max_bytes: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            total_bytes: 0,
            max_bytes,
        }
    }

    fn push_line(&mut self, mut line: String) {
        if line.len() > self.max_bytes {
            let mut start = line.len() - self.max_bytes;
            while start < line.len() && !line.is_char_boundary(start) {
                start += 1;
            }
            line = line[start..].to_string();
        }
        self.total_bytes = self.total_bytes.saturating_add(line.len());
        self.lines.push_back(line);
        while self.total_bytes > self.max_bytes {
            if let Some(front) = self.lines.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(front.len());
            } else {
                self.total_bytes = 0;
                break;
            }
        }
    }

    fn snapshot(&self) -> String {
        let mut out = String::with_capacity(self.total_bytes);
        for line in &self.lines {
            out.push_str(line);
        }
        out
    }
}

/// Receives each raw output line while the child runs. Redact it before it leaves the process.
pub type LineObserver = Arc<dyn Fn(&str) + Send + Sync>;

async fn read_bounded_stream<R, F>(
    mut reader: R,
    buf: Arc<Mutex<BoundedTailBuffer>>,
    on_stage: Arc<F>,
    on_line: Option<LineObserver>,
) where
    R: tokio::io::AsyncRead + Unpin,
    F: Fn(StageProgressEvent) + Send + Sync + 'static,
{
    use tokio::io::AsyncReadExt as _;

    let mut chunk = [0u8; 4096];
    let mut line_bytes: Vec<u8> = Vec::with_capacity(512);
    let mut line_truncated = false;
    let mut skip_next_lf = false;

    let flush_line = |bytes: &mut Vec<u8>, truncated: &mut bool| {
        if bytes.is_empty() && !*truncated {
            return;
        }
        let mut text = String::from_utf8_lossy(bytes).into_owned();
        if *truncated {
            text.push_str("...[line truncated]");
        }
        text.push('\n');
        if let Some(ev) = parse_stage_marker(&text) {
            on_stage(ev);
        }
        if let Some(observe) = &on_line {
            observe(&text);
        }
        if let Ok(mut guard) = buf.lock() {
            guard.push_line(text);
        }
        bytes.clear();
        *truncated = false;
    };

    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => {
                flush_line(&mut line_bytes, &mut line_truncated);
                break;
            }
            Ok(n) => {
                for &b in &chunk[..n] {
                    if skip_next_lf {
                        skip_next_lf = false;
                        if b == b'\n' {
                            continue;
                        }
                    }
                    if b == b'\n' || b == b'\r' {
                        if b == b'\r' {
                            skip_next_lf = true;
                        }
                        flush_line(&mut line_bytes, &mut line_truncated);
                    } else if line_bytes.len() < MAX_STREAM_LINE_BYTES {
                        line_bytes.push(b);
                    } else {
                        line_truncated = true;
                    }
                }
            }
        }
    }
}

fn redact_serial(raw: String, serial: Option<&str>) -> String {
    match serial {
        Some(v) if !v.is_empty() => raw
            .replace(v, "[redacted]")
            .replace(&v.to_ascii_lowercase(), "[redacted]"),
        _ => raw,
    }
}

/// Legacy single-budget streaming executor (kept for existing callers).
pub async fn run_exec_spec_streaming<F>(
    spec: &ExecCommandSpec,
    timeout_secs: u64,
    serial: Option<String>,
    on_stage: F,
) -> (i32, String, Option<String>)
where
    F: Fn(StageProgressEvent) + Send + Sync + 'static,
{
    run_exec_spec_streaming_with(spec, ExecTimeouts::fixed(timeout_secs), serial, on_stage, |_| {})
        .await
}

enum TimeoutKind {
    Overall(u64),
    Stage(u64),
}

/// Streaming executor with per-stage + overall budgets and a spawn callback that receives the
/// child's process-group identity (for checkpoint persistence).
pub async fn run_exec_spec_streaming_with<F, S>(
    spec: &ExecCommandSpec,
    timeouts: ExecTimeouts,
    serial: Option<String>,
    on_stage: F,
    on_spawn: S,
) -> (i32, String, Option<String>)
where
    F: Fn(StageProgressEvent) + Send + Sync + 'static,
    S: FnOnce(ChildProcessInfo),
{
    run_exec_spec_observed(spec, timeouts, serial, on_stage, on_spawn, None).await
}

/// The same executor, which also hands every output line to `on_line`.
pub async fn run_exec_spec_observed<F, S>(
    spec: &ExecCommandSpec,
    timeouts: ExecTimeouts,
    serial: Option<String>,
    on_stage: F,
    on_spawn: S,
    on_line: Option<LineObserver>,
) -> (i32, String, Option<String>)
where
    F: Fn(StageProgressEvent) + Send + Sync + 'static,
    S: FnOnce(ChildProcessInfo),
{
    use tokio::io::AsyncWriteExt as _;

    let mut cmd = Command::new(&spec.script_path);
    cmd.env("AZURE_EXTENSION_USE_DYNAMIC_INSTALL", "yes_without_prompt");
    cmd.env("AZURE_CORE_NO_COLOR", "true");
    // Tests use the real script without Azure.
    #[cfg(test)]
    cmd.env("FDAI_SKIP_PLAN_CHECK", "1");
    // The script checks the image signatures with this program. It is often not on PATH.
    if std::env::var_os("FDAI_ENROLLMENT_HELPER").is_none() {
        if let Ok(helper) = crate::hub_update_exec::hub_program() {
            cmd.env("FDAI_ENROLLMENT_HELPER", helper);
        }
    }
    if serial.is_some() {
        if spec.dry_run {
            return (
                1,
                "Customer enrollment requires live approval.".into(),
                Some("enrollment_requires_live".into()),
            );
        }
        let Ok(helper) = crate::hub_update_exec::hub_program() else {
            return (
                1,
                "Customer enrollment helper unavailable.".into(),
                Some("enrollment_helper_unavailable".into()),
            );
        };
        cmd.env("FDAI_ENROLLMENT_HELPER", helper);
    }
    cmd.args(&spec.argv)
        .stdin(if serial.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = {
        let mut attempt = 0u8;
        loop {
            match cmd.spawn() {
                Ok(c) => break c,
                Err(err) if err.raw_os_error() == Some(26) && attempt < 6 => {
                    attempt = attempt.saturating_add(1);
                    tokio::time::sleep(Duration::from_millis(15)).await;
                }
                Err(err) => {
                    return (
                        127,
                        redact_log_secrets(&format!("failed_to_spawn_executor: {err}")),
                        Some(String::from("executor_spawn_failed")),
                    );
                }
            }
        }
    };

    let grace = Duration::from_secs(timeouts.grace_secs.max(1));
    let mut pg_guard = ProcessGroupGuard::new(child.id(), grace);
    if let Some(pid) = child.id() {
        on_spawn(ChildProcessInfo {
            pid,
            pgid: pid,
            start_token: process_start_token(pid),
            hub_pid: std::process::id(),
            started_at: Some(crate::hub_state::format_unix_rfc3339(
                crate::hub_state::now_unix_secs(),
            )),
        });
    }

    if let Some(serial_val) = serial.as_deref() {
        let Some(mut input) = child.stdin.take() else {
            return (
                1,
                "Customer enrollment input unavailable.".into(),
                Some("enrollment_input_unavailable".into()),
            );
        };
        match tokio::time::timeout(Duration::from_secs(2), input.write_all(serial_val.as_bytes()))
            .await
        {
            Ok(Ok(())) => {}
            _ => {
                return (
                    1,
                    "Could not deliver the private installation serial.".into(),
                    Some("enrollment_input_failed".into()),
                );
            }
        }
        drop(input);
    }

    let combined = Arc::new(Mutex::new(BoundedTailBuffer::new(MAX_COMBINED_LOG_BYTES)));
    let started = Instant::now();
    let last_progress_ms = Arc::new(AtomicU64::new(0));
    let progress_bg = Arc::clone(&last_progress_ms);
    let on_stage = Arc::new(move |ev: StageProgressEvent| {
        let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        progress_bg.store(elapsed, Ordering::SeqCst);
        on_stage(ev);
    });

    pg_guard.stdout_task = child.stdout.take().map(|out| {
        let buf = Arc::clone(&combined);
        let cb = Arc::clone(&on_stage);
        tokio::spawn(read_bounded_stream(out, buf, cb, on_line.clone()))
    });
    pg_guard.stderr_task = child.stderr.take().map(|err_io| {
        let buf = Arc::clone(&combined);
        let cb = Arc::clone(&on_stage);
        tokio::spawn(read_bounded_stream(err_io, buf, cb, on_line))
    });

    let overall = Duration::from_secs(timeouts.overall_secs.clamp(5, MAX_TIMEOUT_SECS));
    let wait_res = loop {
        let overall_deadline = started + overall;
        let stage_deadline = timeouts.stage_secs.map(|s| {
            started
                + Duration::from_millis(last_progress_ms.load(Ordering::SeqCst))
                + Duration::from_secs(s.max(1))
        });
        let deadline = stage_deadline.map_or(overall_deadline, |d| d.min(overall_deadline));
        match tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), child.wait()).await {
            Ok(res) => break Ok(res),
            Err(_) => {
                let now = Instant::now();
                if now >= overall_deadline {
                    break Err(TimeoutKind::Overall(overall.as_secs()));
                }
                if let Some(s) = timeouts.stage_secs {
                    let progress_at = started
                        + Duration::from_millis(last_progress_ms.load(Ordering::SeqCst));
                    if now >= progress_at + Duration::from_secs(s.max(1)) {
                        break Err(TimeoutKind::Stage(s));
                    }
                }
            }
        }
    };
    match wait_res {
        Ok(Ok(status)) => {
            let mut readers_timed_out = false;
            for t in [pg_guard.stdout_task.take(), pg_guard.stderr_task.take()]
                .into_iter()
                .flatten()
            {
                if tokio::time::timeout(Duration::from_secs(2), t).await.is_err() {
                    readers_timed_out = true;
                }
            }
            if readers_timed_out {
                pg_guard.terminate_gracefully();
            } else {
                pg_guard.disarm();
            }
            let code = status.code().unwrap_or(1);
            let raw = combined.lock().map(|g| g.snapshot()).unwrap_or_default();
            let sanitized = redact_log_secrets(&redact_serial(raw, serial.as_deref()));
            let err_code = (code != 0).then(|| format!("executor_exit_{code}"));
            (code, sanitized, err_code)
        }
        Ok(Err(err)) => {
            pg_guard.terminate_gracefully();
            (
                1,
                redact_log_secrets(&format!("executor_wait_failed: {err}")),
                Some(String::from("executor_wait_failed")),
            )
        }
        Err(kind) => {
            pg_guard.signal_group("-TERM");
            let _ = tokio::time::timeout(grace, child.wait()).await;
            pg_guard.signal_group("-KILL");
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_millis(500), child.wait()).await;
            pg_guard.abort_readers();
            pg_guard.disarm();
            let mut partial = redact_serial(
                combined.lock().map(|g| g.snapshot()).unwrap_or_default(),
                serial.as_deref(),
            );
            if !partial.is_empty() && !partial.ends_with('\n') {
                partial.push('\n');
            }
            partial.push_str(&match kind {
                TimeoutKind::Overall(secs) => format!(
                    "Bootstrap execution exceeded bounded wall-clock timeout ({secs}s overall budget, FDAI_BOOTSTRAP_TIMEOUT_SECS) and was terminated (SIGTERM, {}s grace, SIGKILL).",
                    grace.as_secs()
                ),
                TimeoutKind::Stage(secs) => format!(
                    "Bootstrap execution exceeded bounded wall-clock timeout (no FDAI_STAGE_* progress for {secs}s, FDAI_BOOTSTRAP_STAGE_TIMEOUT_SECS) and was terminated (SIGTERM, {}s grace, SIGKILL).",
                    grace.as_secs()
                ),
            });
            (
                124,
                redact_log_secrets(&partial),
                Some(String::from("executor_timeout")),
            )
        }
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn write_script(body: &str) -> (std::sync::Arc<crate::hub_bootstrap_assets::MaterializedAssetRoot>, std::path::PathBuf) {
        let root = crate::hub_bootstrap_assets::materialize_assets_into_new_root(&[
            crate::hub_bootstrap_assets::EmbeddedBootstrapAsset {
                rel_path: "run.sh",
                bytes: Box::leak(body.to_string().into_bytes().into_boxed_slice()),
                mode: 0o700,
            },
        ])
        .expect("root");
        let p = root.path().join("run.sh");
        (root, p)
    }

    #[test]
    fn timeouts_parse_env_with_defaults_and_clamps() {
        let d = ExecTimeouts::from_env_values(None, None);
        assert_eq!(d.overall_secs, DEFAULT_OVERALL_TIMEOUT_SECS);
        assert_eq!(d.stage_secs, Some(DEFAULT_STAGE_TIMEOUT_SECS));
        assert!(d.grace_secs >= 15);
        let c = ExecTimeouts::from_env_values(Some("600"), Some("9999"));
        assert_eq!(c.overall_secs, 600);
        assert_eq!(c.stage_secs, Some(600), "stage budget never exceeds overall");
        let bad = ExecTimeouts::from_env_values(Some("abc"), Some("0"));
        assert_eq!(bad.overall_secs, DEFAULT_OVERALL_TIMEOUT_SECS);
        assert_eq!(bad.stage_secs, Some(DEFAULT_STAGE_TIMEOUT_SECS));
    }

    #[tokio::test]
    async fn stage_markers_reset_per_stage_timer_and_stall_times_out() {
        let (_root, script) = write_script(
            "#!/bin/sh\nfor s in a b c d; do echo FDAI_STAGE_START=$s; sleep 1; done\necho done\n",
        );
        let spec = ExecCommandSpec {
            script_path: script.clone(),
            argv: vec![],
            dry_run: true,
            asset_root: None,
        };
        let t = ExecTimeouts {
            overall_secs: 30,
            stage_secs: Some(2),
            grace_secs: 1,
        };
        let spawned = Arc::new(Mutex::new(None));
        let sp = Arc::clone(&spawned);
        let (code, log, err) = run_exec_spec_streaming_with(&spec, t, None, |_| {}, move |info| {
            *sp.lock().unwrap() = Some(info);
        })
        .await;
        assert_eq!(code, 0, "markers every 1s must keep a 2s stage budget alive: {log}");
        assert!(err.is_none());
        let info = spawned.lock().unwrap().clone().expect("spawn info");
        assert_eq!(info.pid, info.pgid);
        assert_eq!(info.hub_pid, std::process::id());
        assert!(registered_process_groups().iter().all(|g| *g != info.pgid));

        let (_root2, stall) = write_script("#!/bin/sh\necho FDAI_STAGE_START=a\nsleep 30\n");
        let spec2 = ExecCommandSpec { script_path: stall, ..spec };
        let started = Instant::now();
        let (code2, log2, err2) = run_exec_spec_streaming_with(&spec2, t, None, |_| {}, |_| {}).await;
        assert_eq!(code2, 124);
        assert_eq!(err2.as_deref(), Some("executor_timeout"));
        assert!(log2.contains("no FDAI_STAGE_* progress for 2s"), "{log2}");
        assert!(started.elapsed() < Duration::from_secs(15));
    }

    #[tokio::test]
    async fn the_script_always_learns_where_the_hub_program_is() {
        let (_root, script) = write_script("#!/bin/sh\necho \"helper=$FDAI_ENROLLMENT_HELPER\"\n");
        let spec = ExecCommandSpec { script_path: script, argv: vec![], dry_run: false, asset_root: None };
        let t = ExecTimeouts { overall_secs: 30, stage_secs: None, grace_secs: 1 };
        // No customer serial is given: the image signatures still have to be checked.
        let (code, log, _) = run_exec_spec_streaming_with(&spec, t, None, |_| {}, |_| {}).await;
        assert_eq!(code, 0, "{log}");
        let expected = std::env::var("FDAI_ENROLLMENT_HELPER")
            .unwrap_or_else(|_| std::env::current_exe().expect("exe").display().to_string());
        assert!(log.contains(&format!("helper={expected}")), "{log}");
    }

    #[test]
    fn graceful_group_termination_and_liveness_probes() {
        use std::os::unix::process::CommandExt as _;
        let child = std::process::Command::new("sh")
            .args(["-c", "trap '' TERM; sleep 30"])
            .process_group(0)
            .spawn()
            .expect("spawn");
        let pid = child.id();
        std::thread::sleep(Duration::from_millis(200));
        assert!(process_group_alive(pid));
        let info = ChildProcessInfo {
            pid,
            pgid: pid,
            start_token: process_start_token(pid),
            hub_pid: 1,
            started_at: None,
        };
        assert!(persisted_child_still_running(&info));
        let reused = ChildProcessInfo {
            start_token: Some(String::from("proc:0")),
            ..info.clone()
        };
        if info.start_token.is_some() {
            assert!(!persisted_child_still_running(&reused), "start-token mismatch means pid reuse");
        }
        let started = Instant::now();
        terminate_group_with_grace_blocking(pid, Duration::from_millis(600));
        let mut child = child;
        let _ = child.wait();
        assert!(started.elapsed() >= Duration::from_millis(500), "TERM-ignoring group waits for grace");
        // The killed `sleep` stays visible until init reaps it, which can lag on a busy host.
        let reap_deadline = Instant::now() + Duration::from_secs(5);
        while process_group_alive(pid) && Instant::now() < reap_deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!process_group_alive(pid));
        assert!(!process_group_alive(std::process::id()), "never signal own group");
    }
}
