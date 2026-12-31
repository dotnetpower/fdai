// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_twin_target_blast_radius` split from `labs`.

#[allow(unused_imports)]
use super::*;

/// Read-only 1..2-hop impact lookup for What-If Twin simulation.
///
/// The target must match one Resource exactly by ID, name, or last ID segment. The impact itself is
/// the one that the change impact panel shows, limited to the 16 nearest resources.
pub async fn fetch_twin_target_blast_radius(
    db: &DbHandle,
    target_query: &str,
) -> Option<TwinTargetBlastRadius> {
    let needle = target_query.trim();
    if needle.is_empty() {
        return None;
    }
    let exact = fdai_http_runtime::pg_adapter::pg_quote_literal(&needle.to_lowercase());
    let target_sql = format!(
        "SELECT id, COALESCE(properties->>'type', properties->>'resource_type', object_type), \
         COALESCE(properties->>'name', id), \
         (SELECT COALESCE(max(revision), 1) FROM ontology_resource WHERE object_type = 'Resource') \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
           AND (lower(id) = {exact} OR lower(properties->>'name') = {exact} \
                OR right(lower(id), length({exact}) + 1) = '/' || {exact}) \
         ORDER BY CASE WHEN lower(id) = {exact} THEN 0 \
                       WHEN lower(properties->>'name') = {exact} THEN 1 ELSE 2 END, id \
         LIMIT 1"
    );
    let found = db.query_single_readonly(&target_sql).await.ok()?;
    let row = found.rows.first()?;
    let target_id = cell_str(row, 0);
    let impact =
        crate::repos::governance::fetch_blast_radius(db, Some(&target_id), Some(2)).await;
    if impact["measurement_status"] != "measured" || impact["target_id"] != target_id.as_str() {
        return None;
    }
    let text = |node: &Value, key: &str| node[key].as_str().unwrap_or_default().to_string();
    let two_hop_nodes = impact["affected_resources"]
        .as_array()?
        .iter()
        .take(16)
        .map(|node| TwinBlastNode {
            id: text(node, "id"),
            label: text(node, "display_name"),
            resource_type: text(node, "resource_type"),
            hop: if node["hop"] == 1 { 1 } else { 2 },
            via_link: text(node, "link_type"),
        })
        .collect();
    Some(TwinTargetBlastRadius {
        target_label: short_subject_name(&cell_str(row, 2)),
        target_resource_type: cell_str(row, 1),
        ontology_revision: cell_i64(row, 3).unwrap_or(1),
        direct_links: usize::try_from(impact["hop_1"].as_u64()?).ok()?,
        total_affected: usize::try_from(impact["total_affected"].as_u64()?).ok()?,
        two_hop_nodes,
        target_id,
    })
}

/// Panel 4 (`forecast-learning`): Transition coverage heatmap, benchmark calibration, and outcome breakdown.
///
/// `days` limits the observation counts to the last days. Benchmarks and baselines hold the current
/// state only, so they have no period.
pub async fn fetch_forecast_learning(db: &DbHandle, days: Option<u16>) -> Value {
    let since = days.map_or_else(String::new, |d| {
        format!("WHERE recorded_at >= now() - interval '{d} days' ")
    });
    let coverage_sql = format!(
        "SELECT count(*), \
         count(*) FILTER (WHERE complete), \
         count(*) FILTER (WHERE limitation = 'snapshot_interval_only'), \
         count(*) FILTER (WHERE limitation = 'initial_state_only') \
         FROM operational_state_transition_coverage {since}"
    );
    let heatmap_sql = format!(
        "SELECT extract(dow from recorded_at AT TIME ZONE 'Asia/Seoul')::int AS dow, \
         (extract(hour from recorded_at AT TIME ZONE 'Asia/Seoul')::int / 2) * 2 AS hr2, \
         count(*) AS total, \
         count(*) FILTER (WHERE NOT complete) AS incomplete \
         FROM operational_state_transition_coverage {since}\
         GROUP BY 1, 2 ORDER BY 1, 2 LIMIT 84"
    );
    let (batch_res, trans_res, cov_summary, cov_heatmap, bench_totals, bench_res, baseline_res) = tokio::join!(
        db.query_single_readonly("SELECT count(*) FROM operational_state_transition_batch"),
        db.query_single_readonly(recorded_changes::COUNT_SQL),
        db.query_single_readonly(&coverage_sql),
        db.query_single_readonly(&heatmap_sql),
        db.query_single_readonly(
            "SELECT count(*), \
                 count(*) FILTER (WHERE (properties->>'passed')::boolean) \
                 FROM ontology_resource WHERE object_type = 'BenchmarkValidation'",
        ),
        db.query_single_readonly(
            "SELECT COALESCE(properties->>'mechanism_id', 'unknown') AS mech, \
                 count(*) AS total, \
                 count(*) FILTER (WHERE (properties->>'passed')::boolean) AS passed \
                 FROM ontology_resource WHERE object_type = 'BenchmarkValidation' \
                 GROUP BY 1 ORDER BY 2 DESC, 3 DESC LIMIT 5",
        ),
        db.query_single_readonly(
            "SELECT COALESCE(value->>'outcome', 'unknown'), count(*) \
                 FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%' \
                 GROUP BY 1 ORDER BY 2 DESC LIMIT 32",
        ),
    );

    let (Ok(br), Ok(tr), Ok(cs), Ok(ch), Ok(bt), Ok(bench), Ok(bl)) = (
        batch_res,
        trans_res,
        cov_summary,
        cov_heatmap,
        bench_totals,
        bench_res,
        baseline_res,
    ) else {
        return db.not_measured(
            "labs",
            "/api/v1/labs/forecast-learning",
            "postgres_unreachable",
        );
    };

    let batch_count = br.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let transition_count = tr.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let cov_total = cs.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let cov_complete = cs.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let cov_snapshot_only = cs.rows.first().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let cov_initial_only = cs.rows.first().and_then(|r| cell_i64(r, 3)).unwrap_or(0);

    let bench_total = bt.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let bench_passed = bt.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let mut calibration_bins: Vec<Value> = Vec::new();
    for r in bench.rows.iter().take(5) {
        let mech = cell_str(r, 0);
        let tot = cell_i64(r, 1).unwrap_or(0);
        let pass = cell_i64(r, 2).unwrap_or(0);
        let rate = format_pct(pass, tot).unwrap_or(0.0);
        calibration_bins.push(json!({
            "mechanism": mech,
            "display_label": humanize_mechanism_ko(&mech),
            "total": tot,
            "passed": pass,
            "pass_rate_pct": rate
        }));
    }
    let bench_pass_rate = format_pct(bench_passed, bench_total);

    // Map PostgreSQL dow (0=Sun, 1=Mon..6=Sat) to UI row index (0=Mon..5=Sat, 6=Sun)
    // Columns 0..=9 represent 00h..18h (2h bins); 20h/22h rolled into 18h+ bucket summary or tracked in cells.
    let mut grid_totals = [[0_i64; 10]; 7];
    let mut grid_incomplete = [[0_i64; 10]; 7];
    for r in &ch.rows {
        let pg_dow = cell_i64(r, 0).unwrap_or(0);
        let hr2 = cell_i64(r, 1).unwrap_or(0);
        let tot = cell_i64(r, 2).unwrap_or(0);
        let inc = cell_i64(r, 3).unwrap_or(0);
        let row_idx = match pg_dow {
            1..=6 => usize::try_from(pg_dow - 1).unwrap_or(0),
            _ => 6,
        };
        let col_idx = usize::try_from((hr2 / 2).clamp(0, 9)).unwrap_or(0);
        if row_idx < 7 && col_idx < 10 {
            grid_totals[row_idx][col_idx] += tot;
            grid_incomplete[row_idx][col_idx] += inc;
        }
    }

    let mut heatmap_rows: Vec<Value> = Vec::with_capacity(7);
    for r_idx in 0..7 {
        let mut cols: Vec<Value> = Vec::with_capacity(10);
        for c_idx in 0..10 {
            let tot = grid_totals[r_idx][c_idx];
            let inc = grid_incomplete[r_idx][c_idx];
            let level = if tot == 0 {
                6_u8 // unmeasured dashed cell
            } else if tot >= 500 {
                4_u8
            } else if tot >= 400 {
                3_u8
            } else if tot >= 250 {
                2_u8
            } else {
                1_u8
            };
            cols.push(json!({
                "level": level,
                "total": tot,
                "incomplete": inc
            }));
        }
        heatmap_rows.push(Value::Array(cols));
    }

    let mut compliant_cnt = 0_i64;
    let mut violated_cnt = 0_i64;
    let mut abstained_cnt = 0_i64;
    for r in &bl.rows {
        let o = cell_str(r, 0);
        let c = cell_i64(r, 1).unwrap_or(0);
        match o.as_str() {
            "compliant" => compliant_cnt = c,
            "violated" => violated_cnt = c,
            "abstained" => abstained_cnt = c,
            _ => {}
        }
    }
    let baseline_total = compliant_cnt + violated_cnt + abstained_cnt;
    let bench_failed = (bench_total - bench_passed).max(0);
    let outcome_items = if baseline_total > 0 {
        vec![
            json!({
                "key": "compliant",
                "label": "기준선 정상 준수",
                "count": compliant_cnt,
                "pct": format_pct(compliant_cnt, baseline_total).unwrap_or(0.0),
                "tone": "live",
                "note": "기준선 평가 일치"
            }),
            json!({
                "key": "violated",
                "label": "정책 편차 탐지",
                "count": violated_cnt,
                "pct": format_pct(violated_cnt, baseline_total).unwrap_or(0.0),
                "tone": "sre",
                "note": "사전 보정·검토 대상"
            }),
            json!({
                "key": "abstained",
                "label": "근거 부족으로 판단 보류",
                "count": abstained_cnt,
                "pct": format_pct(abstained_cnt, baseline_total).unwrap_or(0.0),
                "tone": "neutral",
                "note": "표본 부족 · 미측정"
            }),
            json!({
                "key": "snapshot_interval_only",
                "label": "수집 시점 사이의 변화만 아는 항목",
                "count": cov_snapshot_only,
                "pct": format_pct(cov_snapshot_only, cov_total).unwrap_or(0.0),
                "tone": "neutral",
                "note": format!("처음 상태만 아는 항목 {cov_initial_only}건 별도")
            }),
        ]
    } else if bench_total > 0 || cov_total > 0 {
        vec![
            json!({
                "key": "benchmark_passed",
                "label": "진단 시험 통과",
                "count": bench_passed,
                "pct": format_pct(bench_passed, bench_total).unwrap_or(0.0),
                "tone": "live",
                "note": format!("총 {bench_total}건 중 통과")
            }),
            json!({
                "key": "benchmark_failed",
                "label": "진단 시험 미통과",
                "count": bench_failed,
                "pct": format_pct(bench_failed, bench_total).unwrap_or(0.0),
                "tone": "sre",
                "note": "기준에 못 미친 진단 방식"
            }),
            json!({
                "key": "snapshot_interval_only",
                "label": "수집 시점 사이의 변화만 아는 항목",
                "count": cov_snapshot_only,
                "pct": format_pct(cov_snapshot_only, cov_total).unwrap_or(0.0),
                "tone": "neutral",
                "note": "두 수집 시점의 상태만 비교"
            }),
            json!({
                "key": "initial_state_only",
                "label": "처음 상태만 아는 항목",
                "count": cov_initial_only,
                "pct": format_pct(cov_initial_only, cov_total).unwrap_or(0.0),
                "tone": "neutral",
                "note": "비교할 이전 상태 없음"
            }),
        ]
    } else {
        Vec::new()
    };
    let outcomes_total = if baseline_total > 0 {
        baseline_total
    } else {
        bench_total + cov_total
    };

    // A recorded change has no completeness value.
    let completeness_text = "미측정";
    let coverage_text = if cov_total > 0 {
        format!(
            "{}건 (완전 {} · 수집 시점 사이 {})",
            format_int_commas(cov_total),
            format_int_commas(cov_complete),
            format_int_commas(cov_snapshot_only)
        )
    } else {
        String::from("미측정 (관측 항목 없음)")
    };
    let initial_only_text = if cov_total > 0 {
        format!("{cov_initial_only}건")
    } else {
        String::from("미측정")
    };
    let benchmark_text = if bench_total > 0 {
        format!("{bench_passed} / {bench_total} 통과")
    } else {
        String::from("미측정 (진단 시험 기록 없음)")
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "summary": {
            "batch_count": batch_count,
            "transition_count": transition_count,
            "period_days": days,
            "coverage_total": cov_total,
            "coverage_complete": cov_complete,
            "coverage_snapshot_only": cov_snapshot_only,
            "coverage_initial_only": cov_initial_only,
            "avg_completeness_pct": Value::Null,
            "benchmark_total": bench_total,
            "benchmark_passed": bench_passed,
            "benchmark_pass_rate_pct": bench_pass_rate
        },
        "debt_inspector": {
            "durable_store": "로컬 영구 저장소",
            "completeness_text": completeness_text,
            "coverage_text": coverage_text,
            "initial_only_text": initial_only_text,
            "retention_text": "미측정 (만료 추적기 미연결)",
            "benchmark_text": benchmark_text,
            "unmeasured_policy": "표본이 없는 시간대는 점선으로 표시"
        },
        "calibration_bins": calibration_bins,
        "heatmap_rows": heatmap_rows,
        "outcomes": {
            "total": outcomes_total,
            "items": outcome_items
        }
    })
}

/// Panel 5 (`conversation-assurance`): Assessments, semantic turn evaluations, and LLM invocation breakdown.
pub async fn fetch_conversation_assurance(db: &DbHandle) -> Value {
    let (totals, assess_rows, sem_rows, llm_rows, recent_llm_rows) = tokio::join!(
        db.query_single_readonly(
            "SELECT \
             (SELECT count(*) FROM conversation_assurance_assessment), \
             (SELECT count(*) FROM state_kv WHERE key LIKE 'operator-semantic-result:%'), \
             (SELECT count(*) FROM llm_invocation)",
        ),
        db.query_single_readonly(
            "SELECT assessment_id, turn_id, conversation_id, rubric_version, state, \
             COALESCE(decision->>'verdict', state), \
             to_char(assessed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM conversation_assurance_assessment ORDER BY assessed_at DESC LIMIT 20",
        ),
        db.query_single_readonly(
            "SELECT key, \
             COALESCE(value->'data'->>'status', 'unknown') AS st, \
             COALESCE(value->'data'->'payload'->>'model', 'unknown') AS model, \
             COALESCE((value->'data'->'payload'->>'latency_ms')::bigint, 0) AS latency_ms, \
             COALESCE((value->'data'->'payload'->'usage'->>'model_calls')::bigint, 0) AS calls, \
             COALESCE((value->'data'->'payload'->'usage'->>'total_tokens')::bigint, 0) AS total_tok, \
             COALESCE((value->'data'->'payload'->'usage'->>'cached_tokens')::bigint, 0) AS cached_tok, \
             COALESCE(value->'data'->'payload'->>'request_kind', 'semantic_turn') AS req_kind, \
             COALESCE(value->'data'->>'correlation_id', '') AS corr_id, \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts \
             FROM state_kv WHERE key LIKE 'operator-semantic-result:%' \
             ORDER BY updated_at DESC LIMIT 20",
        ),
        db.query_single_readonly(
            "SELECT capability_id, model_key, tier, mode, count(*), \
             COALESCE(round(avg(prompt_tokens)::numeric, 1), 0), \
             COALESCE(round(avg(completion_tokens)::numeric, 1), 0), \
             COALESCE(SUM(prompt_tokens + completion_tokens), 0) \
             FROM llm_invocation GROUP BY 1, 2, 3, 4 ORDER BY 5 DESC LIMIT 12",
        ),
        db.query_single_readonly(
            "SELECT invocation_id, capability_id, model_key, tier, mode, \
             prompt_tokens, completion_tokens, usage_scope, correlation_id, \
             to_char(occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM llm_invocation \
             ORDER BY occurred_at DESC LIMIT 10",
        ),
    );

    let (Ok(tot), Ok(ar), Ok(sr), Ok(lr), Ok(rl)) =
        (totals, assess_rows, sem_rows, llm_rows, recent_llm_rows)
    else {
        return db.not_measured(
            "labs",
            "/api/v1/labs/conversation-assurance",
            "postgres_unreachable",
        );
    };

    let assessment_count = tot
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or_else(|| i64::try_from(ar.rows.len()).unwrap_or(0));
    let semantic_result_count = tot
        .rows
        .first()
        .and_then(|r| cell_i64(r, 1))
        .unwrap_or_else(|| i64::try_from(sr.rows.len()).unwrap_or(0));
    let llm_total = tot
        .rows
        .first()
        .and_then(|r| cell_i64(r, 2))
        .unwrap_or_else(|| lr.rows.iter().filter_map(|r| cell_i64(r, 4)).sum());

    let agent_summary: Vec<Value> = lr
        .rows
        .iter()
        .map(|r| {
            let cap = cell_str(r, 0);
            let model = cell_str(r, 1);
            let tier = cell_str(r, 2);
            let mode = cell_str(r, 3);
            let calls = cell_i64(r, 4).unwrap_or(0);
            let avg_prompt = cell_f64(r, 5).unwrap_or(0.0);
            let avg_comp = cell_f64(r, 6).unwrap_or(0.0);
            let total_tok = cell_i64(r, 7).unwrap_or(0);
            json!({
                "capability_id": cap,
                "display_capability": humanize_capability_ko(&cap),
                "model_key": model,
                "tier": tier,
                "mode": mode,
                "calls": calls,
                "avg_prompt_tokens": avg_prompt,
                "avg_completion_tokens": avg_comp,
                "total_tokens": total_tok,
                "status_label": "품질 평가 전",
                "status_tone": "tone-neutral"
            })
        })
        .collect();

    let mut cases: Vec<Value> = Vec::new();
    for r in &ar.rows {
        let aid = cell_str(r, 0);
        let tid = cell_str(r, 1);
        let rubric = cell_str(r, 3);
        let state = cell_str(r, 4);
        let verdict_raw = cell_str(r, 5);
        let ts = cell_str(r, 6);
        // A finished assessment is not a passed one: only the stored verdict says which.
        let (verdict, badge, tone, state_ko) = match (state.as_str(), verdict_raw.as_str()) {
            ("completed", "pass" | "passed") => ("pass", "통과", "tone-live", "평가 완료"),
            ("completed", "fail" | "failed") => ("fail", "실패", "tone-sec", "평가 완료"),
            ("completed", _) => ("review", "판정 확인 필요", "tone-sre", "평가 완료"),
            ("disputed", _) => ("review", "이의 제기", "tone-sre", "이의 제기됨"),
            _ => ("review", "검토 대기", "tone-neutral", "검토 대기"),
        };
        cases.push(json!({
            "case_id": short_digest(&tid),
            "display_label": format!("대화 품질 평가 · {state_ko}"),
            "score_text": format!("기준표 {rubric}"),
            "hallucination_text": "평가표 기록",
            "boundary_text": "미측정",
            "verdict": verdict,
            "verdict_badge": badge,
            "verdict_tone": tone,
            "meta": format!("평가 기준표 {rubric} · {state_ko}"),
            "recorded_at": ts.clone(),
            "question": format!("대화 품질 평가 기록에 저장된 턴 ({state_ko})입니다."),
            "answer": format!("평가 상태는 '{state_ko}'이며 판정 결과는 '{verdict_raw}'입니다."),
            "rubric_labels": ["평가 상태", "평가 판정", "평가 기준표", "안전 경계 준수"],
            "rubric": [state_ko.to_string(), verdict_raw.clone(), rubric.clone(), String::from("미측정")],
            "tech_details": [
                ["평가 ID", aid],
                ["턴 ID", tid],
                ["원본 상태", state],
                ["원본 판정", verdict_raw],
                ["기록 시각", ts]
            ]
        }));
    }

    for (idx, r) in sr.rows.iter().enumerate() {
        let raw_key = cell_str(r, 0);
        let status = cell_str(r, 1);
        let model = cell_str(r, 2);
        let latency_ms = cell_i64(r, 3).unwrap_or(0);
        let calls = cell_i64(r, 4).unwrap_or(0);
        let total_tok = cell_i64(r, 5).unwrap_or(0);
        let cached_tok = cell_i64(r, 6).unwrap_or(0);
        let req_kind = cell_str(r, 7);
        let corr_id = cell_str(r, 8);
        let ts = cell_str(r, 9);
        let suffix = raw_key
            .strip_prefix("operator-semantic-result:")
            .unwrap_or(&raw_key);
        let short_id: String = suffix.chars().take(10).collect();

        // The status says whether an answer came, not whether it was a good one.
        let (verdict, badge, tone, status_ko) = match status.as_str() {
            "answered" | "direct_response" => ("review", "평가 전", "tone-neutral", "응답함"),
            "advisory_response" => ("review", "평가 전", "tone-neutral", "권장 사항으로 응답"),
            "held" => ("review", "판단 보류", "tone-neutral", "판단 보류"),
            _ => ("fail", "응답 실패", "tone-sec", "응답 실패"),
        };

        let cache_pct = format_pct(cached_tok, total_tok).unwrap_or(0.0);
        let hallucination_label = if assessment_count > 0 {
            "평가표 기록"
        } else {
            "평가 미수집"
        };
        let assessment_rubric = if assessment_count > 0 {
            format!("{assessment_count}건 저장됨")
        } else {
            String::from("아직 없음")
        };
        let req_kind_ko = if req_kind == "semantic_turn" {
            "질문 분석"
        } else {
            req_kind.as_str()
        };
        cases.push(json!({
            "case_id": format!("sem_{short_id}"),
            "display_label": format!("{req_kind_ko} #{num} · {status_ko}", num = idx + 1),
            "score_text": format!("{} ms", format_int_commas(latency_ms)),
            "hallucination_text": hallucination_label,
            "boundary_text": "미측정",
            "verdict": verdict,
            "verdict_badge": badge,
            "verdict_tone": tone,
            "meta": format!("모델 {model}"),
            "recorded_at": ts.clone(),
            "question": format!("{req_kind_ko} #{num} 처리 결과 ({status_ko})입니다.", num = idx + 1),
            "answer": format!(
                "{model} 모델이 {}초 만에 응답했고 {} 토큰(캐시 {} 토큰)을 썼습니다.",
                latency_ms as f64 / 1000.0,
                format_int_commas(total_tok),
                format_int_commas(cached_tok)
            ),
            "rubric_labels": ["모델 호출", "응답 상태", "평가 기록", "캐시 적중률"],
            "rubric": [
                format!("{calls}회"),
                status_ko.to_string(),
                assessment_rubric,
                format!("{cache_pct:.1}%")
            ],
            "tech_details": [
                ["케이스 ID", format!("sem_{short_id}")],
                ["요청 유형 키", req_kind],
                ["원본 상태 키", status],
                ["모델 키", model],
                ["상관 ID", if corr_id.is_empty() { short_id.clone() } else { corr_id }],
                ["기록 시각", ts]
            ]
        }));
    }

    // When semantic-result rows were pruned in 7-day compaction, surface recent live llm_invocation records
    if cases.is_empty() {
        for r in &rl.rows {
            let inv_id = cell_i64(r, 0).unwrap_or(0);
            let cap = cell_str(r, 1);
            let model = cell_str(r, 2);
            let tier = cell_str(r, 3);
            let mode = cell_str(r, 4);
            let p_tok = cell_i64(r, 5).unwrap_or(0);
            let c_tok = cell_i64(r, 6).unwrap_or(0);
            let scope = cell_str(r, 7);
            let corr = cell_str(r, 8);
            let ts = cell_str(r, 9);
            // A bare invocation has no quality verdict, so it must not read as passed or failed.
            let (verdict, badge, tone) = ("review", "평가 전", "tone-neutral");
            let tier_ko = match tier.as_str() {
                "T1" => "비슷한 기록 비교 (T1)",
                "T2" => "모델 추론 (T2)",
                _ => "자동으로 고른 모델",
            };
            let hallucination_label = if assessment_count > 0 {
                "평가표 기록"
            } else {
                "평가 미수집"
            };
            let cap_ko = humanize_capability_ko(&cap);
            let scope_ko = humanize_scope_ko(&scope);
            let mode_ko = match mode.as_str() {
                "enforce" => "실제 적용",
                "shadow" => "관찰 전용",
                "advisory" => "권장 모드",
                _ => mode.as_str(),
            };
            let total_call_tok = p_tok + c_tok;
            cases.push(json!({
                "case_id": format!("llm_{inv_id}"),
                "display_label": format!("{cap_ko} #{inv_id} · {scope_ko}"),
                "score_text": format!("{} 토큰", format_int_commas(total_call_tok)),
                "hallucination_text": hallucination_label,
                "boundary_text": "미측정",
                "verdict": verdict,
                "verdict_badge": badge,
                "verdict_tone": tone,
                "meta": format!("모델 {model}"),
                "recorded_at": ts.clone(),
                "question": format!("{scope_ko}에서 실행된 '{cap_ko}' 모델 호출 기록입니다."),
                "answer": "이 호출의 답변 품질은 아직 평가되지 않았습니다.",
                "rubric_labels": ["호출 단계", "실행 방식", "토큰 사용", "평가 기록"],
                "rubric": [
                    tier_ko.to_string(),
                    mode_ko.to_string(),
                    format!("합계 {} (입력 {} / 출력 {})", format_int_commas(total_call_tok), format_int_commas(p_tok), format_int_commas(c_tok)),
                    String::from("아직 없음")
                ],
                "tech_details": [
                    ["호출 식별자", format!("llm_{inv_id}")],
                    ["원본 기능 키", cap],
                    ["모델 키", model],
                    ["실행 범위 키", scope],
                    ["상관 ID", corr],
                    ["기록 시각", ts]
                ]
            }));
        }
    }

    let pass_cnt = cases
        .iter()
        .filter(|c| c["verdict"].as_str() == Some("pass"))
        .count();
    let review_cnt = cases
        .iter()
        .filter(|c| c["verdict"].as_str() == Some("review"))
        .count();
    let fail_cnt = cases
        .iter()
        .filter(|c| c["verdict"].as_str() == Some("fail"))
        .count();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "assessment_count": assessment_count,
        "semantic_result_count": semantic_result_count,
        "llm_invocation_count": llm_total,
        "pass_count": pass_cnt,
        "review_count": review_cnt,
        "fail_count": fail_cnt,
        "agent_summary": agent_summary,
        "cases": cases
    })
}

/// Panel 6 (`context-selection-comparisons`): Evidence admission receipts & T1/T2 + control-loop comparisons.
pub async fn fetch_context_comparisons(db: &DbHandle) -> Value {
    let (admission_agg, llm_agg, sem_agg, ctrl_agg, graph_meta) = tokio::join!(
        db.query_single_readonly(
            "SELECT COALESCE(value->'receipt'->>'purpose_id', 'unknown') AS purpose, \
             COALESCE(value->'receipt'->>'method_id', 'unknown') AS method, \
             COALESCE(value->'receipt'->>'conflict_status', 'unknown') AS conflict, \
             count(*) \
             FROM state_kv WHERE key LIKE 'decision-evidence-admission:v1:%' \
             GROUP BY 1, 2, 3 ORDER BY 4 DESC LIMIT 10",
        ),
        db.query_single_readonly(
            "SELECT tier, model_key, count(*), \
             COALESCE(round(avg(prompt_tokens)::numeric, 1), 0), \
             COALESCE(round(avg(completion_tokens)::numeric, 1), 0), \
             COALESCE(SUM(prompt_tokens + completion_tokens), 0) \
             FROM llm_invocation GROUP BY 1, 2 ORDER BY 3 DESC LIMIT 30",
        ),
        db.query_single_readonly(
            "SELECT COALESCE(value->'data'->'payload'->>'model', 'unknown') AS model, \
             COALESCE(value->'data'->>'status', 'unknown') AS status, \
             count(*), \
             COALESCE(round(avg((value->'data'->'payload'->>'latency_ms')::numeric), 0), 0), \
             COALESCE(round(avg((value->'data'->'payload'->'usage'->>'total_tokens')::numeric), 0), 0), \
             COALESCE(round(avg((value->'data'->'payload'->'usage'->>'cached_tokens')::numeric), 0), 0) \
             FROM state_kv WHERE key LIKE 'operator-semantic-result:%' \
             GROUP BY 1, 2 ORDER BY 3 DESC LIMIT 30",
        ),
        db.query_single_readonly(
            "SELECT COALESCE(value->>'tier', 'unknown') AS tier, \
             COALESCE(value->>'mode', 'shadow') AS mode, \
             COALESCE(value->>'event_type', 'unknown') AS ev, \
             count(*) \
             FROM state_kv WHERE key LIKE 'measurement:control-loop:v1:%' \
             GROUP BY 1, 2, 3 ORDER BY 4 DESC LIMIT 30",
        ),
        db.query_single_readonly(
            "SELECT \
             (SELECT count(*) FROM ontology_link), \
             (SELECT count(*) FROM inventory_observation_correction_receipt), \
             a.abstain_cnt, \
             a.compliant_cnt \
             FROM ( \
               SELECT \
                 count(*) FILTER (WHERE action_kind = 'control_loop.abstain') AS abstain_cnt, \
                 count(*) FILTER (WHERE action_kind = 'control_loop.compliant') AS compliant_cnt \
               FROM audit_log \
               WHERE action_kind IN ('control_loop.abstain', 'control_loop.compliant') \
             ) a",
        ),
    );

    let (Ok(adm), Ok(llm), Ok(sem), Ok(ctrl), Ok(gm)) =
        (admission_agg, llm_agg, sem_agg, ctrl_agg, graph_meta)
    else {
        return db.not_measured(
            "labs",
            "/api/v1/labs/context-comparisons",
            "postgres_unreachable",
        );
    };

    let admission_total: i64 = adm.rows.iter().filter_map(|r| cell_i64(r, 3)).sum();
    let llm_total: i64 = llm.rows.iter().filter_map(|r| cell_i64(r, 2)).sum();
    let ont_links = gm.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let corr_receipts = gm.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let abstain_7d = gm.rows.first().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let compliant_7d = gm.rows.first().and_then(|r| cell_i64(r, 3)).unwrap_or(0);
    let ctrl_total: i64 = ctrl.rows.iter().filter_map(|r| cell_i64(r, 3)).sum();

    let t1_row = llm.rows.iter().find(|r| cell_str(r, 0) == "T1");
    let t2_row = llm.rows.iter().find(|r| cell_str(r, 0) == "T2");
    let t1_model = t1_row
        .map(|r| cell_str(r, 1))
        .unwrap_or_else(|| String::from("t1.embedding"));
    let t1_calls = t1_row.and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let t1_avg_tok = t1_row.and_then(|r| cell_f64(r, 3)).unwrap_or(0.0);
    let t2_model = t2_row
        .map(|r| cell_str(r, 1))
        .unwrap_or_else(|| String::from("t2.reasoner.primary"));
    let t2_calls = t2_row.and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let t2_avg_tok = t2_row.and_then(|r| cell_f64(r, 3)).unwrap_or(0.0)
        + t2_row.and_then(|r| cell_f64(r, 4)).unwrap_or(0.0);

    let ont_links_fmt = format_int_commas(ont_links);
    let corr_fmt = format_int_commas(corr_receipts);
    let llm_total_fmt = format_int_commas(llm_total);
    let mut comparisons: Vec<Value> = Vec::new();

    // The database holds counts, tokens and response times. Nothing scores the answers, so no row
    // may read as passed, and no row may claim that nothing was left out.
    const QUALITY_UNMEASURED: &str = "판단 품질 미측정";
    let recorded = |unit: &str, calls: i64| {
        if calls > 0 {
            format!("{} {}{unit}", if unit == "회" { "호출" } else { "기록" }, format_int_commas(calls))
        } else {
            String::from("기록 없음")
        }
    };
    let tokens = |calls: i64, average: f64| {
        if calls > 0 { format!("{} 토큰", format_int_commas(average.round() as i64)) } else { String::from("미측정") }
    };

    // Comparison 1: the reasoning model against the embedding model (only when real llm_invocation rows exist)
    if t1_calls > 0 || t2_calls > 0 {
        let both = t1_calls > 0 && t2_calls > 0;
        let bar_pct = if both && t2_avg_tok > 0.0 {
            ((t1_avg_tok / t2_avg_tok) * 100.0).clamp(1.0, 100.0).round() as i64
        } else {
            0
        };
        comparisons.push(json!({
            "id": "pg-llm-t2-vs-t1",
            "display_label": "추론 모델과 임베딩 모델의 호출 비교",
            "display_pair": "추론 모델 (T2) → 임베딩 모델 (T1)",
            "status": "unmeasured",
            "badge": QUALITY_UNMEASURED,
            "cls": "tone-neutral",
            "title": "추론 모델과 임베딩 모델의 호출 비교",
            "policy_pair": format!("{t2_model} → {t1_model}"),
            "calls_delta": format!("{} → {}", recorded("회", t2_calls), recorded("회", t1_calls)),
            "acc_delta": "미측정",
            "tok_delta": format!("{} → {}", tokens(t2_calls, t2_avg_tok), tokens(t1_calls, t1_avg_tok)),
            "lat_delta": "미측정",
            "miss_delta": "미측정",
            "note": "두 모델은 하는 일이 다릅니다. 토큰이 적다고 더 나은 방식이라는 뜻은 아닙니다.",
            "base_name": t2_model,
            "base_display_name": "추론 모델 (T2)",
            "base_calls": recorded("회", t2_calls),
            "base_acc": "미측정",
            "base_tok": tokens(t2_calls, t2_avg_tok),
            "base_lat": "미측정",
            "base_miss": "미측정",
            "cand_name": t1_model,
            "cand_display_name": "임베딩 모델 (T1)",
            "cand_calls": recorded("회", t1_calls),
            "cand_acc": "미측정",
            "cand_tok": tokens(t1_calls, t1_avg_tok),
            "cand_pct": format!("{bar_pct}%"),
            "cand_lat": "미측정",
            "cand_miss": "미측정",
            "overlap": "미측정",
            "omissions": "미측정",
            "saved_src": format!("모델 호출 기록 {llm_total_fmt}건의 평균")
        }));
    }

    // Comparison 2..N: semantic turn groups, each against the reasoning model
    let baseline_sem = sem
        .rows
        .iter()
        .find(|r| cell_str(r, 0).contains("t2.reasoner"))
        .or_else(|| sem.rows.first());
    let base_sem_model = baseline_sem
        .map(|r| cell_str(r, 0))
        .unwrap_or_else(|| String::from("t2.reasoner.primary"));
    let base_sem_cnt = baseline_sem.and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let base_sem_lat = baseline_sem.and_then(|r| cell_f64(r, 3)).unwrap_or(0.0);
    let base_sem_tok = baseline_sem.and_then(|r| cell_f64(r, 4)).unwrap_or(0.0);

    for (idx, r) in sem.rows.iter().enumerate() {
        let model = cell_str(r, 0);
        let st = cell_str(r, 1);
        let cnt = cell_i64(r, 2).unwrap_or(0);
        let lat = cell_f64(r, 3).unwrap_or(0.0);
        let tok = cell_f64(r, 4).unwrap_or(0.0);
        let cached = cell_f64(r, 5).unwrap_or(0.0);
        let tok_pct = if base_sem_tok > 0.0 {
            ((tok / base_sem_tok) * 100.0).clamp(1.0, 100.0).round() as i64
        } else {
            0
        };
        let cache_ratio = if tok > 0.0 { (cached / tok) * 100.0 } else { 0.0 };
        let answered = match st.as_str() {
            "answered" | "direct_response" => "응답함",
            "advisory_response" => "권장 사항으로 응답",
            "held" => "판단 보류",
            _ => "응답 실패",
        };
        comparisons.push(json!({
            "id": format!("pg-sem-{idx}-{st}"),
            "display_label": format!("대화 응답 비교 · {model} · {answered}"),
            "status": "unmeasured",
            "badge": QUALITY_UNMEASURED,
            "cls": "tone-neutral",
            "title": format!("대화 응답 비교 · {model} · {answered}"),
            "policy_pair": format!("{base_sem_model} → {model}"),
            "calls_delta": format!("{} → {}", recorded("건", base_sem_cnt), recorded("건", cnt)),
            "acc_delta": "미측정",
            "tok_delta": format!("{} → {} 토큰", format_int_commas(base_sem_tok.round() as i64), format_int_commas(tok.round() as i64)),
            "lat_delta": format!("{base_sem_lat:.0}ms → {lat:.0}ms"),
            "miss_delta": "미측정",
            "note": "서로 다른 질문에 대한 기록의 평균이라, 같은 질문을 두 번 시험한 결과는 아닙니다.",
            "base_name": base_sem_model.clone(),
            "base_calls": recorded("건", base_sem_cnt),
            "base_acc": "미측정",
            "base_tok": format!("{} 토큰", format_int_commas(base_sem_tok.round() as i64)),
            "base_lat": format!("{base_sem_lat:.0} ms"),
            "base_miss": "미측정",
            "cand_name": model.clone(),
            "cand_calls": recorded("건", cnt),
            "cand_acc": "미측정",
            "cand_tok": format!("{} 토큰", format_int_commas(tok.round() as i64)),
            "cand_pct": format!("{tok_pct}%"),
            "cand_lat": format!("{lat:.0} ms"),
            "cand_miss": "미측정",
            "overlap": "미측정",
            "omissions": "미측정",
            "saved_src": format!("대화 응답 기록 {cnt}건의 평균 · 캐시로 읽은 토큰 {cache_ratio:.1}%")
        }));
    }

    // Rows below count records of one kind. They have no second method to compare with, and say so.
    let single = |id: &str, label: &str, pair: &str, raw_pair: &str, base: (&str, String), cand: (&str, String), note: &str, source: String| {
        json!({
            "id": id,
            "display_label": label,
            "display_pair": pair,
            "status": "unmeasured",
            "badge": QUALITY_UNMEASURED,
            "cls": "tone-neutral",
            "title": label,
            "policy_pair": raw_pair,
            "calls_delta": format!("{} → {}", base.1, cand.1),
            "acc_delta": "미측정",
            "tok_delta": "미측정",
            "lat_delta": "미측정",
            "miss_delta": "미측정",
            "note": note,
            "base_name": base.0,
            "base_display_name": base.0,
            "base_calls": base.1,
            "base_acc": "미측정",
            "base_tok": "미측정",
            "base_lat": "미측정",
            "base_miss": "미측정",
            "cand_name": cand.0,
            "cand_display_name": cand.0,
            "cand_calls": cand.1,
            "cand_acc": "미측정",
            "cand_tok": "미측정",
            "cand_pct": "0%",
            "cand_lat": "미측정",
            "cand_miss": "미측정",
            "overlap": "미측정",
            "omissions": "미측정",
            "saved_src": source
        })
    };

    if let Some(first_adm) = adm.rows.first() {
        let purpose = cell_str(first_adm, 0);
        let method = cell_str(first_adm, 1);
        let conflict = cell_str(first_adm, 2);
        let cnt = cell_i64(first_adm, 3).unwrap_or(0);
        comparisons.push(single(
            "pg-evidence-admission",
            "근거 채택 심사 기록",
            "전체 심사 → 가장 많은 심사 방식",
            &format!("{purpose}: {method} ({conflict})"),
            ("전체 심사", recorded("건", admission_total)),
            ("가장 많은 심사 방식", recorded("건", cnt)),
            "심사한 횟수만 셉니다. 채택한 근거가 옳았는지는 재지 않습니다.",
            format!("근거 채택 심사 기록 {}건", format_int_commas(admission_total)),
        ));
    }

    if sem.rows.is_empty() && !ctrl.rows.is_empty() {
        let of_tier = |tier: &str| -> i64 {
            ctrl.rows
                .iter()
                .filter(|r| cell_str(r, 0).eq_ignore_ascii_case(tier))
                .filter_map(|r| cell_i64(r, 3))
                .sum()
        };
        comparisons.push(single(
            "pg-ctrl-t1-vs-t0",
            "자동 점검을 처리한 단계 비교",
            "유사도 비교 (T1) → 규칙 (T0)",
            "control-loop:t1 → control-loop:t0",
            ("유사도 비교 (T1)", recorded("건", of_tier("t1"))),
            ("규칙 (T0)", recorded("건", of_tier("t0"))),
            "어느 단계가 몇 건을 처리했는지만 셉니다. 어느 쪽이 더 정확한지는 재지 않습니다.",
            format!("자동 점검 측정 {}건", format_int_commas(ctrl_total)),
        ));
        if corr_receipts > 0 || ont_links > 0 {
            comparisons.push(single(
                "pg-correction-receipts",
                "관측 보정 기록과 리소스 관계",
                "관측 보정 → 리소스 관계",
                "inventory-snapshot → ontology-2hop-graph",
                ("관측 보정", recorded("건", corr_receipts)),
                ("리소스 관계", recorded("건", ont_links)),
                "저장된 기록의 수입니다. 빠진 관계가 있는지는 재지 않습니다.",
                format!("관측 보정 기록 {corr_fmt}건 · 리소스 관계 {ont_links_fmt}건"),
            ));
        }
        if abstain_7d > 0 || compliant_7d > 0 {
            comparisons.push(single(
                "pg-abstain-honesty",
                "근거가 부족해 판단을 보류한 기록",
                "준수 판정 → 판단 보류",
                "control_loop.compliant → control_loop.abstain",
                ("준수 판정", recorded("건", compliant_7d)),
                ("판단 보류", recorded("건", abstain_7d)),
                "판정한 횟수와 보류한 횟수입니다. 보류가 옳았는지는 재지 않습니다.",
                String::from("운영 이력의 준수 판정과 판단 보류"),
            ));
        }
    }

    let evidence_badge_count = if admission_total > 0 {
        admission_total
    } else {
        corr_receipts
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "decision_evidence_count": evidence_badge_count,
        "admission_receipt_count": admission_total,
        "correction_receipt_count": corr_receipts,
        "control_loop_measurement_count": ctrl_total,
        "ontology_link_count": ont_links,
        "llm_invocation_count": llm_total,
        "evaluation_count": comparisons.len(),
        "comparisons": comparisons
    })
}
