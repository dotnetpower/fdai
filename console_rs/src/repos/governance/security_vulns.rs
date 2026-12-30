// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Submodule `security_vulns` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::*;

pub async fn fetch_security_governance_posture(db: &DbHandle) -> Value {
    let (effective, cs) = tokio::join!(
        load_effective_cve_catalog_async(db),
        load_code_security_governance_async(),
    );
    let msrc = &effective.catalog;

    let (rules_res, proj_rt, unknown_val) = tokio::join!(
        load_rule_catalog_snapshot(db),
        fetch_msrc_projection_and_runtime_cves(db),
        fetch_security_unknown_vulns(db),
    );

    let rules_db_ok = rules_res.is_ok();
    let (
        total_rules,
        sec_rules,
        active_sec_rules,
        kube_bench_cnt,
        azure_policy_cnt,
        mcsb_rules_cnt,
    ) = rules_res
        .ok()
        .map(|s| {
            (
                s.details_total as i64,
                s.details_security_cnt,
                s.details_active_security_cnt,
                s.details_kube_bench_cnt,
                s.details_azure_policy_cnt,
                s.details_mcsb_cnt,
            )
        })
        .unwrap_or((0, 0, 0, 0, 0, 0));

    let (_msrc_proj_cnt, runtime_cves, rt_db_ok) = proj_rt;
    let db_available = rules_db_ok || rt_db_ok;
    let db_status = if db_available {
        "measured"
    } else {
        "not-measured"
    };
    let msrc_runtime_matched = msrc
        .cves
        .iter()
        .filter(|c| runtime_cves.contains(&c.cve_id))
        .count() as u64;
    let hypothesis_count = unknown_val
        .pointer("/confidence_ladder/unknown_hypothesis_separate_total")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let wilson_lb95 = wilson_assurance_lb95(sec_rules.max(0) as u64, total_rules.max(0) as u64);
    let sec_share_ratio =
        security_coverage_ratio(sec_rules.max(0) as u64, total_rules.max(0) as u64);
    let kst_audit_date = format_kst_ymd_date(now_unix_secs());

    let assurance = SecurityGovernanceAssurance {
        total_cves: msrc.cves.len() as u64,
        exploited_cves: msrc.exploited_count as u64,
        runtime_matched_cves: msrc_runtime_matched,
        unknown_lens_count: cs.lenses.len() as u64,
        hypothesis_count,
        wilson_lb95: (wilson_lb95 * 1000.0).round() / 1000.0,
    };

    json!({
        "measurement_status": "measured",
        "db_measurement_status": db_status,
        "runtime_metrics_available": db_available,
        "loaded_at_unix": msrc.loaded_at_unix,
        "source": if db_available { "governance-security-unified" } else { "governance-security-catalog-only" },
        "audit_date_kst": kst_audit_date,
        "security_assurance": assurance,
        "security_rules": {
            "total_rules": if rules_db_ok { json!(total_rules) } else { Value::Null },
            "security_rules_total": if rules_db_ok { json!(sec_rules) } else { Value::Null },
            "security_rules_share_pct": if rules_db_ok { json!((sec_share_ratio * 1000.0).round() / 10.0) } else { Value::Null },
            "security_rules_active": if rules_db_ok { json!(active_sec_rules) } else { Value::Null },
            "security_rules_collected": if rules_db_ok { json!((sec_rules - active_sec_rules).max(0)) } else { Value::Null },
            "kube_bench_rules": if rules_db_ok { json!(kube_bench_cnt) } else { Value::Null },
            "azure_policy_rules": if rules_db_ok { json!(azure_policy_cnt) } else { Value::Null },
            "mcsb_linked_rules": if rules_db_ok { json!(mcsb_rules_cnt) } else { Value::Null },
            "subscription_shield_rules": {
                "rule_set_id": "subscription-security.ironclad",
                "total": load_subscription_security_operational_rules().len(),
                "exemptable_count": load_subscription_security_operational_rules().iter().filter(|r| r.exemption_allowed).count()
            }
        },
        "msrc_csaf": {
            "source_revision": msrc.source_revision,
            "total_cves": msrc.cves.len(),
            "total_advisories": msrc.total_advisories,
            "urgent_advisories_count": msrc.cves.iter().filter(|c| is_urgent_msrc_advisory(c, &runtime_cves)).count() + runtime_cves.len().saturating_sub(msrc_runtime_matched.try_into().unwrap()),
            "exploited_count": msrc.exploited_count,
            "publicly_disclosed_count": msrc.publicly_disclosed_count,
            "critical_count": msrc.critical_count,
            "high_count": msrc.high_count,
            "medium_count": msrc.medium_count,
            "low_count": msrc.low_count,
            "product_mapping_count": msrc.product_mapping_count,
            "runtime_detected_unique_cves": if rt_db_ok { json!(runtime_cves.len()) } else { Value::Null },
            "runtime_msrc_crosswalk_matched": if rt_db_ok { json!(msrc_runtime_matched) } else { Value::Null },
            "live_feed_sync": effective.live_meta
        },
        "unknown_vulnerability_governance": unknown_val
    })
}

// ============================================================================
// Full-Node Ontology Data Lineage DAG (WebGL2 + 2D Canvas Fallback Backend)
// ============================================================================

pub(super) fn intern_dict(
    dict: &mut Vec<String>,
    map: &mut HashMap<String, usize>,
    label: &str,
) -> usize {
    if let Some(&idx) = map.get(label) {
        return idx;
    }
    let idx = dict.len();
    dict.push(label.to_string());
    map.insert(label.to_string(), idx);
    idx
}

pub(super) fn lineage_source_label_ko(sid: &str) -> String {
    let trimmed = sid.trim();
    let low = trimmed.to_ascii_lowercase();
    if let Some(agent) = low.strip_prefix("fdai.pantheon.") {
        let name = agent.split(['.', '/', ':']).next().unwrap_or(agent);
        return match name {
            "odin" => "Odin (오케스트레이터)".to_string(),
            "huginn" => "Huginn (인벤토리·변경 관측)".to_string(),
            "muninn" => "Muninn (지식·이력 기억)".to_string(),
            "heimdall" => "Heimdall (실시간 감지·모니터링)".to_string(),
            "mimir" => "Mimir (원인 분석·추론)".to_string(),
            "forseti" => "Forseti (위험·정책 판단)".to_string(),
            "var" => "Var (승인·HIL 게이트)".to_string(),
            "thor" => "Thor (안전 조치 실행)".to_string(),
            "vidar" => "Vidar (독립 효과 검증)".to_string(),
            "saga" => "Saga (감사·증적 기록)".to_string(),
            "njord" => "Njord (비용 거버넌스)".to_string(),
            "freyr" => "Freyr (용량 예측)".to_string(),
            "bragi" => "Bragi (대화·브리핑 서술)".to_string(),
            "norns" => "Norns (이력 회고·규칙 제안)".to_string(),
            "loki" => "Loki (카오스·복원력 검증)".to_string(),
            _ => format!("FDAI 에이전트 ({name})"),
        };
    }
    match low.as_str() {
        "fdai.delivery.azure_log_observer" => "Azure 로그 수집".to_string(),
        "fdai.delivery.azure_inventory_observer" => "Azure 리소스 목록 수집".to_string(),
        "fdai.delivery.rule_evaluator" => "규칙 평가 결과".to_string(),
        "inventory.reconciliation" => "리소스 목록 대조".to_string(),
        "inventory.observer.sync" => "리소스 목록 동기화".to_string(),
        "fdai.delivery.azure.arg_resource_changes" => "Azure 변경 기록 수집".to_string(),
        "fdai.delivery.inventory_delta" => "리소스 변경분 수집".to_string(),
        "fdai.core.control_loop" => "자율 제어 루프".to_string(),
        other if other.contains("arg_resource") => "Azure 리소스 조회".to_string(),
        other if other.contains("delta") => "리소스 변경분 수집".to_string(),
        other if other.contains("reconciliation") => "리소스 목록 대조".to_string(),
        other if other.is_empty() => "클라우드 리소스 수집".to_string(),
        _ => "기타 수집".to_string(),
    }
}

pub(super) fn lineage_audit_action_label_ko(action: &str) -> &'static str {
    let trimmed = action.trim();
    match trimmed {
        "measurement.control_loop.v1" => "자율 제어 루프 계측",
        "control_loop.t0_evaluate" => "T0 OPA 정책 규칙 평가",
        "control_loop.t1_evaluate" => "T1 정책·온톨로지 평가",
        "control_loop.compliant" => "정책 준수 판정",
        "control_loop.abstain" => "근거 부족 보류 (Abstain)",
        "analyzer.finding.detected" => "정책·이상 항목 탐지",
        "inventory.observer.sync" => "리소스 목록 동기화",
        "hil.requested" => "담당자 승인 요청",
        "hil.approved" => "담당자 승인 완료",
        "hil.rejected" => "담당자 승인 거절",
        "hil.timeout" => "승인 대기 만료",
        "hil.request.dispatch_unavailable" => "승인 채널 미연결 보류",
        "risk_gate.unified" => "통합 위험 게이트 판정",
        "rca.hypothesis" => "원인 분석(RCA) 가설 도출",
        "semantic.graph_evidence_refresh" => "온톨로지 근거 그래프 갱신",
        "observation-campaign.source-transition" => "관측 수집 원천 전환",
        "observer.deployment.refreshed" => "관측기 배포 상태 갱신",
        "runtime.operational-state-recorded" => "런타임 운영 상태 기록",
        "audit.record" => "운영 이력 레코드 기록",
        "startup_readiness.audit_probe" => "기동 준비도 감사 점검",
        "handover.readiness.observed" => "에이전트 인수인계 점검",
        "governance.rule.activation.updated" => "운영 규칙 활성화 변경",
        "governance.rule.enforce_mandatory" => "필수 규칙 일괄 동기화",
        _ if trimmed.starts_with("observation_campaign.")
            || trimmed.starts_with("observation-campaign.") =>
        {
            "정기 관측 캠페인"
        }
        _ => "운영 이력 이벤트",
    }
}

pub(super) fn lineage_audit_concept_group(action: &str) -> (&'static str, &'static str) {
    let a = action.trim();
    if a.starts_with("control_loop.")
        || a.starts_with("measurement.")
        || a.starts_with("analyzer.finding.")
    {
        ("audit-control", "자율 제어 · 정책 판정")
    } else if a.starts_with("hil.") || a.starts_with("risk_gate.") {
        ("audit-hil", "담당자 승인 · 위험 게이트")
    } else if a.starts_with("rca.") || a.starts_with("semantic.") {
        ("audit-rca", "원인 분석(RCA) · 근거 갱신")
    } else if a.starts_with("observation-")
        || a.starts_with("observation_")
        || a.starts_with("observer.")
        || a.starts_with("inventory.observer.")
        || a.starts_with("runtime.")
    {
        ("audit-observe", "관측 · 런타임 상태 동기화")
    } else {
        ("audit-ledger", "운영 이력 · 운영 준비도")
    }
}

pub(super) fn classify_lineage_resource_type_and_domain(
    rid: &str,
    obj_type: &str,
    raw_type: &str,
) -> (&'static str, &'static str, String) {
    let known = resource_type_label_ko(raw_type);
    let low_id = rid.to_ascii_lowercase();
    let low_raw = raw_type.to_ascii_lowercase();
    let low_obj = obj_type.to_ascii_lowercase();

    // 1. Resolve clean non-empty Korean type name (ZERO empty strings allowed!)
    let type_ko: String = if !known.is_empty() {
        known.to_string()
    } else if low_obj == "actiontype"
        || low_id.starts_with("governance.")
        || low_id.starts_with("ops.")
        || low_id.starts_with("remediate.")
    {
        if low_id.starts_with("governance.") {
            "거버넌스 조치 유형".to_string()
        } else if low_id.starts_with("ops.") {
            "운영 실행 조치 유형".to_string()
        } else if low_id.starts_with("remediate.") {
            "자동 교정 조치 유형".to_string()
        } else {
            "등록 조치 유형".to_string()
        }
    } else if low_obj == "frameworkcontrol" {
        "보안·운영 표준 항목".to_string()
    } else if low_obj == "benchmarkvalidation" {
        "진단 시험 기준".to_string()
    } else if low_obj == "resourcetype" {
        "온톨로지 리소스 유형 정의".to_string()
    } else if low_obj == "diagnosticmechanism" {
        "진단 방법 정의".to_string()
    } else if low_raw.contains("actiongroup") || low_id.contains("/actiongroups/") {
        "알림 작업 그룹 (Action Group)".to_string()
    } else if low_raw.contains("alert") || low_id.contains("alerts/") {
        "모니터링 알림 규칙".to_string()
    } else if low_raw.contains("insights")
        || low_raw.contains("log")
        || low_raw.contains("workspace")
        || low_id.contains("microsoft.operationalinsights")
    {
        "로그 · 관측 워크스페이스".to_string()
    } else if low_raw.contains("storage") || low_id.contains("microsoft.storage") {
        "스토리지 계정".to_string()
    } else if low_raw.contains("keyvault")
        || low_raw.contains("vault")
        || low_id.contains("microsoft.keyvault")
    {
        "키 자격 증명 모음 (Key Vault)".to_string()
    } else if low_raw.contains("postgres")
        || low_raw.contains("sql")
        || low_raw.contains("cosmos")
        || low_raw.contains("redis")
        || low_raw.contains("cache")
    {
        "관리형 데이터베이스 · 캐시".to_string()
    } else if low_raw.contains("virtualnetwork")
        || low_raw.contains("vnet")
        || low_raw.contains("subnet")
        || low_raw.contains("dns")
        || low_raw.contains("route")
        || low_raw.contains("firewall")
        || low_raw.contains("network")
    {
        "가상 네트워크 · 라우팅".to_string()
    } else if low_raw.contains("containerregistry") || low_raw.contains("registry") {
        "컨테이너 레지스트리 (ACR)".to_string()
    } else if low_raw.contains("kubernetes")
        || low_raw.contains("container")
        || low_raw.contains("site")
        || low_raw.contains("web")
        || low_raw.contains("compute")
    {
        "클라우드 컴퓨팅 워크로드".to_string()
    } else if low_raw.contains("authorization")
        || low_raw.contains("identity")
        || low_raw.contains("role")
    {
        "ID · 접근 권한 리소스".to_string()
    } else if low_obj == "resource" {
        "Azure 관리 리소스".to_string()
    } else {
        ontology_type_label_ko(obj_type).to_string()
    };

    // 2. Map into one of 6 clean L1 Conceptual Domains
    let (dom_key, dom_label) = if matches!(
        type_ko.as_str(),
        "AKS 쿠버네티스 클러스터"
            | "AKS 노드 풀"
            | "컨테이너 앱"
            | "컨테이너 앱 작업"
            | "가상 머신 (VM)"
            | "가상 머신 확장 집합 (VMSS)"
            | "클라우드 컴퓨팅 워크로드"
            | "AI 모델 엔드포인트"
            | "컨테이너 레지스트리 (ACR)"
    ) {
        ("dom-compute", "컴퓨팅 · 컨테이너 · AI")
    } else if matches!(
        type_ko.as_str(),
        "네트워크 보안 그룹 (NSG)"
            | "비공개 엔드포인트 (PE)"
            | "공용 IP 주소"
            | "로드 밸런서"
            | "API 게이트웨이"
            | "가상 네트워크 · 라우팅"
    ) {
        ("dom-network", "네트워크 · 경계 보안")
    } else if matches!(
        type_ko.as_str(),
        "관리 디스크"
            | "스토리지 계정"
            | "키 자격 증명 모음 (Key Vault)"
            | "관리형 데이터베이스 · 캐시"
    ) {
        ("dom-data", "데이터 · 스토리지 · 비밀관리")
    } else if matches!(
        type_ko.as_str(),
        "RBAC 역할 할당" | "관리 ID" | "ID · 접근 권한 리소스"
    ) {
        ("dom-iam", "ID · 접근 권한 (IAM)")
    } else if matches!(
        type_ko.as_str(),
        "이상 탐지 알림 규칙"
            | "알림 작업 그룹 (Action Group)"
            | "모니터링 알림 규칙"
            | "로그 · 관측 워크스페이스"
    ) {
        ("dom-observe", "관측 · 알림 · 모니터링")
    } else if matches!(
        type_ko.as_str(),
        "거버넌스 조치 유형"
            | "운영 실행 조치 유형"
            | "자동 교정 조치 유형"
            | "등록 조치 유형"
            | "보안·운영 표준 항목"
            | "진단 시험 기준"
            | "온톨로지 리소스 유형 정의"
            | "진단 방법 정의"
            | "리소스 유형"
    ) {
        ("dom-catalog", "거버넌스 · 조치 · 정책 메타")
    } else {
        ("dom-infra", "클라우드 구독 · 리소스 그룹")
    };

    (dom_key, dom_label, type_ko)
}

pub async fn fetch_lineage_graph(db: &DbHandle, mode: &str) -> Value {
    let norm_mode = if mode.eq_ignore_ascii_case("clustered") {
        "clustered"
    } else {
        "full"
    };

    let src_sql = "SELECT COALESCE(NULLIF(source_identity, ''), 'azure.inventory'), count(*) \
        FROM inventory_observation_journal \
        GROUP BY 1 ORDER BY 2 DESC LIMIT 16";
    let snap_sql = inventory_now::CURRENT_INVENTORY_SQL;
    // Change records come last and only fill what is left, so a large environment does not sort them.
    let res_sql = "SELECT id, object_type, \
        COALESCE(NULLIF(properties->>'name', ''), id), \
        COALESCE(NULLIF(properties->>'type', ''), object_type), \
        COALESCE(properties->>'resource_group', '') \
        FROM ((SELECT id, object_type, properties FROM ontology_resource WHERE object_type <> 'Change' \
               ORDER BY object_type <> 'Resource', object_type, id LIMIT 5000) \
              UNION ALL \
              (SELECT id, object_type, properties FROM ontology_resource WHERE object_type = 'Change' \
               ORDER BY updated_at DESC LIMIT 5000)) AS shown \
        LIMIT 5000";
    let link_sql = "WITH shown AS MATERIALIZED (SELECT id FROM ( \
          (SELECT id FROM ontology_resource WHERE object_type <> 'Change' \
           ORDER BY object_type <> 'Resource', object_type, id LIMIT 5000) \
          UNION ALL \
          (SELECT id FROM ontology_resource WHERE object_type = 'Change' \
           ORDER BY updated_at DESC LIMIT 5000)) AS node LIMIT 5000) \
        SELECT from_id, to_id, COALESCE(NULLIF(link_type, ''), 'related_to') \
        FROM ontology_link \
        WHERE from_id IN (SELECT id FROM shown) AND to_id IN (SELECT id FROM shown) \
          AND link_type <> 'resource_classified_as' \
        ORDER BY link_type = 'contains', from_id, link_type, to_id LIMIT 15000";
    let audit_sql = "SELECT COALESCE(NULLIF(action_kind, ''), 'audit.event'), count(*) \
        FROM audit_log GROUP BY 1 ORDER BY 2 DESC LIMIT 24";

    let (src_res, snap_res, res_q, link_q, aud_res) = tokio::join!(
        db.query_single_readonly(src_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(res_sql),
        db.query_single_readonly(link_sql),
        db.query_single_readonly(audit_sql),
    );

    let (Ok(rq), Ok(lq)) = (res_q, link_q) else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/ontology/lineage/graph",
            "postgres_unreachable",
        );
    };

    let mut type_dict: Vec<String> = Vec::new();
    let mut type_map: HashMap<String, usize> = HashMap::new();
    let mut edge_dict: Vec<String> = Vec::new();
    let mut edge_map: HashMap<String, usize> = HashMap::new();

    // Columnar node row: [idx, id, label, type_idx, stage(0..4), count, x, y, rg, lod(1..3), parent_idx]
    let mut nodes: Vec<Value> = Vec::with_capacity(if norm_mode == "full" { 2_400 } else { 120 });
    // Columnar edge row: [src_idx, dst_idx, kind_idx, lod(1..3), weight]
    let mut edges: Vec<Value> = Vec::with_capacity(if norm_mode == "full" { 6_500 } else { 300 });

    let e_collect = intern_dict(&mut edge_dict, &mut edge_map, "관측 수집");
    let e_domain = intern_dict(&mut edge_dict, &mut edge_map, "도메인 분류");
    let e_type_split = intern_dict(&mut edge_dict, &mut edge_map, "유형 세분화");
    let e_member = intern_dict(&mut edge_dict, &mut edge_map, "인스턴스 소속");
    let e_audit = intern_dict(&mut edge_dict, &mut edge_map, "감사 · 제어 계통");

    // Stage 0 (LOD 1): Source collectors (x = 0.08)
    let mut src_rows: Vec<(String, i64)> = src_res
        .ok()
        .map(|q| {
            q.rows
                .iter()
                .map(|r| (cell_str(r, 0), cell_i64(r, 1).unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default();
    if src_rows.is_empty() {
        src_rows.push(("inventory.reconciliation".to_string(), rq.rows.len() as i64));
    }
    let t_source = intern_dict(&mut type_dict, &mut type_map, "수집");
    let mut src_indices: Vec<usize> = Vec::new();
    let src_total = src_rows.len().max(1) as u64;
    for (i, (sid, cnt)) in src_rows.iter().enumerate() {
        let idx = nodes.len();
        let y = 0.22 + 0.56 * lineage_stage_ratio(i as u64 + 1, src_total + 1);
        let disp = lineage_source_label_ko(sid);
        nodes.push(json!([
            idx,
            format!("src:{sid}"),
            disp,
            t_source,
            0,
            *cnt,
            0.118,
            (y * 10000.0).round() / 10000.0,
            "",
            1,
            -1
        ]));
        src_indices.push(idx);
    }

    // Stage 1 (LOD 1): Inventory Snapshots (x = 0.295)
    let mut snap_rows: Vec<(String, String, i64)> = snap_res
        .ok()
        .map(|q| {
            q.rows
                .iter()
                .map(|r| {
                    (
                        cell_str(r, 0),
                        cell_str(r, 1),
                        cell_i64(r, 3).unwrap_or(rq.rows.len() as i64),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    if snap_rows.is_empty() {
        snap_rows.push((
            "snapshot-active".to_string(),
            "active".to_string(),
            rq.rows.len() as i64,
        ));
    }
    let t_snap = intern_dict(&mut type_dict, &mut type_map, "저장한 목록");
    let mut snap_indices: Vec<usize> = Vec::new();
    let snap_total = snap_rows.len().max(1) as u64;
    for (i, (snap_id, status, cnt)) in snap_rows.iter().enumerate() {
        let idx = nodes.len();
        let y = 0.25 + 0.50 * lineage_stage_ratio(i as u64 + 1, snap_total + 1);
        let st_ko = if status == "active" {
            "사용 중"
        } else {
            status.as_str()
        };
        let lbl = format!("저장한 리소스 목록 ({st_ko})");
        nodes.push(json!([
            idx,
            format!("snap:{snap_id}"),
            lbl,
            t_snap,
            1,
            *cnt,
            0.295,
            (y * 10000.0).round() / 10000.0,
            "",
            1,
            -1
        ]));
        snap_indices.push(idx);
        for (si, &s_idx) in src_indices.iter().enumerate() {
            let w = src_rows.get(si).map(|(_, c)| *c).unwrap_or(1).max(1);
            edges.push(json!([s_idx, idx, e_collect, 1, w]));
        }
    }
    let primary_snap_idx = snap_indices[0];

    // Classify ALL resources into 2-tier hierarchy: L1 Conceptual Domain -> L2 Resource Type -> L3 Individual Resource
    struct RawResRow {
        id: String,
        label: String,
        rg: String,
    }
    let mut domain_labels: HashMap<&'static str, &'static str> = HashMap::new();
    let mut by_domain: BTreeMap<&'static str, BTreeMap<String, Vec<RawResRow>>> = BTreeMap::new();
    for row in &rq.rows {
        let rid = cell_str(row, 0);
        let obj_type = cell_str(row, 1);
        let raw_name = cell_str(row, 2);
        let raw_type = cell_str(row, 3);
        let rg = cell_str(row, 4);
        let (dom_key, dom_label, type_ko) =
            classify_lineage_resource_type_and_domain(&rid, &obj_type, &raw_type);
        domain_labels.insert(dom_key, dom_label);
        let label = resolve_ontology_display_name(
            &rid,
            &obj_type,
            &json!({ "name": raw_name, "type": raw_type }),
        );
        by_domain
            .entry(dom_key)
            .or_default()
            .entry(type_ko)
            .or_default()
            .push(RawResRow { id: rid, label, rg });
    }

    let total_resources = rq.rows.len();
    let domain_order: [&str; 7] = [
        "dom-compute",
        "dom-network",
        "dom-data",
        "dom-iam",
        "dom-observe",
        "dom-infra",
        "dom-catalog",
    ];
    let active_domains: Vec<&'static str> = domain_order
        .iter()
        .copied()
        .filter(|dk| by_domain.contains_key(dk))
        .collect();
    let dom_count = active_domains.len().max(1);
    let t_domain = intern_dict(&mut type_dict, &mut type_map, "개념 도메인");

    let mut domain_node_idx: HashMap<&'static str, usize> = HashMap::new();
    let mut res_id_to_l2_idx: HashMap<String, usize> = HashMap::with_capacity(total_resources);
    let mut res_id_to_l3_idx: HashMap<String, usize> = HashMap::with_capacity(total_resources);
    let mut res_id_to_dom_idx: HashMap<String, usize> = HashMap::with_capacity(total_resources);
    let mut l2_cluster_count = 0usize;

    let golden_angle: f64 = 2.399_963_229_728_653;

    for (di, &dom_key) in active_domains.iter().enumerate() {
        let Some(type_groups) = by_domain.get(dom_key) else {
            continue;
        };
        let dom_total_res: usize = type_groups.values().map(Vec::len).sum();
        let dom_label = domain_labels
            .get(dom_key)
            .copied()
            .unwrap_or("클라우드 도메인");

        // Stage 2 (LOD 1): L1 Conceptual Domain Supernode (x = 0.51)
        let d_idx = nodes.len();
        let dy = 0.11 + 0.78 * lineage_stage_ratio(di as u64 + 1, dom_count as u64 + 1);
        nodes.push(json!([
            d_idx,
            format!("domain:{dom_key}"),
            dom_label,
            t_domain,
            2,
            dom_total_res,
            0.51,
            (dy * 10000.0).round() / 10000.0,
            "",
            1,
            primary_snap_idx
        ]));
        domain_node_idx.insert(dom_key, d_idx);
        edges.push(json!([
            primary_snap_idx,
            d_idx,
            e_domain,
            1,
            dom_total_res.max(1)
        ]));

        // Sort L2 resource types inside this domain
        let mut sorted_types: Vec<(&String, &Vec<RawResRow>)> = type_groups.iter().collect();
        sorted_types.sort_by_key(|(tko, list)| (std::cmp::Reverse(list.len()), (*tko).clone()));
        let n_types = sorted_types.len();
        l2_cluster_count += n_types;

        // Place L2 resource-type clusters cleanly around parent L1 domain (x = 0.56..0.67, local y band)
        let band_span = (0.76 / dom_count as f64).clamp(0.08, 0.16);
        for (ti, (tko, members)) in sorted_types.iter().enumerate() {
            let l2_idx = nodes.len();
            let t_idx = intern_dict(&mut type_dict, &mut type_map, tko);
            let frac = if n_types <= 1 {
                0.5
            } else {
                (ti as f64) / ((n_types - 1) as f64)
            };
            let l2_x = 0.54 + 0.06 * ((ti % 2) as f64);
            let l2_y = (dy - band_span * 0.44 + band_span * 0.88 * frac).clamp(0.05, 0.95);
            nodes.push(json!([
                l2_idx,
                format!("type:{dom_key}:{tko}"),
                tko,
                t_idx,
                2,
                members.len(),
                (l2_x * 10000.0).round() / 10000.0,
                (l2_y * 10000.0).round() / 10000.0,
                "",
                2,
                d_idx
            ]));
            edges.push(json!([
                d_idx,
                l2_idx,
                e_type_split,
                2,
                members.len().max(1)
            ]));

            for m in *members {
                res_id_to_l2_idx.insert(m.id.clone(), l2_idx);
                res_id_to_dom_idx.insert(m.id.clone(), d_idx);
            }

            // Stage 3 (LOD 3): Individual resources arranged in organic Phyllotaxis spiral constellation cleanly separated from parent L2 card!
            if norm_mode == "full" {
                let n_mem = members.len().max(1);
                let max_rx = 0.048_f64.min(0.016 + (n_mem as f64).sqrt() * 0.0024);
                let max_ry = (band_span * 0.44).min(0.012 + (n_mem as f64).sqrt() * 0.0020);
                for (mi, m) in members.iter().enumerate() {
                    let l3_idx = nodes.len();
                    let r_norm = ((mi as f64 + 0.5) / n_mem as f64).sqrt();
                    let theta = mi as f64 * golden_angle;
                    let rx = (l2_x + 0.068 + max_rx * r_norm * theta.cos()).clamp(0.46, 0.83);
                    let ry = (l2_y + max_ry * r_norm * theta.sin()).clamp(0.03, 0.97);
                    nodes.push(json!([
                        l3_idx,
                        m.id,
                        m.label,
                        t_idx,
                        3,
                        1,
                        (rx * 10000.0).round() / 10000.0,
                        (ry * 10000.0).round() / 10000.0,
                        m.rg,
                        3,
                        l2_idx
                    ]));
                    res_id_to_l3_idx.insert(m.id.clone(), l3_idx);
                    edges.push(json!([l2_idx, l3_idx, e_member, 3, 1]));
                }
            }
        }
    }

    // Attach real ontology_link edges across LOD 1 (domain-to-domain), LOD 2 (type-to-type), and LOD 3 (resource-to-resource)
    let mut linked_resources: HashSet<usize> = HashSet::new();
    let mut l1_link_counts: HashMap<(usize, usize), usize> = HashMap::new();
    let mut l2_link_counts: HashMap<(usize, usize, usize), usize> = HashMap::new();
    let mut ontology_links_attached = 0usize;

    for row in &lq.rows {
        let from_id = cell_str(row, 0);
        let to_id = cell_str(row, 1);
        let ltype = cell_str(row, 2);
        let ek = intern_dict(&mut edge_dict, &mut edge_map, &ltype);

        if let (Some(&fd), Some(&td)) = (
            res_id_to_dom_idx.get(&from_id),
            res_id_to_dom_idx.get(&to_id),
        ) {
            if fd != td {
                *l1_link_counts.entry((fd, td)).or_insert(0) += 1;
            }
        }
        if let (Some(&fc), Some(&tc)) =
            (res_id_to_l2_idx.get(&from_id), res_id_to_l2_idx.get(&to_id))
        {
            if fc != tc {
                *l2_link_counts.entry((fc, tc, ek)).or_insert(0) += 1;
            }
        }
        if norm_mode == "full" {
            if let (Some(&fi), Some(&ti)) =
                (res_id_to_l3_idx.get(&from_id), res_id_to_l3_idx.get(&to_id))
            {
                if fi != ti {
                    edges.push(json!([fi, ti, ek, 3, 1]));
                    linked_resources.insert(fi);
                    linked_resources.insert(ti);
                    ontology_links_attached += 1;
                }
            }
        }
    }
    let e_rel = intern_dict(&mut edge_dict, &mut edge_map, "도메인 연계");
    for ((fd, td), cnt) in l1_link_counts {
        edges.push(json!([fd, td, e_rel, 1, cnt]));
    }
    for ((fc, tc, ek), cnt) in l2_link_counts {
        edges.push(json!([fc, tc, ek, 2, cnt]));
        if norm_mode != "full" {
            ontology_links_attached += cnt;
        }
    }

    // Stage 4: Audit Log Sinks grouped into 5 clean L1 Korean Concept Sinks + L2 detailed Korean audit actions
    let mut aud_rows: Vec<(String, i64)> = aud_res
        .ok()
        .map(|q| {
            q.rows
                .iter()
                .map(|r| (cell_str(r, 0), cell_i64(r, 1).unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default();
    if aud_rows.is_empty() {
        aud_rows.push(("measurement.control_loop.v1".to_string(), 0));
    }

    let mut aud_by_group: BTreeMap<&'static str, (&'static str, Vec<(String, i64)>)> =
        BTreeMap::new();
    for (ak, cnt) in &aud_rows {
        let (gk, glbl) = lineage_audit_concept_group(ak);
        aud_by_group
            .entry(gk)
            .or_insert_with(|| (glbl, Vec::new()))
            .1
            .push((ak.clone(), *cnt));
    }
    let t_audit = intern_dict(&mut type_dict, &mut type_map, "감사 · 제어 원장");
    let aud_group_order: [&str; 5] = [
        "audit-control",
        "audit-hil",
        "audit-rca",
        "audit-observe",
        "audit-ledger",
    ];
    let active_aud_groups: Vec<&'static str> = aud_group_order
        .iter()
        .copied()
        .filter(|gk| aud_by_group.contains_key(gk))
        .collect();
    let ag_count = active_aud_groups.len().max(1);
    let active_dom_indices: Vec<usize> = active_domains
        .iter()
        .filter_map(|dk| domain_node_idx.get(dk).copied())
        .collect();

    for (gi, &gk) in active_aud_groups.iter().enumerate() {
        let Some((glbl, items)) = aud_by_group.get(gk) else {
            continue;
        };
        let g_total: i64 = items.iter().map(|(_, c)| *c).sum();
        let ag_idx = nodes.len();
        let ay = 0.14 + 0.72 * lineage_stage_ratio(gi as u64 + 1, ag_count as u64 + 1);
        nodes.push(json!([
            ag_idx,
            format!("audit-group:{gk}"),
            *glbl,
            t_audit,
            4,
            g_total,
            0.88,
            (ay * 10000.0).round() / 10000.0,
            "",
            1,
            -1
        ]));
        for &d_idx in &active_dom_indices {
            edges.push(json!([d_idx, ag_idx, e_audit, 1, g_total.max(1)]));
        }

        // L2 detailed Korean audit actions nested under each L1 audit concept
        let n_items = items.len();
        let a_span = 0.12_f64;
        for (ii, (ak, cnt)) in items.iter().enumerate() {
            let a_idx = nodes.len();
            let frac = if n_items <= 1 {
                0.5
            } else {
                ii as f64 / (n_items - 1) as f64
            };
            let iy = (ay - a_span * 0.45 + a_span * 0.90 * frac).clamp(0.05, 0.95);
            let lbl_ko = lineage_audit_action_label_ko(ak);
            nodes.push(json!([
                a_idx,
                format!("audit:{ak}"),
                lbl_ko,
                t_audit,
                4,
                *cnt,
                0.95,
                (iy * 10000.0).round() / 10000.0,
                "",
                2,
                ag_idx
            ]));
            edges.push(json!([ag_idx, a_idx, e_audit, 2, (*cnt).max(1)]));
        }
    }

    let mapped_count = if norm_mode == "full" {
        res_id_to_l3_idx.len() as u64
    } else {
        total_resources as u64
    };
    let cov_lb95 = lineage_coverage_wilson_lb95(mapped_count, total_resources as u64);
    let metrics = LineageGraphMetrics {
        total_nodes: nodes.len() as u64,
        total_edges: edges.len() as u64,
        total_resources: total_resources as u64,
        cluster_count: l2_cluster_count as u64,
        coverage_wilson_lb95: (cov_lb95 * 1000.0).round() / 1000.0,
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "mode": norm_mode,
        "types": type_dict,
        "edge_kinds": edge_dict,
        "nodes": nodes,
        "edges": edges,
        "metrics": metrics,
        "concept_domain_count": active_domains.len(),
        "ontology_links_attached": ontology_links_attached,
        "linked_resource_nodes": linked_resources.len(),
        "stages": [
            { "stage": 0, "key": "source", "label_ko": "① 원천 소스", "count": src_indices.len() },
            { "stage": 1, "key": "snapshot", "label_ko": "② 수집 스냅샷", "count": snap_indices.len() },
            { "stage": 2, "key": "domain", "label_ko": "③ 개념 도메인 · 유형", "count": active_domains.len() },
            { "stage": 3, "key": "resource", "label_ko": "④ 온톨로지 인스턴스", "count": total_resources },
            { "stage": 4, "key": "audit", "label_ko": "⑤ 규칙 · 이벤트 · 감사", "count": active_aud_groups.len() }
        ]
    })
}

// ============================================================================
// Operational Documents Studio:
// - GitHub-style Immutable Versioning, Diff, Revert & Active/Inactive Toggle
// - Pure-Rust Zero-Dependency PDF / PPTX / DOCX / Markdown Extraction & Masking
// - 3-Stage Deterministic Document Lineage Matching (SHA-256 / Stem / Shingles)
// - Deterministic Document Distillation -> Causal Ontology (Nodes, Edges, Unless)
// - Pearl Rung 1-3 Causal Inference via `fdai_domain_core::causal_ontology::CausalGraph`
// ============================================================================

pub(super) const OPERATIONAL_DOCS_KV_KEY: &str =
    "operator-state:governance:operational-documents:v1";
pub(super) const MAX_OPERATIONAL_DOCS: usize = 256;
pub(super) const MAX_VERSIONS_PER_DOC: usize = 64;
pub(super) const MAX_UPLOAD_RAW_BYTES: usize = 4 * 1024 * 1024;
