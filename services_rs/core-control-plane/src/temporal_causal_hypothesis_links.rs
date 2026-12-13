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
    let disp = classify_hypothesis_disposition(verdict);
    if disp == HypothesisLinkDisposition::SkipInsufficient {
        return None;
    }
    let link_type = match disp {
        HypothesisLinkDisposition::Supported => "evidence_supports_hypothesis",
        HypothesisLinkDisposition::Refuted => "evidence_refutes_hypothesis",
        HypothesisLinkDisposition::SkipInsufficient => return None,
    };
    let hyp_id = format!(
        "hyp:causal:{}:{}:{}",
        sub_id.chars().take(24).collect::<String>(),
        verdict.cause_concept.chars().take(40).collect::<String>(),
        verdict.effect_concept.chars().take(40).collect::<String>(),
    );
    let props = json!({
        "name": format!("{} -> {}", verdict.cause_concept, verdict.effect_concept),
        "cause_concept": verdict.cause_concept,
        "effect_concept": verdict.effect_concept,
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
    // Insert CausalHypothesis ONLY when at least one anchor resource exists, and link immediately (0 orphans)
    let sql = format!(
        "WITH anchor AS ( \
             SELECT id FROM ontology_resource \
             WHERE object_type = 'Resource' AND (id LIKE {sub_prefix_like} OR id IS NOT NULL) \
             ORDER BY CASE WHEN id LIKE {sub_prefix_like} THEN 0 ELSE 1 END, updated_at DESC \
             LIMIT 1 \
         ), up_hyp AS ( \
             INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
             SELECT {hid_q}, 'CausalHypothesis', {props_q}::jsonb, NOW(), NOW() \
             FROM anchor \
             ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties, updated_at = NOW() \
             RETURNING id \
         ) \
         INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
         SELECT {lt_q}, anchor.id, up_hyp.id, '{{}}'::jsonb \
         FROM anchor, up_hyp \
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
    let (sql, disp) = build_hypothesis_with_link_sql(sub_id, verdict, grade_str, now_iso)?;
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
        assert!(sql_sup.contains("WITH anchor AS"));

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
