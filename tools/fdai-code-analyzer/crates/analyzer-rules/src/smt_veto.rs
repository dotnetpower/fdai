// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage-3 Bounded DPLL(T) SMT v2 Path Feasibility Solver (Dead-Branch Veto).
//!
//! Proves when a candidate flow path traverses mathematically unsatisfiable branch guards:
//! - Bounded DPLL(T) Disjunction (`||` / ` or `) branch splitting (up to 16 branches)
//! - Multi-variable Linear Difference Constraints (`x < y`, `x <= y`, `x - y <= c`) via Bellman-Ford negative cycle detection
//! - Congruence Closure over variable equalities (`x == y`)
//! - Disjoint integer intervals, impossible `len(x) < 0`, literal `false`, negated boolean pairs
//! - String length & safe-character regex allowlist contradictions (`^[a-z0-9_-]+$` / `is_numeric`).

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{CodeEdb, SymId};

const MAX_DPLL_BRANCHES: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SmtVerdict {
    Sat,
    Unsat { reason: String },
}

#[derive(Clone, Debug, Default)]
struct VarConstraints {
    min_inclusive: Option<i64>,
    max_inclusive: Option<i64>,
    eq_int: Option<i64>,
    neq_ints: BTreeSet<i64>,
    eq_str: Option<String>,
    neq_strs: BTreeSet<String>,
    bool_val: Option<bool>,
    alnum_safe_only: bool,
    numeric_only: bool,
}

impl VarConstraints {
    fn check_consistent(&self, var: &str) -> Option<String> {
        if let (Some(lo), Some(hi)) = (self.min_inclusive, self.max_inclusive) {
            if lo > hi {
                return Some(format!("unsat_interval({var}: [{lo}..={hi}])"));
            }
        }
        if let Some(eq) = self.eq_int {
            if self.neq_ints.contains(&eq) {
                return Some(format!("unsat_eq_neq({var} == {eq} && {var} != {eq})"));
            }
            if let Some(lo) = self.min_inclusive {
                if eq < lo {
                    return Some(format!("unsat_eq_below_min({var} == {eq} < {lo})"));
                }
            }
            if let Some(hi) = self.max_inclusive {
                if eq > hi {
                    return Some(format!("unsat_eq_above_max({var} == {eq} > {hi})"));
                }
            }
        }
        if let Some(s) = &self.eq_str {
            if self.neq_strs.contains(s) {
                return Some(format!("unsat_str_eq_neq({var} == {s} && != {s})"));
            }
            if self.numeric_only && !s.bytes().all(|b| b.is_ascii_digit()) {
                return Some(format!("unsat_numeric_regex({var}='{s}')"));
            }
            if self.alnum_safe_only
                && !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Some(format!("unsat_alnum_regex({var}='{s}')"));
            }
        }
        None
    }
}

fn strip_outer_parens(raw: &str) -> &str {
    let mut s = raw.trim();
    while s.starts_with('(') && s.ends_with(')') && s.len() >= 2 {
        let bytes = s.as_bytes();
        let mut depth = 0_i32;
        let mut wraps = true;
        for (i, &b) in bytes.iter().enumerate() {
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 && i + 1 < bytes.len() {
                        wraps = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if wraps && depth == 0 {
            s = s[1..s.len() - 1].trim();
        } else {
            break;
        }
    }
    s
}

/// Splits top-level disjunctive clauses (`||` or ` or `) outside parentheses/quotes.
fn split_top_level_disjuncts(guard: &str) -> Vec<&str> {
    let clean = strip_outer_parens(guard);
    let bytes = clean.as_bytes();
    let mut depth = 0_i32;
    let mut in_sq = false;
    let mut in_dq = false;
    let mut out = Vec::new();
    let mut start = 0_usize;
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' && !in_dq {
            in_sq = !in_sq;
        } else if b == b'"' && !in_sq {
            in_dq = !in_dq;
        } else if !in_sq && !in_dq {
            if b == b'(' {
                depth += 1;
            } else if b == b')' {
                depth -= 1;
            } else if depth == 0 {
                if bytes[i..].starts_with(b"||") {
                    out.push(strip_outer_parens(&clean[start..i]));
                    i += 2;
                    start = i;
                    continue;
                } else if bytes[i..].starts_with(b" or ") {
                    out.push(strip_outer_parens(&clean[start..i]));
                    i += 4;
                    start = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    let tail = strip_outer_parens(&clean[start..]);
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

fn split_conjuncts(guard: &str) -> Vec<&str> {
    let clean = strip_outer_parens(guard);
    let mut parts = Vec::new();
    for p in clean.split("&&") {
        for sub in p.split(" and ") {
            let t = strip_outer_parens(sub);
            if !t.is_empty() {
                parts.push(t);
            }
        }
    }
    parts
}

fn is_var_ident(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('"')
        && !s.starts_with('\'')
        && !s.as_bytes()[0].is_ascii_digit()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

/// Solves a system of integer difference constraints `u - v <= w` via Bellman-Ford.
/// Returns `Some(reason)` if a negative-weight cycle exists (mathematically UNSAT).
fn check_difference_logic_unsat(diff_edges: &[(String, String, i64)]) -> Option<String> {
    if diff_edges.is_empty() {
        return None;
    }
    let mut var_idx: BTreeMap<&str, usize> = BTreeMap::new();
    for (u, v, _) in diff_edges {
        let next = var_idx.len();
        var_idx.entry(u.as_str()).or_insert(next);
        let next2 = var_idx.len();
        var_idx.entry(v.as_str()).or_insert(next2);
    }
    let n = var_idx.len();
    if n == 0 || n > 128 {
        return None;
    }
    let indexed: Vec<(usize, usize, i64)> = diff_edges
        .iter()
        .filter_map(|(u, v, w)| Some((*var_idx.get(u.as_str())?, *var_idx.get(v.as_str())?, *w)))
        .collect();

    // Super-source with 0-distance to all nodes detects any reachable negative cycle.
    let mut dist = vec![0_i64; n];
    for step in 0..=n {
        let mut updated = false;
        for &(u, v, w) in &indexed {
            // Constraint: u - v <= w  <=>  dist[u] <= dist[v] + w
            let cand = dist[v].saturating_add(w);
            if cand < dist[u] {
                if step == n {
                    return Some(String::from("unsat_difference_logic_negative_cycle"));
                }
                dist[u] = cand;
                updated = true;
            }
        }
        if !updated {
            break;
        }
    }
    None
}

/// Checks satisfiability of a set of active branch guard predicates with DPLL(T) disjunction splitting.
#[must_use]
pub fn check_guards_satisfiable(guards: &[&str]) -> SmtVerdict {
    // Expand top-level disjuncts across guards up to MAX_DPLL_BRANCHES.
    let mut branches: Vec<Vec<&str>> = vec![Vec::new()];
    for &raw_guard in guards {
        let disj = split_top_level_disjuncts(raw_guard);
        if disj.len() <= 1 {
            for b in &mut branches {
                b.push(raw_guard);
            }
            continue;
        }
        if branches.len().saturating_mul(disj.len()) > MAX_DPLL_BRANCHES {
            // Conservatively drop overly complex disjunction to preserve soundness.
            continue;
        }
        let mut next_branches = Vec::with_capacity(branches.len() * disj.len());
        for b in &branches {
            for &d in &disj {
                let mut nb = b.clone();
                nb.push(d);
                next_branches.push(nb);
            }
        }
        branches = next_branches;
    }

    let mut last_unsat = String::new();
    for branch in &branches {
        match check_conjunctive_guards_satisfiable(branch) {
            SmtVerdict::Sat => return SmtVerdict::Sat,
            SmtVerdict::Unsat { reason } => last_unsat = reason,
        }
    }
    SmtVerdict::Unsat {
        reason: if last_unsat.is_empty() {
            String::from("unsat_dpll_all_branches")
        } else {
            format!("dpll_all_branches_unsat({last_unsat})")
        },
    }
}

fn check_conjunctive_guards_satisfiable(guards: &[&str]) -> SmtVerdict {
    let mut vars: BTreeMap<String, VarConstraints> = BTreeMap::new();
    let mut var_eq_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut var_neq_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut diff_edges: Vec<(String, String, i64)> = Vec::new();
    let mut must_contain_special: BTreeSet<String> = BTreeSet::new();

    for &raw_guard in guards {
        for atom in split_conjuncts(raw_guard) {
            let lower = atom.to_ascii_lowercase();
            if lower == "false" || lower == "0" || lower == "1 == 0" || lower == "0 == 1" || lower == "true == false" {
                return SmtVerdict::Unsat {
                    reason: format!("literal_false_guard({atom})"),
                };
            }

            // Non-negative length invariant: `len(x) < 0` or `.len() < 0` or `.length < 0`
            if (lower.contains("len(") || lower.contains(".len()") || lower.contains(".length"))
                && (lower.contains("< 0") || lower.contains("<0"))
            {
                return SmtVerdict::Unsat {
                    reason: format!("impossible_negative_length({atom})"),
                };
            }

            // Regex / Character-class allowlist predicates: `is_numeric(x)`, `matches(x, "^[a-z0-9_-]+$")`
            if let Some(inner) = lower
                .strip_prefix("is_numeric(")
                .and_then(|s| s.strip_suffix(')'))
            {
                let v = inner.trim();
                let entry = vars.entry(v.to_owned()).or_default();
                entry.numeric_only = true;
                if let Some(reason) = entry.check_consistent(v) {
                    return SmtVerdict::Unsat { reason };
                }
                continue;
            }
            if let Some(inner) = lower
                .strip_prefix("matches(")
                .and_then(|s| s.strip_suffix(')'))
            {
                if let Some((v_raw, pat_raw)) = inner.split_once(',') {
                    let v = v_raw.trim();
                    let pat = pat_raw.trim().trim_matches(['"', '\'']);
                    if pat == "^[0-9]+$" || pat == "^\\d+$" {
                        let entry = vars.entry(v.to_owned()).or_default();
                        entry.numeric_only = true;
                        if let Some(reason) = entry.check_consistent(v) {
                            return SmtVerdict::Unsat { reason };
                        }
                        continue;
                    }
                    if pat == "^[a-z0-9_-]+$" || pat == "^[a-za-z0-9_-]+$" || pat == "^\\w+$" {
                        let entry = vars.entry(v.to_owned()).or_default();
                        entry.alnum_safe_only = true;
                        if let Some(reason) = entry.check_consistent(v) {
                            return SmtVerdict::Unsat { reason };
                        }
                        continue;
                    }
                }
            }
            if let Some(inner) = lower
                .strip_prefix("contains(")
                .and_then(|s| s.strip_suffix(')'))
            {
                if let Some((v_raw, needle_raw)) = inner.split_once(',') {
                    let v = v_raw.trim();
                    let nt = needle_raw.trim();
                    let needle = nt
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .or_else(|| nt.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                        .unwrap_or(nt);
                    if needle.bytes().any(|b| !b.is_ascii_alphanumeric() && b != b'_' && b != b'-') {
                        must_contain_special.insert(v.to_owned());
                    }
                }
            }

            // Binary comparisons: `==`, `!=`, `<=`, `>=`, `<`, `>`
            if let Some((lhs, rhs)) = atom.split_once("==") {
                let l = lhs.trim();
                let r = rhs.trim();
                if let (Ok(lv), Ok(rv)) = (l.parse::<i64>(), r.parse::<i64>()) {
                    if lv != rv {
                        return SmtVerdict::Unsat {
                            reason: format!("const_eq_false({lv} == {rv})"),
                        };
                    }
                    continue;
                }
                let entry = vars.entry(l.to_owned()).or_default();
                if let Ok(rv) = r.parse::<i64>() {
                    if let Some(prev) = entry.eq_int {
                        if prev != rv {
                            return SmtVerdict::Unsat {
                                reason: format!("conflicting_eq({l} == {prev} && {l} == {rv})"),
                            };
                        }
                    }
                    entry.eq_int = Some(rv);
                } else if r.eq_ignore_ascii_case("true") || r.eq_ignore_ascii_case("false") {
                    let bv = r.eq_ignore_ascii_case("true");
                    if entry.bool_val.is_some_and(|prev| prev != bv) {
                        return SmtVerdict::Unsat {
                            reason: format!("conflicting_bool({l})"),
                        };
                    }
                    entry.bool_val = Some(bv);
                } else if is_var_ident(l) && is_var_ident(r) && l != r {
                    let pair = if l < r {
                        (l.to_owned(), r.to_owned())
                    } else {
                        (r.to_owned(), l.to_owned())
                    };
                    if var_neq_pairs.contains(&pair) {
                        return SmtVerdict::Unsat {
                            reason: format!("conflicting_var_eq({l} == {r} && !=)"),
                        };
                    }
                    var_eq_pairs.insert(pair);
                    // Difference logic: l - r <= 0 && r - l <= 0
                    diff_edges.push((l.to_owned(), r.to_owned(), 0));
                    diff_edges.push((r.to_owned(), l.to_owned(), 0));
                } else {
                    let clean_r = r.trim_matches(['"', '\'']).to_owned();
                    if let Some(prev) = &entry.eq_str {
                        if prev != &clean_r {
                            return SmtVerdict::Unsat {
                                reason: format!("conflicting_str_eq({l}: {prev} vs {clean_r})"),
                            };
                        }
                    }
                    entry.eq_str = Some(clean_r);
                }
                if let Some(reason) = entry.check_consistent(l) {
                    return SmtVerdict::Unsat { reason };
                }
            } else if let Some((lhs, rhs)) = atom.split_once("!=") {
                let l = lhs.trim();
                let r = rhs.trim();
                if l == r {
                    return SmtVerdict::Unsat {
                        reason: format!("irreflexive_neq({l} != {r})"),
                    };
                }
                let pair = if l < r {
                    (l.to_owned(), r.to_owned())
                } else {
                    (r.to_owned(), l.to_owned())
                };
                if var_eq_pairs.contains(&pair) {
                    return SmtVerdict::Unsat {
                        reason: format!("conflicting_var_neq({l} == {r} && {l} != {r})"),
                    };
                }
                var_neq_pairs.insert(pair);
                let entry = vars.entry(l.to_owned()).or_default();
                if let Ok(rv) = r.parse::<i64>() {
                    entry.neq_ints.insert(rv);
                } else {
                    entry.neq_strs.insert(r.trim_matches(['"', '\'']).to_owned());
                }
                if let Some(reason) = entry.check_consistent(l) {
                    return SmtVerdict::Unsat { reason };
                }
            } else if let Some((lhs, rhs)) = atom.split_once("<=") {
                let l = lhs.trim();
                let r = rhs.trim();
                if let Ok(rv) = r.parse::<i64>() {
                    if let Some((lv, rv2)) = l.split_once('-') {
                        let a = lv.trim();
                        let b = rv2.trim();
                        if is_var_ident(a) && is_var_ident(b) {
                            diff_edges.push((a.to_owned(), b.to_owned(), rv));
                            continue;
                        }
                    }
                    let entry = vars.entry(l.to_owned()).or_default();
                    entry.max_inclusive = Some(entry.max_inclusive.map_or(rv, |m| m.min(rv)));
                    if let Some(reason) = entry.check_consistent(l) {
                        return SmtVerdict::Unsat { reason };
                    }
                } else if is_var_ident(l) && is_var_ident(r) {
                    diff_edges.push((l.to_owned(), r.to_owned(), 0));
                }
            } else if let Some((lhs, rhs)) = atom.split_once(">=") {
                let l = lhs.trim();
                let r = rhs.trim();
                if let Ok(rv) = r.parse::<i64>() {
                    let entry = vars.entry(l.to_owned()).or_default();
                    entry.min_inclusive = Some(entry.min_inclusive.map_or(rv, |m| m.max(rv)));
                    if let Some(reason) = entry.check_consistent(l) {
                        return SmtVerdict::Unsat { reason };
                    }
                } else if is_var_ident(l) && is_var_ident(r) {
                    // l >= r  <=>  r - l <= 0
                    diff_edges.push((r.to_owned(), l.to_owned(), 0));
                }
            } else if let Some((lhs, rhs)) = atom.split_once('<') {
                let l = lhs.trim();
                let r = rhs.trim();
                if let Ok(rv) = r.parse::<i64>() {
                    let entry = vars.entry(l.to_owned()).or_default();
                    let hi = rv.saturating_sub(1);
                    entry.max_inclusive = Some(entry.max_inclusive.map_or(hi, |m| m.min(hi)));
                    if let Some(reason) = entry.check_consistent(l) {
                        return SmtVerdict::Unsat { reason };
                    }
                } else if is_var_ident(l) && is_var_ident(r) {
                    // l < r  <=>  l - r <= -1
                    diff_edges.push((l.to_owned(), r.to_owned(), -1));
                }
            } else if let Some((lhs, rhs)) = atom.split_once('>') {
                let l = lhs.trim();
                let r = rhs.trim();
                if let Ok(rv) = r.parse::<i64>() {
                    let entry = vars.entry(l.to_owned()).or_default();
                    let lo = rv.saturating_add(1);
                    entry.min_inclusive = Some(entry.min_inclusive.map_or(lo, |m| m.max(lo)));
                    if let Some(reason) = entry.check_consistent(l) {
                        return SmtVerdict::Unsat { reason };
                    }
                } else if is_var_ident(l) && is_var_ident(r) {
                    // l > r  <=>  r - l <= -1
                    diff_edges.push((r.to_owned(), l.to_owned(), -1));
                }
            } else if let Some(neg) = atom.strip_prefix('!').or_else(|| atom.strip_prefix("not ")) {
                let v = neg.trim();
                if !v.is_empty() {
                    let entry = vars.entry(v.to_owned()).or_default();
                    if entry.bool_val == Some(true) {
                        return SmtVerdict::Unsat {
                            reason: format!("conflicting_bool_neg({v} && !{v})"),
                        };
                    }
                    entry.bool_val = Some(false);
                }
            } else if atom.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.') {
                let entry = vars.entry(atom.to_owned()).or_default();
                if entry.bool_val == Some(false) {
                    return SmtVerdict::Unsat {
                        reason: format!("conflicting_bool_pos(!{atom} && {atom})"),
                    };
                }
                entry.bool_val = Some(true);
            }
        }
    }

    // Bind unary constant bounds into difference logic via virtual ZERO node (`__smt_zero__`).
    for (v, vc) in &vars {
        if let Some(lo) = vc.min_inclusive {
            // v >= lo  <=>  ZERO - v <= -lo
            diff_edges.push((String::from("__smt_zero__"), v.clone(), lo.saturating_neg()));
        }
        if let Some(hi) = vc.max_inclusive {
            // v <= hi  <=>  v - ZERO <= hi
            diff_edges.push((v.clone(), String::from("__smt_zero__"), hi));
        }
        if let Some(eq) = vc.eq_int {
            diff_edges.push((v.clone(), String::from("__smt_zero__"), eq));
            diff_edges.push((String::from("__smt_zero__"), v.clone(), eq.saturating_neg()));
        }
    }
    if let Some(reason) = check_difference_logic_unsat(&diff_edges) {
        return SmtVerdict::Unsat { reason };
    }

    // Regex allowlist vs special-char containment contradiction
    for v in &must_contain_special {
        if let Some(vc) = vars.get(v) {
            if vc.alnum_safe_only || vc.numeric_only {
                return SmtVerdict::Unsat {
                    reason: format!("unsat_regex_allowlist_vs_special_char({v})"),
                };
            }
        }
    }

    // Congruence Closure + 3-Hop Transitive Equality Union-Find (`var_eq_uf`) over `x == y`
    if !var_eq_pairs.is_empty() {
        let mut var_eq_uf: BTreeMap<String, String> = BTreeMap::new();
        let uf_find = |uf: &mut BTreeMap<String, String>, x: &str| -> String {
            let mut cur = x.to_owned();
            while let Some(p) = uf.get(&cur) {
                if p == &cur {
                    break;
                }
                cur = p.clone();
            }
            uf.entry(cur.clone()).or_insert_with(|| cur.clone());
            cur
        };
        for (a, b) in &var_eq_pairs {
            let ra = uf_find(&mut var_eq_uf, a);
            let rb = uf_find(&mut var_eq_uf, b);
            if ra != rb {
                var_eq_uf.insert(rb, ra);
            }
        }
        for (a, b) in &var_neq_pairs {
            let ra = uf_find(&mut var_eq_uf, a);
            let rb = uf_find(&mut var_eq_uf, b);
            if ra == rb {
                return SmtVerdict::Unsat {
                    reason: format!("unsat_transitive_eq_neq({a} ==* {b} && {a} != {b})"),
                };
            }
        }
        for (a, b) in &var_eq_pairs {
            if var_neq_pairs.contains(&(a.clone(), b.clone()))
                || var_neq_pairs.contains(&(b.clone(), a.clone()))
            {
                return SmtVerdict::Unsat {
                    reason: format!("unsat_var_eq_neq({a} == {b} && {a} != {b})"),
                };
            }
        }
        for _round in 0..4 {
            let mut changed = false;
            for (a, b) in &var_eq_pairs {
                let ca = vars.get(a).cloned().unwrap_or_default();
                let cb = vars.get(b).cloned().unwrap_or_default();
                let merged_min = match (ca.min_inclusive, cb.min_inclusive) {
                    (Some(x), Some(y)) => Some(x.max(y)),
                    (x, y) => x.or(y),
                };
                let merged_max = match (ca.max_inclusive, cb.max_inclusive) {
                    (Some(x), Some(y)) => Some(x.min(y)),
                    (x, y) => x.or(y),
                };
                let merged_eq = match (ca.eq_int, cb.eq_int) {
                    (Some(x), Some(y)) if x != y => {
                        return SmtVerdict::Unsat {
                            reason: format!("unsat_congruent_eq({a} == {b}: {x} != {y})"),
                        };
                    }
                    (x, y) => x.or(y),
                };
                let merged_str = match (&ca.eq_str, &cb.eq_str) {
                    (Some(x), Some(y)) if x != y => {
                        return SmtVerdict::Unsat {
                            reason: format!("unsat_congruent_str({a} == {b}: {x} != {y})"),
                        };
                    }
                    (Some(x), _) | (_, Some(x)) => Some(x.clone()),
                    _ => None,
                };
                let merged_bool = match (ca.bool_val, cb.bool_val) {
                    (Some(x), Some(y)) if x != y => {
                        return SmtVerdict::Unsat {
                            reason: format!("unsat_congruent_bool({a} == {b})"),
                        };
                    }
                    (x, y) => x.or(y),
                };
                let merged_alnum = ca.alnum_safe_only || cb.alnum_safe_only;
                let merged_num = ca.numeric_only || cb.numeric_only;
                for target_var in [a, b] {
                    let e = vars.entry(target_var.clone()).or_default();
                    if e.min_inclusive != merged_min {
                        e.min_inclusive = merged_min;
                        changed = true;
                    }
                    if e.max_inclusive != merged_max {
                        e.max_inclusive = merged_max;
                        changed = true;
                    }
                    if e.eq_int != merged_eq {
                        e.eq_int = merged_eq;
                        changed = true;
                    }
                    if e.eq_str != merged_str {
                        e.eq_str = merged_str.clone();
                        changed = true;
                    }
                    if e.bool_val != merged_bool {
                        e.bool_val = merged_bool;
                        changed = true;
                    }
                    if e.alnum_safe_only != merged_alnum {
                        e.alnum_safe_only = merged_alnum;
                        changed = true;
                    }
                    if e.numeric_only != merged_num {
                        e.numeric_only = merged_num;
                        changed = true;
                    }
                    if let Some(reason) = e.check_consistent(target_var) {
                        return SmtVerdict::Unsat { reason };
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    // String-length consistency (`x == "abc"` vs `len(x) > 5` or `x.len() < 2`).
    for (vname, vc) in &vars {
        let Some(ref s_val) = vc.eq_str else {
            continue;
        };
        let slen = s_val.len() as i64;
        for len_expr in [
            format!("len({vname})"),
            format!("{vname}.len()"),
            format!("{vname}.length"),
            format!("{vname}.length()"),
        ] {
            if let Some(lc) = vars.get(&len_expr) {
                if lc.min_inclusive.is_some_and(|lo| slen < lo)
                    || lc.max_inclusive.is_some_and(|hi| slen > hi)
                    || lc.eq_int.is_some_and(|eq| slen != eq)
                {
                    return SmtVerdict::Unsat {
                        reason: format!("unsat_str_len({vname}='{s_val}' len={slen} vs {len_expr})"),
                    };
                }
            }
        }
    }

    SmtVerdict::Sat
}

/// Evaluates whether a path's accumulated node branch guards are mathematically feasible.
#[must_use]
pub fn is_node_chain_feasible(edb: &CodeEdb, node_ids: &[u32]) -> SmtVerdict {
    let mut guard_syms: Vec<SymId> = Vec::new();
    for &nid in node_ids {
        if let Some(n) = edb.nodes.get(nid as usize) {
            for &g in &n.active_guards {
                if !guard_syms.contains(&g) {
                    guard_syms.push(g);
                }
            }
        }
    }
    let guard_strs: Vec<&str> = guard_syms
        .iter()
        .map(|&g| edb.sym(g))
        .filter(|s| !s.is_empty())
        .collect();
    if guard_strs.is_empty() {
        return SmtVerdict::Sat;
    }
    check_guards_satisfiable(&guard_strs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave10_smt_congruence_closure_and_string_length_contradictions() {
        assert!(matches!(
            check_guards_satisfiable(&["x == y", "y > 10", "x < 5"]),
            SmtVerdict::Unsat { .. }
        ));
        assert!(matches!(
            check_guards_satisfiable(&["a == b", "a != b"]),
            SmtVerdict::Unsat { .. }
        ));
        assert!(matches!(
            check_guards_satisfiable(&["token == \"abc\"", "len(token) > 5"]),
            SmtVerdict::Unsat { .. }
        ));
        assert!(matches!(
            check_guards_satisfiable(&["x == y", "y >= 5", "x <= 10"]),
            SmtVerdict::Sat
        ));
    }

    #[test]
    fn smt_v2_dpll_disjunction_bellman_ford_diff_logic_and_regex_allowlist() {
        // 1. DPLL(T) Disjunction: (x < 0 || x > 10) && x == 5 => BOTH branches UNSAT!
        assert!(matches!(
            check_guards_satisfiable(&["x < 0 || x > 10", "x == 5"]),
            SmtVerdict::Unsat { .. }
        ));
        // Feasible disjunction: (x < 0 || x > 10) && x == 12 => second branch SAT!
        assert!(matches!(
            check_guards_satisfiable(&["x < 0 || x > 10", "x == 12"]),
            SmtVerdict::Sat
        ));
        // 2. Multi-variable linear difference cycle via Bellman-Ford: x < y && y < z && z < x => UNSAT!
        assert!(matches!(
            check_guards_satisfiable(&["x < y", "y < z", "z < x"]),
            SmtVerdict::Unsat { .. }
        ));
        // Linear difference bound: x - y <= 5 && x >= 20 && y <= 10 => UNSAT!
        assert!(matches!(
            check_guards_satisfiable(&["x - y <= 5", "x >= 20", "y <= 10"]),
            SmtVerdict::Unsat { .. }
        ));
        // 3. Regex / character-class allowlist: matches(u, "^[a-z0-9_-]+$") && contains(u, "'") => UNSAT!
        assert!(matches!(
            check_guards_satisfiable(&["matches(u, \"^[a-z0-9_-]+$\")", "contains(u, \"'\")"]),
            SmtVerdict::Unsat { .. }
        ));
        // Safe literal satisfies numeric allowlist
        assert!(matches!(
            check_guards_satisfiable(&["is_numeric(id)", "id == \"42\""]),
            SmtVerdict::Sat
        ));
        // 4. 3-hop transitive equality vs inequality: x == y && y == z && x != z => UNSAT!
        assert!(matches!(
            check_guards_satisfiable(&["x == y", "y == z", "x != z"]),
            SmtVerdict::Unsat { .. }
        ));
    }
}
