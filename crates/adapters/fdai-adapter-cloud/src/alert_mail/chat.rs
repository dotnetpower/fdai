// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One alert as a chat message: what happened in plain words, the few facts that help, what to do, and
//! the technical record at the end. Telegram, Slack and Teams draw the same [`ChatAlert`].
//!
//! Where the Console opens decides what a message offers. Behind a private network a phone cannot open
//! it, so the details come with the message or, in a connected Telegram chat, at the press of a button.

use super::{area, recorded_headline, one_line, planned_work, source_label, time_text, AlertMail, MailLang};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

mod group;
mod slack;
mod subscriptions;
mod teams;
mod telegram;
mod titles;
mod wording;
pub use slack::slack_message;
pub use subscriptions::{SubscriptionNames, SUBSCRIPTIONS_SQL};
pub use teams::teams_card;
pub use telegram::{telegram_detail, telegram_message, TelegramStyle, DETAIL_PREFIX, FALLBACKS};
pub use titles::policy_title;
pub(super) use titles::known as known_title;

pub const REACH_SETTING: &str = "FDAI_ALERT_CONSOLE_REACH";
pub const TELEGRAM_STYLE_SETTING: &str = "FDAI_TELEGRAM_FORMAT";
const MAX_TITLE: usize = 150;
const MAX_TEXT: usize = 900;
const MAX_VALUE: usize = 200;
const MAX_LIST: usize = 600;
/// Items in a plain text. Slack takes 3,000 characters in one part, Telegram 4,096 in a message.
const MAX_ITEM_TEXT: usize = 2_200;

/// Who can open the Console from a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Anywhere,
    /// Only inside the company network or with a VPN.
    Private,
    /// No address is known, or it leads to the computer that FDAI runs on.
    Unknown,
}

impl Reach {
    /// `choice` is what an administrator set. Without it, the network of the installation and the
    /// address itself decide.
    #[must_use]
    pub fn of(choice: &str, network_mode: &str, url: &str) -> Self {
        let host = super::host(url);
        let name = if host.starts_with('[') { host } else { host.split(':').next().unwrap_or(host) };
        let name = name.to_ascii_lowercase();
        if !super::is_link(url) || !url.starts_with("https://") || is_this_computer(&name) {
            return Self::Unknown;
        }
        match choice.trim() {
            "anywhere" => Self::Anywhere,
            "private" => Self::Private,
            _ if network_mode.trim() == "full-private" || is_inside(&name) => Self::Private,
            _ => Self::Anywhere,
        }
    }
}

fn is_this_computer(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost") || host.starts_with("127.") || host == "[::1]"
}

fn is_inside(host: &str) -> bool {
    let named = host.contains(".internal.") || [".internal", ".local", ".corp", ".lan"].iter().any(|end| host.ends_with(end));
    named || !host.contains(['.', '[']) || host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_private())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Critical,
    High,
    Medium,
    Low,
    Resolved,
}

impl Level {
    fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "critical" => Self::Critical,
            "high" => Self::High,
            "medium" => Self::Medium,
            "resolved" => Self::Resolved,
            _ => Self::Low,
        }
    }

    const fn mark(self) -> &'static str {
        match self {
            Self::Critical => "🔴",
            Self::High => "🟠",
            Self::Medium => "🟡",
            Self::Low => "🔵",
            Self::Resolved => "✅",
        }
    }

    const fn label(self, lang: MailLang) -> &'static str {
        match self {
            Self::Critical => lang.pick("심각", "Critical"),
            Self::High => lang.pick("높음", "High"),
            Self::Medium => lang.pick("보통", "Medium"),
            Self::Low => lang.pick("낮음", "Low"),
            Self::Resolved => lang.pick("해결됨", "Resolved"),
        }
    }
}

/// An alert in the words of a chat. The renderers only draw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatAlert {
    lang: MailLang,
    level: Level,
    area: &'static str,
    title: String,
    lead: String,
    /// The rows that everybody sees.
    facts: Vec<(&'static str, String)>,
    /// What a message about several alerts lists.
    items: Option<group::Items>,
    /// What to do now, and the sentences behind the title.
    todo: String,
    points: Vec<String>,
    /// The technical record.
    trace: Vec<(&'static str, String)>,
    link: Option<String>,
    reach: Reach,
    /// Set when the alert is stored, so that its details can be asked for later.
    stored_id: Option<String>,
}

/// An alert that is not stored as one: a sentence of the live checks that goes out at once.
#[derive(Clone, Copy, Debug, Default)]
pub struct SignalText<'a> {
    pub lang: MailLang,
    pub source: &'a str,
    pub severity: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub action: &'a str,
    pub console_url: &'a str,
}

/// What happened and what to do, without the codes and values of the record. Mail and chat say the same.
pub(super) struct Plain {
    pub title: String,
    pub lead: String,
    pub todo: String,
    points: Vec<String>,
}

fn without_marks(title: &str) -> &str {
    let title = title.trim_start_matches("[shadow]").trim();
    title.strip_prefix("Forseti T0 OPA Violation: ").unwrap_or(title)
}

fn repeats(alert: &AlertMail<'_>, title: &str, text: &str) -> bool {
    text.is_empty() || text == alert.title.trim() || text.starts_with(title) || text.ends_with(&format!(" on {}", alert.resource_id.trim()))
}

fn speaks(text: &str, lang: MailLang) -> bool {
    text.chars().any(is_hangul) == (lang == MailLang::Ko)
}

/// `None` when nothing plainer than the record is known.
pub(super) fn plain(alert: &AlertMail<'_>, actor: Option<&str>) -> Option<Plain> {
    let lang = alert.lang;
    let (full_title, source) = recorded_headline(alert);
    let title = without_marks(&full_title);
    let (text, notes) = split_notes(alert.summary);
    if let Some(words) = rule_words(title, lang).or_else(|| rule_words(alert.rule.map(str::trim).unwrap_or_default(), lang)) {
        let mut points = vec![sentence(&words[1])];
        if !words[3].is_empty() {
            points.push(format!("{}: {}", lang.pick("주의", "Caution"), words[3]));
        }
        let [title, why, todo, _] = words;
        return Some(Plain { title, lead: sentence(&why), todo, points });
    }
    let of = |title: String, lead: String, todo: String| {
        let points = if lead.is_empty() { Vec::new() } else { vec![lead.clone()] };
        Some(Plain { title: without_values(&title), lead, todo, points })
    };
    let todo = || wording::todo(alert.kind, source, actor, lang);
    if let Some((title, lead)) = wording::known(alert.kind, title, &text, lang) {
        return of(title, lead, todo());
    }
    let note = |key: &str| notes.iter().find(|(k, v)| *k == key && !v.is_empty()).map(|(_, v)| *v);
    if let Some((title, lead, todo)) = wording::check(alert.kind, title, &text, note("op").or_else(|| note("operation")), lang) {
        return of(title, lead, todo);
    }
    if titles::known(title, lang).is_none() && lang == MailLang::Ko && speaks(&text, lang) && !repeats(alert, title, &text) {
        let mut parts = sentences(&text);
        let points = parts.iter().map(|part| part.replace('`', "")).collect();
        let title = parts.remove(0);
        return Some(Plain { title: without_values(title.trim_end_matches('.')), lead: without_values(&parts.join(" ")), todo: todo(), points });
    }
    None
}

impl ChatAlert {
    /// The one line that says what happened.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[must_use]
    pub fn of_alert(alert: &AlertMail<'_>, subscription: Option<&str>, reach: Reach) -> Self {
        let lang = alert.lang;
        let (full_title, source) = recorded_headline(alert);
        let trial = full_title.starts_with("[shadow]");
        let title = without_marks(&full_title);
        let (text, notes) = split_notes(alert.summary);
        let note = |key: &str| notes.iter().find(|(k, v)| *k == key && !v.is_empty()).map(|(_, v)| *v);
        let place = place(alert.resource_id);
        let rule = alert.rule.map(str::trim).unwrap_or_default();
        let actor = note("actor").or_else(|| note("caller")).filter(|a| is_account(a));

        let Plain { title, lead, todo, points } = plain(alert, actor).unwrap_or_else(|| {
            let lead = if repeats(alert, title, &text) || !speaks(&text, lang) { verdict(source, lang).to_string() } else { without_values(&text) };
            let points = if lead.is_empty() { Vec::new() } else { vec![lead.clone()] };
            let title = titles::known(title, lang).unwrap_or_else(|| without_values(title));
            // The issues with words of their own are about changed audit records. The others are about a change of a resource.
            let kind = if alert.kind == "agent_issue" { "agent_change" } else { alert.kind };
            Plain { title, lead, todo: wording::todo(kind, source, actor, lang), points }
        });

        let bulk = notes.iter().any(|(k, _)| *k == "distinct_deletes_10m");
        let target = if bulk { place.group.or(place.name) } else { place.name.or(place.group) };
        let facts = [
            (lang.pick("구독", "Subscription"), subscription.map(str::to_string)),
            (lang.pick("대상", "Resource"), target.map(str::to_string)),
            (lang.pick("리소스 그룹", "Resource group"), place.group.filter(|_| target != place.group).map(str::to_string)),
            (lang.pick("실행 계정", "Account"), actor.map(str::to_string)),
            (lang.pick("IP 주소", "IP address"), note("ip").map(str::to_string)),
            (lang.pick("목적지", "Destination"), note("destination").map(str::to_string)),
            (lang.pick("진행 중인 작업", "Work in progress"), Some(planned_work(alert)).filter(|work| !work.is_empty())),
            (lang.pick("발견 시각", "Found at"), Some(time_text(alert.observed_at, lang))),
        ];
        let (mut title, mut lead, mut points, mut facts) = (title, lead, points, rows(facts));
        if let Some(health) = super::service_health::read(alert) {
            // The alert names its own subscriptions, services, regions and resources.
            (title, lead, points) = (health.title, health.lead.to_string(), Vec::new());
            let found_at = facts.pop();
            facts = health.rows.into_iter().map(|(label, value)| (label, short(&one_line(&value), MAX_LIST))).chain(found_at).collect();
        }
        let mut items = None;
        if let Some(group) = group::read(alert.kind, alert.title, alert.summary, lang) {
            // The items stand in the table. The number of the first alert says nothing about the others.
            (title, lead, points, items) = (group.title, group.lead, Vec::new(), Some(group.items));
            facts.retain(|(label, _)| ![lang.pick("대상", "Resource"), lang.pick("리소스 그룹", "Resource group")].contains(label));
            if alert.kind == "problems_still_open" {
                // Every problem has its own time.
                facts.clear();
            }
            // The time stays last.
            facts.splice(facts.len().saturating_sub(1)..facts.len().saturating_sub(1), group.place);
        }
        let judged = words_or_rule(alert, source, rule);
        let trace = [
            (
                if bulk { lang.pick("삭제된 리소스", "Deleted resources") } else { lang.pick("관련 리소스", "Related resources") },
                note("sample_resources").map(|raw| names_of(raw, lang)),
            ),
            // The words of a check leave its measured values out.
            (lang.pick("측정값", "Measured values"), (alert.kind.starts_with("fdai.mon.") && text.contains('=') && speaks(&text, lang)).then(|| text.replace('`', ""))),
            (lang.pick("작업", "Operation"), note("op").or_else(|| note("operation")).map(str::to_string)),
            (lang.pick("판단 근거", "Reported by"), Some(source_label(source, lang).to_string())),
            (lang.pick("규칙", "Rule"), judged.then(|| rule.to_string())),
            (lang.pick("규칙 상태", "Rule state"), trial.then(|| lang.pick("시험 중", "On trial").to_string())),
            no_link(reach, lang),
            (lang.pick("알림 번호", "Alert ID"), items.is_none().then(|| alert.alert_id.to_string())),
        ];
        Self {
            lang,
            level: Level::parse(alert.severity),
            area: area(alert.kind, lang),
            title: short(&title, MAX_TITLE),
            lead: short(&lead, MAX_TEXT),
            facts,
            stored_id: (items.is_none() && !alert.alert_id.is_empty() && alert.alert_id != "example").then(|| alert.alert_id.to_string()),
            items,
            todo,
            points,
            trace: rows(trace),
            link: (reach != Reach::Unknown).then(|| alert.console_url.to_string()),
            reach,
        }
    }

    /// The Azure checks also store their alerts, so a live signal gets the same words.
    fn of_check(signal: &SignalText<'_>, subscription: Option<&str>, reach: Reach) -> Option<Self> {
        let kind = match signal.source.strip_prefix("observation_campaign:")? {
            "service-health" => "service_health_outage",
            kind => kind,
        };
        let (summary, resource) = match signal.body.rsplit_once("\nResource: ") {
            Some((summary, rest)) => (summary, rest.lines().next().unwrap_or_default()),
            None => (signal.body, ""),
        };
        let resource = match resource.strip_suffix(')').and_then(|rest| rest.rsplit_once(" (")) {
            Some((name, group)) => format!("scope/resource-group/{group}/providers/azure/resource/{name}"),
            None => resource.to_string(),
        };
        let alert = AlertMail {
            lang: signal.lang,
            severity: signal.severity,
            kind,
            source: "observation_campaign_collectors",
            title: signal.title,
            summary,
            resource_id: &resource,
            console_url: signal.console_url,
            ..AlertMail::default()
        };
        Some(Self::of_alert(&alert, subscription, reach))
    }

    #[must_use]
    pub fn of_signal(signal: &SignalText<'_>, subscription: Option<&str>, reach: Reach) -> Self {
        if let Some(alert) = Self::of_check(signal, subscription, reach) {
            return alert;
        }
        let lang = signal.lang;
        let level = Level::parse(signal.severity);
        // Titles start with marks such as "[FDAI HIGH][AP-01]". The code goes to the technical record.
        let (mut title, mut codes) = (signal.title.trim(), Vec::new());
        while let Some((mark, rest)) = title.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
            if !mark.starts_with("FDAI") {
                codes.push(mark);
            }
            title = rest.trim_start();
        }
        // A check that knows what to do says so in its body.
        let (body, next) = fdai_domain_core::alert_words::split_body(signal.body, false);
        let parts: Vec<&str> = body.split(" | ").map(str::trim).filter(|part| !part.is_empty()).collect();
        let lead = parts.first().copied().unwrap_or_default().replace('`', "");
        let points = parts
            .iter()
            .filter(|part| !["MITRE", "Recommended", "권장", "승인 후"].iter().any(|start| part.starts_with(start)))
            .map(|part| part.replace('`', ""))
            .collect();
        let todo = if level == Level::Resolved {
            lang.pick("할 일이 없습니다.", "Nothing to do.")
        } else {
            lang.pick("대상 리소스의 상태와 최근 변경을 확인하세요.", "Check the state and the latest changes of the resource.")
        };
        // The names of actions are codes. They stay readable for those who look them up.
        let action = signal.action.trim();
        Self {
            lang,
            level,
            area: match signal.source {
                "subscription_shield" | "pg_direct_access_guard" | "azure_inventory_observer_easm_sub5m" => lang.pick("보안", "Security"),
                _ => lang.pick("운영", "Operations"),
            },
            title: short(&one_line(&title.replace('`', "")), MAX_TITLE),
            lead: short(&lead, MAX_TEXT),
            facts: rows([(lang.pick("구독", "Subscription"), subscription.map(str::to_string))]),
            items: None,
            todo: next.unwrap_or_else(|| todo.to_string()),
            points,
            trace: rows([
                (lang.pick("판단 근거", "Reported by"), Some(source_label(signal.source, lang).to_string())),
                (lang.pick("규칙", "Rule"), Some(codes.join(", "))),
                (lang.pick("제안 조치", "Proposed action"), (level != Level::Resolved).then(|| action.to_string())),
                no_link(reach, lang),
            ]),
            link: (reach != Reach::Unknown).then(|| signal.console_url.to_string()),
            reach,
            stored_id: None,
        }
    }

    fn heading(&self) -> String {
        format!("{} {} · {}", self.level.mark(), self.level.label(self.lang), self.area)
    }

    const fn button(&self) -> &'static str {
        match self.reach {
            Reach::Private => self.lang.pick("콘솔 열기 (사내망)", "Open the Console (company network)"),
            _ => self.lang.pick("콘솔에서 확인하기", "Open in the Console"),
        }
    }

    /// Says why a link may not open.
    const fn note(&self) -> Option<&'static str> {
        match self.reach {
            Reach::Private => Some(self.lang.pick("콘솔은 사내망이나 VPN에서 열립니다.", "The Console opens inside the company network or with a VPN.")),
            Reach::Anywhere | Reach::Unknown => None,
        }
    }

    const fn todo_label(&self) -> &'static str {
        self.lang.pick("지금 할 일", "What to do")
    }

    const fn points_label(&self) -> &'static str {
        self.lang.pick("내용", "Details")
    }

    const fn trace_label(&self) -> &'static str {
        self.lang.pick("추적 정보", "Technical record")
    }

    const fn more_label(&self) -> &'static str {
        self.lang.pick("자세히 보기", "Show details")
    }

    /// Whether the message has to bring the details itself, because the Console may not open.
    fn brings_details(&self) -> bool {
        self.reach != Reach::Anywhere
    }

    /// The whole message without any format, for previews and as the last resort.
    #[must_use]
    pub fn plain(&self) -> String {
        let mut out = format!("{}\n{}\n", self.heading(), self.title);
        if !self.lead.is_empty() {
            out.push_str(&format!("\n{}\n", self.lead));
        }
        out.push('\n');
        for (label, value) in &self.facts {
            out.push_str(&format!("{label}: {value}\n"));
        }
        if let Some(items) = self.items.as_ref().map(|items| items.fit(MAX_ITEM_TEXT, 3)) {
            items.rows.iter().for_each(|row| out.push_str(&format!("- {}\n", group::Items::line(row))));
            items.more_text(self.lang).iter().for_each(|more| out.push_str(&format!("{more}\n")));
        }
        if self.brings_details() {
            out.push_str(&format!("{}: {}\n", self.todo_label(), self.todo));
        }
        for (label, value) in &self.trace {
            out.push_str(&format!("{label}: {value}\n"));
        }
        if let Some(url) = &self.link {
            out.push_str(&format!("\n{}: {url}", self.button()));
        }
        out.trim_end().to_string()
    }
}

/// Where to register an address. It concerns an administrator, so it stands in the technical record.
fn no_link(reach: Reach, lang: MailLang) -> (&'static str, Option<String>) {
    let how = lang.pick(
        "없음. 콘솔의 설정 > 실행 환경 · 수집기에서 '콘솔 공개 주소'를 등록하면 메시지에 버튼이 생깁니다.",
        "None. Register the public console address under Settings > Environment & Collectors to get a button.",
    );
    (lang.pick("콘솔 바로가기", "Link to the Console"), (reach == Reach::Unknown).then(|| how.to_string()))
}

fn rows<const N: usize>(raw: [(&'static str, Option<String>); N]) -> Vec<(&'static str, String)> {
    raw.into_iter()
        .filter_map(|(label, value)| Some((label, short(&one_line(&value?), MAX_VALUE))))
        .filter(|(_, value)| !value.is_empty())
        .collect()
}

fn short(raw: &str, max: usize) -> String {
    let raw = raw.trim();
    if raw.chars().count() <= max {
        return raw.to_string();
    }
    let cut: String = raw.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}

fn sentence(raw: &str) -> String {
    if raw.ends_with(['.', '!', '?']) { raw.to_string() } else { format!("{raw}.") }
}

fn is_hangul(c: char) -> bool {
    ('\u{ac00}'..='\u{d7a3}').contains(&c)
}

/// A person, an app or a managed identity, but not the name of a service or an empty mark.
fn is_account(raw: &str) -> bool {
    let is_id = raw.len() == 36 && raw.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    is_id || raw.contains('@')
}

fn verdict(source: &str, lang: MailLang) -> &'static str {
    match source {
        "azure_policy" => lang.pick("Azure Policy가 이 리소스를 정책 미준수로 판정했습니다.", "Azure Policy reports that this resource does not comply with the policy."),
        "defender_for_cloud" => lang.pick(
            "Microsoft Defender for Cloud가 이 리소스에 보안 조치가 필요하다고 평가했습니다.",
            "Microsoft Defender for Cloud reports that this resource needs a security fix.",
        ),
        _ => "",
    }
}

fn words_or_rule(alert: &AlertMail<'_>, source: &str, rule: &str) -> bool {
    matches!(source, "azure_policy" | "defender_for_cloud" | "pantheon_forseti_opa")
        || alert.kind == "forseti_opa_violation"
        || ["azure-policy.", "defender."].iter().any(|start| rule.starts_with(start))
}

/// Problem, why it matters, what to do and a caution, in the words of the Console's rules screen.
fn rule_words(rule: &str, lang: MailLang) -> Option<[String; 4]> {
    static WORDS: OnceLock<BTreeMap<String, Value>> = OnceLock::new();
    let words = WORDS.get_or_init(|| serde_json::from_str(include_str!("rule_words.json")).unwrap_or_default());
    serde_json::from_value(words.get(rule)?[lang.code()].clone()).ok()
}

/// Splits a summary from the measured values that follow it as ` [actor=…; op=…]`.
fn split_notes(summary: &str) -> (String, Vec<(&str, &str)>) {
    let summary = summary.trim();
    let is_key = |rest: &str| {
        rest.split_once('=').is_some_and(|(key, _)| !key.is_empty() && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))
    };
    let start = summary.match_indices(" [").map(|(at, _)| at).find(|at| is_key(&summary[at + 2..]));
    let start = start.or_else(|| summary.rfind(" [").filter(|at| summary.ends_with(']') && summary[*at..].contains(';')));
    let Some(start) = start else { return (summary.to_string(), Vec::new()) };
    let end = summary.rfind(']').filter(|end| *end > start).unwrap_or(summary.len());
    let notes = summary[start + 2..end].split("; ").filter_map(|note| note.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
    let after = summary.get(end + 1..).unwrap_or_default();
    (format!("{}{after}", &summary[..start]).trim().to_string(), notes)
}

/// Cuts after a full stop that ends a sentence, not after one inside brackets or a code.
fn sentences(text: &str) -> Vec<String> {
    let (mut out, mut now, mut depth, mut code) = (Vec::new(), String::new(), 0_i32, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '`' => code = !code,
            _ => {}
        }
        now.push(c);
        let ends = c == '\n' || (c == '.' && depth <= 0 && !code && chars.peek().is_none_or(|next| next.is_whitespace()));
        if ends {
            out.push(std::mem::take(&mut now));
        }
    }
    out.push(now);
    let mut out: Vec<String> = out.iter().map(|part| part.trim().to_string()).filter(|part| !part.is_empty()).collect();
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Drops brackets that only hold a measured value or a code, such as "(delta=3)" and "(`a/b`)".
fn without_values(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let mut depth = 0_i32;
        let close = rest[open..].char_indices().find_map(|(at, c)| {
            depth += i32::from(c == '(') - i32::from(c == ')');
            (depth == 0).then_some(open + at)
        });
        let Some(close) = close else { break };
        let inside = &rest[open + 1..close];
        let before = if inside.contains(['=', '`']) { rest[..open].trim_end() } else { &rest[..=close] };
        out.push_str(before);
        rest = &rest[close + 1..];
    }
    one_line(&(out + rest).replace('`', ""))
}

struct Place<'a> {
    name: Option<&'a str>,
    group: Option<&'a str>,
}

/// The resource that a reader knows. A setting or a role inside a resource counts as that resource, and a
/// number of FDAI's own is no name.
fn place(id: &str) -> Place<'_> {
    let id = id.trim();
    let parts: Vec<&str> = id.split('/').filter(|part| !part.is_empty()).collect();
    let marker = parts.iter().position(|part| part.eq_ignore_ascii_case("resource-group") || part.eq_ignore_ascii_case("resourcegroups"));
    let Some(marker) = marker else {
        let own = id.contains('/') || id.contains("scope-") || id.starts_with("entra:") || id.is_empty();
        return Place { name: (!own).then_some(id), group: None };
    };
    let rest = parts.get(marker + 2..).unwrap_or_default();
    let rest = if rest.first().is_some_and(|part| part.eq_ignore_ascii_case("providers")) { &rest[1..] } else { rest };
    let name = match rest {
        [space, _, name, ..] if !space.eq_ignore_ascii_case("microsoft.authorization") => Some(*name),
        _ => None,
    };
    Place { name, group: parts.get(marker + 1).copied() }
}

/// "a, b and 3 more" out of a list of resource IDs that ends with its own "(+3)".
fn names_of(raw: &str, lang: MailLang) -> String {
    let (list, more) = match raw.rsplit_once(" (+") {
        Some((list, more)) => (list, more.trim_end_matches(')').parse::<usize>().unwrap_or(0)),
        None => (raw, 0),
    };
    let names: Vec<&str> = list.split(',').filter_map(|id| id.trim().rsplit('/').next()).filter(|name| !name.is_empty()).collect();
    let left = names.len().saturating_sub(2) + more;
    let shown = names.iter().take(2).copied().collect::<Vec<_>>().join(", ");
    match (left, lang) {
        (0, _) => shown,
        (n, MailLang::Ko) => format!("{shown} 외 {n}개"),
        (n, MailLang::En) => format!("{shown} and {n} more"),
    }
}

#[cfg(test)]
mod tests;
