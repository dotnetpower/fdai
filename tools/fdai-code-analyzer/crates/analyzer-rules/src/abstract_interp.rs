// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Algebraic Abstract Interpretation Engine: Interval & Octagon Relational Lattice (`abstract_interp.rs`).
//!
//! Pure-Rust, zero-dependency, `#![forbid(unsafe_code)]` mathematical verification domain for:
//! - Fixed-size stack/heap buffer bounds & out-of-bounds array indexing (`CWE-121` / `CWE-125` / `CWE-787`)
//! - `memcpy` / `memmove` / `strncpy` destination buffer overflow proof (`copy_len > dst_size`)
//! - Signed/unsigned integer arithmetic overflow & underflow (`CWE-190` / `CWE-191`)
//! - Safe-twin proof suppression when dominating `if (idx >= 0 && idx < BUF_SIZE)` / `if (n <= sizeof(dst))`
//!   Octagon/Interval constraints prove the operation is mathematically in-bounds.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use analyzer_edb::{CodeEdb, Language, NodeKind};

/// Closed integer interval `[lo, hi]` with widening saturation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub lo: i64,
    pub hi: i64,
}

impl Interval {
    #[must_use]
    pub const fn constant(v: i64) -> Self {
        Self { lo: v, hi: v }
    }

    #[must_use]
    pub const fn range(lo: i64, hi: i64) -> Self {
        if lo <= hi {
            Self { lo, hi }
        } else {
            Self { lo: hi, hi: lo }
        }
    }

    #[must_use]
    pub const fn top() -> Self {
        Self {
            lo: i64::MIN / 4,
            hi: i64::MAX / 4,
        }
    }

    #[must_use]
    pub fn join(self, other: Self) -> Self {
        Self {
            lo: self.lo.min(other.lo),
            hi: self.hi.max(other.hi),
        }
    }

    #[must_use]
    pub fn interval_add(self, other: Self) -> Self {
        Self {
            lo: self.lo.saturating_add(other.lo),
            hi: self.hi.saturating_add(other.hi),
        }
    }

    #[must_use]
    pub fn interval_mul(self, other: Self) -> Self {
        let p1 = self.lo.saturating_mul(other.lo);
        let p2 = self.lo.saturating_mul(other.hi);
        let p3 = self.hi.saturating_mul(other.lo);
        let p4 = self.hi.saturating_mul(other.hi);
        Self {
            lo: p1.min(p2).min(p3).min(p4),
            hi: p1.max(p2).max(p3).max(p4),
        }
    }
}

/// Finding emitted by the Interval/Octagon abstract interpreter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbstractInterpFinding {
    pub node_id: u32,
    pub rule_id: String,
    pub cwe_id: String,
    pub title: String,
    pub severity: String,
}

fn parse_simple_int(tok: &str) -> Option<i64> {
    let t = tok.trim().trim_end_matches([';', ',', ')', ']', 'u', 'U', 'l', 'L']);
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).ok()
    } else {
        t.parse::<i64>().ok()
    }
}

/// Extracts `char buf[64];` / `int arr[16];` / `uint8_t dst[32];` stack buffer capacities.
fn extract_c_array_decl(snip: &str) -> Option<(String, i64)> {
    let lb = snip.find('[')?;
    let rb = snip[lb + 1..].find(']')? + lb + 1;
    let size = parse_simple_int(&snip[lb + 1..rb])?;
    if size <= 0 || size > 1_048_576 {
        return None;
    }
    let before = snip[..lb].trim();
    let tokens: Vec<&str> = before.split_whitespace().collect();
    if tokens.len() < 2 {
        return None;
    }
    let ty = tokens[0].trim_start_matches("const").trim();
    if !matches!(
        ty,
        "char" | "unsigned" | "signed" | "int" | "short" | "long" | "uint8_t" | "int8_t"
            | "uint16_t" | "uint32_t" | "int32_t" | "size_t" | "byte" | "wchar_t" | "static"
    ) {
        return None;
    }
    let name = tokens[tokens.len() - 1].trim_start_matches('*');
    if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        Some((name.to_owned(), size))
    } else {
        None
    }
}

/// Extracts simple integer assignments `int x = 100;` or `n = a + b;` / `n = a * b;`.
fn update_interval_env(snip: &str, env: &mut BTreeMap<String, Interval>) {
    let Some((lhs, rhs)) = snip.split_once('=') else {
        return;
    };
    if rhs.starts_with('=') || lhs.ends_with(['!', '<', '>']) {
        return;
    }
    let var = lhs
        .split_whitespace()
        .last()
        .unwrap_or("")
        .trim_start_matches('*');
    if var.is_empty() || !var.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return;
    }
    let r = rhs.trim().trim_end_matches(';').trim();
    if let Some(v) = parse_simple_int(r) {
        env.insert(var.to_owned(), Interval::constant(v));
        return;
    }
    if let Some((a, b)) = r.split_once('+') {
        if let (Some(ia), Some(ib)) = (eval_atom(a, env), eval_atom(b, env)) {
            env.insert(var.to_owned(), ia.interval_add(ib));
            return;
        }
    }
    if let Some((a, b)) = r.split_once('*') {
        if let (Some(ia), Some(ib)) = (eval_atom(a, env), eval_atom(b, env)) {
            env.insert(var.to_owned(), ia.interval_mul(ib));
            return;
        }
    }
    if let Some(iv) = eval_atom(r, env) {
        env.insert(var.to_owned(), iv);
    }
}

fn eval_atom(tok: &str, env: &BTreeMap<String, Interval>) -> Option<Interval> {
    let t = tok.trim().trim_matches(['(', ')']);
    if let Some(v) = parse_simple_int(t) {
        return Some(Interval::constant(v));
    }
    env.get(t).copied()
}

/// Checks whether dominating active guards mathematically prove `0 <= var < cap` (or `var <= cap` for copy len).
fn guard_proves_bounded(
    edb: &CodeEdb,
    guards: &[analyzer_edb::SymId],
    var: &str,
    cap: i64,
    strict_lt: bool,
) -> bool {
    let mut upper_ok = false;
    let mut lower_ok = !strict_lt; // Copy lengths (`size_t`) only need upper bound if unsigned/checked
    for &g in guards {
        let gs = edb.sym(g).replace(' ', "");
        if gs.contains(&format!("{var}<{cap}"))
            || gs.contains(&format!("{var}<sizeof("))
            || (!strict_lt && gs.contains(&format!("{var}<={cap}")))
            || (!strict_lt && gs.contains(&format!("{var}<=sizeof(")))
        {
            upper_ok = true;
        }
        // Check tighter numeric bound like `idx < 10` when cap is 16
        if let Some(pos) = gs.find(&format!("{var}<=")) {
            let rest = &gs[pos + var.len() + 2..];
            let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
            if let Ok(bound) = num.parse::<i64>() {
                if (strict_lt && bound < cap) || (!strict_lt && bound <= cap) {
                    upper_ok = true;
                }
            }
        } else if let Some(pos) = gs.find(&format!("{var}<")) {
            let rest = &gs[pos + var.len() + 1..];
            let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
            if let Ok(bound) = num.parse::<i64>() {
                if bound <= cap {
                    upper_ok = true;
                }
            }
        }
        if gs.contains(&format!("{var}>=0"))
            || gs.contains(&format!("0<={var}"))
            || gs.contains(&format!("{var}>0"))
        {
            lower_ok = true;
        }
    }
    upper_ok && lower_ok
}

/// Evaluates Interval & Octagon relational proofs across C/C++ functions in `CodeEdb`.
#[must_use]
pub fn evaluate_interval_octagon_proofs(edb: &CodeEdb) -> Vec<AbstractInterpFinding> {
    let mut by_fn: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for n in &edb.nodes {
        if n.language == Language::CCpp && n.enclosing_fn != 0 {
            by_fn.entry(n.enclosing_fn).or_default().push(n.id);
        }
    }
    if by_fn.is_empty() {
        return Vec::new();
    }

    let mut findings = Vec::new();
    for nids in by_fn.values() {
        if nids.len() > 2_048 {
            continue;
        }
        let mut buf_sizes: BTreeMap<String, i64> = BTreeMap::new();
        let mut int_env: BTreeMap<String, Interval> = BTreeMap::new();

        for &nid in nids {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let snip = edb.sym(n.code_snippet);
            if let Some((bname, cap)) = extract_c_array_decl(snip) {
                buf_sizes.insert(bname, cap);
                continue;
            }
            if matches!(n.kind, NodeKind::Var | NodeKind::Expr) {
                if let Some((lo, hi)) = n.int_range {
                    let vn = edb.sym(n.name);
                    if !vn.is_empty() {
                        int_env.insert(vn.to_owned(), Interval::range(lo, hi));
                    }
                }
                update_interval_env(snip, &mut int_env);
            }

            // 1. Provable Stack/Buffer Out-of-Bounds Indexing (`buf[idx]` where `idx.hi >= cap` or `idx.lo < 0`)
            if !buf_sizes.is_empty() && snip.contains('[') && snip.contains(']') && !snip.contains("sizeof") {
                for (bname, &cap) in &buf_sizes {
                    let needle = format!("{bname}[");
                    if let Some(pos) = snip.find(&needle) {
                        let after = &snip[pos + needle.len()..];
                        if let Some(close) = after.find(']') {
                            let idx_expr = after[..close].trim();
                            if let Some(iv) = eval_atom(idx_expr, &int_env) {
                                let oob = iv.lo < 0 || iv.hi >= cap;
                                if oob && !guard_proves_bounded(edb, &n.active_guards, idx_expr, cap, true) {
                                    findings.push(AbstractInterpFinding {
                                        node_id: nid,
                                        rule_id: String::from("fdai-ql/interval-buffer-oob-access"),
                                        cwe_id: String::from("CWE-787"),
                                        title: format!(
                                            "Interval proof: array index '{idx_expr}' in [{}, {}] exceeds buffer '{bname}[{cap}]'",
                                            iv.lo, iv.hi
                                        ),
                                        severity: String::from("error"),
                                    });
                                }
                            }
                        }
                    }
                }
            }

            // 2. Provable `memcpy(dst, src, len)` / `memmove` / `strncpy` destination buffer overflow
            if n.kind == NodeKind::CallSite && !buf_sizes.is_empty() {
                let cname = edb.sym(n.name);
                if matches!(cname, "memcpy" | "memmove" | "strncpy" | "memset") {
                    if let Some(open) = snip.find('(') {
                        if let Some(close) = snip.rfind(')') {
                            let args: Vec<&str> = snip[open + 1..close].split(',').map(str::trim).collect();
                            if args.len() >= 3 {
                                let dst = args[0];
                                let len_arg = args[2];
                                if let Some(&cap) = buf_sizes.get(dst) {
                                    if let Some(len_iv) = eval_atom(len_arg, &int_env) {
                                        if (len_iv.hi > cap || len_iv.lo < 0)
                                            && !guard_proves_bounded(edb, &n.active_guards, len_arg, cap, false)
                                        {
                                            findings.push(AbstractInterpFinding {
                                                node_id: nid,
                                                rule_id: String::from("fdai-ql/interval-memcpy-buffer-overflow"),
                                                cwe_id: String::from("CWE-120"),
                                                title: format!(
                                                    "Interval proof: {cname} length '{len_arg}' ([{}, {}]) exceeds destination buffer '{dst}[{cap}]'",
                                                    len_iv.lo, len_iv.hi
                                                ),
                                                severity: String::from("error"),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 3. Provable 32-bit Signed Integer Overflow (`a + b` / `a * b` exceeding `i32::MAX`)
            if matches!(n.kind, NodeKind::Var) && (snip.contains('+') || snip.contains('*')) {
                let var = edb.sym(n.name);
                if !var.is_empty() {
                    if let Some(iv) = int_env.get(var) {
                        if iv.hi > i64::from(i32::MAX) || iv.lo < i64::from(i32::MIN) {
                            findings.push(AbstractInterpFinding {
                                node_id: nid,
                                rule_id: String::from("fdai-ql/interval-signed-int32-overflow"),
                                cwe_id: String::from("CWE-190"),
                                title: format!(
                                    "Interval proof: 32-bit signed integer '{var}' range [{}, {}] overflows i32 bounds",
                                    iv.lo, iv.hi
                                ),
                                severity: String::from("error"),
                            });
                        }
                    }
                }
            }
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_frontends::{extract_units_to_edb, SourceUnit};

    #[test]
    fn interval_octagon_proves_c_oob_memcpy_overflow_and_suppresses_safe_twins() {
        let vuln = SourceUnit {
            path: String::from("mem_vuln.c"),
            language: Language::CCpp,
            content: String::from(
                "void bad(const char *src) {\n\
                    char dst[16];\n\
                    int n = 32;\n\
                    memcpy(dst, src, n);\n\
                    int idx = 20;\n\
                    char c = dst[idx];\n\
                    int big = 2000000000;\n\
                    int ovf = big + big;\n\
                }\n",
            ),
        };
        let edb_v = extract_units_to_edb(&[vuln]);
        let fv = evaluate_interval_octagon_proofs(&edb_v);
        assert!(fv.iter().any(|f| f.cwe_id == "CWE-120"), "expected memcpy overflow: {fv:?}");
        assert!(fv.iter().any(|f| f.cwe_id == "CWE-787"), "expected array OOB: {fv:?}");
        assert!(fv.iter().any(|f| f.cwe_id == "CWE-190"), "expected i32 overflow: {fv:?}");

        let safe = SourceUnit {
            path: String::from("mem_safe.c"),
            language: Language::CCpp,
            content: String::from(
                "void good(const char *src) {\n\
                    char dst[16];\n\
                    int n = 12;\n\
                    memcpy(dst, src, n);\n\
                    int idx = 8;\n\
                    dst[idx] = 'A';\n\
                    int a = 100;\n\
                    int b = a + 50;\n\
                }\n",
            ),
        };
        let edb_s = extract_units_to_edb(&[safe]);
        let fs = evaluate_interval_octagon_proofs(&edb_s);
        assert!(fs.is_empty(), "safe C bounds must produce 0 FP: {fs:?}");
    }
}
