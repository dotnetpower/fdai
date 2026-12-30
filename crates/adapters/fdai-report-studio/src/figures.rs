// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Every number of a report, computed once.

use crate::model::{
    ActionState, Coverage, Finding, FindingState, Locale, Priority, ReportBundle, StatementKind,
    Verdict,
};

/// One number that all files must show with the same label and value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Figure {
    pub key: &'static str,
    pub label: &'static str,
    pub value: u64,
    /// How it is counted, for the glossary.
    pub definition: &'static str,
}

/// What changed since the previous report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub added: Vec<String>,
    pub resolved: Vec<String>,
    pub corrected: Vec<String>,
    pub continuing: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Added,
    Resolved,
    Corrected,
    Continuing,
    /// No earlier report, or no risk to compare.
    None,
}

impl Change {
    #[must_use]
    pub fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Added => l.t("New", "새로 발견"),
            Self::Resolved => l.t("Resolved", "해결"),
            Self::Corrected => l.t("Corrected", "판정 정정"),
            Self::Continuing => l.t("Continuing", "계속"),
            Self::None => l.t("Not compared", "해당 없음"),
        }
    }
}

/// One line of the summary, with the IDs a reader can follow.
#[derive(Clone, Debug)]
pub struct Headline {
    pub title: String,
    pub text: String,
    pub refs: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Derived {
    pub figures: Vec<Figure>,
    pub open_by_priority: [u64; 4],
    pub changes: Changes,
    pub headlines: Vec<Headline>,
}

#[must_use]
pub fn is_open(f: &Finding) -> bool {
    f.state == FindingState::Open && f.verdict.is_risk()
}

#[must_use]
pub fn change_of(b: &ReportBundle, f: &Finding) -> Change {
    let Some(prev) = &b.previous else {
        return Change::None;
    };
    match prev.findings.iter().find(|p| p.id == f.id) {
        // Regular work and refused attempts are no new risk, so the number fits the open risks.
        None if is_open(f) => Change::Added,
        None => Change::None,
        Some(p) if p.verdict != f.verdict => Change::Corrected,
        Some(p) if f.state == FindingState::Resolved && p.state == FindingState::Open => Change::Resolved,
        Some(_) => Change::Continuing,
    }
}

#[must_use]
pub fn is_overdue(b: &ReportBundle, due: Option<i64>, state: ActionState) -> bool {
    state != ActionState::Verified && due.is_some_and(|due| b.meta.days_until(due) < 0)
}

/// Findings in reading order: open before closed, then priority, then the order of the facts.
#[must_use]
pub fn ordered(b: &ReportBundle) -> Vec<&Finding> {
    let mut v: Vec<&Finding> = b.findings.iter().collect();
    v.sort_by_key(|f| (!is_open(f), f.priority));
    v
}

/// Actions in reading order: done ones last, then the due date, then the priority of the risk.
#[must_use]
pub fn ordered_actions(b: &ReportBundle) -> Vec<&crate::model::Action> {
    let mut first: std::collections::HashMap<&str, (bool, Priority)> = std::collections::HashMap::new();
    for f in &b.findings {
        for a in &f.actions {
            let rank = (!is_open(f), f.priority);
            let known = first.entry(a).or_insert(rank);
            *known = rank.min(*known);
        }
    }
    let mut v: Vec<_> = b.actions.iter().collect();
    v.sort_by_key(|a| (a.state == ActionState::Verified, a.due_order(), first.get(a.id.as_str()).copied().unwrap_or((true, Priority::P4))));
    v
}

impl Derived {
    #[must_use]
    pub fn new(b: &ReportBundle) -> Self {
        let l = b.meta.locale;
        let open: Vec<&Finding> = b.findings.iter().filter(|f| is_open(f)).collect();
        let open_by_priority =
            Priority::ALL.map(|p| open.iter().filter(|f| f.priority == p).count() as u64);
        let mut changes = Changes::default();
        for f in ordered(b) {
            let id = f.id.clone();
            match change_of(b, f) {
                Change::Added => changes.added.push(id),
                Change::Resolved => changes.resolved.push(id),
                Change::Corrected => changes.corrected.push(id),
                Change::Continuing => changes.continuing.push(id),
                Change::None => {}
            }
        }
        let state = |s: ActionState| b.actions.iter().filter(|a| a.state == s).count() as u64;
        let overdue = b
            .actions
            .iter()
            .filter(|a| is_overdue(b, a.due, a.state))
            .count() as u64;
        let unseen = b
            .sources
            .iter()
            .filter(|s| s.coverage != Coverage::Complete)
            .count() as u64;
        let verdict = |v: Verdict| open.iter().filter(|f| f.verdict == v).count() as u64;
        let fig = |key, en, ko, value, den, dko| Figure {
            key,
            label: l.t(en, ko),
            value,
            definition: l.t(den, dko),
        };
        let figures = vec![
            fig("open", "Open risks", "남은 위험", open.len() as u64,
                "Findings that are not resolved at the report date. Refused attempts and regular work do not count.",
                "보고 시점에 해결되지 않은 확인 사항 수입니다. 막힌 시도와 정상으로 추정한 일은 세지 않습니다."),
            fig("open_p1", "Recommended first", "우선 조치 권장", open_by_priority[0],
                "Open risks with priority P1.", "남은 위험 가운데 우선순위 P1인 수입니다."),
            fig("confirmed", "Confirmed risks", "확정된 위험", verdict(Verdict::Confirmed),
                "Open risks that records prove.", "남은 위험 가운데 기록으로 증명된 수입니다."),
            fig("undecided", "Risks to review further", "추가 확인이 필요한 위험", verdict(Verdict::NeedsReview),
                "Open risks that records alone cannot decide.",
                "남은 위험 가운데 기록만으로 판단할 수 없는 수입니다."),
            fig("added", "New", "새로 발견", changes.added.len() as u64,
                "Open risks that the previous report did not have.", "남은 위험 가운데 지난 보고서에 없던 수입니다."),
            fig("resolved", "Resolved", "해결", changes.resolved.len() as u64,
                "Findings of the previous report that are resolved now.",
                "지난 보고서에 있었고 이번에 해결된 확인 사항 수입니다."),
            fig("corrected", "Corrected verdicts", "판정 정정", changes.corrected.len() as u64,
                "Findings whose verdict differs from the previous report.",
                "지난 보고서와 판정이 달라진 확인 사항 수입니다."),
            fig("actions", "Actions", "전체 조치", b.actions.len() as u64,
                "All actions in this report.", "이 보고서에 있는 조치 수입니다."),
            fig("verified", "Done, seen in records", "기록으로 확인한 완료", state(ActionState::Verified),
                "Actions whose completion a record shows.", "완료된 사실이 기록에서 확인된 조치 수입니다."),
            fig("contradicted", "Follow-up advised", "완료 보고 후 추가 확인", state(ActionState::Contradicted),
                "Actions reported as done while a record shows that the risk is still there.",
                "완료로 보고됐으며 기록에는 위험이 남아 있는 조치 수입니다."),
            fig("overdue", "Actions past their due date", "기한 경과 조치", overdue,
                "Actions past their due date at the report date without a record of completion.",
                "보고 시점에 기한이 경과했고 완료 기록이 없는 조치 수입니다."),
            fig("activities", "Activities examined", "살펴본 활동", b.activities.iter().map(|a| u64::from(a.count)).sum(),
                "Sum of the counts on the activity sheet.", "활동 기록 시트에 있는 횟수의 합계입니다."),
            fig("subscriptions", "Subscriptions", "구독", b.subscriptions.len() as u64,
                "Subscriptions in the scope of the report.", "보고 범위에 든 구독 수입니다."),
            fig("sources_gap", "Sources with limited data", "확인이 제한된 자료", unseen,
                "Sources that were read only in part or not at all.",
                "일부만 확인했거나 확인하지 못한 자료 수입니다."),
        ];
        let mut d = Self {
            figures,
            open_by_priority,
            changes,
            headlines: Vec::new(),
        };
        d.headlines = headlines(b, &d);
        d
    }

    #[must_use]
    pub fn get(&self, key: &str) -> u64 {
        self.figures
            .iter()
            .find(|f| f.key == key)
            .map_or(0, |f| f.value)
    }

    #[must_use]
    pub fn figure(&self, key: &str) -> Option<&Figure> {
        self.figures.iter().find(|f| f.key == key)
    }

    /// Change of the open risks against the previous period, when there is one.
    #[must_use]
    pub fn trend(&self, b: &ReportBundle) -> Option<i64> {
        let n = b.history.len();
        if b.previous.is_none() || n < 2 {
            return None;
        }
        let sum = |i: usize| b.history[i].values().iter().map(|v| i64::from(*v)).sum::<i64>();
        Some(sum(n - 1) - sum(n - 2))
    }
}

/// The summary lines. A rule writes them from the figures, so they hold nothing the figures do not.
fn headlines(b: &ReportBundle, d: &Derived) -> Vec<Headline> {
    let l = b.meta.locale;
    let ko = l == Locale::Ko;
    let mut out = Vec::new();
    let order = ordered(b);
    if let Some(top) = order.iter().find(|f| is_open(f)) {
        out.push(Headline {
            title: l.t("First priority", "우선 확인 사항").into(),
            text: top.plain.clone(),
            refs: vec![top.id.clone()],
        });
    }
    if let Some(t) = d.trend(b) {
        let (added, resolved, open) = (d.get("added"), d.get("resolved"), d.get("open"));
        let dir = if ko {
            match t {
                0 => String::from("지난 보고서와 같습니다"),
                t if t > 0 => format!("지난 보고서보다 {t}건 늘었습니다"),
                t => format!("지난 보고서보다 {}건 줄었습니다", -t),
            }
        } else {
            match t {
                0 => String::from("the same as in the last report"),
                t if t > 0 => format!("{t} more than in the last report"),
                t => format!("{} fewer than in the last report", -t),
            }
        };
        let mut refs = d.changes.added.clone();
        refs.extend(d.changes.resolved.clone());
        out.push(Headline {
            title: l.t("Change", "변동 사항").into(),
            text: if ko {
                format!("남은 위험은 {open}건으로 {dir}. 새로 {added}건을 발견했고 {resolved}건을 해결했습니다.")
            } else {
                format!("Open risks: {open}, {dir}. New: {added}. Resolved: {resolved}.")
            },
            refs,
        });
    }
    if !b.actions.is_empty() {
        let (all, done, over, contra) =
            (d.get("actions"), d.get("verified"), d.get("overdue"), d.get("contradicted"));
        let mut text = if ko {
            let undated = b.actions.iter().filter(|a| a.state != ActionState::Verified).all(|a| a.due.is_none()) && done < all;
            match (done, over) {
                (0, 0) if undated => format!("조치 {all}건은 아직 완료 기록이 없으며, 기한도 지정되지 않았습니다."),
                (_, 0) if undated => format!("조치 {all}건 가운데 {done}건은 완료를 기록으로 확인했으며, 나머지는 기한이 지정되지 않았습니다."),
                (0, 0) => format!("조치 {all}건은 아직 완료 기록이 없으며, 기한이 경과한 조치는 없습니다."),
                (0, _) => format!("조치 {all}건은 아직 완료 기록이 없으며, {over}건은 기한이 경과했습니다."),
                (_, 0) => format!("조치 {all}건 가운데 {done}건은 완료를 기록으로 확인했으며, 기한이 경과한 조치는 없습니다."),
                _ => format!("조치 {all}건 가운데 {done}건은 완료를 기록으로 확인했고, {over}건은 기한이 경과했습니다."),
            }
        } else {
            format!("Records show {done} of {all} actions as done. Past the due date: {over}.")
        };
        if contra > 0 {
            text.push_str(&if ko {
                format!(" {contra}건은 완료로 보고됐으나 기록에 위험이 남아 있어 추가 확인을 권장합니다.")
            } else {
                format!(" {contra} {} reported as done. Records still show the risk, so a follow-up is advised.", if contra == 1 { "was" } else { "were" })
            });
        }
        out.push(Headline {
            title: l.t("Actions", "조치").into(),
            text,
            refs: b
                .actions
                .iter()
                .filter(|a| a.state == ActionState::Contradicted || is_overdue(b, a.due, a.state))
                .map(|a| a.id.clone())
                .collect(),
        });
    }
    if !d.changes.corrected.is_empty() {
        let n = d.changes.corrected.len();
        out.push(Headline {
            title: l.t("Corrections", "판정 정정 사항").into(),
            text: if ko {
                format!("지난 보고서의 판정 {n}건을 정정했습니다. 정정한 이유와 근거를 함께 적었습니다.")
            } else {
                format!("Corrected verdicts of the last report: {n}. The reason and the records are given with each.")
            },
            refs: d.changes.corrected.clone(),
        });
    }
    let gaps: Vec<_> = b
        .sources
        .iter()
        .filter(|s| s.coverage != Coverage::Complete)
        .collect();
    if !gaps.is_empty() {
        let (n, all) = (gaps.len(), b.sources.len());
        out.push(Headline {
            title: l.t("Limited data", "확인 범위의 한계").into(),
            text: if ko && n == all {
                format!("자료 {all}종 모두 확인이 제한됐습니다. 이 범위의 위험 여부는 추가 자료가 있어야 판단할 수 있습니다.")
            } else if ko {
                format!("자료 {all}종 가운데 {n}종은 확인이 제한됐습니다. 이 범위의 위험 여부는 추가 자료가 있어야 판단할 수 있습니다.")
            } else {
                format!("{n} of {all} sources had limited data. More data is needed to judge the risk there.")
            },
            refs: gaps.iter().map(|s| s.id.clone()).collect(),
        });
    }
    out
}

/// Statements of one kind, in order.
pub fn statements(f: &Finding, kind: StatementKind) -> impl Iterator<Item = &crate::model::Statement> {
    f.statements.iter().filter(move |s| s.kind == kind)
}

/// How long an incident ran before it was noticed and before it was stopped, in minutes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    pub to_detection: i64,
    pub to_response: i64,
}

#[must_use]
pub fn timing(i: &crate::model::Incident) -> Option<Timing> {
    use crate::model::StepKind;
    let first = |k: StepKind| i.steps.iter().filter(|s| s.kind == k).map(|s| s.at).min();
    let start = first(StepKind::Attack)?;
    let seen = first(StepKind::Detection)?;
    let stopped = first(StepKind::Response)?;
    Some(Timing { to_detection: (seen - start) / 60, to_response: (stopped - seen) / 60 })
}

#[must_use]
pub fn duration(l: Locale, minutes: i64) -> String {
    let (h, m) = (minutes / 60, minutes % 60);
    match (l, h, m) {
        (Locale::Ko, 0, m) => format!("{m}분"),
        (Locale::Ko, h, 0) => format!("{h}시간"),
        (Locale::Ko, h, m) => format!("{h}시간 {m}분"),
        (Locale::En, 0, m) => format!("{m} min"),
        (Locale::En, h, 0) => format!("{h} h"),
        (Locale::En, h, m) => format!("{h} h {m} min"),
    }
}

/// Why it took the time it took, in one sentence.
#[must_use]
pub fn timing_text(l: Locale, t: Timing) -> String {
    let (a, z) = (duration(l, t.to_detection), duration(l, t.to_response));
    match l {
        Locale::Ko => format!("첫 활동부터 탐지까지 {a}, 탐지부터 차단까지 {z} 걸렸습니다."),
        Locale::En => format!("It took {a} from the first act to the alert, and {z} from the alert to the stop."),
    }
}

/// Actions that need someone now: not done, for a P1 risk or past the due date. Oldest due date first.
#[must_use]
pub fn urgent_actions(b: &ReportBundle) -> Vec<&crate::model::Action> {
    ordered_actions(b)
        .into_iter()
        .filter(|a| a.state != ActionState::Verified)
        .filter(|a| {
            is_overdue(b, a.due, a.state)
                || b.findings.iter().any(|f| is_open(f) && f.priority == Priority::P1 && f.actions.contains(&a.id))
        })
        .collect()
}
