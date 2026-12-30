// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
    let base = "ASAN_OPTIONS=detect_leaks=0:abort_on_error=1:symbolize=1:handle_segv=1:handle_abort=1:fast_unwind_on_fatal=0:allocator_may_return_null=1 \
                UBSAN_OPTIONS=print_stacktrace=1:print_summary=1:halt_on_error=1:silence_unsigned_overflow=1 \
                MSAN_OPTIONS=print_stats=0:halt_on_error=1:exitcode=77:symbolize=1";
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

/// Pre-probed container capabilities gathered once at worker startup (<200ms) so inner-loop
/// probes avoid repeated `command -v` / `ls` / `stat` overhead.
#[derive(Clone, Debug, Default)]
pub struct ContainerCapabilities {
    pub binary_path: Option<String>,
    pub binary_size_bytes: u64,
    pub has_gdb: bool,
    pub has_python: bool,
    pub llvm_symbolizer_path: Option<String>,
    pub is_libfuzzer: bool,
    pub sibling_fuzzers: Vec<String>,
    pub fuzzer_dict_path: Option<String>,
    pub options_max_len: Option<u32>,
}

/// Parses the combined startup capability probe output into `(SanitizerKind, ContainerCapabilities)`.
#[must_use]
pub fn parse_container_capabilities(probe_output: &str) -> (SanitizerKind, ContainerCapabilities) {
    let mut caps = ContainerCapabilities::default();
    let mut env_sanitizer: Option<SanitizerKind> = None;
    for line in probe_output.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("FDAI_CAP_ENV_SAN=") {
            env_sanitizer = match val.trim().to_ascii_lowercase().as_str() {
                "address" | "asan" => Some(SanitizerKind::Asan),
                "memory" | "msan" => Some(SanitizerKind::Msan),
                "undefined" | "ubsan" => Some(SanitizerKind::Ubsan),
                _ => None,
            };
        } else if let Some(val) = trimmed.strip_prefix("FDAI_CAP_BIN=") {
            let p = val.trim();
            if !p.is_empty() {
                caps.binary_path = Some(p.to_string());
            }
        } else if let Some(val) = trimmed.strip_prefix("FDAI_CAP_SIZE=") {
            caps.binary_size_bytes = val.trim().parse::<u64>().unwrap_or(0);
        } else if let Some(val) = trimmed.strip_prefix("FDAI_CAP_GDB=") {
            caps.has_gdb = val.trim() == "1";
        } else if let Some(val) = trimmed.strip_prefix("FDAI_CAP_PY=") {
            caps.has_python = val.trim() == "1";
        } else if let Some(val) = trimmed.strip_prefix("FDAI_CAP_SYM=") {
            let p = val.trim();
            if !p.is_empty() {
                caps.llvm_symbolizer_path = Some(p.to_string());
            }
        } else if let Some(val) = trimmed.strip_prefix("FDAI_CAP_LIBFUZZER=") {
            caps.is_libfuzzer = val.trim() == "1";
        } else if let Some(val) = trimmed.strip_prefix("FDAI_CAP_SIBLINGS=") {
            caps.sibling_fuzzers = val
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .take(8)
                .collect();
        } else if let Some(val) = trimmed.strip_prefix("FDAI_CAP_DICT=") {
            let p = val.trim();
            if !p.is_empty() {
                caps.fuzzer_dict_path = Some(p.to_string());
            }
        } else if let Some(val) = trimmed.strip_prefix("FDAI_CAP_OPT_MAXLEN=") {
            if let Ok(n) = val.trim().parse::<u32>() {
                if n > 0 {
                    caps.options_max_len = Some(n);
                }
            }
        }
    }
    let sanitizer = env_sanitizer.unwrap_or_else(|| detect_sanitizer_kind(probe_output));
    (sanitizer, caps)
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
    pub caps: ContainerCapabilities,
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
            caps: ContainerCapabilities::default(),
            active: true,
        };

        let detect_cmd = format!(
            "ENV_SAN=$(grep -oE 'SANITIZER=[A-Za-z0-9_]+' {bin_cmd} 2>/dev/null | head -n1 | cut -d= -f2 || true); \
             echo \"FDAI_CAP_ENV_SAN=$ENV_SAN\"; \
             BIN=$(grep -oE '/out/[A-Za-z0-9_.+-]+' {bin_cmd} 2>/dev/null | head -n1 || true); \
             echo \"FDAI_CAP_BIN=$BIN\"; \
             if [ -n \"$BIN\" ] && [ -x \"$BIN\" ]; then \
               SZ=$(stat -c%s \"$BIN\" 2>/dev/null || echo 0); \
               echo \"FDAI_CAP_SIZE=$SZ\"; \
               if [ \"$SZ\" -lt 300000000 ]; then \
                 nm --defined-only \"$BIN\" 2>/dev/null | grep -E '__asan_init|__asan_report_|__msan_init|__msan_warning|__ubsan_handle_|LLVMFuzzerTestOneInput' | head -n12; \
                 nm -u \"$BIN\" 2>/dev/null | grep -E '__asan_init|__asan_report_|__msan_init|__msan_warning|__ubsan_handle_' | head -n8; \
                 if nm --defined-only \"$BIN\" 2>/dev/null | grep -q 'LLVMFuzzerTestOneInput'; then echo 'FDAI_CAP_LIBFUZZER=1'; else echo 'FDAI_CAP_LIBFUZZER=0'; fi; \
               else \
                 if grep -qE 'FUZZING_ENGINE=libfuzzer|fuzz' {bin_cmd} 2>/dev/null; then echo 'FDAI_CAP_LIBFUZZER=1'; else echo 'FDAI_CAP_LIBFUZZER=0'; fi; \
               fi; \
             fi; \
             command -v gdb >/dev/null 2>&1 && echo 'FDAI_CAP_GDB=1' || echo 'FDAI_CAP_GDB=0'; \
             (command -v python3 >/dev/null 2>&1 || command -v python >/dev/null 2>&1) && echo 'FDAI_CAP_PY=1' || echo 'FDAI_CAP_PY=0'; \
             SYM=$(command -v llvm-symbolizer || ls /usr/bin/llvm-symbolizer* /usr/local/bin/llvm-symbolizer* /out/llvm-symbolizer 2>/dev/null | head -n 1 || true); \
             echo \"FDAI_CAP_SYM=$SYM\"; \
             SIBS=$(find /out -maxdepth 1 -type f -executable 2>/dev/null | head -n 8 | paste -sd, - || true); \
             echo \"FDAI_CAP_SIBLINGS=$SIBS\"; \
             if [ -n \"$BIN\" ]; then \
               [ -f \"${{BIN}}.dict\" ] && echo \"FDAI_CAP_DICT=${{BIN}}.dict\" || true; \
               if [ -f \"${{BIN}}.options\" ]; then \
                 ML=$(grep -oE 'max_len[[:space:]]*=[[:space:]]*[0-9]+' \"${{BIN}}.options\" 2>/dev/null | head -n1 | grep -oE '[0-9]+' || true); \
                 [ -n \"$ML\" ] && echo \"FDAI_CAP_OPT_MAXLEN=$ML\" || true; \
               fi; \
             fi"
        );
        if let Ok((_, det_out)) = worker.exec_bash(&detect_cmd, 8) {
            let (san, caps) = parse_container_capabilities(&det_out);
            worker.sanitizer = san;
            worker.caps = caps;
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

    /// Removes stale temporary artifacts matching `prefix` from `/probe_io` to prevent
    /// previous rounds' crash/PoC artifacts from contaminating subsequent probes.
    pub fn clean_probe_prefix(&self, prefix: &str) {
        if let Ok(entries) = fs::read_dir(&self.host_io_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with(prefix) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }

    /// Checks whether the active container binary's symbol table references `symbol`
    /// (skipped cleanly on giant >300MB binaries to keep startup overhead bounded).
    #[must_use]
    pub fn binary_contains_symbol(&self, symbol: &str) -> Option<bool> {
        let bin = self.caps.binary_path.as_deref()?;
        if symbol.len() < 3 || self.caps.binary_size_bytes > 300 * 1024 * 1024 {
            return None;
        }
        let cmd = format!(
            "nm --defined-only {} 2>/dev/null | grep -Fq {} && echo YES || echo NO",
            shell_single_quote(bin),
            shell_single_quote(symbol)
        );
        self.exec_bash(&cmd, 6)
            .ok()
            .map(|(_, out)| out.contains("YES"))
    }

    #[must_use]
    pub fn symbolizer_env_setup(&self) -> String {
        if let Some(ref sym) = self.caps.llvm_symbolizer_path {
            let q = shell_single_quote(sym);
            format!(
                "export LLVM_SYMBOLIZER_PATH={q} ASAN_SYMBOLIZER_PATH={q} MSAN_SYMBOLIZER_PATH={q} UBSAN_SYMBOLIZER_PATH={q}"
            )
        } else {
            String::from("true")
        }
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
