// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the content of an image in a process of its own that can do nothing else.
//!
//! The content of an image is not trusted: a file in it may be made to take over the program that reads it.
//! So the reader is a new process for each image. Before it reads the first byte, it gives up everything
//! except reading its input, writing its answer and using memory. It then can't open a file, reach the
//! network, start a program or make memory executable, and the kernel ends it when it tries. It gets no
//! environment, so it knows no credential. Nothing of the image is written to a disk or executed. The source
//! code in an image is checked in the same process, and only the findings leave it.

use analyzer_edb::CoverageLimit;
use analyzer_image::contents::ImageContents;
use analyzer_image::feed::read_feed;
use analyzer_image::loader::feed_container_image;
use analyzer_image::read_contents;
use std::io::{BufReader, Read, Write};
use std::process::{ChildStdin, Command, ExitCode, Stdio};

const MAX_ANSWER_BYTES: u64 = 256 * 1024 * 1024;
const MAX_LIST_BYTES: u64 = 32 * 1024 * 1024;
#[cfg(target_os = "linux")]
const MEMORY_BYTES: u64 = 2 * 1024 * 1024 * 1024;
#[cfg(target_os = "linux")]
const CPU_SECONDS: u64 = 900;
/// What the check of the isolation tries. Each one must end the process.
const ATTEMPTS: [&str; 6] = ["open-file", "write-file", "use-network", "start-program", "memory-file", "signal-parent"];
/// The exit code of an attempt that the kernel refused without ending the process.
const REFUSED: u8 = 3;
#[cfg(target_os = "linux")]
const MOST_CPUS: usize = 4;

/// Gives up every right that reading and unpacking doesn't need. An error means that nothing may be read.
#[cfg(target_os = "linux")]
fn give_up_rights() -> Result<(), String> {
    use rustix::process::{setrlimit, Resource, Rlimit};
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter, SeccompRule,
    };

    // Each thread takes address space, which is limited here.
    if let Ok(allowed) = rustix::thread::sched_getaffinity(None) {
        let mut few = rustix::thread::CpuSet::new();
        (0..rustix::thread::CpuSet::MAX_CPU).filter(|cpu| allowed.is_set(*cpu)).take(MOST_CPUS).for_each(|cpu| few.set(cpu));
        let _ = rustix::thread::sched_setaffinity(None, &few);
    }
    // When memory gets short, this process ends first and not the Console beside it.
    let _ = std::fs::write("/proc/self/oom_score_adj", "1000");
    let limits = [(Resource::As, MEMORY_BYTES), (Resource::Cpu, CPU_SECONDS), (Resource::Fsize, 0), (Resource::Core, 0)];
    for (resource, most) in limits {
        // A pipe is no file, so the answer still gets out with a file size of zero.
        let limit = Rlimit { current: Some(most), maximum: Some(most) };
        setrlimit(resource, limit).map_err(|e| format!("a limit could not be set: {e}"))?;
    }
    let when = |argument: u8, size: SeccompCmpArgLen, compare: SeccompCmpOp, value: u64| {
        SeccompCondition::new(argument, size, compare, value).and_then(|c| SeccompRule::new(vec![c]))
    };
    let file = |number: u64| when(0, SeccompCmpArgLen::Dword, SeccompCmpOp::Eq, number);
    let no_code = || when(2, SeccompCmpArgLen::Dword, SeccompCmpOp::MaskedEq(libc::PROT_EXEC as u64), 0);
    let rules = || -> Result<Vec<(i64, Vec<SeccompRule>)>, seccompiler::BackendError> {
        let mut rules = vec![
            (libc::SYS_read, vec![file(0)?]),
            (libc::SYS_write, vec![file(1)?, file(2)?]),
            (libc::SYS_writev, vec![file(1)?, file(2)?]),
            (libc::SYS_mmap, vec![no_code()?]),
            (libc::SYS_mprotect, vec![no_code()?]),
            // A thread of this process has the same rights. A new process is refused.
            (libc::SYS_clone, vec![when(0, SeccompCmpArgLen::Dword, SeccompCmpOp::MaskedEq(libc::CLONE_THREAD as u64), libc::CLONE_THREAD as u64)?]),
        ];
        let free = [
            libc::SYS_munmap, libc::SYS_mremap, libc::SYS_brk, libc::SYS_madvise, libc::SYS_futex, libc::SYS_getrandom,
            libc::SYS_rt_sigreturn, libc::SYS_rt_sigaction, libc::SYS_rt_sigprocmask, libc::SYS_sigaltstack,
            libc::SYS_clock_gettime, libc::SYS_sched_yield, libc::SYS_restart_syscall, libc::SYS_close,
            libc::SYS_exit, libc::SYS_exit_group, libc::SYS_set_robust_list, libc::SYS_rseq, libc::SYS_gettid,
            libc::SYS_sched_getaffinity, libc::SYS_prctl,
        ];
        rules.extend(free.into_iter().chain(refused_calls()).map(|call| (call, Vec::new())));
        Ok(rules)
    };
    let refused = |e: seccompiler::BackendError| format!("the filter could not be made: {e}");
    let machine = std::env::consts::ARCH.try_into().map_err(refused)?;
    let filter = SeccompFilter::new(rules().map_err(refused)?.into_iter().collect(), SeccompAction::KillProcess, SeccompAction::Allow, machine);
    let filter: BpfProgram = filter.and_then(TryInto::try_into).map_err(refused)?;
    // The standard library asks for these and goes on without an answer. Of two filters the stricter one counts.
    let machine = std::env::consts::ARCH.try_into().map_err(refused)?;
    let errors = refused_calls().into_iter().map(|call| (call, Vec::new())).collect();
    let error = SeccompFilter::new(errors, SeccompAction::Allow, SeccompAction::Errno(libc::ENOSYS as u32), machine);
    let error: BpfProgram = error.and_then(TryInto::try_into).map_err(refused)?;
    let start = |filter: &BpfProgram| seccompiler::apply_filter(filter).map_err(|e| format!("the filter could not be started: {e}"));
    start(&error)?;
    start(&filter)
}

/// Calls that always fail, but don't end the reader: opening a file, and the newer way to start a thread.
#[cfg(target_os = "linux")]
fn refused_calls() -> [libc::c_long; 2] {
    [libc::SYS_openat, libc::SYS_clone3]
}

#[cfg(not(target_os = "linux"))]
fn give_up_rights() -> Result<(), String> {
    Err(String::from("images are only read on Linux, which can isolate the reader"))
}

/// The isolated process: an image comes in, a list of packages goes out.
pub(crate) fn run_read_image(args: &[String]) -> ExitCode {
    if let Err(reason) = give_up_rights() {
        eprintln!("error: the image reader is not isolated: {reason}");
        return ExitCode::from(4);
    }
    if let [flag, attempt] = args {
        if flag == "--attempt" {
            return attempt_escape(attempt);
        }
    }
    let answer = if args == ["--listing"] {
        read_machine_list()
    } else {
        read_image_feed(args.iter().any(|a| a == "--check-code"))
    };
    let answer = answer.and_then(|contents| serde_json::to_vec(&contents).map_err(|e| e.to_string()));
    match answer {
        Ok(answer) => {
            let mut out = std::io::stdout().lock();
            match out.write_all(&answer).and_then(|()| out.flush()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::from(1),
            }
        }
        Err(reason) => {
            eprintln!("{reason}");
            ExitCode::from(1)
        }
    }
}

fn read_image_feed(with_code: bool) -> Result<ImageContents, String> {
    let bundle = read_feed(&mut BufReader::with_capacity(1024 * 1024, std::io::stdin().lock()))?;
    let (found, limits) = if with_code { crate::image_code::check(&bundle) } else { Default::default() };
    let mut contents = read_contents(bundle);
    contents.findings.extend(found);
    contents.coverage_limits.extend(limits);
    Ok(contents)
}

fn read_machine_list() -> Result<ImageContents, String> {
    let mut packed = String::new();
    std::io::stdin().lock().take(MAX_LIST_BYTES).read_to_string(&mut packed).map_err(|_| String::from("the list is damaged"))?;
    analyzer_image::listing::read_listing(&packed)
}

/// Does what a program in an image would do after it took over the reader. Only the check asks for this.
fn attempt_escape(attempt: &str) -> ExitCode {
    let done = match attempt {
        "open-file" => std::fs::File::open("/etc/hostname").is_ok(),
        "write-file" => std::fs::write("/tmp/fdai-isolation-check", "x").is_ok(),
        "use-network" => std::net::UdpSocket::bind("127.0.0.1:0").is_ok(),
        "start-program" => Command::new("/bin/true").status().is_ok(),
        // fdai-ignore: fdai-ql/attck-fileless-memory-exec reason=the isolation check proves that the kernel stops this call
        "memory-file" => rustix::fs::memfd_create("attempt", rustix::fs::MemfdFlags::empty()).is_ok(),
        "signal-parent" => rustix::process::getppid().is_some_and(|parent| rustix::process::test_kill_process(parent).is_ok()),
        _ => return ExitCode::from(2),
    };
    if done { ExitCode::SUCCESS } else { ExitCode::from(REFUSED) }
}

fn reader(args: &[&str]) -> Result<Command, String> {
    let program = std::env::current_exe().map_err(|e| format!("image_reader_missing:{e}"))?;
    let mut command = Command::new(program);
    command.arg("read-image").args(args).env_clear().env("MALLOC_ARENA_MAX", "2").current_dir("/");
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    Ok(command)
}

/// Lists what the image `target` holds. Only the isolated process touches its content.
pub(crate) fn read_image(target: &str, platforms: &[String]) -> Result<ImageContents, String> {
    match read_with(target, platforms, &["--check-code"]) {
        // The code in the image may be too much for the checker. The packages still count.
        Err(reason) if reason.starts_with("image_reader_ended") => {
            let mut contents = read_with(target, platforms, &[])?;
            contents.coverage_limits.push(CoverageLimit::new("image.code_unread", String::from("the source code in the image could not be checked")));
            Ok(contents)
        }
        answer => answer,
    }
}

/// Reads the packed software list of a machine from the input. Only the isolated process unpacks it.
pub(crate) fn read_listing() -> Result<ImageContents, String> {
    let mut packed = Vec::new();
    std::io::stdin().lock().take(MAX_LIST_BYTES).read_to_end(&mut packed).map_err(|e| e.to_string())?;
    ask_reader(&["--listing"], move |mut input| input.write_all(&packed).map_err(|_| String::from("the image reader stopped")))
}

fn read_with(target: &str, platforms: &[String], args: &[&str]) -> Result<ImageContents, String> {
    ask_reader(args, |input| feed_container_image(target, platforms, input))
}

fn ask_reader(args: &[&str], send: impl FnOnce(ChildStdin) -> Result<(), String> + Send) -> Result<ImageContents, String> {
    let mut child = reader(args)?.spawn().map_err(|e| format!("image_reader_not_started:{e}"))?;
    let (Some(input), Some(output), Some(errors)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        return Err(String::from("image_reader_not_started"));
    };
    let (sent, answer, reason) = std::thread::scope(|scope| {
        let sender = scope.spawn(move || send(input));
        let reason = scope.spawn(move || {
            let mut text = String::new();
            let _ = errors.take(4_096).read_to_string(&mut text);
            text
        });
        let mut answer = Vec::new();
        let read = output.take(MAX_ANSWER_BYTES).read_to_end(&mut answer).map(|_| answer);
        (sender.join(), read, reason.join().unwrap_or_default())
    });
    let status = child.wait().map_err(|e| format!("image_reader_lost:{e}"))?;
    // The reason of the sending side comes first: the registry, for example, refused the sign-in.
    match sent {
        Ok(Err(sent)) if status.code().is_some() && !sent.starts_with("the image reader stopped") => return Err(sent),
        Err(_) => return Err(String::from("the image could not be sent")),
        _ => {}
    }
    if !status.success() {
        let reason: String = reason.chars().filter(|c| !c.is_control()).take(300).collect();
        return Err(format!("image_reader_ended:{status}: {reason}"));
    }
    let answer = answer.map_err(|e| format!("image_reader_lost:{e}"))?;
    let contents: ImageContents = serde_json::from_slice(&answer).map_err(|e| format!("image_reader_answer_damaged:{e}"))?;
    contents.validated()
}

/// Proves on this machine that the reader can't get out. Prints one line for each attempt.
pub(crate) fn run_isolation_check() -> ExitCode {
    let mut held = true;
    for attempt in ATTEMPTS {
        let ended = reader(&["--attempt", attempt]).and_then(|mut c| c.output().map_err(|e| e.to_string()));
        let stopped = ended.as_ref().is_ok_and(|out| out.status.code().is_none() || out.status.code() == Some(i32::from(REFUSED)));
        held &= stopped;
        println!("{attempt}: {}", if stopped { "stopped" } else { "NOT STOPPED" });
    }
    if held { ExitCode::SUCCESS } else { ExitCode::from(1) }
}
