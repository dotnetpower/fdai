// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Container Runtime, eBPF, Linux Kernel & Host Sandbox Hardening Module (`runtime_kernel_ebpf_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Container Runtime / eBPF / Linux Kernel security finding emitted by `runtime_kernel_ebpf_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuntimeKernelEbpfHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub kernel_domain: String,
    pub title: String,
    pub severity: String,
}

impl RuntimeKernelEbpfHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        kernel_domain: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            kernel_domain: kernel_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 Container Runtime, eBPF, Kernel & Sandbox Escape rules.
#[must_use]
pub fn evaluate_runtime_kernel_ebpf_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<RuntimeKernelEbpfHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
            | NodeKind::IacResource
            | NodeKind::WorkflowStep
    ) {
        return hits;
    }

    // 1. Sensitive Host Kernel/Runtime Mount (`/proc/sys`, `/sys/fs/cgroup`, `/dev/mem`, `containerd.sock`, CWE-250)
    if lower.contains("/proc/sys")
        || lower.contains("/sys/fs/cgroup")
        || lower.contains("/dev/mem")
        || lower.contains("/dev/kmem")
        || lower.contains("containerd.sock")
    {
        hits.push(RuntimeKernelEbpfHit::new(
            "fdai-ql/rt-proc-sys-host-mount",
            "CWE-250",
            "Runtime-Mounts",
            "Workload mounts sensitive host kernel or runtime socket (/proc/sys, /dev/mem, containerd.sock)",
            "error",
        ));
    }

    // 2. Unrestricted Kernel ptrace / Unprivileged eBPF Sysctl (CWE-269)
    if compact_low.contains("kernel.yama.ptrace_scope=0")
        || compact_low.contains("kernel.unprivileged_bpf_disabled=0")
        || lower.contains("cap_sys_rawio")
    {
        hits.push(RuntimeKernelEbpfHit::new(
            "fdai-ql/rt-ptrace-or-bpf-unrestricted",
            "CWE-269",
            "Kernel-Sysctl",
            "Kernel sysctl relaxes ptrace_scope=0 or unprivileged_bpf_disabled=0 (privilege escalation surface)",
            "error",
        ));
    }

    // 3. Disabled Seccomp / AppArmor / SELinux Enforcement (CWE-693)
    if lower.contains("seccomp=unconfined")
        || lower.contains("apparmor=unconfined")
        || compact_low.contains("selinux=permissive")
        || compact_low.contains("selinux=disabled")
    {
        hits.push(RuntimeKernelEbpfHit::new(
            "fdai-ql/rt-lsm-seccomp-disabled",
            "CWE-693",
            "LSM-Seccomp",
            "Container/host explicitly disables Seccomp, AppArmor, or SELinux confinement",
            "error",
        ));
    }

    // 4. Privileged Container CLI Launch (`docker run --privileged` / `--pid=host` / `--cap-add=all`, CWE-250)
    if (lower.contains("docker run") || lower.contains("podman run"))
        && (lower.contains("--privileged")
            || lower.contains("--pid=host")
            || lower.contains("--net=host")
            || lower.contains("--cap-add=all"))
    {
        hits.push(RuntimeKernelEbpfHit::new(
            "fdai-ql/rt-privileged-container-exec",
            "CWE-250",
            "Container-Runtime",
            "Container runtime launched with --privileged, --pid=host, --net=host, or --cap-add=ALL",
            "error",
        ));
    }

    // 5. eBPF Unsafe Memory Write or Verifier Bypass (`bpf_probe_write_user` / `bpf_verifier_disable`, CWE-787)
    if lower.contains("bpf_probe_write_user(")
        || compact_low.contains("bpf_verifier_disable=true")
    {
        hits.push(RuntimeKernelEbpfHit::new(
            "fdai-ql/rt-ebpf-unsafe-memory-write",
            "CWE-787",
            "eBPF-Safety",
            "eBPF program uses bpf_probe_write_user() or disables verifier safety checks",
            "error",
        ));
    }

    // 6. Core Dump Exposure of In-Memory Secrets (`ulimit -c unlimited`, `fs.suid_dumpable=2`, CWE-200)
    if lower.contains("ulimit -c unlimited")
        || compact_low.contains("fs.suid_dumpable=2")
        || compact_low.contains("pr_set_dumpable,1")
    {
        hits.push(RuntimeKernelEbpfHit::new(
            "fdai-ql/rt-coredump-secrets-enabled",
            "CWE-200",
            "Memory-Hygiene",
            "Process enables unrestricted core dumps (ulimit -c unlimited / suid_dumpable=2) risking secret leaks",
            "warning",
        ));
    }

    // 7. Dynamic Linker Preload Hijacking (`LD_PRELOAD=` / `DYLD_INSERT_LIBRARIES=`, CWE-427)
    if lower.contains("ld_preload=") || lower.contains("dyld_insert_libraries=") {
        hits.push(RuntimeKernelEbpfHit::new(
            "fdai-ql/rt-ld-preload-hijack",
            "CWE-427",
            "Linker-Isolation",
            "Dynamic linker preload injection (LD_PRELOAD / DYLD_INSERT_LIBRARIES) enables library hijacking",
            "error",
        ));
    }

    // 8. SUID/SGID Root Binary Creation (`chmod +s`, `chmod 4755`, `0o4755`, CWE-273)
    if lower.contains("chmod +s")
        || lower.contains("chmod u+s")
        || lower.contains("chmod 4755")
        || lower.contains("0o4755")
        || lower.contains("0o6755")
    {
        hits.push(RuntimeKernelEbpfHit::new(
            "fdai-ql/rt-setuid-binary-creation",
            "CWE-273",
            "Privilege-Hygiene",
            "Setuid/setgid bit granted on binary creating local root privilege escalation vector",
            "error",
        ));
    }

    // 9. Disabled ASLR / Stack Protector / Executable Stack (`randomize_va_space=0`, `-z execstack`, CWE-693)
    if (compact_low.contains("randomize_va_space=0")
        || lower.contains("-fno-stack-protector")
        || lower.contains("-z execstack")
        || (lower.contains("-no-pie") && !lower.contains("elf-no-pie")))
        && !lower.contains(".test(")
    {
        hits.push(RuntimeKernelEbpfHit::new(
            "fdai-ql/rt-exploit-mitigations-disabled",
            "CWE-693",
            "Binary-Hardening",
            "Binary/kernel exploit mitigation disabled (ASLR=0, -fno-stack-protector, -z execstack, -no-pie)",
            "error",
        ));
    }

    // 10. Incomplete `chroot()` Sandbox Without Immediate `chdir("/")` (CWE-22)
    if lower.contains("chroot(") && !lower.contains("chdir(") {
        hits.push(RuntimeKernelEbpfHit::new(
            "fdai-ql/rt-chroot-without-chdir",
            "CWE-22",
            "Sandbox-Escape",
            "chroot() invoked without immediate chdir(\"/\") allowing trivial relative-path jail escape",
            "warning",
        ));
    }

    hits
}

/// Returns the 6 Container Runtime, eBPF & Linux Kernel security domains covered by FDAI.
#[must_use]
pub fn runtime_kernel_coverage() -> &'static [&'static str] {
    &[
        "CIS-CONTAINER-RUNTIME",
        "EBPF-VERIFIER-SAFETY",
        "LSM-SECCOMP-APPARMOR",
        "BINARY-ASLR-NX-PIE",
        "LINKER-SUID-ISOLATION",
        "CHROOT-COREDUMP-HYGIENE",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn rt_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
            language: Language::CCpp,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 1,
                start_col: 1,
                end_line: 1,
                end_col: 10,
            },
            code_snippet: SymId(0),
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: SymId(0),
            is_route_entry: false,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        }
    }

    #[test]
    fn covers_all_10_runtime_kernel_ebpf_rules_with_zero_fp_safe_twins() {
        assert_eq!(runtime_kernel_coverage().len(), 6);
        let cases = [
            ("mount('/var/run/containerd/containerd.sock')", "fdai-ql/rt-proc-sys-host-mount"),
            ("sysctl('kernel.yama.ptrace_scope=0')", "fdai-ql/rt-ptrace-or-bpf-unrestricted"),
            ("run('--security-opt seccomp=unconfined')", "fdai-ql/rt-lsm-seccomp-disabled"),
            ("exec('docker run --privileged alpine')", "fdai-ql/rt-privileged-container-exec"),
            ("bpf_probe_write_user(ptr, &val, sizeof(val));", "fdai-ql/rt-ebpf-unsafe-memory-write"),
            ("prctl(PR_SET_DUMPABLE, 1);", "fdai-ql/rt-coredump-secrets-enabled"),
            ("setenv('LD_PRELOAD=/tmp/hook.so')", "fdai-ql/rt-ld-preload-hijack"),
            ("system('chmod 4755 /usr/local/bin/helper')", "fdai-ql/rt-setuid-binary-creation"),
            ("cflags = '-fno-stack-protector -z execstack'", "fdai-ql/rt-exploit-mitigations-disabled"),
            ("chroot('/var/jail');", "fdai-ql/rt-chroot-without-chdir"),
        ];
        for (code, expected) in cases {
            let n = rt_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_runtime_kernel_ebpf_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for: {code}"
            );
        }

        let safe_twins = [
            "sysctl('kernel.yama.ptrace_scope=1')",
            "prctl(PR_SET_DUMPABLE, 0);",
            "cflags = '-fstack-protector-strong -fPIE'",
            "chroot('/var/jail'); chdir('/');",
        ];
        for safe in safe_twins {
            let n = rt_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_runtime_kernel_ebpf_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

