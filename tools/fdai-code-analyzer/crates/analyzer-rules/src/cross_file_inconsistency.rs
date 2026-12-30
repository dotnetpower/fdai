// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 2: Cross-File Inconsistency & Lifetime-Contrast Detector (`cross_file_inconsistency.rs`).
//!
//! Surfaces high-value bugs invisible to single-file pattern matchers by contrasting
//! peer call-sites across files within the same codebase:
//! 1. Shallow-copy (`memcpy`) ownership alias missing pointer reset (`CWE-415` double-free)
//! 2. Reference-count release before field dereference (`CWE-416` UAF) vs safe sibling site
//! 3. Missing security guard (auth/lock/bounds) at an outlier peer call-site (`CWE-285`/`CWE-662`)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFileView {
    pub path: String,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossFileInconsistencyFinding {
    pub kind: String,
    pub cwe_id: String,
    pub vulnerable_file: String,
    pub vulnerable_line: u32,
    pub reference_safe_file: String,
    pub reference_safe_line: u32,
    pub peer_key: String,
    pub evidence_summary: String,
    pub execution_authority: bool,
}

fn find_memcpy_target_struct(line: &str) -> Option<String> {
    let pos = line.find("memcpy(")?;
    let rest = &line[pos + 7..];
    let first_arg = rest.split(',').next()?.trim();
    let cleaned = first_arg.trim_start_matches('&').trim_start_matches('*').trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_owned())
    }
}

fn detect_shallow_copy_alias_inconsistencies(
    files: &[SourceFileView],
    out: &mut Vec<CrossFileInconsistencyFinding>,
) {
    struct CopySite {
        file: String,
        line: u32,
        target: String,
        resets_owned_ptr: bool,
    }
    let mut sites: Vec<CopySite> = Vec::new();
    for f in files {
        let lines: Vec<&str> = f.content.lines().collect();
        for (idx, ln) in lines.iter().enumerate() {
            let Some(target) = find_memcpy_target_struct(ln) else {
                continue;
            };
            let end = (idx + 6).min(lines.len());
            let window = lines[idx..end].join("\n").to_ascii_lowercase();
            let resets_owned_ptr = window.contains("= null")
                || window.contains("= nullptr")
                || window.contains("= 0;")
                || window.contains("clone_")
                || window.contains("strdup(");
            sites.push(CopySite {
                file: f.path.clone(),
                line: (idx + 1) as u32,
                target,
                resets_owned_ptr,
            });
        }
    }

    let safe_ref = sites.iter().find(|s| s.resets_owned_ptr);
    if let Some(safe) = safe_ref {
        for bad in sites.iter().filter(|s| !s.resets_owned_ptr) {
            out.push(CrossFileInconsistencyFinding {
                kind: String::from("shallow_copy_missing_pointer_reset"),
                cwe_id: String::from("CWE-415"),
                vulnerable_file: bad.file.clone(),
                vulnerable_line: bad.line,
                reference_safe_file: safe.file.clone(),
                reference_safe_line: safe.line,
                peer_key: format!("memcpy({})", bad.target),
                evidence_summary: format!(
                    "shallow memcpy into `{}` at {}:{} omits owned-pointer reset/clone present at {}:{}",
                    bad.target, bad.file, bad.line, safe.file, safe.line
                ),
                execution_authority: false,
            });
        }
    }
}

fn detect_refcount_order_inconsistencies(
    files: &[SourceFileView],
    out: &mut Vec<CrossFileInconsistencyFinding>,
) {
    let mut safe_site: Option<(String, u32)> = None;
    let mut bad_sites: Vec<(String, u32, String)> = Vec::new();

    for f in files {
        let lines: Vec<&str> = f.content.lines().collect();
        let mut release_line: Option<(usize, String)> = None;
        let mut read_before_release = false;
        for (idx, ln) in lines.iter().enumerate() {
            let low = ln.to_ascii_lowercase();
            if let Some((rel_idx, ref var)) = release_line {
                let deref_pat = format!("{var}->");
                if idx > rel_idx && ln.contains(&deref_pat) && !low.contains("= null") {
                    bad_sites.push((f.path.clone(), (idx + 1) as u32, var.clone()));
                    release_line = None;
                }
            } else if let Some(call_pos) = low
                .find("deref_path(")
                .or_else(|| low.find("release_ref("))
                .or_else(|| low.find("put_ref("))
            {
                let after = &ln[call_pos..];
                if let (Some(lp), Some(rp)) = (after.find('('), after.find(')')) {
                    let arg = after[lp + 1..rp].trim().trim_start_matches('&');
                    if !arg.is_empty() {
                        if read_before_release && safe_site.is_none() {
                            safe_site = Some((f.path.clone(), (idx + 1) as u32));
                        }
                        release_line = Some((idx, arg.to_owned()));
                    }
                }
            } else if ln.contains("->") {
                read_before_release = true;
            }
        }
    }

    if let Some((safe_file, safe_line)) = safe_site {
        for (bad_file, bad_line, var) in bad_sites {
            out.push(CrossFileInconsistencyFinding {
                kind: String::from("refcount_release_before_dereference"),
                cwe_id: String::from("CWE-416"),
                vulnerable_file: bad_file.clone(),
                vulnerable_line: bad_line,
                reference_safe_file: safe_file.clone(),
                reference_safe_line: safe_line,
                peer_key: format!("ref_var:{var}"),
                evidence_summary: format!(
                    "pointer `{var}` dereferenced after refcount release at {bad_file}:{bad_line}, contrasting safe pre-release read at {safe_file}:{safe_line}"
                ),
                execution_authority: false,
            });
        }
    }
}

fn detect_missing_peer_guard_inconsistencies(
    files: &[SourceFileView],
    out: &mut Vec<CrossFileInconsistencyFinding>,
) {
    struct PeerSinkCall {
        file: String,
        line: u32,
        has_guard: bool,
    }
    let mut by_sink: BTreeMap<&'static str, Vec<PeerSinkCall>> = BTreeMap::new();
    let sinks: &[(&'static str, &'static str, &[&'static str])] = &[
        (
            "privileged_write(",
            "CWE-285",
            &["check_auth(", "require_role(", "verify_token(", "authorize("],
        ),
        (
            "mutate_shared_table(",
            "CWE-662",
            &["acquire_lock(", "mutex_lock(", "spin_lock("],
        ),
    ];

    for f in files {
        let lines: Vec<&str> = f.content.lines().collect();
        for (idx, ln) in lines.iter().enumerate() {
            for &(sink, _cwe, guards) in sinks {
                if ln.contains(sink) {
                    let start = idx.saturating_sub(6);
                    let window = lines[start..=idx].join("\n").to_ascii_lowercase();
                    let has_guard = guards.iter().any(|g| window.contains(g));
                    by_sink.entry(sink).or_default().push(PeerSinkCall {
                        file: f.path.clone(),
                        line: (idx + 1) as u32,
                        has_guard,
                    });
                }
            }
        }
    }

    for &(sink, cwe, _guards) in sinks {
        let Some(calls) = by_sink.get(sink) else {
            continue;
        };
        if calls.len() < 3 {
            continue;
        }
        let guarded: Vec<&PeerSinkCall> = calls.iter().filter(|c| c.has_guard).collect();
        let unguarded: Vec<&PeerSinkCall> = calls.iter().filter(|c| !c.has_guard).collect();
        // Minority outlier rule: >= 66% of peers enforce the guard, outlier omits it.
        if guarded.len().saturating_mul(3) >= calls.len().saturating_mul(2) && !unguarded.is_empty()
        {
            let ref_safe = guarded[0];
            for bad in unguarded {
                out.push(CrossFileInconsistencyFinding {
                    kind: String::from("missing_peer_security_guard"),
                    cwe_id: String::from(cwe),
                    vulnerable_file: bad.file.clone(),
                    vulnerable_line: bad.line,
                    reference_safe_file: ref_safe.file.clone(),
                    reference_safe_line: ref_safe.line,
                    peer_key: String::from(sink),
                    evidence_summary: format!(
                        "{}/{} peer call-sites of `{sink}` enforce guard (e.g. {}:{}); omitted at {}:{}",
                        guarded.len(),
                        calls.len(),
                        ref_safe.file,
                        ref_safe.line,
                        bad.file,
                        bad.line
                    ),
                    execution_authority: false,
                });
            }
        }
    }
}

/// Runs all cross-file inconsistency detectors over `files`.
#[must_use]
pub fn detect_cross_file_inconsistencies(
    files: &[SourceFileView],
) -> Vec<CrossFileInconsistencyFinding> {
    let mut out = Vec::new();
    detect_shallow_copy_alias_inconsistencies(files, &mut out);
    detect_refcount_order_inconsistencies(files, &mut out);
    detect_missing_peer_guard_inconsistencies(files, &mut out);
    out.sort_by(|a, b| {
        a.vulnerable_file
            .cmp(&b.vulnerable_file)
            .then_with(|| a.vulnerable_line.cmp(&b.vulnerable_line))
            .then_with(|| a.cwe_id.cmp(&b.cwe_id))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_file_inconsistency_catches_shallow_copy_uaf_and_missing_guard() {
        let files = vec![
            SourceFileView {
                path: String::from("ike_a.c"),
                content: String::from("void reinject(Ctx *dst, Ctx *src) {\n  memcpy(dst, src, sizeof(Ctx));\n  enqueue(dst);\n}\n"),
            },
            SourceFileView {
                path: String::from("ike_d.c"),
                content: String::from("void safe_copy(Ctx *dst, Ctx *src) {\n  memcpy(dst, src, sizeof(Ctx));\n  dst->realm_id = NULL;\n}\n"),
            },
            SourceFileView {
                path: String::from("tcpip_safe.c"),
                content: String::from("void ok(Path *p) {\n  int m = p->mtu;\n  deref_path(p);\n}\n"),
            },
            SourceFileView {
                path: String::from("tcpip_bug.c"),
                content: String::from("void bug(Path *p) {\n  deref_path(p);\n  int m = p->ssrr_len;\n}\n"),
            },
            SourceFileView {
                path: String::from("api_1.c"),
                content: String::from("void h1() { check_auth(req); privileged_write(db); }\n"),
            },
            SourceFileView {
                path: String::from("api_2.c"),
                content: String::from("void h2() { authorize(req); privileged_write(db); }\n"),
            },
            SourceFileView {
                path: String::from("api_3.c"),
                content: String::from("void h3() { privileged_write(db); }\n"),
            },
        ];

        let findings = detect_cross_file_inconsistencies(&files);
        assert!(findings.iter().any(|f| f.cwe_id == "CWE-415" && f.vulnerable_file == "ike_a.c" && f.reference_safe_file == "ike_d.c"));
        assert!(findings.iter().any(|f| f.cwe_id == "CWE-416" && f.vulnerable_file == "tcpip_bug.c" && f.reference_safe_file == "tcpip_safe.c"));
        assert!(findings.iter().any(|f| f.cwe_id == "CWE-285" && f.vulnerable_file == "api_3.c"));
        assert!(findings.iter().all(|f| !f.execution_authority));
    }
}
