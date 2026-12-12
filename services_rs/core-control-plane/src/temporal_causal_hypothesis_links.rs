//! SRP Submodule `temporal_causal_hypothesis_links`:
//! Distills empirically evaluated causal verdicts into zero-orphan first-class
//! `CausalHypothesis` ontology nodes linked to real resources via canonical
//! `evidence_supports_hypothesis` (verified) or `evidence_refutes_hypothesis`
//! (confounded / reverse-direction dominated) edges.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::temporal_causal::{CausalEvidenceGrade, TemporalCausalVerdict};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HypothesisLinkDisposition {
    Supported,
    Refuted,
    SkipInsufficient,
}

#[must_use]
pub fn classify_hypothesis_disposition(verdict: &TemporalCausalVerdict) -> HypothesisLinkDisposition {
    match verdict.grade {
        CausalEvidenceGrade::TemporalGrangerSupported
        | CausalEvidenceGrade::QuasiExperimental
        | CausalEvidenceGrade::InterventionalVerified => HypothesisLinkDisposition::Supported,
        CausalEvidenceGrade::Confounded => HypothesisLinkDisposition::Refuted,
        CausalEvidenceGrade::AssociationOnly
            if verdict.reverse_granger_r2_gain > verdict.forward_granger_r2_gain + 0.05 =>
        {
            HypothesisLinkDisposition::Refuted
        }
        _ => HypothesisLinkDisposition::SkipInsufficient,
    }
}

#[must_use]
pub fn build_hypothesis_with_link_sql(
    sub_id: &str,
    verdict: &TemporalCausalVerdict,
    grade_str: &str,
    now_iso: &str,
) -> Option<(String, HypothesisLinkDisposition)> {
    build_hypothesis_with_resource_links_sql(sub_id, verdict, grade_str, now_iso, None, None)
}

/// Distills a verified/refuted causal verdict into a zero-orphan `CausalHypothesis` node linked
/// strictly to the actual cause/effect resources (`cause_resource_id`, `effect_resource_id`) when
/// present, and NEVER crosses subscription boundaries via fallback anchors.
#[must_use]
pub fn build_hypothesis_with_resource_links_sql(
    sub_id: &str,
    verdict: &TemporalCausalVerdict,
    grade_str: &str,
    now_iso: &str,
    cause_resource_id: Option<&str>,
    effect_resource_id: Option<&str>,
) -> Option<(String, HypothesisLinkDisposition)> {
    let disp = classify_hypothesis_disposition(verdict);
    if disp == HypothesisLinkDisposition::SkipInsufficient {
        return None;
    }
    let link_type = match disp {
        HypothesisLinkDisposition::Supported => "evidence_supports_hypothesis",
        HypothesisLinkDisposition::Refuted => "evidence_refutes_hypothesis",
        HypothesisLinkDisposition::SkipInsufficient => return None,
    };
    let clean_cause_rid = cause_resource_id.map(str::trim).filter(|s| !s.is_empty());
    let clean_effect_rid = effect_resource_id.map(str::trim).filter(|s| !s.is_empty());
    let hyp_scope_tag = clean_cause_rid
        .map(|r| r.rsplit('/').next().unwrap_or(r))
        .unwrap_or(sub_id);
    let hyp_id = format!(
        "hyp:causal:{}:{}:{}:{}",
        sub_id.chars().take(24).collect::<String>(),
        hyp_scope_tag.chars().take(24).collect::<String>(),
        verdict.cause_concept.chars().take(36).collect::<String>(),
        verdict.effect_concept.chars().take(36).collect::<String>(),
    );
    let props = json!({
        "name": format!("{} -> {}", verdict.cause_concept, verdict.effect_concept),
        "cause_concept": verdict.cause_concept,
        "effect_concept": verdict.effect_concept,
        "cause_resource_id": clean_cause_rid,
        "effect_resource_id": clean_effect_rid,
        "evidence_grade": grade_str,
        "disposition": match disp {
            HypothesisLinkDisposition::Supported => "supported",
            HypothesisLinkDisposition::Refuted => "refuted",
            HypothesisLinkDisposition::SkipInsufficient => "insufficient",
        },
        "forward_granger_r2_gain": verdict.forward_granger_r2_gain,
        "reverse_granger_r2_gain": verdict.reverse_granger_r2_gain,
        "optimal_lag_steps": verdict.optimal_lag_steps,
        "confounder_controlled": !verdict.confounder_blocked,
        "evidence_cutoff": now_iso,
        "execution_authority": false,
        "self_reward": 0.0,
    });
    let hid_q = pg_quote_literal(&hyp_id);
    let props_q = pg_quote_literal(&props.to_string());
    let lt_q = pg_quote_literal(link_type);
    let sub_prefix_like = pg_quote_literal(&format!("{}%", sub_id.chars().take(24).collect::<String>()));

    let mut exact_targets: Vec<String> = Vec::new();
    if let Some(cr) = clean_cause_rid {
        exact_targets.push(pg_quote_literal(cr));
    }
    if let Some(er) = clean_effect_rid {
        let eq = pg_quote_literal(er);
        if !exact_targets.contains(&eq) {
            exact_targets.push(eq);
        }
    }

    let anchors_cte = if !exact_targets.is_empty() {
        format!(
            "exact_anchors AS ( \
                 SELECT id FROM ontology_resource \
                 WHERE id IN ({}) \
             ), fallback_anchor AS ( \
                 SELECT id FROM ontology_resource \
                 WHERE object_type = 'Resource' AND id LIKE {sub_prefix_like} \
                 ORDER BY updated_at DESC LIMIT 1 \
             ), anchors AS ( \
                 SELECT id FROM exact_anchors \
                 UNION \
                 SELECT id FROM fallback_anchor WHERE NOT EXISTS (SELECT 1 FROM exact_anchors) \
             )",
            exact_targets.join(", ")
        )
    } else {
        format!(
            "anchors AS ( \
                 SELECT id FROM ontology_resource \
                 WHERE object_type = 'Resource' AND id LIKE {sub_prefix_like} \
                 ORDER BY updated_at DESC LIMIT 1 \
             )"
        )
    };

    let sql = format!(
        "WITH {anchors_cte}, up_hyp AS ( \
             INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
             SELECT {hid_q}, 'CausalHypothesis', {props_q}::jsonb, NOW(), NOW() \
             FROM (SELECT 1 FROM anchors LIMIT 1) _guard \
             ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties, updated_at = NOW() \
             RETURNING id \
         ) \
         INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
         SELECT {lt_q}, anchors.id, up_hyp.id, '{{}}'::jsonb \
         FROM anchors, up_hyp \
         ON CONFLICT (from_id, link_type, to_id) DO NOTHING"
    );
    Some((sql, disp))
}

pub async fn persist_causal_hypothesis_with_link(
    client: &mut PgWireClient,
    sub_id: &str,
    verdict: &TemporalCausalVerdict,
    grade_str: &str,
    now_iso: &str,
) -> Option<HypothesisLinkDisposition> {
    persist_causal_hypothesis_with_resource_links(client, sub_id, verdict, grade_str, now_iso, None, None).await
}

pub async fn persist_causal_hypothesis_with_resource_links(
    client: &mut PgWireClient,
    sub_id: &str,
    verdict: &TemporalCausalVerdict,
    grade_str: &str,
    now_iso: &str,
    cause_resource_id: Option<&str>,
    effect_resource_id: Option<&str>,
) -> Option<HypothesisLinkDisposition> {
    let (sql, disp) = build_hypothesis_with_resource_links_sql(
        sub_id,
        verdict,
        grade_str,
        now_iso,
        cause_resource_id,
        effect_resource_id,
    )?;
    if client.simple_query(&sql).await.is_ok() {
        Some(disp)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hypothesis_disposition_separates_supported_refuted_and_insufficient_with_zero_orphan_link_sql() {
        let mut v = TemporalCausalVerdict {
            cause_concept: String::from("cpu_spike"),
            effect_concept: String::from("latency_p95"),
            forward_granger_r2_gain: 0.55,
            reverse_granger_r2_gain: 0.08,
            grade: CausalEvidenceGrade::TemporalGrangerSupported,
            ..TemporalCausalVerdict::default()
        };
        let (sql_sup, disp_sup) =
            build_hypothesis_with_link_sql("scope-1", &v, "temporal_granger_supported", "2026-12-09T00:00:00Z")
                .unwrap();
        assert_eq!(disp_sup, HypothesisLinkDisposition::Supported);
        assert!(sql_sup.contains("evidence_supports_hypothesis"));
        assert!(sql_sup.contains("WITH anchors AS"));
        assert!(!sql_sup.contains("OR id IS NOT NULL"));

        let (sql_exact, _) = build_hypothesis_with_resource_links_sql(
            "scope-1",
            &v,
            "temporal_granger_supported",
            "2026-12-09T00:00:00Z",
            Some("scope-1/vm-a"),
            Some("scope-1/db-b"),
        )
        .unwrap();
        assert!(sql_exact.contains("exact_anchors"));
        assert!(sql_exact.contains("scope-1/vm-a"));
        assert!(sql_exact.contains("scope-1/db-b"));

        v.grade = CausalEvidenceGrade::Confounded;
        let (sql_ref, disp_ref) =
            build_hypothesis_with_link_sql("scope-1", &v, "confounded", "2026-12-09T00:00:00Z")
                .unwrap();
        assert_eq!(disp_ref, HypothesisLinkDisposition::Refuted);
        assert!(sql_ref.contains("evidence_refutes_hypothesis"));

        v.grade = CausalEvidenceGrade::InsufficientEvidence;
        assert!(build_hypothesis_with_link_sql("scope-1", &v, "insufficient_evidence", "2026-12-09T00:00:00Z").is_none());
    }
}
