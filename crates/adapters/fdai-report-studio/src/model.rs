// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The one set of facts that every report file is made from.
//!
//! Excel, PDF and PowerPoint read this model and the figures derived from it, never their own queries,
//! so a number or an ID cannot differ between two files.

use serde::{Deserialize, Serialize};

/// Seconds since 1970-01-01 UTC.
pub type Unix = i64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Locale {
    Ko,
    En,
}

impl Locale {
    #[must_use]
    pub fn t(self, en: &'static str, ko: &'static str) -> &'static str {
        match self {
            Self::Ko => ko,
            Self::En => en,
        }
    }
}

/// Who the report is written for. It decides which sections appear, never what a number is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    Executive,
    Operator,
    Security,
}

impl Audience {
    #[must_use]
    pub fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Executive => l.t("Executive", "임원"),
            Self::Operator => l.t("Operator", "운영자"),
            Self::Security => l.t("Security", "보안 담당"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Meta {
    pub report_id: String,
    pub title: String,
    pub organization: String,
    pub locale: Locale,
    pub audience: Audience,
    pub period_from: Unix,
    /// Exclusive end of the period.
    pub period_to: Unix,
    pub generated_at: Unix,
    /// Offset of the display time zone, such as 540 for Korea.
    pub utc_offset_minutes: i32,
    pub utc_offset_label: String,
    /// Invented data. Every file says so on every page.
    pub sample: bool,
    /// Names and identifiers were replaced for sharing.
    pub masked: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tenant {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Subscription {
    pub id: String,
    pub tenant: String,
    pub name: String,
    pub azure_id: String,
    /// Empty when nobody told FDAI.
    pub purpose: String,
    pub resources: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Priority {
    P1,
    P2,
    P3,
    P4,
}

impl Priority {
    pub const ALL: [Self; 4] = [Self::P1, Self::P2, Self::P3, Self::P4];

    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::P1 => "P1",
            Self::P2 => "P2",
            Self::P3 => "P3",
            Self::P4 => "P4",
        }
    }

    /// One hue from dark to light, because priority is an order.
    #[must_use]
    pub fn color(self) -> &'static str {
        match self {
            Self::P1 => "14285C",
            Self::P2 => "2F5FE3",
            Self::P3 => "93B3F5",
            Self::P4 => "D3DCEB",
        }
    }

    #[must_use]
    pub fn meaning(self, l: Locale) -> &'static str {
        match self {
            Self::P1 => l.t("recommended first", "우선 조치 권장"),
            Self::P2 => l.t("recommended this week", "이번 주 조치 권장"),
            Self::P3 => l.t("can be scheduled", "일정에 맞춰 조치"),
            Self::P4 => l.t("for reference", "참고"),
        }
    }
}

/// Same meaning as the verdicts of `fdai.breach-investigation.v1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Records prove it.
    Confirmed,
    /// The circumstances point to it, but nothing proves it.
    Suspected,
    /// No sign of an attack or of regular work. A person has to look.
    NeedsReview,
    /// It was tried and refused.
    Attempt,
    /// Looks like regular work. Always an estimate, with its reason.
    Normal,
}

impl Verdict {
    pub const ALL: [Self; 5] = [
        Self::Confirmed,
        Self::Suspected,
        Self::NeedsReview,
        Self::Attempt,
        Self::Normal,
    ];

    #[must_use]
    pub fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Confirmed => l.t("Confirmed", "확정"),
            Self::Suspected => l.t("Suspected", "의심"),
            Self::NeedsReview => l.t("Needs review", "확인 필요"),
            Self::Attempt => l.t("Attempt, refused", "시도 후 차단"),
            Self::Normal => l.t("Presumed normal", "정상 추정"),
        }
    }

    /// Whether a finding with this verdict is a risk as long as it is not resolved.
    #[must_use]
    pub fn is_risk(self) -> bool {
        matches!(self, Self::Confirmed | Self::Suspected | Self::NeedsReview)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingState {
    Open,
    Resolved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatementKind {
    Fact,
    /// A conclusion that goes further than the records. Always marked as such.
    Inference,
    /// Why the system let it happen.
    WhyAllowed,
    /// Why something was judged to be regular work.
    NormalBasis,
    /// Why an earlier verdict changed.
    Correction,
    /// What the records cannot show.
    Limit,
}

impl StatementKind {
    #[must_use]
    pub fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Fact => l.t("Fact", "사실"),
            Self::Inference => l.t("Inference", "추정"),
            Self::WhyAllowed => l.t("Background", "허용된 배경"),
            Self::NormalBasis => l.t("Basis for normal", "정상으로 본 근거"),
            Self::Correction => l.t("Correction", "이전 판정 정정"),
            Self::Limit => l.t("Limit", "한계"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    /// Written by a rule from the records.
    Rule,
    Person,
    /// Written by a model. Kept only when its evidence supports it, see `validate`.
    Ai,
}

/// One sentence and the records behind it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Statement {
    pub kind: StatementKind,
    pub text: String,
    /// IDs of activities (`E-`), collected sources (`Q-`) or accounts, keys and subscriptions.
    pub evidence: Vec<String>,
    pub author: Author,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub priority: Priority,
    pub verdict: Verdict,
    pub state: FindingState,
    pub title: String,
    /// One sentence without jargon.
    pub plain: String,
    pub tenant: String,
    pub first_seen: Unix,
    pub last_seen: Unix,
    pub statements: Vec<Statement>,
    pub actions: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionState {
    Open,
    InProgress,
    /// The owner says it is done; no record shows it yet.
    Claimed,
    /// No connected source can show whether it is done. Never the same as done.
    Unverifiable,
    /// A record shows that it is done.
    Verified,
    /// The owner says it is done, but a record shows that the risk is still there.
    Contradicted,
}

impl ActionState {
    pub const ALL: [Self; 6] = [
        Self::Verified,
        Self::Contradicted,
        Self::Claimed,
        Self::Unverifiable,
        Self::InProgress,
        Self::Open,
    ];

    #[must_use]
    pub fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Open => l.t("Not started", "시작 전"),
            Self::InProgress => l.t("In progress", "진행 중"),
            Self::Claimed => l.t("Reported done, record pending", "완료 보고, 기록 확인 필요"),
            Self::Unverifiable => l.t("No record can show it", "확인할 기록 없음"),
            Self::Verified => l.t("Done, seen in records", "완료, 기록으로 확인"),
            Self::Contradicted => l.t("Reported done, follow-up advised", "완료 보고, 추가 확인 필요"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub title: String,
    pub target: String,
    /// Proposed only. FDAI does not run it from a report.
    pub command: String,
    pub impact: String,
    pub rollback: String,
    /// Empty: nobody is named yet.
    pub owner: String,
    /// `None`: no date was set. Such an action is never past due.
    pub due: Option<Unix>,
    /// How a record can show that it is done.
    pub check: String,
    pub state: ActionState,
    pub checked_at: Option<Unix>,
    pub check_evidence: Vec<String>,
    /// What the check saw.
    pub check_result: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Question {
    pub question: String,
    pub fact: String,
    pub judgement: String,
    pub limit: String,
    pub evidence: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Attack,
    Detection,
    Response,
}

impl StepKind {
    #[must_use]
    pub fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Attack => l.t("Activity", "관련 활동"),
            Self::Detection => l.t("Detection", "탐지"),
            Self::Response => l.t("Response", "대응"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Step {
    pub at: Unix,
    pub kind: StepKind,
    pub title: String,
    pub detail: String,
    pub evidence: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// Records show that it was used.
    Used,
    /// It could be reached with the same rights, and no use was seen.
    Reachable,
    /// Checked and closed.
    Blocked,
    /// No records to decide.
    Unknown,
}

impl Reach {
    pub const ALL: [Self; 4] = [Self::Used, Self::Reachable, Self::Blocked, Self::Unknown];

    #[must_use]
    pub fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Used => l.t("Used, seen in records", "사용됨, 기록 있음"),
            Self::Reachable => l.t("Reachable, no use seen", "접근 가능, 사용 기록 없음"),
            Self::Blocked => l.t("Closed", "차단됨"),
            Self::Unknown => l.t("Not known, no records", "확인 불가, 기록 없음"),
        }
    }
}

/// A box in the picture of what the incident touched. `column` 0 is where it began.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImpactNode {
    pub id: String,
    pub column: u8,
    pub label: String,
    pub detail: String,
    pub reach: Reach,
    pub evidence: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImpactEdge {
    pub from: String,
    pub to: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Incident {
    pub id: String,
    pub finding: String,
    pub title: String,
    pub questions: Vec<Question>,
    pub steps: Vec<Step>,
    pub nodes: Vec<ImpactNode>,
    pub edges: Vec<ImpactEdge>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Activity {
    pub id: String,
    pub at: Unix,
    /// End of the row when it stands for several equal acts.
    pub last: Unix,
    /// How many equal acts the row stands for.
    pub count: u32,
    pub tenant: String,
    pub subscription: String,
    pub principal: String,
    pub operation: String,
    pub target: String,
    pub result: String,
    pub source_ip: String,
    /// ID of the collected source.
    pub source: String,
    /// One record can belong to several findings, the most urgent first.
    #[serde(default)]
    pub findings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Principal {
    pub id: String,
    pub tenant: String,
    pub name: String,
    pub kind: String,
    pub roles: String,
    pub verdict: Verdict,
    pub state: String,
    pub reason: String,
    pub evidence: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiKey {
    pub id: String,
    pub subscription: String,
    pub resource: String,
    /// Where the key was found. The key itself never enters a report.
    pub found_in: String,
    pub last_used: Option<Unix>,
    pub rotated_at: Option<Unix>,
    pub verdict: Verdict,
    pub note: String,
    pub evidence: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Coverage {
    Complete,
    Partial,
    Missing,
}

impl Coverage {
    #[must_use]
    pub fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Complete => l.t("Complete", "모두 확인"),
            Self::Partial => l.t("Partial", "일부만 확인"),
            Self::Missing => l.t("Not available", "확인하지 못함"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub query: String,
    pub from: Option<Unix>,
    pub to: Option<Unix>,
    /// `None`: not counted.
    pub rows: Option<u64>,
    pub coverage: Coverage,
    /// What cannot be concluded because of the gap, and how to close it.
    pub gap: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Term {
    pub term: String,
    pub meaning: String,
}

/// Open findings at the end of one report period.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryPoint {
    pub label: String,
    pub p1: u32,
    pub p2: u32,
    pub p3: u32,
    pub p4: u32,
}

impl HistoryPoint {
    #[must_use]
    pub fn values(&self) -> [u32; 4] {
        [self.p1, self.p2, self.p3, self.p4]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreviousFinding {
    pub id: String,
    pub title: String,
    pub priority: Priority,
    pub verdict: Verdict,
    pub state: FindingState,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Previous {
    pub report_id: String,
    pub period_label: String,
    pub findings: Vec<PreviousFinding>,
}

/// Something a reader expects and does not find, with the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gap {
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportBundle {
    pub meta: Meta,
    pub tenants: Vec<Tenant>,
    pub subscriptions: Vec<Subscription>,
    pub principals: Vec<Principal>,
    pub ai_keys: Vec<AiKey>,
    pub findings: Vec<Finding>,
    pub actions: Vec<Action>,
    pub incidents: Vec<Incident>,
    pub activities: Vec<Activity>,
    pub sources: Vec<Source>,
    pub glossary: Vec<Term>,
    pub history: Vec<HistoryPoint>,
    pub previous: Option<Previous>,
    /// Every file shows these.
    #[serde(default)]
    pub gaps: Vec<Gap>,
    /// Names inside sentences and commands that no table lists. `mask` replaces them too.
    #[serde(default)]
    pub hidden_names: Vec<String>,
}

impl ReportBundle {
    #[must_use]
    pub fn finding(&self, id: &str) -> Option<&Finding> {
        self.findings.iter().find(|f| f.id == id)
    }

    #[must_use]
    pub fn tenant_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.tenants
            .iter()
            .find(|t| t.id == id)
            .map_or(id, |t| t.name.as_str())
    }

    #[must_use]
    pub fn subscription_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.subscriptions
            .iter()
            .find(|t| t.id == id)
            .map_or(id, |t| t.name.as_str())
    }

    #[must_use]
    pub fn principal_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.principals
            .iter()
            .find(|t| t.id == id)
            .map_or(id, |t| t.name.as_str())
    }
}

impl Action {
    #[must_use]
    pub fn owner_label(&self, l: Locale) -> &str {
        match (self.owner.is_empty(), self.state) {
            (false, _) => &self.owner,
            (true, ActionState::Verified) => "-",
            (true, _) => l.t("To be assigned", "지정 필요"),
        }
    }

    /// Sorts actions without a date behind the others.
    #[must_use]
    pub fn due_order(&self) -> Unix {
        self.due.unwrap_or(Unix::MAX)
    }
}

impl Meta {
    #[must_use]
    pub fn local(&self, at: Unix) -> Local {
        Local::new(at + i64::from(self.utc_offset_minutes) * 60)
    }

    /// Whole days from the report date to `at`; negative when `at` has passed.
    #[must_use]
    pub fn days_until(&self, at: Unix) -> i64 {
        self.local(at).day - self.local(self.generated_at).day
    }

    #[must_use]
    pub fn period(&self) -> String {
        format!(
            "{} ~ {}",
            self.local(self.period_from).date(),
            self.local(self.period_to - 1).date()
        )
    }
}

/// A moment in the display time zone.
#[derive(Clone, Copy, Debug)]
pub struct Local {
    pub day: i64,
    pub second_of_day: i64,
    pub year: i64,
    pub month: u8,
    pub dom: u8,
}

impl Local {
    fn new(shifted: i64) -> Self {
        let day = shifted.div_euclid(86_400);
        // Howard Hinnant's civil-from-days.
        let z = day + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let dom = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
        Self {
            day,
            second_of_day: shifted.rem_euclid(86_400),
            year: yoe + era * 400 + i64::from(month <= 2),
            month,
            dom,
        }
    }

    #[must_use]
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.dom)
    }

    #[must_use]
    pub fn short_date(&self) -> String {
        format!("{:02}-{:02}", self.month, self.dom)
    }

    #[must_use]
    pub fn time(&self) -> String {
        format!(
            "{:02}:{:02}",
            self.second_of_day / 3600,
            self.second_of_day / 60 % 60
        )
    }

    #[must_use]
    pub fn minute(&self) -> String {
        format!("{} {}", self.date(), self.time())
    }

    /// Excel's day number, where 1970-01-01 is 25569.
    #[must_use]
    pub fn excel(&self) -> f64 {
        self.day as f64 + 25_569.0 + self.second_of_day as f64 / 86_400.0
    }
}
