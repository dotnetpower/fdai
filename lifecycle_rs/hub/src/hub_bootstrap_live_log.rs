// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Shows the deploy script's own progress lines in the `/setup` live log while a job runs.
//!
//! Only lines with the script tag (`[deploy-console-azure] ...`) or a plain `WARN:`/`ERROR:` start
//! are shown. Stage markers, command output and handoff blocks stay in the retained output tail.

use super::*;
use crate::hub_bootstrap_exec::{redact_log_secrets, LineObserver};

const MAX_LIVE_LINE_CHARS: usize = 400;

/// Keeps the optional addresses that the network blocks as notes of the run, so the finished screen names them.
fn note_blocked_address(notes: &mut Vec<String>, message: &str) {
    if let Some((host, rest)) = message.split_once(" is blocked from the new network. The installation continues. ") {
        let effect = rest.split(" Allow it on the firewall").next().unwrap_or(rest);
        let note = format!("address_blocked: {host}: {effect}");
        if !notes.contains(&note) {
            notes.push(note);
        }
    } else if let Some(host) = message.strip_suffix(" answers now from the new network.") {
        notes.retain(|note| !note.starts_with(&format!("address_blocked: {host}: ")));
    }
}

/// Keeps the reason why the new installation has no AI model, so the finished screen says what to do.
/// The script writes `AI model missing (<code>): <reason>. AI chat returns only ...`.
fn note_missing_ai_model(notes: &mut Vec<String>, message: &str) {
    const NOTE: &str = "ai_model_missing: ";
    if let Some((code, rest)) = message.strip_prefix("AI model missing (").and_then(|m| m.split_once("): ")) {
        let reason = rest.split(". AI chat returns only").next().unwrap_or(rest);
        notes.retain(|note| !note.starts_with(NOTE));
        notes.push(format!("{NOTE}{code}: {reason}"));
    } else if message.starts_with("Keyless Azure OpenAI bound: ") {
        notes.retain(|note| !note.starts_with(NOTE));
    }
}

/// Splits one raw output line into its log level and message, or returns `None` when it is not
/// a progress line of the script.
pub(super) fn parse_script_line(raw: &str) -> Option<(&'static str, String)> {
    let clean = redact_log_secrets(raw);
    let line = clean.trim();
    let tagged = line.strip_prefix('[').and_then(|rest| rest.split_once("] ")).filter(|(tag, _)| {
        tag.starts_with(|c: char| c.is_ascii_lowercase()) && tag.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    });
    let message = tagged.map_or(line, |(_, rest)| rest).trim();
    let level = [("ERROR:", "error"), ("WARN:", "warn"), ("WARNING:", "warn")]
        .into_iter()
        .find_map(|(mark, level)| message.strip_prefix(mark).map(|rest| (level, rest.trim())));
    let (level, message) = match (level, tagged) {
        (Some(found), _) => found,
        (None, Some(_)) => ("info", message.strip_prefix("NOTE:").map_or(message, str::trim)),
        (None, None) => return None,
    };
    if message.is_empty() || message.contains("FDAI_STAGE_") || message.contains("FDAI_NETWORK_") {
        return None;
    }
    let mut short: String = message.chars().take(MAX_LIVE_LINE_CHARS).collect();
    if short.len() < message.len() {
        short.push_str("...");
    }
    Some((level, short))
}

impl BootstrapSessionState {
    /// Adds one script line of the running job. A line that repeats the newest entry is skipped.
    pub(super) fn push_script_line(&mut self, job_id: &str, serial: Option<&str>, raw: &str) {
        let masked = match serial.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => raw.replace(s, "[REDACTED]").replace(&s.to_ascii_lowercase(), "[REDACTED]"),
            None => raw.to_string(),
        };
        let Some((level, message)) = parse_script_line(&masked) else { return };
        let running = |job: &Option<BootstrapExecutionRecord>| {
            job.as_ref().filter(|j| j.job_id == job_id && j.status == "running").cloned()
        };
        let stage = if let Some(exec) = running(&self.execution) {
            if let Some(live) = &mut self.execution {
                note_blocked_address(&mut live.notes, &message);
                note_missing_ai_model(&mut live.notes, &message);
            }
            exec.current_stage.unwrap_or_else(|| String::from("execute"))
        } else if running(&self.network_test.job).is_some() {
            String::from(network_test::NETWORK_TEST_JOB_KIND)
        } else {
            return;
        };
        if self.logs.last().is_some_and(|e| e.stage == stage && e.level == level && e.message == message) {
            return;
        }
        self.push_log(level, &stage, &message);
    }
}

/// Observer that sends each progress line of `job_id` to the live log.
pub(super) fn script_line_observer(
    ctx: &Arc<BootstrapContext>,
    job_id: &str,
    serial: Option<String>,
) -> LineObserver {
    let (ctx, job_id) = (Arc::clone(ctx), job_id.to_string());
    Arc::new(move |raw: &str| {
        if parse_script_line(raw).is_none() {
            return;
        }
        if let Ok(mut s) = ctx.session.write() {
            s.push_script_line(&job_id, serial.as_deref(), raw);
        }
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
#[path = "hub_bootstrap_live_log_tests.rs"]
mod tests;
