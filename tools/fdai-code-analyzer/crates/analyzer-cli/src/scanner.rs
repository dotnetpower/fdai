//! Sandbox-safe recursive repository collector (symlink-rejecting, bounded file size & count).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use analyzer_edb::{CoverageLimit, Language};
use analyzer_frontends::SourceUnit;

const MAX_FILE_BYTES: u64 = 1024 * 1024; // 1 MiB per source file
const MAX_DEPTH: usize = 20;
const SCOPED_READ_THRESHOLD: usize = 16;
const DEFAULT_SCOPED_WORKERS: usize = 8;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    ".fdai",
    "target",
    "node_modules",
    ".venv",
    ".venv-312",
    "venv",
    "__pycache__",
    "dist",
    "build",
    "_archive",
    "site",
    "mocks",
    "benchmarks_rs",
    ".next",
    ".mypy_cache",
    ".pytest_cache",
    "vendor",
];

#[derive(Clone, Debug, Default)]
pub struct CollectionResult {
    pub units: Vec<SourceUnit>,
    pub coverage_limits: Vec<CoverageLimit>,
    pub skipped_files: usize,
}

fn read_candidates_scoped(
    candidates: Vec<(PathBuf, String, Language)>,
    out: &mut CollectionResult,
) {
    if candidates.len() < SCOPED_READ_THRESHOLD {
        for (path, rel, language) in candidates {
            if let Ok(content) = fs::read_to_string(&path) {
                out.units.push(SourceUnit { path: rel, content, language });
            } else {
                out.skipped_files += 1;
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
    let mut batches: Vec<(Vec<SourceUnit>, usize)> = Vec::with_capacity(workers);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in candidates.chunks(chunk_size) {
            handles.push(scope.spawn(move || {
                let mut units = Vec::with_capacity(chunk.len());
                let mut skipped = 0_usize;
                for (path, rel, language) in chunk {
                    if let Ok(content) = fs::read_to_string(path) {
                        units.push(SourceUnit { path: rel.clone(), content, language: *language });
                    } else {
                        skipped += 1;
                    }
                }
                (units, skipped)
            }));
        }
        for h in handles {
            if let Ok(b) = h.join() {
                batches.push(b);
            }
        }
    });
    for (u, s) in batches {
        out.units.extend(u);
        out.skipped_files += s;
    }
    out.units.sort_by(|a, b| a.path.cmp(&b.path));
}

fn walk(
    root: &Path,
    dir: &Path,
    depth: usize,
    max_files: usize,
    candidates: &mut Vec<(PathBuf, String, Language)>,
    out: &mut CollectionResult,
) {
    if depth > MAX_DEPTH || candidates.len() >= max_files {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        out.coverage_limits.push(CoverageLimit::new(
            "scanner.unreadable_dir",
            format!("could not read directory: {}", dir.display()),
        ));
        return;
    };

    let mut entries: Vec<_> = rd.flatten().collect();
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
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            out.skipped_files += 1;
            continue;
        }

        if meta.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if IGNORED_DIRS.contains(&name) {
                continue;
            }
            walk(root, &path, depth + 1, max_files, candidates, out);
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let Some(language) = Language::from_path(&rel) else {
                continue;
            };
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
            if let Ok(content) = fs::read_to_string(root) {
                out.units.push(SourceUnit {
                    path: rel,
                    content,
                    language,
                });
            }
        }
        return out;
    }
    let mut candidates = Vec::new();
    walk(root, root, 0, max_files, &mut candidates, &mut out);
    if exclude_tests {
        let before = candidates.len();
        candidates.retain(|(_, rel, _)| !is_test_or_example_path(rel));
        let excluded = before.saturating_sub(candidates.len());
        if excluded > 0 {
            out.skipped_files += excluded;
        }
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

/// Safely collects key=value pairs from non-symlink project `.properties` configuration files.
#[must_use]
pub fn collect_project_properties(root: &Path) -> BTreeMap<String, String> {
    let mut props = BTreeMap::new();
    if !root.is_dir() {
        return props;
    }
    let mut files_read = 0_usize;
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 8 || files_read >= 64 {
            break;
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
                if !IGNORED_DIRS.contains(&name) {
                    stack.push((p, depth + 1));
                }
            } else if em.is_file()
                && em.len() <= 256 * 1024
                && p.extension().and_then(|e| e.to_str()) == Some("properties")
            {
                if let Ok(raw) = fs::read_to_string(&p) {
                    files_read += 1;
                    for line in raw.lines() {
                        if let Some((kt, vt)) = parse_properties_kv(line) {
                            props.insert(kt, vt);
                        }
                    }
                }
            }
        }
    }
    props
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
}
