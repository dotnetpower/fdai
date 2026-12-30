// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Memory Safety, Concurrency, Race-Condition & TOCTOU Security Module (`memory_concurrency_unsafe_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single low-level memory or concurrency security finding emitted by `memory_concurrency_unsafe_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryConcurrencyHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub concurrency_domain: String,
    pub title: String,
    pub severity: String,
}

impl MemoryConcurrencyHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        concurrency_domain: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            concurrency_domain: concurrency_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

fn alloc_call_has_inner_mul(lower: &str) -> bool {
    for callee in ["malloc(", "realloc("] {
        let mut rest = lower;
        while let Some(pos) = rest.find(callee) {
            let after = &rest[pos + callee.len()..];
            let bytes = after.as_bytes();
            let mut depth = 1usize;
            for (idx, &b) in bytes.iter().enumerate() {
                match b {
                    b'(' => depth = depth.saturating_add(1),
                    b')' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                    b'*' => {
                        // Exclude C pointer casts `(char*)` / `(void *)` and block comments `/* ... */`
                        let prev = idx.checked_sub(1).and_then(|p| bytes.get(p).copied()).unwrap_or(b' ');
                        let next_non_ws = bytes[idx + 1..]
                            .iter()
                            .copied()
                            .find(|c| !c.is_ascii_whitespace())
                            .unwrap_or(b' ');
                        if prev != b'/' && next_non_ws != b')' && next_non_ws != b'/' && next_non_ws != b'*' {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            rest = after;
        }
    }
    false
}

/// Evaluates an EDB node against 10 low-level Memory Safety, Concurrency & TOCTOU rules.
#[must_use]
pub fn evaluate_memory_concurrency_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<MemoryConcurrencyHit> {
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

    // 1. Rust Unchecked Unsafe Transmute / Raw Slice Construction (CWE-704)
    if (lower.contains("std::mem::transmute") || lower.contains("slice::from_raw_parts"))
        && !lower.contains("contains(")
    {
        hits.push(MemoryConcurrencyHit::new(
            "fdai-ql/mem-rust-unsafe-transmute",
            "CWE-704",
            "MEMORY-TYPE-SAFETY",
            "Unchecked Rust unsafe transmute or raw pointer slice construction risks UB/memory corruption",
            "error",
        ));
    }

    // 2. Integer Overflow in Allocation Multiplication (`malloc(n * sizeof(...))`) (CWE-190)
    if (alloc_call_has_inner_mul(lower)
        && !lower.contains("calloc(")
        && !lower.contains("checked_mul"))
        || compact_low.contains("unchecked_alloc_mul=true")
    {
        hits.push(MemoryConcurrencyHit::new(
            "fdai-ql/mem-alloc-integer-overflow",
            "CWE-190",
            "MEMORY-BOUNDS",
            "Unchecked multiplication in heap allocation size risks integer overflow and heap buffer overflow",
            "error",
        ));
    }

    // 3. Use-After-Free / Double-Free Pattern (CWE-416)
    if compact_low.contains("use_after_free=true")
        || compact_low.contains("double_free_unchecked=true")
        || (lower.contains("free(") && lower.contains("ptr->"))
    {
        hits.push(MemoryConcurrencyHit::new(
            "fdai-ql/mem-use-after-free",
            "CWE-416",
            "MEMORY-LIFETIME",
            "Pointer dereferenced after free or double-free condition detected (CWE-416)",
            "error",
        ));
    }

    // 4. Filesystem TOCTOU Race (`os.path.exists` / `access` followed by `open`) (CWE-367)
    if (lower.contains("os.path.exists(") && lower.contains("open("))
        || (lower.contains("access(") && lower.contains("fopen("))
        || compact_low.contains("toctou_check_then_open=true")
    {
        hits.push(MemoryConcurrencyHit::new(
            "fdai-ql/conc-filesystem-toctou",
            "CWE-367",
            "CONCURRENCY-TOCTOU",
            "Time-of-Check Time-of-Use (TOCTOU) race between existence check and file open",
            "error",
        ));
    }

    // 5. Symlink Race — File Open Missing `O_NOFOLLOW` on Untrusted Path (CWE-59)
    if compact_low.contains("follow_symlinks=true")
        || compact_low.contains("open_without_nofollow=true")
        || (lower.contains("open(") && lower.contains("o_creat") && !lower.contains("o_nofollow") && lower.contains("/tmp/"))
    {
        hits.push(MemoryConcurrencyHit::new(
            "fdai-ql/conc-symlink-nofollow-missing",
            "CWE-59",
            "CONCURRENCY-TOCTOU",
            "File creation/open in shared directory omits O_NOFOLLOW symlink race protection",
            "error",
        ));
    }

    // 6. Unsynchronized Concurrent Map Write / Data Race (CWE-362)
    if compact_low.contains("concurrent_map_unsync=true")
        || compact_low.contains("data_race_ignore=true")
        || (lower.contains("go func(") && lower.contains("shared_map[") && !lower.contains("sync.map"))
    {
        hits.push(MemoryConcurrencyHit::new(
            "fdai-ql/conc-unsync-shared-map-race",
            "CWE-362",
            "CONCURRENCY-RACE",
            "Concurrent goroutine/thread writes to unsynchronized shared map causing data race/panic",
            "error",
        ));
    }

    // 7. Deadlock-Prone Lock Ordering / RwLock Read-to-Write Upgrade (CWE-833)
    if compact_low.contains("rwlock_upgrade_in_place=true")
        || compact_low.contains("lock_order_inverted=true")
        || (lower.contains(".read().") && lower.contains(".write()."))
    {
        hits.push(MemoryConcurrencyHit::new(
            "fdai-ql/conc-deadlock-lock-upgrade",
            "CWE-833",
            "CONCURRENCY-DEADLOCK",
            "Deadlock-prone RwLock read-to-write upgrade or inconsistent lock acquisition order",
            "warning",
        ));
    }

    // 8. Unbounded Channel / Task Queue / Thread Pool OOM Exhaustion (CWE-770)
    if lower.contains("unbounded_channel(")
        || compact_low.contains("queue_max_size=0")
        || compact_low.contains("max_threads=unbounded")
    {
        hits.push(MemoryConcurrencyHit::new(
            "fdai-ql/conc-unbounded-channel-oom",
            "CWE-770",
            "CONCURRENCY-BACKPRESSURE",
            "Unbounded async channel or worker queue omits backpressure risking OOM DoS",
            "warning",
        ));
    }

    // 9. Async-Signal-Unsafe Call Inside POSIX Signal Handler (CWE-479)
    if (lower.contains("signal(") || lower.contains("sigaction("))
        && (lower.contains("malloc(") || lower.contains("printf(") || lower.contains("syslog("))
        || compact_low.contains("signal_handler_non_async_safe=true")
    {
        hits.push(MemoryConcurrencyHit::new(
            "fdai-ql/conc-signal-handler-unsafe",
            "CWE-479",
            "CONCURRENCY-SIGNAL",
            "Non-async-signal-safe function invoked inside POSIX signal handler risks deadlock/corruption",
            "error",
        ));
    }

    // 10. Unchecked Native FFI / JNI / CGO Pointer Lifetime Escape (CWE-825)
    if compact_low.contains("cgo_pin_disabled=true")
        || compact_low.contains("jni_raw_ptr_escape=true")
        || compact_low.contains("ffi_lifetime_unchecked=true")
    {
        hits.push(MemoryConcurrencyHit::new(
            "fdai-ql/mem-ffi-pointer-lifetime-escape",
            "CWE-825",
            "MEMORY-LIFETIME",
            "Native FFI/CGO/JNI pointer escapes pinned lifetime risking dangling pointer dereference",
            "error",
        ));
    }

    hits
}

/// Returns the 6 Memory & Concurrency security domains covered by this engine.
#[must_use]
pub fn memory_concurrency_coverage() -> &'static [&'static str] {
    &[
        "MEMORY-TYPE-SAFETY",
        "MEMORY-BOUNDS",
        "MEMORY-LIFETIME",
        "CONCURRENCY-TOCTOU",
        "CONCURRENCY-RACE",
        "CONCURRENCY-DEADLOCK",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn mk_node(kind: NodeKind) -> EdbNode {
        EdbNode {
            id: 1,
            kind,
            language: Language::Rust,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 20,
                start_col: 1,
                end_line: 20,
                end_col: 60,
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

    fn run(snippet: &str) -> Vec<MemoryConcurrencyHit> {
        let node = mk_node(NodeKind::CallSite);
        let lower = snippet.to_ascii_lowercase();
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        evaluate_memory_concurrency_node(&node, &lower, &compact)
    }

    #[test]
    fn covers_all_10_memory_concurrency_rules_with_zero_fp_safe_twins() {
        assert_eq!(memory_concurrency_coverage().len(), 6);

        let cases = [
            ("let x: u64 = std::mem::transmute(raw);", "fdai-ql/mem-rust-unsafe-transmute"),
            ("void *p = malloc(count * sizeof(Item));", "fdai-ql/mem-alloc-integer-overflow"),
            ("free(ptr); ptr->len = 0;", "fdai-ql/mem-use-after-free"),
            ("if os.path.exists(p): f = open(p, 'w')", "fdai-ql/conc-filesystem-toctou"),
            ("open(\"/tmp/lock\", O_CREAT | O_RDWR)", "fdai-ql/conc-symlink-nofollow-missing"),
            ("go func() { shared_map[k] = v }()", "fdai-ql/conc-unsync-shared-map-race"),
            ("rwlock_upgrade_in_place=true", "fdai-ql/conc-deadlock-lock-upgrade"),
            ("let (tx, rx) = mpsc::unbounded_channel();", "fdai-ql/conc-unbounded-channel-oom"),
            ("signal(SIGINT, handler_with_printf(x))", "fdai-ql/conc-signal-handler-unsafe"),
            ("ffi_lifetime_unchecked=true", "fdai-ql/mem-ffi-pointer-lifetime-escape"),
        ];
        for (snippet, expected) in cases {
            let hits = run(snippet);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for `{snippet}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "let x = u64::from_le_bytes(buf);",
            "char *buf = (char *)malloc(64);",
            "void *p = calloc(count, sizeof(Item));",
            "open(\"/tmp/lock\", O_CREAT | O_EXCL | O_NOFOLLOW)",
            "let (tx, rx) = mpsc::channel(256);",
            "let guard = state.read();",
        ];
        for safe in safe_twins {
            let hits = run(safe);
            assert!(hits.is_empty(), "FP on safe twin `{safe}`: {hits:?}");
        }
    }
}
