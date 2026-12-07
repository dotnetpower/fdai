//! Regression tests covering HOLE-08, HOLE-09, and HOLE-10 (fail-closed verification status,
//! ontology snapshot staleness warning injection, and compound IAM + absent Azure resource proof).

use super::*;

#[test]
pub(super) fn stale_snapshot_warning_triggers_above_15m_and_stays_quiet_when_fresh() {
    let snap = "2026-12-07T00:00:00Z";
    let base_now = 1_796_601_600_i64;

    assert!(compute_snapshot_staleness_warning(snap, base_now + 300, false).is_none());
    assert!(compute_snapshot_staleness_warning(snap, base_now + 900, false).is_none());

    let warn_ko = compute_snapshot_staleness_warning(snap, base_now + 45 * 60, false);
    assert!(warn_ko.as_deref().is_some_and(|w| {
        w.contains("[STALE_EVIDENCE_WARNING:")
            && w.contains("snapshot_age_minutes=45")
            && w.contains("지연(15분 초과)")
    }));

    let warn_en = compute_snapshot_staleness_warning(snap, base_now + 26 * 3600, true);
    assert!(warn_en.as_deref().is_some_and(|w| {
        w.contains("SEVERE (>24h)") && w.contains("snapshot_age_minutes=1560")
    }));

    assert!(
        compute_snapshot_staleness_warning("2026-12-07T09:00:00+09:00", base_now + 300, false)
            .is_none()
    );
    let warn_kst =
        compute_snapshot_staleness_warning("2026-12-07T09:00:00+09:00", base_now + 30 * 60, false);
    assert!(warn_kst
        .as_deref()
        .is_some_and(|w| w.contains("snapshot_age_minutes=30")));
}

#[test]
pub(super) fn compound_iam_and_absent_azure_resource_preserves_absence_proof_receipt() {
    let req = parse_stream_request(&json!({
        "prompt": "현재 구독의 RBAC 역할 할당 현황과 Cosmos DB 리소스 목록을 알려줘"
    }));
    let mut ev = ChatDbEvidence::default();
    ev.resources_total = 42;
    ev.rbac_identity.total_role_assignments = 8;

    let form = SemanticQuestionForm {
        normalized_question: req.prompt.clone(),
        goal: String::from("inspect_iam_and_cosmos"),
        is_operational: true,
        needs_inference: false,
        needs_forecast: false,
        requested_concepts: vec![String::from("cosmosdb"), String::from("rbac")],
        matched_catalog_types: vec![],
        absent_catalog_types: vec![String::from("microsoft.documentdb/databaseaccounts")],
        related_observed_types: vec![String::from("storage.account")],
        ..Default::default()
    };

    let (ctx, _v_ctx, v_in, _fc_md) =
        build_epistemic_and_verification_payload(&req, &ev, Some(&form), None, &[], None);
    assert!(
        ctx.contains("[VERIFIED ABSENCE RECEIPT]") || ctx.contains("0건"),
        "compound IAM + absent Azure resource query must preserve AbsenceProofReceipt; got:\n{}",
        &ctx[..ctx.len().min(600)]
    );
    assert!(
        v_in.absence_verified,
        "v_in.absence_verified must remain true when an explicit Azure resource type is absent even alongside RBAC"
    );

    // OPT-05 & OPT-06: Stale snapshot propagates into VClaimInput.snapshot_stale, verification_context, and Observation Freshness
    let mut ev_stale = ChatDbEvidence::default();
    ev_stale.resources_total = 10;
    ev_stale.newest_resource_updated_at = String::from("2020-01-01T00:00:00Z");
    let req_stale = parse_stream_request(&json!({ "prompt": "현재 구독 리소스 상태 알려줘" }));
    let (ctx_s, v_ctx_s, v_in_s, _fc_s) =
        build_epistemic_and_verification_payload(&req_stale, &ev_stale, None, None, &[], None);
    assert!(v_in_s.snapshot_stale);
    assert!(v_in_s.snapshot_age_minutes.is_some_and(|m| m > 15));
    assert_eq!(v_ctx_s["snapshot_stale"], true);
    assert!(ctx_s.contains("freshness_status=severe_stale"));

    // W3-03: T0 deterministic DB reply helper appends freshness notice on stale snapshots and stays idempotent
    let mut t0_body = String::from("### 온톨로지 · 운영 현황 요약\n전체 리소스 10건");
    append_stale_snapshot_banner_if_needed(&mut t0_body, "2020-01-01T00:00:00Z", "", false);
    assert!(t0_body.contains("지연된 온톨로지 스냅샷"));
    let len_after_first = t0_body.len();
    append_stale_snapshot_banner_if_needed(&mut t0_body, "2020-01-01T00:00:00Z", "", false);
    assert_eq!(t0_body.len(), len_after_first, "banner append must be idempotent");
}
