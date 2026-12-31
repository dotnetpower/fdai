// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One mail for all alerts of a period. The same finding on many resources is one entry.

use super::{
    cell, epoch_text, escape, frame, headline, is_link, link_button, one_line, resource, time_text,
    tone, type_label, AlertMail, Frame, MailLang, RenderedMail, FONT, SEVERITIES, TABLE,
};

const MAX_GROUPS: usize = 15;
const MAX_NAMES: usize = 3;

#[derive(Clone, Copy, Debug)]
pub struct DigestMail<'a> {
    pub lang: MailLang,
    /// Newest first.
    pub alerts: &'a [AlertMail<'a>],
    /// Told before and still there, each with the time it was found first.
    pub standing: &'a [AlertMail<'a>],
    /// More alerts exist than `alerts` holds.
    pub more: bool,
    pub since: i64,
    pub until: i64,
    /// Opens the alert list of the Console.
    pub console_url: &'a str,
}

struct Group<'a> {
    rank: usize,
    severity: &'a str,
    title: String,
    alerts: Vec<&'a AlertMail<'a>>,
}

fn rank(severity: &str) -> usize {
    let known = SEVERITIES.iter().position(|known| severity.trim().eq_ignore_ascii_case(known));
    known.unwrap_or(SEVERITIES.len())
}

fn groups_of<'a>(alerts: &'a [AlertMail<'a>]) -> Vec<Group<'a>> {
    let mut groups: Vec<Group<'a>> = Vec::new();
    for alert in alerts {
        let (title, _) = headline(alert);
        let rank = rank(alert.severity);
        match groups.iter_mut().find(|g| g.rank == rank && g.title == title) {
            Some(group) => group.alerts.push(alert),
            None => groups.push(Group { rank, severity: alert.severity, title, alerts: vec![alert] }),
        }
    }
    // Stable, so equal groups stay newest first.
    groups.sort_by_key(|group| (group.rank, std::cmp::Reverse(group.alerts.len())));
    groups
}

/// "stapp01 · Storage account · rg-app", or the first names when there are many.
fn places(group: &Group<'_>, lang: MailLang) -> String {
    if let Some(health) = group.alerts.first().and_then(|alert| super::service_health::read(alert)) {
        return health.subscriptions;
    }
    let mut names: Vec<&str> = Vec::new();
    for alert in &group.alerts {
        let name = resource(alert.resource_id).name;
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    if let ([_], Some(alert)) = (names.as_slice(), group.alerts.first()) {
        let place = resource(alert.resource_id);
        return [Some(place.name), place.kind.map(|kind| type_label(kind, lang)), place.group]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
    }
    if names.is_empty() {
        return String::new();
    }
    let shown = names.iter().take(MAX_NAMES).copied().collect::<Vec<_>>().join(", ");
    let rest = names.len().saturating_sub(MAX_NAMES);
    match (lang, rest) {
        (MailLang::Ko, 0) => format!("리소스 {}개: {shown}", names.len()),
        (MailLang::Ko, _) => format!("리소스 {}개: {shown} 외 {rest}개", names.len()),
        (MailLang::En, 0) => format!("{} resources: {shown}", names.len()),
        (MailLang::En, _) => format!("{} resources: {shown} and {rest} more", names.len()),
    }
}

/// The problems of one list, for the mail and as text.
fn entries(groups: &[Group<'_>], lang: MailLang, found: &str) -> (String, String) {
    let (mut entries, mut text) = (String::new(), String::new());
    for (at, group) in groups.iter().take(MAX_GROUPS).enumerate() {
        let tone = tone(group.severity, lang);
        let place = one_line(&places(group, lang));
        let newest = group.alerts.first().map_or("", |alert| alert.observed_at);
        let when = format!("{found} {}", time_text(newest, lang));
        let line = if at == 0 { "" } else { "border-top:1px solid #e7ebf1;" };
        let place_html = if place.is_empty() {
            String::new()
        } else {
            format!("<div style=\"padding-top:3px;font-size:13px;line-height:20px;color:#344054\">{}</div>", escape(&place))
        };
        entries.push_str(&format!(
            "<tr><td width=\"52\" valign=\"top\" style=\"padding:14px 12px 14px 0;{line}font-family:{FONT};font-size:12px;line-height:22px;font-weight:700;color:{};white-space:nowrap\">{}</td>\
             <td valign=\"top\" style=\"padding:14px 0;{line}font-family:{FONT};word-break:keep-all;overflow-wrap:anywhere\">\
             <div style=\"font-size:15px;line-height:22px;font-weight:700;color:#0b1f3a\">{}</div>{place_html}\
             <div style=\"padding-top:3px;font-size:12px;line-height:18px;color:#5b6b80\">{}</div></td></tr>",
            tone.solid, tone.label, escape(&group.title), escape(&when)
        ));
        text.push_str(&format!("\n[{}] {}\n", tone.label, group.title));
        if !place.is_empty() {
            text.push_str(&format!("{place}\n"));
        }
        text.push_str(&format!("{when}\n"));
    }
    if entries.is_empty() {
        return (entries, text);
    }
    (cell("padding-top:12px", &format!("{TABLE}>{entries}</table>")), text)
}

/// Renders the alerts of one period. The same input always gives the same mail.
#[must_use]
pub fn render_digest_mail(digest: &DigestMail<'_>) -> RenderedMail {
    let lang = digest.lang;
    let groups = groups_of(digest.alerts);
    let total = digest.alerts.len();
    let many = if digest.more { "+" } else { "" };
    let stay = digest.standing.len();
    let still = match lang {
        MailLang::Ko => format!("아직 남아 있는 문제 {stay}건"),
        MailLang::En if stay == 1 => String::from("1 problem is still there"),
        MailLang::En => format!("{stay} problems are still there"),
    };
    let title = match lang {
        _ if total == 0 => still.clone(),
        MailLang::Ko if digest.more => format!("새 알림이 {total}건 넘게 있습니다"),
        MailLang::Ko => format!("새 알림 {total}건이 있습니다"),
        MailLang::En if total == 1 => String::from("1 new alert"),
        MailLang::En => format!("{total}{many} new alerts"),
    };
    let (since, until) = (epoch_text(digest.since, lang), epoch_text(digest.until, lang));
    let lead = match lang {
        MailLang::Ko if total == 0 => String::from("이미 알린 문제 가운데 아직 해결되지 않은 것입니다. 하루에 한 번 이렇게 모아서 알립니다."),
        MailLang::En if total == 0 => String::from("You were told about these problems before, and they are not solved yet. This list comes once a day."),
        MailLang::Ko => format!("{since}부터 {until}까지 발견한 알림을 한 통으로 모았습니다."),
        MailLang::En => format!("Alerts found from {since} to {until}, in one mail."),
    };
    let counted = if total == 0 { digest.standing } else { digest.alerts };
    let counts: Vec<(super::Tone, usize)> = SEVERITIES
        .iter()
        .enumerate()
        .map(|(at, severity)| {
            let count = counted.iter().filter(|a| rank(a.severity) == at).count();
            (tone(severity, lang), count)
        })
        .filter(|(_, count)| *count > 0)
        .collect();

    let boxes: String = counts
        .iter()
        .map(|(tone, count)| {
            format!(
                "<td width=\"25%\" valign=\"top\" style=\"padding:12px 14px;border-top:3px solid {};font-family:{FONT}\">\
                 <div style=\"font-size:24px;line-height:30px;font-weight:700;color:#0b1f3a\">{count}</div>\
                 <div style=\"font-size:12px;line-height:18px;font-weight:700;color:{}\">{}</div></td>",
                tone.solid, tone.solid, tone.label
            )
        })
        .collect();
    let filler: String = (counts.len()..SEVERITIES.len()).map(|_| "<td width=\"25%\"></td>").collect();
    let mut extra = cell(
        "padding-top:22px",
        &format!("{TABLE} bgcolor=\"#f5f8fc\" style=\"background-color:#f5f8fc\"><tr>{boxes}{filler}</tr></table>"),
    );
    let mut text = format!("{title}\n\n{lead}\n");
    let (html, plain) = entries(&groups, lang, lang.pick("마지막 발견", "Last found"));
    extra.push_str(&html);
    text.push_str(&plain);
    let hidden = groups.len().saturating_sub(MAX_GROUPS);
    if hidden > 0 || digest.more {
        let rest = match (lang, hidden) {
            (MailLang::Ko, 0) => String::from("나머지 알림은 콘솔에서 볼 수 있습니다."),
            (MailLang::Ko, _) => format!("다른 문제 {hidden}가지는 콘솔에서 볼 수 있습니다."),
            (MailLang::En, 0) => String::from("The Console shows the other alerts."),
            (MailLang::En, _) => format!("The Console shows {hidden} more problems."),
        };
        extra.push_str(&cell("padding-top:8px;font-size:13px;line-height:20px;color:#344054", &escape(&rest)));
        text.push_str(&format!("\n{rest}\n"));
    }

    if stay > 0 {
        let known = groups_of(digest.standing);
        if total > 0 {
            extra.push_str(&cell("padding-top:26px;font-size:16px;line-height:24px;font-weight:700;color:#0b1f3a", &escape(&still)));
            text.push_str(&format!("\n{still}\n"));
        }
        let (html, plain) = entries(&known, lang, lang.pick("처음 발견", "First found"));
        extra.push_str(&html);
        text.push_str(&plain);
        let hidden = known.len().saturating_sub(MAX_GROUPS);
        if hidden > 0 {
            let rest = match lang {
                MailLang::Ko => format!("다른 문제 {hidden}가지는 콘솔에서 볼 수 있습니다."),
                MailLang::En => format!("The Console shows {hidden} more problems."),
            };
            extra.push_str(&cell("padding-top:8px;font-size:13px;line-height:20px;color:#344054", &escape(&rest)));
            text.push_str(&format!("\n{rest}\n"));
        }
    }

    let link = is_link(digest.console_url).then_some(digest.console_url);
    let label = lang.pick("콘솔에서 모두 보기", "See all in the Console");
    let notes = [
        lang.pick(
            "바로 받을 알림과 모아서 받을 알림은 콘솔의 설정 > 외부 연동에서 고릅니다.",
            "Choose which alerts arrive at once or in a digest under Settings > Integrations in the Console.",
        )
        .to_string(),
        lang.pick(
            "FDAI는 메일로 비밀번호나 승인을 요청하지 않습니다. 승인은 콘솔에 로그인해서 합니다.",
            "FDAI never asks for a password or an approval by mail. You approve in the Console after signing in.",
        )
        .to_string(),
    ];
    let html = frame(&Frame {
        lang,
        topic: lang.pick("모음 알림", "Alert digest"),
        badge: None,
        title: &title,
        lead: &lead,
        extra: &extra,
        panel: None,
        rows: &[],
        button: link_button(link, label, lang).as_ref(),
        notes: &notes,
    });
    if let Some(url) = link {
        text.push_str(&format!("\n{label}: {url}\n"));
    }
    text.push_str(&format!("\n{}\n", notes.join("\n")));
    let parts: Vec<String> = counts.iter().map(|(tone, count)| format!("{} {count}", tone.label)).collect();
    let subject = match lang {
        MailLang::Ko if total == 0 => format!("[FDAI 모음] {still} - {}", parts.join(", ")),
        MailLang::Ko => format!("[FDAI 모음] 새 알림 {total}{many}건 - {}", parts.join(", ")),
        MailLang::En => format!("[FDAI digest] {title} - {}", parts.join(", ")),
    };
    RenderedMail { subject, text, html }
}

/// Stands in until there are alerts to collect.
#[must_use]
pub fn example_digest_alerts(lang: MailLang) -> Vec<AlertMail<'static>> {
    let storage = super::example_alert(lang);
    let second = AlertMail {
        resource_id: "/subscriptions/example/resourceGroups/rg-example/providers/Microsoft.Storage/storageAccounts/stbackup",
        ..storage
    };
    let backup = AlertMail {
        kind: "backup_job_failure",
        source: "observation_campaign_collectors",
        title: lang.pick("백업 작업 1건이 실패했습니다", "One backup job failed"),
        resource_id: "/subscriptions/example/resourceGroups/rg-example/providers/Microsoft.RecoveryServices/vaults/rsv-example",
        ..storage
    };
    vec![storage, second, backup]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(severity: &'static str, title: &'static str, resource_id: &'static str) -> AlertMail<'static> {
        AlertMail {
            severity,
            title,
            resource_id,
            observed_at: "2026-12-25T15:43:10Z",
            ..AlertMail::default()
        }
    }

    fn digest<'a>(lang: MailLang, alerts: &'a [AlertMail<'a>]) -> DigestMail<'a> {
        DigestMail {
            lang,
            alerts,
            standing: &[],
            more: false,
            since: 1_782_000_000,
            until: 1_782_003_600,
            console_url: "https://console.example.com/operations/live",
        }
    }

    #[test]
    fn the_same_finding_on_many_resources_is_one_entry_and_severe_ones_come_first() {
        let policy = "Azure Policy NonCompliant: Secure transfer should be enabled";
        let alerts = [
            alert("medium", "Slow query", "db-1"),
            alert("high", policy, "a"),
            alert("high", policy, "b"),
            alert("high", policy, "c"),
            alert("high", policy, "d"),
            alert("high", policy, "a"),
        ];
        let mail = render_digest_mail(&digest(MailLang::Ko, &alerts));
        assert_eq!(mail.subject, "[FDAI 모음] 새 알림 6건 - 높음 5, 보통 1");
        assert_eq!(mail.text.matches("Secure transfer should be enabled").count(), 1);
        assert!(mail.text.contains("리소스 4개: a, b, c 외 1개"));
        assert!(mail.text.find("Secure transfer") < mail.text.find("Slow query"));
        assert!(mail.html.contains("콘솔에서 모두 보기") && mail.html.contains("연결 주소: console.example.com<"));
        let en = render_digest_mail(&digest(MailLang::En, &alerts));
        assert_eq!(en.subject, "[FDAI digest] 6 new alerts - High 5, Medium 1");
        assert!(!en.html.chars().any(|c| ('가'..='힣').contains(&c)));
    }

    #[test]
    fn what_stays_has_a_list_of_its_own_and_can_be_the_whole_mail() {
        let (fresh, stays) = ([alert("medium", "Slow query", "db-1")], [alert("high", "Open port", "nsg-1"), alert("high", "Open port", "nsg-2")]);
        let both = render_digest_mail(&DigestMail { standing: &stays, ..digest(MailLang::Ko, &fresh) });
        assert_eq!(both.subject, "[FDAI 모음] 새 알림 1건 - 보통 1");
        assert!(both.text.find("Slow query") < both.text.find("아직 남아 있는 문제 2건"));
        assert!(both.text.contains("리소스 2개: nsg-1, nsg-2") && both.html.contains("처음 발견"));
        let only = render_digest_mail(&DigestMail { standing: &stays, ..digest(MailLang::Ko, &[]) });
        assert_eq!(only.subject, "[FDAI 모음] 아직 남아 있는 문제 2건 - 높음 2");
        assert!(!only.text.contains("새 알림"), "{}", only.text);
        let en = render_digest_mail(&DigestMail { standing: &stays, ..digest(MailLang::En, &[]) });
        assert_eq!(en.subject, "[FDAI digest] 2 problems are still there - High 2");
    }

    #[test]
    fn a_long_digest_stays_short_and_values_stay_text() {
        let titles: Vec<String> = (0..MAX_GROUPS + 4).map(|n| format!("<b>problem {n}</b>")).collect();
        let alerts: Vec<AlertMail<'_>> = titles
            .iter()
            .map(|title| AlertMail { title, ..alert("high", "", "x") })
            .collect();
        let mail = render_digest_mail(&DigestMail { console_url: "/bare", ..digest(MailLang::Ko, &alerts) });
        assert!(mail.text.contains("다른 문제 4가지는"));
        assert!(!mail.html.contains("<b>") && !mail.html.contains("<a "));
        let more = render_digest_mail(&DigestMail { more: true, ..digest(MailLang::Ko, &alerts) });
        assert!(more.subject.contains("19+건"));
    }
}
