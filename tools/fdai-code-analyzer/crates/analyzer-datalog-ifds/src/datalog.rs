// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stratified Semi-Naive Datalog Engine with WCOJ, Disk-Spill Arena, and Hard Budget Guards.

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{
    BudgetGuard, BudgetViolation, ColumnarRelation, CoverageLimit, DiskSpillArena,
};
use serde::{Deserialize, Serialize};

use crate::wcoj::{leapfrog_intersect, projected_column_domain};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Term {
    Var(String),
    Const(u32),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Atom {
    pub relation: String,
    pub terms: Vec<Term>,
    pub negated: bool,
}

impl Atom {
    #[must_use]
    pub fn pos(relation: impl Into<String>, terms: Vec<Term>) -> Self {
        Self {
            relation: relation.into(),
            terms,
            negated: false,
        }
    }

    #[must_use]
    pub fn neg(relation: impl Into<String>, terms: Vec<Term>) -> Self {
        Self {
            relation: relation.into(),
            terms,
            negated: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatalogRule {
    pub head_relation: String,
    pub head_terms: Vec<Term>,
    pub body: Vec<Atom>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DatalogProgram {
    pub rules: Vec<DatalogRule>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StratifyError {
    NonStratifiableNegationCycle { relation: String },
}

/// Stratifies rules so every negated body predicate lives in a strictly lower stratum.
/// Rejects negative recursion Fail-Closed (`StratifyError::NonStratifiableNegationCycle`).
pub fn stratify_program(program: &DatalogProgram) -> Result<Vec<Vec<DatalogRule>>, StratifyError> {
    let mut relations: BTreeSet<String> = BTreeSet::new();
    for rule in &program.rules {
        relations.insert(rule.head_relation.clone());
        for atom in &rule.body {
            relations.insert(atom.relation.clone());
        }
    }

    let max_strata = relations.len().max(1);
    let mut stratum_of: BTreeMap<String, usize> =
        relations.iter().map(|r| (r.clone(), 0_usize)).collect();

    for _ in 0..=max_strata {
        let mut changed = false;
        for rule in &program.rules {
            let head_s = stratum_of.get(&rule.head_relation).copied().unwrap_or(0);
            let mut req_s = head_s;
            for atom in &rule.body {
                let body_s = stratum_of.get(&atom.relation).copied().unwrap_or(0);
                let needed = if atom.negated { body_s + 1 } else { body_s };
                if needed > req_s {
                    req_s = needed;
                }
            }
            if req_s > max_strata {
                return Err(StratifyError::NonStratifiableNegationCycle {
                    relation: rule.head_relation.clone(),
                });
            }
            if req_s != head_s {
                stratum_of.insert(rule.head_relation.clone(), req_s);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let highest = stratum_of.values().copied().max().unwrap_or(0);
    let mut strata = vec![Vec::new(); highest + 1];
    for rule in &program.rules {
        let s = stratum_of.get(&rule.head_relation).copied().unwrap_or(0);
        if let Some(bucket) = strata.get_mut(s) {
            bucket.push(rule.clone());
        }
    }
    Ok(strata)
}

#[derive(Clone, Debug, Default)]
pub struct DatalogEvalOutcome {
    pub relations: BTreeMap<String, ColumnarRelation>,
    pub iterations: usize,
    pub total_derived_facts: usize,
    pub spilled_relations: usize,
    pub violation: Option<BudgetViolation>,
    pub coverage_limits: Vec<CoverageLimit>,
}

fn collect_ordered_vars(rule: &DatalogRule) -> Vec<String> {
    let mut vars = Vec::new();
    for atom in &rule.body {
        if atom.negated {
            continue;
        }
        for t in &atom.terms {
            if let Term::Var(v) = t {
                if !vars.contains(v) {
                    vars.push(v.clone());
                }
            }
        }
    }
    vars
}

const MAX_WCOJ_RECURSION_DEPTH: usize = 64;
const MAX_WCOJ_VISIT_STEPS: usize = 500_000;

/// Evaluates one rule body using WCOJ variable-by-variable Leapfrog intersection with hard
/// recursion-depth and visit-step caps preventing exponential backtracking DoS.
fn eval_rule_wcoj(
    rule: &DatalogRule,
    pos_relations: &[&ColumnarRelation],
    all_relations: &BTreeMap<String, ColumnarRelation>,
    max_results: usize,
) -> Vec<Vec<u32>> {
    let vars = collect_ordered_vars(rule);
    if vars.len() > MAX_WCOJ_RECURSION_DEPTH {
        return Vec::new();
    }
    let pos_atoms: Vec<&Atom> = rule.body.iter().filter(|a| !a.negated).collect();
    let neg_atoms: Vec<&Atom> = rule.body.iter().filter(|a| a.negated).collect();

    let mut env: BTreeMap<String, u32> = BTreeMap::new();
    let mut out = Vec::new();
    let mut visit_steps: usize = 0;

    #[allow(clippy::too_many_arguments)]
    fn recurse(
        var_idx: usize,
        vars: &[String],
        pos_atoms: &[&Atom],
        pos_relations: &[&ColumnarRelation],
        neg_atoms: &[&Atom],
        all_relations: &BTreeMap<String, ColumnarRelation>,
        head_terms: &[Term],
        env: &mut BTreeMap<String, u32>,
        out: &mut Vec<Vec<u32>>,
        max_results: usize,
        visit_steps: &mut usize,
    ) {
        if out.len() >= max_results
            || var_idx > MAX_WCOJ_RECURSION_DEPTH
            || *visit_steps >= MAX_WCOJ_VISIT_STEPS
        {
            return;
        }
        *visit_steps = visit_steps.saturating_add(1);
        if var_idx == vars.len() {
            // Verify all positive atoms with constant constraints and negated atoms.
            for (atom, rel) in pos_atoms.iter().zip(pos_relations.iter()) {
                let mut tuple = Vec::with_capacity(atom.terms.len());
                for t in &atom.terms {
                    match t {
                        Term::Const(c) => tuple.push(*c),
                        Term::Var(v) => {
                            if let Some(&val) = env.get(v) {
                                tuple.push(val);
                            } else {
                                return;
                            }
                        }
                    }
                }
                if !rel.contains(&tuple) {
                    return;
                }
            }
            for atom in neg_atoms {
                if let Some(rel) = all_relations.get(&atom.relation) {
                    let mut tuple = Vec::with_capacity(atom.terms.len());
                    let mut complete = true;
                    for t in &atom.terms {
                        match t {
                            Term::Const(c) => tuple.push(*c),
                            Term::Var(v) => {
                                if let Some(&val) = env.get(v) {
                                    tuple.push(val);
                                } else {
                                    complete = false;
                                    break;
                                }
                            }
                        }
                    }
                    if complete && rel.contains(&tuple) {
                        return;
                    }
                }
            }

            let mut head_row = Vec::with_capacity(head_terms.len());
            for t in head_terms {
                match t {
                    Term::Const(c) => head_row.push(*c),
                    Term::Var(v) => {
                        if let Some(&val) = env.get(v) {
                            head_row.push(val);
                        } else {
                            return;
                        }
                    }
                }
            }
            out.push(head_row);
            return;
        }

        let var_name = &vars[var_idx];
        let mut domains: Vec<Vec<u32>> = Vec::new();
        for (atom, rel) in pos_atoms.iter().zip(pos_relations.iter()) {
            let mut target_cols = Vec::new();
            let mut bound_cols = Vec::new();
            for (ci, term) in atom.terms.iter().enumerate() {
                match term {
                    Term::Const(c) => bound_cols.push((ci, *c)),
                    Term::Var(v) if v == var_name => target_cols.push(ci),
                    Term::Var(v) => {
                        if let Some(&val) = env.get(v) {
                            bound_cols.push((ci, val));
                        }
                    }
                }
            }
            for col in target_cols {
                let dom = projected_column_domain(rel, &bound_cols, col);
                if dom.is_empty() {
                    return;
                }
                domains.push(dom);
            }
        }

        if domains.is_empty() {
            return;
        }
        let slices: Vec<&[u32]> = domains.iter().map(Vec::as_slice).collect();
        let candidates = leapfrog_intersect(&slices, max_results.saturating_sub(out.len()).max(1));
        for val in candidates {
            if *visit_steps >= MAX_WCOJ_VISIT_STEPS {
                break;
            }
            env.insert(var_name.clone(), val);
            recurse(
                var_idx + 1,
                vars,
                pos_atoms,
                pos_relations,
                neg_atoms,
                all_relations,
                head_terms,
                env,
                out,
                max_results,
                visit_steps,
            );
            env.remove(var_name);
            if out.len() >= max_results || *visit_steps >= MAX_WCOJ_VISIT_STEPS {
                break;
            }
        }
    }

    recurse(
        0,
        &vars,
        &pos_atoms,
        pos_relations,
        &neg_atoms,
        all_relations,
        &rule.head_terms,
        &mut env,
        &mut out,
        max_results,
        &mut visit_steps,
    );
    out
}

/// Evaluates a stratified Datalog program using Semi-Naive delta evaluation + WCOJ + Spill Guard.
pub fn eval_stratified_program(
    program: &DatalogProgram,
    initial_edb: BTreeMap<String, ColumnarRelation>,
    guard: &mut BudgetGuard,
    mut spill: Option<&mut DiskSpillArena>,
) -> Result<DatalogEvalOutcome, StratifyError> {
    let strata = stratify_program(program)?;
    let mut relations = initial_edb;
    for rel in relations.values_mut() {
        rel.canonicalize();
    }

    let mut total_iterations = 0_usize;
    let mut total_derived = 0_usize;
    let mut violation: Option<BudgetViolation> = None;
    let mut coverage_limits = Vec::new();
    let max_facts = guard.budget().max_facts;

    for (stratum_idx, rules) in strata.iter().enumerate() {
        if rules.is_empty() {
            continue;
        }
        // Ensure all head relations exist.
        for rule in rules {
            relations
                .entry(rule.head_relation.clone())
                .or_insert_with(|| ColumnarRelation::new(&rule.head_relation, rule.head_terms.len()));
        }

        // Restore any needed spilled relations for this stratum.
        if let Some(arena) = spill.as_deref() {
            let mut needed = BTreeSet::new();
            for rule in rules {
                for atom in &rule.body {
                    needed.insert(atom.relation.clone());
                }
            }
            for name in needed {
                if arena.is_spilled(&name) {
                    if let Ok(Some(restored)) = arena.restore_relation(&name) {
                        relations.insert(name, restored);
                    }
                }
            }
        }

        // Semi-Naive delta map for IDB relations in this stratum.
        let mut deltas: BTreeMap<String, ColumnarRelation> = BTreeMap::new();
        for rule in rules {
            let existing = relations
                .get(&rule.head_relation)
                .cloned()
                .unwrap_or_else(|| ColumnarRelation::new(&rule.head_relation, rule.head_terms.len()));
            deltas.insert(rule.head_relation.clone(), existing);
        }

        let mut first_pass = true;
        loop {
            total_iterations = total_iterations.saturating_add(1);
            let total_facts_now: usize = relations.values().map(ColumnarRelation::len).sum();
            if let Err(v) = guard.check(total_facts_now, total_iterations) {
                coverage_limits.push(v.to_coverage_limit());
                violation = Some(v);
                break;
            }

            let mut next_batches: BTreeMap<String, Vec<Vec<u32>>> = BTreeMap::new();
            for rule in rules {
                let pos_atoms: Vec<&Atom> = rule.body.iter().filter(|a| !a.negated).collect();
                if pos_atoms.is_empty() {
                    continue;
                }

                // Semi-Naive: after first pass, each evaluation substitutes exactly one body atom with its delta.
                let delta_positions: Vec<Option<usize>> = if first_pass {
                    vec![None]
                } else {
                    (0..pos_atoms.len())
                        .filter(|&i| {
                            deltas
                                .get(&pos_atoms[i].relation)
                                .is_some_and(|d| !d.is_empty())
                        })
                        .map(Some)
                        .collect()
                };

                for delta_pos in delta_positions {
                    let mut pos_rels = Vec::with_capacity(pos_atoms.len());
                    let mut missing = false;
                    for (i, atom) in pos_atoms.iter().enumerate() {
                        let rel_opt = if delta_pos == Some(i) {
                            deltas.get(&atom.relation)
                        } else {
                            relations.get(&atom.relation)
                        };
                        match rel_opt {
                            Some(r) if !r.is_empty() => pos_rels.push(r),
                            _ => {
                                missing = true;
                                break;
                            }
                        }
                    }
                    if missing {
                        continue;
                    }
                    let cap = max_facts.saturating_sub(total_facts_now).max(1);
                    let rows = eval_rule_wcoj(rule, &pos_rels, &relations, cap);
                    if !rows.is_empty() {
                        next_batches
                            .entry(rule.head_relation.clone())
                            .or_default()
                            .extend(rows);
                    }
                }
            }

            first_pass = false;
            let mut any_new = false;
            let mut new_deltas: BTreeMap<String, ColumnarRelation> = BTreeMap::new();
            for (head_name, batch) in next_batches {
                if let Some(target_rel) = relations.get_mut(&head_name) {
                    let (delta_rows, hit_cap) = target_rel.merge_sorted_delta(batch, max_facts);
                    if !delta_rows.is_empty() {
                        any_new = true;
                        total_derived = total_derived.saturating_add(delta_rows.len());
                        let mut drel = ColumnarRelation::new(&head_name, target_rel.arity);
                        drel.rows = delta_rows;
                        new_deltas.insert(head_name.clone(), drel);
                    }
                    if hit_cap {
                        let v = BudgetViolation::MaxFacts {
                            current: max_facts,
                            limit: max_facts,
                        };
                        coverage_limits.push(v.to_coverage_limit());
                        violation = Some(v);
                        break;
                    }
                }
            }

            deltas = new_deltas;
            if violation.is_some() || !any_new {
                break;
            }
        }

        // Spill cold strata to DiskSpillArena if heap crosses spill watermark.
        let est_bytes: u64 = relations
            .values()
            .map(|r| r.estimated_bytes() as u64)
            .sum();
        if guard.should_spill(est_bytes) {
            if let Some(arena) = spill.as_deref_mut() {
                let future_needed: BTreeSet<String> = strata
                    .iter()
                    .skip(stratum_idx + 1)
                    .flat_map(|rs| rs.iter())
                    .flat_map(|r| r.body.iter().map(|a| a.relation.clone()))
                    .collect();
                for (name, rel) in &mut relations {
                    if !future_needed.contains(name)
                        && rel.len() > 1024
                        && arena.spill_relation(rel).is_ok()
                    {
                        guard.spilled_relations = guard.spilled_relations.saturating_add(1);
                    }
                }
            }
        }

        if violation.is_some() {
            break;
        }
    }

    Ok(DatalogEvalOutcome {
        relations,
        iterations: total_iterations,
        total_derived_facts: total_derived,
        spilled_relations: guard.spilled_relations,
        violation,
        coverage_limits,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datalog_wcoj_enforces_step_cap_and_rejects_neg_cycle() {
        // Negated cycle p(X) :- !p(X) must be rejected Fail-Closed
        let bad_prog = DatalogProgram {
            rules: vec![DatalogRule {
                head_relation: String::from("p"),
                head_terms: vec![Term::Var(String::from("X"))],
                body: vec![Atom::neg("p", vec![Term::Var(String::from("X"))])],
            }],
        };
        assert!(stratify_program(&bad_prog).is_err());

        // Safe positive 2-hop join executes cleanly within WCOJ step & depth caps
        let mut edge = ColumnarRelation::new("edge", 2);
        edge.push_unchecked(vec![1, 2]);
        edge.push_unchecked(vec![2, 3]);
        edge.canonicalize();
        let mut all_rels = BTreeMap::new();
        all_rels.insert(String::from("edge"), edge);
        let rule = DatalogRule {
            head_relation: String::from("reach"),
            head_terms: vec![Term::Var(String::from("A")), Term::Var(String::from("C"))],
            body: vec![
                Atom::pos("edge", vec![Term::Var(String::from("A")), Term::Var(String::from("B"))]),
                Atom::pos("edge", vec![Term::Var(String::from("B")), Term::Var(String::from("C"))]),
            ],
        };
        let e_ref = &all_rels["edge"];
        let rows = eval_rule_wcoj(&rule, &[e_ref, e_ref], &all_rels, 100);
        assert_eq!(rows, vec![vec![1, 3]]);
    }
}
