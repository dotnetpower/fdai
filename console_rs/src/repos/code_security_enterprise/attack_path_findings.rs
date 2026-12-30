// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Findings of the attack paths that lead from a code issue to a critical resource.

use super::*;

const RULE_PREFIX: &str = "code_security.attack_path.";
/// Paths that are kept as causal evidence.
const MAX_EVIDENCE_PATHS: usize = 16;

fn identifier(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '-' | ':' | '.'))
        .take(96)
        .collect()
}

/// The rule and resource of the finding that `path` opens.
fn finding_of(path: &ChainedAttackPathContract) -> Option<(String, &String)> {
    let cause = identifier(&path.rule_id);
    let target = path.node_chain.last().filter(|_| path.escalated_to_toxic_p0 && !cause.is_empty())?;
    Some((format!("{RULE_PREFIX}{cause}"), target))
}

/// Closes the open findings whose attack path no longer exists. A path is gone when its code issue
/// was followed again and led nowhere, or when no current scan lists the issue.
pub(super) async fn resolve_gone_attack_paths(
    db: &DbHandle,
    rep: &HotOntologySecurityReport,
    mut followed: BTreeSet<String>,
    (omitted, all_read): (&BTreeSet<String>, bool),
) {
    let source = &rep.calibration.topology_source;
    let whole_graph = !source.ends_with("_truncated") && !source.ends_with("_incomplete");
    if !db.mutations_allowed() || !whole_graph || rep.attack_paths.len() >= MAX_TOTAL_ATTACK_PATHS {
        return;
    }
    // An issue with the most paths can have others that are not listed.
    let mut unknown = omitted.clone();
    let mut paths_of: BTreeMap<&str, usize> = BTreeMap::new();
    for path in &rep.attack_paths {
        let count = paths_of.entry(&path.finding_id).or_default();
        *count += 1;
        if *count == MAX_PATHS_PER_FINDING {
            followed.remove(&path.finding_id);
            unknown.insert(path.finding_id.clone());
        }
    }
    let current = rep.attack_paths.iter().filter_map(finding_of);
    let all_read = if all_read { "TRUE" } else { "FALSE" };
    let gone = format!(
        "starts_with(rule_id, {}) AND rule_id || ' ' || resource_ref <> ALL ({}) \
           AND (details->>'finding_id' = ANY ({}) \
             OR ({all_read} AND details->>'finding_id' IS NOT NULL AND details->>'finding_id' <> ALL ({})))",
        pg_quote_literal(RULE_PREFIX),
        text_array_sql(&current.map(|(rule, target)| format!("{rule} {target}")).collect()),
        text_array_sql(&followed),
        text_array_sql(&unknown),
    );
    if let Err(err) = db.resolve_code_security_findings(&gone).await {
        eprintln!("code_security_finding_resolution_failed: {err}");
    }
}

fn text_array_sql(values: &BTreeSet<String>) -> String {
    let quoted: Vec<String> = values.iter().map(|value| pg_quote_literal(value)).collect();
    format!("ARRAY[{}]::text[]", quoted.join(", "))
}

pub(super) async fn project_attack_paths_to_canonical_ontology(
    db: &DbHandle,
    rep: &HotOntologySecurityReport,
    as_of_iso: &str,
) {
    if !db.mutations_allowed() || rep.attack_paths.is_empty() {
        return;
    }
    let mut sql = String::from("BEGIN;");
    for (index, p) in rep.attack_paths.iter().enumerate() {
        let cause = identifier(&p.rule_id);
        let effect = identifier(&p.crown_jewel_target);
        let r2 = p.effective_exposure_score.clamp(0.0, 1.0);
        if index < MAX_EVIDENCE_PATHS && !cause.is_empty() && !effect.is_empty() {
            sql.push_str(&format!(
                " INSERT INTO causal_edge_evidence (subscription_id, cause_concept, relation_type, effect_concept, evidence_grade, optimal_lag_seconds, granger_r2_gain, confounder_controlled, counterfactual_verified, evidence_cutoff, graph_digest) \
                  VALUES ('code-security', {}, 'attack_path_targets', {}, 'association_only', 0, 0.0000, FALSE, FALSE, {}::timestamptz, {}) \
                  ON CONFLICT (subscription_id, cause_concept, relation_type, effect_concept) DO UPDATE SET evidence_grade = 'association_only', granger_r2_gain = 0.0000, confounder_controlled = FALSE, counterfactual_verified = FALSE, evidence_cutoff = EXCLUDED.evidence_cutoff, graph_digest = EXCLUDED.graph_digest, updated_at = NOW();",
                pg_quote_literal(&cause),
                pg_quote_literal(&effect),
                pg_quote_literal(as_of_iso),
                pg_quote_literal(&p.path_id)
            ));
        }
        if let Some((finding_rule, target_res)) = finding_of(p) {
            let details_json = json!({
                "path_id": p.path_id,
                "finding_id": p.finding_id,
                "anchor_quality": p.anchor_quality,
                "effective_exposure_score": r2,
                "hop_count": p.hop_count,
                "execution_authority": false
            })
            .to_string();
            sql.push_str(&format!(
                " INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) \
                  SELECT {}, {}, 'critical', 'open', {}::jsonb, {}::timestamptz \
                  WHERE EXISTS (SELECT 1 FROM ontology_resource WHERE id = {}) \
                  AND NOT EXISTS (SELECT 1 FROM ontology_finding WHERE rule_id = {} AND resource_ref = {} AND state = 'open');",
                pg_quote_literal(&finding_rule),
                pg_quote_literal(target_res),
                pg_quote_literal(&details_json),
                pg_quote_literal(as_of_iso),
                pg_quote_literal(target_res),
                pg_quote_literal(&finding_rule),
                pg_quote_literal(target_res),
            ));
        }
    }
    sql.push_str(" COMMIT;");
    if let Err(err) = db.execute_code_security_finding_dml(&sql).await {
        eprintln!("code_security_finding_projection_failed: {err}");
    }
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    async fn state_of(db: &DbHandle) -> String {
        let sql = "SELECT string_agg(rule_id || ' ' || resource_ref || ' ' || state, ', ' ORDER BY rule_id, resource_ref) \
                   FROM ontology_finding";
        cell_str(&db.query_single_readonly(sql).await.expect("findings").rows[0], 0)
    }

    fn report(paths: &[(&str, &str)], source: &str) -> HotOntologySecurityReport {
        let mut report = discover_chained_attack_paths_with_calibration(&[], &[], &[], 0.14, 0, "test");
        report.calibration.topology_source = source.into();
        report.attack_paths = paths
            .iter()
            .map(|(finding, target)| ChainedAttackPathContract {
                finding_id: (*finding).into(),
                rule_id: "CWE-89".into(),
                path_id: format!("{finding}-{target}"),
                crown_jewel_target: (*target).into(),
                node_chain: vec!["scope-1/web".into(), (*target).into()],
                escalated_to_toxic_p0: true,
                ..Default::default()
            })
            .collect();
        report
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_finding_closes_only_when_its_path_is_known_to_be_gone() {
        let graph = TestGraph::create("attack_findings", &["kv secret-store", "db sql"], &[]).await;
        graph
            .run(
                "ALTER TABLE ontology_finding ADD details jsonb, ADD resolved_at timestamptz; \
                 CREATE TABLE causal_edge_evidence (subscription_id text, cause_concept text, relation_type text, \
                   effect_concept text, evidence_grade text, optimal_lag_seconds int, granger_r2_gain numeric, \
                   confounder_controlled bool, counterfactual_verified bool, evidence_cutoff timestamptz, \
                   graph_digest text, updated_at timestamptz, \
                   PRIMARY KEY (subscription_id, cause_concept, relation_type, effect_concept))",
            )
            .await;
        let db = graph.writable();
        let whole = "live_ontology_link_strict";
        let both = report(&[("f1", "scope-1/kv"), ("f2", "scope-1/db")], whole);
        project_attack_paths_to_canonical_ontology(&db, &both, "2026-12-26T00:00:00Z").await;
        let opened = state_of(&db).await;

        let ids = |ids: &[&str]| ids.iter().map(|id| (*id).to_string()).collect::<BTreeSet<_>>();
        let mut kept = Vec::new();
        for (source, followed, omitted, all_read) in [
            // The graph was not read in full.
            ("live_ontology_link_strict_truncated", ids(&["f1", "f2"]), ids(&[]), true),
            ("live_ontology_link_strict_incomplete", ids(&["f1", "f2"]), ids(&[]), true),
            // The issues were not followed, and may still exist.
            (whole, ids(&[]), ids(&[]), false),
            (whole, ids(&[]), ids(&["f1", "f2"]), true),
        ] {
            resolve_gone_attack_paths(&db, &report(&[], source), followed, (&omitted, all_read)).await;
            kept.push(state_of(&db).await);
        }
        // f1 was followed and still leads to the vault; f2 was followed and leads nowhere.
        let one = report(&[("f1", "scope-1/kv")], whole);
        resolve_gone_attack_paths(&db, &one, ids(&["f1", "f2"]), (&ids(&[]), false)).await;
        let after_change = state_of(&db).await;
        // No scan lists f1 any more.
        resolve_gone_attack_paths(&db, &report(&[], whole), ids(&[]), (&ids(&[]), true)).await;
        let after_fix = state_of(&db).await;
        graph.remove().await;

        let rule = "code_security.attack_path.CWE-89";
        assert_eq!(opened, format!("{rule} scope-1/db open, {rule} scope-1/kv open"));
        assert!(kept.iter().all(|state| *state == opened), "{kept:?}");
        assert_eq!(after_change, format!("{rule} scope-1/db resolved, {rule} scope-1/kv open"));
        assert_eq!(after_fix, format!("{rule} scope-1/db resolved, {rule} scope-1/kv resolved"));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn only_the_newest_scan_of_a_source_lists_current_issues() {
        let graph = TestGraph::create("scan_signals", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text, value jsonb, updated_at timestamptz); \
                 CREATE TABLE code_security_scan_run (repo_id text, issues_json jsonb, coverage_complete bool, \
                   coverage_receipt jsonb, started_at timestamptz); \
                 INSERT INTO code_security_scan_run VALUES \
                   ('app', '[{\"issue_id\": \"fixed\"}]', true, '{}', '2026-12-01'), \
                   ('app', '[{\"issue_id\": \"open\"}]', true, '{}', '2026-12-02'), \
                   ('app', '[{\"issue_id\": \"image\"}]', true, '{\"image_target\": \"r/app:1\"}', '2026-12-01'), \
                   ('app', '[{\"issue_id\": \"sarif\"}]', true, '{\"sarif_import\": {\"tool_name\": \"X\"}}', '2026-12-01')",
            )
            .await;
        let whole = read_security_finding_signals(&graph.db).await;
        graph.run("INSERT INTO code_security_scan_run VALUES ('app', '[]', false, '{}', '2026-12-03')").await;
        let partial = read_security_finding_signals(&graph.db).await;
        graph.remove().await;

        let ids = |read: &CodeFindings| read.signals.iter().map(|s| s.finding_id.clone()).collect::<BTreeSet<_>>();
        assert_eq!(ids(&whole).into_iter().collect::<Vec<_>>(), ["image", "open", "sarif"]);
        assert!(whole.all_read && whole.omitted.is_empty());
        assert!(!partial.all_read);
    }
}
