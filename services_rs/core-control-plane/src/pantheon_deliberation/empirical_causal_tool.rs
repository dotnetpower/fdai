//! SRP Submodule `pantheon_deliberation::empirical_causal_tool`:
//! Queries live `ontology_topology_bitemporal` (`weight`, `unless_inhibitors`) and
//! `causal_edge_evidence` (`evidence_grade`, `granger_r2_gain`) so Pantheon Deliberation
//! Rung-2/Rung-3 research tools run on empirically grounded causal evidence and honestly
//! report `STRUCTURAL_TOPOLOGY_ONLY` whenever empirical backing is absent.

#[allow(unused_imports)]
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct EmpiricalCausalEdgeInput {
    pub from: String,
    pub rel: String,
    pub to: String,
    pub weight: f64,
    pub unless_inhibitors: Vec<String>,
    pub empirical_grade: Option<String>,
    pub granger_r2_gain: Option<f64>,
}

fn grade_rank(g: &str) -> u8 {
    match g.to_ascii_lowercase().as_str() {
        "interventional_verified" => 5,
        "quasi_experimental" => 4,
        "temporal_granger_supported" => 3,
        "association_only" => 2,
        _ => 0,
    }
}

fn has_directed_path_emp(adj: &BTreeMap<String, Vec<String>>, start: &str, target: &str) -> bool {
    if start == target {
        return true;
    }
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    let mut stack: Vec<&str> = vec![start];
    while let Some(cur) = stack.pop() {
        if cur == target {
            return true;
        }
        if !visited.insert(cur) {
            continue;
        }
        if let Some(nexts) = adj.get(cur) {
            for nxt in nexts {
                if !visited.contains(nxt.as_str()) {
                    stack.push(nxt.as_str());
                }
            }
        }
    }
    false
}

#[must_use]
#[derive(Clone, Debug, Default)]
pub struct EmpiricalCausalRuntimeContext {
    pub edges: Vec<EmpiricalCausalEdgeInput>,
    pub inhibitor_states: BTreeMap<String, Option<bool>>,
    pub observed_node_stress: BTreeMap<String, f64>,
}

#[must_use]
pub fn run_causal_do_and_counterfactual_kernel_empirical(
    target_label: &str,
    edges_in: &[EmpiricalCausalEdgeInput],
    counterfactual_mode: bool,
) -> (usize, String, String, Vec<String>) {
    run_causal_do_and_counterfactual_kernel_empirical_with_context(
        target_label,
        edges_in,
        &BTreeMap::new(),
        &BTreeMap::new(),
        counterfactual_mode,
    )
}

#[must_use]
pub fn run_causal_do_and_counterfactual_kernel_empirical_with_context(
    target_label: &str,
    edges_in: &[EmpiricalCausalEdgeInput],
    observed_inhibitor_states: &BTreeMap<String, Option<bool>>,
    observed_node_stress: &BTreeMap<String, f64>,
    counterfactual_mode: bool,
) -> (usize, String, String, Vec<String>) {
    use fdai_domain_core::causal_ontology::{
        CausalGraph, CausalMechanismKind, CausalPolarity, DynamicalCausalEdge,
        simulate_time_unrolled_feedback,
    };

    let clean_target = match sanitize_research_arg(target_label) {
        name if name.trim().is_empty() => String::new(),
        name => short_resource_label(&name),
    };
    let mut g = CausalGraph::default();
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut seen_edges: BTreeSet<(String, String)> = BTreeSet::new();
    let mut cycle_edges: Vec<(String, String, f64, Vec<String>)> = Vec::new();
    let mut samples: Vec<String> = Vec::new();
    let mut used_live_edges = 0_usize;
    let mut best_empirical_grade: Option<String> = None;
    let mut observed_inhibitors: BTreeSet<String> = BTreeSet::new();

    for e in edges_in.iter().take(24) {
        let s = short_resource_label(&e.from);
        let d = short_resource_label(&e.to);
        if s.is_empty() || d.is_empty() || s == d {
            continue;
        }
        if !seen_edges.insert((s.clone(), d.clone())) {
            continue;
        }
        let weight = e
            .granger_r2_gain
            .filter(|v| v.is_finite() && *v > 0.0 && *v <= 10.0)
            .unwrap_or(if e.weight.is_finite() && e.weight.abs() <= 10.0 {
                e.weight
            } else {
                0.55
            });
        let inh_owned: Vec<String> = if e.unless_inhibitors.is_empty() {
            vec![String::from("circuit_breaker_active")]
        } else {
            e.unless_inhibitors.clone()
        };
        for inh in &inh_owned {
            observed_inhibitors.insert(inh.clone());
        }
        // Strict DAG acyclicity guard: route cycle-closing live topology edges to the
        // time-unrolled dynamical feedback solver instead of failing topological sort.
        if has_directed_path_emp(&adj, &d, &s) {
            cycle_edges.push((s, d, weight, inh_owned));
            used_live_edges += 1;
        } else {
            let inh_refs: Vec<&str> = inh_owned.iter().map(String::as_str).collect();
            g.add_edge(&s, &d, weight, &inh_refs);
            adj.entry(s).or_default().push(d);
            used_live_edges += 1;
        }
        if let Some(ref eg) = e.empirical_grade {
            let r_new = grade_rank(eg);
            let r_cur = best_empirical_grade.as_deref().map_or(0, grade_rank);
            if r_new > r_cur {
                best_empirical_grade = Some(eg.to_ascii_uppercase());
            }
        }
    }

    if used_live_edges == 0 {
        let mode_ko = if counterfactual_mode { "Rung-3 반사실" } else { "Rung-2 인과 do(X)" };
        let ko = format!(
            "온톨로지 {mode_ko} 추론 보류: 실측 토폴로지 엣지 0건 (UNOBSERVED_TOPOLOGY_ABSTAIN · 가상 노드 생성 금지)"
        );
        let en = String::from(
            "Ontology causal inference abstained: 0 measured topology edges (UNOBSERVED_TOPOLOGY_ABSTAIN · zero synthetic nodes)"
        );
        samples.push(format!(
            "grade=UNOBSERVED_TOPOLOGY_ABSTAIN | target={clean_target} | live_topology_edges=0 | synthetic_fallback=forbidden"
        ));
        return (0, ko, en, samples);
    }

    let named = clean_target.to_lowercase();
    let treat_node = if named.is_empty() {
        // The question names no resource, so take the one that affects most others.
        g.nodes.iter().max_by_key(|node| (g.descendants(node).len(), std::cmp::Reverse(*node)))
    } else {
        let same = g.nodes.iter().find(|node| node.to_lowercase() == named);
        same.or_else(|| g.nodes.iter().find(|node| node.to_lowercase().contains(&named)))
    };
    let Some(treat_node) = treat_node.cloned() else {
        samples.push(format!(
            "grade=UNOBSERVED_TOPOLOGY_ABSTAIN | target={clean_target} | target_in_topology=false"
        ));
        let ko = format!("온톨로지 인과 추론 보류: {clean_target} 리소스가 관계 그래프에 없습니다");
        let en = format!("Ontology causal inference abstained: {clean_target} is not in the topology graph");
        return (0, ko, en, samples);
    };
    let outcome_node = g
        .descendants(&treat_node)
        .into_iter()
        .next()
        .unwrap_or_else(|| treat_node.clone());
    if outcome_node == treat_node {
        let ko = format!("온톨로지 인과 분석: {treat_node}의 하류 연결 엣지 없음 (리프 노드 · 직접 전파 0건)");
        let en = format!("Ontology causal check: {treat_node} has no downstream edges (leaf node · 0 direct propagation)");
        samples.push(format!("grade=PREDICTIVE_PRECEDENCE | leaf_node={treat_node} | live_edges={used_live_edges}"));
        return (1, ko, en, samples);
    }

    let mut inhibitors: BTreeMap<String, Option<bool>> = BTreeMap::new();
    for inh in &observed_inhibitors {
        let measured_state = observed_inhibitor_states.get(inh).copied().flatten();
        inhibitors.insert(inh.clone(), measured_state);
    }
    for (k, v) in observed_inhibitor_states {
        inhibitors.entry(k.clone()).or_insert(*v);
    }

    let grade_owned = best_empirical_grade
        .unwrap_or_else(|| String::from("STRUCTURAL_TOPOLOGY_ONLY"));
    let grade = grade_owned.as_str();

    if !counterfactual_mode {
        let exog: BTreeMap<String, f64> = observed_node_stress
            .iter()
            .filter(|(_, v)| v.is_finite())
            .map(|(k, v)| (k.clone(), v.clamp(0.0, 1.0)))
            .collect();
        match g.do_intervention(&treat_node, 1.0, Some(&outcome_node), &exog, &inhibitors) {
            Ok(rec) => {
                let effect = rec.post_intervention_values.get(&outcome_node).copied().unwrap_or(0.0);
                samples.push(format!(
                    "Pearl Rung-2 do({treat_node}=1.0) -> {outcome_node} effect={effect:.2} | severed_parents={} | backdoor_Z={:?} | unless_uncertain={} | grade={grade}",
                    rec.severed_incoming_edges, rec.backdoor_adjustment_set, rec.uncertain_edges
                ));
                samples.push(format!(
                    "Ontology topology edges loaded: {used_live_edges} (unless-guards={:?} -> fail-conservative)",
                    observed_inhibitors
                ));
                let ko = format!(
                    "온톨로지 Rung-2 인과 do({treat_node}) 분석 완료: 유입 부모 {}개 절단, 교란집합 {:?}, unless 미확인 {}건, 등급 {grade}",
                    rec.severed_incoming_edges, rec.backdoor_adjustment_set, rec.uncertain_edges
                );
                let en = format!(
                    "Ontology Rung-2 do({treat_node}) complete: severed={} backdoor={:?} uncertain_unless={} grade={grade}",
                    rec.severed_incoming_edges, rec.backdoor_adjustment_set, rec.uncertain_edges
                );
                (samples.len(), ko, en, samples)
            }
            Err(err) => (
                0,
                format!("인과 그래프 검증 보류: {err}"),
                format!("Causal graph check held: {err}"),
                samples,
            ),
        }
    } else {
        let mut observed = BTreeMap::new();
        let measured = |node: &String| observed_node_stress.get(node).copied().filter(|v| v.is_finite());
        let cf_line = match (measured(&treat_node), measured(&outcome_node)) {
            (Some(treat_obs), Some(outcome_obs)) => {
                observed.insert(treat_node.clone(), treat_obs);
                observed.insert(outcome_node.clone(), outcome_obs);
                match g.evaluate_counterfactual(&observed, &treat_node, 0.0, &outcome_node, &inhibitors) {
                    Ok(cf) => format!(
                        "Pearl Rung-3 Counterfactual do({treat_node}=0.0): factual={:.2} -> counterfactual={:.2} (ITE={:+.2}, severed_parents={}, uncertain_unless={}, grade={grade})",
                        cf.factual_outcome, cf.counterfactual_outcome, cf.individual_treatment_effect, cf.severed_incoming_edges, cf.uncertain_edges
                    ),
                    Err(err) => format!("Counterfactual held: {err}"),
                }
            }
            _ => format!(
                "Pearl Rung-3 Counterfactual do({treat_node}=0.0) held: no current measurement of {treat_node} or {outcome_node}"
            ),
        };
        samples.push(cf_line);

        let mut fb_edges: Vec<DynamicalCausalEdge> = g
            .edges
            .iter()
            .map(|e| DynamicalCausalEdge {
                from: e.from.clone(),
                to: e.to.clone(),
                weight: e.weight,
                polarity: CausalPolarity::Excitatory,
                mechanism: CausalMechanismKind::PiecewiseSaturation {
                    threshold: 0.75,
                    knee_gain: 0.35,
                },
                lag_steps: 1,
                unless_inhibitors: e.unless_inhibitors.clone(),
            })
            .collect();
        for (cs, cd, cw, cinh) in &cycle_edges {
            fb_edges.push(DynamicalCausalEdge {
                from: cs.clone(),
                to: cd.clone(),
                weight: *cw,
                polarity: CausalPolarity::Excitatory,
                mechanism: CausalMechanismKind::PiecewiseSaturation {
                    threshold: 0.75,
                    knee_gain: 0.35,
                },
                lag_steps: 1,
                unless_inhibitors: cinh.clone(),
            });
        }
        let mut init_state = BTreeMap::new();
        init_state.insert(treat_node.clone(), 0.8);
        init_state.insert(outcome_node.clone(), 0.2);
        if let Ok(fb) = simulate_time_unrolled_feedback(
            &fb_edges, &init_state, &treat_node, 0.0, 6, 0.65, &inhibitors,
        ) {
            samples.push(format!(
                "Time-Unrolled Feedback Solver: converged={} steps={} final_outcome={:.2}",
                fb.converged,
                fb.steps_executed,
                fb.final_values.get(&outcome_node).copied().unwrap_or(0.0)
            ));
        }
        let ko = format!(
            "온톨로지 Rung-3 반사실(do({treat_node}=0)) 시뮬레이션 완료 (등급 {grade}, 실측 엣지 {used_live_edges}건)"
        );
        let en = format!(
            "Ontology Rung-3 counterfactual do({treat_node}=0) complete (grade={grade}, live_edges={used_live_edges})"
        );
        (samples.len(), ko, en, samples)
    }
}

pub(super) async fn query_empirical_causal_edges(
    client: &mut PgWireClient,
    like_lit: &str,
) -> Vec<EmpiricalCausalEdgeInput> {
    let bitemporal_window_filter = "(valid_to IS NULL OR ((relation_type IN ('mints_ephemeral_credential', 'uses_surviving_token_after_revoke', 'mfa_blocked_then_ropc_bypassed', 'bypasses_policy_via_mg_rbac', 'lacks_dataplane_diagnostic_sink') OR relation_type LIKE 'extended_threat:%') AND valid_to >= NOW() - INTERVAL '72 hours'))";
    let topo_sql = if like_lit.is_empty() {
        format!(
            "SELECT COALESCE(source_ref,''), COALESCE(relation_type,'depends_on'), COALESCE(target_ref,''), \
                    COALESCE(weight, 0.75), COALESCE(unless_inhibitors::text, '[]') \
             FROM ontology_topology_bitemporal WHERE {bitemporal_window_filter} ORDER BY recorded_at DESC NULLS LAST LIMIT 32"
        )
    } else {
        // fdai-ignore: fdai.rust.sql-format-string reason=like_lit is already a quoted literal
        format!(
            "SELECT COALESCE(source_ref,''), COALESCE(relation_type,'depends_on'), COALESCE(target_ref,''), \
                    COALESCE(weight, 0.75), COALESCE(unless_inhibitors::text, '[]') \
             FROM ontology_topology_bitemporal WHERE {bitemporal_window_filter} \
               AND (COALESCE(source_ref,'') ILIKE {like_lit} ESCAPE '\\' OR COALESCE(target_ref,'') ILIKE {like_lit} ESCAPE '\\') \
             ORDER BY recorded_at DESC NULLS LAST LIMIT 32"
        )
    };
    let mut causal_ev_map: BTreeMap<(String, String), (String, f64)> = BTreeMap::new();
    let ev_sql = "SELECT cause_concept, effect_concept, evidence_grade, granger_r2_gain \
                  FROM causal_edge_evidence \
                  WHERE subscription_id <> 'code-security' \
                    AND evidence_grade IN ('temporal_granger_supported', 'quasi_experimental', 'interventional_verified') \
                  ORDER BY granger_r2_gain DESC LIMIT 64";
    if let Ok(Ok(ev_res)) = tokio::time::timeout(Duration::from_secs(2), client.simple_query(ev_sql)).await {
        for row in ev_res.rows {
            let c = col_str(&row, 0).to_ascii_lowercase();
            let e = col_str(&row, 1).to_ascii_lowercase();
            let g = col_str(&row, 2);
            let r2 = col_str(&row, 3).parse::<f64>().unwrap_or(0.0);
            if !c.is_empty() && !e.is_empty() && r2.is_finite() {
                causal_ev_map.entry((c, e)).or_insert((g, r2));
            }
        }
    }
    let mut edges_emp = Vec::new();
    if let Ok(Ok(res)) = tokio::time::timeout(Duration::from_secs(2), client.simple_query(&topo_sql)).await {
        for row in res.rows {
            let src = col_str(&row, 0);
            let rel = col_str(&row, 1);
            let dst = col_str(&row, 2);
            let w = col_str(&row, 3).parse::<f64>().unwrap_or(0.75);
            let inh: Vec<String> = serde_json::from_str::<Value>(&col_str(&row, 4))
                .ok()
                .and_then(|v| v.as_array().map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()))
                .unwrap_or_default();
            // A link names the holder of the reference first. The graph needs the cause first.
            let (cause, effect) = if fdai_domain_core::impact_direction::impact_runs_to_holder(&rel) {
                (dst, src)
            } else {
                (src, dst)
            };
            let key = (
                short_resource_label(&cause).to_ascii_lowercase(),
                short_resource_label(&effect).to_ascii_lowercase(),
            );
            let (empirical_grade, granger_r2_gain) = causal_ev_map
                .get(&key)
                .map(|(g, r2)| (Some(g.clone()), Some(*r2)))
                .unwrap_or((None, None));
            edges_emp.push(EmpiricalCausalEdgeInput {
                from: cause,
                rel,
                to: effect,
                weight: w,
                unless_inhibitors: inh,
                empirical_grade,
                granger_r2_gain,
            });
        }
    }
    edges_emp
}

pub(super) async fn query_empirical_causal_context(
    client: &mut PgWireClient,
    like_lit: &str,
) -> EmpiricalCausalRuntimeContext {
    let edges = query_empirical_causal_edges(client, like_lit).await;
    let mut inhibitor_states: BTreeMap<String, Option<bool>> = BTreeMap::new();
    let mut observed_node_stress: BTreeMap<String, f64> = BTreeMap::new();

    let mut refs: BTreeSet<String> = BTreeSet::new();
    for e in &edges {
        if !e.from.trim().is_empty() {
            refs.insert(e.from.trim().to_string());
        }
        if !e.to.trim().is_empty() {
            refs.insert(e.to.trim().to_string());
        }
    }
    if !refs.is_empty() {
        let in_list: String = refs.iter().take(32).map(|r| pg_quote_literal(r)).collect::<Vec<_>>().join(", ");
        let prop_sql = format!(
            "SELECT COALESCE(properties->>'type', ''), COALESCE(properties::text, '{{}}') \
             FROM ontology_resource WHERE id IN ({in_list}) LIMIT 32"
        );
        if let Ok(Ok(qr)) = tokio::time::timeout(Duration::from_secs(2), client.simple_query(&prop_sql)).await {
            for row in qr.rows {
                let rtype = col_str(&row, 0);
                let raw = col_str(&row, 1);
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    let (_, inh_map) = crate::telemetry_concept_map::evaluate_resource_guards_from_json(&rtype, &v);
                    for (k, st) in inh_map {
                        inhibitor_states
                            .entry(k)
                            .and_modify(|cur| {
                                if *cur == Some(false) || st == Some(false) {
                                    *cur = Some(false);
                                } else if st == Some(true) {
                                    *cur = Some(true);
                                }
                            })
                            .or_insert(st);
                    }
                }
            }
        }
        let tel_sql = format!(
            "SELECT resource_id, metric_or_change_concept, value \
             FROM azure_telemetry_series \
             WHERE resource_id IN ({in_list}) AND valid_at >= NOW() - INTERVAL '24 hours' \
             ORDER BY valid_at DESC LIMIT 64"
        );
        if let Ok(Ok(qr)) = tokio::time::timeout(Duration::from_secs(2), client.simple_query(&tel_sql)).await {
            for row in qr.rows {
                let rid = col_str(&row, 0);
                let con = col_str(&row, 1);
                if let Ok(raw_v) = col_str(&row, 2).parse::<f64>() {
                    let stress = crate::telemetry_concept_map::normalize_metric_stress(&con, raw_v);
                    let lbl = short_resource_label(&rid);
                    observed_node_stress
                        .entry(lbl)
                        .and_modify(|v| {
                            if stress > *v {
                                *v = stress;
                            }
                        })
                        .or_insert(stress);
                }
            }
        }
    }

    EmpiricalCausalRuntimeContext {
        edges,
        inhibitor_states,
        observed_node_stress,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empirical_causal_tool_preserves_honest_grade_and_upgrades_when_verified() {
        let unverified = vec![EmpiricalCausalEdgeInput {
            from: String::from("vm-a"),
            rel: String::from("depends_on"),
            to: String::from("db-b"),
            weight: 0.75,
            unless_inhibitors: vec![String::from("zero_trust_nsg_guard")],
            empirical_grade: None,
            granger_r2_gain: None,
        }];
        let (_, _, _, s1) = run_causal_do_and_counterfactual_kernel_empirical("vm-a", &unverified, false);
        assert!(s1[0].contains("STRUCTURAL_TOPOLOGY_ONLY"));

        let verified = vec![EmpiricalCausalEdgeInput {
            from: String::from("vm-a"),
            rel: String::from("depends_on"),
            to: String::from("db-b"),
            weight: 0.75,
            unless_inhibitors: vec![String::from("zero_trust_nsg_guard")],
            empirical_grade: Some(String::from("temporal_granger_supported")),
            granger_r2_gain: Some(0.68),
        }];
        let (_, _, _, s2) = run_causal_do_and_counterfactual_kernel_empirical("vm-a", &verified, false);
        assert!(s2[0].contains("TEMPORAL_GRANGER_SUPPORTED"));

        // Hardening check: active observed inhibitor (`Some(true)`) must resolve uncertainty and inhibit propagation
        let mut active_inh = BTreeMap::new();
        active_inh.insert(String::from("zero_trust_nsg_guard"), Some(true));
        let (_, _, _, s3) = run_causal_do_and_counterfactual_kernel_empirical_with_context(
            "vm-a",
            &verified,
            &active_inh,
            &BTreeMap::new(),
            false,
        );
        assert!(s3[0].contains("unless_uncertain=0"), "active guard must clear uncertainty: {:?}", s3);
        assert!(s3[0].contains("effect=0.00"), "active guard must inhibit downstream propagation: {:?}", s3);
    }

    #[test]
    fn an_unknown_resource_or_a_missing_measurement_gives_no_result() {
        let edges = vec![EmpiricalCausalEdgeInput {
            from: String::from("/s/db"),
            rel: String::from("depends_on"),
            to: String::from("/s/App"),
            weight: 0.7,
            unless_inhibitors: Vec::new(),
            empirical_grade: None,
            granger_r2_gain: None,
        }];
        let run = run_causal_do_and_counterfactual_kernel_empirical;
        let (count, _, _, samples) = run("other", &edges, false);
        assert_eq!(count, 0);
        assert!(samples[0].contains("target_in_topology=false"), "{samples:?}");
        assert!(run("/s/db", &edges, false).3[0].contains("do(db=1.0) -> App"));
        assert!(run("", &edges, false).3[0].contains("do(db=1.0) -> App"));
        assert!(run("db", &edges, true).3[0].contains("held: no current measurement"));
    }

    #[test]
    fn empirical_causal_tool_handles_cyclic_live_topology_without_crashing() {
        let cyclic = vec![
            EmpiricalCausalEdgeInput {
                from: String::from("vnet-a"),
                rel: String::from("peered_with"),
                to: String::from("vnet-b"),
                weight: 0.80,
                unless_inhibitors: vec![String::from("zero_trust_nsg_guard")],
                empirical_grade: Some(String::from("temporal_granger_supported")),
                granger_r2_gain: Some(0.55),
            },
            EmpiricalCausalEdgeInput {
                from: String::from("vnet-b"),
                rel: String::from("peered_with"),
                to: String::from("vnet-a"),
                weight: 0.75,
                unless_inhibitors: vec![String::from("zero_trust_nsg_guard")],
                empirical_grade: Some(String::from("temporal_granger_supported")),
                granger_r2_gain: Some(0.50),
            },
        ];
        let (n2, _, _, s2) = run_causal_do_and_counterfactual_kernel_empirical("vnet-a", &cyclic, false);
        assert!(n2 >= 1 && s2[0].contains("Pearl Rung-2"), "cyclic Rung-2 failed: {s2:?}");
        let (n3, _, _, s3) = run_causal_do_and_counterfactual_kernel_empirical("vnet-a", &cyclic, true);
        assert!(n3 >= 2 && s3[0].contains("Pearl Rung-3") && s3[1].contains("Time-Unrolled Feedback Solver"), "cyclic Rung-3 failed: {s3:?}");
    }
}
