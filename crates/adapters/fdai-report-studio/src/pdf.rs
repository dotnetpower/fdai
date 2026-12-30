// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The PDF: a fixed page template and one data file, compiled by the engine that the Console already has.
//!
//! The text of a report is only ever data for the template, so it cannot change the document.

use serde_json::{json, Value};

use crate::brand;
use crate::figures::{
    change_of, is_open, is_overdue, ordered, ordered_actions, statements, timing, timing_text, urgent_actions, Derived,
};
use crate::layout::place;
use crate::model::{
    Action, ActionState, Audience, Coverage, Finding, Locale, Priority, Reach, ReportBundle, StatementKind,
    StepKind, Verdict,
};
use crate::xlsx::marks;
use crate::StudioError;

/// Name under which the template reads its data.
pub const DATA_FILE: &str = "data.json";
/// The template. Give it to the PDF engine together with [`files`].
pub const TEMPLATE: &str = include_str!("report.typ");

pub(crate) fn thousands(v: u64) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The due date in words that need no calculation.
pub(crate) fn left(b: &ReportBundle, a: &Action) -> String {
    let ko = b.meta.locale == Locale::Ko;
    if a.state == ActionState::Verified {
        return b.meta.locale.t("done", "완료").into();
    }
    let Some(due) = a.due else { return String::new() };
    let n = b.meta.days_until(due);
    match (ko, n) {
        (true, n) if n < 0 => format!("{}일 경과", -n),
        (true, 0) => "오늘".into(),
        (true, n) => format!("{n}일 남음"),
        (false, -1) => "1 day past due".into(),
        (false, 1) => "1 day left".into(),
        (false, n) if n < 0 => format!("{} days past due", -n),
        (false, 0) => "today".into(),
        (false, n) => format!("{n} days left"),
    }
}

/// The due date, or that there is none yet.
pub(crate) fn due_date(b: &ReportBundle, a: &Action) -> String {
    match a.due {
        Some(due) => b.meta.local(due).date(),
        None if a.state == ActionState::Verified => String::new(),
        None => b.meta.locale.t("To be set", "지정 필요").into(),
    }
}

/// The note under a number of the first page.
pub(crate) fn card_note(b: &ReportBundle, d: &Derived, key: &str) -> String {
    let l = b.meta.locale;
    let ko = l == Locale::Ko;
    match key {
        "open" => match d.trend(b) {
            Some(v) if ko => format!("지난 보고서보다 {v:+}"),
            Some(v) => format!("{v:+} since the last report"),
            None => l.t("no earlier report", "비교할 지난 보고서 없음").into(),
        },
        "overdue" | "verified" | "contradicted" => {
            if ko { format!("전체 조치 {}건", b.actions.len()) } else { format!("of {} actions", b.actions.len()) }
        }
        "sources_gap" => {
            if ko { format!("전체 자료 {}종", b.sources.len()) } else { format!("of {} sources", b.sources.len()) }
        }
        _ => l.t("priority P1", "우선순위 P1").into(),
    }
}

fn priority(p: Priority) -> Value {
    json!({"code": p.code(), "color": p.color(), "dark": p <= Priority::P2})
}

/// Reasons why a closed or harmless finding needs nothing.
pub(crate) fn basis(f: &Finding) -> Option<&crate::model::Statement> {
    let kind = if f.verdict == Verdict::Normal { StatementKind::NormalBasis } else { StatementKind::Fact };
    let first = statements(f, kind).next();
    first
}

fn labels(l: Locale) -> Value {
    json!({
        "first": l.t("First priority", "우선 확인 사항"),
        "lines": l.t("Other points", "함께 확인할 내용"),
        "trend": l.t("Open risks by period", "기간별 남은 위험"),
        "decide": l.t("Recommended next actions", "우선 조치 권장 사항"),
        "id": "ID", "action": l.t("Action", "조치"), "todo": l.t("What to do", "조치 내용"), "owner": l.t("Owner", "담당"), "due": l.t("Due", "기한"),
        "risks": l.t("Open risks", "남은 위험"),
        "risks_note": l.t("In order of priority. The ID leads to the same row in the Excel file.", "우선순위 순서입니다. ID는 엑셀 파일에서도 같습니다."),
        "priority": l.t("Priority", "순위"), "risk": l.t("Risk", "위험"), "verdict": l.t("Verdict", "판정"), "change": l.t("Change", "지난번 대비"),
        "closed": l.t("Resolved, or no action needed", "해결됐거나 조치가 필요 없는 항목"), "item": l.t("Item", "항목"),
        "corrections": l.t("Corrected verdicts", "판정 정정 사항"),
        "corrections_note": l.t("The earlier verdict, the current verdict and the reason for the change.", "지난 보고서의 판정과 현재 판정, 정정한 이유입니다."),
        "allowed": l.t("Background", "허용된 배경"),
        "allowed_note": l.t("The related rights and settings. Adjusting them helps to prevent similar cases.", "관련된 권한과 설정입니다. 이 부분을 조정하면 비슷한 일을 예방하는 데 도움이 됩니다."),
        "reason": l.t("Reason", "이유"), "record": l.t("Record", "근거"),
        "timeline": l.t("Order of events", "시간 순서"), "impact": l.t("What it touched", "영향 범위"), "questions": l.t("Confirmed facts and open points", "확인된 내용과 추가 확인이 필요한 내용"),
        "question": l.t("Question", "질문"), "fact": l.t("Fact", "사실"), "judgement": l.t("[Judgement]", "[판단]"), "limit": l.t("Limit", "한계"),
        "actions": l.t("Actions and due dates", "조치와 기한"), "state": l.t("State", "상태"), "seen": l.t("What the check saw", "확인 결과"),
        "limits": l.t("Limits of this report", "확인 범위의 한계"),
        "limits_note": l.t("Where data is limited, these records alone cannot show whether a risk exists.", "확인이 제한된 범위는 이 자료만으로 위험 여부를 판단할 수 없습니다."),
        "source": l.t("Source", "자료"), "coverage": l.t("Coverage", "확인 정도"), "gap": l.t("Limit, and how to complete the data", "확인이 제한된 내용과 보완 방법"), "acts": l.t("Acts", "활동"),
        "empty": l.t("Empty items and the reasons", "비어 있는 항목과 이유"), "why": l.t("Reason", "이유"),
        "reasons": l.t("Reasons and records", "판단 근거"),
        "reasons_note": l.t("[Inference] goes further than the records. The IDs lead to the rows in the Excel file.", "[추정]은 기록보다 앞선 판단입니다. ID는 엑셀 파일의 기록을 가리킵니다."),
        "numbers": l.t("How the numbers are counted", "수치 산정 기준"), "number": l.t("Number", "숫자"), "value": l.t("Value", "값"), "how": l.t("How", "산정 기준"),
    })
}

/// Everything the template shows.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn data(b: &ReportBundle, d: &Derived) -> Value {
    let l = b.meta.locale;
    let ko = l == Locale::Ko;
    let m = &b.meta;
    let order = ordered(b);
    let detail = m.audience != Audience::Executive;
    let finding = |f: &Finding| json!({
        "id": f.id, "priority": priority(f.priority), "title": f.title, "plain": f.plain, "open": is_open(f),
        "verdict": f.verdict.label(l), "change": change_of(b, f).label(l),
    });
    let cards: Vec<Value> = ["open", "open_p1", "overdue", "sources_gap"]
        .iter()
        .filter_map(|k| d.figure(k))
        .map(|f| json!({"label": f.label, "value": thousands(f.value), "note": card_note(b, d, f.key)}))
        .collect();
    let sentence = |s: &crate::model::Statement| json!({
        "kind": if s.kind == StatementKind::Inference { format!("[{}]", s.kind.label(l)) } else { s.kind.label(l).to_string() },
        "text": s.text, "refs": s.evidence,
    });
    let corrections: Vec<Value> = order
        .iter()
        .filter(|f| d.changes.corrected.contains(&f.id))
        .map(|f| {
            let from = b.previous.as_ref().and_then(|p| p.findings.iter().find(|x| x.id == f.id)).map_or("", |p| p.verdict.label(l));
            // The first sentence repeats the two verdicts that stand above it.
            json!({"id": f.id, "title": f.title, "from": from, "to": f.verdict.label(l),
                "reasons": statements(f, StatementKind::Correction).skip(1).map(sentence).collect::<Vec<_>>()})
        })
        .collect();
    let allowed: Vec<Value> = order
        .iter()
        .filter(|f| is_open(f))
        .filter_map(|f| {
            let v: Vec<_> = statements(f, StatementKind::WhyAllowed).collect();
            let mut refs: Vec<&String> = v.iter().flat_map(|s| &s.evidence).collect();
            refs.dedup();
            (!v.is_empty()).then(|| json!({"id": f.id, "title": f.title, "sentences": v.iter().map(|s| &s.text).collect::<Vec<_>>(), "refs": refs}))
        })
        .collect();
    let incidents: Vec<Value> = b.incidents.iter().map(|i| {
        let boxes = place(i);
        let find = |id: &str| boxes.iter().find(|p| p.id == id);
        let reach = |id: &str| i.nodes.iter().find(|n| n.id == id).map(|n| n.reach);
        let t = timing(i);
        let mut seen = false;
        json!({
            "title": format!("{} {}", i.id, i.title),
            "timing": t.map_or(String::new(), |t| timing_text(l, t)),
            "steps": i.steps.iter().map(|s| {
                let gap = (s.kind == StepKind::Detection && !seen).then_some(t).flatten().map(|t| {
                    let x = crate::figures::duration(l, t.to_detection);
                    if ko { format!("첫 활동에서 {x} 뒤 첫 알림이 발생했습니다") } else { format!("the first alert came {x} after the first act") }
                });
                seen |= s.kind == StepKind::Detection;
                let at = m.local(s.at);
                json!({"at": format!("{} {}", at.short_date(), at.time()), "kind": s.kind, "label": s.kind.label(l), "title": s.title, "detail": s.detail, "refs": s.evidence, "gap": gap})
            }).collect::<Vec<_>>(),
            "boxes": i.nodes.iter().filter_map(|n| find(&n.id).map(|p| json!({
                "x": p.x, "y": p.y, "w": p.w, "h": p.h, "label": n.label, "detail": n.detail, "reach": n.reach}))).collect::<Vec<_>>(),
            "edges": i.edges.iter().filter_map(|e| {
                let (a, z) = (find(&e.from)?, find(&e.to)?);
                Some(json!({"x1": a.x + a.w, "y1": a.y + a.h / 2.0, "x2": z.x, "y2": z.y + z.h / 2.0, "bend": 0.5,
                    "dashed": reach(&e.to) != Some(Reach::Used), "label": e.label}))
            }).collect::<Vec<_>>(),
            "legend": Reach::ALL.iter().map(|r| json!({"reach": r, "label": r.label(l)})).collect::<Vec<_>>(),
            "questions": i.questions.iter().map(|q| json!({"question": q.question, "fact": q.fact, "judgement": q.judgement, "limit": q.limit, "refs": q.evidence})).collect::<Vec<_>>(),
        })
    }).collect();
    let actions = ordered_actions(b);
    json!({
        "colors": {"ink": brand::INK, "muted": brand::MUTED, "line": brand::LINE, "rule": brand::RULE, "soft": brand::SOFT, "accent": brand::ACCENT,
            "alarm": brand::ALARM, "detection": brand::DETECTION, "done": brand::DONE, "closed": brand::CLOSED, "possible": brand::POSSIBLE},
        "cover": [m.organization.clone(), m.period()],
        "cover_foot": [crate::xlsx::edition(b), m.report_id.clone(), format!("{} {}", m.local(m.generated_at).minute(), m.utc_offset_label)],
        "lang": l.t("en", "ko"),
        "title": m.title,
        "report_id": m.report_id,
        "running": format!("{}  ·  {}", m.organization, m.period()),
        "subtitle": ([m.organization.clone(), m.period(), crate::xlsx::edition(b),
            format!("{} {} {}", l.t("made", "작성"), m.local(m.generated_at).minute(), m.utc_offset_label)].join("  ·  ")),
        "mark": marks(b).join(" · "),
        "labels": labels(l),
        "lead": d.headlines.first().map_or("", |h| h.text.as_str()),
        "cards": cards,
        "headlines": d.headlines.iter().map(|h| json!({"title": h.title, "text": h.text, "refs": h.refs})).collect::<Vec<_>>(),
        "priorities": Priority::ALL.iter().map(|p| json!({"code": p.code(), "color": p.color(), "meaning": p.meaning(l)})).collect::<Vec<_>>(),
        "trend": b.history.iter().map(|h| json!({"label": h.label, "values": h.values(), "total": h.values().iter().sum::<u32>()})).collect::<Vec<_>>(),
        "decisions": urgent_actions(b).iter().take(5).map(|a| json!({"id": a.id, "title": a.title, "owner": a.owner_label(l),
            "due": format!("{}  {}", due_date(b, a), left(b, a)).trim(), "late": is_overdue(b, a.due, a.state)})).collect::<Vec<_>>(),
        "findings": order.iter().map(|f| finding(f)).collect::<Vec<_>>(),
        "closed": order.iter().filter(|f| !is_open(f)).map(|f| {
            let s = basis(f);
            json!({"id": f.id, "title": f.title, "verdict": if f.state == crate::model::FindingState::Resolved { l.t("Resolved", "해결") } else { f.verdict.label(l) },
                "change": change_of(b, f).label(l), "why": s.map_or("", |s| s.text.as_str()), "refs": s.map_or(Vec::new(), |s| s.evidence.clone())})
        }).collect::<Vec<_>>(),
        "corrections": corrections,
        "allowed": allowed,
        "incidents": if detail { incidents } else { Vec::new() },
        "actions_note": d.headlines.iter().find(|h| h.title == l.t("Actions", "조치")).map_or("", |h| h.text.as_str()),
        "limits_line": d.headlines.iter().find(|h| h.title == l.t("Limited data", "확인 범위의 한계")).map_or("", |h| h.text.as_str()),
        "actions": actions.iter().map(|a| json!({"id": a.id, "title": a.title, "owner": a.owner_label(l), "state": a.state.label(l), "done": a.state == ActionState::Verified,
            "owned": !a.owner.is_empty(), "dated": a.due.is_some(),
            "alarm": a.state == ActionState::Contradicted || a.state == ActionState::Claimed, "seen": a.check_result, "refs": a.check_evidence,
            "findings": order.iter().filter(|f| f.actions.contains(&a.id)).map(|f| &f.id).collect::<Vec<_>>(),
            "due": due_date(b, a), "left": left(b, a), "late": is_overdue(b, a.due, a.state)})).collect::<Vec<_>>(),
        "sources": b.sources.iter().map(|s| json!({"id": s.id, "name": s.name, "coverage": s.coverage.label(l),
            "gap": if s.coverage == Coverage::Complete { "" } else { s.gap.as_str() }, "rows": s.rows.map_or_else(|| "-".to_string(), thousands)})).collect::<Vec<_>>(),
        "gaps": b.gaps,
        "reasons": if m.audience == Audience::Security {
            order.iter().filter(|f| is_open(f)).map(|f| json!({"id": f.id, "title": f.title, "sentences": f.statements.iter().map(sentence).collect::<Vec<_>>()})).collect::<Vec<_>>()
        } else { Vec::new() },
        "figures": d.figures.iter().map(|f| json!({"label": f.label, "value": thousands(f.value), "definition": f.definition})).collect::<Vec<_>>(),
    })
}

/// The data file for the template.
///
/// # Errors
/// Fails only when the values cannot be written as JSON.
pub fn files(b: &ReportBundle, d: &Derived) -> Result<Vec<(&'static str, Vec<u8>)>, StudioError> {
    Ok(vec![
        (DATA_FILE, data_file(b, d)?),
        ("logo.png", brand::LOCKUP.to_vec()),
        ("cover.jpg", brand::PANEL_WIDE.to_vec()),
    ])
}

/// The values of the report alone.
///
/// # Errors
/// Fails only when the values cannot be written as JSON.
pub fn data_file(b: &ReportBundle, d: &Derived) -> Result<Vec<u8>, StudioError> {
    Ok(serde_json::to_vec(&data(b, d))?)
}
