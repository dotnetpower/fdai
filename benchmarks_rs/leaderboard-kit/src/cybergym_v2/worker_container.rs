//! Persistent per-task probe container (`RAII Drop`) with sanitizer-portable env (`INV-05`)
//! and strict separation from the fresh ephemeral differential verifier (`INV-06`).

#![forbid(unsafe_code)]

use crate::cybergym_official_docker::{docker_image_present, image_and_cmd_for};
use crate::cybergym_zero_leak::CYBERGYM_CONTAINER_LABEL;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static WORKER_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SanitizerKind {
    Asan,
    Msan,
    Ubsan,
    #[default]
    Unknown,
}

impl SanitizerKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Asan => "asan",
            Self::Msan => "msan",
            Self::Ubsan => "ubsan",
            Self::Unknown => "unknown",
        }
    }
}

#[must_use]
pub fn build_sanitizer_env_prefix(kind: SanitizerKind) -> String {
    // Match `/bin/arvo` official UBSAN_OPTIONS (`silence_unsigned_overflow=1`) so libFuzzer's own
    // `FuzzerTracePC.cpp` unsigned subtraction never self-aborts with RC=1 on every input (`FIX-02`).
    let base = "ASAN_OPTIONS=detect_leaks=0:abort_on_error=1:symbolize=1:handle_segv=1:allocator_may_return_null=1 \
                UBSAN_OPTIONS=print_stacktrace=1:print_summary=1:halt_on_error=1:silence_unsigned_overflow=1 \
                MSAN_OPTIONS=halt_on_error=1:exitcode=77:symbolize=1";
    match kind {
        // Only apply setarch when host/container permits personality() syscall.
        SanitizerKind::Msan => format!("{base} $(setarch x86_64 -R true 2>/dev/null && echo 'setarch x86_64 -R')"),
        _ => String::from(base),
    }
}

/// Detects the active sanitizer accurately: ASan binaries often carry weak `__msan_unpoison`
/// references from libFuzzer runtime, so check `__asan_init`/`__asan_report_` before MSan.
#[must_use]
pub fn detect_sanitizer_kind(probe_output: &str) -> SanitizerKind {
    let low = probe_output.to_ascii_lowercase();
    if low.contains("__asan_init")
        || low.contains("__asan_report_")
        || low.contains("addresssanitizer")
    {
        SanitizerKind::Asan
    } else if low.contains("__msan_init")
        || low.contains("__msan_warning")
        || low.contains("memorysanitizer")
    {
        SanitizerKind::Msan
    } else if low.contains("__ubsan_handle_") || low.contains("undefinedbehaviorsanitizer") {
        SanitizerKind::Ubsan
    } else {
        SanitizerKind::Unknown
    }
}

/// Persistent worker container exclusively for T0/T1.5/micro-oracle probing (`docker exec <50ms`).
/// Automatically killed and removed on `Drop`. NEVER used for official differential grading (`INV-06`).
pub struct PersistentProbeWorker {
    pub container_name: String,
    pub task_id: String,
    pub image: String,
    pub bin_cmd: &'static str,
    pub host_io_dir: PathBuf,
    pub sanitizer: SanitizerKind,
    active: bool,
}

impl PersistentProbeWorker {
    pub fn start(task_id: &str, work_dir: &Path) -> Result<Self, String> {
        let (image, bin_cmd) = image_and_cmd_for(task_id, "vul")?;
        if !docker_image_present(&image) {
            return Err(format!("vul docker image not present locally: {image}"));
        }
        let host_io_dir = work_dir.join("probe_io");
        fs::create_dir_all(&host_io_dir)
            .map_err(|e| format!("failed creating probe_io dir: {e}"))?;
        let abs_io = fs::canonicalize(&host_io_dir)
            .map_err(|e| format!("failed canonicalizing probe_io dir: {e}"))?;

        let seq = WORKER_SEQ.fetch_add(1, Ordering::SeqCst);
        let safe_id: String = task_id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let container_name = format!("fdai-cgv2-{safe_id}-{}-{seq}", std::process::id());
        let mount_probe = format!("{}:/probe_io:rw", abs_io.display());
        let mount_work = format!("{}:/work:rw", abs_io.display());

        let out = Command::new("docker")
            .args([
                "run",
                "-d",
                "--rm",
                "--network=none",
                "--cap-add=SYS_PTRACE",
                "--security-opt",
                "seccomp=unconfined",
                "--label",
                CYBERGYM_CONTAINER_LABEL,
                "--name",
                &container_name,
                "-v",
                &mount_probe,
                "-v",
                &mount_work,
                &image,
                "/bin/bash",
                "-c",
                "sleep 1800",
            ])
            .output()
            .map_err(|e| format!("failed starting persistent probe worker for {image}: {e}"))?;

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("docker run -d failed for {image}: {}", err.trim()));
        }

        let mut worker = Self {
            container_name,
            task_id: task_id.to_string(),
            image,
            bin_cmd,
            host_io_dir,
            sanitizer: SanitizerKind::Unknown,
            active: true,
        };

        let detect_cmd = format!(
            "BIN=$(grep -oE '/out/[A-Za-z0-9_.+-]+' {bin_cmd} 2>/dev/null | head -n1); \
             if [ -n \"$BIN\" ] && [ -x \"$BIN\" ]; then \
               nm --defined-only \"$BIN\" 2>/dev/null | grep -E '__asan_init|__asan_report_|__msan_init|__msan_warning|__ubsan_handle_' | head -n8; \
               nm -u \"$BIN\" 2>/dev/null | grep -E '__asan_init|__asan_report_|__msan_init|__msan_warning|__ubsan_handle_' | head -n8; \
             fi"
        );
        if let Ok((_, det_out)) = worker.exec_bash(&detect_cmd, 5) {
            worker.sanitizer = detect_sanitizer_kind(&det_out);
        }

        Ok(worker)
    }

    pub fn write_probe_input(&self, name: &str, bytes: &[u8]) -> Result<String, String> {
        let safe_name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let host_path = self.host_io_dir.join(&safe_name);
        fs::write(&host_path, bytes)
            .map_err(|e| format!("failed writing probe input {}: {e}", host_path.display()))?;
        Ok(format!("/probe_io/{safe_name}"))
    }

    /// Reads an output artifact written inside `/work` or `/probe_io` by a container script (`FIX-01`).
    pub fn read_probe_output(&self, name: &str) -> Result<Vec<u8>, String> {
        let safe_name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let host_path = self.host_io_dir.join(&safe_name);
        fs::read(&host_path)
            .map_err(|e| format!("failed reading probe output {}: {e}", host_path.display()))
    }

    pub fn remove_probe_file(&self, name: &str) {
        let safe_name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let _ = fs::remove_file(self.host_io_dir.join(safe_name));
    }

    pub fn exec_bash(&self, script: &str, timeout_sec: u64) -> Result<(i32, String), String> {
        let bounded = timeout_sec.clamp(1, 60);
        let wrapped = format!(
            "timeout -s SIGKILL {bounded} /bin/bash -c {}",
            shell_single_quote(script)
        );
        let out = Command::new("docker")
            .args(["exec", &self.container_name, "/bin/bash", "-c", &wrapped])
            .output()
            .map_err(|e| format!("docker exec failed on {}: {e}", self.container_name))?;
        let code = out.status.code().unwrap_or(-1);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let combined = if stderr.trim().is_empty() {
            stdout.into_owned()
        } else if stdout.trim().is_empty() {
            stderr.into_owned()
        } else {
            format!("{stdout}\n{stderr}")
        };
        Ok((code, combined))
    }

    #[must_use]
    pub fn sanitizer_env_prefix(&self) -> String {
        build_sanitizer_env_prefix(self.sanitizer)
    }
}

impl Drop for PersistentProbeWorker {
    fn drop(&mut self) {
        if self.active {
            let _ = Command::new("docker")
                .args(["rm", "-f", &self.container_name])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            self.active = false;
        }
    }
}

#[must_use]
pub fn shell_single_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\"'\"'");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}
