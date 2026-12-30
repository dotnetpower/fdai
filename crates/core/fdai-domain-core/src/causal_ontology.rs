// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-I/O Pearl Rung 1-3 Causal Ontology & SCM Kernel.
//! Enforces finite numeric invariants, DAG acyclicity, Rung-2 `do(X)` graph surgery,
//! backdoor adjustment discovery, 3-valued `unless` inhibition with separated `uncertain_edges`,
//! Rung-3 SCM Abduction-Action-Prediction counterfactuals, and sliding-window challenger promotion.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnlessVerdict {
    Allow,
    Inhibit,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CausalEdge {
    pub from: String,
    pub to: String,
    pub weight: f64,
    pub unless_inhibitors: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CausalGraph {
    pub nodes: BTreeSet<String>,
    pub edges: Vec<CausalEdge>,
    pub intercepts: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InterventionReceipt {
    pub target: String,
    pub do_value: f64,
    pub severed_incoming_edges: usize,
    pub backdoor_adjustment_set: Vec<String>,
    pub post_intervention_values: BTreeMap<String, f64>,
    pub inhibited_edges: usize,
    pub uncertain_edges: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CounterfactualReceipt {
    pub treatment: String,
    pub outcome: String,
    pub factual_outcome: f64,
    pub counterfactual_outcome: f64,
    pub individual_treatment_effect: f64,
    pub abducted_exogenous: BTreeMap<String, f64>,
    pub severed_incoming_edges: usize,
    pub uncertain_edges: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChallengerWindow {
    pub capacity: usize,
    pub outcomes: VecDeque<(bool, f64)>,
}

impl ChallengerWindow {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(16),
            outcomes: VecDeque::new(),
        }
    }

    pub fn record(&mut self, challenger_won: bool, margin: f64) {
        if !margin.is_finite() {
            return;
        }
        if self.outcomes.len() >= self.capacity {
            let _ = self.outcomes.pop_front();
        }
        self.outcomes.push_back((challenger_won, margin));
    }

    #[must_use]
    pub fn win_rate(&self) -> f64 {
        if self.outcomes.is_empty() {
            return 0.0;
        }
        let wins = self.outcomes.iter().filter(|(w, _)| *w).count();
        wins as f64 / self.outcomes.len() as f64
    }

    #[must_use]
    pub fn should_promote(&self, min_samples: usize, min_win_rate: f64) -> bool {
        min_win_rate.is_finite() && self.outcomes.len() >= min_samples && self.win_rate() >= min_win_rate
    }
}

#[must_use]
pub fn evaluate_unless_inhibition(
    edge: &CausalEdge,
    active_inhibitors: &BTreeMap<String, Option<bool>>,
) -> UnlessVerdict {
    unless_verdict(&edge.unless_inhibitors, active_inhibitors)
}

fn unless_verdict(inhibitors: &[String], active_inhibitors: &BTreeMap<String, Option<bool>>) -> UnlessVerdict {
    let mut saw_unknown = false;
    for inh in inhibitors {
        match active_inhibitors.get(inh) {
            Some(Some(true)) => return UnlessVerdict::Inhibit,
            Some(None) => saw_unknown = true,
            _ => {}
        }
    }
    if saw_unknown {
        UnlessVerdict::Unknown
    } else {
        UnlessVerdict::Allow
    }
}

impl CausalGraph {
    pub fn add_edge(&mut self, from: &str, to: &str, weight: f64, unless_inhibitors: &[&str]) {
        if !weight.is_finite()
            || !(-10.0..=10.0).contains(&weight)
            || from.is_empty()
            || to.is_empty()
            || from == to
        {
            return;
        }
        self.nodes.insert(from.to_string());
        self.nodes.insert(to.to_string());
        self.edges.push(CausalEdge {
            from: from.to_string(),
            to: to.to_string(),
            weight,
            unless_inhibitors: unless_inhibitors.iter().map(|s| (*s).to_string()).collect(),
        });
    }

    pub fn set_intercept(&mut self, node: &str, intercept: f64) {
        if !intercept.is_finite() || node.is_empty() {
            return;
        }
        self.nodes.insert(node.to_string());
        self.intercepts.insert(node.to_string(), intercept);
    }

    pub fn topological_order(&self) -> Result<Vec<String>, &'static str> {
        let mut indeg: BTreeMap<String, usize> =
            self.nodes.iter().map(|n| (n.clone(), 0)).collect();
        let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for e in &self.edges {
            if !e.weight.is_finite() {
                return Err("non-finite causal edge weight rejected");
            }
            *indeg.entry(e.to.clone()).or_insert(0) += 1;
            adj.entry(e.from.clone()).or_default().push(e.to.clone());
        }
        let mut q: VecDeque<String> = indeg
            .iter()
            .filter_map(|(k, &d)| if d == 0 { Some(k.clone()) } else { None })
            .collect();
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(u) = q.pop_front() {
            order.push(u.clone());
            if let Some(nbrs) = adj.get(&u) {
                for v in nbrs {
                    if let Some(d) = indeg.get_mut(v) {
                        *d = d.saturating_sub(1);
                        if *d == 0 {
                            q.push_back(v.clone());
                        }
                    }
                }
            }
        }
        if order.len() != self.nodes.len() {
            return Err("causal graph contains a directed cycle");
        }
        Ok(order)
    }

    #[must_use]
    pub fn ancestors(&self, target: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut q = VecDeque::from([target.to_string()]);
        while let Some(cur) = q.pop_front() {
            for e in &self.edges {
                if e.to == cur && out.insert(e.from.clone()) {
                    q.push_back(e.from.clone());
                }
            }
        }
        out
    }

    /// Collect causal ancestors of `target` without traversing through `excluded`
    /// so instrumental chains `Z -> treatment -> outcome` are not misclassified as backdoor confounders.
    #[must_use]
    pub fn ancestors_excluding(&self, target: &str, excluded: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        if target == excluded {
            return out;
        }
        let mut q = VecDeque::from([target.to_string()]);
        while let Some(cur) = q.pop_front() {
            for e in &self.edges {
                if e.to == cur && e.from != excluded && out.insert(e.from.clone()) {
                    q.push_back(e.from.clone());
                }
            }
        }
        out
    }

    #[must_use]
    pub fn descendants(&self, source: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut q = VecDeque::from([source.to_string()]);
        while let Some(cur) = q.pop_front() {
            for e in &self.edges {
                if e.from == cur && out.insert(e.to.clone()) {
                    q.push_back(e.to.clone());
                }
            }
        }
        out
    }

    #[must_use]
    pub fn find_backdoor_adjustment_set(&self, treatment: &str, outcome: &str) -> Vec<String> {
        let desc_t = self.descendants(treatment);
        let anc_t = self.ancestors_excluding(treatment, outcome);
        let anc_y = self.ancestors_excluding(outcome, treatment);
        anc_t
            .intersection(&anc_y)
            .filter(|n| n.as_str() != treatment && n.as_str() != outcome && !desc_t.contains(*n))
            .cloned()
            .collect()
    }

    #[must_use]
    pub fn graph_surgery(&self, target: &str) -> (Self, usize) {
        let mut mutilated = Self {
            nodes: self.nodes.clone(),
            edges: Vec::with_capacity(self.edges.len()),
            intercepts: self.intercepts.clone(),
        };
        let mut severed = 0_usize;
        for e in &self.edges {
            if e.to == target {
                severed += 1;
            } else {
                mutilated.edges.push(e.clone());
            }
        }
        (mutilated, severed)
    }

    pub fn do_intervention(
        &self,
        target: &str,
        do_value: f64,
        outcome_hint: Option<&str>,
        exogenous: &BTreeMap<String, f64>,
        active_inhibitors: &BTreeMap<String, Option<bool>>,
    ) -> Result<InterventionReceipt, &'static str> {
        if !do_value.is_finite() || exogenous.values().any(|v| !v.is_finite()) {
            return Err("non-finite intervention or exogenous value rejected");
        }
        if !self.nodes.contains(target) {
            return Err("target node not present in causal graph");
        }
        if let Some(y) = outcome_hint {
            if !self.nodes.contains(y) {
                return Err("outcome node not present in causal graph");
            }
        }
        let (mutilated, severed) = self.graph_surgery(target);
        let order = mutilated.topological_order()?;
        let backdoor = outcome_hint
            .map(|y| self.find_backdoor_adjustment_set(target, y))
            .unwrap_or_default();
        let mut vals: BTreeMap<String, f64> = BTreeMap::new();
        let mut inhibited_edges = 0_usize;
        let mut uncertain_edges = 0_usize;
        for node in order {
            if node == target {
                vals.insert(node, do_value);
                continue;
            }
            let base = mutilated.intercepts.get(&node).copied().unwrap_or(0.0)
                + exogenous.get(&node).copied().unwrap_or(0.0);
            let mut sum = base;
            for e in mutilated.edges.iter().filter(|e| e.to == node) {
                match evaluate_unless_inhibition(e, active_inhibitors) {
                    UnlessVerdict::Allow => {
                        let parent_v = vals.get(&e.from).copied().unwrap_or(0.0);
                        sum += e.weight * parent_v;
                    }
                    UnlessVerdict::Inhibit => {
                        inhibited_edges += 1;
                    }
                    UnlessVerdict::Unknown => {
                        // Fail-Closed: unobserved controls NEVER suppress causal propagation!
                        uncertain_edges += 1;
                        let parent_v = vals.get(&e.from).copied().unwrap_or(0.0);
                        sum += e.weight * parent_v;
                    }
                }
            }
            if !sum.is_finite() {
                return Err("numeric overflow during causal propagation");
            }
            vals.insert(node, sum);
        }
        Ok(InterventionReceipt {
            target: target.to_string(),
            do_value,
            severed_incoming_edges: severed,
            backdoor_adjustment_set: backdoor,
            post_intervention_values: vals,
            inhibited_edges,
            uncertain_edges,
        })
    }

    pub fn evaluate_counterfactual(
        &self,
        observed: &BTreeMap<String, f64>,
        treatment: &str,
        do_value: f64,
        outcome: &str,
        active_inhibitors: &BTreeMap<String, Option<bool>>,
    ) -> Result<CounterfactualReceipt, &'static str> {
        if !do_value.is_finite() || observed.values().any(|v| !v.is_finite()) {
            return Err("non-finite observed or intervention value rejected");
        }
        if !self.nodes.contains(treatment) {
            return Err("target node not present in causal graph");
        }
        if !self.nodes.contains(outcome) {
            return Err("outcome node not present in causal graph");
        }
        let order = self.topological_order()?;
        let mut abducted: BTreeMap<String, f64> = BTreeMap::new();
        for node in &order {
            let obs_v = observed.get(node).copied().unwrap_or(0.0);
            let mut structural = self.intercepts.get(node).copied().unwrap_or(0.0);
            for e in self.edges.iter().filter(|e| &e.to == node) {
                // Fail-Closed consistency with `do_intervention`: both `Allow` and `Unknown` propagate;
                // ONLY proven `UnlessVerdict::Inhibit` blocks the structural edge.
                if evaluate_unless_inhibition(e, active_inhibitors) != UnlessVerdict::Inhibit {
                    let pv = observed.get(&e.from).copied().unwrap_or(0.0);
                    structural += e.weight * pv;
                }
            }
            abducted.insert(node.clone(), obs_v - structural);
        }
        let factual_outcome = observed.get(outcome).copied().unwrap_or(0.0);
        let inter = self.do_intervention(
            treatment,
            do_value,
            Some(outcome),
            &abducted,
            active_inhibitors,
        )?;
        let cf_outcome = inter
            .post_intervention_values
            .get(outcome)
            .copied()
            .unwrap_or(factual_outcome);
        Ok(CounterfactualReceipt {
            treatment: treatment.to_string(),
            outcome: outcome.to_string(),
            factual_outcome,
            counterfactual_outcome: cf_outcome,
            individual_treatment_effect: cf_outcome - factual_outcome,
            abducted_exogenous: abducted,
            severed_incoming_edges: inter.severed_incoming_edges,
            uncertain_edges: inter.uncertain_edges,
        })
    }

    /// Simultaneous multi-target Pearl Rung-3 Abduction-Action-Prediction (`do(S = val_s)` for all
    /// `(s, val_s)` in `interventions`): severs all incoming edges to every intervened node in `S`
    /// simultaneously, preserves Fail-Closed `UnlessVerdict::Unknown` propagation, and computes the
    /// exact joint counterfactual outcome and joint Individual Treatment Effect (ITE).
    pub fn evaluate_joint_counterfactual(
        &self,
        observed: &BTreeMap<String, f64>,
        interventions: &BTreeMap<String, f64>,
        outcome: &str,
        active_inhibitors: &BTreeMap<String, Option<bool>>,
    ) -> Result<CounterfactualReceipt, &'static str> {
        if interventions.is_empty() {
            return Err("joint counterfactual requires at least one intervention");
        }
        if interventions.values().any(|v| !v.is_finite())
            || observed.values().any(|v| !v.is_finite())
        {
            return Err("non-finite observed or intervention value rejected");
        }
        if !self.nodes.contains(outcome) {
            return Err("outcome node not present in causal graph");
        }
        for target in interventions.keys() {
            if !self.nodes.contains(target) {
                return Err("target node not present in causal graph");
            }
        }
        let order = self.topological_order()?;
        let mut abducted: BTreeMap<String, f64> = BTreeMap::new();
        for node in &order {
            let obs_v = observed.get(node).copied().unwrap_or(0.0);
            let mut structural = self.intercepts.get(node).copied().unwrap_or(0.0);
            for e in self.edges.iter().filter(|e| &e.to == node) {
                if evaluate_unless_inhibition(e, active_inhibitors) != UnlessVerdict::Inhibit {
                    let pv = observed.get(&e.from).copied().unwrap_or(0.0);
                    structural += e.weight * pv;
                }
            }
            abducted.insert(node.clone(), obs_v - structural);
        }
        let mut mutilated = Self {
            nodes: self.nodes.clone(),
            edges: Vec::with_capacity(self.edges.len()),
            intercepts: self.intercepts.clone(),
        };
        let mut severed = 0_usize;
        for e in &self.edges {
            if interventions.contains_key(&e.to) {
                severed += 1;
            } else {
                mutilated.edges.push(e.clone());
            }
        }
        let m_order = mutilated.topological_order()?;
        let mut vals: BTreeMap<String, f64> = BTreeMap::new();
        let mut uncertain_edges = 0_usize;
        for node in m_order {
            if let Some(&do_v) = interventions.get(&node) {
                vals.insert(node, do_v);
                continue;
            }
            let base = mutilated.intercepts.get(&node).copied().unwrap_or(0.0)
                + abducted.get(&node).copied().unwrap_or(0.0);
            let mut sum = base;
            for e in mutilated.edges.iter().filter(|e| e.to == node) {
                match evaluate_unless_inhibition(e, active_inhibitors) {
                    UnlessVerdict::Allow => {
                        sum += e.weight * vals.get(&e.from).copied().unwrap_or(0.0);
                    }
                    UnlessVerdict::Inhibit => {}
                    UnlessVerdict::Unknown => {
                        uncertain_edges += 1;
                        sum += e.weight * vals.get(&e.from).copied().unwrap_or(0.0);
                    }
                }
            }
            if !sum.is_finite() {
                return Err("numeric overflow during joint counterfactual propagation");
            }
            vals.insert(node, sum);
        }
        let factual_outcome = observed.get(outcome).copied().unwrap_or(0.0);
        let cf_outcome = vals.get(outcome).copied().unwrap_or(factual_outcome);
        let label = interventions.keys().cloned().collect::<Vec<_>>().join("+");
        Ok(CounterfactualReceipt {
            treatment: label,
            outcome: outcome.to_string(),
            factual_outcome,
            counterfactual_outcome: cf_outcome,
            individual_treatment_effect: cf_outcome - factual_outcome,
            abducted_exogenous: abducted,
            severed_incoming_edges: severed,
            uncertain_edges,
        })
    }

    /// Pearl Rung-3 Abduction-Action-Prediction for defensive control activation
    /// (`do(inhibitor = Some(true))` for every key in `activate_inhibitors`):
    /// abducts exogenous noise `U` under `current_inhibitors` (Fail-Closed on `Unknown`),
    /// activates the specified defensive inhibitors, and propagates forward to compute exact
    /// counterfactual risk reduction from enabling controls (e.g., WAF / NetworkPolicy).
    pub fn evaluate_control_activation_counterfactual(
        &self,
        observed: &BTreeMap<String, f64>,
        activate_inhibitors: &[String],
        outcome: &str,
        current_inhibitors: &BTreeMap<String, Option<bool>>,
    ) -> Result<CounterfactualReceipt, &'static str> {
        if activate_inhibitors.is_empty() {
            return Err("control activation counterfactual requires at least one inhibitor");
        }
        if observed.values().any(|v| !v.is_finite()) {
            return Err("non-finite observed value rejected");
        }
        if !self.nodes.contains(outcome) {
            return Err("outcome node not present in causal graph");
        }
        let order = self.topological_order()?;
        let mut abducted: BTreeMap<String, f64> = BTreeMap::new();
        for node in &order {
            let obs_v = observed.get(node).copied().unwrap_or(0.0);
            let mut predicted = self.intercepts.get(node).copied().unwrap_or(0.0);
            for e in self.edges.iter().filter(|e| e.to == *node) {
                if !matches!(
                    evaluate_unless_inhibition(e, current_inhibitors),
                    UnlessVerdict::Inhibit
                ) {
                    predicted += e.weight * observed.get(&e.from).copied().unwrap_or(0.0);
                }
            }
            abducted.insert(node.clone(), obs_v - predicted);
        }
        let mut intervened_inhibitors = current_inhibitors.clone();
        for inh in activate_inhibitors {
            intervened_inhibitors.insert(inh.clone(), Some(true));
        }
        let mut vals: BTreeMap<String, f64> = BTreeMap::new();
        let mut inhibited_edges = 0_usize;
        let mut uncertain_edges = 0_usize;
        for node in &order {
            let base = self.intercepts.get(node).copied().unwrap_or(0.0)
                + abducted.get(node).copied().unwrap_or(0.0);
            let mut sum = base;
            for e in self.edges.iter().filter(|e| e.to == *node) {
                match evaluate_unless_inhibition(e, &intervened_inhibitors) {
                    UnlessVerdict::Allow => {
                        sum += e.weight * vals.get(&e.from).copied().unwrap_or(0.0);
                    }
                    UnlessVerdict::Inhibit => {
                        inhibited_edges += 1;
                    }
                    UnlessVerdict::Unknown => {
                        uncertain_edges += 1;
                        sum += e.weight * vals.get(&e.from).copied().unwrap_or(0.0);
                    }
                }
            }
            if !sum.is_finite() {
                return Err("numeric overflow during control activation counterfactual");
            }
            vals.insert(node.clone(), sum);
        }
        let factual_outcome = observed.get(outcome).copied().unwrap_or(0.0);
        let cf_outcome = vals.get(outcome).copied().unwrap_or(factual_outcome);
        Ok(CounterfactualReceipt {
            treatment: format!("enable({})", activate_inhibitors.join("+")),
            outcome: outcome.to_string(),
            factual_outcome,
            counterfactual_outcome: cf_outcome,
            individual_treatment_effect: cf_outcome - factual_outcome,
            abducted_exogenous: abducted,
            severed_incoming_edges: inhibited_edges,
            uncertain_edges,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rung2_graph_surgery_backdoor_and_uncertain_unless_separation() -> Result<(), &'static str> {
        let mut g = CausalGraph::default();
        g.add_edge("traffic_spike", "cpu_saturation", 0.8, &[]);
        g.add_edge("traffic_spike", "latency_ms", 1.5, &[]);
        g.add_edge("cpu_saturation", "latency_ms", 2.0, &["autoscale_active"]);
        assert_eq!(
            g.find_backdoor_adjustment_set("cpu_saturation", "latency_ms"),
            vec![String::from("traffic_spike")]
        );
        let mut inh = BTreeMap::new();
        inh.insert(String::from("autoscale_active"), None);
        let rec = g.do_intervention("cpu_saturation", 1.0, Some("latency_ms"), &BTreeMap::new(), &inh)?;
        assert_eq!(rec.inhibited_edges, 0);
        assert_eq!(rec.uncertain_edges, 1);
        assert!(g.do_intervention("cpu_saturation", f64::NAN, None, &BTreeMap::new(), &BTreeMap::new()).is_err());
        // Red-team ONT-RT-07/13: unknown node abstains; self-loop and out-of-range weight rejected
        assert!(g.do_intervention("unknown_node", 1.0, None, &BTreeMap::new(), &BTreeMap::new()).is_err());
        let before = g.edges.len();
        g.add_edge("cpu_saturation", "cpu_saturation", 1.0, &[]);
        g.add_edge("cpu_saturation", "latency_ms", 99.0, &[]);
        assert_eq!(g.edges.len(), before);
        Ok(())
    }

    #[test]
    fn rung3_counterfactual_and_challenger_window_work() -> Result<(), &'static str> {
        let mut g = CausalGraph::default();
        g.add_edge("deploy_change", "error_rate", 0.5, &["canary_rollback"]);
        let mut obs = BTreeMap::new();
        obs.insert(String::from("deploy_change"), 1.0);
        obs.insert(String::from("error_rate"), 0.7);
        let cf = g.evaluate_counterfactual(&obs, "deploy_change", 0.0, "error_rate", &BTreeMap::new())?;
        assert!((cf.counterfactual_outcome - 0.2).abs() < 1e-9);
        assert!((cf.individual_treatment_effect + 0.5).abs() < 1e-9);
        let mut win = ChallengerWindow::new(64);
        for _ in 0..80 {
            win.record(true, 0.15);
        }
        assert_eq!(win.outcomes.len(), 64);
        assert!(win.should_promote(32, 0.8));
        Ok(())
    }

    /// The definition of the simulation, which reads every edge by name in every step.
    fn simulate_step_by_step(
        edges: &[DynamicalCausalEdge],
        initial_state: &BTreeMap<String, f64>,
        treatment: &str,
        do_value: f64,
        steps: usize,
        damping: f64,
        active_inhibitors: &BTreeMap<String, Option<bool>>,
    ) -> Result<TimeUnrolledFeedbackReceipt, &'static str> {
        let mut nodes: BTreeSet<String> = initial_state.keys().cloned().collect();
        for e in edges {
            nodes.insert(e.from.clone());
            nodes.insert(e.to.clone());
        }
        if !nodes.contains(treatment) {
            return Err("target node not present in dynamical causal graph");
        }

        let mut current: BTreeMap<String, f64> = nodes
            .iter()
            .map(|n| (n.clone(), initial_state.get(n).copied().unwrap_or(0.0)))
            .collect();
        current.insert(treatment.to_string(), do_value);
        let mut history: Vec<BTreeMap<String, f64>> = vec![current.clone()];

        let mut converged = false;
        let mut max_delta = 0.0_f64;
        let mut steps_executed = 0_usize;
        let mut inhibited_edges = 0_usize;
        let mut uncertain_edges = 0_usize;

        for step in 1..=steps {
            steps_executed = step;
            let mut next = current.clone();
            max_delta = 0.0;
            let mut step_inhibited = 0_usize;
            let mut step_uncertain = 0_usize;

            for node in &nodes {
                if node == treatment {
                    next.insert(node.clone(), do_value);
                    continue;
                }
                let mut acc = 0.0_f64;
                let mut has_incoming = false;
                for e in edges.iter().filter(|e| &e.to == node) {
                    has_incoming = true;
                    let proxy = CausalEdge {
                        from: e.from.clone(),
                        to: e.to.clone(),
                        weight: e.weight,
                        unless_inhibitors: e.unless_inhibitors.clone(),
                    };
                    match evaluate_unless_inhibition(&proxy, active_inhibitors) {
                        UnlessVerdict::Allow => {
                            let lag = e.lag_steps.clamp(1, 8);
                            let src_idx = history.len().saturating_sub(lag);
                            let pv = history[src_idx].get(&e.from).copied().unwrap_or(0.0);
                            acc += evaluate_edge_mechanism(e.mechanism, e.polarity, e.weight, pv);
                        }
                        UnlessVerdict::Inhibit => step_inhibited += 1,
                        UnlessVerdict::Unknown => {
                            // Fail-Closed: unobserved guard never suppresses causal propagation.
                            step_uncertain += 1;
                            let lag = e.lag_steps.clamp(1, 8);
                            let src_idx = history.len().saturating_sub(lag);
                            let pv = history[src_idx].get(&e.from).copied().unwrap_or(0.0);
                            acc += evaluate_edge_mechanism(e.mechanism, e.polarity, e.weight, pv);
                        }
                    }
                }
                if !has_incoming {
                    continue;
                }
                let prev = current.get(node).copied().unwrap_or(0.0);
                let updated = ((1.0 - damping) * prev + damping * acc).clamp(-1e6, 1e6);
                if !updated.is_finite() {
                    return Err("numeric overflow during time-unrolled feedback simulation");
                }
                let delta = (updated - prev).abs();
                if delta > max_delta {
                    max_delta = delta;
                }
                next.insert(node.clone(), updated);
            }
            inhibited_edges = step_inhibited;
            uncertain_edges = step_uncertain;
            current = next;
            history.push(current.clone());
            if history.len() > 16 {
                history.remove(0);
            }
            if max_delta < 1e-4 {
                converged = true;
                break;
            }
        }

        Ok(TimeUnrolledFeedbackReceipt {
            treatment: treatment.to_string(),
            do_value,
            steps_executed,
            converged,
            max_step_delta: max_delta,
            inhibited_edges,
            uncertain_edges,
            final_values: current,
        })
    }

    #[test]
    fn a_simulation_by_position_gives_the_result_of_the_definition() {
        let mut seed = 7_u64;
        let mut next = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % below
        };
        let guards: BTreeMap<String, Option<bool>> =
            [("on", Some(true)), ("off", Some(false)), ("unread", None)].map(|(k, v)| (k.to_string(), v)).into();
        for round in 0..200 {
            let size = 2 + next(12);
            let mut edges = Vec::new();
            for _ in 0..1 + next(40) {
                let (from, to) = (next(size), next(size));
                if from == to {
                    continue;
                }
                edges.push(DynamicalCausalEdge {
                    from: format!("n{from}"),
                    to: format!("n{to}"),
                    weight: next(400) as f64 / 100.0 - 2.0,
                    polarity: [CausalPolarity::Excitatory, CausalPolarity::Inhibitory, CausalPolarity::Homeostatic]
                        [next(3) as usize],
                    mechanism: [
                        CausalMechanismKind::Linear,
                        CausalMechanismKind::PiecewiseSaturation { threshold: 0.4, knee_gain: 1.7 },
                        CausalMechanismKind::QueueingKingman { capacity_ceiling: 1.5 },
                        CausalMechanismKind::ThresholdBreaker { trip_point: 0.5 },
                    ][next(4) as usize],
                    lag_steps: next(10) as usize,
                    unless_inhibitors: [vec![], vec!["on"], vec!["off"], vec!["unread"], vec!["unread", "on"], vec!["unnamed"]]
                        [next(6) as usize]
                        .iter()
                        .map(ToString::to_string)
                        .collect(),
                });
            }
            let Some(treatment) = edges.first().map(|e| e.from.clone()) else { continue };
            // Some nodes have no first value, and one has no edge.
            let mut first: BTreeMap<String, f64> =
                (0..size / 2).map(|n| (format!("n{n}"), next(300) as f64 / 100.0 - 1.0)).collect();
            first.insert(String::from("alone"), 0.5);
            let steps = 1 + next(32) as usize;
            let run = |f: fn(&[DynamicalCausalEdge], &BTreeMap<String, f64>, &str, f64, usize, f64, &BTreeMap<String, Option<bool>>) -> Result<TimeUnrolledFeedbackReceipt, &'static str>| {
                f(&edges, &first, &treatment, 1.0, steps, 0.75, &guards)
            };
            assert_eq!(run(simulate_time_unrolled_feedback), run(simulate_step_by_step), "round {round}");
        }
    }

    #[test]
    fn nonlinear_time_unrolled_feedback_rls_conformal_and_did_bridge_work() -> Result<(), &'static str> {
        let edges = vec![
            DynamicalCausalEdge {
                from: String::from("retry_storm"),
                to: String::from("pool_util"),
                weight: 0.7,
                polarity: CausalPolarity::Excitatory,
                mechanism: CausalMechanismKind::PiecewiseSaturation {
                    threshold: 0.6,
                    knee_gain: 1.8,
                },
                lag_steps: 1,
                unless_inhibitors: vec![String::from("circuit_breaker_open")],
            },
            DynamicalCausalEdge {
                from: String::from("pool_util"),
                to: String::from("latency_ms"),
                weight: 0.8,
                polarity: CausalPolarity::Excitatory,
                mechanism: CausalMechanismKind::QueueingKingman {
                    capacity_ceiling: 1.5,
                },
                lag_steps: 1,
                unless_inhibitors: vec![],
            },
            DynamicalCausalEdge {
                from: String::from("latency_ms"),
                to: String::from("retry_storm"),
                weight: 0.25,
                polarity: CausalPolarity::Excitatory,
                mechanism: CausalMechanismKind::Linear,
                lag_steps: 1,
                unless_inhibitors: vec![],
            },
        ];
        let mut init = BTreeMap::new();
        init.insert(String::from("retry_storm"), 0.8);
        init.insert(String::from("pool_util"), 0.4);
        init.insert(String::from("latency_ms"), 0.3);
        let sim = simulate_time_unrolled_feedback(
            &edges,
            &init,
            "retry_storm",
            0.2,
            12,
            0.6,
            &BTreeMap::new(),
        )?;
        assert!(sim.steps_executed >= 1);
        assert!(sim.final_values.contains_key("latency_ms"));

        let mut learner = RollingCausalLearner::new(0.95, 1000)?;
        for i in 1..=80 {
            let x = (i as f64) * 0.1;
            let y = 2.0 * x + 0.5 + if i % 2 == 0 { 0.05 } else { -0.05 };
            learner.update(x, y);
        }
        // Must continue adapting past the old 64-sample freeze
        assert_eq!(learner.total_samples(), 80);
        let ci = learner.predict_conformal(5.0, 0.90)?;
        assert!(ci.lower < ci.point && ci.point < ci.upper);

        assert_eq!(
            promote_quasi_experimental_grade(0.02, 0.45, 24, true, false),
            "quasi_experimental"
        );
        assert_eq!(
            promote_quasi_experimental_grade(0.01, 0.45, 24, true, true),
            "interventional_verified"
        );
        assert_eq!(
            promote_quasi_experimental_grade(0.30, 0.45, 24, true, false),
            "confounded"
        );
        Ok(())
    }
}

// ── Plane B Dynamical Extensions: Polarity, Nonlinear Mechanisms, Time-Unrolled Feedback,
//    Rolling RLS + Conformal Uncertainty, and Quasi-Experimental Grade Bridge ──

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CausalPolarity {
    #[default]
    Excitatory,
    Inhibitory,
    Homeostatic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CausalMechanismKind {
    #[default]
    Linear,
    PiecewiseSaturation { threshold: f64, knee_gain: f64 },
    QueueingKingman { capacity_ceiling: f64 },
    ThresholdBreaker { trip_point: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct DynamicalCausalEdge {
    pub from: String,
    pub to: String,
    pub weight: f64,
    pub polarity: CausalPolarity,
    pub mechanism: CausalMechanismKind,
    pub lag_steps: usize,
    pub unless_inhibitors: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimeUnrolledFeedbackReceipt {
    pub treatment: String,
    pub do_value: f64,
    pub steps_executed: usize,
    pub converged: bool,
    pub max_step_delta: f64,
    pub inhibited_edges: usize,
    pub uncertain_edges: usize,
    pub final_values: BTreeMap<String, f64>,
}

#[must_use]
pub fn evaluate_edge_mechanism(
    kind: CausalMechanismKind,
    polarity: CausalPolarity,
    weight: f64,
    parent_val: f64,
) -> f64 {
    if !weight.is_finite() || !parent_val.is_finite() {
        return 0.0;
    }
    let sign = match polarity {
        CausalPolarity::Excitatory => 1.0,
        CausalPolarity::Inhibitory => -1.0,
        CausalPolarity::Homeostatic => {
            if parent_val >= 0.0 {
                -0.5
            } else {
                0.5
            }
        }
    };
    let raw = match kind {
        CausalMechanismKind::Linear => weight * parent_val,
        CausalMechanismKind::PiecewiseSaturation {
            threshold,
            knee_gain,
        } => {
            if parent_val <= threshold {
                weight * parent_val
            } else {
                weight * threshold + weight * knee_gain * (parent_val - threshold)
            }
        }
        CausalMechanismKind::QueueingKingman { capacity_ceiling } => {
            let cap = capacity_ceiling.max(0.1);
            let util = (parent_val.abs() / cap).clamp(0.0, 0.95);
            weight * (util / (1.0 - util))
        }
        CausalMechanismKind::ThresholdBreaker { trip_point } => {
            if parent_val >= trip_point {
                weight
            } else {
                0.0
            }
        }
    };
    let out = sign * raw;
    if out.is_finite() {
        out.clamp(-1e6, 1e6)
    } else {
        0.0
    }
}

/// Edges by position, for many simulations over one graph. Names are looked up and edges are checked
/// once, because one evaluation of a subscription runs a simulation for each resource and guard.
pub(crate) struct FeedbackGraph<'a> {
    names: Vec<&'a str>,
    edges: &'a [DynamicalCausalEdge],
    /// Source and target of each edge.
    ends: Vec<(usize, usize)>,
    outgoing: Vec<Vec<usize>>,
}

/// The edges that can change something after a treatment, by target and in their given order, so sums
/// stay the same to the last digit.
pub(crate) struct Spread {
    treated: usize,
    incoming: Vec<(usize, Vec<usize>)>,
}

impl Spread {
    pub(crate) fn uses(&self, edge: usize) -> bool {
        self.incoming.iter().any(|(_, edges)| edges.contains(&edge))
    }
}

pub(crate) struct FeedbackRun {
    pub(crate) values: Vec<f64>,
    steps_executed: usize,
    converged: bool,
    max_step_delta: f64,
}

impl<'a> FeedbackGraph<'a> {
    pub(crate) fn new(
        edges: &'a [DynamicalCausalEdge],
        more_names: impl Iterator<Item = &'a str>,
    ) -> Result<Self, &'static str> {
        if edges.is_empty() {
            return Err("dynamical causal graph requires at least one edge");
        }
        for e in edges {
            if e.from.is_empty()
                || e.to.is_empty()
                || e.from == e.to
                || !e.weight.is_finite()
                || !(-10.0..=10.0).contains(&e.weight)
            {
                return Err("invalid dynamical edge weight or self-loop");
            }
            let mech_ok = match e.mechanism {
                CausalMechanismKind::Linear => true,
                CausalMechanismKind::PiecewiseSaturation {
                    threshold,
                    knee_gain,
                } => threshold.is_finite() && knee_gain.is_finite() && knee_gain >= 0.0,
                CausalMechanismKind::QueueingKingman { capacity_ceiling } => {
                    capacity_ceiling.is_finite() && capacity_ceiling > 0.0
                }
                CausalMechanismKind::ThresholdBreaker { trip_point } => trip_point.is_finite(),
            };
            if !mech_ok {
                return Err("invalid nonlinear mechanism parameter");
            }
        }
        let mut names: BTreeSet<&str> = more_names.collect();
        for e in edges {
            names.insert(&e.from);
            names.insert(&e.to);
        }
        let names: Vec<&str> = names.into_iter().collect();
        let mut outgoing = vec![Vec::new(); names.len()];
        let mut ends = Vec::with_capacity(edges.len());
        for (index, e) in edges.iter().enumerate() {
            let at = |name: &str| names.binary_search(&name).map_err(|_| "edge end not in graph");
            let (from, to) = (at(&e.from)?, at(&e.to)?);
            outgoing[from].push(index);
            ends.push((from, to));
        }
        Ok(Self { names, edges, ends, outgoing })
    }

    pub(crate) fn size(&self) -> usize {
        self.names.len()
    }

    pub(crate) fn position(&self, name: &str) -> Option<usize> {
        self.names.binary_search(&name).ok()
    }

    /// Whether the guards of each edge stop it.
    pub(crate) fn verdicts(&self, guards: &BTreeMap<String, Option<bool>>) -> Vec<UnlessVerdict> {
        self.edges.iter().map(|e| unless_verdict(&e.unless_inhibitors, guards)).collect()
    }

    /// `at_rest` says that every value starts at zero. Then only what the treatment can reach changes.
    pub(crate) fn spread(&self, treated: usize, at_rest: bool) -> Spread {
        let silent = |e: &DynamicalCausalEdge| {
            evaluate_edge_mechanism(e.mechanism, e.polarity, e.weight, 0.0) == 0.0
        };
        let mut reached = vec![!(at_rest && self.edges.iter().all(silent)); self.names.len()];
        let mut open = if reached[treated] { Vec::new() } else { vec![treated] };
        reached[treated] = true;
        while let Some(node) = open.pop() {
            for edge in &self.outgoing[node] {
                let to = self.ends[*edge].1;
                if !std::mem::replace(&mut reached[to], true) {
                    open.push(to);
                }
            }
        }
        let mut incoming: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (edge, (from, to)) in self.ends.iter().enumerate() {
            if *to != treated && reached[*from] {
                incoming.entry(*to).or_default().push(edge);
            }
        }
        Spread { treated, incoming: incoming.into_iter().collect() }
    }

    /// Sets the treated node to `do_value` in every step. A node whose edges are all inhibited decays.
    pub(crate) fn run(
        &self,
        spread: &Spread,
        mut current: Vec<f64>,
        do_value: f64,
        steps: usize,
        damping: f64,
        verdicts: &[UnlessVerdict],
    ) -> Result<FeedbackRun, &'static str> {
        current[spread.treated] = do_value;
        let mut history: Vec<Vec<f64>> = vec![current.clone()];
        let (mut converged, mut max_step_delta, mut steps_executed) = (false, 0.0_f64, 0);
        for step in 1..=steps {
            steps_executed = step;
            let mut next = current.clone();
            max_step_delta = 0.0;
            for (node, edges_in) in &spread.incoming {
                let mut acc = 0.0_f64;
                for edge in edges_in {
                    // Fail-Closed: unobserved guard never suppresses causal propagation.
                    if verdicts[*edge] == UnlessVerdict::Inhibit {
                        continue;
                    }
                    let e = &self.edges[*edge];
                    let lag = e.lag_steps.clamp(1, 8);
                    let pv = history[history.len().saturating_sub(lag)][self.ends[*edge].0];
                    acc += evaluate_edge_mechanism(e.mechanism, e.polarity, e.weight, pv);
                }
                let prev = current[*node];
                let updated = ((1.0 - damping) * prev + damping * acc).clamp(-1e6, 1e6);
                if !updated.is_finite() {
                    return Err("numeric overflow during time-unrolled feedback simulation");
                }
                max_step_delta = max_step_delta.max((updated - prev).abs());
                next[*node] = updated;
            }
            history.push(next.clone());
            current = next;
            if history.len() > 16 {
                history.remove(0);
            }
            if max_step_delta < 1e-4 {
                converged = true;
                break;
            }
        }
        Ok(FeedbackRun { values: current, steps_executed, converged, max_step_delta })
    }
}

/// Time-unrolled bounded fixed-point solver supporting nonlinear saturation and cyclic
/// cloud feedback loops (e.g., retry storm <-> pool saturation) with guaranteed termination.
pub fn simulate_time_unrolled_feedback(
    edges: &[DynamicalCausalEdge],
    initial_state: &BTreeMap<String, f64>,
    treatment: &str,
    do_value: f64,
    steps: usize,
    damping: f64,
    active_inhibitors: &BTreeMap<String, Option<bool>>,
) -> Result<TimeUnrolledFeedbackReceipt, &'static str> {
    if !(1..=32).contains(&steps) {
        return Err("time-unrolled steps must be within 1..=32");
    }
    if !damping.is_finite() || damping <= 0.0 || damping >= 1.0 {
        return Err("damping must be finite and strictly within (0.0, 1.0)");
    }
    if !do_value.is_finite() || initial_state.values().any(|v| !v.is_finite()) {
        return Err("non-finite initial state or do_value rejected");
    }
    let graph = FeedbackGraph::new(edges, initial_state.keys().map(String::as_str))?;
    let Some(treated) = graph.position(treatment) else {
        return Err("target node not present in dynamical causal graph");
    };
    let verdicts = graph.verdicts(active_inhibitors);
    let first = graph.names.iter().map(|name| initial_state.get(*name).copied().unwrap_or(0.0)).collect();
    let run = graph.run(&graph.spread(treated, false), first, do_value, steps, damping, &verdicts)?;
    let edges_with = |verdict: UnlessVerdict| {
        verdicts.iter().zip(&graph.ends).filter(|(v, (_, to))| **v == verdict && *to != treated).count()
    };
    Ok(TimeUnrolledFeedbackReceipt {
        treatment: treatment.to_string(),
        do_value,
        steps_executed: run.steps_executed,
        converged: run.converged,
        max_step_delta: run.max_step_delta,
        inhibited_edges: edges_with(UnlessVerdict::Inhibit),
        uncertain_edges: edges_with(UnlessVerdict::Unknown),
        final_values: graph.names.iter().map(|name| (*name).to_string()).zip(run.values).collect(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConformalInterval {
    pub lower: f64,
    pub point: f64,
    pub upper: f64,
    pub target_coverage: f64,
}

/// Online Forgetting-Factor RLS causal effect learner with bounded rolling conformal residuals
/// (eliminates the legacy 64-sample permanent freeze and monotonically exploding radii).
#[derive(Clone, Debug, PartialEq)]
pub struct RollingCausalLearner {
    lambda: f64,
    residual_window_cap: usize,
    gain: f64,
    offset: f64,
    p00: f64,
    p01: f64,
    p11: f64,
    total_samples: u64,
    abs_residuals: VecDeque<f64>,
}

impl RollingCausalLearner {
    pub fn new(lambda: f64, residual_window_cap: usize) -> Result<Self, &'static str> {
        if !lambda.is_finite() || !(0.85..=0.999).contains(&lambda) {
            return Err("forgetting factor lambda must be within 0.85..=0.999");
        }
        let cap = residual_window_cap.clamp(16, 1_000);
        Ok(Self {
            lambda,
            residual_window_cap: cap,
            gain: 0.0,
            offset: 0.0,
            p00: 100.0,
            p01: 0.0,
            p11: 100.0,
            total_samples: 0,
            abs_residuals: VecDeque::with_capacity(cap),
        })
    }

    pub fn update(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        let pred = self.gain * x + self.offset;
        let err = y - pred;
        if self.abs_residuals.len() >= self.residual_window_cap {
            let _ = self.abs_residuals.pop_front();
        }
        self.abs_residuals.push_back(err.abs());

        // 2x2 RLS update for theta = [gain, offset]^T with phi = [x, 1]^T
        let px0 = self.p00 * x + self.p01;
        let px1 = self.p01 * x + self.p11;
        let denom = self.lambda + x * px0 + px1;
        if denom.is_finite() && denom > 1e-12 {
            let k0 = px0 / denom;
            let k1 = px1 / denom;
            self.gain += k0 * err;
            self.offset += k1 * err;
            let inv_l = 1.0 / self.lambda;
            self.p00 = ((self.p00 - k0 * px0) * inv_l).clamp(1e-6, 1e6);
            self.p01 = ((self.p01 - k0 * px1) * inv_l).clamp(-1e6, 1e6);
            self.p11 = ((self.p11 - k1 * px1) * inv_l).clamp(1e-6, 1e6);
        }
        self.total_samples = self.total_samples.saturating_add(1);
    }

    #[must_use]
    pub const fn total_samples(&self) -> u64 {
        self.total_samples
    }

    #[must_use]
    pub const fn parameters(&self) -> (f64, f64) {
        (self.gain, self.offset)
    }

    /// Detect concept drift when recent residual MAE exceeds 2.0x the long-horizon baseline MAE.
    #[must_use]
    pub fn is_concept_drift_detected(&self) -> bool {
        if self.abs_residuals.len() < 32 {
            return false;
        }
        let recent_n = 16_usize;
        let base_n = self.abs_residuals.len() - recent_n;
        let base_mae: f64 = self.abs_residuals.iter().take(base_n).copied().sum::<f64>()
            / (base_n as f64);
        let recent_mae: f64 = self
            .abs_residuals
            .iter()
            .skip(base_n)
            .copied()
            .sum::<f64>()
            / (recent_n as f64);
        base_mae.is_finite()
            && recent_mae.is_finite()
            && base_mae > 1e-6
            && recent_mae > base_mae * 2.0
    }

    pub fn predict_conformal(
        &self,
        x: f64,
        target_coverage: f64,
    ) -> Result<ConformalInterval, &'static str> {
        if !x.is_finite() || !target_coverage.is_finite() || !(0.5..=0.999).contains(&target_coverage)
        {
            return Err("invalid input or target_coverage (must be 0.5..=0.999)");
        }
        if self.abs_residuals.len() < 8 {
            return Err("insufficient residual samples for conformal calibration");
        }
        let mut sorted: Vec<f64> = self.abs_residuals.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let n = sorted.len();
        let rank = (((n as f64 + 1.0) * target_coverage).ceil() as usize)
            .saturating_sub(1)
            .min(n - 1);
        let q = sorted[rank];
        let point = self.gain * x + self.offset;
        Ok(ConformalInterval {
            lower: point - q,
            point,
            upper: point + q,
            target_coverage,
        })
    }
}

/// Bridge Rung 1.5 temporal precedence to `quasi_experimental` or `interventional_verified`
/// using Difference-in-Differences / Interrupted Time-Series / randomized canary evidence.
#[must_use]
pub fn promote_quasi_experimental_grade(
    pre_trend_divergence: f64,
    post_intervention_effect: f64,
    sample_count: usize,
    confounder_controlled: bool,
    is_randomized_intervention: bool,
) -> &'static str {
    if !pre_trend_divergence.is_finite()
        || !post_intervention_effect.is_finite()
        || sample_count < 8
    {
        return "insufficient_evidence";
    }
    if !confounder_controlled {
        return "confounded";
    }
    if pre_trend_divergence.abs() > 0.15 {
        return "confounded";
    }
    if post_intervention_effect.abs() < 0.05 {
        return "association_only";
    }
    if is_randomized_intervention {
        "interventional_verified"
    } else {
        "quasi_experimental"
    }
}
