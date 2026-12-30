// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps the whole output of each run in one file and writes a report that explains the run.
//!
//! The session holds only the newest output and is lost when the Hub stops. These files stay in
//! `install-logs/` beside the Hub state: `<time>-<resource group>-<job>.log` with every line, and the same
//! name with `.report.md`. The report is made from the log file alone, so it also works for a run whose Hub
//! was stopped. Secrets are removed. Names and addresses stay, because an engineer needs them.

use super::*;
use crate::hub_bootstrap_exec::{redact_log_secrets, LineObserver};
use crate::hub_bootstrap_run_report::render_report;
use std::io::Write as _;
use std::path::{Path, PathBuf};

const DIR_NAME: &str = "install-logs";
/// Runs whose files are kept. Older ones are deleted when a new run starts.
const MAX_RUNS: usize = 40;
const MAX_LOG_BYTES: u64 = 24 * 1024 * 1024;

struct Inner {
    file: std::fs::File,
    stage: String,
    written: u64,
    in_private_key: bool,
}

/// The log file of one run.
pub(super) struct RunLog {
    path: PathBuf,
    started: std::time::Instant,
    secret: Option<String>,
    inner: std::sync::Mutex<Inner>,
    finished: std::sync::atomic::AtomicBool,
}

fn directory(checkpoint_path: Option<&Path>) -> Option<PathBuf> {
    let parent = checkpoint_path?.parent()?;
    Some(if parent.as_os_str().is_empty() { PathBuf::from(DIR_NAME) } else { parent.join(DIR_NAME) })
}

/// Log files, oldest first. Their names start with the time.
fn log_files(dir: &Path) -> Vec<PathBuf> {
    // fdai-ignore: fdai-ql/rust-path-traversal reason=the folder is beside the state file of the operator, never request data
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "log"))
        .collect();
    out.sort();
    out
}

fn report_path(log: &Path) -> PathBuf {
    log.with_extension("report.md")
}

fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    opts.open(path)
}

/// The inputs of a run as `# key: value` lines. `render_report` reads them again.
fn header(kind: &str, job_id: &str, plan: &resume::RetainedExecutionPlan, command: &str) -> String {
    let text = |v: &Option<String>| v.clone().filter(|v| !v.is_empty()).unwrap_or_else(|| String::from("-"));
    let hub = plan.install_target == "lifecycle-hub";
    let mut rows: Vec<(&str, String)> = vec![
        ("run", kind.to_string()),
        ("job", job_id.to_string()),
        ("started", format_unix_rfc3339(now_unix_secs())),
        ("hub", crate::hub_build_info().build_label),
        ("target", plan.install_target.clone()),
        ("subscription", text(&plan.subscription_id)),
        ("resource group", plan.resource_group.clone()),
        ("region", plan.region.clone()),
        ("runtime", format!("{} + {}", plan.runtime_platform, plan.database_placement)),
        ("version", if hub { text(&plan.hub_image) } else { format!("{} (channel {})", text(&plan.release_version), text(&plan.release_channel)) }),
        ("edition", if hub { String::from("-") } else { plan.edition.clone() }),
        ("network", plan.network_access_mode.clone()),
        ("vnet", format!("{} {}", text(&plan.vnet_name), text(&plan.vnet_cidr))),
        ("egress", plan.egress.plan_summary(&plan.network_access_mode).unwrap_or_else(|| String::from("-"))),
        ("private dns", format!("{} {}", plan.private_dns_mode, text(&plan.private_dns_resource_group))),
        ("command", command.to_string()),
    ];
    rows.extend(plan.planned_resources.iter().map(|r| ("planned", format!("{} {} ({})", r.key, r.name, r.resource_type))));
    rows.iter().map(|(k, v)| format!("# {k}: {}\n", redact_log_secrets(v).trim().replace('\n', " "))).collect()
}

impl RunLog {
    /// Starts the file of a run. A Hub without a state directory, or a full disk, gives none: a missing log
    /// never stops an installation.
    pub(super) fn create(
        checkpoint_path: Option<&Path>,
        kind: &str,
        job_id: &str,
        plan: &resume::RetainedExecutionPlan,
        command: &str,
        secret: Option<String>,
    ) -> Option<Arc<Self>> {
        let dir = directory(checkpoint_path)?;
        std::fs::create_dir_all(&dir).ok()?;
        let old = log_files(&dir);
        for path in old.iter().take(old.len().saturating_sub(MAX_RUNS - 1)) {
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_file(report_path(path));
        }
        let stamp: String = format_unix_rfc3339(now_unix_secs()).chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let group: String = plan.resource_group.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(60).collect();
        let path = dir.join(format!("{stamp}-{group}-{job_id}.log"));
        let mut file = create_private(&path).ok()?;
        file.write_all(header(kind, job_id, plan, command).as_bytes()).ok()?;
        Some(Arc::new(Self {
            path,
            started: std::time::Instant::now(),
            secret: secret.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            inner: std::sync::Mutex::new(Inner { file, stage: String::from("start"), written: 0, in_private_key: false }),
            finished: std::sync::atomic::AtomicBool::new(false),
        }))
    }

    pub(super) fn path(&self) -> String {
        self.path.display().to_string()
    }

    /// Writes one output line with its time and stage.
    pub(super) fn line(&self, raw: &str) {
        let Ok(mut inner) = self.inner.lock() else { return };
        if raw.contains("-----BEGIN ") && raw.contains("PRIVATE KEY") {
            inner.in_private_key = true;
        }
        if inner.in_private_key {
            inner.in_private_key = !raw.contains("-----END ");
            return;
        }
        let masked = match self.secret.as_deref() {
            Some(s) => raw.replace(s, "[REDACTED]").replace(&s.to_ascii_lowercase(), "[REDACTED]"),
            None => raw.to_string(),
        };
        let clean = redact_log_secrets(&masked);
        let clean = clean.trim_end();
        if clean.trim().is_empty() || inner.written > MAX_LOG_BYTES {
            return;
        }
        // A rerun skips the stages that are complete. Without them, every later line would carry the name of an old stage.
        let marker = clean.trim();
        if let Some(stage) = marker.strip_prefix("FDAI_STAGE_START=").or_else(|| marker.strip_prefix("FDAI_STAGE_SKIPPED=")) {
            inner.stage = stage.to_string();
        }
        let row = format!("{} {:>5}s {} | {clean}\n", format_unix_rfc3339(now_unix_secs()), self.started.elapsed().as_secs(), inner.stage);
        inner.written += row.len() as u64;
        let _ = inner.file.write_all(row.as_bytes());
    }

    /// Writes the result and the report.
    pub(super) fn finish(&self, result: &str, code: i32, cause: Option<&str>) {
        if self.finished.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        if let Ok(mut inner) = self.inner.lock() {
            let cause = cause.map(|c| redact_log_secrets(c).trim().replace('\n', " ")).filter(|c| !c.is_empty());
            let _ = write!(
                inner.file,
                "# finished: {}\n# seconds: {}\n# result: {result} (exit code {code})\n",
                format_unix_rfc3339(now_unix_secs()),
                self.started.elapsed().as_secs(),
            );
            if let Some(cause) = cause {
                let _ = writeln!(inner.file, "# cause: {cause}");
            }
            let _ = inner.file.sync_all();
        }
        write_report(&self.path);
    }
}

/// A stopped run drops its task, and with it the last owner of the log, without calling `finish`.
impl Drop for RunLog {
    fn drop(&mut self) {
        self.finish("stopped before the script ended", -1, None);
    }
}

/// Makes the report from the log file and stores it beside the log. Returns the report.
fn write_report(log: &Path) -> Option<String> {
    // fdai-ignore: fdai-ql/rust-path-traversal reason=the path is a file that the Hub made or listed in its own log folder; the request only selects one of them by its name
    let report = render_report(&std::fs::read_to_string(log).ok()?); // fdai-ignore: fdai-ql/path-traversal reason=the request only picks one of the files that the Hub listed in its own log folder
    let target = report_path(log);
    let _ = checkpoint::write_private_atomic(&target, report.as_bytes());
    Some(report)
}

/// The observer `inner`, which also gets every line into the file.
pub(super) fn recording(log: Option<Arc<RunLog>>, inner: LineObserver) -> LineObserver {
    let Some(log) = log else { return inner };
    Arc::new(move |raw: &str| {
        log.line(raw);
        inner(raw);
    })
}

/// `GET /setup/api/install-log?part=report|log`: the newest run, or the run in `job`.
pub(super) async fn handle_install_log(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
    fdai_http_runtime::axum::extract::Query(q): fdai_http_runtime::axum::extract::Query<std::collections::BTreeMap<String, String>>,
) -> Response {
    if let Err((status, code)) = check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode()) {
        return json_resp(status, &json!({"error": code}));
    }
    let job = q.get("job").cloned().unwrap_or_default();
    let whole = q.get("part").is_some_and(|p| p == "log");
    let dir = directory(ctx.checkpoint_path.as_deref());
    let found = tokio::task::spawn_blocking(move || {
        let path = log_files(&dir?).into_iter().rev().find(|p| job.is_empty() || p.file_stem().is_some_and(|n| n.to_string_lossy().ends_with(&job)))?;
        let name = path.file_stem()?.to_string_lossy().into_owned();
        // A run that still works, or whose Hub was stopped, has no stored report yet.
        let report = write_report(&path)?;
        // fdai-ignore: fdai-ql/rust-path-traversal reason=the path is a file that the Hub made or listed in its own log folder; the request only selects one of them by its name
        let body = if whole { format!("{report}\n\n---- Complete output ----\n\n{}", std::fs::read_to_string(&path).ok()?) } else { report }; // fdai-ignore: fdai-ql/path-traversal reason=the request only picks one of the files that the Hub listed in its own log folder
        Some((name, body))
    });
    let Ok(Some((name, body))) = found.await else {
        return json_resp(StatusCode::NOT_FOUND, &json!({"error": "no_install_log"}));
    };
    let mut response = Response::new(fdai_http_runtime::axum::body::Body::from(body));
    let headers = response.headers_mut();
    headers.insert("content-type", HeaderValue::from_static("text/plain; charset=utf-8"));
    headers.insert("cache-control", HeaderValue::from_static("no-store"));
    let extension = if whole { "txt" } else { "report.md" };
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"fdai-{name}.{extension}\"")) {
        headers.insert("content-disposition", value);
    }
    response
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_stored_without_secrets_and_a_stopped_run_still_gets_a_report() {
        let state = std::env::temp_dir().join(format!("fdai-run-log-{}", generate_hex_random(8)));
        let checkpoint = state.join("bootstrap.json");
        let plan = resume::RetainedExecutionPlan { resource_group: String::from("rg-demo"), ..Default::default() };
        let command = "deploy --resource-group rg-demo";
        let start = |job: &str| RunLog::create(Some(&checkpoint), "installation", job, &plan, command, Some(String::from("ABCD-1234"))).unwrap();

        let log = start("job-1");
        log.line("FDAI_STAGE_START=database\n");
        log.line("[deploy-console-azure] serial abcd-1234 password=hunter2secret\n");
        log.line("-----BEGIN PRIVATE KEY-----\n");
        log.line("c2VjcmV0\n");
        log.line("-----END PRIVATE KEY-----\n");
        log.line("[deploy-console-azure] after the key\n");
        log.line("FDAI_STAGE_SKIPPED=workloads_verify\n");
        log.line("[deploy-console-azure] READY\n");
        let path = PathBuf::from(log.path());
        log.finish("succeeded", 0, None);
        log.finish("failed", 1, None);
        drop(log);
        let text = std::fs::read_to_string(&path).unwrap();
        for secret in ["abcd-1234", "hunter2secret", "c2VjcmV0"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        assert!(text.contains("database | [deploy-console-azure] after the key") && text.contains("# result: succeeded (exit code 0)"), "{text}");
        assert!(text.contains(" workloads_verify | [deploy-console-azure] READY"), "{text}");
        assert!(!text.contains("# result: failed"));
        assert!(std::fs::read_to_string(report_path(&path)).unwrap().contains("- Result: succeeded"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
        }

        let stopped = start("job-2");
        let path = PathBuf::from(stopped.path());
        drop(stopped);
        assert!(std::fs::read_to_string(report_path(&path)).unwrap().contains("stopped before the script ended"));
        assert!(RunLog::create(None, "installation", "job-3", &plan, command, None).is_none());
        let _ = std::fs::remove_dir_all(state);
    }
}
