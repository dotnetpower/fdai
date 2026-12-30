// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Sandbox-safe recursive repository collector (symlink-rejecting, bounded file size & count).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use analyzer_edb::{open_no_follow, CoverageLimit, Language, NotInRepo};
use analyzer_frontends::SourceUnit;

use crate::rust_test_items::without_test_items;

const MAX_FILE_BYTES: u64 = 1024 * 1024; // 1 MiB per source file
const MAX_DEPTH: usize = 20;
const SCOPED_READ_THRESHOLD: usize = 16;
const DEFAULT_SCOPED_WORKERS: usize = 8;

/// Standard CACHEDIR.TAG signature required to prove a genuine Cargo/build cache directory (`R2A-02`).
const CACHEDIR_TAG_SIGNATURE: &str = "Signature: 8a477f597d28d172789f06886806bc55";

/// Bounded probe checking whether `dir` contains any supported scannable source file up to
/// `MAX_DEPTH` (`R3-02`: never stops at depth 2 so `.next/a/b/c/evil.py` is caught!).
fn dir_contains_scannable_source_deep(dir: &Path, non_rust_only: bool, max_entries: usize) -> bool {
    let mut stack = vec![(dir.to_path_buf(), 0_usize)];
    let mut visited = 0_usize;
    while let Some((cur, d)) = stack.pop() {
        if d > MAX_DEPTH || visited >= max_entries {
            continue;
        }
        let Ok(rd) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            visited += 1;
            if visited > max_entries {
                // Fail-closed: if directory is huge and we cannot prove absence of source files,
                // let caller decide (for small cache dirs `.next`/`__pycache__` treat as containing source).
                return true;
            }
            let p = entry.path();
            let Ok(m) = fs::symlink_metadata(&p) else {
                continue;
            };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_file() {
                let s = p.to_string_lossy();
                if let Some(lang) = Language::from_path(&s) {
                    if !non_rust_only || lang != Language::Rust {
                        return true;
                    }
                }
            } else if m.is_dir() && d < MAX_DEPTH {
                stack.push((p, d + 1));
            }
        }
    }
    false
}

/// Strictly validates VCS/build/virtualenv artifact directories (`Project Aegis Core 9.0` / `R3-02`):
/// NEVER blindly ignores `target`/`venv`/`node_modules`/`.next` with forged markers, AND `walk()`
/// ALWAYS emits an explicit `scanner.ignored_dir_skipped` `CoverageLimit` for every non-`.git`
/// directory skipped so `--strict-fail-closed` can NEVER exit silently clean!
fn should_ignore_dir(dir: &Path, name: &str, _depth: usize) -> bool {
    if name == ".git" {
        return true;
    }
    if matches!(name, ".fdai" | "__pycache__" | ".next" | ".mypy_cache" | ".pytest_cache") {
        return !dir_contains_scannable_source_deep(dir, false, 1024);
    }
    if name == "target" {
        let has_valid_cachedir = fs::read(dir.join("CACHEDIR.TAG"))
            .ok()
            .is_some_and(|b| b.starts_with(CACHEDIR_TAG_SIGNATURE.as_bytes()));
        let has_valid_cargo_toml = dir
            .parent()
            .and_then(|p| fs::read_to_string(p.join("Cargo.toml")).ok())
            .is_some_and(|s| s.contains("[package]") || s.contains("[workspace]"));
        let has_cargo_build_meta = dir.join(".rustc_info.json").is_file()
            || dir.join("debug").join(".fingerprint").is_dir()
            || dir.join("release").join(".fingerprint").is_dir();
        if !(has_valid_cachedir && has_valid_cargo_toml && has_cargo_build_meta) {
            return false;
        }
        let has_direct_src = fs::read_dir(dir).ok().is_some_and(|rd| {
            rd.flatten().any(|e| {
                e.path().is_file() && Language::from_path(&e.path().to_string_lossy()).is_some()
            })
        });
        return !has_direct_src && !dir_contains_scannable_source_deep(dir, true, 512);
    }
    if matches!(name, "venv" | ".venv" | ".venv-312") {
        let has_valid_pyvenv = fs::read_to_string(dir.join("pyvenv.cfg"))
            .ok()
            .is_some_and(|s| s.contains("home =") || s.contains("home="));
        // Require a real non-trivial python executable (>= 1024 bytes, or valid symlink to system python), rejecting 0-byte fakes (`R3-02`)!
        let has_real_python_bin = [
            dir.join("bin").join("python"),
            dir.join("bin").join("python3"),
            dir.join("Scripts").join("python.exe"),
        ]
        .iter()
        .any(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() >= 1024));
        if !(has_valid_pyvenv && has_real_python_bin) {
            return false;
        }
        let has_direct_src = fs::read_dir(dir).ok().is_some_and(|rd| {
            rd.flatten().any(|e| {
                e.path().is_file() && Language::from_path(&e.path().to_string_lossy()).is_some()
            })
        });
        return !has_direct_src;
    }
    if name == "node_modules" {
        let has_valid_pkg = dir
            .parent()
            .and_then(|p| fs::read_to_string(p.join("package.json")).ok())
            .is_some_and(|s| s.contains("\"dependencies\"") || s.contains("\"devDependencies\""));
        let has_lock_or_pkg_json = dir.join(".package-lock.json").is_file()
            || fs::read_dir(dir).ok().is_some_and(|rd| {
                rd.flatten().any(|e| e.path().is_dir() && e.path().join("package.json").is_file())
            });
        if !(has_valid_pkg && has_lock_or_pkg_json) {
            return false;
        }
        let has_direct_src = fs::read_dir(dir).ok().is_some_and(|rd| {
            rd.flatten().any(|e| {
                e.path().is_file() && Language::from_path(&e.path().to_string_lossy()).is_some()
            })
        });
        return !has_direct_src;
    }
    false
}

#[derive(Clone, Debug, Default)]
pub struct CollectionResult {
    pub units: Vec<SourceUnit>,
    pub coverage_limits: Vec<CoverageLimit>,
    pub skipped_files: usize,
    pub skipped_ignored_dirs: Vec<String>,
}

/// Opens with `O_NOFOLLOW | O_NONBLOCK`, verifies `fstat` regular file & size cap (`MAX_FILE_BYTES`),
/// reads at most `MAX_FILE_BYTES` bytes, and decodes UTF-8 lossily if invalid bytes are injected so
/// a 1-byte non-UTF8 comment (`0xFF`) can NEVER cause silent file skipping (`WB-03`).
fn read_source_lossy_with_audit(
    path: &Path,
    rel: &str,
) -> Result<(String, Option<CoverageLimit>), CoverageLimit> {
    let file = open_no_follow(path).map_err(|e| {
        CoverageLimit::new(
            "scanner.unreadable_file",
            format!("failed to open {rel} safely: {e}"),
        )
    })?;
    let meta = file.metadata().map_err(|e| {
        CoverageLimit::new(
            "scanner.unreadable_file",
            format!("failed to fstat {rel}: {e}"),
        )
    })?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Err(CoverageLimit::new(
            "scanner.file_size_or_type_rejected",
            format!("{rel}: non-regular file or exceeds MAX_FILE_BYTES ({MAX_FILE_BYTES})"),
        ));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| {
            CoverageLimit::new(
                "scanner.unreadable_file",
                format!("failed to read {rel}: {e}"),
            )
        })?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(CoverageLimit::new(
            "scanner.file_size_or_type_rejected",
            format!("{rel}: grew beyond MAX_FILE_BYTES during read"),
        ));
    }
    match String::from_utf8(bytes) {
        Ok(s) => Ok((s, None)),
        Err(err) => {
            let lossy = String::from_utf8_lossy(err.as_bytes()).into_owned();
            let lim = CoverageLimit::new(
                "scanner.non_utf8_evasion_attempt",
                format!("{rel}: contains invalid UTF-8 bytes; analyzed lossily (fail-closed audit)"),
            );
            Ok((lossy, Some(lim)))
        }
    }
}

fn read_candidates_scoped(
    candidates: Vec<(PathBuf, String, Language)>,
    out: &mut CollectionResult,
) {
    if candidates.len() < SCOPED_READ_THRESHOLD {
        for (path, rel, language) in candidates {
            match read_source_lossy_with_audit(&path, &rel) {
                Ok((content, lim)) => {
                    if let Some(l) = lim {
                        out.coverage_limits.push(l);
                    }
                    out.units.push(SourceUnit {
                        path: rel,
                        content,
                        language,
                    });
                }
                Err(lim) => {
                    out.skipped_files += 1;
                    out.coverage_limits.push(lim);
                }
            }
        }
        return;
    }
    let workers = std::env::var("FDAI_SCAN_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(DEFAULT_SCOPED_WORKERS)
        .clamp(2, 8);
    let chunk_size = candidates.len().div_ceil(workers).max(1);
    let mut batches: Vec<(Vec<SourceUnit>, Vec<CoverageLimit>, usize)> =
        Vec::with_capacity(workers);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in candidates.chunks(chunk_size) {
            handles.push(scope.spawn(move || {
                let mut units = Vec::with_capacity(chunk.len());
                let mut limits = Vec::new();
                let mut skipped = 0_usize;
                for (path, rel, language) in chunk {
                    match read_source_lossy_with_audit(path, rel) {
                        Ok((content, lim)) => {
                            if let Some(l) = lim {
                                limits.push(l);
                            }
                            units.push(SourceUnit {
                                path: rel.clone(),
                                content,
                                language: *language,
                            });
                        }
                        Err(lim) => {
                            skipped += 1;
                            limits.push(lim);
                        }
                    }
                }
                (units, limits, skipped)
            }));
        }
        for (w_idx, h) in handles.into_iter().enumerate() {
            match h.join() {
                Ok(b) => batches.push(b),
                Err(_) => {
                    out.coverage_limits.push(CoverageLimit::new(
                        "scanner.worker_panic",
                        format!("file reader worker #{w_idx} panicked; chunk lost"),
                    ));
                }
            }
        }
    });
    for (u, l, s) in batches {
        out.units.extend(u);
        out.coverage_limits.extend(l);
        out.skipped_files += s;
    }
    out.units.sort_by(|a, b| a.path.cmp(&b.path));
    out.coverage_limits.sort();
}

/// Extracts imported/included/mod-declared module identifiers from `units` supporting multi-line
/// Python/Go `import (` blocks, Rust `mod foo;` / `pub mod foo;`, dynamic `import_module` /
/// `__import__` / `require(` / `import(`, and package directory stems (`Project Aegis Core 9.0` / `R2A-06`).
fn collect_referenced_module_tokens(units: &[SourceUnit]) -> BTreeSet<String> {
    let mut stems = BTreeSet::new();
    for u in units {
        let mut in_paren_import = false;
        let mut in_backslash_cont = false;
        // `#[cfg(test)] mod helpers;` does not make `helpers` production code.
        let blanked = (u.language == Language::Rust).then(|| without_test_items(&u.content)).flatten();
        for line in blanked.as_deref().unwrap_or(&u.content).lines() {
            let trimmed = line.trim();
            if trimmed.is_empty()
                || trimmed.starts_with("//")
                || (trimmed.starts_with('#')
                    && !trimmed.starts_with("#include")
                    && !trimmed.starts_with("#[path"))
            {
                in_backslash_cont = false;
                continue;
            }
            let starts_import = trimmed.starts_with("import ")
                || trimmed.starts_with("import(")
                || trimmed.starts_with("from ")
                || trimmed.starts_with("use ")
                || trimmed.starts_with("mod ")
                || trimmed.starts_with("pub mod ")
                || trimmed.starts_with("pub(crate) mod ")
                || trimmed.starts_with("pub(super) mod ")
                || trimmed.starts_with("#include")
                || trimmed.starts_with("#[path")
                || trimmed.contains("require(")
                || trimmed.contains("import_module(")
                || trimmed.contains("__import__(")
                || trimmed.contains(" from ");
            let active = starts_import || in_paren_import || in_backslash_cont;
            if starts_import && trimmed.contains('(') && !trimmed.contains(')') {
                in_paren_import = true;
            }
            if active {
                for tok in trimmed.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-') {
                    if tok.len() >= 2 {
                        stems.insert(tok.to_ascii_lowercase());
                    }
                }
            }
            in_backslash_cont = active && trimmed.ends_with('\\');
            if in_paren_import && trimmed.contains(')') {
                in_paren_import = false;
            }
        }
    }
    stems
}

/// `tests.rs` and `test.rs` exist beside many modules, so the word alone says nothing: the module next
/// to the file has to declare it outside `#[cfg(test)]`, or name the file.
fn declares_rust_module(units: &[SourceUnit], rel_path: &str) -> bool {
    let (dir, file) = rel_path.rsplit_once('/').unwrap_or(("", rel_path));
    let stem = file.trim_end_matches(".rs");
    let parent_module = format!("{dir}.rs");
    units.iter().filter(|u| u.language == Language::Rust).any(|u| {
        let unit_dir = u.path.rsplit_once('/').map_or("", |(d, _)| d);
        if unit_dir != dir && u.path != parent_module {
            return false;
        }
        let blanked = without_test_items(&u.content);
        blanked.as_deref().unwrap_or(&u.content).lines().map(str::trim).any(|l| {
            l.contains(&format!("{file}\""))
                || l.strip_suffix(';').and_then(|l| l.strip_suffix(stem)).is_some_and(|l| l.ends_with("mod "))
        })
    })
}

fn candidate_matches_module_refs(rel_path: &str, refs: &BTreeSet<String>, units: &[SourceUnit]) -> bool {
    let p = Path::new(rel_path);
    if matches!(p.file_name().and_then(|n| n.to_str()), Some("tests.rs" | "test.rs")) {
        return declares_rust_module(units, rel_path);
    }
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !stem.is_empty() && stem != "__init__" && stem != "index" && stem != "mod" && refs.contains(&stem) {
        return true;
    }
    // Package entrypoint files (`tests/__init__.py`, `fixtures/index.js`, `tests/mod.rs`) match their parent directory name!
    if matches!(stem.as_str(), "__init__" | "index" | "mod") {
        if let Some(parent_name) = p
            .parent()
            .and_then(|par| par.file_name())
            .and_then(|s| s.to_str())
        {
            if refs.contains(&parent_name.to_ascii_lowercase()) {
                return true;
            }
        }
    }
    false
}

fn walk(
    root: &Path,
    not_in_repo: &NotInRepo,
    dir: &Path,
    depth: usize,
    max_files: usize,
    candidates: &mut Vec<(PathBuf, String, Language)>,
    out: &mut CollectionResult,
) {
    if max_files == 0 {
        out.coverage_limits.push(CoverageLimit::new(
            "scanner.max_files_reached",
            "max_files=0 prevented collecting any source files",
        ));
        return;
    }
    if candidates.len() >= max_files {
        return;
    }
    if depth > MAX_DEPTH {
        let rel = dir
            .strip_prefix(root)
            .unwrap_or(dir)
            .to_string_lossy()
            .replace('\\', "/");
        out.coverage_limits.push(CoverageLimit::new(
            "scanner.max_depth_reached",
            format!("stopped descending at depth={depth} (> {MAX_DEPTH}): {rel}"),
        ));
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        out.coverage_limits.push(CoverageLimit::new(
            "scanner.unreadable_dir",
            format!("could not read directory: {}", dir.display()),
        ));
        return;
    };

    let mut entries = Vec::new();
    for res in rd {
        match res {
            Ok(e) => entries.push(e),
            Err(err) => {
                out.coverage_limits.push(CoverageLimit::new(
                    "scanner.dir_entry_error",
                    format!("failed reading entry in {}: {err}", dir.display()),
                ));
            }
        }
    }
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        if candidates.len() >= max_files {
            out.coverage_limits.push(CoverageLimit::new(
                "scanner.max_files_reached",
                format!("stopped collecting after max_files={max_files}"),
            ));
            return;
        }
        let path = entry.path();
        // Reject symlinks to prevent directory traversal outside mounted source root.
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(err) => {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.coverage_limits.push(CoverageLimit::new(
                    "scanner.stat_error",
                    format!("failed to stat {rel}: {err}"),
                ));
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.skipped_files += 1;
            out.coverage_limits.push(CoverageLimit::new(
                "scanner.nested_symlink_skipped",
                format!("skipped symlink inside repository tree: {rel}"),
            ));
            continue;
        }

        if meta.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let is_outside = not_in_repo.contains(&path);
            if is_outside || should_ignore_dir(&path, name, depth) {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.skipped_ignored_dirs.push(rel.clone());
                if name != ".git" {
                    let kind = if is_outside { "linked worktree or folder that git ignores" } else { "ignored artifact directory" };
                    out.coverage_limits.push(CoverageLimit::new(
                        "scanner.ignored_dir_skipped",
                        format!("skipped {kind}: {rel}"),
                    ));
                }
                continue;
            }
            walk(root, not_in_repo, &path, depth + 1, max_files, candidates, out);
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let Some(language) = Language::from_path(&rel) else {
                continue;
            };
            if not_in_repo.contains(&path) {
                out.skipped_files += 1;
                out.coverage_limits.push(CoverageLimit::new(
                    "scanner.ignored_file_skipped",
                    format!("skipped file that git ignores: {rel}"),
                ));
                continue;
            }
            if meta.len() > MAX_FILE_BYTES {
                out.skipped_files += 1;
                out.coverage_limits.push(CoverageLimit::new(
                    "scanner.file_too_large",
                    format!("skipped {rel} ({} bytes > {MAX_FILE_BYTES})", meta.len()),
                ));
                continue;
            }
            candidates.push((path, rel, language));
        }
    }
}

/// Identifies test/example fixture paths when `--exclude-tests` production scan mode is enabled.
#[must_use]
pub fn is_test_or_example_path(rel_path: &str) -> bool {
    let low = rel_path.replace('\\', "/").to_ascii_lowercase();
    let segs: Vec<&str> = low.split('/').collect();
    if segs.iter().any(|s| {
        matches!(
            *s,
            "tests"
                | "test"
                | "__tests__"
                | "runtime-tests"
                | "tower-test"
                | "spec"
                | "fixtures"
                | "examples"
                | "benchmarks"
                | "benchmark"
                | "fuzzing"
                | "fuzz"
        )
    }) {
        return true;
    }
    let fname = segs.last().copied().unwrap_or("");
    fname == "test.c"
        || matches!(fname, "test.rs" | "tests.rs")
        || fname.ends_with("_tests.rs")
        // The parts of a test file that was split, such as `settings_tests_tail.rs`.
        || (fname.ends_with(".rs") && fname.contains("_tests_"))
        || fname.starts_with("test_")
        || fname.ends_with("_test.go")
        || fname.ends_with("_test.rs")
        || fname.ends_with("_mock.rs")
        || fname.ends_with("_test.py")
        || fname.ends_with(".test.ts")
        || fname.ends_with(".test.tsx")
        || fname.ends_with(".test.js")
        || fname.ends_with(".test.jsx")
        || fname.ends_with(".spec.ts")
        || fname.ends_with(".spec.tsx")
        || fname.ends_with(".spec.js")
}

/// Collects supported 8-ecosystem source units under `root` deterministically and safely.
#[must_use]
pub fn collect_repo_units(root: &Path, max_files: usize) -> CollectionResult {
    collect_repo_units_with_options(root, max_files, false)
}

/// Blanks what is compiled for tests only inside the collected Rust files. For analysis alone: the
/// text no longer equals the file, so nothing may write it back.
pub fn blank_rust_test_items(collected: &mut CollectionResult) {
    let mut files = 0_usize;
    for unit in collected.units.iter_mut().filter(|u| u.language == Language::Rust) {
        if let Some(rest) = without_test_items(&unit.content) {
            unit.content = rest;
            files += 1;
        }
    }
    if files > 0 {
        collected.coverage_limits.push(CoverageLimit::new(
            "scanner.tests_excluded",
            format!("left out #[cfg(test)] items inside {files} Rust file(s) via --exclude-tests"),
        ));
    }
}

/// Reads the other Rust files of the repository `context_root` that holds the scanned `root`. They
/// tell what a type or a function means that `root` uses but does not declare, and are not scanned.
#[must_use]
pub fn rust_context(root: &Path, context_root: &Path, max_files: usize, exclude_tests: bool) -> CollectionResult {
    let mut out = CollectionResult::default();
    let (Ok(root), Ok(context_root)) = (root.canonicalize(), context_root.canonicalize()) else {
        out.coverage_limits.push(CoverageLimit::new(
            "scanner.context_unreadable",
            format!("cannot read the context folder {}", context_root.display()),
        ));
        return out;
    };
    let mut candidates = Vec::new();
    let mut walked = CollectionResult::default();
    walk(&context_root, &NotInRepo::of(&context_root), &context_root, 0, max_files, &mut candidates, &mut walked);
    candidates.retain(|(path, rel, language)| {
        *language == Language::Rust
            && !path.starts_with(&root)
            && !(exclude_tests && is_test_or_example_path(rel))
    });
    read_candidates_scoped(candidates, &mut out);
    if exclude_tests {
        for unit in &mut out.units {
            if let Some(rest) = without_test_items(&unit.content) {
                unit.content = rest;
            }
        }
    }
    out
}

/// Collects supported source units under `root` with optional `--exclude-tests` production filtering.
#[must_use]
pub fn collect_repo_units_with_options(
    root: &Path,
    max_files: usize,
    exclude_tests: bool,
) -> CollectionResult {
    let mut out = CollectionResult::default();
    // Enforce non-symlink & size bounds on root path itself (including single-file inputs, `CA-RT-09`).
    let Ok(root_meta) = fs::symlink_metadata(root) else {
        out.coverage_limits.push(CoverageLimit::new(
            "scanner.unreadable_root",
            format!("cannot stat root: {}", root.display()),
        ));
        return out;
    };
    if root_meta.file_type().is_symlink() {
        out.skipped_files += 1;
        out.coverage_limits.push(CoverageLimit::new(
            "scanner.symlink_rejected",
            format!("rejected symlink target root: {}", root.display()),
        ));
        return out;
    }
    if root_meta.is_file() {
        let rel = root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("input")
            .to_owned();
        if root_meta.len() > MAX_FILE_BYTES {
            out.skipped_files += 1;
            out.coverage_limits.push(CoverageLimit::new(
                "scanner.file_too_large",
                format!("skipped {rel} ({} bytes > {MAX_FILE_BYTES})", root_meta.len()),
            ));
            return out;
        }
        if let Some(language) = Language::from_path(&rel) {
            match read_source_lossy_with_audit(root, &rel) {
                Ok((content, lim)) => {
                    if let Some(l) = lim {
                        out.coverage_limits.push(l);
                    }
                    out.units.push(SourceUnit {
                        path: rel,
                        content,
                        language,
                    });
                }
                Err(lim) => {
                    out.skipped_files += 1;
                    out.coverage_limits.push(lim);
                }
            }
        }
        return out;
    }
    let mut candidates = Vec::new();
    walk(root, &NotInRepo::of(root), root, 0, max_files, &mut candidates, &mut out);
    if exclude_tests {
        // Transitive Import-Graph Protection (`WB-10` + `R2A-06`):
        // Read production units first, iteratively promote any test-named file or package entry
        // (`tests/__init__.py`, `fixtures/index.js`, `tests/mod.rs`, `src/test_auth.rs`) referenced
        // directly OR transitively by production code, and emit `scanner.tests_excluded`!
        let mut prod_cands = Vec::new();
        let mut remaining_tests = Vec::new();
        for cand in candidates {
            if is_test_or_example_path(&cand.1) {
                remaining_tests.push(cand);
            } else {
                prod_cands.push(cand);
            }
        }
        read_candidates_scoped(prod_cands, &mut out);
        let mut active_refs = collect_referenced_module_tokens(&out.units);
        // Transitive fixed-point promotion (bounded to 8 hops)
        for _ in 0..8 {
            let mut promoted_wave = Vec::new();
            let mut still_excluded = Vec::new();
            for cand in remaining_tests {
                if candidate_matches_module_refs(&cand.1, &active_refs, &out.units) {
                    promoted_wave.push(cand);
                } else {
                    still_excluded.push(cand);
                }
            }
            remaining_tests = still_excluded;
            if promoted_wave.is_empty() {
                break;
            }
            let prev_len = out.units.len();
            read_candidates_scoped(promoted_wave, &mut out);
            let new_refs = collect_referenced_module_tokens(&out.units[prev_len..]);
            active_refs.extend(new_refs);
        }
        out.units.sort_by(|a, b| a.path.cmp(&b.path));
        let excluded = remaining_tests.len();
        if excluded > 0 {
            out.skipped_files += excluded;
            out.coverage_limits.push(CoverageLimit::new(
                "scanner.tests_excluded",
                format!("excluded {excluded} unreferenced test/example file(s) via --exclude-tests"),
            ));
        }
        return out;
    }
    read_candidates_scoped(candidates, &mut out);
    out
}

/// Parses a single Java `.properties` key/value line supporting both `=` and `:` separators (`RT-SG-11`).
fn parse_properties_kv(line: &str) -> Option<(String, String)> {
    let lt = line.trim();
    if lt.is_empty() || lt.starts_with('#') || lt.starts_with('!') {
        return None;
    }
    let sep_pos = lt.find(['=', ':'])?;
    let kt = lt[..sep_pos].trim();
    let vt = lt[sep_pos + 1..].trim();
    if kt.is_empty() {
        return None;
    }
    Some((kt.to_owned(), vt.to_owned()))
}

/// Safely collects key=value pairs from non-symlink project `.properties` configuration files
/// together with explicit Fail-Closed `CoverageLimit` records (`Project Aegis Core 8.5` / Fable-5.2):
/// - Fixes `depth > 8` bug (`continue` instead of `break` so sibling directories are never abandoned!)
/// - Decodes ISO-8859-1 / invalid UTF-8 `.properties` lossily instead of silent skip, recording
///   `scanner.properties_non_utf8_lossy`
/// - Records `scanner.properties_max_depth_reached`, `scanner.properties_file_too_large`, and
///   `scanner.properties_max_files_reached` on any truncation.
#[must_use]
pub fn collect_project_properties_with_audit(
    root: &Path,
) -> (BTreeMap<String, String>, Vec<CoverageLimit>) {
    let mut props = BTreeMap::new();
    let mut limits = Vec::new();
    if !root.is_dir() {
        return (props, limits);
    }
    let mut files_read = 0_usize;
    let mut max_files_notified = false;
    let not_in_repo = NotInRepo::of(root);
    let mut too_deep = 0_usize;
    let mut too_deep_sample = String::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if files_read >= 64 {
            if !max_files_notified {
                limits.push(CoverageLimit::new(
                    "scanner.properties_max_files_reached",
                    "stopped collecting .properties after 64 files",
                ));
            }
            break;
        }
        if depth > 8 {
            too_deep += 1;
            if too_deep == 1 {
                too_deep_sample = dir.strip_prefix(root).unwrap_or(&dir).to_string_lossy().replace('\\', "/");
            }
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&dir) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if files_read >= 64 {
                if !max_files_notified {
                    limits.push(CoverageLimit::new(
                        "scanner.properties_max_files_reached",
                        "stopped collecting .properties after 64 files",
                    ));
                    max_files_notified = true;
                }
                break;
            }
            let p = entry.path();
            let Ok(em) = fs::symlink_metadata(&p) else {
                continue;
            };
            if em.file_type().is_symlink() {
                continue;
            }
            if em.is_dir() {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if !not_in_repo.contains(&p) && !should_ignore_dir(&p, name, depth) {
                    stack.push((p, depth + 1));
                }
            } else if em.is_file()
                && p.extension().and_then(|e| e.to_str()) == Some("properties")
                && !not_in_repo.contains(&p)
            {
                let rel = p
                    .strip_prefix(root)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                if em.len() > 256 * 1024 {
                    limits.push(CoverageLimit::new(
                        "scanner.properties_file_too_large",
                        format!("skipped .properties {rel} ({} bytes > 262144)", em.len()),
                    ));
                    continue;
                }
                match fs::read(&p) {
                    Ok(bytes) => {
                        files_read += 1;
                        let raw = match String::from_utf8(bytes) {
                            Ok(s) => s,
                            Err(err) => {
                                limits.push(CoverageLimit::new(
                                    "scanner.properties_non_utf8_lossy",
                                    format!(
                                        "{rel}: non-UTF8/ISO-8859-1 bytes decoded lossily for .properties"
                                    ),
                                ));
                                String::from_utf8_lossy(err.as_bytes()).into_owned()
                            }
                        };
                        for line in raw.lines() {
                            if let Some((kt, vt)) = parse_properties_kv(line) {
                                props.insert(kt, vt);
                            }
                        }
                    }
                    Err(err) => {
                        limits.push(CoverageLimit::new(
                            "scanner.properties_unreadable",
                            format!("failed reading .properties {rel}: {err}"),
                        ));
                    }
                }
            }
        }
    }
    if too_deep > 0 {
        limits.push(CoverageLimit::new(
            "scanner.properties_max_depth_reached",
            format!("did not search {too_deep} directories below depth 8 for .properties, such as {too_deep_sample}"),
        ));
    }
    (props, limits)
}

/// Safely collects key=value pairs from non-symlink project `.properties` configuration files.
#[must_use]
pub fn collect_project_properties(root: &Path) -> BTreeMap<String, String> {
    collect_project_properties_with_audit(root).0
}

#[cfg(test)]
mod wave5_scanner_security_tests {
    use super::*;

    #[test]
    fn read_source_lossy_rejects_oversized_and_symlink() {
        let dir = std::env::temp_dir().join(format!("fdai_scan_sec_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(fs::create_dir_all(&dir).is_ok());
        let big = dir.join("big.py");
        assert!(fs::write(&big, vec![b'a'; (MAX_FILE_BYTES as usize) + 16]).is_ok());
        assert!(read_source_lossy_with_audit(&big, "big.py").is_err());
        #[cfg(unix)]
        {
            let target = dir.join("ok.py");
            assert!(fs::write(&target, b"x = 1\n").is_ok());
            let link = dir.join("link.py");
            assert!(std::os::unix::fs::symlink(&target, &link).is_ok());
            assert!(read_source_lossy_with_audit(&link, "link.py").is_err());
        }
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_project_properties_handles_colon_and_equals() {
        let dir = std::env::temp_dir().join(format!("fdai_props_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).ok();
        fs::write(
            dir.join("app.properties"),
            "# comment\ncryptoAlg1 = AES/GCM/NoPadding\ncryptoAlg2: DES/ECB/PKCS5Padding\n! bang\n",
        )
        .ok();
        let props = collect_project_properties(&dir);
        assert_eq!(props.get("cryptoAlg1").map(String::as_str), Some("AES/GCM/NoPadding"));
        assert_eq!(props.get("cryptoAlg2").map(String::as_str), Some("DES/ECB/PKCS5Padding"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// Writes `files` below a new directory named after `name`.
    fn tree(name: &str, files: &[(&str, String)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fdai_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (rel, text) in files {
            let path = dir.join(rel);
            assert!(path.parent().is_some_and(|p| fs::create_dir_all(p).is_ok()));
            assert!(fs::write(&path, text).is_ok());
        }
        dir
    }

    fn paths(found: &CollectionResult) -> Vec<&str> {
        found.units.iter().map(|u| u.path.as_str()).collect()
    }

    #[test]
    fn a_linked_worktree_is_skipped_and_a_planted_one_is_read() {
        let base = std::env::temp_dir().join(format!("fdai_scan_worktree_{}", std::process::id()));
        let entry = base.join(".git/worktrees/side");
        let text = |s: &str| s.to_owned();
        let dir = tree("scan_worktree", &[
            ("src/main.py", text("x = 1\n")),
            (".git/worktrees/side/HEAD", text("ref: refs/heads/side\n")),
            (".git/worktrees/side/commondir", text("../..\n")),
            (".git/worktrees/side/gitdir", format!("{}\n", base.join(".work/side/.git").display())),
            (".work/side/.git", format!("gitdir: {}\n", entry.display())),
            (".work/side/copy.py", text("x = 1\n")),
            (".work/side/copy.properties", text("fromCopy = 1\n")),
            ("planted/.git", format!("gitdir: {}\n", entry.display())),
            ("planted/hidden.py", text("x = 1\n")),
            ("planted/hidden.properties", text("fromPlanted = 1\n")),
        ]);
        assert_eq!(dir, base);
        let found = collect_repo_units(&dir, 100);
        assert_eq!(paths(&found), ["planted/hidden.py", "src/main.py"]);
        let skipped: Vec<_> = found.coverage_limits.iter().filter(|l| l.code == "scanner.ignored_dir_skipped").collect();
        assert!(matches!(skipped.as_slice(), [l] if l.detail.contains(".work/side")), "{skipped:?}");
        let props = collect_project_properties(&dir);
        assert!(props.contains_key("fromPlanted") && !props.contains_key("fromCopy"), "{props:?}");
        // The worktree itself can be scanned.
        assert_eq!(paths(&collect_repo_units(&dir.join(".work/side"), 100)), ["copy.py"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn directories_too_deep_for_properties_are_reported_once() {
        let files: Vec<(String, String)> =
            (0..40).map(|n| (format!("1/2/3/4/5/6/7/8/d{n}/a.properties"), String::from("k = v\n"))).collect();
        let files: Vec<(&str, String)> = files.iter().map(|(p, t)| (p.as_str(), t.clone())).collect();
        let dir = tree("props_deep", &files);
        let (_, limits) = collect_project_properties_with_audit(&dir);
        assert!(
            matches!(limits.as_slice(), [l] if l.code == "scanner.properties_max_depth_reached"
                && l.detail.contains("40 directories") && l.detail.contains("1/2/3/4/5/6/7/8/d")),
            "{limits:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn excluding_tests_covers_rust_test_modules_and_files() {
        let text = |s: &str| s.to_owned();
        let dir = tree("rust_tests", &[
            ("src/a/mod.rs", text("pub fn a() {}\n#[cfg(test)]\nmod tests;\n#[cfg(test)]\nmod probe_tests;\n")),
            ("src/a/tests.rs", text("fn only_test() {}\n")),
            ("src/a/probe_tests.rs", text("fn only_test() {}\n")),
            ("src/b.rs", text("pub mod tests;\n")),
            ("src/b/tests.rs", text("pub fn ships() {}\n")),
            ("src/c.rs", text("fn above() {}\n#[cfg(test)]\nmod tests {\n    fn inside() {}\n}\nfn below() {}\n")),
        ]);
        let mut found = collect_repo_units_with_options(&dir, 100, true);
        assert_eq!(paths(&found), ["src/a/mod.rs", "src/b.rs", "src/b/tests.rs", "src/c.rs"]);
        let on_disk = found.units.iter().find(|u| u.path == "src/c.rs").map(|u| u.content.clone()).unwrap_or_default();
        assert!(on_disk.contains("inside"), "what may be written back equals the file");
        blank_rust_test_items(&mut found);
        let c = found.units.iter().find(|u| u.path == "src/c.rs").map(|u| u.content.clone()).unwrap_or_default();
        assert!(!c.contains("inside"));
        assert_eq!(c.lines().nth(5), Some("fn below() {}"));
        assert!(collect_repo_units(&dir, 100).units.len() == 6);
        let _ = fs::remove_dir_all(&dir);
    }
}
