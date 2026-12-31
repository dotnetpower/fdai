// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The count that a question asks for, once as evidence for the answer and once as a chart.

use super::question_axis::{
    asked_group_count, change_window, question_axis, ChangeWindow, QuestionAxis,
};
use super::ledger_census_context::named_target_identifiers;
use super::question_labels::{
    alert_category_names, approval_status_names, arm_type_names, incident_state_names,
    location_names, resource_state_names,
    resource_type_names, severity_names, severity_tone,
};
use super::*;
use crate::repos::chat::{ChatLedgerBreakdowns, ChatResourceCell};
use fdai_domain_core::ag_ui_surface::{build_change_timeline_surface, ChangeBucket, ChangeEvent};

const DEFAULT_GROUPS: usize = 10;
/// The chart renderer draws at most this many bars.
const MAX_GROUPS: usize = 16;
const SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];

#[derive(Clone, Debug)]
struct Group {
    key: String,
    ko: String,
    en: String,
    count: i64,
    tone: &'static str,
    detail_ko: String,
    detail_en: String,
}

impl Group {
    fn new(key: &str, names: (String, String), count: i64, tone: &'static str) -> Self {
        Self {
            key: key.to_string(),
            ko: names.0,
            en: names.1,
            count,
            tone,
            detail_ko: String::new(),
            detail_en: String::new(),
        }
    }

    fn with_detail(mut self, ko: String, en: String) -> Self {
        self.detail_ko = ko;
        self.detail_en = en;
        self
    }
}

/// Counts of one thing per group. `total` and `groups_total` also cover groups that are not shown.
#[derive(Clone, Debug)]
pub(super) struct Breakdown {
    surface_id: &'static str,
    title_ko: String,
    title_en: String,
    unit_ko: &'static str,
    unit_en: &'static str,
    groups: Vec<Group>,
    groups_total: usize,
    total: i64,
}

impl Breakdown {
    fn new(
        surface_id: &'static str,
        title: (impl Into<String>, impl Into<String>),
        unit: (&'static str, &'static str),
        groups: Vec<Group>,
        limit: usize,
    ) -> Self {
        let mut groups = groups;
        let (groups_total, total) = (groups.len(), groups.iter().map(|g| g.count).sum());
        groups.truncate(limit.min(MAX_GROUPS));
        Self {
            surface_id,
            title_ko: title.0.into(),
            title_en: capitalized(&title.1.into()),
            unit_ko: unit.0,
            unit_en: unit.1,
            groups,
            groups_total,
            total,
        }
    }

    fn cut(&self) -> bool {
        self.groups_total > self.groups.len()
    }

    fn surface(&self, en: bool, as_of: &str) -> Option<Value> {
        let items: Vec<MetricBarItem> = self
            .groups
            .iter()
            .map(|g| MetricBarItem {
                id: g.key.clone(),
                label: if en { g.en.clone() } else { g.ko.clone() },
                value: Some(g.count as f64),
                measured: true,
                unit: if en { format!(" {}", self.unit_en) } else { self.unit_ko.to_string() },
                tone: g.tone.to_string(),
                detail: if en { g.detail_en.clone() } else { g.detail_ko.clone() },
            })
            .collect();
        let (shown, all) = (self.groups.len(), self.groups_total);
        let (sub_ko, sub_en) = if self.cut() {
            (
                format!("전체 {}{} · {all}개 중 많은 순 {shown}개", self.total, self.unit_ko),
                format!("{} {} in total · largest {shown} of {all} groups", self.total, self.unit_en),
            )
        } else {
            (
                format!("전체 {}{}", self.total, self.unit_ko),
                format!("{} {} in total", self.total, self.unit_en),
            )
        };
        build_metric_bar_chart_surface(
            self.surface_id,
            &self.title_ko,
            &self.title_en,
            &sub_ko,
            &sub_en,
            &items,
            as_of,
        )
        .map(|s| s.to_json())
    }

    fn evidence(&self, en: bool) -> String {
        let rows: Vec<String> = self
            .groups
            .iter()
            .map(|g| {
                let name = if en { &g.en } else { &g.ko };
                let detail = if en { &g.detail_en } else { &g.detail_ko };
                let raw = if g.key == *name { String::new() } else { format!(" ({})", g.key) };
                let detail = if detail.is_empty() { String::new() } else { format!(" [{detail}]") };
                format!("{name}{raw}={}{detail}", g.count)
            })
            .collect();
        format!(
            "[COUNT FOR THIS QUESTION] {} | total={} | groups={}{} | {}",
            self.title_en,
            self.total,
            self.groups_total,
            if self.cut() { format!(", largest {} shown", self.groups.len()) } else { String::from(", all shown") },
            rows.join("; ")
        )
    }
}

/// Sums `count` per key, largest first.
fn grouped<K: Ord>(rows: impl Iterator<Item = (K, i64)>) -> Vec<(K, i64)> {
    let mut sums: std::collections::BTreeMap<K, i64> = std::collections::BTreeMap::new();
    for (key, count) in rows {
        *sums.entry(key).or_insert(0) += count;
    }
    let mut out: Vec<(K, i64)> = sums.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out
}

/// One group per severity, worst first. A severity without rows is a measured zero.
fn severity_groups(counts: &[(String, i64)]) -> Vec<Group> {
    let of = |severity: &str| {
        counts
            .iter()
            .filter(|(s, _)| s.trim().eq_ignore_ascii_case(severity))
            .map(|(_, n)| n)
            .sum::<i64>()
    };
    let known = SEVERITIES
        .iter()
        .map(|s| Group::new(s, severity_names(s), of(s), severity_tone(s)));
    let other = counts
        .iter()
        .filter(|(s, _)| !SEVERITIES.iter().any(|k| s.trim().eq_ignore_ascii_case(k)))
        .map(|(s, n)| Group::new(s, severity_names(s), *n, "neutral"));
    known.chain(other).collect()
}

/// The severity that the question restricts the count to, as in "high 심각도 규칙 위반".
fn severity_filter(prompt: &str) -> Option<&'static str> {
    let low = prompt.to_ascii_lowercase();
    if low.contains("심각도별") || low.contains("by severity") {
        return None;
    }
    let words: Vec<&str> = low.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    [
        ("critical", "치명"),
        ("high", "심각도 높"),
        ("medium", "심각도 보통"),
        ("low", "심각도 낮"),
    ]
    .into_iter()
    .find(|(en, ko)| words.contains(en) || low.contains(ko))
    .map(|(en, _)| en)
}

/// Whether a cell is of the asked family. "VM" means `compute.vm` and not `compute.vm-scale-set`,
/// so a type whose last part is exactly the asked word wins over one that only contains it.
fn cells_of_types<'a>(cells: &'a [ChatResourceCell], hints: &[&str]) -> Vec<&'a ChatResourceCell> {
    let exact = |c: &&ChatResourceCell| {
        let leaf = c.resource_type.rsplit(['.', '/']).next().unwrap_or("");
        hints.iter().any(|h| leaf.eq_ignore_ascii_case(h) || c.resource_type.eq_ignore_ascii_case(h))
    };
    let direct: Vec<&ChatResourceCell> = cells.iter().filter(exact).collect();
    if !direct.is_empty() {
        return direct;
    }
    cells
        .iter()
        .filter(|c| resource_matches_type_hints(&c.resource_type, "", "", hints))
        .collect()
}

fn resource_breakdown(
    axis: QuestionAxis,
    prompt: &str,
    ev: &ChatDbEvidence,
    limit: usize,
) -> Option<Breakdown> {
    let cells = ev.census.breakdowns.resource_cells.as_deref()?;
    let hints = infer_prompt_resource_type_hints(prompt);
    let state = infer_prompt_state_filter(prompt);
    // Without a type in the question, only what every screen counts as a resource. An asked type
    // always gets its own number, also when it is a part of another resource or an access right.
    let counted = |c: &&ChatResourceCell| {
        use crate::repos::resource_kinds::{is_part_type, is_right_type};
        !is_right_type(&c.resource_type)
            && (!is_part_type(&c.resource_type) || state_matches_filter(&c.state, "failed"))
    };
    let of_type: Vec<&ChatResourceCell> = if hints.is_empty() {
        cells.iter().filter(counted).collect()
    } else {
        cells_of_types(cells, &hints)
    };
    let selected: Vec<&ChatResourceCell> = of_type
        .iter()
        .copied()
        .filter(|c| state.is_none_or(|s| state_matches_filter(&c.state, s)))
        .collect();
    let (state_ko, state_en) = match state {
        Some("failed") => ("실패한 ", "Failed "),
        Some("stopped") => ("중지된 ", "Stopped "),
        Some("running") => ("실행 중인 ", "Running "),
        _ => ("", ""),
    };
    let types = grouped(of_type.iter().map(|c| (c.resource_type.as_str(), c.count)));
    let (what_ko, what_en) = match types.as_slice() {
        [(only, _)] if !hints.is_empty() => resource_type_names(only),
        _ => (String::from("리소스"), String::from("resources")),
    };
    let unit = ("개", "resources");
    match axis {
        QuestionAxis::ResourceType => {
            let bad = if state == Some("failed") { "bad" } else { "neutral" };
            let groups = grouped(selected.iter().map(|c| (c.resource_type.as_str(), c.count)))
                .into_iter()
                .map(|(t, n)| Group::new(t, resource_type_names(t), n, bad))
                .collect();
            Some(Breakdown::new(
                "resources-by-type",
                (format!("유형별 {state_ko}리소스 수"), format!("{state_en}resources by type")),
                unit,
                groups,
                limit,
            ))
        }
        QuestionAxis::ResourceState => {
            let several = types.len() > 1;
            let groups = grouped(of_type.iter().map(|c| ((c.resource_type.as_str(), c.state.as_str()), c.count)))
                .into_iter()
                .fold(Vec::new(), |mut groups: Vec<Group>, ((t, s), n)| {
                    let (ko, en, tone) = resource_state_names(s);
                    let shown_type = resource_type_names(t);
                    // Without a type in the question the states of all types add up.
                    let by_type = several && !hints.is_empty();
                    let key = if by_type { format!("{t} {s}") } else { ko.clone() };
                    if let Some(same) = groups.iter_mut().find(|g| g.key == key) {
                        same.count += n;
                        return groups;
                    }
                    let names = if by_type {
                        (format!("{} · {ko}", shown_type.0), format!("{} · {en}", shown_type.1))
                    } else {
                        (ko, en)
                    };
                    groups.push(Group::new(&key, names, n, tone));
                    groups
                });
            // One bar that says "provisioned" answers nothing.
            if groups.iter().all(|g| g.tone == "neutral") {
                return None;
            }
            let mut groups = groups;
            groups.sort_by(|a, b| b.count.cmp(&a.count));
            Some(Breakdown::new(
                "resources-by-state",
                (format!("{what_ko} 상태별 수"), format!("{what_en} by state")),
                unit,
                groups,
                limit,
            ))
        }
        QuestionAxis::Region => {
            let groups = grouped(selected.iter().map(|c| (c.location.as_str(), c.count)))
                .into_iter()
                .map(|(l, n)| Group::new(if l.is_empty() { "none" } else { l }, location_names(l), n, "neutral"))
                .collect();
            Some(Breakdown::new(
                "resources-by-region",
                (format!("리전별 {state_ko}{what_ko} 수"), format!("{state_en}{what_en} by region")),
                unit,
                groups,
                limit.max(MAX_GROUPS),
            ))
        }
        QuestionAxis::ResourceGroup => {
            let counts: Vec<(&str, i64)> = if hints.is_empty() && state.is_none() {
                let mut groups: Vec<(&str, i64)> = ev
                    .observed_resource_groups
                    .iter()
                    .map(|g| (g.name.as_str(), g.resource_count))
                    .collect();
                groups.sort_by(|a, b| b.1.cmp(&a.1));
                groups
            } else {
                grouped(
                    selected
                        .iter()
                        .filter(|c| !c.resource_group.is_empty())
                        .map(|c| (c.resource_group.as_str(), c.count)),
                )
            };
            let groups = counts
                .into_iter()
                .map(|(g, n)| Group::new(g, (g.to_string(), g.to_string()), n, "neutral"))
                .collect();
            Some(Breakdown::new(
                "resources-by-group",
                (format!("리소스 그룹별 {state_ko}{what_ko} 수"), format!("{state_en}{what_en} by resource group")),
                unit,
                groups,
                limit,
            ))
        }
        _ => None,
    }
}

fn alert_breakdown(axis: QuestionAxis, alerts: Option<&Value>, limit: usize) -> Option<Breakdown> {
    let summary = alerts?;
    if axis == QuestionAxis::AlertSeverity {
        let counts: Vec<(String, i64)> = summary
            .get("open_by_severity")?
            .as_object()?
            .iter()
            .map(|(s, n)| (s.clone(), n.as_i64().unwrap_or(0)))
            .collect();
        return Some(Breakdown::new(
            "alerts-by-severity",
            ("심각도별 열린 운영 알림", "Open operational alerts by severity"),
            ("건", "alerts"),
            severity_groups(&counts),
            limit,
        ));
    }
    let rows = summary.get("open_by_category")?.as_array()?;
    let text = |row: &Value, field: &str| row.get(field).and_then(Value::as_str).unwrap_or("").to_string();
    let count = |row: &Value| row.get("count").and_then(Value::as_i64).unwrap_or(0);
    let groups = grouped(rows.iter().map(|r| (text(r, "category"), count(r))))
        .into_iter()
        .map(|(category, n)| {
            let severities: Vec<(String, i64)> = rows
                .iter()
                .filter(|r| text(r, "category") == category)
                .map(|r| (text(r, "severity"), count(r)))
                .collect();
            let worst = SEVERITIES
                .iter()
                .find(|s| severities.iter().any(|(have, _)| have.eq_ignore_ascii_case(s)))
                .copied()
                .unwrap_or("");
            let list = |en: bool| {
                severities
                    .iter()
                    .map(|(s, n)| {
                        let (ko, name) = severity_names(s);
                        format!("{} {n}", if en { name } else { ko })
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let shown = if category.is_empty() { "uncategorized" } else { category.as_str() };
            Group::new(shown, alert_category_names(shown), n, severity_tone(worst))
                .with_detail(list(false), list(true))
        })
        .collect();
    Some(Breakdown::new(
        "alerts-by-category",
        ("종류별 열린 운영 알림", "Open operational alerts by category"),
        ("건", "alerts"),
        groups,
        limit,
    ))
}

fn finding_breakdown(axis: QuestionAxis, prompt: &str, ev: &ChatDbEvidence, limit: usize) -> Option<Breakdown> {
    if ev.unmeasured.iter().any(|(_, en)| *en == "rule_findings") {
        return None;
    }
    let unit = ("건", "findings");
    match axis {
        QuestionAxis::FindingSeverity => {
            let counts: Vec<(String, i64)> =
                ev.rule_finding_counts.iter().map(|(_, s, n)| (s.clone(), *n)).collect();
            (!counts.is_empty()).then(|| {
                Breakdown::new(
                    "findings-by-severity",
                    ("심각도별 열린 규칙 위반", "Open rule violations by severity"),
                    unit,
                    severity_groups(&counts),
                    limit,
                )
            })
        }
        QuestionAxis::FindingRule => {
            let only = severity_filter(prompt);
            let groups = ev
                .rule_finding_counts
                .iter()
                .filter(|(_, s, _)| only.is_none_or(|o| s.eq_ignore_ascii_case(o)))
                .map(|(rule, s, n)| {
                    let (ko, en) = severity_names(s);
                    let name = ev
                        .census
                        .breakdowns
                        .assessment_names
                        .iter()
                        .find(|(id, _)| id == rule)
                        .map_or(rule, |(_, name)| name)
                        .trim_end_matches('.')
                        .to_string();
                    Group::new(rule, (name.clone(), name), *n, severity_tone(s)).with_detail(ko, en)
                })
                .collect();
            let (ko, en) = only.map_or_else(Default::default, |s| {
                let (ko, en) = severity_names(s);
                (format!("(심각도 {ko})"), format!(" ({en} severity)"))
            });
            Some(Breakdown::new(
                "findings-by-rule",
                (format!("규칙별 열린 규칙 위반{ko}"), format!("Open rule violations by rule{en}")),
                unit,
                groups,
                limit,
            ))
        }
        _ => {
            let found = ev.census.breakdowns.finding_resources.as_ref()?;
            let groups = found
                .rows
                .iter()
                .map(|r| {
                    let name = if r.name.is_empty() {
                        r.resource_ref.rsplit('/').next().unwrap_or("").to_string()
                    } else {
                        r.name.clone()
                    };
                    let (ko, en) = resource_type_names(&r.resource_type);
                    Group::new(&name, (name.clone(), name.clone()), r.count, if r.severe > 0 { "bad" } else { "neutral" })
                        .with_detail(
                            format!("{}높음 이상 {}건", if ko.is_empty() { ko } else { format!("{ko} · ") }, r.severe),
                            format!("{}{} high or critical", if en.is_empty() { en } else { format!("{en} · ") }, r.severe),
                        )
                })
                .collect();
            let mut breakdown = Breakdown::new(
                "findings-by-resource",
                ("리소스별 열린 규칙 위반", "Open rule violations by resource"),
                unit,
                groups,
                limit,
            );
            breakdown.groups_total = usize::try_from(found.resources_total).unwrap_or(breakdown.groups_total);
            breakdown.total = ev.rule_findings_total;
            Some(breakdown)
        }
    }
}

fn incident_breakdown(axis: QuestionAxis, ev: &ChatDbEvidence, limit: usize) -> Option<Breakdown> {
    ev.census.incident_groups.as_ref()?;
    let unit = ("건", "incidents");
    let (id, title, groups) = match axis {
        QuestionAxis::IncidentState => (
            "incidents-by-state",
            ("상태별 열린 인시던트", "Open incidents by state"),
            ev.census
                .open_incidents_by(|g| &g.state)
                .iter()
                .map(|(s, n)| Group::new(s, incident_state_names(s), *n, "neutral"))
                .collect(),
        ),
        QuestionAxis::IncidentArea => (
            "incidents-by-area",
            ("영역별 열린 인시던트", "Open incidents by area"),
            ev.census
                .open_incidents_by(|g| &g.vertical)
                .iter()
                .map(|(v, n)| Group::new(v, (human_vertical_ko(v).to_string(), v.replace('_', " ")), *n, "neutral"))
                .collect(),
        ),
        _ => (
            "incidents-by-severity",
            ("심각도별 열린 인시던트", "Open incidents by severity"),
            severity_groups(&ev.census.open_incidents_by(|g| &g.severity)),
        ),
    };
    Some(Breakdown::new(id, title, unit, groups, limit))
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// The count that answers this question, or `None` when it needs no count or the read failed.
pub(super) fn question_breakdown(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    alerts: Option<&Value>,
) -> Option<Breakdown> {
    let (axis, subject) = question_axis(req, ev)?;
    breakdown_for(axis, subject, req, ev, alerts)
}

fn breakdown_for(
    axis: QuestionAxis,
    subject: &str,
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    alerts: Option<&Value>,
) -> Option<Breakdown> {
    let limit = asked_group_count(&req.prompt)
        .or_else(|| asked_group_count(subject))
        .unwrap_or(DEFAULT_GROUPS);
    let breakdown = match axis {
        QuestionAxis::IncidentSeverity | QuestionAxis::IncidentState | QuestionAxis::IncidentArea => {
            incident_breakdown(axis, ev, limit)
        }
        QuestionAxis::FindingSeverity | QuestionAxis::FindingRule | QuestionAxis::FindingResource => {
            finding_breakdown(axis, subject, ev, limit)
        }
        QuestionAxis::AlertCategory | QuestionAxis::AlertSeverity => alert_breakdown(axis, alerts, limit),
        QuestionAxis::ApprovalStatus => {
            let groups = ev.census.approval_groups.as_ref()?;
            let groups = grouped(groups.iter().map(|g| (g.status.as_str(), g.count)))
                .into_iter()
                .map(|(status, n)| {
                    let (ko, en, tone) = approval_status_names(status);
                    Group::new(status, (ko, en), n, tone)
                })
                .collect();
            Some(Breakdown::new(
                "approvals-by-status",
                ("상태별 승인 요청", "Approval requests by status"),
                ("건", "requests"),
                groups,
                limit,
            ))
        }
        QuestionAxis::Subscription => {
            let groups = ev
                .census
                .resources_by_subscription
                .iter()
                .map(|(name, n)| Group::new(name, (name.clone(), name.clone()), *n, "neutral"))
                .collect();
            Some(Breakdown::new(
                "resources-by-subscription",
                ("구독별 리소스 수", "Resources by subscription"),
                ("개", "resources"),
                groups,
                limit,
            ))
        }
        QuestionAxis::Attachment => {
            let hints = infer_prompt_resource_type_hints(subject);
            let row = ev.census.breakdowns.attachments.as_ref()?.iter().find(|a| {
                resource_matches_type_hints(&a.resource_type, "", "", &hints)
            })?;
            let (ko, en) = resource_type_names(&row.resource_type);
            let groups = vec![
                Group::new("attached", ("연결됨".into(), "In use".into()), row.attached, "ok"),
                Group::new(
                    "detached",
                    ("연결 안 됨".into(), "Not in use".into()),
                    row.detached,
                    if row.detached > 0 { "warn" } else { "neutral" },
                )
                .with_detail(row.detached_names.clone(), row.detached_names.clone()),
            ];
            Some(Breakdown::new(
                "resources-by-use",
                (format!("{ko} 연결 여부"), format!("{en} in use")),
                ("개", "resources"),
                groups,
                limit,
            ))
        }
        QuestionAxis::ResourceGroup | QuestionAxis::Region | QuestionAxis::ResourceType | QuestionAxis::ResourceState => {
            resource_breakdown(axis, subject, ev, limit)
        }
        QuestionAxis::Changes => None,
    };
    breakdown.filter(|b| !b.groups.is_empty())
}

/// Recorded changes in the period and of the kinds that the question asks for.
pub(super) struct ChangeReport {
    window_ko: String,
    window_en: String,
    buckets: Vec<ChangeBucket>,
    created: i64,
    updated: i64,
    deleted: i64,
    /// Distinct resources per kind. Only a whole day or a set of days has them.
    resources: Vec<(String, String, i64, i64)>,
    named: Vec<ChangeEvent>,
}

/// Kinds that the question asks for. Empty means all kinds.
fn asked_change_kinds(low: &str) -> Vec<&'static str> {
    let mut kinds = Vec::new();
    if ["생긴", "생성", "만들", "추가", "created", "new "].iter().any(|k| low.contains(k)) {
        kinds.push("create");
    }
    if ["삭제", "지워", "사라", "deleted", "removed"].iter().any(|k| low.contains(k)) {
        kinds.push("delete");
    }
    kinds
}

pub(super) fn change_report(req: &ParsedStreamRequest, ev: &ChatDbEvidence) -> Option<ChangeReport> {
    let (axis, subject) = question_axis(req, ev)?;
    (axis == QuestionAxis::Changes)
        .then(|| build_change_report(subject, &ev.census.breakdowns))
        .flatten()
}

fn build_change_report(prompt: &str, b: &ChatLedgerBreakdowns) -> Option<ChangeReport> {
    let en = is_english_dominant_prompt(prompt);
    let rows = b.changes.as_ref()?;
    let [today, yesterday, ..] = b.days_kst.as_slice() else {
        return None;
    };
    let hour = b.hour_kst.as_str();
    let low = prompt.to_ascii_lowercase();
    let kinds = asked_change_kinds(&low);
    let wanted = |kind: &str| kinds.is_empty() || kinds.contains(&kind);
    let bucket = |label: String, day: &str, hour: Option<&str>| {
        let of = |kind: &str| {
            rows.iter()
                .filter(|r| wanted(kind) && r.kind == kind && r.day == day && r.hour.as_deref() == hour)
                .map(|r| r.changes)
                .sum::<i64>()
        };
        ChangeBucket { label, created: of("create"), updated: of("update"), deleted: of("delete") }
    };
    let window = change_window(&low);
    let hours_of = |day: &str, last: u32| -> Vec<ChangeBucket> {
        (0..=last).map(|h| bucket(format!("{h:02}:00"), day, Some(&format!("{h:02}")))).collect()
    };
    let now_hour: u32 = hour.parse().ok()?;
    let (window_ko, window_en, buckets, days) = match window {
        ChangeWindow::Today => (
            format!("오늘({today})"),
            format!("today ({today})"),
            hours_of(today, now_hour),
            vec![today.clone()],
        ),
        ChangeWindow::Yesterday => (
            format!("어제({yesterday})"),
            format!("yesterday ({yesterday})"),
            hours_of(yesterday, 23),
            vec![yesterday.clone()],
        ),
        ChangeWindow::Last24Hours => {
            let mut buckets = hours_of(yesterday, 23).split_off(now_hour as usize + 1);
            buckets.extend(hours_of(today, now_hour));
            (String::from("최근 24시간"), String::from("the last 24 hours"), buckets, Vec::new())
        }
        ChangeWindow::Days(n) => {
            let days: Vec<String> = b.days_kst.iter().take(n).rev().cloned().collect();
            let buckets = days.iter().map(|d| bucket(d[5..].to_string(), d, None)).collect();
            (format!("최근 {n}일"), format!("the last {n} days"), buckets, days)
        }
    };
    let sum = |of: fn(&ChangeBucket) -> i64| buckets.iter().map(of).sum::<i64>();
    let resources = rows
        .iter()
        .filter(|r| r.hour.is_none() && wanted(&r.kind) && days.contains(&r.day))
        .map(|r| (r.day.clone(), r.kind.clone(), r.changes, r.resources))
        .collect();
    let named = b
        .recent_changes
        .iter()
        .flatten()
        .filter(|c| wanted(&c.kind))
        .filter(|c| match window {
            ChangeWindow::Today => c.day == *today,
            ChangeWindow::Yesterday => c.day == *yesterday,
            ChangeWindow::Last24Hours => c.day == *today || c.time.as_str() >= format!("{hour}:00").as_str(),
            ChangeWindow::Days(_) => true,
        })
        .map(|c| {
            let segments: Vec<&str> = c.target_id.split('/').collect();
            let provider = segments.iter().rposition(|s| *s == "providers");
            let resource_type = provider
                .and_then(|p| Some(format!("{}/{}", segments.get(p + 1)?, segments.get(p + 2)?)))
                .map_or_else(|| resource_type_names("resource-group"), |arm| arm_type_names(&arm));
            let resource_type = if en { resource_type.1 } else { resource_type.0 };
            ChangeEvent {
                name: segments.last().copied().unwrap_or("").to_string(),
                resource_type,
                resource_group: segments
                    .iter()
                    .position(|s| *s == "resource-group")
                    .and_then(|p| segments.get(p + 1))
                    .copied()
                    .unwrap_or("")
                    .to_string(),
                kind: c.kind.clone(),
                at: format!("{} {}", &c.day[5..], c.time),
                still_present: c.in_current_inventory,
            }
        })
        .collect();
    Some(ChangeReport {
        window_ko,
        window_en,
        created: sum(|b| b.created),
        updated: sum(|b| b.updated),
        deleted: sum(|b| b.deleted),
        buckets,
        resources,
        named,
    })
}

impl ChangeReport {
    fn total(&self) -> i64 {
        self.created + self.updated + self.deleted
    }

    fn surface(&self, as_of: &str) -> Option<Value> {
        build_change_timeline_surface(
            "change-timeline",
            &self.window_ko,
            &self.window_en,
            &self.buckets,
            &self.named,
            as_of,
        )
        .map(|s| s.to_json())
    }

    fn evidence(&self) -> String {
        let mut lines = vec![format!(
            "[CHANGES FOR THIS QUESTION] period={} (KST) | changes={}: created={}, updated={}, deleted={}. One resource can have several changes.",
            self.window_en,
            self.total(),
            self.created,
            self.updated,
            self.deleted
        )];
        for (day, kind, changes, resources) in &self.resources {
            lines.push(format!("- {day} {kind}: {changes} changes on {resources} resources"));
        }
        if !self.named.is_empty() {
            lines.push(String::from(
                "- Created and deleted resources, newest first (at most 12 per kind and day; the totals are above):",
            ));
        }
        for e in &self.named {
            lines.push(format!(
                "  - {} {} | {} | {} | group={} | now {}",
                e.at,
                e.kind,
                e.name,
                e.resource_type,
                e.resource_group,
                if e.still_present { "in the inventory" } else { "not in the inventory" }
            ));
        }
        lines.join("\n")
    }

    fn identifiers(&self) -> Vec<String> {
        self.named
            .iter()
            .flat_map(|e| [e.name.clone(), e.resource_group.clone()])
            .filter(|id| !id.is_empty())
            .collect()
    }
}

/// The chart of this turn, if its question has one.
pub(super) fn question_surface(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    alerts: Option<&Value>,
    as_of: &str,
) -> Option<Value> {
    if let Some(report) = change_report(req, ev) {
        return (report.total() > 0).then(|| report.surface(as_of)).flatten();
    }
    question_breakdown(req, ev, alerts)?.surface(is_english_dominant_prompt(&req.raw_prompt), as_of)
}

/// Incidents that were closed in the asked period, with the reason of the closing entry.
fn closed_incident_lines(prompt: &str, ev: &ChatDbEvidence) -> Vec<String> {
    let low = prompt.to_ascii_lowercase();
    let asked = ["인시던트", "장애", "incident"].iter().any(|k| low.contains(k))
        && ["종료", "해결된", "닫힌", "마감", "closed", "resolved"].iter().any(|k| low.contains(k));
    let b = &ev.census.breakdowns;
    let Some(rows) = b.closed_incidents.as_ref().filter(|_| asked) else {
        return Vec::new();
    };
    let (period, days): (String, &[String]) = match change_window(&low) {
        ChangeWindow::Today => (String::from("today"), b.days_kst.get(..1).unwrap_or_default()),
        ChangeWindow::Yesterday => (String::from("yesterday"), b.days_kst.get(1..2).unwrap_or_default()),
        ChangeWindow::Last24Hours => (String::from("the whole ledger"), &[]),
        ChangeWindow::Days(n) => (
            format!("the last {n} days, today included"),
            &b.days_kst[..n.min(b.days_kst.len())],
        ),
    };
    let reasons = grouped(
        rows.iter()
            .filter(|r| days.is_empty() || days.contains(&r.day))
            .map(|r| (r.reason.as_str(), r.count)),
    );
    let total: i64 = reasons.iter().map(|(_, n)| n).sum();
    let undated: i64 = rows.iter().filter(|r| r.day.is_empty()).map(|r| r.count).sum();
    let listed = reasons.iter().map(|(reason, n)| format!("{reason}={n}")).collect::<Vec<_>>().join(", ");
    let mut lines = vec![format!(
        "[CLOSED INCIDENTS] period={period} (KST) | closed={total} | by reason: [{listed}]"
    )];
    if reasons.iter().any(|(reason, _)| *reason == "reclassified_as_finding") {
        lines.push(String::from(
            "reclassified_as_finding = the record was a rule violation and moved to the findings list. Nobody resolved an outage, so name this count apart from incidents that were resolved.",
        ));
    }
    if undated > 0 && !days.is_empty() {
        lines.push(format!("{undated} closed incidents have no closing time and are not in this count."));
    }
    lines
}

/// The order in which recorded problems compete when the question wants only the worst one.
fn worst_problem_lines(prompt: &str, ev: &ChatDbEvidence) -> Option<String> {
    let low = prompt.to_ascii_lowercase();
    let asked = ["가장 위험한", "가장 심각한", "가장 시급한", "가장 급한", "제일 위험한", "제일 심각한", "제일 급한", "most critical", "most serious", "most urgent", "biggest problem", "biggest risk"]
        .iter()
        .any(|k| low.contains(k));
    if !asked || is_about_another_topic_than_problems(&low) {
        return None;
    }
    let critical = ev
        .rule_finding_counts
        .iter()
        .filter(|(_, s, _)| s.eq_ignore_ascii_case("critical"))
        .map(|(rule, _, n)| format!("{rule}={n}"))
        .take(3)
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "[WORST PROBLEM] Choose by recorded severity in this order: an open incident with the highest severity, then a critical rule violation, then a failed resource. Name the chosen record and say that it was chosen by recorded severity. Do not build a problem from two resources that have no recorded relation. Critical rule violations: [{}]. Failed resources: {}.",
        if critical.is_empty() { "none" } else { &critical },
        ev.failed_resources_total
    ))
}

fn is_about_another_topic_than_problems(low: &str) -> bool {
    ["규칙", "취약점", "비용", "rule", "vulnerab", "cost"].iter().any(|k| low.contains(k))
}

/// What the three kinds of records are, for a question that compares or defines them.
fn definition_lines(prompt: &str) -> Option<&'static str> {
    let low = prompt.to_ascii_lowercase();
    let subjects = [
        ["인시던트", "incident"],
        ["발견", "finding"],
        ["위반", "violation"],
        ["알림", "alert"],
    ]
    .iter()
    .filter(|names| names.iter().any(|n| low.contains(n)))
    .count();
    let defines = ["달라", "차이", "뭐야", "무엇", "의미", "뜻", "구분", "difference", "differ", "what is", "mean"]
        .iter()
        .any(|k| low.contains(k));
    (subjects >= 1 && defines).then_some(
        "[DEFINITIONS] Finding: a rule violation, recommendation or vulnerability on a resource, found by comparing its settings with a rule. It stays open until the setting is fixed, and nothing has to be broken. \
         Incident: a record of an outage or an intrusion that needs a response. FDAI opens it by itself only when recorded evidence shows an impact or an intrusion (an outage that Azure reports, a high Defender alert, a used decoy, a chain of attack steps); it has a severity, an owner and a lifecycle from open to closed. \
         Operational alert: a sign that something may be wrong. A person promotes it to an incident or confirms it as normal work. \
         A finding never becomes an incident on its own. Older incidents that were only rule violations were closed with the reason reclassified_as_finding.",
    )
}

/// The same count as evidence, what the console draws under the answer, and the names it holds.
pub(super) fn question_evidence(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    tools: &AutonomousToolBundle,
) -> (String, Vec<String>) {
    let mut parts: Vec<String> = Vec::new();
    let mut identifiers: Vec<String> = Vec::new();
    if let Some(report) = change_report(req, ev) {
        parts.push(report.evidence());
        identifiers.extend(report.identifiers());
    }
    if let Some(breakdown) = question_breakdown(req, ev, tools.open_alerts.as_ref()) {
        parts.push(breakdown.evidence(is_english_dominant_prompt(&req.raw_prompt)));
        identifiers.extend(breakdown.groups.iter().map(|g| g.key.clone()));
    }
    let earlier = super::question_axis::earlier_list_axis(req, ev)
        .and_then(|(axis, subject)| breakdown_for(axis, subject, req, ev, tools.open_alerts.as_ref()));
    if let Some(list) = earlier {
        parts.push(format!(
            "{}\n[THE LIST THE QUESTION POINTS BACK TO] The count above is the list of the previous answer. If the question does not say which entry it means, explain the first entry, say that you took the entry with the most, and add one short line for each other entry. Use the readable names, not the identifiers in parentheses.",
            list.evidence(is_english_dominant_prompt(&req.raw_prompt)).replace("[COUNT FOR THIS QUESTION]", "[COUNT OF THE PREVIOUS ANSWER]")
        ));
        identifiers.extend(list.groups.iter().map(|g| g.key.clone()));
    }
    parts.extend(closed_incident_lines(&req.prompt, ev));
    parts.extend(worst_problem_lines(&req.prompt, ev));
    parts.extend(definition_lines(&req.prompt).map(String::from));
    identifiers.extend(named_target_identifiers(ev));
    let asks = super::question_axis::asks_for_a_drawing(&req.prompt.to_ascii_lowercase());
    if !req.include_visuals {
        if asks {
            parts.push(String::from(
                "[DRAWINGS ARE OFF] The viewer turned the drawings of this chat off. Give the values as a short table and say in one sentence that the visualization switch above the input turns charts on. Do not draw bars or boxes with characters.",
            ));
        }
        return (finished(parts), identifiers);
    }
    let drawn = build_ag_ui_surfaces_for_turn(req, Some(ev), tools, &Value::Null);
    let graph = should_render_topology_graph_for_turn(req, Some(ev), tools)
        && !select_topology_seed_ids(&req.prompt, "", Some(ev), tools).is_empty();
    if !drawn.is_empty() || graph {
        let titles: Vec<&str> = drawn
            .iter()
            .filter_map(|s| s.get("title_en").and_then(Value::as_str))
            .chain(graph.then_some("Resource relationship graph"))
            .collect();
        parts.push(format!(
            "[DRAWN UNDER THE ANSWER] The console draws this below your text: {}. State the result in one or two sentences that name the largest values with their counts, and add at most a short table. Do not draw bars or boxes with characters, do not write Mermaid or SVG, and do not say that a chart is missing.",
            titles.join("; ")
        ));
    } else if asks {
        parts.push(String::from(
            "[NO DRAWING] The console draws nothing for this answer. Say in one short sentence what is not measured or cannot be drawn, and give the values as a short table if there are any. Do not draw bars or boxes with characters.",
        ));
    }
    (finished(parts), identifiers)
}

/// The block that goes in front of the general evidence, separated from it by an empty line.
fn finished(parts: Vec<String>) -> String {
    if parts.is_empty() {
        String::new()
    } else {
        parts.join("\n") + "\n\n"
    }
}
