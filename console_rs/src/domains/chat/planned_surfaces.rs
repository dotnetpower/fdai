// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Charts under an answer, drawn from exactly the records that the answer was written from.

use super::*;
use crate::repos::chat::LookupResult;
use fdai_domain_core::ag_ui_surface::{
    build_calculation_surface, build_call_map_surface, build_cause_candidates_surface, build_change_timeline_surface, build_connection_path_surface, build_lesson_surface, build_metric_line_chart_surface, build_request_flow_surface, MetricLine,
};

const MAX_SURFACES: usize = 4;

fn metric_unit(metric: &str) -> (&'static str, f64) {
    let m = metric.to_ascii_lowercase();
    if m.contains("bytes") {
        ("GiB", 1.0 / 1_073_741_824.0)
    } else if m.contains("percent") || m == "percentage_cpu" || m.contains("availability") {
        ("%", 1.0)
    } else {
        ("", 1.0)
    }
}

/// The unit as Azure names it.
fn azure_unit(unit: &str) -> (&str, f64) {
    match unit {
        "Percent" => ("%", 1.0),
        "MilliSeconds" => ("ms", 1.0),
        "Seconds" => ("s", 1.0),
        "BytesPerSecond" => ("MiB/s", 1.0 / 1_048_576.0),
        "CountPerSecond" => ("/s", 1.0),
        "Count" | "Unspecified" => ("", 1.0),
        other => (other, 1.0),
    }
}

/// `nth` tells the charts of several reads of one source apart.
pub(super) fn metric_lines(result: &LookupResult, nth: usize, now_kst: &str) -> Vec<Value> {
    let mut metrics: Vec<&str> = result.series.iter().map(|s| s.metric.as_str()).collect();
    metrics.dedup();
    metrics
        .iter()
        .enumerate()
        .filter_map(|(i, metric)| {
            let own: Vec<_> = result.series.iter().filter(|s| s.metric == **metric).collect();
            let first = own.first()?;
            let (unit, scale) = if first.unit.is_empty() { metric_unit(metric) } else { azure_unit(&first.unit) };
            let (part_ko, part_en) = if first.of > own.len() {
                (format!(" ({}개 중 상위 {}개)", first.of, own.len()), format!(" (top {} of {})", own.len(), first.of))
            } else {
                Default::default()
            };
            let lines: Vec<MetricLine> = own
                .iter()
                .map(|s| MetricLine {
                    label: s.resource.clone(),
                    points: s.points.iter().map(|(at, v)| (at.clone(), v * scale)).collect(),
                })
                .collect();
            build_metric_line_chart_surface(
                &format!("metric-line-{}-{nth}-{i}", result.source),
                &format!("{metric} 추이{part_ko}"),
                &format!("{metric} over time{part_en}"),
                unit,
                &lines,
                now_kst,
            )
            .map(|s| s.to_json())
        })
        .collect()
}

/// A severity as the screens call it.
fn severity_name(label: &str, english: bool) -> Option<&'static str> {
    let (ko, en) = match label {
        "critical" => ("긴급", "Critical"),
        "high" => ("높음", "High"),
        "medium" => ("보통", "Medium"),
        "low" => ("낮음", "Low"),
        _ => return None,
    };
    Some(if english { en } else { ko })
}

fn counts(result: &LookupResult, english: bool, now_kst: &str) -> Option<Value> {
    let total = result.total?;
    if result.groups.len() < 2 || total < 4 {
        return None;
    }
    let items: Vec<MetricBarItem> = result
        .groups
        .iter()
        .map(|(label, n)| MetricBarItem {
            id: label.clone(),
            label: severity_name(label, english).map_or_else(|| label.clone(), String::from),
            value: Some(*n as f64),
            measured: true,
            unit: if english { String::new() } else { String::from("건") },
            tone: String::from("neutral"),
            detail: String::new(),
        })
        .collect();
    let shown = items.len().min(fdai_domain_core::ag_ui_surface::MAX_BAR_ITEMS);
    let (rest_ko, rest_en) = if items.len() > shown {
        (format!(" · 상위 {shown}개 묶음만 표시"), format!(" · top {shown} groups shown"))
    } else {
        Default::default()
    };
    build_metric_bar_chart_surface(
        &format!("counts-{}", result.source),
        &format!("{} 구성", super::planned_evidence::source_label(&result.source)),
        "Breakdown of the count",
        &format!("전체 {total}건{rest_ko}"),
        &format!("{total} in total{rest_en}"),
        &items,
        now_kst,
    )
    .map(|s| s.to_json())
}

/// The surfaces of one planned turn. Nothing is drawn for a single value or a failed read.
pub(super) fn planned_surfaces(req: &ParsedStreamRequest, planned: &PlannedEvidence) -> Vec<Value> {
    if req.mutation_blocked {
        return Vec::new();
    }
    let english = is_english_dominant_prompt(&req.raw_prompt);
    let now_kst = format_iso_utc_to_kst(&now_utc_iso());
    let mut out: Vec<Value> = Vec::new();
    for (nth, result) in planned.results.iter().enumerate() {
        let at = if result.as_of().is_empty() {
            now_kst.clone()
        } else {
            format_iso_utc_to_kst(result.as_of())
        };
        out.extend(build_connection_path_surface(&format!("way-{nth}"), &result.way, &at).map(|s| s.to_json()));
        out.extend(build_call_map_surface(&format!("calls-{nth}"), &result.way, &at).map(|s| s.to_json()));
        out.extend(build_request_flow_surface(&format!("request-{nth}"), &result.way, &at).map(|s| s.to_json()));
        out.extend(metric_lines(result, nth, &at));
        out.extend(
            build_topology_graph_surface(&format!("links-{}", result.source), &result.links, &at)
                .map(|s| s.to_json()),
        );
        out.extend(
            build_change_timeline_surface(
                "changes-over-time",
                &result.period_ko,
                &result.period_en,
                &result.change_buckets,
                &[],
                &at,
            )
            .map(|s| s.to_json()),
        );
        out.extend(counts(result, english, &at));
        out.extend(build_calculation_surface(&format!("calculation-{nth}"), &result.sheet, &at).map(|s| s.to_json()));
    }
    out.extend(build_cause_candidates_surface("causes", &planned.causes, &now_kst).map(|s| s.to_json()));
    // The way of a connection comes first. Measured lines say more than a count, and the same metric read twice is drawn once.
    out.sort_by_key(|surface| match surface["kind"].as_str() {
        Some("calculation") => -1,
        Some("connection_path" | "call_map" | "request_flow" | "cause_candidates") => 0,
        Some("metric_line_chart") => 1,
        _ => 2,
    });
    let mut drawn: Vec<(Value, Value)> = Vec::new();
    out.retain(|surface| {
        let what = (surface["title_ko"].clone(), surface["payload"]["lines"].as_array().into_iter().flatten().map(|l| l["label"].clone()).collect());
        let new = surface["kind"] != "metric_line_chart" || !drawn.contains(&what);
        drawn.push(what);
        new
    });
    // A calculated table is what was asked for, also for a person who switched drawings off.
    out.retain(|surface| req.include_visuals || surface["kind"] == "calculation");
    out.truncate(MAX_SURFACES);
    // A question to the person below everything that answers theirs.
    if req.include_visuals {
        out.extend(build_lesson_surface("lesson", &planned.lesson, &now_kst).map(|s| s.to_json()));
    }
    for surface in &mut out {
        speak_one_language(surface, english);
    }
    out
}

/// What was read for the answer, as the summary card under it.
pub(super) fn planned_insight(planned: &PlannedEvidence, v_status: &str, epistemic: &str, followups: &[String]) -> Value {
    let checked = match v_status {
        "v_claim_passed" => "기록과 대조 통과",
        "v_claim_retried_passed" => "다시 써서 대조 통과",
        "fail_closed_verified_evidence" => "답변이 기록과 달라 기록만 표시",
        "order_prepared" => "양식만 준비함",
        "records_shown" => "AI 답변 없이 기록만 표시",
        "partial_records" => "일부 기록만 봄",
        "denied_read_only" => "변경 요청이라 실행하지 않음",
        _ => "기록과 대조하지 않음",
    };
    // An answer without one record must not say that the records confirm it. A prepared form needs none.
    let is_empty = v_status != "order_prepared" && planned.results.iter().all(|r| r.total.unwrap_or(0) == 0);
    let epistemic = if is_empty && epistemic == "observed_fact" { "no_records" } else { epistemic };
    json!({
        "headline": if is_empty { String::from("확인된 기록 없음") } else { format!("기록 {}종 조회 · {checked}", planned.results.len()) },
        "epistemic_mode": epistemic,
        "verification_status": v_status,
        "tools_executed": [],
        "key_findings": planned.results.iter().map(|r| {
            let label = super::planned_evidence::source_label(&r.source);
            match r.total {
                Some(total) => format!("{label} {total}건 · {}", r.what),
                None => format!("{label}: 읽지 못했습니다"),
            }
        }).collect::<Vec<_>>(),
        "next_checks": followups,
        "access_needs": planned.access.missing,
        "read_as_person": planned.access.as_person,
        "person_lacks": planned.access.person_lacks,
        "lent_by_other": planned.access.lent_by_other,
        "outside_asks": planned.outside_asks
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::chat::LookupSeries;
    use fdai_domain_core::conversation_grounding::evidence_plan::EvidencePlan;

    fn planned(result: LookupResult) -> PlannedEvidence {
        PlannedEvidence {
            plan: EvidencePlan::default(),
            results: vec![result],
            model: None,
            usage: None,
            prompt: None,
            plan_ms: 0,
            read_ms: 0,
            order: Default::default(),
            notes: Vec::new(),
            gaps: Vec::new(),
            failed_reads: Vec::new(),
            access: Default::default(),
            points: Vec::new(),
            verdict_known: false,
            sound_points: Vec::new(),
            causes: Vec::new(),
            lesson: Value::Null,
            added: Vec::new(),
            screens: String::new(),
            scope: chat_scope::AppliedScope::default(),
            asked_plan: None,
            outside_asks: Vec::new(),
        }
    }

    #[test]
    fn an_answer_without_a_record_does_not_say_that_the_records_confirm_it() {
        let with = |total: Option<i64>, status: &str| {
            let insight = planned_insight(&planned(LookupResult { source: String::from("log"), total, ..LookupResult::default() }), status, "observed_fact", &[]);
            (insight["headline"].as_str().unwrap_or("").to_string(), insight["epistemic_mode"].as_str().unwrap_or("").to_string())
        };
        for total in [Some(0), None] {
            assert_eq!(with(total, "unverified"), (String::from("확인된 기록 없음"), String::from("no_records")));
        }
        assert_eq!(with(Some(2), "v_claim_passed").1, "observed_fact");
        assert_eq!(with(Some(0), "order_prepared").1, "observed_fact");
    }

    #[test]
    fn a_measured_line_is_drawn_and_a_failed_read_draws_nothing() {
        let req = parse_stream_request(&json!({"message": "CPU 추이", "include_visuals": true}));
        let result = LookupResult {
            source: String::from("metric"),
            total: Some(1),
            series: vec![LookupSeries {
                resource: String::from("vm-a"),
                metric: String::from("percentage_cpu"),
                points: vec![(String::from("12-26 10:00"), 10.0), (String::from("12-26 10:05"), 20.0)],
                ..LookupSeries::default()
            }],
            ..LookupResult::default()
        };
        let drawn = planned_surfaces(&req, &planned(result));
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0]["kind"], "metric_line_chart");
        assert_eq!(drawn[0]["payload"]["lines"][0]["points"][1]["value"], 20.0);
        // What was read live brings the unit of Azure, and the same metric is drawn once.
        let live = |unit: &str, of: usize| LookupResult {
            source: String::from("azure_live"),
            total: Some(1),
            series: vec![LookupSeries { resource: String::from("vm-a"), metric: String::from("Network In"), unit: unit.to_string(), of, points: vec![(String::from("a"), 1_048_576.0), (String::from("b"), 0.0)] }],
            ..LookupResult::default()
        };
        let mut twice = planned(live("BytesPerSecond", 1));
        twice.results.push(live("BytesPerSecond", 1));
        twice.results.push(live("Percent", 9));
        let drawn = planned_surfaces(&req, &twice);
        assert_eq!(drawn.len(), 2);
        assert_eq!((&drawn[0]["payload"]["unit"], &drawn[0]["payload"]["lines"][0]["points"][0]["value"]), (&json!("MiB/s"), &json!(1.0)));
        assert_eq!(drawn[1]["title_ko"], "Network In 추이 (9개 중 상위 1개)");
        let failed = LookupResult { groups: vec![(String::from("a"), 1), (String::from("b"), 9)], ..LookupResult::default() };
        assert!(planned_surfaces(&req, &planned(failed)).is_empty());
    }
}
