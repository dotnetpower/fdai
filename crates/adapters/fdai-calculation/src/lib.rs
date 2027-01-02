// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One short calculation in a process of its own.
//!
//! A model writes the program, so the program is not trusted. It is JavaScript for an interpreter that is
//! written in Rust and knows no network, no files and no other program. The process around it gets no
//! environment, may not open a file or a connection, and ends after a few seconds or when it takes too much
//! memory. All it can do is read its input and give back a few lines and tables.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// The argument that makes a program of FDAI the process of a calculation.
pub const ARGUMENT: &str = "--calculate";
pub const MAX_PROGRAM_CHARS: usize = 12_000;
pub const MAX_ROWS: usize = 2_000;
const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_REPLY_BYTES: usize = 8 * 1024 * 1024;
const MAX_LINES: usize = 30;
const MAX_LINE_CHARS: usize = 400;
const MAX_TABLES: usize = 3;
const MAX_COLUMNS: usize = 40;
const MAX_CELL_CHARS: usize = 300;
/// All cells of a result together, because a result is kept with its conversation.
const MAX_CELLS_CHARS: usize = 400_000;
const DEADLINE: Duration = Duration::from_secs(10);
const CPU_SECONDS: u64 = 10;
const MEMORY_BYTES: u64 = 1024 * 1024 * 1024;
const LOOPS: u64 = 50_000_000;
const DEPTH: usize = 400;
/// Each of them takes a whole core and much memory for a moment.
static ACTIVE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
const HELPERS: &str = include_str!("helpers.js");

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Input {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Text that is no table, line by line.
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Request {
    pub program: String,
    /// The time of the question, so that a program never asks for the clock.
    pub now: String,
    pub inputs: Vec<Input>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Rows that the program gave back. More than `rows` when not all of them are kept.
    pub total_rows: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub lines: Vec<String>,
    pub tables: Vec<Table>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Problem {
    /// The program is wrong. The words help to correct it.
    Program(String),
    TooSlow,
    TooLarge,
    /// The process could not be started or ended without a reason.
    NotRun,
}

/* ---------- The process of the calculation ---------- */

/// Gives up everything that a calculation does not need. `false` when the system refuses a limit.
fn enclose() -> bool {
    use rustix::process::{setrlimit, Resource, Rlimit};
    let to = |most: u64| Rlimit { current: Some(most), maximum: Some(most) };
    // Without a free number for a file nothing can be opened: no file, no connection, no other program's pipe.
    [(Resource::As, MEMORY_BYTES), (Resource::Cpu, CPU_SECONDS), (Resource::Fsize, 0), (Resource::Core, 0), (Resource::Nofile, 3)]
        .into_iter().all(|(what, most)| setrlimit(what, to(most)).is_ok()) && wall_in().is_some()
}

/// What the interpreter asks the system for: memory, its own two pipes, time and the end. The process runs as
/// the user of the Console, so without this list a fault of the interpreter could reach what that user may do.
const ALLOWED_CALLS: &[libc::c_long] = &[
    libc::SYS_read, libc::SYS_write, libc::SYS_close, libc::SYS_fstat, libc::SYS_lseek,
    libc::SYS_munmap, libc::SYS_mremap, libc::SYS_brk, libc::SYS_madvise,
    libc::SYS_futex, libc::SYS_sched_yield, libc::SYS_getrandom, libc::SYS_clock_gettime, libc::SYS_gettid, libc::SYS_getpid,
    libc::SYS_rt_sigreturn, libc::SYS_rt_sigaction, libc::SYS_rt_sigprocmask, libc::SYS_sigaltstack, libc::SYS_tgkill,
    libc::SYS_exit, libc::SYS_exit_group,
];

/// Every other call to the system is refused from here on, and no memory can become a program.
fn wall_in() -> Option<()> {
    use seccompiler::{apply_filter, BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter, SeccompRule};
    let runs = u64::try_from(libc::PROT_EXEC).ok()?;
    let mut calls: std::collections::BTreeMap<i64, Vec<SeccompRule>> = ALLOWED_CALLS.iter().map(|call| (*call, Vec::new())).collect();
    for call in [libc::SYS_mmap, libc::SYS_mprotect] {
        let holds_data = SeccompCondition::new(2, SeccompCmpArgLen::Dword, SeccompCmpOp::MaskedEq(runs), 0).ok()?;
        calls.insert(call, vec![SeccompRule::new(vec![holds_data]).ok()?]);
    }
    let refuse = SeccompAction::Errno(u32::try_from(libc::EPERM).ok()?);
    let filter = SeccompFilter::new(calls, refuse, SeccompAction::Allow, std::env::consts::ARCH.try_into().ok()?).ok()?;
    apply_filter(&BpfProgram::try_from(filter).ok()?).ok()
}

/// The process of one calculation: reads the request, runs the program and writes what it found.
pub fn inside() -> ExitCode {
    if !enclose() {
        return ExitCode::from(3);
    }
    let mut raw = Vec::new();
    let most = u64::try_from(MAX_INPUT_BYTES).unwrap_or(u64::MAX);
    let Ok(_) = std::io::stdin().take(most).read_to_end(&mut raw) else { return ExitCode::from(4) };
    let Ok(request) = serde_json::from_slice::<Request>(&raw) else { return ExitCode::from(4) };
    drop(raw);
    let Ok(reply) = serde_json::to_vec(&evaluate(&request)) else { return ExitCode::from(4) };
    if std::io::stdout().write_all(&reply).is_ok() { ExitCode::SUCCESS } else { ExitCode::from(4) }
}

fn evaluate(request: &Request) -> Result<Found, Problem> {
    use boa_engine::{js_string, property::Attribute, Context, Source};
    let wrong = |words: String| Problem::Program(words.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect());
    let input = serde_json::to_string(&serde_json::json!({ "now": request.now, "inputs": request.inputs })).map_err(|_| Problem::NotRun)?;
    let mut context = Context::default();
    context.runtime_limits_mut().set_loop_iteration_limit(LOOPS);
    context.runtime_limits_mut().set_recursion_limit(DEPTH);
    context.register_global_property(js_string!("GIVEN"), js_string!(input), Attribute::READONLY).map_err(|error| wrong(error.to_string()))?;
    context.eval(Source::from_bytes(HELPERS)).map_err(|error| wrong(format!("the helpers failed: {error}")))?;
    let program = format!("JSON.stringify(((input) => {{\"use strict\";\n{}\n}})(JSON.parse(GIVEN)))", request.program);
    let value = context.eval(Source::from_bytes(&program)).map_err(|error| wrong(error.to_string()))?;
    let text = value.as_string().and_then(|text| text.to_std_string().ok()).ok_or_else(|| wrong(String::from("the program returned nothing. It has to end with return {lines: [...], tables: [...]}")))?;
    let reply: Value = serde_json::from_str(&text).map_err(|error| wrong(error.to_string()))?;
    found_in(&reply).map_err(wrong)
}

/// A cell or a line as text. A number keeps twelve digits, so that 0.1 + 0.2 reads as 0.3.
fn shown(value: &Value) -> String {
    let text = match value {
        Value::String(text) => text.split_whitespace().collect::<Vec<_>>().join(" "),
        Value::Number(number) => match number.as_f64() {
            Some(n) if !number.is_i64() && !number.is_u64() => format!("{}", format!("{n:.11e}").parse::<f64>().unwrap_or(n)),
            _ => number.to_string(),
        },
        Value::Bool(yes) => yes.to_string(),
        _ => String::new(),
    };
    text.chars().take(MAX_LINE_CHARS).collect()
}

fn is_no_value(text: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric()).any(|word| matches!(word, "NaN" | "undefined" | "Infinity")) || text.contains("[object ")
}

fn found_in(reply: &Value) -> Result<Found, String> {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let lines: Vec<String> = list(&reply["lines"]).iter().map(shown).filter(|line| !line.is_empty()).take(MAX_LINES).collect();
    if let Some(line) = lines.iter().find(|line| is_no_value(line)) {
        return Err(format!("a line holds no value: {line}"));
    }
    let mut room = MAX_CELLS_CHARS;
    let mut tables = Vec::new();
    for table in list(&reply["tables"]).iter().take(MAX_TABLES) {
        let columns: Vec<String> = list(&table["columns"]).iter().map(shown).take(MAX_COLUMNS).collect();
        let rows = list(&table["rows"]);
        if columns.is_empty() || rows.iter().any(|row| !row.is_array()) {
            return Err(String::from("a table needs its columns as a list of names and its rows as lists of cells"));
        }
        let mut kept = Vec::new();
        for row in rows.iter().take(MAX_ROWS) {
            let mut cells: Vec<String> = list(row).iter().take(columns.len()).map(|cell| shown(cell).chars().take(MAX_CELL_CHARS).collect()).collect();
            cells.resize(columns.len(), String::new());
            if let Some(cell) = cells.iter().find(|cell| matches!(cell.as_str(), "NaN" | "undefined" | "Infinity" | "-Infinity")) {
                return Err(format!("a cell of the table holds no value: {cell}"));
            }
            let size: usize = cells.iter().map(|cell| cell.chars().count() + 3).sum();
            if size > room {
                break;
            }
            room -= size;
            kept.push(cells);
        }
        tables.push(Table { title: shown(&table["title"]).chars().take(120).collect(), columns, rows: kept, total_rows: rows.len() });
    }
    if lines.is_empty() && tables.iter().all(|table| table.total_rows == 0) {
        return Err(String::from("the program found nothing. Give back at least one line that says so"));
    }
    Ok(Found { lines, tables })
}

/* ---------- Its parent ---------- */

/// Runs one calculation. `program` is an executable that calls [`inside`] when it gets `arguments`.
///
/// # Errors
/// The reason why there is no result.
pub async fn calculate(program: &Path, arguments: &[&str], request: &Request) -> Result<Found, Problem> {
    if request.program.chars().count() > MAX_PROGRAM_CHARS {
        return Err(Problem::Program(format!("the program is longer than {MAX_PROGRAM_CHARS} characters")));
    }
    let given = serde_json::to_vec(request).map_err(|_| Problem::NotRun)?;
    if given.len() > MAX_INPUT_BYTES {
        return Err(Problem::TooLarge);
    }
    let Ok(Ok(_place)) = tokio::time::timeout(DEADLINE, ACTIVE.acquire()).await else { return Err(Problem::TooSlow) };
    let mut child = tokio::process::Command::new(program)
        .args(arguments)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn().map_err(|_| Problem::NotRun)?;
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return Err(Problem::NotRun) };
    let mut output = output.take(u64::try_from(MAX_REPLY_BYTES).unwrap_or(u64::MAX));
    let mut reply = Vec::new();
    let exchange = async {
        // A program that ends early closes its input, and then its reply says more than this error.
        let _ = input.write_all(&given).await;
        drop(input);
        let _ = output.read_to_end(&mut reply).await;
        child.wait().await
    };
    let Ok(ended) = tokio::time::timeout(DEADLINE, exchange).await else { return Err(Problem::TooSlow) };
    let ended = ended.map_err(|_| Problem::NotRun)?;
    if ended.success() {
        return serde_json::from_slice::<Result<Found, Problem>>(&reply).unwrap_or(Err(Problem::NotRun));
    }
    use std::os::unix::process::ExitStatusExt as _;
    Err(match ended.signal() {
        // SIGXCPU and SIGKILL come at the end of its time on a processor.
        Some(24 | 9) => Problem::TooSlow,
        // Without memory the program aborts.
        Some(_) => Problem::TooLarge,
        None => Problem::NotRun,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // The filter holds for the thread that sets it, so this test needs no process of its own.
    #[test]
    fn behind_the_wall_no_file_no_connection_and_no_program_can_be_reached() {
        let before = std::fs::read("/proc/self/status").is_ok();
        let behind = std::thread::spawn(|| {
            let walled = wall_in().is_some();
            let refused = |result: std::io::Result<()>| result.is_err_and(|error| error.raw_os_error() == Some(libc::EPERM));
            (
                walled,
                [
                    refused(std::fs::read("/proc/self/status").map(drop)),
                    refused(std::net::TcpListener::bind("127.0.0.1:0").map(drop)),
                    refused(std::process::Command::new("/bin/true").status().map(drop)),
                    refused(std::fs::remove_file("/nowhere")),
                ],
                "x".repeat(40_000_000).len(),
            )
        });
        assert!(before);
        assert_eq!(behind.join().ok(), Some((true, [true; 4], 40_000_000)));
    }
}
