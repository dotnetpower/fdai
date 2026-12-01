//! Stage-3 Bounded SMT Path Feasibility Solver (Dead-Branch Veto).
//!
//! Proves when a candidate flow path traverses mathematically unsatisfiable branch guards
//! (contradictory equalities, disjoint integer intervals, impossible `len(x) < 0`, literal `false`,
//! or negated boolean pairs `flag && !flag`), eliminating false positives that vanilla CodeQL retains.

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{CodeEdb, SymId};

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

fn split_conjuncts(guard: &str) -> Vec<&str> {
    let clean = strip_outer_parens(guard);
    // Soundness guard (`CA-RT-07`): disjunctive `||` / ` or ` clauses are conservatively treated as SAT
    // rather than splitting disjuncts as conjuncts.
    if clean.contains("||") || clean.contains(" or ") {
        return Vec::new();
    }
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

/// Checks satisfiability of a set of active branch guard predicates.
#[must_use]
pub fn check_guards_satisfiable(guards: &[&str]) -> SmtVerdict {
    let mut vars: BTreeMap<String, VarConstraints> = BTreeMap::new();
    let mut var_eq_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut var_neq_pairs: BTreeSet<(String, String)> = BTreeSet::new();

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
                } else {
                    let is_var_ident = |s: &str| {
                        !s.is_empty()
                            && !s.starts_with('"')
                            && !s.starts_with('\'')
                            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
                    };
                    if is_var_ident(l) && is_var_ident(r) && l != r {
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
                if let Ok(rv) = rhs.trim().parse::<i64>() {
                    let l = lhs.trim();
                    let entry = vars.entry(l.to_owned()).or_default();
                    entry.max_inclusive = Some(entry.max_inclusive.map_or(rv, |m| m.min(rv)));
                    if let Some(reason) = entry.check_consistent(l) {
                        return SmtVerdict::Unsat { reason };
                    }
                }
            } else if let Some((lhs, rhs)) = atom.split_once(">=") {
                if let Ok(rv) = rhs.trim().parse::<i64>() {
                    let l = lhs.trim();
                    let entry = vars.entry(l.to_owned()).or_default();
                    entry.min_inclusive = Some(entry.min_inclusive.map_or(rv, |m| m.max(rv)));
                    if let Some(reason) = entry.check_consistent(l) {
                        return SmtVerdict::Unsat { reason };
                    }
                }
            } else if let Some((lhs, rhs)) = atom.split_once('<') {
                if let Ok(rv) = rhs.trim().parse::<i64>() {
                    let l = lhs.trim();
                    let entry = vars.entry(l.to_owned()).or_default();
                    let hi = rv.saturating_sub(1);
                    entry.max_inclusive = Some(entry.max_inclusive.map_or(hi, |m| m.min(hi)));
                    if let Some(reason) = entry.check_consistent(l) {
                        return SmtVerdict::Unsat { reason };
                    }
                }
            } else if let Some((lhs, rhs)) = atom.split_once('>') {
                if let Ok(rv) = rhs.trim().parse::<i64>() {
                    let l = lhs.trim();
                    let entry = vars.entry(l.to_owned()).or_default();
                    let lo = rv.saturating_add(1);
                    entry.min_inclusive = Some(entry.min_inclusive.map_or(lo, |m| m.max(lo)));
                    if let Some(reason) = entry.check_consistent(l) {
                        return SmtVerdict::Unsat { reason };
                    }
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

        // Wave-10: Congruence Closure over variable equality pairs (`x == y`)
        // Propagates interval/eq/neq/str/bool constraints transitively up to 4 rounds so
        // `x == y && y > 10 && x < 5` or `x == y && x != y` are proved UNSAT.
        if !var_eq_pairs.is_empty() {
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

        // Wave-10: String-length consistency (`x == "abc"` vs `len(x) > 5` or `x.len() < 2`).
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
        // Transitive equality congruence: x == y && y > 10 && x < 5 => UNSAT
        assert!(matches!(
            check_guards_satisfiable(&["x == y", "y > 10", "x < 5"]),
            SmtVerdict::Unsat { .. }
        ));
        // Direct equality/inequality contradiction: a == b && a != b => UNSAT
        assert!(matches!(
            check_guards_satisfiable(&["a == b", "a != b"]),
            SmtVerdict::Unsat { .. }
        ));
        // String literal length contradiction: token == "abc" && len(token) > 5 => UNSAT
        assert!(matches!(
            check_guards_satisfiable(&["token == \"abc\"", "len(token) > 5"]),
            SmtVerdict::Unsat { .. }
        ));
        // Feasible consistent pair remains SAT
        assert!(matches!(
            check_guards_satisfiable(&["x == y", "y >= 5", "x <= 10"]),
            SmtVerdict::Sat
        ));
    }
}
