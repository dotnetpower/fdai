// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Recorded links around the resources of a question, for a turn that has no evidence plan.
//!
//! Only links that exist in the inventory are handed to the model. No probability, score or simulated
//! outcome is derived from them, because nothing measured stands behind such a number.

use super::*;
use std::collections::BTreeSet;

const MAX_LINKS_IN_PROMPT: usize = 60;

fn last_segment(id: &str) -> String {
    id.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("").chars().take(120).collect()
}

/// The links as evidence text, with the names that an answer may use because of them.
pub(super) fn recorded_links_block(graph: &Value) -> Option<(String, Vec<String>)> {
    let edges = graph.get("edges").and_then(Value::as_array)?;
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut lines: Vec<String> = Vec::new();
    for edge in edges {
        let text = |key: &str| edge.get(key).and_then(Value::as_str).unwrap_or("");
        let (from, to) = (last_segment(text("from_id")), last_segment(text("to_id")));
        if from.is_empty() || to.is_empty() {
            continue;
        }
        let line = format!("- {from} --{}--> {to}", text("link_type"));
        if !lines.contains(&line) {
            lines.push(line);
            names.extend([from, to]);
        }
    }
    if lines.is_empty() {
        return None;
    }
    let total = lines.len();
    lines.truncate(MAX_LINKS_IN_PROMPT);
    let cut = if total > lines.len() {
        format!(" (the first {} of {total})", lines.len())
    } else {
        String::new()
    };
    Some((
        format!(
            "[RECORDED LINKS]{cut}\nLinks stored in the inventory. A link shows that an effect is possible, not that it happened.\n{}",
            lines.join("\n")
        ),
        names.into_iter().collect(),
    ))
}

/// Reads the links around the resources that the question is about, when it asks how things hang together.
pub(super) async fn read_recorded_links(
    db: &crate::db::DbHandle,
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    tools: &AutonomousToolBundle,
    is_non_resource_focus: bool,
) -> Option<(String, Vec<String>)> {
    if req.mutation_blocked
        || is_clean_conversational_or_meta_prompt(&req.prompt)
        || !prompt_needs_preflight_multihop_graph(&req.prompt, None, tools, is_non_resource_focus)
    {
        return None;
    }
    let seeds = select_topology_seed_ids(&req.prompt, "", Some(ev), tools);
    if seeds.is_empty() {
        return None;
    }
    recorded_links_block(&query_multihop_ontology_graph(db, &seeds, 3).await)
}

/// Decides whether the expensive pre-flight 3-hop recursive ontology walk + empirical enrichment
/// (`query_multihop_ontology_graph`) is warranted for this turn.
/// Simple read-only inventory/list/summary queries and non-resource ledger focus queries (such as
/// detection-readiness, policy evaluation, HIL, code security, or audit items) already have complete
/// measured data from Step 2; running 2x 3-hop DB sweeps there adds 1.0-1.5s of latency with zero
/// topology edges.
#[must_use]
pub(super) fn prompt_needs_preflight_multihop_graph(
    prompt: &str,
    semantic_form: Option<&fdai_domain_core::conversation_grounding::SemanticQuestionForm>,
    tool_bundle: &AutonomousToolBundle,
    is_non_resource_focus: bool,
) -> bool {
    if tool_bundle.network_report.is_some() {
        return true;
    }
    let p_lc = prompt.to_ascii_lowercase();
    let explicit_topology_ask = prompt.contains("계통")
        || prompt.contains("의존")
        || prompt.contains("연결")
        || prompt.contains("파급")
        || prompt.contains("토폴로지")
        || prompt.contains("전파")
        || p_lc.contains("topology")
        || p_lc.contains("dependenc")
        || p_lc.contains("blast")
        || p_lc.contains("lineage")
        || p_lc.contains("propagat");
    if is_non_resource_focus {
        return explicit_topology_ask;
    }
    if semantic_form.is_some_and(|f| f.needs_inference || f.needs_forecast) {
        return true;
    }
    explicit_topology_ask
        || prompt.contains("영향")
        || prompt.contains("원인")
        || prompt.contains("인과")
        || prompt.contains("예측")
        || prompt.contains("상관")
        || p_lc.contains("causal")
        || p_lc.contains("root cause")
        || p_lc.contains("forecast")
        || p_lc.contains("correlat")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_listed_as_recorded_and_no_number_is_derived() {
        let graph = json!({"edges": [
            {"from_id": "scope/a/nic-a", "to_id": "scope/a/vm-a", "link_type": "attached_to"},
            {"from_id": "scope/a/nic-a", "to_id": "scope/a/vm-a", "link_type": "attached_to"},
            {"from_id": "", "to_id": "scope/a/vm-a", "link_type": "attached_to"}
        ]});
        let (text, names) = recorded_links_block(&graph).unwrap();
        assert_eq!(text.matches("--attached_to-->").count(), 1);
        assert_eq!(names, ["nic-a", "vm-a"]);
        assert!(!text.contains("0."));
        assert!(recorded_links_block(&json!({"edges": []})).is_none());
    }
}
