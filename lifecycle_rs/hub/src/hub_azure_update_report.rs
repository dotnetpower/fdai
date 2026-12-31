// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an update leaves behind: every output line in one file, a report made from it, and the changes that
//! a person made by hand since the last run.
//!
//! The screen holds only the newest output and is lost when the Hub stops. These files stay in `update-logs/`
//! beside the Hub state, in the same format as the files of an installation, so one renderer explains both.
//! Secrets are removed. Names and addresses stay, because an engineer needs them.

use crate::hub_azure_update_return::is_return_line;
use crate::hub_azure_update::AzureDirectUpdateJob;
use crate::hub_azure_update_edition::EDITION_PREFIX;
use crate::hub_restore_drill::is_drill_line;
use crate::hub_bootstrap_exec::redact_log_secrets;
use crate::hub_bootstrap_run_report::render_report;
use crate::hub_routes::json_resp;
use crate::hub_state::LifecycleHubState;
use fdai_http_runtime::axum::extract::{Query, State};
use fdai_http_runtime::axum::http::{HeaderValue, StatusCode};
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::format_utc_rfc3339_now;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const DIR_NAME: &str = "update-logs";
const DRILL_RUN: &str = "restore drill";
/// Runs whose files are kept. Older ones are deleted when a new run starts.
const MAX_RUNS: usize = 40;
const MAX_LOG_BYTES: u64 = 24 * 1024 * 1024;
const MAX_MANUAL_CHANGES: usize = 200;
const MANUAL_CHANGE_PREFIX: &str = "FDAI_MANUAL_CHANGE_JSON=";
const DATABASE_PREFIX: &str = "FDAI_DATABASE_JSON=";
const PULL_PREFIX: &str = "FDAI_PULL_JSON=";
const DATABASE_PROGRESS_PREFIX: &str = "FDAI_DB_PROGRESS=";
const MAX_DATABASE_REPORT_BYTES: usize = 64 * 1024;

/// One difference between the installation now and the end of its last installation or update.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AzureManualChange {
    /// `keep`, `replace`, `restore`, `stop` or `info`: what the update does with it.
    pub decision: String,
    /// Kind of the difference. The page has a text for each kind in both languages.
    pub code: String,
    pub name: String,
    pub subject: String,
    pub before: String,
    pub after: String,
    /// Command that repairs it by hand, or nothing.
    pub command: String,
}

/// Whether a line is meant for the Hub and not for a person.
#[must_use]
pub fn is_machine_line(line: &str) -> bool {
    let line = line.trim();
    ["FDAI_STAGE_", "FDAI_RUN_FACT_JSON=", MANUAL_CHANGE_PREFIX, DATABASE_PREFIX, PULL_PREFIX, DATABASE_PROGRESS_PREFIX, EDITION_PREFIX]
        .iter()
        .any(|prefix| line.starts_with(prefix))
        || is_return_line(line)
        || is_drill_line(line)
}

/// Keeps what the script says about the database and the network of the apps: the newest result of each, and how far
/// the change of the database came.
pub fn collect_database(job: &mut AzureDirectUpdateJob, line: &str) {
    let line = line.trim();
    if let Some(raw) = line.strip_prefix(DATABASE_PREFIX) {
        if raw.len() > MAX_DATABASE_REPORT_BYTES {
            return;
        }
        if let Ok(mut value @ Value::Object(_)) = serde_json::from_str::<Value>(raw) {
            // The return point carries the same counts.
            value.as_object_mut().map(|fields| fields.remove("records"));
            job.database = Some(value);
        }
    } else if let Some(raw) = line.strip_prefix(PULL_PREFIX).filter(|raw| raw.len() <= MAX_DATABASE_REPORT_BYTES) {
        if let Ok(value @ Value::Object(_)) = serde_json::from_str::<Value>(raw) {
            job.pull = Some(value);
        }
    } else if let Some((done, total)) = line
        .strip_prefix(DATABASE_PROGRESS_PREFIX)
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|count| count.split_once('/'))
    {
        if let (Ok(done), Ok(total)) = (done.parse::<u32>(), total.parse::<u32>()) {
            job.database_progress = (total > 0 && done <= total).then_some([done, total]);
        }
    }
}

/// Adds the change that `line` reports to `changes`.
pub fn collect_manual_change(changes: &mut Vec<AzureManualChange>, line: &str) {
    let Some(raw) = line.trim().strip_prefix(MANUAL_CHANGE_PREFIX) else { return };
    let Ok(change) = serde_json::from_str::<AzureManualChange>(raw) else { return };
    if !change.code.is_empty() && changes.len() < MAX_MANUAL_CHANGES && !changes.contains(&change) {
        changes.push(change);
    }
}

fn directory(state_path: Option<&Path>) -> Option<PathBuf> {
    let parent = state_path?.parent()?;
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

fn one_line(value: &str) -> String {
    redact_log_secrets(value).trim().replace('\n', " ")
}

fn header(job: &AzureDirectUpdateJob) -> String {
    let rows = [
        (
            "run",
            match &job.drill {
                Some(drill) => format!("{DRILL_RUN} {}", drill.mode),
                None => String::from(if job.dry_run { "update dry run" } else { "update" }),
            },
        ),
        ("job", job.job_id.clone()),
        ("started", job.started_at.clone()),
        ("hub", crate::hub_build_info().build_label),
        ("target", String::from("fdai-console")),
        ("subscription", job.subscription_id.clone().unwrap_or_else(|| String::from("-"))),
        ("resource group", job.resource_group.clone()),
        ("runtime", job.runtime.clone()),
        (
            "version",
            format!("{} (channel {})", job.requested_version.as_deref().unwrap_or("newest"), job.channel),
        ),
        ("components", job.components.join(", ")),
        ("command", job.cli_command.clone()),
    ];
    rows.iter().map(|(k, v)| format!("# {k}: {}\n", one_line(v))).collect()
}

/// The log file of one update. A Hub without a state directory, or a full disk, gives none: a missing log
/// never stops an update.
pub struct UpdateRunLog {
    path: PathBuf,
    file: std::fs::File,
    started: std::time::Instant,
    stage: String,
    written: u64,
    finished: bool,
}

impl UpdateRunLog {
    #[must_use]
    pub fn create(state_path: Option<&Path>, job: &AzureDirectUpdateJob) -> Option<Self> {
        let dir = directory(state_path)?;
        std::fs::create_dir_all(&dir).ok()?;
        let old = log_files(&dir);
        for path in old.iter().take(old.len().saturating_sub(MAX_RUNS - 1)) {
            let _ = std::fs::remove_file(path);
            let _ = std::fs::remove_file(report_path(path));
        }
        let stamp: String = job.started_at.chars().take(19).filter(char::is_ascii_alphanumeric).collect();
        let group: String =
            job.resource_group.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(60).collect();
        let path = dir.join(format!("{stamp}Z-{group}-{}.log", job.job_id));
        let mut file = create_private(&path).ok()?;
        file.write_all(header(job).as_bytes()).ok()?;
        Some(Self { path, file, started: std::time::Instant::now(), stage: String::from("start"), written: 0, finished: false })
    }

    #[must_use]
    pub fn path(&self) -> String {
        self.path.display().to_string()
    }

    /// Writes one output line with its time and stage.
    pub fn line(&mut self, raw: &str) {
        let clean = redact_log_secrets(raw);
        let clean = clean.trim_end();
        if clean.trim().is_empty() || self.written > MAX_LOG_BYTES {
            return;
        }
        if let Some(stage) = clean.trim().strip_prefix("FDAI_STAGE_START=") {
            self.stage = stage.to_string();
        }
        let row = format!("{} {:>5}s {} | {clean}\n", format_utc_rfc3339_now(), self.started.elapsed().as_secs(), self.stage);
        self.written += row.len() as u64;
        let _ = self.file.write_all(row.as_bytes());
    }

    /// Writes the result and the report.
    pub fn finish(&mut self, result: &str, code: i32, cause: Option<&str>) {
        if std::mem::replace(&mut self.finished, true) {
            return;
        }
        let _ = write!(
            self.file,
            "# finished: {}\n# seconds: {}\n# result: {result} (exit code {code})\n",
            format_utc_rfc3339_now(),
            self.started.elapsed().as_secs(),
        );
        if let Some(cause) = cause.map(one_line).filter(|c| !c.is_empty()) {
            let _ = writeln!(self.file, "# cause: {cause}");
        }
        let _ = self.file.sync_all();
        write_report(&self.path);
    }
}

impl Drop for UpdateRunLog {
    fn drop(&mut self) {
        self.finish("stopped before the script ended", -1, None);
    }
}

/// The planned change of each app and the changes made by hand, from the output of the script.
fn plan_sections(log: &str) -> String {
    let mut parts: Vec<BTreeMap<&str, &str>> = Vec::new();
    let mut changes = Vec::new();
    for text in log.lines().filter(|l| !l.starts_with("# ")).filter_map(|l| l.split_once(" | ").map(|(_, t)| t.trim())) {
        collect_manual_change(&mut changes, text);
        if let Some((name, state)) = text.strip_suffix(']').and_then(|t| t.split_once(" [")).filter(|(n, _)| !n.contains(':')) {
            parts.push(BTreeMap::from([("name", name.trim()), ("state", state)]));
        } else if let (Some(part), Some((key, value))) = (parts.last_mut(), text.split_once(" : ")) {
            if matches!(key.trim(), "workload" | "version" | "current" | "target") {
                part.entry(key.trim()).or_insert(value.trim());
            }
        }
    }
    parts.retain(|p| p.contains_key("target"));
    let mut out = format!("## Planned changes: {}\n\n", parts.len());
    for part in &parts {
        let get = |key: &str| part.get(key).copied().unwrap_or("-");
        out += &format!(
            "- {} {} ({}): version {}\n  - from {}\n  - to {}\n",
            get("state"), get("name"), get("workload"), get("version"), get("current"), get("target")
        );
    }
    out += &format!("\n## Changed by hand since the last run: {}\n\n", changes.iter().filter(|c| c.decision != "info").count());
    for c in &changes {
        if c.code == "no_baseline" {
            out += "- No record of an earlier run exists, so changed settings could not be found this time.\n";
            continue;
        }
        let values = if c.before.is_empty() && c.after.is_empty() {
            String::new()
        } else {
            format!(": {} -> {}", if c.before.is_empty() { "none" } else { &c.before }, if c.after.is_empty() { "none" } else { &c.after })
        };
        out += &format!("- {} {} {} {}{values}\n", c.decision.to_uppercase(), c.name, c.code, c.subject);
        for command in c.command.lines() {
            out += &format!("  - repair: `{command}`\n");
        }
    }
    out + "\n"
}

/// The shared report with the parts that only an update has, and without inputs that it does not have.
fn update_report(log: &str) -> String {
    let preview = log.lines().any(|l| l == "# run: update dry run" || l == "# run: update preview");
    let mut inputs = false;
    let mut out = String::new();
    for line in render_report(log).lines() {
        if line.starts_with("## ") {
            inputs = line == "## Inputs";
            if line == "## Stages" {
                out += &plan_sections(log);
            }
        }
        if inputs && line.starts_with("- ") && line.ends_with(": -") {
            continue;
        }
        if preview && line.starts_with("The run ended before the script read") {
            out += "A dry run changes nothing, so there is no new state.\n";
            continue;
        }
        out += line;
        out.push('\n');
    }
    out
}

/// Makes the report from the log file and stores it beside the log. Returns the report.
fn write_report(log: &Path) -> Option<String> {
    let report = update_report(&std::fs::read_to_string(log).ok()?);
    let target = report_path(log);
    let _ = std::fs::remove_file(&target);
    if let Ok(mut file) = create_private(&target) {
        let _ = file.write_all(report.as_bytes());
    }
    Some(report)
}

/// The first and the last lines of a log. The facts of a run stand there, and the output between can be large.
fn log_edges(path: &Path) -> std::io::Result<String> {
    const EDGE: u64 = 16 * 1024;
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut bytes = Vec::new();
    if size <= 2 * EDGE {
        file.read_to_end(&mut bytes)?;
    } else {
        (&mut file).take(EDGE).read_to_end(&mut bytes)?;
        bytes.push(b'\n');
        file.seek(SeekFrom::Start(size - EDGE))?;
        file.take(EDGE).read_to_end(&mut bytes)?;
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The newest stored update, so the page can offer its report after the Hub started again. A restore drill is none.
#[must_use]
pub fn last_run(state_path: Option<&Path>) -> Option<Value> {
    let (path, text) = log_files(&directory(state_path)?).into_iter().rev().find_map(|path| {
        let text = log_edges(&path).ok()?;
        (!text.lines().any(|l| l.starts_with(&format!("# run: {DRILL_RUN}")))).then_some((path, text))
    })?;
    let head: BTreeMap<&str, &str> = text.lines().filter_map(|l| l.strip_prefix("# ")?.split_once(": ")).collect();
    let get = |key: &str| head.get(key).copied().unwrap_or("");
    Some(json!({
        "job_id": get("job"),
        "dry_run": get("run") != "update",
        "resource_group": get("resource group"),
        "started_at": get("started"),
        "result": get("result"),
        "file": path.display().to_string(),
    }))
}

/// `GET /v1/azure-installations/update/log?part=report|log&job=<id>`: the newest run, or the run `job`.
pub async fn handle_get_azure_update_log(
    State(st): State<Arc<LifecycleHubState>>,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    let job = q.get("job").cloned().unwrap_or_default();
    let whole = q.get("part").is_some_and(|p| p == "log");
    let dir = directory(st.state_path.as_deref());
    let found = tokio::task::spawn_blocking(move || {
        let path = log_files(&dir?)
            .into_iter()
            .rev()
            .find(|p| job.is_empty() || p.file_stem().is_some_and(|n| n.to_string_lossy().ends_with(&format!("-{job}"))))?;
        let name = path.file_stem()?.to_string_lossy().into_owned();
        // A run that still works, or whose Hub was stopped, has no complete stored report yet.
        // fdai-ignore: fdai-ql/rust-path-traversal reason=the path is a file that the Hub listed in its own log folder; the request only selects one of them by its name
        let text = std::fs::read_to_string(&path).ok()?; // fdai-ignore: fdai-ql/path-traversal reason=the request only picks one of the files that the Hub listed in its own log folder
        // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=this GET only reads a log and makes text of it; it changes nothing
        let report = update_report(&text);
        Some((name, if whole { format!("{report}\n\n---- Complete output ----\n\n{text}") } else { report }))
    });
    let Ok(Some((name, body))) = found.await else {
        return json_resp(StatusCode::NOT_FOUND, &json!({"error": "no_update_log"}));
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
#[path = "hub_azure_update_report_tests.rs"]
mod tests;
