// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stores the results of one causal pass: every row of `causal_edge_evidence`, and a
//! `CausalHypothesis` with the measurement that supports or refutes it for each decided pair of
//! resources.

use crate::telemetry_concept_map::canonical_sha256_graph_digest;
use crate::temporal_causal_pairs::Judged;
use fdai_domain_core::ontology_catalog::sha256_prefixed;
use fdai_domain_core::temporal_causal::{CausalEvidenceGrade, TemporalCausalVerdict};
use fdai_http_runtime::pg_adapter::temporal_causal_pg::{
    build_upsert_causal_edge_evidence_sql, CausalEdgeEvidenceRecord,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const METHOD: &str = "lagged-regression/2";

pub(crate) fn grade_slug(grade: CausalEvidenceGrade) -> &'static str {
    match grade {
        CausalEvidenceGrade::InsufficientEvidence => "insufficient_evidence",
        CausalEvidenceGrade::AssociationOnly => "association_only",
        CausalEvidenceGrade::Confounded => "confounded",
        CausalEvidenceGrade::TemporalGrangerSupported => "temporal_granger_supported",
        CausalEvidenceGrade::QuasiExperimental => "quasi_experimental",
        CausalEvidenceGrade::InterventionalVerified => "interventional_verified",
    }
}

/// The link that a verdict gives its hypothesis, or `None` when it decides nothing.
fn decision(verdict: &TemporalCausalVerdict) -> Option<&'static str> {
    match verdict.grade {
        CausalEvidenceGrade::TemporalGrangerSupported
        | CausalEvidenceGrade::QuasiExperimental
        | CausalEvidenceGrade::InterventionalVerified => Some("evidence_supports_hypothesis"),
        CausalEvidenceGrade::Confounded => Some("evidence_refutes_hypothesis"),
        CausalEvidenceGrade::AssociationOnly
            if verdict.reverse_granger_r2_gain > verdict.forward_granger_r2_gain + 0.05 =>
        {
            Some("evidence_refutes_hypothesis")
        }
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct Stored {
    pub(crate) edges: usize,
    pub(crate) hypotheses: usize,
}

/// The graph ids of resources, by their lower case form.
async fn graph_ids(
    client: &mut PgWireClient,
    judged: &[Judged],
) -> Result<BTreeMap<String, String>, String> {
    let wanted: BTreeSet<String> = judged
        .iter()
        .filter(|j| decision(&j.verdict).is_some())
        .filter_map(|j| j.pair.resources.as_ref())
        .flat_map(|(cause, effect)| [cause.to_ascii_lowercase(), effect.to_ascii_lowercase()])
        .collect();
    if wanted.is_empty() {
        return Ok(BTreeMap::new());
    }
    let list = wanted.iter().map(|id| pg_quote_literal(id)).collect::<Vec<_>>().join(", ");
    let found = client
        .simple_query(&format!(
            "SELECT id FROM ontology_resource WHERE object_type = 'Resource' AND lower(id) IN ({list})"
        ))
        .await?;
    let ids = found.rows.into_iter().filter_map(|row| row.into_iter().next().flatten());
    Ok(ids.map(|id| (id.to_ascii_lowercase(), id)).collect())
}

/// Replaces the stored results of the last pass in one transaction, so that a relation that is no
/// longer found does not stay as evidence. `judged` is sorted, the strongest result first.
pub(crate) async fn store_results(
    client: &mut PgWireClient,
    judged: &[Judged],
    now_iso: &str,
) -> Result<Stored, String> {
    let ids = graph_ids(client, judged).await?;
    let mut stored = Stored::default();
    let mut writes = vec![String::from(
        "DELETE FROM causal_edge_evidence WHERE relation_type IN \
         ('temporal_causes', 'cross_domain_temporal_causes', 'topology_temporal_causes')",
    )];
    let (mut nodes, mut links) = (Vec::new(), Vec::new());
    let (mut rows, mut hypotheses) = (BTreeSet::new(), BTreeSet::new());
    for Judged { pair, verdict } in judged {
        let key = &pair.key;
        let graph_digest = canonical_sha256_graph_digest(&pair.graph);
        let record = CausalEdgeEvidenceRecord {
            subscription_id: key.subscription.clone(),
            cause_concept: key.cause.clone(),
            relation_type: key.relation.to_string(),
            effect_concept: key.effect.clone(),
            evidence_grade: grade_slug(verdict.grade).to_string(),
            optimal_lag_seconds: verdict.lag_seconds(),
            granger_r2_gain: verdict.forward_granger_r2_gain.clamp(0.0, 1.0),
            confounder_controlled: verdict.confounders_controlled(),
            counterfactual_verified: false,
            evidence_cutoff_iso: now_iso.to_string(),
            graph_digest: graph_digest.clone(),
        };
        // The table has one row for each relation in a subscription, so the strongest result gets it.
        if rows.insert(key) {
            // A resource name that the table does not accept cannot be stored.
            let Ok(sql) = build_upsert_causal_edge_evidence_sql(&record) else { continue };
            writes.push(sql);
            stored.edges += 1;
        }

        let Some((link, (cause, effect))) = decision(&verdict).zip(pair.resources.as_ref()) else { continue };
        let id = |resource: &String| ids.get(&resource.to_ascii_lowercase());
        let (Some(cause), Some(effect)) = (id(cause), id(effect)) else { continue };
        let (cause_concept, effect_concept) = (&verdict.cause_concept, &verdict.effect_concept);
        let digest = sha256_prefixed(
            format!("{}|{cause}|{cause_concept}|{effect}|{effect_concept}", key.subscription).as_bytes(),
        );
        let tail = digest.trim_start_matches("sha256:").chars().take(24).collect::<String>();
        let (hypothesis, evidence) = (format!("hyp:causal:{tail}"), format!("ev:causal:{tail}"));
        // Telemetry may name one resource in two spellings.
        if !hypotheses.insert(hypothesis.clone()) {
            continue;
        }
        let supported = link == "evidence_supports_hypothesis";
        let measurement = json!({
            "forward_gain": verdict.forward_granger_r2_gain,
            "reverse_gain": verdict.reverse_granger_r2_gain,
            "p_value": verdict.p_value,
            "lag_seconds": verdict.lag_seconds(),
            "samples": verdict.aligned_samples,
            "reason": verdict.reason_code,
            "cutoff": now_iso,
        });
        nodes.push((
            hypothesis.clone(),
            "CausalHypothesis",
            json!({
                "id": hypothesis,
                "name": format!("{cause_concept} -> {effect_concept}"),
                "incident_id": "none",
                "status": if supported { "supported" } else { "refuted" },
                "cause_ref": cause,
                "effect_ref": effect,
                "mechanism": format!("{cause_concept} -> {effect_concept}"),
                "evidence_grade": grade_slug(verdict.grade),
                "confidence": if supported { verdict.forward_granger_r2_gain } else { 0.0 },
                "ambiguity": verdict.unmeasured_confounders.len(),
                "graph_revision": graph_digest,
                "evidence_cutoff": now_iso,
                "method_version": METHOD,
                "created_at": now_iso,
            }),
        ));
        nodes.push((
            evidence.clone(),
            "EvidenceArtifact",
            json!({
                "id": evidence,
                "name": format!("{cause_concept} -> {effect_concept}"),
                "kind": "telemetry_comparison",
                "uri": format!("postgres://causal_edge_evidence/{tail}"),
                "sha256": sha256_prefixed(measurement.to_string().as_bytes()),
                "status": "verified",
                "classification": "internal",
                "captured_at": now_iso,
                "measurement": measurement,
            }),
        ));
        links.push((evidence.clone(), link, hypothesis));
        for resource in BTreeSet::from([cause, effect]) {
            links.push((evidence.clone(), "evidence_concerns_resource", resource.clone()));
        }
        stored.hypotheses += 1;
    }

    // Earlier releases linked resources straight to a hypothesis and stored a second one for each
    // diagnosis. Neither is written again, so they leave with whatever this pass did not find.
    let kept_nodes = nodes.iter().map(|(id, _, _)| pg_quote_literal(id)).collect::<Vec<_>>().join(", ");
    let kept_links = links
        .iter()
        .map(|(from, link, to)| {
            format!("({}, {}, {})", pg_quote_literal(from), pg_quote_literal(link), pg_quote_literal(to))
        })
        .collect::<Vec<_>>()
        .join(", ");
    let ours = |column: &str| {
        format!("({column} LIKE 'hyp:causal:%' OR {column} LIKE 'ev:causal:%' OR {column} LIKE 'rca:two-layer:%')")
    };
    let other_links = if links.is_empty() {
        String::new()
    } else {
        format!(" AND (from_id, link_type, to_id) NOT IN ({kept_links})")
    };
    let other_nodes = if nodes.is_empty() { String::new() } else { format!(" AND id NOT IN ({kept_nodes})") };
    writes.push(format!(
        "DELETE FROM ontology_link WHERE ({} OR {}){other_links}",
        ours("from_id"),
        ours("to_id")
    ));
    writes.push(format!("DELETE FROM ontology_resource WHERE {}{other_nodes}", ours("id")));
    if !nodes.is_empty() {
        let values = nodes
            .iter()
            .map(|(id, kind, props)| node_row_sql(id, kind, props))
            .collect::<Vec<_>>()
            .join(", ");
        // The hypothesis keeps the time when it was first made.
        writes.push(format!(
            "INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) VALUES {values} \
             ON CONFLICT (id) DO UPDATE SET updated_at = NOW(), properties = EXCLUDED.properties || \
             CASE WHEN ontology_resource.properties ? 'created_at' \
             THEN jsonb_build_object('created_at', ontology_resource.properties->'created_at') ELSE '{{}}'::jsonb END"
        ));
        writes.push(format!(
            "INSERT INTO ontology_link (from_id, link_type, to_id) VALUES {kept_links} \
             ON CONFLICT (from_id, link_type, to_id) DO NOTHING"
        ));
    }
    // PostgreSQL runs the statements of one query in one transaction.
    client.simple_query(&writes.join("; ")).await?;
    Ok(stored)
}

fn node_row_sql(id: &str, kind: &str, props: &dyn std::fmt::Display) -> String {
    format!(
        "({}, {}, {}::jsonb, NOW(), NOW())",
        pg_quote_literal(id),
        pg_quote_literal(kind),
        pg_quote_literal(&props.to_string())
    )
}
