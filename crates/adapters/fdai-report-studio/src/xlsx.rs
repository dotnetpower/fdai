// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The Excel workbook: conclusions first, and a link from each of them down to the record behind it.
//!
//! Numbers are formulas over the sheets of the same file. Each formula also carries the value of
//! [`Derived`], so viewers that do not calculate show the same number.

use std::collections::BTreeMap;

use fdai_xlsx_export::sanitize::{col_index_to_excel_letters, quote_excel_sheet_name, sanitize_untrusted_text};
use rust_xlsxwriter::{
    Chart, ChartDataLabel, ChartFont, ChartFormat, ChartLegendPosition, ChartLine, ChartSolidFill, ChartType,
    DocProperties, Format, FormatAlign, FormatBorder, Formula, HeaderImagePosition, Image, Url, Workbook, Worksheet,
};

use crate::brand::{ACCENT, INK, LINE, LOCKUP, MUTED, RULE, SOFT};
use crate::figures::{change_of, is_open, is_overdue, ordered, ordered_actions, Derived};
use crate::model::{
    ActionState, Audience, FindingState, Locale, Priority, ReportBundle, StatementKind, Unix,
};
use crate::StudioError;

/// Header row of every list, counted from 0.
const HEADER: u32 = 3;
const FIRST: u32 = HEADER + 1;

#[derive(Clone)]
enum Cell {
    Text(String),
    /// Wrapped text for the few columns that hold sentences.
    Long(String),
    Int(i64),
    Day(Unix),
    Minute(Unix),
    Empty,
    /// Text that jumps to the row of an ID.
    Link { text: String, to: String },
    Priority(Priority),
    Formula { formula: String, result: String },
}

fn t(v: &str) -> Cell {
    Cell::Text(v.to_string())
}

fn long(v: &str) -> Cell {
    Cell::Long(v.to_string())
}

fn ids(v: &[String]) -> Cell {
    v.first().map_or(Cell::Empty, |first| Cell::Link {
        text: v.join(", "),
        to: first.clone(),
    })
}

struct Styles {
    title: Format,
    muted: Format,
    link: Format,
    head: Format,
    text: Format,
    long: Format,
    int: Format,
    day: Format,
    minute: Format,
    priority: [Format; 4],
    section: Format,
    kpi_label: Format,
    kpi: Format,
    kpi_note: Format,
    body: Format,
    body_bold: Format,
    warn: Format,
}

fn styles(font: &str) -> Styles {
    let base = || {
        Format::new().set_font_name(font).set_font_size(10).set_font_color(INK).set_align(FormatAlign::Top)
    };
    let cell = || base().set_border_bottom(FormatBorder::Thin).set_border_bottom_color(LINE);
    let tag = |p: Priority| {
        cell()
            .set_bold()
            .set_align(FormatAlign::Center)
            .set_background_color(p.color())
            .set_font_color(if p <= Priority::P2 { "FFFFFF" } else { INK })
    };
    Styles {
        title: base().set_font_size(18).set_bold().set_align(FormatAlign::VerticalCenter),
        muted: base().set_font_color(MUTED),
        link: cell().set_font_color(ACCENT),
        head: base()
            .set_bold()
            .set_background_color(SOFT)
            .set_border_bottom(FormatBorder::Thin)
            .set_border_bottom_color(RULE)
            .set_text_wrap()
            .set_align(FormatAlign::VerticalCenter),
        text: cell(),
        long: cell().set_text_wrap(),
        int: cell().set_num_format("#,##0").set_align(FormatAlign::Right).set_indent(1),
        day: cell().set_num_format("yyyy-mm-dd").set_align(FormatAlign::Left),
        minute: cell().set_num_format("yyyy-mm-dd hh:mm").set_align(FormatAlign::Left),
        priority: Priority::ALL.map(tag),
        section: base().set_font_size(12).set_bold().set_align(FormatAlign::Bottom),
        kpi_label: base().set_align(FormatAlign::VerticalCenter).set_border_top(FormatBorder::Medium).set_border_top_color(ACCENT).set_font_color(MUTED).set_background_color(SOFT).set_indent(1),
        kpi: base()
            .set_font_name("Segoe UI Semilight")
            .set_font_size(26)
            .set_num_format("#,##0")
            .set_align(FormatAlign::Left)
            .set_align(FormatAlign::VerticalCenter)
            .set_background_color(SOFT)
            .set_indent(1),
        kpi_note: base().set_font_size(9).set_font_color(MUTED).set_background_color(SOFT).set_indent(1).set_text_wrap(),
        body: base().set_text_wrap().set_align(FormatAlign::VerticalCenter),
        body_bold: base().set_bold().set_align(FormatAlign::VerticalCenter),
        warn: base().set_bold().set_font_color(ACCENT),
    }
}

/// A list sheet before it is written.
struct Table {
    name: &'static str,
    title: &'static str,
    note: String,
    columns: Vec<(&'static str, f64)>,
    rows: Vec<Vec<Cell>>,
    /// ID of each row, for links into it.
    keys: Vec<Option<String>>,
    /// Columns that stay visible when scrolling to the right.
    freeze: u16,
}

type Anchors = BTreeMap<String, (&'static str, u32)>;

struct Ctx<'a> {
    b: &'a ReportBundle,
    l: Locale,
    st: Styles,
    anchors: Anchors,
}

impl Ctx<'_> {
    fn day(&self, at: Unix) -> f64 {
        self.b.meta.local(at).excel().floor()
    }

    fn write(&self, ws: &mut Worksheet, row: u32, col: u16, cell: &Cell) -> Result<(), StudioError> {
        let st = &self.st;
        match cell {
            Cell::Text(v) => ws.write_string_with_format(row, col, sanitize_untrusted_text(v), &st.text)?,
            Cell::Long(v) => ws.write_string_with_format(row, col, sanitize_untrusted_text(v), &st.long)?,
            Cell::Int(v) => ws.write_number_with_format(row, col, *v as f64, &st.int)?,
            Cell::Day(v) => ws.write_number_with_format(row, col, self.day(*v), &st.day)?,
            Cell::Minute(v) => ws.write_number_with_format(row, col, self.b.meta.local(*v).excel(), &st.minute)?,
            Cell::Empty => ws.write_blank(row, col, &st.text)?,
            Cell::Priority(p) => ws.write_string_with_format(row, col, p.code(), &st.priority[*p as usize])?,
            Cell::Formula { formula, result } => {
                ws.write_formula_with_format(row, col, Formula::new(formula).set_result(result), &st.int)?
            }
            Cell::Link { text, to } => match self.anchors.get(to) {
                Some((sheet, r)) => {
                    let url = Url::new(format!("internal:{}!A{}", quote_excel_sheet_name(sheet), r + 1))
                        .set_text(text)
                        .set_tip(self.l.t("Go to the record", "근거로 이동"));
                    ws.write_url_with_format(row, col, url, &st.link)?
                }
                // This reader's file does not hold that sheet; the ID still names the record.
                None => ws.write_string_with_format(row, col, text, &st.text)?,
            },
        };
        Ok(())
    }
}

fn range(sheet: &str, col: usize, rows: usize) -> String {
    let c = col_index_to_excel_letters(col);
    format!("{}!${c}${}:${c}${}", quote_excel_sheet_name(sheet), FIRST + 1, FIRST as usize + rows.max(1))
}

/// Formula over other sheets with the value that it must give.
fn formula(formula: String, result: u64) -> Cell {
    Cell::Formula { formula, result: result.to_string() }
}

struct Names {
    summary: &'static str,
    findings: &'static str,
    basis: &'static str,
    actions: &'static str,
    incident: &'static str,
    activities: &'static str,
    subscriptions: &'static str,
    principals: &'static str,
    keys: &'static str,
    compare: &'static str,
    sources: &'static str,
    gaps: &'static str,
    terms: &'static str,
}

fn names(l: Locale) -> Names {
    Names {
        summary: l.t("Summary", "요약"),
        findings: l.t("Findings", "확인 사항"),
        basis: l.t("Reasons", "판단 근거"),
        actions: l.t("Actions", "조치"),
        incident: l.t("Incident", "사건 분석"),
        activities: l.t("Activity", "활동 기록"),
        subscriptions: l.t("Subscriptions", "구독"),
        principals: l.t("Accounts and apps", "계정과 앱"),
        keys: l.t("Keys", "키"),
        compare: l.t("Change", "지난 보고서 비교"),
        sources: l.t("What was read", "자료 범위"),
        gaps: l.t("Empty items", "비어 있는 항목"),
        terms: l.t("Terms", "용어"),
    }
}

fn state_label(l: Locale, open: bool, state: FindingState) -> &'static str {
    match (open, state) {
        (true, _) => l.t("Open", "남음"),
        (false, FindingState::Resolved) => l.t("Resolved", "해결"),
        (false, FindingState::Open) => l.t("No action needed", "조치 불필요"),
    }
}

const F_PRIORITY: usize = 1;
const F_STATE: usize = 3;
const F_TENANT: usize = 7;
const A_STATE: usize = 1;
const A_LATE: usize = 7;
const E_TENANT: usize = 2;
const E_COUNT: usize = 8;
const E_FINDING: usize = 10;

#[allow(clippy::too_many_lines)]
fn tables(b: &ReportBundle, d: &Derived, n: &Names) -> Vec<Table> {
    let l = b.meta.locale;
    let detail = b.meta.audience != Audience::Executive;
    let acts = b.activities.len();
    let mut out = Vec::new();

    let order = ordered(b);
    out.push(Table {
        name: n.findings,
        title: l.t("Findings", "확인 사항"),
        note: if detail {
            l.t("One row for each finding, in order of priority. The reasons are on the next sheet.",
                "우선순위 순서로 한 줄에 하나씩 적었습니다. 판단 근거는 다음 시트에 있습니다.")
        } else {
            l.t("One row for each finding, in order of priority. The reasons are in the security edition.",
                "우선순위 순서로 한 줄에 하나씩 적었습니다. 판단 근거는 보안 담당용 보고서에 있습니다.")
        }.into(),
        columns: vec![
            ("ID", 8.0), (l.t("Priority", "우선순위"), 9.0), (l.t("Verdict", "판정"), 12.0), (l.t("State", "상태"), 11.0),
            (l.t("Since last report", "지난 보고서 대비"), 15.0), (l.t("Title", "제목"), 42.0), (l.t("In plain words", "쉬운 설명"), 56.0),
            (l.t("Tenant", "테넌트"), 16.0), (l.t("First seen", "처음"), 12.0), (l.t("Last seen", "마지막"), 12.0),
            (l.t("Acts", "활동 횟수"), 12.0), (l.t("Reasons", "근거"), 9.0), (l.t("Actions", "조치"), 20.0),
        ],
        keys: order.iter().map(|f| Some(f.id.clone())).collect(),
        rows: order
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let count: u64 = b.activities.iter().filter(|a| a.findings.contains(&f.id)).map(|a| u64::from(a.count)).sum();
                vec![
                    t(&f.id), Cell::Priority(f.priority), t(f.verdict.label(l)), t(state_label(l, is_open(f), f.state)),
                    t(change_of(b, f).label(l)), long(&f.title), long(&f.plain), t(b.tenant_name(&f.tenant)),
                    Cell::Day(f.first_seen), Cell::Day(f.last_seen),
                    if detail {
                        formula(format!("=SUMIFS({},{},\"*\"&$A{}&\"*\")", range(n.activities, E_COUNT, acts),
                            range(n.activities, E_FINDING, acts), FIRST as usize + i + 1), count)
                    } else {
                        Cell::Int(count as i64)
                    },
                    if detail { Cell::Link { text: l.t("Show", "보기").into(), to: format!("basis:{}", f.id) } } else { t("") },
                    ids(&f.actions),
                ]
            })
            .collect(),
        freeze: 1,
    });

    if detail {
        let mut rows = Vec::new();
        let mut keys = Vec::new();
        for f in &order {
            for (i, s) in f.statements.iter().enumerate() {
                keys.push((i == 0).then(|| format!("basis:{}", f.id)));
                let more: Vec<String> = s.evidence.iter().skip(2).cloned().collect();
                let one = |i: usize| ids(&s.evidence.get(i).cloned().into_iter().collect::<Vec<_>>());
                let tag = match s.kind {
                    StatementKind::Inference => format!("[{}]", s.kind.label(l)),
                    k => k.label(l).to_string(),
                };
                rows.push(vec![
                    Cell::Link { text: f.id.clone(), to: f.id.clone() }, t(f.priority.code()), long(&f.title), t(&tag), long(&s.text),
                    one(0), one(1), ids(&more),
                    t(match s.author {
                        crate::model::Author::Rule => l.t("Rule", "규칙"),
                        crate::model::Author::Person => l.t("Person", "사람"),
                        crate::model::Author::Ai => l.t("AI, checked against records", "AI, 근거 대조함"),
                    }),
                ]);
            }
        }
        out.push(Table {
            name: n.basis,
            title: l.t("Reasons behind each finding", "확인 사항별 판단 근거"),
            note: l.t("One sentence per row. [Inference] goes further than the records. Filter by kind to compare.",
                "한 줄에 한 문장입니다. [추정]은 기록보다 앞선 판단입니다. 구분으로 걸러 비교할 수 있습니다.").into(),
            columns: vec![
                (l.t("Finding", "확인 사항"), 10.0), (l.t("Priority", "우선순위"), 9.0), (l.t("Title", "제목"), 42.0), (l.t("Kind", "구분"), 16.0),
                (l.t("Sentence", "내용"), 64.0), (l.t("Record 1", "근거 1"), 11.0), (l.t("Record 2", "근거 2"), 11.0),
                (l.t("More", "그 밖의 근거"), 14.0), (l.t("Written by", "작성"), 18.0),
            ],
            rows, keys, freeze: 1,
        });
    }

    let actions = ordered_actions(b);
    out.push(Table {
        name: n.actions,
        title: l.t("Actions", "조치"),
        note: l.t("Commands are proposals; nothing runs from this file. Actions count as done when a record confirms them.",
            "명령은 제안이며 이 파일에서 실행되지 않습니다. 기록으로 확인한 조치를 완료로 표시했습니다.").into(),
        columns: vec![
            ("ID", 8.0), (l.t("State", "상태"), 22.0), (l.t("What to do", "조치 내용"), 34.0), (l.t("Findings", "확인 사항"), 11.0),
            (l.t("Owner", "담당"), 17.0), (l.t("Due", "기한"), 12.0), (l.t("Days left", "남은 일수"), 9.0), (l.t("Past due", "기한 경과"), 9.0),
            (l.t("What the check saw", "확인 결과"), 36.0), (l.t("Checked", "확인 시각"), 16.0), (l.t("Record", "근거"), 18.0),
            (l.t("Target", "대상"), 24.0), (l.t("Proposed command", "제안 명령"), 46.0), (l.t("Effect", "영향"), 34.0),
            (l.t("Way back", "되돌리는 방법"), 30.0), (l.t("How to confirm", "완료 확인 방법"), 34.0),
        ],
        keys: actions.iter().map(|a| Some(a.id.clone())).collect(),
        rows: actions
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let r = FIRST as usize + i + 1;
                let of: Vec<String> = order.iter().filter(|f| f.actions.contains(&a.id)).map(|f| f.id.clone()).collect();
                let late = is_overdue(b, a.due, a.state);
                let (yes, no) = (l.t("Yes", "예"), l.t("No", "아니오"));
                vec![
                    t(&a.id), t(a.state.label(l)), long(&a.title), ids(&of), long(a.owner_label(l)), a.due.map_or(Cell::Empty, Cell::Day),
                    Cell::Formula { formula: format!("=IF(F{r}=\"\",\"\",F{r}-report_date)"), result: a.due.map(|due| b.meta.days_until(due).to_string()).unwrap_or_default() },
                    Cell::Formula {
                        formula: format!("=IF(AND(G{r}<0,B{r}<>\"{}\"),\"{yes}\",\"{no}\")", ActionState::Verified.label(l)),
                        result: if late { yes } else { no }.into(),
                    },
                    long(&a.check_result), a.checked_at.map_or(Cell::Empty, Cell::Minute), ids(&a.check_evidence),
                    t(&a.target), long(&a.command), long(&a.impact), long(&a.rollback), long(&a.check),
                ]
            })
            .collect(),
        freeze: 3,
    });

    if detail && !b.incidents.is_empty() {
        let mut rows = Vec::new();
        let mut keys = Vec::new();
        for i in &b.incidents {
            keys.push(Some(i.id.clone()));
            let first = rows.len();
            for q in &i.questions {
                for (kind, text) in [
                    (l.t("Fact", "사실"), &q.fact), (l.t("[Judgement]", "[판단]"), &q.judgement), (l.t("Limit", "한계"), &q.limit),
                ] {
                    rows.push(vec![t(&i.id), t(l.t("1. Questions", "1. 질문과 답")), Cell::Empty, long(&q.question), t(kind), long(text), ids(&q.evidence)]);
                }
            }
            for s in &i.steps {
                rows.push(vec![t(&i.id), t(l.t("2. Order of events", "2. 시간 순서")), Cell::Minute(s.at), long(&s.title), t(s.kind.label(l)), long(&s.detail), ids(&s.evidence)]);
            }
            for x in &i.nodes {
                rows.push(vec![t(&i.id), t(l.t("3. Ways checked", "3. 확인한 경로")), Cell::Empty, long(&x.label), t(x.reach.label(l)), long(&x.detail), ids(&x.evidence)]);
            }
            keys.extend((first + 1..rows.len()).map(|_| None));
        }
        out.push(Table {
            name: n.incident,
            title: l.t("Incident analysis", "사건 상세 분석"),
            note: b.incidents.iter().map(|i| format!("{} {} ({})", i.id, i.title, i.finding)).collect::<Vec<_>>().join(", "),
            columns: vec![
                (l.t("Incident", "사건"), 8.0), (l.t("Part", "부분"), 17.0), (l.t("Time", "시각"), 16.0), (l.t("Question or event", "질문 또는 일"), 34.0),
                (l.t("Kind", "구분"), 28.0), (l.t("Content", "내용"), 60.0), (l.t("Record", "근거"), 30.0),
            ],
            rows, keys, freeze: 1,
        });
    }

    if detail {
        out.push(Table {
            name: n.activities,
            title: l.t("Activity records", "활동 기록"),
            note: l.t("All records in the scope, oldest first. A row with a count above 1 stands for equal acts between the two times.",
                "범위 안의 모든 기록을 오래된 순서로 적었습니다. 횟수가 1보다 크면 두 시각 사이의 같은 활동을 묶은 줄입니다.").into(),
            columns: vec![
                ("ID", 10.0), (l.t("Time", "시각"), 16.0), (l.t("Tenant", "테넌트"), 16.0), (l.t("Subscription", "구독"), 20.0),
                (l.t("Account or app", "계정 또는 앱"), 26.0), (l.t("Operation", "작업"), 56.0), (l.t("Target", "대상"), 24.0),
                (l.t("Result", "결과"), 10.0), (l.t("Count", "횟수"), 7.0), (l.t("Address", "주소"), 15.0),
                (l.t("Finding", "확인 사항"), 10.0), (l.t("Source", "자료"), 8.0), (l.t("Until", "마지막 시각"), 16.0),
            ],
            keys: b.activities.iter().map(|a| Some(a.id.clone())).collect(),
            rows: b
                .activities
                .iter()
                .map(|a| {
                    vec![
                        t(&a.id), Cell::Minute(a.at), t(b.tenant_name(&a.tenant)), t(b.subscription_name(&a.subscription)),
                        t(b.principal_name(&a.principal)), t(&a.operation), t(&a.target), t(&a.result), Cell::Int(i64::from(a.count)), t(&a.source_ip),
                        match a.findings.as_slice() {
                            [] => Cell::Empty,
                            [f] => Cell::Link { text: f.clone(), to: f.clone() },
                            more => t(&more.join(", ")),
                        },
                        // A link on each of ten thousand rows makes Excel slow, so the source is plain text.
                        t(&a.source), Cell::Minute(a.last),
                    ]
                })
                .collect(),
            freeze: 1,
        });
        out.push(Table {
            name: n.subscriptions,
            title: l.t("Subscriptions", "구독"),
            note: l.t("The scope of this report.", "이 보고서가 다룬 범위입니다.").into(),
            columns: vec![("ID", 8.0), (l.t("Tenant", "테넌트"), 18.0), (l.t("Name", "이름"), 24.0), (l.t("Used for", "용도"), 22.0),
                (l.t("Resources", "리소스"), 10.0), (l.t("Acts", "활동 횟수"), 12.0), (l.t("Azure ID", "Azure ID"), 40.0)],
            keys: b.subscriptions.iter().map(|x| Some(x.id.clone())).collect(),
            rows: b.subscriptions.iter().enumerate().map(|(i, x)| {
                let count = b.activities.iter().filter(|a| a.subscription == x.id).map(|a| u64::from(a.count)).sum();
                vec![t(&x.id), t(b.tenant_name(&x.tenant)), t(&x.name), t(&x.purpose), x.resources.map_or(Cell::Empty, |n| Cell::Int(i64::from(n))),
                    formula(format!("=SUMIFS({},{},$C{})", range(n.activities, E_COUNT, acts), range(n.activities, 3, acts), FIRST as usize + i + 1), count),
                    t(&x.azure_id)]
            }).collect(),
            freeze: 1,
        });
        out.push(Table {
            name: n.principals,
            title: l.t("Accounts and apps", "계정과 앱"),
            note: l.t("Each account that the findings name, with the reason for its verdict.", "확인 사항에 나오는 계정과 판정 이유입니다.").into(),
            columns: vec![("ID", 8.0), (l.t("Verdict", "판정"), 12.0), (l.t("Name", "이름"), 28.0), (l.t("Kind", "종류"), 12.0), (l.t("Tenant", "테넌트"), 16.0),
                (l.t("Roles", "역할"), 40.0), (l.t("State now", "지금 상태"), 28.0), (l.t("Reason", "이유"), 50.0), (l.t("Record", "근거"), 26.0)],
            keys: b.principals.iter().map(|x| Some(x.id.clone())).collect(),
            rows: b.principals.iter().map(|x| vec![t(&x.id), t(x.verdict.label(l)), t(&x.name), t(&x.kind), t(b.tenant_name(&x.tenant)),
                long(&x.roles), long(&x.state), long(&x.reason), ids(&x.evidence)]).collect(),
            freeze: 1,
        });
        out.push(Table {
            name: n.keys,
            title: l.t("Keys that were read or found", "조회되거나 발견된 키"),
            note: l.t("The keys themselves are never written here.", "키 값은 어디에도 적지 않습니다.").into(),
            columns: vec![("ID", 8.0), (l.t("Verdict", "판정"), 12.0), (l.t("Service", "서비스"), 26.0), (l.t("Subscription", "구독"), 22.0), (l.t("Exposed by", "노출 경로"), 24.0),
                (l.t("Last used", "마지막 사용"), 16.0), (l.t("Changed", "바꾼 시각"), 16.0), (l.t("State", "상태"), 36.0), (l.t("Record", "근거"), 14.0)],
            keys: b.ai_keys.iter().map(|x| Some(x.id.clone())).collect(),
            rows: b.ai_keys.iter().map(|x| vec![t(&x.id), t(x.verdict.label(l)), t(&x.resource), t(b.subscription_name(&x.subscription)), t(&x.found_in),
                x.last_used.map_or(Cell::Empty, Cell::Minute), x.rotated_at.map_or(Cell::Empty, Cell::Minute), long(&x.note), ids(&x.evidence)]).collect(),
            freeze: 1,
        });
    }

    out.push(Table {
        name: n.compare,
        title: l.t("Open risks by period", "기간별 남은 위험"),
        note: b.previous.as_ref().map_or_else(
            || l.t("There is no earlier report to compare with.", "비교할 지난 보고서가 없습니다.").into(),
            |p| if l == Locale::Ko { format!("지난 보고서 {}와 비교했습니다. 바뀐 항목은 '확인 사항' 시트의 '지난 보고서 대비' 열에서 걸러 볼 수 있습니다.", p.report_id) }
                else { format!("Compared with {}. Filter the column \"Since last report\" on the sheet \"Findings\" for the items.", p.report_id) },
        ),
        columns: vec![(l.t("Period", "기간"), 12.0), ("P1", 9.0), ("P2", 9.0), ("P3", 9.0), ("P4", 9.0), (l.t("Total", "합계"), 9.0)],
        keys: b.history.iter().map(|_| None).collect(),
        rows: b.history.iter().enumerate().map(|(i, h)| {
            let r = FIRST as usize + i + 1;
            let last = i + 1 == b.history.len();
            let mut v = vec![t(&h.label)];
            for (p, x) in Priority::ALL.iter().zip(h.values()) {
                v.push(if last {
                    formula(open_formula(l, n, b.findings.len(), Some(p.code()), None), u64::from(x))
                } else { Cell::Int(i64::from(x)) });
            }
            v.push(formula(format!("=SUM(B{r}:E{r})"), h.values().iter().map(|v| u64::from(*v)).sum()));
            v
        }).collect(),
        freeze: 1,
    });
    out.push(Table {
        name: n.sources,
        title: l.t("Sources and their limits", "확인한 자료와 범위의 한계"),
        note: l.t("Where data is limited, these records alone cannot show whether a risk exists.",
            "확인이 제한된 범위는 이 자료만으로 위험 여부를 판단할 수 없습니다.").into(),
        columns: vec![("ID", 8.0), (l.t("Coverage", "확인 정도"), 13.0), (l.t("Source", "자료"), 24.0), (l.t("Limit, and how to complete the data", "확인이 제한된 내용과 보완 방법"), 60.0),
            (l.t("Acts read", "읽은 활동"), 10.0), (l.t("From", "시작"), 12.0), (l.t("To", "끝"), 12.0), (l.t("Scope", "범위"), 28.0), (l.t("Query", "조회"), 60.0)],
        keys: b.sources.iter().map(|x| Some(x.id.clone())).collect(),
        rows: b.sources.iter().map(|x| vec![t(&x.id), t(x.coverage.label(l)), t(&x.name), long(&x.gap), x.rows.map_or(Cell::Empty, |n| Cell::Int(n as i64)),
            x.from.map_or(Cell::Empty, Cell::Day), x.to.map_or(Cell::Empty, Cell::Day), long(&x.scope), long(&x.query)]).collect(),
        freeze: 1,
    });
    if !b.gaps.is_empty() {
        out.push(Table {
            name: n.gaps,
            title: l.t("Empty items and the reasons", "비어 있는 항목과 이유"),
            note: l.t("These values are missing. Empty does not mean zero or none.", "아직 채워지지 않은 값입니다. 0이나 없음을 뜻하지 않습니다.").into(),
            columns: vec![(l.t("Item", "항목"), 34.0), (l.t("Reason", "이유"), 100.0)],
            keys: b.gaps.iter().map(|_| None).collect(),
            rows: b.gaps.iter().map(|g| vec![t(&g.name), long(&g.reason)]).collect(),
            freeze: 1,
        });
    }
    let mut rows: Vec<Vec<Cell>> = d.figures.iter().map(|f| vec![t(f.label), long(f.definition), t(l.t("Number", "숫자"))]).collect();
    rows.extend(Priority::ALL.map(|p| vec![t(p.code()), long(p.meaning(l)), t(l.t("Priority", "우선순위"))]));
    rows.extend(b.glossary.iter().map(|x| vec![t(&x.term), long(&x.meaning), t(l.t("Term", "용어"))]));
    out.push(Table {
        name: n.terms,
        title: l.t("Numbers and terms", "숫자와 용어 설명"),
        note: l.t("How each number is counted and what each word means.", "각 숫자를 센 방법과 낱말의 뜻입니다.").into(),
        columns: vec![(l.t("Word", "이름"), 30.0), (l.t("Meaning", "뜻"), 90.0), (l.t("Kind", "구분"), 12.0)],
        keys: rows.iter().map(|_| None).collect(),
        rows,
        freeze: 1,
    });
    out
}

fn open_formula(l: Locale, n: &Names, rows: usize, priority: Option<&str>, tenant_cell: Option<&str>) -> String {
    let mut f = format!("=COUNTIFS({},\"{}\"", range(n.findings, F_STATE, rows), l.t("Open", "남음"));
    if let Some(p) = priority {
        f.push_str(&format!(",{},\"{p}\"", range(n.findings, F_PRIORITY, rows)));
    }
    if let Some(c) = tenant_cell {
        f.push_str(&format!(",{},{c}", range(n.findings, F_TENANT, rows)));
    }
    f + ")"
}

fn write_table(cx: &Ctx<'_>, ws: &mut Worksheet, table: &Table, back: &str) -> Result<(), StudioError> {
    let st = &cx.st;
    let last_col = table.columns.len() as u16 - 1;
    let last_row = FIRST + (table.rows.len() as u32).max(1) - 1;
    ws.set_name(table.name)?;
    for (i, (_, w)) in table.columns.iter().enumerate() {
        ws.set_column_width(i as u16, *w)?;
    }
    ws.write_url_with_format(0, 0, Url::new(format!("internal:{}!A1", quote_excel_sheet_name(back))).set_text(format!("← {back}")), &st.muted.clone().set_font_color(ACCENT))?;
    ws.set_row_height(1, 26)?;
    ws.write_string_with_format(1, 0, table.title, &st.title)?;
    ws.write_string_with_format(2, 0, sanitize_untrusted_text(&table.note), &st.muted)?;
    ws.set_row_height(HEADER, 30)?;
    for (i, (h, _)) in table.columns.iter().enumerate() {
        let number = table.rows.iter().any(|r| matches!(r.get(i), Some(Cell::Int(_) | Cell::Formula { .. })));
        let head = if number { st.head.clone().set_align(FormatAlign::Right).set_indent(1) } else { st.head.clone() };
        ws.write_string_with_format(HEADER, i as u16, *h, &head)?;
    }
    for (r, row) in table.rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            cx.write(ws, FIRST + r as u32, c as u16, cell)?;
        }
    }
    ws.autofilter(HEADER, 0, last_row, last_col)?;
    ws.set_freeze_panes(FIRST, table.freeze)?;
    ws.set_repeat_rows(HEADER, HEADER)?;
    ws.set_print_area(1, 0, last_row, last_col)?;
    page(cx, ws, table.title)?;
    ws.set_row_height(0, 22)?;
    ws.insert_image_with_offset(0, 1, &logo(0.1)?, 24, 6)?;
    if table.columns.iter().map(|(_, w)| w).sum::<f64>() > 280.0 {
        // Too wide for one sheet of paper: two pages side by side, with the first columns on both.
        ws.set_print_fit_to_pages(2, 0);
        ws.set_repeat_columns(0, table.freeze.max(1) - 1)?;
    }
    Ok(())
}

/// The FDAI logo; a scale of 1 is 665 x 167 pixels.
fn logo(scale: f64) -> Result<Image, StudioError> {
    Ok(Image::new_from_buffer(LOCKUP)?.set_scale_width(scale).set_scale_height(scale).set_alt_text("FDAI"))
}

fn page(cx: &Ctx<'_>, ws: &mut Worksheet, title: &str) -> Result<(), StudioError> {
    let m = &cx.b.meta;
    ws.set_landscape();
    ws.set_paper_size(9);
    ws.set_print_fit_to_pages(1, 0);
    ws.set_margins(0.4, 0.4, 0.6, 0.6, 0.3, 0.3);
    let mark = marks(cx.b).join(" · ");
    // The first sheet has the logo beside its title.
    let first = cx.l.t("Summary", "요약") == title;
    ws.set_header(format!("&L{}&C&9{}&R&9{mark}", if first { "" } else { "&G" }, title.replace('&', "&&")));
    if !first {
        ws.set_header_image(&logo(0.11)?, HeaderImagePosition::Left)?;
    }
    ws.set_footer(format!("&L&9{}&R&9&P / &N", m.report_id.replace('&', "&&")));
    ws.set_screen_gridlines(false);
    Ok(())
}

/// What every page has to say about the data itself.
#[must_use]
pub fn marks(b: &ReportBundle) -> Vec<&'static str> {
    let l = b.meta.locale;
    let mut v = Vec::new();
    if b.meta.sample {
        v.push(l.t("SAMPLE, invented data", "견본, 지어낸 자료"));
    }
    if b.meta.masked {
        v.push(l.t("Names hidden for sharing", "이름을 가린 공유용"));
    }
    v
}

/// For whom this edition was made.
#[must_use]
pub fn edition(b: &ReportBundle) -> String {
    let who = b.meta.audience.label(b.meta.locale);
    match b.meta.locale {
        Locale::Ko => format!("{who}용"),
        Locale::En => format!("{who} edition"),
    }
}

const WIDTH: u16 = 12;

#[allow(clippy::too_many_lines)]
fn write_summary(cx: &Ctx<'_>, ws: &mut Worksheet, d: &Derived, n: &Names, tables: &[Table]) -> Result<(), StudioError> {
    let (b, l, st) = (cx.b, cx.l, &cx.st);
    let m = &b.meta;
    let detail = m.audience != Audience::Executive;
    let (nf, na, ne) = (b.findings.len(), b.actions.len(), b.activities.len());
    ws.set_name(n.summary)?;
    ws.set_tab_color(ACCENT);
    ws.insert_image_with_offset(0, WIDTH, &logo(0.135)?, 0, 10)?;
    ws.set_column_width(0, 2)?;
    for c in 1..=WIDTH {
        ws.set_column_width(c, 12.5)?;
    }
    ws.set_row_height(0, 34)?;
    ws.merge_range(0, 1, 0, WIDTH, &sanitize_untrusted_text(&m.title), &st.title)?;
    let line = [
        sanitize_untrusted_text(&m.organization), m.period(),
        edition(b), m.report_id.clone(),
    ].join("  ·  ");
    ws.merge_range(1, 1, 1, 8, &line, &st.muted)?;
    ws.merge_range(1, 9, 1, 10, l.t("Report date", "보고 시점"), &st.muted.clone().set_align(FormatAlign::Right))?;
        ws.write_number_with_format(1, 11, cx.day(m.generated_at), &st.muted.clone().set_num_format("yyyy-mm-dd").set_align(FormatAlign::Left))?;
    let mark = marks(b).join(" · ");
    if !mark.is_empty() {
        ws.merge_range(2, 1, 2, WIDTH, &mark, &st.warn)?;
    }

    // Numbers.
    let count = |sheet: &str, col, rows, v: &str| format!("=COUNTIF({},\"{v}\")", range(sheet, col, rows));
    let cards = [
        ("open", open_formula(l, n, nf, None, None)),
        ("open_p1", open_formula(l, n, nf, Some("P1"), None)),
        ("overdue", count(n.actions, A_LATE, na, l.t("Yes", "예"))),
        ("contradicted", count(n.actions, A_STATE, na, ActionState::Contradicted.label(l))),
        ("verified", count(n.actions, A_STATE, na, ActionState::Verified.label(l))),
        ("sources_gap", format!("=COUNTA({0})-COUNTIF({0},\"{1}\")", range(n.sources, 1, b.sources.len()), crate::model::Coverage::Complete.label(l))),
    ];
    let notes = |key: &str| -> String {
        let ko = l == Locale::Ko;
        match key {
            "open" => d.trend(b).map_or_else(String::new, |v| if ko { format!("지난 보고서보다 {v:+}") } else { format!("{v:+} since the last report") }),
            "verified" | "contradicted" | "overdue" => if ko { format!("전체 조치 {}건", na) } else { format!("of {na} actions") },
            "sources_gap" => if ko { format!("전체 자료 {}종", b.sources.len()) } else { format!("of {} sources", b.sources.len()) },
            _ => l.t("priority P1", "우선순위 P1").into(),
        }
    };
    ws.set_row_height(3, 8)?;
    ws.set_row_height(4, 24)?;
    ws.set_row_height(5, 38)?;
    ws.set_row_height(6, 22)?;
    for (i, (key, f)) in cards.iter().enumerate() {
        let c = 1 + 2 * i as u16;
        let fig = d.figure(key);
        ws.merge_range(4, c, 4, c + 1, fig.map_or("", |f| f.label), &st.kpi_label)?;
        ws.merge_range(5, c, 5, c + 1, "", &st.kpi)?;
        ws.write_formula_with_format(5, c, Formula::new(f).set_result(d.get(key).to_string()), &st.kpi)?;
        ws.merge_range(6, c, 6, c + 1, &notes(key), &st.kpi_note)?;
    }

    // The summary lines, each with the way to its records.
    ws.set_row_height(8, 24)?;
    ws.merge_range(8, 1, 8, WIDTH, l.t("In five lines", "다섯 줄 요약"), &st.section)?;
    let mut r = 9;
    for h in &d.headlines {
        ws.set_row_height(r, 34)?;
        ws.merge_range(r, 1, r, 2, &h.title, &st.body_bold)?;
        ws.merge_range(r, 3, r, 9, &sanitize_untrusted_text(&h.text), &st.body)?;
        for i in 0..3_u16 {
            let link = st.link.clone().set_align(FormatAlign::VerticalCenter).set_border_bottom(FormatBorder::None);
            if let Some(id) = h.refs.get(usize::from(i)) {
                if let Some((sheet, row)) = cx.anchors.get(id) {
                    let more = h.refs.len().saturating_sub(3);
                    let text = if i == 2 && more > 0 { format!("{id} +{more}") } else { id.clone() };
                    ws.write_url_with_format(r, 10 + i, Url::new(format!("internal:{}!A{}", quote_excel_sheet_name(sheet), row + 1)).set_text(text), &link)?;
                }
            }
        }
        r += 1;
    }

    // Charts over the sheets of this file.
    r += 1;
    ws.set_row_height(r, 24)?;
    ws.merge_range(r, 1, r, 6, l.t("Open risks by period and priority", "기간별 남은 위험과 우선순위"), &st.section)?;
    ws.merge_range(r, 7, r, WIDTH, l.t("Actions by state", "조치 상태"), &st.section)?;
    let chart_row = r + 1;
    let font = |size: f64| { let mut f = ChartFont::new(); f.set_size(size).set_color(MUTED); f };
    let hist = b.history.len();
    if hist > 0 {
        let mut chart = Chart::new(ChartType::ColumnStacked);
        for (i, p) in Priority::ALL.iter().enumerate() {
            chart.add_series().set_name(p.code())
                .set_categories(&*format!("={}", range(n.compare, 0, hist)))
                .set_values(&*format!("={}", range(n.compare, i + 1, hist)))
                .set_gap(60).set_overlap(100)
                .set_format(ChartFormat::new().set_solid_fill(ChartSolidFill::new().set_color(p.color()))
                    .set_border(ChartLine::new().set_color("FFFFFF").set_width(1.5)));
        }
        chart.legend().set_position(ChartLegendPosition::Top).set_font(&font(9.0));
        chart.x_axis().set_font(&font(9.0));
        chart.y_axis().set_font(&font(9.0)).set_major_unit(2).set_major_gridlines_line(ChartLine::new().set_color(LINE))
            .set_format(ChartFormat::new().set_no_line());
        chart.chart_area().set_format(ChartFormat::new().set_no_border());
        chart.set_width(560).set_height(250);
        chart.set_alt_text(l.t("Stacked columns: open risks by period and priority", "기간별 남은 위험을 우선순위로 쌓은 그래프"));
        ws.insert_chart(chart_row, 1, &chart)?;
    }
    // The chart needs its counts in cells; they stand below the tenants as a small table.
    let tenants = b.tenants.len() as u32;
    let table_row = chart_row + 14;
    let state_row = table_row + 5 + tenants;
    let mut chart = Chart::new(ChartType::Bar);
    let me = quote_excel_sheet_name(n.summary);
    let (s0, s1) = (state_row + 2, state_row + 1 + ActionState::ALL.len() as u32);
    chart.add_series()
        .set_categories(&*format!("={me}!$B${s0}:$B${s1}")).set_values(&*format!("={me}!$E${s0}:$E${s1}")).set_gap(50)
        .set_format(ChartFormat::new().set_solid_fill(ChartSolidFill::new().set_color(ACCENT)))
        .set_data_label(ChartDataLabel::new().show_value().set_font(&font(9.0)));
    chart.legend().set_hidden();
    // In a bar chart this library calls the vertical axis, which holds the states, `y`.
    chart.y_axis().set_reverse().set_font(&font(9.0));
    chart.x_axis().set_hidden(true).set_major_gridlines(false);
    chart.chart_area().set_format(ChartFormat::new().set_no_border());
    chart.set_width(560).set_height(250);
    chart.set_alt_text(l.t("Bars: number of actions by state", "상태별 조치 수 막대그래프"));
    ws.insert_chart(chart_row, 7, &chart)?;

    // Tenants.
    ws.set_row_height(table_row, 24)?;
    ws.merge_range(table_row, 1, table_row, WIDTH, l.t("By tenant", "테넌트별"), &st.section)?;
    let head = [l.t("Tenant", "테넌트"), "", l.t("Subscriptions", "구독"), l.t("Open risks", "남은 위험"), "P1", "P2", "P3", "P4", l.t("Acts", "활동 횟수")];
    for (i, h) in head.iter().enumerate() {
        let head = if i >= 2 { st.head.clone().set_align(FormatAlign::Right).set_indent(1).unset_text_wrap() } else { st.head.clone() };
        ws.write_string_with_format(table_row + 1, 1 + i as u16, *h, &head)?;
    }
    for (i, x) in b.tenants.iter().enumerate() {
        let r = table_row + 2 + i as u32;
        let cell = format!("$B{}", r + 1);
        cx.write(ws, r, 1, &t(&x.name))?;
        cx.write(ws, r, 2, &Cell::Empty)?;
        let subs = b.subscriptions.iter().filter(|s| s.tenant == x.id).count() as u64;
        let mine = |p: Option<Priority>| b.findings.iter().filter(|f| is_open(f) && f.tenant == x.id && p.is_none_or(|p| f.priority == p)).count() as u64;
        let acts: u64 = b.activities.iter().filter(|a| a.tenant == x.id).map(|a| u64::from(a.count)).sum();
        let two = |detail_formula: String, v: u64| if detail { formula(detail_formula, v) } else { Cell::Int(v as i64) };
        cx.write(ws, r, 3, &two(format!("=COUNTIF({},{cell})", range(n.subscriptions, 1, b.subscriptions.len())), subs))?;
        cx.write(ws, r, 4, &formula(open_formula(l, n, nf, None, Some(&cell)), mine(None)))?;
        for (j, p) in Priority::ALL.iter().enumerate() {
            cx.write(ws, r, 5 + j as u16, &formula(open_formula(l, n, nf, Some(p.code()), Some(&cell)), mine(Some(*p))))?;
        }
        cx.write(ws, r, 9, &two(format!("=SUMIFS({},{},{cell})", range(n.activities, E_COUNT, ne), range(n.activities, E_TENANT, ne)), acts))?;
    }
    let total = table_row + 2 + tenants;
    let bold = |f: &Format| f.clone().set_bold().set_border_top(FormatBorder::Thin).set_border_top_color(RULE);
    ws.write_string_with_format(total, 1, l.t("Total", "합계"), &bold(&st.text))?;
    ws.write_blank(total, 2, &bold(&st.text))?;
    let sums = [d.get("subscriptions"), d.get("open"), d.open_by_priority[0], d.open_by_priority[1], d.open_by_priority[2], d.open_by_priority[3], d.get("activities")];
    for (i, v) in sums.iter().enumerate() {
        let c = col_index_to_excel_letters(3 + i);
        ws.write_formula_with_format(total, 3 + i as u16,
            Formula::new(format!("=SUM({c}{}:{c}{})", table_row + 3, total)).set_result(v.to_string()), &bold(&st.int))?;
    }

    // Actions by state, next to the way through the file.
    ws.set_row_height(state_row - 1, 24)?;
    ws.merge_range(state_row - 1, 1, state_row - 1, 5, l.t("Actions by state", "조치 상태"), &st.section)?;
    ws.merge_range(state_row - 1, 7, state_row - 1, WIDTH, l.t("In this file", "이 파일의 구성"), &st.section)?;
    ws.merge_range(state_row, 1, state_row, 3, l.t("State", "상태"), &st.head)?;
    ws.write_string_with_format(state_row, 4, l.t("Actions", "조치 수"), &st.head.clone().set_align(FormatAlign::Right).set_indent(1))?;
    for (i, s) in ActionState::ALL.iter().enumerate() {
        let r = state_row + 1 + i as u32;
        ws.merge_range(r, 1, r, 3, s.label(l), &st.text)?;
        let v = b.actions.iter().filter(|a| a.state == *s).count() as u64;
        cx.write(ws, r, 4, &formula(format!("=COUNTIF({},B{})", range(n.actions, A_STATE, na), r + 1), v))?;
    }
    ws.merge_range(state_row, 7, state_row, 8, l.t("Sheet", "시트"), &st.head)?;
    ws.merge_range(state_row, 9, state_row, WIDTH, l.t("What it answers", "담긴 내용"), &st.head)?;
    for (i, x) in tables.iter().enumerate() {
        let r = state_row + 1 + i as u32;
        ws.merge_range(r, 7, r, 8, "", &st.link)?;
        ws.write_url_with_format(r, 7, Url::new(format!("internal:{}!A1", quote_excel_sheet_name(x.name))).set_text(x.name), &st.link)?;
        ws.merge_range(r, 9, r, WIDTH, x.title, &st.text)?;
    }
    let end = (state_row + tables.len() as u32).max(state_row + ActionState::ALL.len() as u32);
    ws.set_print_area(0, 0, end, WIDTH)?;
    page(cx, ws, l.t("Summary", "요약"))?;
    ws.set_print_fit_to_pages(1, 1);
    ws.set_portrait();
    Ok(())
}

/// Makes the workbook in memory.
///
/// # Errors
/// Returns the reason of the spreadsheet library when a sheet cannot be written.
pub fn render(b: &ReportBundle, d: &Derived) -> Result<Vec<u8>, StudioError> {
    let l = b.meta.locale;
    let n = names(l);
    let tables = tables(b, d, &n);
    let mut anchors = Anchors::new();
    for x in &tables {
        for (i, k) in x.keys.iter().enumerate() {
            if let Some(k) = k {
                anchors.insert(k.clone(), (x.name, FIRST + i as u32));
            }
        }
    }
    let cx = Ctx { b, l, st: styles(l.t("Segoe UI", "맑은 고딕")), anchors };
    let mut wb = Workbook::new();
    wb.set_properties(&DocProperties::new().set_title(&b.meta.title).set_subject(&b.meta.report_id).set_author("FDAI").set_company("FDAI"));
    write_summary(&cx, wb.add_worksheet(), d, &n, &tables)?;
    wb.define_name("report_date", &format!("={}!$L$2", quote_excel_sheet_name(n.summary)))?;
    for x in &tables {
        write_table(&cx, wb.add_worksheet(), x, n.summary)?;
    }
    Ok(wb.save_to_buffer()?)
}
