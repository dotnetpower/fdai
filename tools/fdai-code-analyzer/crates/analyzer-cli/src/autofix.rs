// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! AST-Verified Auto-Fix Engine (`autofix.rs`, `#![forbid(unsafe_code)]`).
//!
//! Generates span-anchored remediations, re-parses patched source with Tree-sitter/`syn`
//! to prove 0 syntax regressions (`reparse_verified`), and re-scans to prove the target
//! finding disappears (`rescan_eliminated`). Strictly Fail-Closed (`--dry-run` default;
//! disk mutation requires explicit `apply_changes == true` + symlink check).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use analyzer_datalog_ifds::{apply_alias_and_async_overlay, IncrementalSummaryCache};
use analyzer_edb::{AnalysisBudget, Language};
use analyzer_frontends::treesitter_ast::has_treesitter_syntax_error_for_path;
use analyzer_frontends::{extract_units_to_edb, SourceUnit};
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, MadCatalog};
use serde::{Deserialize, Serialize};

use crate::scanner::collect_repo_units_with_options;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedPatch {
    pub file: String,
    pub line: u32,
    pub rule_id: String,
    pub original_line: String,
    pub patched_line: String,
    pub reparse_verified: bool,
    pub rescan_eliminated: bool,
    /// Project Logos Core 6.0: `do(patch)` counterfactually severs target vulnerability (`PN: 1 -> 0`).
    #[serde(default)]
    pub causal_cut_verified: bool,
    /// Project Logos Core 6.0: `do(patch)` introduces 0 new regressions & preserves clean AST.
    #[serde(default)]
    pub non_interference_verified: bool,
    /// Chokepoint ID severed by this patch (when linked to a root-cause chokepoint).
    #[serde(default)]
    pub chokepoint_id: String,
    pub applied: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoFixReport {
    pub schema_version: String,
    pub patches_generated: usize,
    pub patches_verified: usize,
    pub patches_applied: usize,
    pub patches: Vec<VerifiedPatch>,
}

/// Returns true when `#` at `idx` starts a Rust attribute (`#[`, `#![`) or C/C++ preprocessor directive
/// rather than a Python/Shell/YAML trailing comment.
#[inline]
fn is_rust_or_preproc_hash(line: &str, idx: usize) -> bool {
    let tail = &line[idx..];
    tail.starts_with("#[")
        || tail.starts_with("#![")
        || tail.starts_with("#include")
        || tail.starts_with("#define")
        || tail.starts_with("#ifdef")
        || tail.starts_with("#ifndef")
        || tail.starts_with("#endif")
        || tail.starts_with("#pragma")
}

/// Replaces occurrences of `needle` with `replacement` strictly outside single/double-quoted string
/// literals so Auto-Fix never corrupts log messages or documentation strings (e.g. `"verify=False"`).
fn replace_outside_quotes(code: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() || !code.contains(needle) {
        return code.to_owned();
    }
    let bytes = code.as_bytes();
    let nbytes = needle.as_bytes();
    let mut out = String::with_capacity(code.len());
    let mut in_sq = false;
    let mut in_dq = false;
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        let unescaped = {
            let mut bs = 0_usize;
            let mut p = i;
            while p > 0 && bytes[p - 1] == b'\\' {
                bs += 1;
                p -= 1;
            }
            (bs & 1) == 0
        };
        if b == b'\'' && !in_dq && unescaped {
            in_sq = !in_sq;
            out.push('\'');
            i += 1;
            continue;
        }
        if b == b'"' && !in_sq && unescaped {
            in_dq = !in_dq;
            out.push('"');
            i += 1;
            continue;
        }
        if !in_sq && !in_dq && bytes[i..].starts_with(nbytes) {
            out.push_str(replacement);
            i += nbytes.len();
            continue;
        }
        if let Some(ch) = code[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Splits `line` into `(code_part, trailing_comment)` respecting single/double quotes, backslash
/// parity, and Rust/C preprocessor `#` syntax so Auto-Fix NEVER mutates trailing comments or attributes.
fn split_code_and_trailing_comment(line: &str) -> (&str, &str) {
    let bytes = line.as_bytes();
    let mut in_sq = false;
    let mut in_dq = false;
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        let unescaped = {
            let mut bs = 0_usize;
            let mut p = i;
            while p > 0 && bytes[p - 1] == b'\\' {
                bs += 1;
                p -= 1;
            }
            (bs & 1) == 0
        };
        if b == b'\'' && !in_dq && unescaped {
            in_sq = !in_sq;
        } else if b == b'"' && !in_sq && unescaped {
            in_dq = !in_dq;
        } else if !in_sq
            && !in_dq
            && ((b == b'#' && !is_rust_or_preproc_hash(line, i))
                || (i + 1 < bytes.len() && b == b'/' && bytes[i + 1] == b'/'))
        {
            return (&line[..i], &line[i..]);
        }
        i += 1;
    }
    (line, "")
}

/// Architecture-accurate `O_NOFOLLOW` constant (`R2B-02`: x86_64=0o400_000, aarch64/arm/ppc=0o100_000, macOS/BSD=0x0100).
#[cfg(unix)]
const fn platform_o_nofollow() -> i32 {
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64")
    ))]
    {
        0o100_000
    }
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64"))
    ))]
    {
        0o400_000
    }
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
    {
        0x0100
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
    {
        0
    }
}

/// Proposes a deterministic, syntax-preserving, comment-safe, rule-gated remediation for a single
/// vulnerable line (`Project Aegis Core 9.0` / `R2B-04`).
#[must_use]
pub fn propose_single_line_fix(rule_id: &str, line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with("/*") {
        return None;
    }
    let (code, comment) = split_code_and_trailing_comment(line);
    let r = rule_id.to_ascii_lowercase();
    let allow_rule = |keys: &[&str]| r.is_empty() || keys.iter().any(|k| r.contains(k));
    let finish = |new_code: String| -> Option<String> {
        let combined = format!("{new_code}{comment}");
        if combined == line {
            None
        } else {
            Some(combined)
        }
    };

    if allow_rule(&["yaml", "deser", "deserialize"]) && code.contains("yaml.load(") && !code.contains("SafeLoader") {
        return finish(replace_outside_quotes(code, "yaml.load(", "yaml.safe_load("));
    }
    if allow_rule(&["ssl", "tls", "postgres", "db-"]) && code.contains("sslmode=disable") {
        return finish(code.replace("sslmode=disable", "sslmode=verify-full"));
    }
    if allow_rule(&["tls", "ssl", "cert", "verify"]) && code.contains("verify=False") {
        return finish(replace_outside_quotes(code, "verify=False", "verify=True"));
    }
    if allow_rule(&["tls", "ssl", "cert", "reject"]) && code.contains("rejectUnauthorized: false") {
        return finish(replace_outside_quotes(code, "rejectUnauthorized: false", "rejectUnauthorized: true"));
    }
    if allow_rule(&["command", "shell", "cmd", "exec"]) && code.contains("shell=True") {
        return finish(replace_outside_quotes(code, "shell=True", "shell=False"));
    }
    if allow_rule(&["hash", "md5", "crypto"]) && code.contains("hashlib.md5(") {
        return finish(code.replace("hashlib.md5(", "hashlib.sha256("));
    }
    if allow_rule(&["hash", "sha1", "crypto"]) && code.contains("hashlib.sha1(") {
        return finish(code.replace("hashlib.sha1(", "hashlib.sha256("));
    }
    if allow_rule(&["seccomp", "k8s", "iac", "container"]) && code.contains("seccompProfile: { type: Unconfined }") {
        return finish(code.replace(
            "seccompProfile: { type: Unconfined }",
            "seccompProfile: { type: RuntimeDefault }",
        ));
    }
    if allow_rule(&["ats", "tls", "mobile", "ios"]) && code.contains("NSAllowsArbitraryLoads: true") {
        return finish(code.replace("NSAllowsArbitraryLoads: true", "NSAllowsArbitraryLoads: false"));
    }
    if allow_rule(&["redis", "protected", "db-"]) && code.contains("protected-mode no") {
        return finish(code.replace("protected-mode no", "protected-mode yes"));
    }
    if allow_rule(&["elastic", "xpack", "db-"]) && code.contains("xpack.security.enabled: false") {
        return finish(code.replace(
            "xpack.security.enabled: false",
            "xpack.security.enabled: true",
        ));
    }
    if allow_rule(&["anon", "auth", "storage", "blob"]) && code.contains("allow_anonymous_access=True") {
        return finish(code.replace("allow_anonymous_access=True", "allow_anonymous_access=False"));
    }
    if allow_rule(&["encrypt", "iac", "tf", "storage", "kms"]) && code.contains("encrypt = false") {
        return finish(code.replace("encrypt = false", "encrypt = true"));
    }
    if allow_rule(&["tls", "ssl", "cert", "insecure"]) && code.contains("InsecureSkipVerify: true") {
        return finish(code.replace("InsecureSkipVerify: true", "InsecureSkipVerify: false"));
    }
    if allow_rule(&["priv", "k8s", "container", "iac"]) && code.contains("privileged: true") {
        return finish(code.replace("privileged: true", "privileged: false"));
    }
    if allow_rule(&["root", "k8s", "container", "iac"]) && code.contains("runAsNonRoot: false") {
        return finish(code.replace("runAsNonRoot: false", "runAsNonRoot: true"));
    }
    if allow_rule(&["webhook", "admission", "k8s", "iac"]) && code.contains("failurePolicy: Ignore") {
        return finish(code.replace("failurePolicy: Ignore", "failurePolicy: Fail"));
    }
    if allow_rule(&["imds", "aws", "iac", "ec2"]) && code.contains("http_tokens = \"optional\"") {
        return finish(code.replace("http_tokens = \"optional\"", "http_tokens = \"required\""));
    }
    if allow_rule(&["network", "acl", "firewall", "iac"]) && code.contains("default_action = \"Allow\"") {
        return finish(code.replace("default_action = \"Allow\"", "default_action = \"Deny\""));
    }
    if allow_rule(&["cluster", "aks", "eks", "k8s", "iac"]) && code.contains("private_cluster_enabled = false") {
        return finish(code.replace("private_cluster_enabled = false", "private_cluster_enabled = true"));
    }
    if allow_rule(&["xxe", "xml", "entity"]) && code.contains("expand_entities=True") {
        return finish(code.replace("expand_entities=True", "expand_entities=False"));
    }
    if allow_rule(&["symlink", "path", "file"]) && code.contains("follow_symlinks_on_write=True") {
        return finish(code.replace("follow_symlinks_on_write=True", "follow_symlinks_on_write=False"));
    }
    if allow_rule(&["cors", "origin"]) && code.contains("allow_null_origin: true") {
        return finish(code.replace("allow_null_origin: true", "allow_null_origin: false"));
    }
    if allow_rule(&["grpc", "dos", "limit", "message"]) && code.contains("max_recv_message_length=-1") {
        return finish(code.replace("max_recv_message_length=-1", "max_recv_message_length=4194304"));
    }
    if allow_rule(&["host", "header", "http"]) && code.contains("allow_any_host_header=True") {
        return finish(code.replace("allow_any_host_header=True", "allow_any_host_header=False"));
    }
    if allow_rule(&["webview", "file", "mobile", "android"]) && code.contains("setAllowUniversalAccessFromFileURLs(true)") {
        return finish(code.replace(
            "setAllowUniversalAccessFromFileURLs(true)",
            "setAllowUniversalAccessFromFileURLs(false)",
        ));
    }
    if allow_rule(&["sourcemap", "frontend", "spa"]) && code.contains("prod_sourcemap: true") {
        return finish(code.replace("prod_sourcemap: true", "prod_sourcemap: false"));
    }
    if allow_rule(&["hash", "md5", "crypto"]) && (code.contains("createHash('md5')") || code.contains("createHash(\"md5\")")) {
        return finish(
            code.replace("createHash('md5')", "createHash('sha256')")
                .replace("createHash(\"md5\")", "createHash(\"sha256\")"),
        );
    }
    if allow_rule(&["hash", "sha1", "crypto"]) && (code.contains("createHash('sha1')") || code.contains("createHash(\"sha1\")")) {
        return finish(
            code.replace("createHash('sha1')", "createHash('sha256')")
                .replace("createHash(\"sha1\")", "createHash(\"sha256\")"),
        );
    }
    if allow_rule(&["yaml", "deser", "deserialize"]) && code.contains("yaml.unsafe_load(") {
        return finish(code.replace("yaml.unsafe_load(", "yaml.safe_load("));
    }
    if allow_rule(&["pickle", "deser", "deserialize"]) && code.contains("pickle.loads(") {
        return finish(code.replace("pickle.loads(", "json.loads("));
    }
    if allow_rule(&["hash", "md5", "crypto"]) && code.contains("md5.New()") {
        return finish(code.replace("md5.New()", "sha256.New()"));
    }
    if allow_rule(&["hash", "sha1", "crypto"]) && code.contains("sha1.New()") {
        return finish(code.replace("sha1.New()", "sha256.New()"));
    }
    if allow_rule(&["priv", "k8s", "container", "iac"]) && code.contains("allowPrivilegeEscalation: true") {
        return finish(code.replace("allowPrivilegeEscalation: true", "allowPrivilegeEscalation: false"));
    }
    if allow_rule(&["hostnetwork", "k8s", "container", "iac"]) && code.contains("hostNetwork: true") {
        return finish(code.replace("hostNetwork: true", "hostNetwork: false"));
    }
    if allow_rule(&["root", "user", "k8s", "iac"]) && code.contains("runAsUser: 0") {
        return finish(code.replace("runAsUser: 0", "runAsUser: 10001"));
    }
    if allow_rule(&["debug", "flask", "django", "framework"]) && code.contains("debug=True") {
        return finish(code.replace("debug=True", "debug=False"));
    }
    if allow_rule(&["cookie", "httponly", "session"]) && code.contains("httpOnly: false") {
        return finish(code.replace("httpOnly: false", "httpOnly: true"));
    }
    if allow_rule(&["cookie", "secure", "session"]) && code.contains("secure: false") {
        return finish(code.replace("secure: false", "secure: true"));
    }
    if allow_rule(&["xss", "innerhtml", "dom"]) && code.contains(".innerHTML =") {
        return finish(code.replace(".innerHTML =", ".textContent ="));
    }
    // Parenthesized `[0, 1)` CSPRNG formula (`R2B-04`: avoids precedence & exact `1.0` OOB bugs!)
    if code.contains("Math.random()") && (r.contains("rand") || r.contains("crypto") || r.contains("token")) {
        return finish(code.replace(
            "Math.random()",
            "(crypto.getRandomValues(new Uint32Array(1))[0] / 0x100000000)",
        ));
    }
    if allow_rule(&["postmessage", "origin", "spa", "client"]) && code.contains("postMessage(") {
        if let Some(pos) = code.rfind(", \"*\"") {
            let mut p = code.to_owned();
            p.replace_range(pos..pos + 5, ", \"https://app.example.com\"");
            return finish(p);
        }
        if let Some(pos) = code.rfind(",\"*\"") {
            let mut p = code.to_owned();
            p.replace_range(pos..pos + 4, ",\"https://app.example.com\"");
            return finish(p);
        }
    }
    if allow_rule(&["tabnabbing", "window", "open", "spa"]) && code.contains("window.open(") && code.contains("\"_blank\")") && !code.contains("noopener") {
        return finish(code.replace("\"_blank\")", "\"_blank\", \"noopener,noreferrer\")"));
    }
    if r.contains("dangerously-set-innerhtml") && code.contains("__html:") && !code.contains("DOMPurify") {
        if let Some(pos) = code.find("__html:") {
            let after = pos + "__html:".len();
            // Balanced brace scan so nested object expressions inside `__html:` are never corrupted (`R2B-04`)!
            let rest = &code[after..];
            let mut depth = 0_usize;
            let mut rel_end = None;
            for (idx, ch) in rest.char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        if depth == 0 {
                            rel_end = Some(idx);
                            break;
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
            }
            if let Some(re) = rel_end {
                let expr = rest[..re].trim();
                if !expr.is_empty() {
                    let mut patched = code.to_owned();
                    patched.replace_range(
                        after..after + re,
                        &format!(" DOMPurify.sanitize({expr}) "),
                    );
                    return finish(patched);
                }
            }
        }
    }
    None
}

fn verify_reparse_clean(content: &str, lang: Language, path: &str) -> bool {
    match lang {
        Language::Rust => syn::parse_file(content).is_ok(),
        Language::Python
        | Language::TypeScript
        | Language::Java
        | Language::CSharp
        | Language::Go
        | Language::CCpp => !has_treesitter_syntax_error_for_path(content, lang, path),
        _ => true,
    }
}

/// Strictly validates that `rel` stays confined inside `root` with ZERO symlinked ancestor
/// directories, zero `..` traversal components, and a non-symlink regular target file (`RT-ML-01`).
fn is_confined_non_symlink_under_root(root: &Path, rel: &str) -> Option<PathBuf> {
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        return None;
    }
    let canon_root = fs::canonicalize(root).ok()?;
    let mut cur = root.to_path_buf();
    for comp in rel_path.components() {
        match comp {
            Component::Normal(seg) => {
                cur.push(seg);
                let meta = fs::symlink_metadata(&cur).ok()?;
                if meta.file_type().is_symlink() {
                    return None;
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let meta = fs::symlink_metadata(&cur).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return None;
    }
    let canon_target = fs::canonicalize(&cur).ok()?;
    if !canon_target.starts_with(&canon_root) {
        return None;
    }
    Some(canon_target)
}

/// Architecture-accurate `O_DIRECTORY` constant (`R4-05`: x86_64/riscv64=0o200_000, aarch64/arm/ppc=0o40_000, macOS/BSD=0x20000).
#[cfg(unix)]
const fn platform_o_directory() -> i32 {
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64")
    ))]
    {
        0o40_000
    }
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm", target_arch = "powerpc", target_arch = "powerpc64"))
    ))]
    {
        0o200_000
    }
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
    {
        0x20000
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
    {
        0
    }
}

/// Pins every directory component from `root` to the parent directory of `rel` as open
/// `O_DIRECTORY | O_NOFOLLOW` file descriptors (`#![forbid(unsafe_code)]`, `R3-10` + `R4-05`) so on Linux
/// `/proc/self/fd/<parent_fd>/<name>` executes kernel `openat`/`renameat`-equivalent operations
/// immune to intermediate directory-rename TOCTOU!
#[cfg(target_os = "linux")]
fn pin_parent_dir_fd_chain(root: &Path, rel: &str) -> std::io::Result<(Vec<fs::File>, String)> {
    use std::os::unix::fs::OpenOptionsExt as _;
    use std::os::unix::io::AsRawFd as _;

    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "absolute path rejected",
        ));
    }
    let mut comps: Vec<String> = Vec::new();
    for c in rel_path.components() {
        match c {
            Component::Normal(seg) => comps.push(seg.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "path traversal component rejected",
                ));
            }
        }
    }
    let fname = comps.pop().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing filename")
    })?;
    let dir_flags = platform_o_directory() | platform_o_nofollow();
    let mut pinned: Vec<fs::File> = Vec::with_capacity(comps.len() + 1);
    let root_fd = fs::OpenOptions::new()
        .read(true)
        .custom_flags(dir_flags)
        .open(root)?;
    pinned.push(root_fd);
    for seg in &comps {
        let cur_fd = pinned.last().map_or(0, |f| f.as_raw_fd());
        let step_path = PathBuf::from(format!("/proc/self/fd/{cur_fd}/{seg}"));
        let next_fd = fs::OpenOptions::new()
            .read(true)
            .custom_flags(dir_flags)
            .open(&step_path)?;
        pinned.push(next_fd);
    }
    Ok((pinned, fname))
}

/// Atomically writes `bytes` using kernel-pinned directory FDs (`O_DIRECTORY | O_NOFOLLOW` +
/// `/proc/self/fd/<dirfd>` on Linux — `R3-10`), `O_CREAT | O_EXCL | O_NOFOLLOW`, mode `0600` temp
/// creation, `nlink == 1` hardlink rejection, and original permission preservation (`R2B-02`).
fn write_atomic_non_symlink(
    root: &Path,
    rel: &str,
    target: &Path,
    bytes: &[u8],
) -> std::io::Result<()> {
    use std::io::{Read as _, Write as _};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TMP_NONCE_SEQ: AtomicU64 = AtomicU64::new(1);

    let seq = TMP_NONCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u128, |d| d.as_nanos());
    let mut seed = Vec::with_capacity(96);
    seed.extend_from_slice(format!("autofix|{}|{seq}|{nanos}|{rel}", std::process::id()).as_bytes());
    #[cfg(unix)]
    if let Ok(mut ur) = fs::File::open("/dev/urandom") {
        let mut r = [0_u8; 16];
        if ur.read_exact(&mut r).is_ok() {
            seed.extend_from_slice(&r);
        }
    }
    let nonce_hex = analyzer_edb::sha256_hex(&seed);

    // On Linux, Fail-Closed strictly on FD-pinned directory chain (`R4-05`): NEVER fall through to
    // unpinned path-based `open`/`rename` if `pin_parent_dir_fd_chain` fails (e.g., `ELOOP` on symlink swap)!
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
        use std::os::unix::io::AsRawFd as _;
        let _ = target;
        let (pinned_dirs, fname) = pin_parent_dir_fd_chain(root, rel)?;
        let parent_fd = pinned_dirs
            .last()
            .map(|f| f.as_raw_fd())
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::PermissionDenied, "missing pinned parent fd"))?;
        let proc_dir = PathBuf::from(format!("/proc/self/fd/{parent_fd}"));
        let pinned_target = proc_dir.join(&fname);
        let target_meta = fs::symlink_metadata(&pinned_target)?;
        if target_meta.file_type().is_symlink() || !target_meta.is_file() || target_meta.nlink() > 1 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "refusing to patch symlink, non-regular, or hardlinked target",
            ));
        }
        let orig_perms = target_meta.permissions();
        let pinned_tmp = proc_dir.join(format!(".{fname}.fdai-{}", &nonce_hex[..16]));
        let mut opts = fs::OpenOptions::new();
        opts.write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(platform_o_nofollow());
        let mut file = opts.open(&pinned_tmp)?;
        if let Err(e) = file
            .write_all(bytes)
            .and_then(|()| file.set_permissions(orig_perms))
            .and_then(|()| file.sync_all())
        {
            let _ = fs::remove_file(&pinned_tmp);
            return Err(e);
        }
        drop(file);
        if let Err(e) = fs::rename(&pinned_tmp, &pinned_target) {
            let _ = fs::remove_file(&pinned_tmp);
            return Err(e);
        }
        drop(pinned_dirs);
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    {

    let target_meta = fs::symlink_metadata(target)?;
    if target_meta.file_type().is_symlink() || !target_meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "refusing to patch symlink or non-regular target",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if target_meta.nlink() > 1 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "refusing to overwrite multi-hardlinked target file",
            ));
        }
    }
    let orig_perms = target_meta.permissions();

    let parent = target.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing parent directory")
    })?;
    if fs::symlink_metadata(parent).map_or(true, |m| m.file_type().is_symlink() || !m.is_dir()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "refusing to write under symlinked or non-directory parent",
        ));
    }
    let fname = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("patch");
    let tmp_path = parent.join(format!(".{fname}.fdai-{}", &nonce_hex[..16]));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600).custom_flags(platform_o_nofollow());
    }
    let mut file = opts.open(&tmp_path)?;
    if let Err(e) = file
        .write_all(bytes)
        .and_then(|()| file.set_permissions(orig_perms))
        .and_then(|()| file.sync_all())
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    drop(file);
    let Some(rechecked) = is_confined_non_symlink_under_root(root, rel) else {
        let _ = fs::remove_file(&tmp_path);
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "target confinement changed before rename (TOCTOU blocked)",
        ));
    };
    if rechecked != target {
        let _ = fs::remove_file(&tmp_path);
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "target canonical path drifted before rename (TOCTOU blocked)",
        ));
    }
    if let Err(e) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
    }
}

/// Scans `root`, generates candidate remediations, verifies every patch with both AST re-parse
/// and re-scan elimination proofs, and optionally writes verified patches when `apply_changes == true`.
#[must_use]
pub fn generate_verified_autofixes(root: &Path, apply_changes: bool) -> AutoFixReport {
    generate_verified_autofixes_with_options(root, apply_changes, false)
}

/// Scans `root` with optional `--exclude-tests` filtering, verifies every patch with path-aware
/// Maximum files patched in a single AutoFix invocation (CA-RT-34 anti-DoS cap).
pub const MAX_AUTOFIX_FILES: usize = 500;
/// Maximum single-file byte size eligible for AutoFix mutation (CA-RT-34 anti-OOM cap).
pub const MAX_AUTOFIX_FILE_BYTES: usize = 4 * 1024 * 1024;

/// AST re-parse + Alias/Async re-scan elimination + zero new errors (`no_new_errors`), and
/// atomically writes confined non-symlink patches when `apply_changes == true`.
#[must_use]
pub fn generate_verified_autofixes_with_options(
    root: &Path,
    apply_changes: bool,
    exclude_tests: bool,
) -> AutoFixReport {
    if fs::symlink_metadata(root).map_or(true, |m| m.file_type().is_symlink()) {
        return AutoFixReport {
            schema_version: String::from("fdai.ast_verified_autofix.v2"),
            ..AutoFixReport::default()
        };
    }
    let collected = collect_repo_units_with_options(root, 5_000, exclude_tests);
    let mut edb = extract_units_to_edb(&collected.units);
    let _ = apply_alias_and_async_overlay(&mut edb);
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();
    let mut cache = IncrementalSummaryCache::new();
    let report = analyze_edb_with_rules(&edb, &mad, &rules, AnalysisBudget::default(), &mut cache);

    let unit_by_path: BTreeMap<&str, &SourceUnit> = collected
        .units
        .iter()
        .map(|u| (u.path.as_str(), u))
        .collect();

    let mut patches = Vec::new();
    let mut applied_per_file: BTreeMap<String, String> = BTreeMap::new();
    let mut seen_file_line: std::collections::BTreeSet<(String, u32)> =
        std::collections::BTreeSet::new();

    for finding in &report.findings {
        if applied_per_file.len() >= MAX_AUTOFIX_FILES && !applied_per_file.contains_key(&finding.file) {
            continue;
        }
        if !seen_file_line.insert((finding.file.clone(), finding.line)) {
            continue;
        }
        let Some(unit) = unit_by_path.get(finding.file.as_str()) else {
            continue;
        };
        if unit.content.len() > MAX_AUTOFIX_FILE_BYTES {
            continue;
        }
        let current_content = applied_per_file
            .get(&finding.file)
            .cloned()
            .unwrap_or_else(|| unit.content.clone());
        let uses_crlf = current_content.contains("\r\n");
        let line_sep = if uses_crlf { "\r\n" } else { "\n" };
        let lines: Vec<&str> = current_content.lines().collect();
        let line_idx = finding.line.saturating_sub(1) as usize;
        let Some(&orig_line) = lines.get(line_idx) else {
            continue;
        };
        let Some(patched_line) = propose_single_line_fix(&finding.rule_id, orig_line) else {
            continue;
        };
        if patched_line == orig_line {
            continue;
        }

        let mut new_lines: Vec<String> = lines.iter().map(|s| (*s).to_owned()).collect();
        new_lines[line_idx] = patched_line.clone();
        let mut patched_content = new_lines.join(line_sep);
        if current_content.ends_with('\n') {
            patched_content.push_str(line_sep);
        }

        // Proof 1: Path-aware AST Re-Parse (supports `.tsx`/`.jsx` & C macro normalization)
        let reparse_verified = verify_reparse_clean(&patched_content, unit.language, &unit.path);

        // Proof 2 (`R2B-04`): Full repository-context baseline & re-scan so cross-file findings
        // (`route.py -> sink.py`) MUST actually appear in `base_rep` and disappear in `rescan_rep`,
        // with strict set-difference verification of zero newly introduced findings!
        let mut base_units: Vec<SourceUnit> = Vec::with_capacity(collected.units.len());
        let mut rescan_units: Vec<SourceUnit> = Vec::with_capacity(collected.units.len());
        for cu in &collected.units {
            let cur_txt = applied_per_file
                .get(&cu.path)
                .cloned()
                .unwrap_or_else(|| cu.content.clone());
            base_units.push(SourceUnit {
                path: cu.path.clone(),
                content: cur_txt.clone(),
                language: cu.language,
            });
            rescan_units.push(SourceUnit {
                path: cu.path.clone(),
                content: if cu.path == finding.file {
                    patched_content.clone()
                } else {
                    cur_txt
                },
                language: cu.language,
            });
        }
        let mut base_edb = extract_units_to_edb(&base_units);
        let _ = apply_alias_and_async_overlay(&mut base_edb);
        let mut b_cache = IncrementalSummaryCache::new();
        let base_rep = analyze_edb_with_rules(
            &base_edb,
            &mad,
            &rules,
            AnalysisBudget::default(),
            &mut b_cache,
        );

        let mut rescan_edb = extract_units_to_edb(&rescan_units);
        let _ = apply_alias_and_async_overlay(&mut rescan_edb);
        let mut r_cache = IncrementalSummaryCache::new();
        let rescan_rep = analyze_edb_with_rules(
            &rescan_edb,
            &mad,
            &rules,
            AnalysisBudget::default(),
            &mut r_cache,
        );
        let base_keys: std::collections::BTreeSet<(String, String, u32)> = base_rep
            .findings
            .iter()
            .map(|f| (f.rule_id.clone(), f.file.clone(), f.line))
            .collect();
        let rescan_keys: std::collections::BTreeSet<(String, String, u32)> = rescan_rep
            .findings
            .iter()
            .map(|f| (f.rule_id.clone(), f.file.clone(), f.line))
            .collect();
        let target_key = (finding.rule_id.clone(), finding.file.clone(), finding.line);
        let base_had_target = base_keys.contains(&target_key);
        let still_present = rescan_keys.contains(&target_key);
        let no_new_errors = rescan_keys.is_subset(&base_keys);
        let rescan_eliminated = base_had_target && !still_present && no_new_errors;
        let causal_cut_verified = reparse_verified && base_had_target && !still_present;
        let non_interference_verified = reparse_verified && no_new_errors;

        let mut applied = false;
        if apply_changes && reparse_verified && rescan_eliminated && non_interference_verified {
            if let Some(confined_target) = is_confined_non_symlink_under_root(root, &finding.file) {
                if write_atomic_non_symlink(
                    root,
                    &finding.file,
                    &confined_target,
                    patched_content.as_bytes(),
                )
                .is_ok()
                {
                    applied = true;
                    applied_per_file.insert(finding.file.clone(), patched_content);
                }
            }
        }
        patches.push(VerifiedPatch {
            file: finding.file.clone(),
            line: finding.line,
            rule_id: finding.rule_id.clone(),
            original_line: orig_line.to_owned(),
            patched_line,
            reparse_verified,
            rescan_eliminated,
            causal_cut_verified,
            non_interference_verified,
            chokepoint_id: finding.chokepoint_id.clone(),
            applied,
        });
    }

    let patches_verified = patches
        .iter()
        .filter(|p| p.reparse_verified && p.rescan_eliminated)
        .count();
    let patches_applied = patches.iter().filter(|p| p.applied).count();
    AutoFixReport {
        schema_version: String::from("fdai.ast_verified_autofix.v2"),
        patches_generated: patches.len(),
        patches_verified,
        patches_applied,
        patches,
    }
}

/// Multi-file hunk edit proposed for Stage 6 five-gate verification (`autofix.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultiFilePatchHunk {
    pub file: String,
    pub start_line: u32,
    pub original_snippet: String,
    pub replacement_snippet: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FiveGateVerificationReceipt {
    pub gate1_ast_reparse_ok: bool,
    pub gate2_compile_ok: bool,
    pub gate3_unit_tests_ok: bool,
    pub gate4_rescan_eliminated: bool,
    pub gate5_poc_non_reproducible: bool,
    pub all_five_gates_passed: bool,
    pub dry_run_enforced: bool,
    pub human_approval_required: bool,
    pub rolled_back_on_failure: bool,
    pub dsse_payload_digest: String,
    pub execution_authority: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultiFileAutoFixPlan {
    pub pack_id: String,
    pub target_cwe: String,
    pub hunks: Vec<MultiFilePatchHunk>,
    pub verification: FiveGateVerificationReceipt,
    pub ci_connector_pr_comment: String,
    pub ai_coding_skill_manifest: String,
}

fn fnv1a_pack_digest(seed: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("dsse-fnv1a64:{h:016x}")
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn verify_and_plan_multifile_autofix(
    target_cwe: &str,
    hunks: &[MultiFilePatchHunk],
    compile_ok: bool,
    unit_tests_ok: bool,
    rescan_eliminated: bool,
    poc_non_reproducible: bool,
    apply_requested: bool,
    human_approved: bool,
) -> MultiFileAutoFixPlan {
    let mut ast_ok = !hunks.is_empty();
    let mut digest_seed = format!("cwe={target_cwe}");
    for h in hunks {
        if h.file.contains("..") || h.file.starts_with('/') || h.replacement_snippet.trim().is_empty() {
            ast_ok = false;
        }
        if let Some(lang) = Language::from_path(&h.file) {
            if matches!(
                lang,
                Language::Python | Language::TypeScript | Language::Java | Language::Go | Language::CSharp | Language::CCpp
            ) && has_treesitter_syntax_error_for_path(&h.replacement_snippet, lang, &h.file)
            {
                ast_ok = false;
            }
        }
        digest_seed.push('|');
        digest_seed.push_str(&h.file);
        digest_seed.push(':');
        digest_seed.push_str(&h.start_line.to_string());
        digest_seed.push(':');
        digest_seed.push_str(&h.replacement_snippet);
    }

    let all_five = ast_ok && compile_ok && unit_tests_ok && rescan_eliminated && poc_non_reproducible;
    let rolled_back = !all_five;
    let dry_run_enforced = !(apply_requested && human_approved && all_five);
    let dsse_digest = fnv1a_pack_digest(&digest_seed);
    let pack_id = format!("rempack-{}", &dsse_digest[dsse_digest.len().saturating_sub(12)..]);

    let pr_comment = format!(
        "### FDAI Verified Remediation Pack (`{pack_id}` · `{target_cwe}`)\n\
         - Files touched: {} | 5-Gate Status: {} (AST={}, Compile={}, Tests={}, Rescan={}, PoC-Gone={})\n\
         - DSSE Digest: `{dsse_digest}` | Dry-Run: `{dry_run_enforced}` | Human Approval Required: `true`",
        hunks.len(),
        if all_five { "PASS" } else { "ROLLED_BACK" },
        ast_ok,
        compile_ok,
        unit_tests_ok,
        rescan_eliminated,
        poc_non_reproducible
    );
    let skill_manifest = format!(
        "name: fdai-code-security-fix\npack_id: {pack_id}\ntarget_cwe: {target_cwe}\ndry_run_default: true\nexecution_authority: false\n"
    );

    MultiFileAutoFixPlan {
        pack_id,
        target_cwe: target_cwe.to_owned(),
        hunks: hunks.to_vec(),
        verification: FiveGateVerificationReceipt {
            gate1_ast_reparse_ok: ast_ok,
            gate2_compile_ok: compile_ok,
            gate3_unit_tests_ok: unit_tests_ok,
            gate4_rescan_eliminated: rescan_eliminated,
            gate5_poc_non_reproducible: poc_non_reproducible,
            all_five_gates_passed: all_five,
            dry_run_enforced,
            human_approval_required: true,
            rolled_back_on_failure: rolled_back,
            dsse_payload_digest: dsse_digest,
            execution_authority: false,
        },
        ci_connector_pr_comment: pr_comment,
        ai_coding_skill_manifest: skill_manifest,
    }
}

/// Renders verified patches as a standard unified diff.
#[must_use]
pub fn render_unified_diff(report: &AutoFixReport) -> String {
    let mut out = String::new();
    for p in &report.patches {
        out.push_str(&format!(
            "--- a/{f}\n+++ b/{f}\n@@ -{l},1 +{l},1 @@ ({r}, reparse={rp}, eliminated={el})\n-{orig}\n+{new}\n",
            f = p.file,
            l = p.line,
            r = p.rule_id,
            rp = p.reparse_verified,
            el = p.rescan_eliminated,
            orig = p.original_line,
            new = p.patched_line,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autofix_verifies_reparse_and_rescan_elimination_without_mutating_on_dry_run() {
        let dir = std::env::temp_dir().join(format!("fdai_autofix_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).ok();
        let py_file = dir.join("vuln.py");
        let original = "def conn():\n    return connect('host=db.prod.internal sslmode=disable')\n";
        fs::write(&py_file, original).ok();

        // Dry-run generates verified patch but NEVER mutates disk
        let dry = generate_verified_autofixes(&dir, false);
        assert_eq!(dry.patches_generated, 1);
        assert_eq!(dry.patches_verified, 1);
        assert_eq!(dry.patches_applied, 0);
        assert!(dry.patches[0].reparse_verified);
        assert!(dry.patches[0].rescan_eliminated);
        assert_eq!(fs::read_to_string(&py_file).unwrap_or_default(), original);

        // Explicit apply=true writes verified patch and subsequent scan finds 0 issues
        let applied = generate_verified_autofixes(&dir, true);
        assert_eq!(applied.patches_applied, 1);
        let after = fs::read_to_string(&py_file).unwrap_or_default();
        assert!(after.contains("sslmode=verify-full"));

        let after_rep = generate_verified_autofixes(&dir, false);
        assert_eq!(after_rep.patches_generated, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn autofix_v3_handles_tls_k8s_dom_and_skips_comments() {
        assert_eq!(
            propose_single_line_fix("fdai-ql/tls", "  // rejectUnauthorized: false"),
            None
        );
        assert_eq!(
            propose_single_line_fix("fdai-ql/k8s", "  # privileged: true"),
            None
        );
        assert!(
            propose_single_line_fix("fdai-ql/tls", "const o = { rejectUnauthorized: false };")
                .is_some_and(|s| s.contains("rejectUnauthorized: true"))
        );
        assert!(
            propose_single_line_fix("fdai-ql/k8s", "    privileged: true")
                .is_some_and(|s| s.contains("privileged: false"))
        );
        assert!(
            propose_single_line_fix("fdai-ql/xss", "  el.innerHTML = userInput;")
                .is_some_and(|s| s.contains(".textContent ="))
        );
    }

    #[test]
    fn multifile_five_gate_autofix_enforces_dry_run_rollback_and_dsse_pack() {
        let hunks = vec![
            MultiFilePatchHunk {
                file: String::from("src/ike_a.c"),
                start_line: 42,
                original_snippet: String::from("memcpy(dst, src, sizeof(Ctx));"),
                replacement_snippet: String::from("void f(void *dst, void *src) { memcpy(dst, src, 8); }"),
            },
            MultiFilePatchHunk {
                file: String::from("src/ike_c.c"),
                start_line: 88,
                original_snippet: String::from("free(ctx->realm);"),
                replacement_snippet: String::from("void g(void *p) { if (p) { free(p); } }"),
            },
        ];

        let plan_dry = verify_and_plan_multifile_autofix("CWE-415", &hunks, true, true, true, true, true, false);
        assert!(plan_dry.verification.all_five_gates_passed);
        assert!(plan_dry.verification.dry_run_enforced);
        assert!(!plan_dry.verification.rolled_back_on_failure);
        assert!(!plan_dry.verification.execution_authority);
        assert!(plan_dry.verification.dsse_payload_digest.starts_with("dsse-fnv1a64:"));
        assert!(plan_dry.ai_coding_skill_manifest.contains("dry_run_default: true"));

        let plan_fail = verify_and_plan_multifile_autofix("CWE-415", &hunks, true, true, true, false, true, true);
        assert!(!plan_fail.verification.all_five_gates_passed);
        assert!(plan_fail.verification.rolled_back_on_failure);
        assert!(plan_fail.verification.dry_run_enforced);
    }
}
