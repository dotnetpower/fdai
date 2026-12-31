// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Makes the report from a real `fdai.breach-investigation.v1`.
//!
//! The conversion adds no fact. What the investigation does not hold stays empty, and
//! [`ReportBundle::gaps`] says what is empty and why, so that nobody reads a missing value as "none".

use std::collections::{BTreeMap, BTreeSet, HashMap};

use fdai_domain_core::subscription_security_shield::breach_investigation as core;
use fdai_domain_core::subscription_security_shield::breach_investigation::{
    labels, AccountState, ActorKind, Case, Certainty, CoverageState, InvestigationReport, Label, LinkState, Outcome,
    RemediationState, RemediationStep,
};

use crate::figures::is_open;
use crate::model::{
    Action, ActionState, Activity, AiKey, Audience, Author, Coverage, Finding, FindingState, Gap, HistoryPoint, ImpactEdge, ImpactNode,
    Incident, Locale, Meta, Previous, PreviousFinding, Principal, Priority, Question, Reach, ReportBundle, Source, Statement,
    StatementKind, Step, StepKind, Subscription, Tenant, Term, Unix, Verdict,
};

/// Boxes in one column of the impact picture.
const BOXES: usize = 5;
/// Incidents that get a page of their own.
const INCIDENTS: usize = 3;

/// What the reader chose.
#[derive(Clone, Debug)]
pub struct Options {
    pub locale: Locale,
    pub audience: Audience,
    /// Empty: the name is not known.
    pub organization: String,
    pub from: Unix,
    /// Exclusive.
    pub to: Unix,
    /// Azure IDs. Empty: every subscription.
    pub subscriptions: BTreeSet<String>,
    /// Names that the caller knows, by Azure ID.
    pub names: BTreeMap<String, String>,
    /// Names of accounts and apps that the records name by ID only, by ID in lower case; see [`nameless`].
    /// `None` when nobody looked them up.
    pub people: Option<BTreeMap<String, String>>,
    pub generated_at: Unix,
    pub utc_offset_minutes: i32,
    pub utc_offset_label: String,
}

/// Nouns for the open points. The investigation words them as questions, which reads harshly in a report.
const NOUNS: &[(&str, &str, &str)] = &[
    ("who_asked_for_a_secret", "Accounts that read secrets", "비밀 값을 조회한 계정"),
    ("who_issued_a_disk_link", "Accounts that issued disk access", "디스크 임시 접근을 발급한 계정"),
    ("who_ran_a_command", "Accounts that ran remote commands", "원격 명령을 실행한 계정"),
    ("was_a_key_replaced", "Replacement of keys", "키 교체 여부"),
    ("policy_changes_above_the_subscription", "Policy changes above the subscription", "구독 상위의 정책 변경"),
    ("roles_given_above_the_subscription", "Roles given above the subscription", "구독 상위의 역할 부여"),
    ("who_elevated_their_access", "Elevation to full management rights", "전체 관리 권한 획득"),
    ("was_the_account_taken_over", "Takeover of accounts", "계정 탈취 여부"),
    ("which_network_did_the_user_come_from", "Networks of the users", "사용자의 접속 네트워크"),
    ("who_added_an_app_secret", "Secrets added to applications", "앱에 추가된 비밀"),
    ("was_an_app_secret_replaced", "Replacement of application secrets", "앱 비밀의 교체 여부"),
    ("who_used_an_ai_key", "Use of AI keys", "AI 키의 사용"),
    ("do_calls_go_on", "Calls that continue", "계속되는 호출 여부"),
    ("was_a_storage_key_used", "Use of storage keys", "저장소 키의 사용"),
    ("who_read_a_vault_secret", "Reads of Key Vault secrets", "Key Vault 비밀의 조회"),
    ("who_reached_the_management_site", "Use of the app management site", "앱 관리 사이트 접속"),
    ("why_was_it_allowed", "Rights behind an act", "작업이 허용된 배경"),
    ("does_the_role_still_exist", "Roles that remain", "부여된 역할의 잔존 여부"),
    ("no_known_role_allows_it", "No known role allows it, so the background is not known.", "허용한 역할을 찾지 못해 허용된 배경을 알 수 없습니다."),
    ("roles_not_readable_here", "The roles at this place could not be checked, because FDAI lacks the right to read them.", "권한이 없어 이곳의 역할을 확인하지 못했습니다."),
    ("roles_read_refused", "roles that are left are not known, because FDAI lacks the right to read them", "남은 역할은 권한이 없어 확인하지 못함"),
    ("roles_not_read_now", "roles that are left are not known, because the read ran out of time or failed", "남은 역할은 시간이 모자라거나 조회가 실패해 확인하지 못함"),
    ("who_held_a_stolen_token", "The person behind a stolen token", "탈취된 토큰의 실제 사용자"),
    ("resource_read", "Seen in the current state of Azure", "Azure의 현재 상태로 확인"),
];

/// FDAI may not read the roles there, which is not the same as no role.
const ROLES_HIDDEN: &str = "roles_not_readable_here";

fn roles_hidden(c: &Case) -> bool {
    c.why_allowed.as_ref().is_some_and(|w| w.notes.iter().any(|n| n == ROLES_HIDDEN))
}

fn secs(ms: i64) -> Unix {
    ms.div_euclid(1000)
}

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// IDs that stay the same from report to report, because they come from the key and not from the order.
fn stable(letter: char, digits: usize, keys: impl IntoIterator<Item = String>) -> BTreeMap<String, String> {
    let size = 10_u64.pow(digits as u32);
    let mut taken = BTreeSet::new();
    keys.into_iter()
        .collect::<BTreeSet<String>>()
        .into_iter()
        .map(|key| {
            let mut n = hash(&key) % size;
            while !taken.insert(n) {
                n = (n + 1) % size;
            }
            (key, format!("{letter}-{n:0digits$}"))
        })
        .collect()
}

/// The part of a resource ID that people know.
fn short(resource: &str) -> &str {
    let lower = resource.to_ascii_lowercase();
    let cut = lower.find("/providers/microsoft.authorization/roleassignments/").unwrap_or(resource.len());
    resource[..cut].rsplit('/').find(|p| !p.is_empty()).unwrap_or(if resource.is_empty() { "" } else { "/" })
}

/// Whether a reference is a management group, or a right that is given on one.
fn is_management_group(resource: &str) -> bool {
    let lower = resource.to_ascii_lowercase();
    let cut = lower.find("/providers/microsoft.authorization/roleassignments/").unwrap_or(lower.len());
    lower[..cut].rsplit('/').nth(1) == Some("managementgroups")
}

fn group_of(resource: &str) -> Option<&str> {
    resource.split('/').skip_while(|p| !p.eq_ignore_ascii_case("resourcegroups")).nth(1).filter(|p| !p.is_empty())
}

fn subscription_of(resource: &str) -> Option<String> {
    let lower = resource.to_ascii_lowercase();
    lower.strip_prefix("/subscriptions/").and_then(|r| r.split('/').next()).filter(|s| !s.is_empty()).map(String::from)
}

fn verdict(v: core::Verdict) -> Verdict {
    match v {
        core::Verdict::ConfirmedBreach => Verdict::Confirmed,
        core::Verdict::Suspected => Verdict::Suspected,
        core::Verdict::NeedsReview => Verdict::NeedsReview,
        core::Verdict::Attempt => Verdict::Attempt,
        core::Verdict::Response | core::Verdict::PresumedNormal => Verdict::Normal,
    }
}

fn priority(p: core::Priority) -> Priority {
    match p {
        core::Priority::P1 => Priority::P1,
        core::Priority::P2 => Priority::P2,
        core::Priority::P3 => Priority::P3,
        core::Priority::P4 => Priority::P4,
    }
}

/// A review is over when its step is done; the others also when nothing was left to do. Calls that go
/// on keep a risk open whatever the steps say.
fn is_settled(c: &Case) -> bool {
    let goes_on = c.reasons.iter().any(|r| r.code == "calls_go_on");
    !goes_on
        && match verdict(c.verdict) {
            Verdict::Confirmed | Verdict::Suspected => matches!(c.remediation.state, RemediationState::Done | RemediationState::NotNeeded),
            Verdict::NeedsReview => c.remediation.state == RemediationState::Done,
            Verdict::Attempt | Verdict::Normal => false,
        }
}

fn is_risk(c: &Case) -> bool {
    c.verdict != core::Verdict::Response && verdict(c.verdict).is_risk()
}

/// When the last step was finished.
fn settled_at(c: &Case) -> Option<i64> {
    c.remediation.steps.iter().filter_map(|s| s.done_at_ms).max().filter(|_| is_settled(c))
}

struct Maker<'a> {
    r: &'a InvestigationReport,
    o: &'a Options,
    l: Locale,
    meta: Meta,
    /// Azure ID to ID in the report.
    subscriptions: BTreeMap<String, String>,
    /// Lowercase identity to name.
    people: BTreeMap<String, String>,
    evidence: BTreeMap<String, String>,
    sources: BTreeMap<String, String>,
    /// Lowercase resource names that resources of several resource groups share.
    twins: BTreeSet<String>,
}

/// Values of a reason that hold the ID of an account.
const ACCOUNT_VALUES: [&str; 4] = ["principal", "suspect", "by", "granted_by"];

/// Accounts and apps that the records name by ID only, with their kind, for a caller that can look
/// names up.
#[must_use]
pub fn nameless(r: &InvestigationReport) -> BTreeMap<String, ActorKind> {
    let mut all: BTreeMap<String, (bool, ActorKind)> = BTreeMap::new();
    let mut add = |id: &str, name: &str, kind: ActorKind| {
        if core::facts::is_guid(id) {
            let known = all.entry(id.to_ascii_lowercase()).or_default();
            known.0 |= !name.is_empty() && !name.eq_ignore_ascii_case(id);
            if known.1 == ActorKind::Unknown {
                known.1 = kind;
            }
        }
    };
    for a in &r.accounts {
        add(&a.id, &a.name, a.kind);
    }
    for c in &r.cases {
        add(&c.actor.id, &c.actor.name, c.actor.kind);
        c.evidence.iter().for_each(|e| add(&e.actor_id, "", ActorKind::Unknown));
        for (key, id) in c.reasons.iter().flat_map(|x| &x.values) {
            if ACCOUNT_VALUES.contains(&key.as_str()) {
                add(id, "", ActorKind::Unknown);
            }
        }
    }
    all.into_iter().filter(|(_, (named, _))| !named).map(|(id, (_, kind))| (id, kind)).collect()
}

impl Maker<'_> {
    /// The name of a resource, with its resource group when others have the same name.
    fn resource(&self, id: &str) -> String {
        if is_management_group(id) {
            return self.scope(id);
        }
        format!("{}{}", short(id), self.place(id))
    }

    /// Where a role holds, by name. The top management group has the ID of the tenant.
    fn scope(&self, path: &str) -> String {
        let last = short(path);
        if !self.r.tenant_id.is_empty() && last.eq_ignore_ascii_case(&self.r.tenant_id) {
            return self.t("top management group", "최상위 관리 그룹");
        }
        let names = self.r.subscriptions.iter().chain(&self.o.names);
        names.filter(|(id, name)| !name.is_empty() && id.eq_ignore_ascii_case(last)).map(|(_, name)| name.clone()).next().unwrap_or_else(|| {
            // A management group without a name of its own has an ID that says nothing.
            if is_management_group(path) && core::facts::is_guid(last) {
                return format!("{} {}…", self.t("management group", "관리 그룹"), &last[..8]);
            }
            last.to_string()
        })
    }

    fn place(&self, id: &str) -> String {
        match group_of(id).filter(|_| self.twins.contains(&short(id).to_ascii_lowercase())) {
            Some(group) => format!(" ({group})"),
            None => String::new(),
        }
    }

    fn t(&self, en: &'static str, ko: &'static str) -> String {
        self.l.t(en, ko).to_string()
    }

    fn pick(&self, x: &Label) -> String {
        if self.l == Locale::Ko { x.ko.clone() } else { x.en.clone() }
    }

    fn say(&self, code: &str) -> String {
        if let Some((_, en, ko)) = NOUNS.iter().find(|(c, _, _)| *c == code) {
            return self.t(en, ko);
        }
        self.r.labels.get(code).cloned().or_else(|| labels::label(code)).map_or_else(|| code.replace('_', " "), |x| self.pick(&x))
    }

    fn many(&self, codes: &[String]) -> String {
        codes.iter().map(|c| self.say(c).trim_end_matches('.').to_string()).collect::<Vec<_>>().join(", ")
    }

    fn who(&self, id: &str) -> String {
        let key = id.to_ascii_lowercase();
        let recorded = self.people.get(&key).filter(|name| !name.eq_ignore_ascii_case(id));
        recorded.or_else(|| self.o.people.as_ref()?.get(&key)).cloned().unwrap_or_else(|| id.to_string())
    }

    fn minute(&self, ms: i64) -> String {
        self.meta.local(secs(ms)).minute()
    }

    fn unrecorded(&self) -> String {
        self.t("not in the record", "기록에 없음")
    }

    /// Records of the case, or the source itself when the case names none.
    fn records<'b>(&self, ids: impl Iterator<Item = &'b String>) -> Vec<String> {
        ids.filter_map(|id| self.evidence.get(id)).cloned().collect::<BTreeSet<_>>().into_iter().collect()
    }

    fn case_records(&self, c: &Case) -> Vec<String> {
        // Records of the resource itself come first; the rest only supports the verdict.
        let own = |e: &&core::EvidencePointer| e.resource_id.eq_ignore_ascii_case(&c.resource_id);
        let mut v = self.records(c.evidence.iter().filter(own).map(|e| &e.id));
        for id in self.records(c.evidence.iter().map(|e| &e.id)) {
            if !v.contains(&id) {
                v.push(id);
            }
        }
        v.truncate(5);
        if v.is_empty() { self.source("activity_log") } else { v }
    }

    fn source(&self, code: &str) -> Vec<String> {
        self.sources.get(code).or_else(|| self.sources.values().next()).cloned().into_iter().collect()
    }

    fn reason(&self, x: &core::Reason) -> String {
        let ko = self.l == Locale::Ko;
        let mut more: Vec<String> = Vec::new();
        for (key, v) in &x.values {
            let shown = match key.as_str() {
                "address" => if ko { format!("주소 {v}") } else { format!("address {v}") },
                "count" => if ko { format!("{v}회") } else { format!("times: {v}") },
                "resources" => if ko { format!("리소스 {v}개") } else { format!("resources: {v}") },
                "days" => if ko { format!("{v}일") } else { format!("days: {v}") },
                "pairs" => if ko { format!("{v}쌍") } else { format!("pairs: {v}") },
                "role" => {
                    // An older record holds the ID of the role only.
                    let name = self.o.names.iter().find(|(id, _)| id.eq_ignore_ascii_case(v)).map_or(v, |(_, name)| name);
                    if ko { format!("역할 {name}") } else { format!("role {name}") }
                }
                "principal" => if ko { format!("받은 계정 {}", self.who(v)) } else { format!("given to {}", self.who(v)) },
                "suspect" | "by" | "granted_by" => if ko { format!("관련 계정 {}", self.who(v)) } else { format!("related account {}", self.who(v)) },
                "same_address_as_reader" if v == "true" => self.t("same network as the reader of the key", "키를 조회한 네트워크와 같음"),
                _ => continue,
            };
            if !v.is_empty() {
                more.push(shown);
            }
        }
        more.extend(x.at_ms.map(|at| self.minute(at)));
        if x.code == "registered_work" {
            more.push(self.t("registered in FDAI", "FDAI에 등록된 설정"));
        }
        let text = self.say(&x.code);
        if more.is_empty() { text } else { format!("{text} ({})", more.join(", ")) }
    }

    fn statements(&self, c: &Case) -> Vec<Statement> {
        let ko = self.l == Locale::Ko;
        let v = verdict(c.verdict);
        let mine = self.case_records(c);
        let (first, last) = (self.minute(c.first_ms), self.minute(c.last_ms));
        let span = if first == last { first } else { format!("{first} ~ {last}") };
        let say = |kind, text: String, evidence: Vec<String>| Statement { kind, text, evidence, author: Author::Rule };
        let failed = c.reasons.iter().find(|x| x.code == "ended_with_error").and_then(|x| x.values.get("count")).filter(|_| c.succeeded + c.refused == 0);
        let mut out = vec![say(
            StatementKind::Fact,
            if let Some(n) = failed {
                if ko { format!("기록에서 오류로 끝난 요청 {n}회를 확인했습니다. ({span})") } else { format!("The records show requests that ended with an error: {n}. ({span})") }
            } else if ko {
                format!("기록에서 성공 {}회, 거부 {}회를 확인했습니다. ({span})", c.succeeded, c.refused)
            } else {
                format!("The records show {} successful and {} refused acts. ({span})", c.succeeded, c.refused)
            },
            mine.clone(),
        )];
        for x in &c.reasons {
            let kind = match (v, x.certainty) {
                (Verdict::Normal, _) => StatementKind::NormalBasis,
                (_, Certainty::Fact) => StatementKind::Fact,
                (_, Certainty::Estimate) => StatementKind::Inference,
            };
            let mut e = self.records(x.evidence.iter());
            e.truncate(5);
            if e.is_empty() && v == Verdict::Normal {
                e.clone_from(&mine);
            }
            out.push(say(kind, self.reason(x), e));
        }
        if v == Verdict::Normal && c.reasons.is_empty() {
            let why = c.normal_reason.map(|n| serde_json::to_value(n).ok().and_then(|v| v.as_str().map(|s| self.say(s))).unwrap_or_default()).unwrap_or_default();
            out.push(say(StatementKind::NormalBasis, if ko { format!("평소 업무와 같은 방식입니다. {why}") } else { format!("It follows the pattern of regular work. {why}") }.trim().into(), mine.clone()));
        }
        if let Some(a) = &c.why_allowed {
            for w in &a.ways {
                let mut more = vec![if ko { format!("범위 {}", self.scope(&w.scope)) } else { format!("scope {}", self.scope(&w.scope)) }];
                if w.inherited {
                    more.push(self.t("inherited from above", "상위 범위에서 상속"));
                }
                if w.through_group {
                    more.push(self.t("through a group", "그룹을 통해 부여"));
                }
                if w.activated == Some(true) {
                    more.push(self.t("activated for a limited time", "한시적으로 활성화"));
                }
                more.extend(w.granted_at_ms.map(|at| if ko { format!("부여 {}", self.minute(at)) } else { format!("given {}", self.minute(at)) }));
                let text = if ko { format!("{} 역할이 이 작업을 허용했습니다. ({})", w.role, more.join(", ")) } else { format!("The role {} allows this act. ({})", w.role, more.join(", ")) };
                out.push(say(StatementKind::WhyAllowed, text, self.source("roles")));
            }
            let hidden = roles_hidden(c);
            for n in a.notes.iter().filter(|n| !hidden || *n != "no_known_role_allows_it") {
                let kind = if a.ways.is_empty() || n == ROLES_HIDDEN { StatementKind::Limit } else { StatementKind::WhyAllowed };
                out.push(say(kind, self.say(n), self.source("roles")));
            }
        }
        if let Some(p) = c.last_report.filter(|p| p.verdict != c.verdict) {
            out.push(say(StatementKind::Correction, if ko {
                format!("지난 보고서의 판정은 '{}'이었고 현재 판정은 '{}'입니다.", verdict(p.verdict).label(self.l), v.label(self.l))
            } else {
                format!("The last report said \"{}\"; the current verdict is \"{}\".", verdict(p.verdict).label(self.l), v.label(self.l))
            }, mine.clone()));
            let because = c.history.iter().rev().find(|h| h.field == "verdict" && !h.because.is_empty());
            out.push(say(StatementKind::Correction, because.map_or_else(
                || self.t("Records that arrived later changed the verdict.", "이후에 들어온 기록을 반영해 판정을 바꿨습니다."),
                |h| h.because.iter().map(|x| self.say(x)).collect::<Vec<_>>().join(" "),
            ), mine));
        }
        out.extend(c.unknowns.iter().map(|u| say(StatementKind::Limit, self.say(u), Vec::new())));
        out
    }

    fn action(&self, c: &Case, s: &RemediationStep, id: String) -> Action {
        let ko = self.l == Locale::Ko;
        let reported = s.entered.reported_done_at_ms;
        let state = match (s.state, reported) {
            (RemediationState::Done, _) => ActionState::Verified,
            // The present state in Azure still shows it.
            (RemediationState::Open, Some(_)) if s.basis == "resource_read" => ActionState::Contradicted,
            (_, Some(_)) => ActionState::Claimed,
            (RemediationState::Partial, None) => ActionState::InProgress,
            (RemediationState::Unknown, None) => ActionState::Unverifiable,
            _ => ActionState::Open,
        };
        let mut check_evidence = self.records(s.evidence.iter());
        check_evidence.truncate(5);
        let recorded = matches!(state, ActionState::Verified | ActionState::Contradicted);
        if recorded && check_evidence.is_empty() {
            check_evidence = self.source("activity_log");
        }
        let mut seen = vec![if s.basis.is_empty() { String::new() } else { self.say(&s.basis) }];
        seen.extend(s.done_at_ms.map(|at| self.minute(at)));
        if let Some(at) = reported {
            let by = if s.entered.reported_by.is_empty() { self.unrecorded() } else { s.entered.reported_by.clone() };
            seen.push(if ko { format!("담당자 보고 {} ({by})", self.minute(at)) } else { format!("reported {} ({by})", self.minute(at)) });
        }
        seen.retain(|x| !x.is_empty());
        let guide = |f: fn(&core::StepGuide) -> &Label| s.guide.as_ref().map(|g| self.pick(f(g))).unwrap_or_default();
        let target = if c.resource_id.is_empty() { self.who(&c.actor.id) } else { self.resource(&c.resource_id) };
        Action {
            id,
            title: if target.is_empty() { self.say(&s.code) } else { format!("{}: {target}", self.say(&s.code)) },
            target,
            command: s.guide.as_ref().map(|g| g.command.clone()).unwrap_or_default(),
            impact: guide(|g| &g.impact),
            rollback: guide(|g| &g.undo),
            owner: s.entered.owner.clone(),
            due: s.entered.due_ms.map(secs),
            check: guide(|g| &g.verify),
            state,
            checked_at: recorded.then_some(secs(self.r.generated_at_ms)),
            check_evidence,
            check_result: seen.join(", "),
        }
    }

    fn incident(&self, id: String, i: &core::Incident, cases: &[&Case], findings: &BTreeMap<String, String>, bundle: &ReportBundle) -> Option<Incident> {
        let ko = self.l == Locale::Ko;
        let mut mine: Vec<&Case> = i.case_ids.iter().filter_map(|x| cases.iter().find(|c| c.id == *x)).copied().collect();
        let top = *mine.iter().filter(|c| is_risk(c)).min_by_key(|c| (c.priority, c.verdict, c.first_ms))?;
        let finding = findings.get(&top.id)?.clone();
        mine.sort_by_key(|c| (c.first_ms, c.id.clone()));

        let mut acts: Vec<Step> = Vec::new();
        let mut answers: Vec<Step> = Vec::new();
        for c in &mine {
            let mut detail = vec![if c.actor.is_known() { self.who(&c.actor.id) } else { self.unrecorded() }];
            detail.extend(c.source_ips.first().cloned());
            let step = Step {
                at: secs(c.first_ms), kind: StepKind::Attack, title: self.title(c), detail: detail.join(" · "), evidence: self.case_records(c).into_iter().take(2).collect(),
            };
            if c.verdict == core::Verdict::Response { answers.push(Step { kind: StepKind::Response, ..step }) } else { acts.push(step) }
            for s in c.remediation.steps.iter().filter(|s| s.state == RemediationState::Done) {
                let Some(at) = s.done_at_ms else { continue };
                let mut evidence = self.records(s.evidence.iter());
                evidence.truncate(2);
                answers.push(Step { at: secs(at), kind: StepKind::Response, title: self.say(&s.code), detail: short(&c.resource_id).to_string(), evidence });
            }
        }
        let first = acts.first().or(answers.first())?.clone();
        let hidden = acts.len().saturating_sub(5) + answers.len().saturating_sub(3);
        acts.truncate(5);
        answers.truncate(3);
        acts.extend(answers);
        acts.sort_by_key(|s| s.at);

        // Columns follow the lines from where they begin.
        let mut column: BTreeMap<&str, u8> = BTreeMap::new();
        let ends: BTreeSet<&str> = i.links.iter().map(|x| x.to.as_str()).collect();
        for x in i.links.iter().filter(|x| !ends.contains(x.from.as_str())) {
            column.insert(&x.from, 0);
        }
        if column.is_empty() {
            column.extend(i.links.first().map(|x| (x.from.as_str(), 0)));
        }
        for _ in 0..3 {
            for x in &i.links {
                if let Some(c) = column.get(x.from.as_str()).copied() {
                    column.entry(&x.to).or_insert(c.saturating_add(1).min(3));
                }
            }
        }
        let rank = |s: LinkState| match s { LinkState::Used => 0, LinkState::Reachable => 1, LinkState::Unknown => 2, LinkState::Blocked => 3 };
        let mut found: Vec<(u8, u8, ImpactNode)> = Vec::new();
        for (key, col) in &column {
            let into: Vec<_> = i.links.iter().filter(|x| x.to == *key).collect();
            let best = into.iter().map(|x| rank(x.state)).min().unwrap_or(0);
            let (kind, name) = key.split_once(':').unwrap_or(("", key));
            let (label, what) = match kind {
                "identity" => (self.who(name), self.t("Account or app", "계정 또는 앱")),
                "address" => (name.to_string(), self.t("Address", "주소")),
                _ => (short(name).to_string(), self.t("Resource", "리소스")),
            };
            let via: BTreeSet<String> = into.iter().map(|x| self.say(&x.via)).collect();
            let of: BTreeSet<&str> = i.links.iter().filter(|x| x.to == *key || x.from == *key).map(|x| x.case_id.as_str()).collect();
            let mut evidence: Vec<String> = mine.iter().filter(|c| of.contains(c.id.as_str())).flat_map(|c| self.case_records(c)).collect::<BTreeSet<_>>().into_iter().collect();
            evidence.truncate(3);
            found.push((*col, best, ImpactNode {
                id: (*key).to_string(), column: *col,
                label: if label.is_empty() { self.unrecorded() } else { label },
                detail: if via.is_empty() { what } else { via.into_iter().collect::<Vec<_>>().join(", ") },
                reach: match best { 0 => Reach::Used, 1 => Reach::Reachable, 2 => Reach::Unknown, _ => Reach::Blocked },
                evidence,
            }));
        }
        found.sort_by(|a, z| (a.0, a.1, &a.2.id).cmp(&(z.0, z.1, &z.2.id)));
        let count = |r: Reach| found.iter().filter(|(c, _, n)| *c > 0 && n.reach == r).count();
        let (used, reachable, unknown) = (count(Reach::Used), count(Reach::Reachable), count(Reach::Unknown));
        let all = found.len();
        let mut nodes: Vec<ImpactNode> = Vec::new();
        for (c, _, n) in found {
            if nodes.iter().filter(|x| x.column == c).count() < BOXES {
                nodes.push(n);
            }
        }
        let left_out = all - nodes.len();
        let drawn: BTreeSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
        let mut edges: Vec<ImpactEdge> = Vec::new();
        for x in i.links.iter().filter(|x| drawn.contains(x.from.as_str()) && drawn.contains(x.to.as_str()) && x.from != x.to) {
            if !edges.iter().any(|e| e.from == x.from && e.to == x.to) {
                edges.push(ImpactEdge { from: x.from.clone(), to: x.to.clone(), label: self.say(&x.via) });
            }
        }

        let steps: Vec<&Action> = bundle.findings.iter().filter(|f| mine.iter().any(|c| findings.get(&c.id) == Some(&f.id)))
            .flat_map(|f| &f.actions).filter_map(|a| bundle.actions.iter().find(|x| x.id == *a)).collect();
        let done = steps.iter().filter(|a| a.state == ActionState::Verified).count();
        let unknowns: BTreeSet<String> = mine.iter().filter(|c| c.verdict != core::Verdict::Response).flat_map(|c| &c.unknowns).map(|u| self.say(u)).collect();
        let none = self.t("None on record.", "기록에서 확인된 한계는 없습니다.");
        let mut limits: Vec<String> = Vec::new();
        if unknown > 0 {
            limits.push(if ko { format!("{unknown}곳은 기록이 없어 사용 여부를 알 수 없습니다.") } else { format!("Records are missing for {unknown} places.") });
        }
        if left_out + hidden > 0 {
            limits.push(if ko { format!("그림과 시간 순서에는 먼저 볼 항목만 담았고, {}개는 활동 기록에 있습니다.", left_out + hidden) } else { format!("The picture and the timeline show the main items; {} more are in the activity records.", left_out + hidden) });
        }
        let questions = vec![
            Question {
                question: self.t("How it began", "시작 경위"),
                fact: if ko { format!("가장 이른 기록은 {}의 '{}'입니다.", self.meta.local(first.at).minute(), first.title) } else { format!("The earliest record is \"{}\" at {}.", first.title, self.meta.local(first.at).minute()) },
                judgement: if ko { format!("판정은 '{}'입니다. {}", verdict(i.verdict).label(self.l), top.priority_because.iter().map(|x| self.say(x)).collect::<Vec<_>>().join(" ")) }
                    else { format!("The verdict is \"{}\". {}", verdict(i.verdict).label(self.l), top.priority_because.iter().map(|x| self.say(x)).collect::<Vec<_>>().join(" ")) },
                limit: if unknowns.is_empty() { none.clone() } else { unknowns.into_iter().take(4).collect::<Vec<_>>().join(" ") },
                evidence: first.evidence.clone(),
            },
            Question {
                question: self.t("Scope of impact", "영향 범위"),
                fact: if ko { format!("사용이 확인된 곳은 {used}곳, 접근할 수 있었던 곳은 {reachable}곳입니다.") } else { format!("Use is on record for {used} places; {reachable} more could be reached.") },
                judgement: if reachable > 0 { self.t("The places that could be reached are worth checking too.", "접근할 수 있었던 곳도 함께 점검하기를 권장합니다.") }
                    else { self.t("No further place is known to be within reach.", "추가로 접근할 수 있었던 곳은 확인되지 않았습니다.") },
                limit: if limits.is_empty() { none } else { limits.join(" ") },
                evidence: self.case_records(top).into_iter().take(3).collect(),
            },
            Question {
                question: self.t("State now", "현재 상태"),
                fact: if ko { format!("조치 {}건 가운데 {done}건은 완료를 기록으로 확인했습니다.", steps.len()) } else { format!("Records show {done} of {} actions as done.", steps.len()) },
                judgement: if done < steps.len() { self.t("The same way may stay open until the remaining actions are done.", "남은 조치가 끝날 때까지 같은 경로를 이용할 수 있습니다.") }
                    else { self.t("No further action is recorded as needed.", "추가로 필요한 조치는 기록에 없습니다.") },
                limit: self.t("Actions without a record do not count as done.", "기록이 없는 조치는 완료로 세지 않았습니다."),
                evidence: Vec::new(),
            },
        ];
        let others = mine.iter().filter(|c| c.id != top.id && findings.contains_key(&c.id)).count();
        let title = match (others, ko) {
            (0, _) => self.title(top),
            (n, true) => format!("{} 외 {n}건", self.title(top)),
            (n, false) => format!("{} and {n} more", self.title(top)),
        };
        Some(Incident { id, finding, title, questions, steps: acts, nodes, edges })
    }

    fn title(&self, c: &Case) -> String {
        let title = c.title.as_ref().map_or_else(|| serde_json::to_value(c.topic).ok().and_then(|v| v.as_str().map(|x| self.say(x))).unwrap_or_default(), |x| self.pick(x));
        self.named(c, title) + &self.place(&c.resource_id)
    }

    /// Core writes the ID of a management group into its sentences. The reader gets the name.
    fn named(&self, c: &Case, text: String) -> String {
        if is_management_group(&c.resource_id) { text.replace(short(&c.resource_id), &self.scope(&c.resource_id)) } else { text }
    }

    fn source_row(&self, id: String, s: &core::SourceCoverage, chosen: &BTreeSet<String>) -> Source {
        let ko = self.l == Locale::Ko;
        let subscription = |scope: &str| self.r.subscriptions.contains_key(scope) || self.subscriptions.contains_key(&scope.to_ascii_lowercase());
        let reads: Vec<_> = s.collections.iter()
            .filter(|c| chosen.is_empty() || !subscription(&c.scope) || chosen.contains(&c.scope.to_ascii_lowercase())).collect();
        let named = |scope: &str| self.r.subscriptions.get(scope).filter(|n| !n.is_empty()).cloned()
            .or_else(|| self.o.names.iter().find(|(k, _)| k.eq_ignore_ascii_case(scope)).map(|(_, v)| v.clone()))
            .unwrap_or_else(|| scope.to_string());
        let list = |v: BTreeSet<String>| {
            let n = v.len();
            let mut shown = v.into_iter().take(5).collect::<Vec<_>>().join(", ");
            if n > 5 {
                shown.push_str(&if ko { format!(" 외 {}개", n - 5) } else { format!(" and {} more", n - 5) });
            }
            shown
        };
        let scopes: BTreeSet<String> = reads.iter().map(|c| if c.scope.is_empty() { self.t("all monitored", "모니터링 중인 전체") } else { named(&c.scope) }).collect();
        let queries: BTreeSet<&str> = reads.iter().map(|c| c.query.as_str()).filter(|q| !q.is_empty()).collect();
        let from = reads.iter().map(|c| c.from_ms).filter(|v| *v > 0).min().map(secs);
        // A log that is connected since yesterday says nothing about the weeks before.
        let late = reads.iter().map(|c| secs(c.from_ms)).max().filter(|at| *at > self.o.from + 86_400);
        // Core renews the state less often than the list of what it read, so the list is the newer word.
        let state = match s.state {
            CoverageState::NotConnected | CoverageState::Unknown if reads.iter().any(|c| c.complete) => {
                if reads.iter().all(|c| c.complete) { CoverageState::Observed } else { CoverageState::Partial }
            }
            told => told,
        };
        let is_older = state != s.state;
        // Roles are read as they are now. Every other source is a log, and needs a period.
        let no_range = reads.is_empty() && s.source != "roles";
        let coverage = match state {
            CoverageState::Observed if late.is_none() && !no_range => Coverage::Complete,
            CoverageState::Observed | CoverageState::Partial => Coverage::Partial,
            CoverageState::NotConnected | CoverageState::Unknown => Coverage::Missing,
        };
        let mut gap = Vec::new();
        if coverage != Coverage::Complete {
            if state == CoverageState::Unknown {
                gap.push(self.t("Not read yet.", "아직 읽지 않았습니다."));
            }
            let mut why: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
            for c in reads.iter().filter(|c| !c.complete && !c.why_not.is_empty()) {
                why.entry(&c.why_not).or_default().insert(if c.scope.is_empty() { String::new() } else { named(&c.scope) });
            }
            if state == CoverageState::NotConnected && why.is_empty() {
                gap.push(self.t("Not connected.", "연결되어 있지 않습니다."));
            }
            if no_range && state == CoverageState::Observed {
                gap.push(self.t("The investigation does not say from when on this log was read.", "언제부터 읽었는지 조사 자료에 없습니다."));
            }
            if let (Some(at), true) = (late, coverage == Coverage::Partial) {
                let at = self.minute(at * 1000);
                gap.push(if ko { format!("{at} 이전 기록은 읽지 않았습니다.") } else { format!("Records before {at} were not read.") });
            }
            for (code, places) in why {
                let places: BTreeSet<String> = places.into_iter().filter(|p| !p.is_empty()).collect();
                gap.push(if places.is_empty() { self.say(code) } else { format!("{} ({}).", self.say(code).trim_end_matches('.'), list(places)) });
            }
            if !is_older && !s.open_questions.is_empty() {
                gap.push(format!("{}: {}.", self.t("Not covered", "확인이 제한된 내용"), self.many(&s.open_questions)));
            }
            if !is_older && !s.enable.is_empty() {
                gap.push(format!("{}: {}.", self.t("To complete it", "보완 방법"), self.many(&s.enable)));
            }
        }
        let rows: Vec<u64> = reads.iter().filter_map(|c| counted(c.rows)).filter(|n| *n > 0).collect();
        Source {
            id,
            name: self.say(&s.source),
            scope: list(scopes),
            query: queries.into_iter().take(3).collect::<Vec<_>>().join("\n"),
            from,
            to: reads.iter().map(|c| c.to_ms).filter(|v| *v > 0).max().map(secs),
            rows: (!rows.is_empty()).then(|| rows.iter().sum()),
            coverage,
            gap: gap.join(" "),
        }
    }

    fn account(&self, a: Option<&AccountState>) -> String {
        let ko = self.l == Locale::Ko;
        let Some(a) = a else { return self.t("not checked", "확인하지 않음") };
        let mut v = Vec::new();
        match a.enabled {
            Some(true) => v.push(self.t("enabled", "사용 중")),
            Some(false) => v.push(self.t("disabled", "사용 중지됨")),
            None => {}
        }
        v.extend(a.sessions_revoked_at_ms.map(|at| if ko { format!("{} 이전 로그인 만료", self.minute(at)) } else { format!("sign-ins before {} expired", self.minute(at)) }));
        v.extend(a.roles_left.map(|n| if ko { format!("남은 역할 {n}개") } else { format!("roles left: {n}") }));
        if !a.not_known_because.is_empty() {
            v.push(self.many(&a.not_known_because));
        }
        if v.is_empty() { self.t("not known", "알 수 없음") } else { v.join(", ") }
    }
}

/// The number of rows is optional in newer reports.
fn counted(rows: impl Into<Option<u64>>) -> Option<u64> {
    rows.into()
}

fn kind_of(l: Locale, k: ActorKind) -> String {
    match k {
        ActorKind::User => l.t("User", "사용자"),
        ActorKind::Application => l.t("App or identity", "앱 또는 관리 ID"),
        ActorKind::AzureService => l.t("Azure service", "Azure 서비스"),
        ActorKind::Unknown => l.t("Not known", "알 수 없음"),
    }
    .to_string()
}

/// Cases that belong to the choice of the reader, and how many had no subscription on record.
fn chosen<'a>(r: &'a InvestigationReport, o: &Options) -> (Vec<&'a Case>, usize) {
    let wanted: BTreeSet<String> = o.subscriptions.iter().map(|s| s.to_ascii_lowercase()).collect();
    let inside = |ms: i64| secs(ms) >= o.from && secs(ms) < o.to;
    let in_time: Vec<&Case> = r.cases.iter()
        .filter(|c| secs(c.first_ms) < o.to)
        .filter(|c| secs(c.last_ms) >= o.from || (is_risk(c) && !is_settled(c)) || settled_at(c).is_some_and(inside))
        .collect();
    if wanted.is_empty() {
        return (in_time, 0);
    }
    let has = |c: &Case| wanted.contains(&c.subscription_id.to_ascii_lowercase());
    // Sign-ins and app secrets belong to no subscription; they follow the event they are part of.
    let events: BTreeSet<&str> = in_time.iter().filter(|c| has(c) && !c.incident_id.is_empty()).map(|c| c.incident_id.as_str()).collect();
    let (kept, rest): (Vec<&Case>, Vec<&Case>) = in_time.into_iter()
        .partition(|c| has(c) || (c.subscription_id.is_empty() && events.contains(c.incident_id.as_str())));
    let homeless = rest.iter().filter(|c| c.subscription_id.is_empty() && is_risk(c)).count();
    (kept, homeless)
}

/// The ID of each action by its case and step.
fn action_ids(cases: &[&Case]) -> BTreeMap<String, String> {
    stable('A', 5, cases.iter().filter(|c| is_risk(c)).flat_map(|c| {
        c.remediation.steps.iter().filter(|s| s.state != RemediationState::NotNeeded).map(move |s| format!("{}|{}", c.id, s.code))
    }))
}

/// What people entered for an action, and what the investigation calls that action.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Entered {
    pub case_id: String,
    pub step: String,
    pub owner: String,
    pub due_ms: Option<i64>,
    pub reported_done: bool,
    /// A record proves that it is done, so nothing is left to enter.
    pub proven: bool,
}

/// The entry of each action of the report, by the ID that the report shows.
#[must_use]
pub fn entered(r: &InvestigationReport, o: &Options) -> BTreeMap<String, Entered> {
    let (cases, _) = chosen(r, o);
    let ids = action_ids(&cases);
    cases.iter().flat_map(|c| c.remediation.steps.iter().map(move |s| (c, s))).filter_map(|(c, s)| {
        Some((ids.get(&format!("{}|{}", c.id, s.code))?.clone(), Entered {
            case_id: c.id.clone(), step: s.code.clone(), owner: s.entered.owner.clone(), due_ms: s.entered.due_ms,
            reported_done: s.entered.reported_done_at_ms.is_some(), proven: s.done_at_ms.is_some(),
        }))
    }).collect()
}

/// Makes the facts of the report from the investigation.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn bundle(r: &InvestigationReport, o: &Options) -> ReportBundle {
    let l = o.locale;
    let ko = l == Locale::Ko;
    let (cases, homeless) = chosen(r, o);
    let wanted: BTreeSet<String> = o.subscriptions.iter().map(|s| s.to_ascii_lowercase()).collect();

    // Names first, because every sentence uses them.
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for (id, name) in r.subscriptions.iter().chain(&o.names) {
        let known = names.entry(id.to_ascii_lowercase()).or_default();
        if known.is_empty() {
            known.clone_from(name);
        }
    }
    for c in &cases {
        for id in [Some(c.subscription_id.to_ascii_lowercase()), subscription_of(&c.resource_id)].into_iter().flatten().filter(|s| !s.is_empty()) {
            names.entry(id).or_default();
        }
    }
    names.retain(|id, _| wanted.is_empty() || wanted.contains(id) || cases.iter().any(|c| c.subscription_id.eq_ignore_ascii_case(id)));
    let mut sorted: Vec<(&String, &String)> = names.iter().collect();
    sorted.sort_by_key(|(id, name)| (name.is_empty(), name.to_lowercase(), (*id).clone()));
    let unnamed = sorted.iter().filter(|(_, n)| n.is_empty()).count();
    let subscriptions: Vec<Subscription> = sorted.iter().enumerate().map(|(i, (id, name))| Subscription {
        id: format!("S-{:02}", i + 1), tenant: "T-01".into(), name: if name.is_empty() { (*id).clone() } else { (*name).clone() },
        azure_id: (*id).clone(), purpose: String::new(), resources: None,
    }).collect();

    let mut people: BTreeMap<String, String> = BTreeMap::new();
    let mut kinds: HashMap<String, ActorKind> = HashMap::new();
    let actors = cases.iter().filter(|c| c.actor.is_known()).map(|c| (&c.actor.id, &c.actor.name, c.actor.kind));
    for (id, name, kind) in r.accounts.iter().map(|a| (&a.id, &a.name, a.kind)).chain(actors) {
        let key = id.to_ascii_lowercase();
        let known = people.entry(key.clone()).or_default();
        // A name says more than an object ID.
        if known.is_empty() || (known.eq_ignore_ascii_case(id) && !name.is_empty()) {
            *known = if name.is_empty() { id.clone() } else { name.clone() };
        }
        let k = kinds.entry(key).or_default();
        if *k == ActorKind::Unknown {
            *k = kind;
        }
    }

    let mut pointers: BTreeMap<&str, (&core::EvidencePointer, &Case)> = BTreeMap::new();
    for c in &cases {
        for e in c.evidence.iter().filter(|e| !e.id.is_empty()) {
            // The gravest case comes first, and an older pointer can hold fewer acts.
            let known = pointers.entry(&e.id).or_insert((e, c));
            if e.count > known.0.count {
                known.0 = e;
            }
        }
    }
    let evidence = stable('E', 6, pointers.keys().map(|k| (*k).to_string()));
    let mut sources: BTreeMap<String, String> = r.coverage.iter().enumerate().map(|(i, s)| (s.source.clone(), format!("Q-{:02}", i + 1))).collect();
    let without_sources = sources.is_empty();
    if without_sources {
        sources.insert("activity_log".into(), "Q-01".into());
    }
    let meta = Meta {
        report_id: String::new(),
        title: l.t("Cloud operations and security report", "클라우드 운영·보안 보고서").into(),
        organization: if o.organization.trim().is_empty() { l.t("FDAI installation", "FDAI 설치 환경").into() } else { o.organization.trim().into() },
        locale: l, audience: o.audience, period_from: o.from, period_to: o.to, generated_at: o.generated_at,
        utc_offset_minutes: o.utc_offset_minutes, utc_offset_label: o.utc_offset_label.clone(), sample: false, masked: false,
    };
    let now = meta.local(o.generated_at);
    let mut groups: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for id in cases.iter().flat_map(|c| c.evidence.iter().map(|e| &e.resource_id).chain([&c.resource_id])) {
        if let Some(group) = group_of(id) {
            groups.entry(short(id).to_ascii_lowercase()).or_default().insert(group.to_ascii_lowercase());
        }
    }
    let twins = groups.into_iter().filter(|(_, g)| g.len() > 1).map(|(name, _)| name).collect();
    let mut m = Maker {
        r, o, l, meta, people, evidence, sources, twins,
        subscriptions: subscriptions.iter().map(|s| (s.azure_id.clone(), s.id.clone())).collect(),
    };
    m.meta.report_id = format!("RPT-{}-{:02}{:02}", now.date(), now.second_of_day / 3600, now.second_of_day / 60 % 60);

    let mut b = ReportBundle {
        meta: m.meta.clone(),
        tenants: vec![Tenant { id: "T-01".into(), name: if r.tenant_id.is_empty() || !o.organization.trim().is_empty() { m.meta.organization.clone() } else { r.tenant_id.clone() } }],
        subscriptions, principals: Vec::new(), ai_keys: Vec::new(), findings: Vec::new(), actions: Vec::new(), incidents: Vec::new(),
        activities: Vec::new(), sources: Vec::new(), glossary: Vec::new(), history: Vec::new(), previous: None, gaps: Vec::new(), hidden_names: Vec::new(),
    };

    // Findings and their actions. A countermeasure is no finding; it shows up as an answer.
    let findings = stable('F', 5, cases.iter().filter(|c| c.verdict != core::Verdict::Response).map(|c| c.id.clone()));
    let steps = action_ids(&cases);
    for c in &cases {
        let Some(id) = findings.get(&c.id) else { continue };
        let mut actions = Vec::new();
        if is_risk(c) {
            for s in &c.remediation.steps {
                let Some(a) = steps.get(&format!("{}|{}", c.id, s.code)).filter(|_| s.state != RemediationState::NotNeeded) else { continue };
                if !actions.contains(a) {
                    actions.push(a.clone());
                    b.actions.push(m.action(c, s, a.clone()));
                }
            }
        }
        b.findings.push(Finding {
            id: id.clone(), priority: priority(c.priority), verdict: verdict(c.verdict),
            state: if is_settled(c) { FindingState::Resolved } else { FindingState::Open },
            title: m.title(c), plain: m.named(c, c.summary.as_ref().map(|x| m.pick(x)).unwrap_or_default()), tenant: "T-01".into(),
            first_seen: secs(c.first_ms), last_seen: secs(c.last_ms), statements: m.statements(c), actions,
        });
    }

    let mut rows: Vec<(&core::EvidencePointer, &Case)> = pointers.values().copied().collect();
    rows.sort_by_key(|(e, _)| (e.first_ms, e.id.clone()));
    let mut owners: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
    for c in &cases {
        for id in c.evidence.iter().map(|e| e.id.as_str()).collect::<BTreeSet<_>>() {
            owners.entry(id).or_default().push(&c.id);
        }
    }
    b.activities = rows.iter().map(|(e, c)| {
        let subscription = subscription_of(&e.resource_id).unwrap_or_else(|| c.subscription_id.to_ascii_lowercase());
        let who = if e.actor_id.is_empty() { String::new() } else { m.who(&e.actor_id) };
        Activity {
            id: m.evidence.get(&e.id).cloned().unwrap_or_default(), at: secs(e.first_ms), last: secs(e.last_ms), count: e.count, tenant: "T-01".into(),
            subscription: m.subscriptions.get(&subscription).cloned().unwrap_or_else(|| if subscription.is_empty() { l.t("none", "해당 없음").into() } else { subscription }),
            principal: if who.is_empty() { m.unrecorded() } else { who },
            operation: match e.operation.as_str() {
                "request_with_key" => l.t("Request with a key", "키를 사용한 요청").into(),
                "request_with_identity" => l.t("Request with an Entra identity", "Entra 계정을 사용한 요청").into(),
                x => x.to_string(),
            },
            target: m.resource(&e.resource_id),
            result: match e.outcome {
                Outcome::Succeeded => l.t("Succeeded", "성공"),
                Outcome::Refused => l.t("Refused", "거부"),
                Outcome::Failed => l.t("Failed", "오류"),
                Outcome::Unconfirmed => l.t("No result on record", "결과 기록 없음"),
            }.into(),
            source_ip: e.addresses.join(", "),
            source: m.sources.get(&e.source).cloned().unwrap_or_else(|| m.say(&e.source)),
            findings: owners.get(e.id.as_str()).into_iter().flatten().filter_map(|c| findings.get(*c)).cloned().collect(),
        }
    }).collect();

    // Accounts that the findings name.
    let mut order: Vec<&String> = m.people.keys().filter(|id| cases.iter().any(|c| c.actor.id.eq_ignore_ascii_case(id))).collect();
    order.sort_by_key(|id| (cases.iter().filter(|c| c.actor.id.eq_ignore_ascii_case(id)).map(|c| c.verdict).min(), (*id).clone()));
    b.principals = order.iter().enumerate().map(|(i, id)| {
        let mine: Vec<&&Case> = cases.iter().filter(|c| c.actor.id.eq_ignore_ascii_case(id)).collect();
        let top = mine.iter().min_by_key(|c| (!is_risk(c), c.verdict, c.priority));
        let roles: BTreeSet<String> = mine.iter().filter_map(|c| c.why_allowed.as_ref()).flat_map(|w| &w.ways).map(|w| format!("{} ({})", w.role, m.scope(&w.scope))).collect();
        Principal {
            id: format!("I-{:02}", i + 1), tenant: "T-01".into(), name: m.who(id), kind: kind_of(l, kinds.get(*id).copied().unwrap_or_default()),
            roles: if roles.is_empty() && mine.iter().any(|c| roles_hidden(c)) { l.t("not checked: no right to read roles", "권한이 없어 확인하지 못함").into() }
                else if roles.is_empty() { l.t("not known", "알 수 없음").into() } else { roles.into_iter().collect::<Vec<_>>().join(", ") },
            verdict: top.map_or(Verdict::Normal, |c| verdict(c.verdict)),
            state: m.account(r.accounts.iter().find(|a| a.id.eq_ignore_ascii_case(id))),
            reason: top.map(|c| m.title(c)).unwrap_or_default(),
            evidence: top.map(|c| m.case_records(c).into_iter().take(3).collect()).unwrap_or_default(),
        }
    }).collect();

    let reads = |k: &core::KeyState| cases.iter().filter(|c| c.resource_id.eq_ignore_ascii_case(&k.resource_id) && c.succeeded > 0).min_by_key(|c| c.verdict).copied();
    b.ai_keys = r.keys.iter().filter_map(|k| reads(k).map(|c| (k, c))).enumerate().map(|(i, (k, c))| {
        let mut note: Vec<String> = k.keys.iter().map(|x| format!("{}: {}", m.say(&x.code), serde_json::to_value(x.state).ok().and_then(|v| v.as_str().map(|s| m.say(s))).unwrap_or_default())).collect();
        if !k.use_is_visible {
            note.push(l.t("No connected record shows its use.", "사용 기록이 연결되지 않아 사용 여부를 알 수 없습니다.").into());
        } else if k.last_used_ms.is_none() {
            note.push(l.t("No use on record.", "사용 기록이 없습니다.").into());
        }
        let replaced = k.keys.iter().all(|x| x.replaced_at_ms.is_some()).then(|| k.keys.iter().filter_map(|x| x.replaced_at_ms).max()).flatten();
        AiKey {
            id: format!("K-{:02}", i + 1),
            subscription: subscription_of(&k.resource_id).and_then(|s| m.subscriptions.get(&s).cloned()).unwrap_or_default(),
            resource: m.resource(&k.resource_id),
            found_in: if ko { format!("마지막 조회 {}", m.minute(k.last_read_ms)) } else { format!("last read {}", m.minute(k.last_read_ms)) },
            last_used: k.last_used_ms.map(secs), rotated_at: replaced.map(secs), verdict: verdict(c.verdict), note: note.join(", "), evidence: m.case_records(c).into_iter().take(3).collect(),
        }
    }).collect();

    b.sources = r.coverage.iter().enumerate().map(|(i, s)| m.source_row(format!("Q-{:02}", i + 1), s, &wanted)).collect();
    if without_sources {
        b.sources.push(Source {
            id: "Q-01".into(), name: m.say("activity_log"), scope: String::new(), query: String::new(), from: None, to: None, rows: None, coverage: Coverage::Missing,
            gap: l.t("The investigation did not say which records it read.", "조사 결과에 읽은 자료의 범위가 없습니다.").into(),
        });
    }

    let shown: Vec<&core::Incident> = r.incidents.iter()
        .filter(|i| matches!(i.verdict, core::Verdict::ConfirmedBreach | core::Verdict::Suspected))
        .filter(|i| i.case_ids.iter().any(|x| cases.iter().any(|c| c.id == *x && is_risk(c) && !is_settled(c)))).collect();
    let more_incidents = shown.len().saturating_sub(INCIDENTS);
    b.incidents = shown.into_iter().take(INCIDENTS).enumerate().filter_map(|(n, i)| m.incident(format!("U-{:02}", n + 1), i, &cases, &findings, &b)).collect();

    // The last report, as the investigation remembers it.
    let earlier: Vec<(&Case, core::Reported)> = cases.iter().filter_map(|c| c.last_report.map(|p| (*c, p))).filter(|(c, _)| c.verdict != core::Verdict::Response).collect();
    let values = |list: &[(Priority, bool)]| Priority::ALL.map(|p| list.iter().filter(|(x, open)| *open && *x == p).count() as u32);
    let point = |label: String, v: [u32; 4]| HistoryPoint { label, p1: v[0], p2: v[1], p3: v[2], p4: v[3] };
    if let Some(at) = earlier.iter().map(|(_, p)| p.at_ms).max() {
        let list: Vec<PreviousFinding> = earlier.iter().filter_map(|(c, p)| {
            let was_settled = settled_at(c).is_some_and(|x| x <= p.at_ms);
            findings.get(&c.id).map(|id| PreviousFinding {
                id: id.clone(), title: m.title(c), priority: priority(p.priority), verdict: verdict(p.verdict),
                state: if was_settled { FindingState::Resolved } else { FindingState::Open },
            })
        }).collect();
        let label = m.meta.local(secs(at)).date();
        let then: Vec<_> = list.iter().map(|p| (p.priority, p.verdict.is_risk() && p.state == FindingState::Open)).collect();
        b.history.push(point(label.clone(), values(&then)));
        b.previous = Some(Previous { report_id: label.clone(), period_label: label, findings: list });
    }
    let open: Vec<_> = b.findings.iter().map(|f| (f.priority, is_open(f))).collect();
    b.history.push(point(now.date(), values(&open)));

    b.gaps = gaps(&m, &b, homeless, unnamed, more_incidents);
    let term = |en: &'static str, ko: &'static str, men: &'static str, mko: &'static str| Term { term: l.t(en, ko).into(), meaning: l.t(men, mko).into() };
    b.glossary = vec![
        term("Confirmed", "확정", "Records prove it.", "기록으로 증명된 판정입니다."),
        term("Suspected", "의심", "The circumstances point to it, but no record proves it.", "정황은 있으나 증명하는 기록이 없는 판정입니다."),
        term("Needs review", "확인 필요", "The records alone cannot decide it.", "기록만으로는 판단할 수 없는 항목입니다."),
        term("Presumed normal", "정상 추정", "It looks like regular work. The reason is given with it.", "평소 업무로 보이는 항목이며 이유를 함께 적었습니다."),
        term("App secret", "앱 비밀 값", "A password that a program uses to sign in.", "프로그램이 로그인할 때 쓰는 비밀번호입니다."),
        term("Role", "역할", "What an account may do, and where.", "계정이 어디에서 무엇을 할 수 있는지 정한 권한입니다."),
    ];
    b.hidden_names = hidden_names(&m, &cases, &b);
    b
}

/// Names inside sentences and commands that no table lists.
fn hidden_names(m: &Maker<'_>, cases: &[&Case], b: &ReportBundle) -> Vec<String> {
    let mut v: BTreeSet<String> = BTreeSet::new();
    let mut resource = |id: &str| {
        v.insert(short(id).to_string());
        let mut parts = id.split('/').skip_while(|p| !p.eq_ignore_ascii_case("providers")).skip(2);
        // `type/name` pairs after the provider.
        while let (Some(_), Some(name)) = (parts.next(), parts.next()) {
            v.insert(name.to_string());
        }
        v.extend(group_of(id).map(String::from));
    };
    for c in cases {
        resource(&c.resource_id);
        c.evidence.iter().for_each(|e| resource(&e.resource_id));
        c.why_allowed.iter().flat_map(|w| &w.ways).for_each(|w| resource(&w.scope));
    }
    m.r.incidents.iter().flat_map(|i| &i.links).flat_map(|x| [&x.from, &x.to]).filter_map(|x| x.strip_prefix("resource:")).for_each(&mut resource);
    v.extend(m.people.iter().flat_map(|(id, name)| [id.clone(), name.clone()]));
    v.extend(cases.iter().flat_map(|c| &c.remediation.steps).map(|s| s.entered.reported_by.clone()));
    v.extend(m.r.coverage.iter().flat_map(|s| &s.collections).map(|c| c.scope.clone()).filter(|s| s != "tenant"));
    v.extend(m.r.subscriptions.values().chain(m.o.names.values()).cloned());
    let service = |x: &str| ["microsoft.", "azure "].iter().any(|p| x.to_ascii_lowercase().starts_with(p));
    v.into_iter().filter(|x| x.chars().count() >= 2 && !service(x)).filter(|x| !b.subscriptions.iter().any(|s| s.name == *x)).collect()
}

/// What stays empty, and why.
fn gaps(m: &Maker<'_>, b: &ReportBundle, homeless: usize, unnamed: usize, more_incidents: usize) -> Vec<Gap> {
    let ko = m.l == Locale::Ko;
    let mut out: Vec<Gap> = Vec::new();
    let mut add = |name: String, reason: String| out.push(Gap { name, reason });
    let judged = m.r.generated_at_ms > 0;
    if !judged {
        add(m.t("Result of the investigation", "조사 결과"), m.t(
            "FDAI has not finished its first investigation. An empty list does not mean that nothing happened.",
            "첫 조사가 아직 끝나지 않았습니다. 목록이 비어 있어도 문제가 없다는 뜻은 아닙니다."));
    } else if m.r.incomplete {
        add(m.t("Part of the records", "일부 기록"), m.t(
            "There were more records or cases than FDAI keeps, so some are missing here.",
            "기록이나 항목이 보관 한도를 넘어 일부가 빠져 있습니다."));
    }
    let back = secs(m.r.looked_back_to_ms);
    if judged && back > m.o.from {
        let until = m.minute(back.min(m.o.to) * 1000);
        add(m.t("Start of the period", "기간의 앞부분"), if ko {
            format!("{until} 이전 기록은 아직 읽지 않아 이 보고서에 없습니다.")
        } else {
            format!("Records before {until} have not been read, so they are not in this report.")
        });
    }
    if secs(m.r.generated_at_ms) + 86_400 < m.o.to.min(m.o.generated_at) && judged {
        let last = m.minute(m.r.generated_at_ms);
        add(m.t("End of the period", "기간의 뒷부분"), if ko { format!("마지막 조사는 {last}이며, 그 뒤의 기록은 없습니다.") } else { format!("The last investigation ran at {last}; later records are missing.") });
    }
    if homeless > 0 {
        add(m.t("Items without a subscription", "구독이 없는 항목"), if ko {
            format!("{homeless}건은 기록에 구독이 없어, 선택한 구독의 보고서에는 넣지 않았습니다. 모든 구독을 선택하면 볼 수 있습니다.")
        } else {
            format!("{homeless} items name no subscription, so they are not in a report on chosen subscriptions. Choose all subscriptions to see them.")
        });
    }
    if b.previous.is_none() {
        add(m.t("Comparison with the last report", "지난 보고서와의 비교"), m.t(
            "No earlier report was saved as the basis for a comparison.", "비교 기준으로 저장한 지난 보고서가 없습니다."));
    }
    let waiting: Vec<&Action> = b.actions.iter().filter(|a| a.state != ActionState::Verified).collect();
    let (no_owner, no_due) = (waiting.iter().filter(|a| a.owner.is_empty()).count(), waiting.iter().filter(|a| a.due.is_none()).count());
    if no_owner + no_due > 0 {
        add(m.t("Owners and due dates", "담당과 기한"), if ko {
            format!("담당 {no_owner}건, 기한 {no_due}건이 아직 지정되지 않았습니다. 기한이 없는 조치는 기한 경과로 세지 않습니다.")
        } else {
            format!("{no_owner} owners and {no_due} due dates are not set. An action without a due date never counts as past due.")
        });
    }
    if !b.incidents.is_empty() {
        add(m.t("Time to detection", "탐지까지 걸린 시간"), m.t(
            "The investigation does not hold the time of the first alert.", "조사 자료에 첫 알림 시각이 없습니다."));
    }
    if more_incidents > 0 {
        add(m.t("Further incidents", "그 밖의 사건"), if ko { format!("사건 분석은 우선순위가 높은 {INCIDENTS}건만 담았습니다. 나머지 {more_incidents}건의 내용은 남은 위험에 있습니다.") }
            else { format!("The analysis covers the {INCIDENTS} most urgent incidents. {more_incidents} more are among the open risks.") });
    }
    let accounts: Vec<&AccountState> = m.r.accounts.iter().filter(|a| a.enabled.is_none() && b.principals.iter().any(|p| p.name == m.who(&a.id))).collect();
    if !accounts.is_empty() {
        let why: BTreeSet<String> = accounts.iter().flat_map(|a| &a.not_known_because).filter(|x| !x.starts_with("roles_")).map(|x| m.say(x)).collect();
        let why = why.into_iter().take(3).collect::<Vec<_>>().join(" ");
        add(m.t("State of accounts", "계정의 현재 상태"), if ko { format!("{}개 계정의 상태를 알 수 없습니다. {why}", accounts.len()) } else { format!("The state of {} accounts is not known. {why}", accounts.len()) }.trim().into());
    }
    let shown = |id: &str| b.principals.iter().any(|p| p.name == m.who(id));
    let blind = m.r.cases.iter().filter(|c| roles_hidden(c) && shown(&c.actor.id)).map(|c| c.actor.id.to_ascii_lowercase());
    let because = |code: &'static str| m.r.accounts.iter().filter(move |a| a.not_known_because.iter().any(|w| w == code)).map(|a| a.id.to_ascii_lowercase()).filter(|id| shown(id));
    let refused: BTreeSet<String> = blind.chain(because("roles_read_refused")).collect();
    let late: BTreeSet<String> = because("roles_not_read_now").filter(|id| !refused.contains(id)).collect();
    if !refused.is_empty() {
        add(m.t("Roles of accounts", "계정의 역할"), if ko { format!("FDAI에 권한이 없어 {}개 계정의 역할을 확인하지 못했습니다. 역할이 없다는 뜻이 아닙니다. 구독에 읽기 권한자(Reader) 역할을 주면 다음 확인 때 읽습니다.", refused.len()) }
            else { format!("FDAI lacks the right to read the roles of {} accounts. It does not mean that they have none. With the Reader role on the subscription, the next check reads them.", refused.len()) });
    }
    if !late.is_empty() {
        add(m.t("Roles of accounts", "계정의 역할"), if ko { format!("시간이 모자라거나 Azure 조회가 실패해 {}개 계정의 역할을 확인하지 못했습니다. 역할이 없다는 뜻이 아니며, FDAI가 다시 읽습니다.", late.len()) }
            else { format!("The read of the roles of {} accounts ran out of time or failed. It does not mean that they have none, and FDAI reads them again.", late.len()) });
    }
    let by_id = if m.o.people.is_some() { b.principals.iter().filter(|p| core::facts::is_guid(&p.name)).count() } else { 0 };
    if by_id > 0 {
        add(m.t("Names of accounts", "계정 이름"), if ko { format!("{by_id}개 계정이나 앱은 Entra에서 이름을 읽지 못해 ID로 표시했습니다.") }
            else { format!("The names of {by_id} accounts or apps could not be read in Entra, so their IDs are shown.") });
    }
    if unnamed > 0 {
        add(m.t("Names of subscriptions", "구독 이름"), if ko { format!("{unnamed}개 구독의 이름을 읽지 못해 ID로 표시했습니다.") } else { format!("The names of {unnamed} subscriptions could not be read, so their IDs are shown.") });
    }
    if !b.subscriptions.is_empty() {
        add(m.t("Use and size of subscriptions", "구독의 용도와 리소스 수"), m.t("The investigation does not hold them.", "조사 자료에 포함되지 않는 값입니다."));
    }
    let never: BTreeSet<String> = m.r.coverage.iter().filter(|s| s.state == CoverageState::Observed).flat_map(|s| &s.never_shows).map(|x| m.say(x).split(". ").next().unwrap_or_default().trim_end_matches('.').to_string()).collect();
    if !never.is_empty() {
        add(m.t("What Azure does not record", "Azure가 기록하지 않는 내용"), format!("{}.", never.into_iter().collect::<Vec<_>>().join("; ")));
    }
    out
}
