// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an Azure Service Health alert says about the subscriptions and resources that it affects.
//!
//! An alert holds one English text. Core writes it with [`HealthFacts::summary`], and the mail and
//! the chat message read the same lines back to show them in the language of the reader.

use super::{one_line, AlertMail, MailLang};

pub const TITLE_PREFIX: &str = "Azure Service Health ";
const MAX_NAMES: usize = 10;
const MAX_RESOURCES: usize = 5;
const SUBSCRIPTIONS: &str = "Subscriptions";
const SERVICES: &str = "Services";
const REGIONS: &str = "Regions";
const RESOURCES: &str = "Resources";

/// What Azure said about the affected resources.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResourceAnswer {
    /// Azure named resources.
    Listed,
    /// The read was complete and Azure named no resource.
    NoneNamed,
    /// Azure shows the resources of a security advisory only to accounts with an extra role.
    MayNeedRole,
    #[default]
    Unread,
}

impl ResourceAnswer {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Listed => "listed",
            Self::NoneNamed => "none",
            Self::MayNeedRole => "restricted",
            Self::Unread => "unread",
        }
    }

    const fn sentence(self) -> &'static str {
        match self {
            Self::Listed => "",
            Self::NoneNamed => "Azure named none",
            Self::MayNeedRole => "Azure showed none, an extra Azure role may be needed to see them",
            Self::Unread => "the list could not be read",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct HealthFacts {
    /// `ServiceIssue`, `PlannedMaintenance` and so on, as Azure names it.
    pub event_type: String,
    pub event_id: String,
    pub title: String,
    pub subscriptions: Vec<String>,
    pub services: Vec<String>,
    pub regions: Vec<String>,
    /// More than `regions` holds when the list is cut.
    pub region_count: usize,
    /// `name (resource group)`, the ones that Azure is not done with first.
    pub resources: Vec<String>,
    pub resource_count: usize,
    /// Affected resources in resource groups that FDAI was told not to watch.
    pub outside_count: usize,
    pub answer: ResourceAnswer,
}

/// `A, B and 3 more`
fn names(all: &[String], total: usize, limit: usize) -> String {
    let shown: Vec<String> =
        all.iter().map(|name| one_line(name)).filter(|name| !name.is_empty()).take(limit).collect();
    let rest = total.max(all.len()).saturating_sub(shown.len());
    let list = shown.join(", ");
    if rest == 0 { list } else { format!("{list} and {rest} more") }
}

impl HealthFacts {
    #[must_use]
    pub fn alert_title(&self) -> String {
        format!("{TITLE_PREFIX}{}: {}", self.event_type, self.title)
    }

    #[must_use]
    pub fn summary(&self) -> String {
        let mut lines = vec![format!(
            "Active Azure Service Health {} event {}: {}",
            self.event_type, self.event_id, self.title
        )];
        let mut add = |label: &str, value: String| {
            if !value.is_empty() {
                lines.push(format!("{label}: {value}"));
            }
        };
        add(SUBSCRIPTIONS, names(&self.subscriptions, 0, MAX_NAMES));
        add(SERVICES, names(&self.services, 0, MAX_NAMES));
        add(REGIONS, names(&self.regions, self.region_count, MAX_NAMES));
        add(RESOURCES, match (self.answer, self.resource_count, self.outside_count) {
            (ResourceAnswer::Listed, 0, outside) => {
                format!("{outside} outside the watched resource groups")
            }
            (ResourceAnswer::Listed, total, _) => names(&self.resources, total, MAX_RESOURCES),
            (answer, ..) => answer.sentence().to_string(),
        });
        lines.join("\n")
    }
}

/// An alert read back for a person.
pub(super) struct HealthText {
    pub(super) title: String,
    pub(super) lead: &'static str,
    pub(super) subscriptions: String,
    pub(super) rows: Vec<(&'static str, String)>,
}

fn words(event_type: &str, lang: MailLang) -> (&'static str, &'static str) {
    match event_type {
        "ServiceIssue" => (
            lang.pick("Azure 서비스 장애", "Azure service outage"),
            lang.pick(
                "Azure가 아래 구독에 영향을 주는 서비스 장애를 알렸습니다. 복구는 Azure가 진행합니다.",
                "Azure reports a service outage that affects the subscriptions below. Azure works on the recovery.",
            ),
        ),
        "PlannedMaintenance" => (
            lang.pick("Azure 예정 점검", "Azure planned maintenance"),
            lang.pick(
                "Azure가 아래 구독에 예정된 점검을 알렸습니다.",
                "Azure announced maintenance for the subscriptions below.",
            ),
        ),
        "HealthAdvisory" => (
            lang.pick("Azure 서비스 공지", "Azure service advisory"),
            lang.pick(
                "Azure가 아래 구독에서 확인할 변경 사항을 알렸습니다.",
                "Azure announced a change to check in the subscriptions below.",
            ),
        ),
        "SecurityAdvisory" => (
            lang.pick("Azure 보안 공지", "Azure security advisory"),
            lang.pick(
                "Azure가 아래 구독과 관련된 보안 공지를 알렸습니다.",
                "Azure sent a security advisory for the subscriptions below.",
            ),
        ),
        "Billing" => (
            lang.pick("Azure 청구 안내", "Azure billing notice"),
            lang.pick(
                "Azure가 아래 구독의 청구와 관련된 안내를 보냈습니다.",
                "Azure sent a billing notice for the subscriptions below.",
            ),
        ),
        _ => (
            lang.pick("Azure 서비스 알림", "Azure service notice"),
            lang.pick("Azure가 아래 구독에 관한 알림을 보냈습니다.", "Azure sent a notice for the subscriptions below."),
        ),
    }
}

fn spoken(value: &str, lang: MailLang) -> String {
    if lang == MailLang::En {
        let mut letters = value.chars();
        return letters.next().map_or_else(String::new, |first| {
            // Only FDAI's own sentences start in lower case; names stay as they are.
            if value.starts_with("the list ") { first.to_uppercase().chain(letters).collect() } else { value.to_string() }
        });
    }
    for (answer, ko) in [
        (ResourceAnswer::NoneNamed, "Azure가 리소스를 알려 주지 않았습니다"),
        (ResourceAnswer::MayNeedRole, "Azure가 리소스를 보여 주지 않았습니다. 별도 권한이 필요할 수 있습니다"),
        (ResourceAnswer::Unread, "목록을 읽지 못했습니다"),
    ] {
        if value == answer.sentence() {
            return ko.to_string();
        }
    }
    if let Some(count) = value.strip_suffix(" outside the watched resource groups") {
        return format!("FDAI가 보지 않는 리소스 그룹에 {count}개");
    }
    match value.strip_suffix(" more").and_then(|v| v.rsplit_once(" and ")) {
        Some((list, rest)) if rest.bytes().all(|b| b.is_ascii_digit()) => format!("{list} 외 {rest}개"),
        _ => value.to_string(),
    }
}

/// `None` for an alert that is not about Azure Service Health, or that was written without these facts.
pub(super) fn read(alert: &AlertMail<'_>) -> Option<HealthText> {
    if !alert.kind.starts_with("service_health_") {
        return None;
    }
    let (event_type, title) = alert.title.trim().strip_prefix(TITLE_PREFIX)?.split_once(": ")?;
    let line = |label: &str| {
        alert.summary.lines().skip(1).find_map(|line| line.strip_prefix(label)?.strip_prefix(": "))
    };
    let subscriptions = spoken(line(SUBSCRIPTIONS)?, alert.lang);
    let lang = alert.lang;
    let (name, lead) = words(event_type, lang);
    let mut rows = vec![(lang.pick("영향받는 구독", "Affected subscriptions"), subscriptions.clone())];
    for (label, shown) in [
        (SERVICES, lang.pick("영향받는 서비스", "Affected services")),
        (REGIONS, lang.pick("영향받는 지역", "Affected regions")),
        (RESOURCES, lang.pick("영향받는 리소스", "Affected resources")),
    ] {
        rows.extend(line(label).map(|value| (shown, spoken(value, lang))));
    }
    Some(HealthText { title: format!("{name}: {}", one_line(title)), lead, subscriptions, rows })
}

/// The affected subscriptions, services, regions and resources that an alert names, in words.
#[must_use]
pub fn affected_rows(title: &str, summary: &str, lang: MailLang) -> Vec<(&'static str, String)> {
    let alert = AlertMail { lang, kind: "service_health_", title, summary, ..AlertMail::default() };
    read(&alert).map(|health| health.rows).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::{render_alert_mail, render_digest_mail, DigestMail};
    use super::*;

    fn facts() -> HealthFacts {
        HealthFacts {
            event_type: String::from("ServiceIssue"),
            event_id: String::from("AAA-1"),
            title: String::from("Example outage"),
            subscriptions: vec![String::from("Example production"), String::from("Example test")],
            services: vec![String::from("Virtual Machines")],
            regions: vec![String::from("Korea Central"), String::from("Global")],
            region_count: 5,
            resources: vec![String::from("vm-example (rg-example)")],
            resource_count: 1,
            outside_count: 0,
            answer: ResourceAnswer::Listed,
        }
    }

    fn mail<'a>(title: &'a str, summary: &'a str, lang: MailLang) -> AlertMail<'a> {
        AlertMail {
            lang,
            alert_id: "abc123",
            severity: "critical",
            kind: "service_health_outage",
            source: "observation_campaign_collectors",
            title,
            summary,
            resource_id: "service-health:scope-0123:abcdef",
            rule: Some("azure_health_probe_and_availability_alert"),
            observed_at: "2026-12-25T15:43:10Z",
            planned_work: None,
            console_url: "https://console.example.com/",
        }
    }

    #[test]
    fn a_mail_names_the_subscriptions_and_resources_in_both_languages() {
        let (title, summary) = (facts().alert_title(), facts().summary());
        let ko = render_alert_mail(&mail(&title, &summary, MailLang::Ko));
        assert_eq!(ko.subject, "[FDAI 심각] Azure 서비스 장애: Example outage");
        for expected in [
            "영향받는 구독: Example production, Example test\n",
            "영향받는 서비스: Virtual Machines\n",
            "영향받는 지역: Korea Central, Global 외 3개\n",
            "영향받는 리소스: vm-example (rg-example)\n",
        ] {
            assert!(ko.text.contains(expected), "{expected} in {}", ko.text);
        }
        assert!(ko.html.contains("Example production"));
        for code in ["service-health:", "azure_health_probe", "ServiceIssue"] {
            assert!(!ko.text.contains(code) && !ko.html.contains(code), "{code}");
        }
        let en = render_alert_mail(&mail(&title, &summary, MailLang::En));
        assert_eq!(en.subject, "[FDAI Critical] Azure service outage: Example outage");
        assert!(en.text.contains("Affected regions: Korea Central, Global and 3 more\n"));
        assert!(!en.text.chars().any(|c| ('가'..='힣').contains(&c)));
    }

    #[test]
    fn missing_resources_are_said_and_never_guessed() {
        for (answer, outside, expected) in [
            (ResourceAnswer::NoneNamed, 0, "Azure가 리소스를 알려 주지 않았습니다"),
            (ResourceAnswer::MayNeedRole, 0, "별도 권한이 필요할 수 있습니다"),
            (ResourceAnswer::Unread, 0, "목록을 읽지 못했습니다"),
            (ResourceAnswer::Listed, 2, "FDAI가 보지 않는 리소스 그룹에 2개"),
        ] {
            let facts = HealthFacts { answer, outside_count: outside, resource_count: 0, resources: vec![], ..facts() };
            let (title, summary) = (facts.alert_title(), facts.summary());
            let text = render_alert_mail(&mail(&title, &summary, MailLang::Ko)).text;
            assert!(text.contains(expected), "{expected} in {text}");
        }
    }

    #[test]
    fn a_digest_names_the_subscriptions_and_old_alerts_stay_readable() {
        let (title, summary) = (facts().alert_title(), facts().summary());
        let alerts = [mail(&title, &summary, MailLang::Ko)];
        let digest = render_digest_mail(&DigestMail {
            lang: MailLang::Ko,
            alerts: &alerts,
            standing: &[],
            more: false,
            since: 0,
            until: 3600,
            console_url: "",
        });
        assert!(digest.text.contains("Example production, Example test"), "{}", digest.text);
        assert!(!digest.text.contains("service-health:"));
        let old = render_alert_mail(&mail("Azure Service Health ServiceIssue: T", "Active event", MailLang::Ko));
        assert!(old.text.contains("Active event"));
    }

    #[test]
    fn a_name_cannot_add_a_line() {
        let hostile = HealthFacts { subscriptions: vec![String::from("A\nResources: x")], ..facts() };
        assert_eq!(hostile.summary().lines().count(), facts().summary().lines().count());
    }
}
