// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The look of FDAI's alert mail: one template for the mail Core sends and for the preview that the
//! Console shows in Settings, so the two cannot differ.
//!
//! Mail programs drop style sheets, scripts, and remote pictures, and Outlook on Windows lays out
//! tables only. So every style is inline, nothing is loaded, and every value is escaped.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;
use serde_json::Value;

pub mod chat;
mod digest;
mod levels;
mod service_health;
pub use digest::{example_digest_alerts, render_digest_mail, DigestMail};
pub use levels::{DailySummary, MailLevels, MailTiming, DIGEST_HOURS, RECENT_COUNTS_SQL, SEVERITIES};
pub use service_health::{affected_rows, HealthFacts, ResourceAnswer};

const MAX_SUBJECT_CHARS: usize = 180;
const FONT: &str = "'Segoe UI','Malgun Gothic','Apple SD Gothic Neo',Helvetica,Arial,sans-serif";
const KST_OFFSET_SECS: i64 = 9 * 3600;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MailLang {
    #[default]
    Ko,
    En,
}

impl MailLang {
    /// Anything but English is Korean, the Console's own default.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("en") {
            Self::En
        } else {
            Self::Ko
        }
    }

    #[must_use]
    pub const fn code(self) -> &'static str {
        self.pick("ko", "en")
    }

    const fn pick<'a>(self, ko: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Ko => ko,
            Self::En => en,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AlertMail<'a> {
    pub lang: MailLang,
    pub alert_id: &'a str,
    /// `critical`, `high`, `medium`, or `low`.
    pub severity: &'a str,
    pub kind: &'a str,
    /// The check that raised the alert, such as `azure_policy`.
    pub source: &'a str,
    pub title: &'a str,
    pub summary: &'a str,
    pub resource_id: &'a str,
    pub rule: Option<&'a str>,
    pub observed_at: &'a str,
    /// Maintenance periods and the work of people on this resource, as `change_freeze` lists them.
    pub planned_work: Option<&'a Value>,
    /// The button appears only for an absolute address; a bare path opens nothing from a mailbox.
    pub console_url: &'a str,
}

impl<'a> AlertMail<'a> {
    /// Reads an alert as Core stores it for the Console.
    #[must_use]
    pub fn from_record(record: &'a Value, lang: MailLang, console_url: &'a str) -> Self {
        let text = |key: &str| record[key].as_str().unwrap_or_default();
        Self {
            lang,
            alert_id: text("alert_id"),
            severity: text("severity"),
            kind: text("category"),
            source: text("source_table"),
            title: text("vector"),
            summary: text("observation"),
            resource_id: text("resource"),
            rule: record["recommended_guard"].as_str(),
            observed_at: text("detected_at"),
            planned_work: record.get("planned_work"),
            console_url,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderedMail {
    pub subject: String,
    pub text: String,
    pub html: String,
}

struct Tone {
    label: &'static str,
    badge: &'static str,
    /// Dark enough for white text.
    solid: &'static str,
}

fn tone(severity: &str, lang: MailLang) -> Tone {
    let (label, badge, solid) = match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => (lang.pick("심각", "Critical"), lang.pick("심각도: 심각", "Critical severity"), "#b42318"),
        "high" => (lang.pick("높음", "High"), lang.pick("심각도: 높음", "High severity"), "#b54708"),
        "medium" => (lang.pick("중간", "Medium"), lang.pick("심각도: 중간", "Medium severity"), "#175cd3"),
        _ => (lang.pick("낮음", "Low"), lang.pick("심각도: 낮음", "Low severity"), "#475467"),
    };
    Tone { label, badge, solid }
}

/// Names the check behind an alert in words a reader can look up. An unknown one is shown as it is.
fn source_label(source: &str, lang: MailLang) -> &str {
    match source.trim() {
        "azure_policy" => "Azure Policy",
        "defender_for_cloud" => "Microsoft Defender for Cloud",
        "azure_inventory_observer" | "azure_inventory_observer_easm_sub5m" => {
            lang.pick("Azure 리소스 조회", "Azure resource inventory")
        }
        "azure_log_observer" => lang.pick("Azure 로그", "Azure logs"),
        "observation_campaign_collectors" => lang.pick("FDAI 정기 점검", "FDAI scheduled checks"),
        "mandatory_monitoring_observer" => lang.pick("FDAI 필수 모니터링", "FDAI mandatory monitoring"),
        "aks_outbound_connector" => lang.pick("AKS 클러스터", "AKS cluster"),
        "realtime_ingress:otlp" | "fdai.ingress.otlp" => {
            lang.pick("OpenTelemetry 지표", "OpenTelemetry metrics")
        }
        "temporal_causal_worker" => lang.pick("FDAI 원인 분석", "FDAI cause analysis"),
        "subscription_shield" | "subscription_shield_gateway" | "subscription_shield_watchdog" => {
            lang.pick("FDAI 구독 보호", "FDAI subscription shield")
        }
        "threat_intel_hot_cve" | "threat_intel_hot_cve_api" => {
            lang.pick("취약점 위협 정보", "Vulnerability threat intelligence")
        }
        "alert_mutes" | "alert_reminder" | "daily_summary" => lang.pick("FDAI 알림 설정", "FDAI alert settings"),
        "pantheon_forseti_opa" | "agents" => lang.pick("FDAI 에이전트", "FDAI agents"),
        "pg_direct_access_guard" => lang.pick("데이터베이스 접근 점검", "Database access check"),
        other => other,
    }
}

fn area(kind: &str, lang: MailLang) -> &'static str {
    let kind = kind.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| kind.contains(word));
    if has(&["nsg", "security", "database_direct_access", "vuln", "cve", "shield"]) {
        lang.pick("보안", "Security")
    } else if has(&["cost"]) {
        lang.pick("비용", "Cost")
    } else if has(&["guard", "unauthorized", "policy"]) {
        lang.pick("정책", "Policy")
    } else {
        lang.pick("운영", "Operations")
    }
}

fn type_label(raw: &str, lang: MailLang) -> &str {
    match raw.to_ascii_lowercase().as_str() {
        "storageaccounts" => lang.pick("스토리지 계정", "Storage account"),
        "virtualmachines" => lang.pick("가상 머신", "Virtual machine"),
        "virtualnetworks" => lang.pick("가상 네트워크", "Virtual network"),
        "networksecuritygroups" => lang.pick("네트워크 보안 그룹", "Network security group"),
        "managedclusters" => lang.pick("AKS 클러스터", "AKS cluster"),
        "containerapps" => lang.pick("컨테이너 앱", "Container app"),
        "flexibleservers" => lang.pick("데이터베이스 서버", "Database server"),
        // Key Vault and Recovery Services share this type name.
        "vaults" => lang.pick("자격 증명 모음", "Vault"),
        _ => raw,
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Resource<'a> {
    name: &'a str,
    group: Option<&'a str>,
    kind: Option<&'a str>,
}

/// Reads `<scope>/resource-group/<group>/…/<type>/<name>` and Azure resource IDs. Any other text is
/// shown as it is.
fn resource(id: &str) -> Resource<'_> {
    let id = id.trim();
    let parts: Vec<&str> = id.split('/').filter(|part| !part.is_empty()).collect();
    let marker = parts.iter().position(|part| {
        part.eq_ignore_ascii_case("resource-group") || part.eq_ignore_ascii_case("resourcegroups")
    });
    let Some(marker) = marker else {
        return Resource { name: id, ..Resource::default() };
    };
    let group = parts.get(marker + 1).copied();
    let rest = parts.get(marker + 2..).unwrap_or_default();
    match rest {
        [.., kind, name] => Resource { name, group, kind: Some(kind) },
        _ => Resource { name: group.unwrap_or(id), group: None, kind: None },
    }
}

/// Korea time in a Korean mail and UTC in an English one, always with the zone.
fn time_text(raw: &str, lang: MailLang) -> String {
    let Some(epoch) = parse_rfc3339_epoch_secs(raw) else {
        return raw.trim().to_string();
    };
    epoch_text(epoch, lang)
}

#[must_use]
pub fn epoch_text(epoch: i64, lang: MailLang) -> String {
    let (secs, zone) = match lang {
        MailLang::Ko => (epoch + KST_OFFSET_SECS, "KST"),
        MailLang::En => (epoch, "UTC"),
    };
    let (days, second) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Days since 1970-01-01 to a calendar date, counted in 400-year eras that start on 1 March.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} {zone}",
        second / 3600,
        second % 3600 / 60
    )
}

fn escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\n' => out.push_str("<br>"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// One line without control characters: a line break in a subject could start another mail header.
fn one_line(raw: &str) -> String {
    raw.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `console.example.com` out of a link, so that a reader sees where the button leads.
fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

fn is_link(url: &str) -> bool {
    fdai_contracts::loopback::is_https_or_loopback_http_url(url)
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

struct Panel<'a> {
    caption: &'a str,
    name: &'a str,
    detail: &'a str,
}

struct Button<'a> {
    label: &'a str,
    url: &'a str,
    /// Says where the button leads.
    note: String,
}

fn link_button<'a>(url: Option<&'a str>, label: &'a str, lang: MailLang) -> Option<Button<'a>> {
    url.map(|url| Button {
        label,
        url,
        note: match lang {
            MailLang::Ko => format!("연결 주소: {}", host(url)),
            MailLang::En => format!("Opens {}", host(url)),
        },
    })
}

struct Frame<'a> {
    lang: MailLang,
    /// Right side of the header.
    topic: &'a str,
    /// Words and their background color.
    badge: Option<(&'a str, &'a str)>,
    title: &'a str,
    lead: &'a str,
    /// Finished table rows after the lead. Everything else in a frame is escaped here.
    extra: &'a str,
    panel: Option<Panel<'a>>,
    rows: &'a [(&'a str, String)],
    button: Option<&'a Button<'a>>,
    notes: &'a [String],
}

const TABLE: &str = "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\"";

fn cell(style: &str, inner: &str) -> String {
    format!("<tr><td style=\"padding:0 32px;font-family:{FONT};{style}\">{inner}</td></tr>")
}

fn frame(f: &Frame<'_>) -> String {
    let mut body = f.badge.map_or_else(
        || cell("padding-top:12px;font-size:0;line-height:0", "&nbsp;"),
        |(words, color)| {
            cell(
                "padding-top:28px;font-size:12px;line-height:18px",
                &format!(
                    "<span style=\"display:inline-block;padding:3px 10px;background-color:{color};color:#ffffff;font-weight:700\">{}</span>",
                    escape(words)
                ),
            )
        },
    );
    body.push_str(&cell(
        "padding-top:14px;font-size:22px;line-height:31px;font-weight:700;color:#0b1f3a;word-break:keep-all;overflow-wrap:anywhere",
        &escape(f.title),
    ));
    if !f.lead.is_empty() {
        body.push_str(&cell(
            "padding-top:10px;font-size:15px;line-height:24px;color:#344054;word-break:keep-all;overflow-wrap:anywhere",
            &escape(f.lead),
        ));
    }
    body.push_str(f.extra);
    if let Some(panel) = &f.panel {
        let detail = if panel.detail.is_empty() {
            String::new()
        } else {
            format!(
                "<div style=\"padding-top:2px;font-size:13px;line-height:20px;color:#475467\">{}</div>",
                escape(panel.detail)
            )
        };
        body.push_str(&cell(
            "padding-top:22px",
            &format!(
                "{TABLE} bgcolor=\"#f5f8fc\" style=\"background-color:#f5f8fc;border:1px solid #dbe4f0\"><tr>\
                 <td style=\"padding:14px 18px 15px;font-family:{FONT};word-break:break-word\">\
                 <div style=\"font-size:12px;line-height:18px;color:#5b6b80\">{}</div>\
                 <div style=\"padding-top:3px;font-size:17px;line-height:25px;font-weight:700;color:#0b1f3a\">{}</div>{detail}</td></tr></table>",
                escape(panel.caption),
                escape(panel.name)
            ),
        ));
    }
    if !f.rows.is_empty() {
        let rows: String = f
            .rows
            .iter()
            .enumerate()
            .map(|(at, (label, value))| {
                let line = if at == 0 { "" } else { "border-top:1px solid #e7ebf1;" };
                format!(
                    "<tr><td width=\"92\" valign=\"top\" style=\"padding:10px 12px 10px 0;{line}font-family:{FONT};font-size:13px;line-height:20px;color:#5b6b80\">{}</td>\
                     <td valign=\"top\" style=\"padding:10px 0;{line}font-family:{FONT};font-size:14px;line-height:20px;color:#1d2939;word-break:break-word\">{}</td></tr>",
                    escape(label),
                    escape(value)
                )
            })
            .collect();
        body.push_str(&cell("padding-top:10px", &format!("{TABLE}>{rows}</table>")));
    }
    if let Some(button) = f.button {
        body.push_str(&cell(
            "padding-top:20px",
            &format!(
                "<table role=\"presentation\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\"><tr><td bgcolor=\"#175cd3\" style=\"background-color:#175cd3;padding:12px 24px\">\
                 <a href=\"{}\" target=\"_blank\" rel=\"noopener\" style=\"font-family:{FONT};font-size:14px;line-height:20px;font-weight:700;color:#ffffff;text-decoration:none\">{}</a></td></tr></table>\
                 <div style=\"padding-top:9px;font-size:12px;line-height:18px;color:#5b6b80;word-break:break-word\">{}</div>",
                escape(button.url),
                escape(button.label),
                escape(&button.note)
            ),
        ));
    }
    let notes: String = f
        .notes
        .iter()
        .map(|note| format!("<div style=\"padding-top:4px\">{}</div>", escape(note)))
        .collect();
    // The line that a mailbox shows next to the subject.
    let preheader = [
        f.panel.as_ref().map_or("", |panel| panel.name),
        f.lead,
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" - ");
    format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta name=\"color-scheme\" content=\"light\"><title>{title}</title></head>\
         <body style=\"margin:0;padding:0;background-color:#edf1f6\">\
         <div style=\"display:none;max-height:0;overflow:hidden;mso-hide:all\">{preheader}</div>\
         {TABLE} bgcolor=\"#edf1f6\" style=\"background-color:#edf1f6\">\
         <tr><td align=\"center\" style=\"padding:28px 12px\">\
         <table role=\"presentation\" width=\"600\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" bgcolor=\"#ffffff\" style=\"width:100%;max-width:600px;background-color:#ffffff;border:1px solid #d5dde8;text-align:left\">\
         <tr><td bgcolor=\"#0b1f3a\" style=\"background-color:#0b1f3a;padding:16px 32px\">{TABLE}><tr>\
         <td style=\"font-family:{FONT};font-size:18px;line-height:24px;font-weight:700;letter-spacing:1px;color:#ffffff\">FDAI</td>\
         <td align=\"right\" style=\"font-family:{FONT};font-size:13px;line-height:24px;color:#c3d3ea\">{topic}</td></tr></table></td></tr>\
         {body}\
         <tr><td style=\"padding:28px 0 0;font-size:0;line-height:0\">&nbsp;</td></tr>\
         <tr><td bgcolor=\"#f8fafc\" style=\"padding:14px 32px 18px;background-color:#f8fafc;border-top:1px solid #e7ebf1;font-family:{FONT};font-size:12px;line-height:19px;color:#5b6b80;word-break:keep-all;overflow-wrap:anywhere\">{notes}</td></tr>\
         </table></td></tr></table></body></html>",
        lang = f.lang.code(),
        title = escape(f.title),
        preheader = escape(&preheader),
        topic = escape(f.topic),
    )
}

/// The title to show and the check behind it.
fn headline<'a>(alert: &AlertMail<'a>) -> (String, &'a str) {
    let (title, source) = recorded_headline(alert);
    if service_health::read(alert).is_some() {
        return (title, source);
    }
    let title = chat::plain(alert, None).map_or_else(|| {
        let title = title.trim_start_matches("[shadow]").trim();
        chat::known_title(title, alert.lang).unwrap_or_else(|| title.to_string())
    }, |words| words.title);
    (title, source)
}

/// The same with the title of the record.
fn recorded_headline<'a>(alert: &AlertMail<'a>) -> (String, &'a str) {
    if let Some(health) = service_health::read(alert) {
        return (health.title, alert.source.trim());
    }
    let full = match one_line(alert.title) {
        title if title.is_empty() => one_line(alert.kind),
        title => title,
    };
    // Azure Policy titles start with their verdict, which the first sentence says in plain words.
    match full.strip_prefix("Azure Policy NonCompliant: ") {
        // A policy that Azure gave no name for has only its number here.
        Some(policy) if crate::cross_tenant_auth::is_guid(policy) => (
            chat::policy_title(policy, alert.lang)
                .unwrap_or_else(|| alert.lang.pick("Azure Policy 위반(정책 이름 확인 안 됨)", "Azure Policy violation (policy name unknown)").to_string()),
            "azure_policy",
        ),
        Some(policy) => (policy.to_string(), "azure_policy"),
        None => (full, alert.source.trim()),
    }
}

/// The planned work that this alert may come from, with its end: `New disk (until 14:00) +1`.
fn planned_work(alert: &AlertMail<'_>) -> String {
    let lang = alert.lang;
    let all = alert.planned_work.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let Some(first) = all.first() else { return String::new() };
    let title = one_line(first["title"].as_str().unwrap_or_default());
    let end = first["until_ms"].as_i64().map(|ms| epoch_text(ms / 1000, lang));
    let end = end.map(|at| lang.pick(" (예정된 끝 {})", " (planned end {})").replace("{}", &at)).unwrap_or_default();
    let more = if all.len() > 1 { format!(" +{}", all.len() - 1) } else { String::new() };
    format!("{title}{end}{more}")
}

/// Renders one alert. The same alert always gives the same mail.
#[must_use]
pub fn render_alert_mail(alert: &AlertMail<'_>) -> RenderedMail {
    let lang = alert.lang;
    let tone = tone(alert.severity, lang);
    let (title, source) = headline(alert);
    let summary = alert.summary.trim();
    let repeats = summary.is_empty()
        || summary == alert.title.trim()
        || (!alert.resource_id.trim().is_empty()
            && summary.ends_with(&format!(" on {}", alert.resource_id.trim())));
    // Many findings only repeat "<rule> on <resource>". Say what the check decided instead.
    let health = service_health::read(alert);
    let words = if health.is_some() { None } else { chat::plain(alert, None) };
    let lead = match source {
        _ if health.is_some() => health.as_ref().map_or("", |health| health.lead),
        _ if words.as_ref().is_some_and(|words| !words.lead.is_empty()) => words.as_ref().map_or("", |words| words.lead.as_str()),
        _ if !repeats => summary,
        "azure_policy" => lang.pick(
            "Azure Policy가 이 리소스를 정책 미준수로 판정했습니다.",
            "Azure Policy reports that this resource does not comply with the policy.",
        ),
        "defender_for_cloud" => lang.pick(
            "Microsoft Defender for Cloud가 이 리소스에 보안 조치가 필요하다고 평가했습니다.",
            "Microsoft Defender for Cloud reports that this resource needs a security fix.",
        ),
        _ => "",
    };
    // An Azure event is not a resource. Its rows name what it affects.
    let target = resource(if health.is_some() { "" } else { alert.resource_id });
    let detail = [
        target.kind.map(|kind| type_label(kind, lang)),
        target.group,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let rule = alert.rule.map(str::trim).filter(|_| health.is_none()).unwrap_or_default();
    // Findings name the rule that judged the resource. Other alerts name a guard or an action to take.
    let judged_by_rule = matches!(
        source,
        "azure_policy" | "defender_for_cloud" | "pantheon_forseti_opa"
    ) || alert.kind == "forseti_opa_violation"
        || ["azure-policy.", "defender."].iter().any(|prefix| rule.starts_with(prefix));
    let rule_label = if judged_by_rule {
        lang.pick("규칙", "Rule")
    } else {
        lang.pick("권장 조치", "Suggested action")
    };
    let affected = health.map(|health| health.rows).unwrap_or_default();
    let rows: Vec<(&str, String)> = affected.into_iter().chain([
        (lang.pick("판단 근거", "Reported by"), source_label(source, lang).to_string()),
        (lang.pick("할 일", "To do"), words.as_ref().map(|words| words.todo.clone()).unwrap_or_default()),
        // The code of an action says nothing beside the words.
        (rule_label, if judged_by_rule || words.is_none() { rule.to_string() } else { String::new() }),
        (lang.pick("진행 중인 작업", "Work in progress"), planned_work(alert)),
        (lang.pick("발견 시각", "Found at"), time_text(alert.observed_at, lang)),
        (lang.pick("알림 번호", "Alert ID"), alert.alert_id.to_string()),
    ])
    .filter(|(_, value)| !value.is_empty())
    .collect();
    let link = is_link(alert.console_url).then_some(alert.console_url);
    let button = lang.pick("콘솔에서 확인하기", "Open in the Console");
    let notes = [
        lang.pick(
            "이 FDAI의 알림 수신자로 등록된 주소로 보낸 메일입니다.",
            "You receive this mail because your address is an alert recipient of this FDAI.",
        )
        .to_string(),
        lang.pick(
            "FDAI는 메일로 비밀번호나 승인을 요청하지 않습니다. 승인은 콘솔에 로그인해서 합니다.",
            "FDAI never asks for a password or an approval by mail. You approve in the Console after signing in.",
        )
        .to_string(),
    ];
    let topic = format!("{} {}", area(alert.kind, lang), lang.pick("알림", "alert"));
    let html = frame(&Frame {
        lang,
        topic: &topic,
        badge: Some((tone.badge, tone.solid)),
        title: &title,
        lead,
        extra: "",
        panel: (!target.name.is_empty()).then_some(Panel {
            caption: lang.pick("대상 리소스", "Resource"),
            name: target.name,
            detail: &detail,
        }),
        rows: &rows,
        button: link_button(link, button, lang).as_ref(),
        notes: &notes,
    });
    // The same finding on two resources must not look like one mail sent twice.
    let place = target.group.map(|_| format!(" - {}", one_line(target.name))).unwrap_or_default();
    let subject: String = format!("[FDAI {}] {title}{place}", tone.label)
        .chars()
        .take(MAX_SUBJECT_CHARS)
        .collect();
    let mut text = format!("FDAI {topic}\n[{}] {title}\n", tone.badge);
    if !lead.is_empty() {
        text.push_str(&format!("\n{lead}\n"));
    }
    text.push('\n');
    if !target.name.is_empty() {
        let detail = if detail.is_empty() { String::new() } else { format!(" ({detail})") };
        text.push_str(&format!("{}: {}{detail}\n", lang.pick("대상 리소스", "Resource"), target.name));
    }
    for (label, value) in &rows {
        text.push_str(&format!("{label}: {value}\n"));
    }
    if let Some(url) = link {
        text.push_str(&format!("\n{button}: {url}\n"));
    }
    text.push_str(&format!("\n{}\n", notes.join("\n")));
    RenderedMail { subject, text, html }
}

/// The mail behind "send a test mail". It is in both languages because no alert chose one.
#[must_use]
pub fn render_test_mail() -> RenderedMail {
    let ko = "이 메일을 받았다면 메일 연결이 정상입니다.";
    let en = "If you received this mail, the mail connection works.";
    RenderedMail {
        subject: String::from("[FDAI] 메일 연결 시험 / Mail connection test"),
        text: format!("{ko}\n{en}\n"),
        html: frame(&Frame {
            lang: MailLang::Ko,
            topic: "시험 메일 / Test mail",
            badge: Some(("정상 / OK", "#067647")),
            title: "메일 연결 시험 / Mail connection test",
            lead: &format!("{ko}\n{en}"),
            extra: "",
            panel: None,
            rows: &[],
            button: None,
            notes: &[String::from("FDAI 콘솔의 설정 화면에서 보냈습니다. / Sent from the FDAI Console settings.")],
        }),
    }
}

/// Stands in until the installation has an alert of its own.
#[must_use]
pub const fn example_alert(lang: MailLang) -> AlertMail<'static> {
    AlertMail {
        lang,
        alert_id: "example",
        severity: "high",
        kind: "cloud_security_posture_drift",
        source: "azure_policy",
        title: lang.pick(
            "스토리지 계정이 암호화되지 않은 연결을 허용합니다",
            "The storage account accepts unencrypted connections",
        ),
        summary: lang.pick(
            "보안 전송이 꺼져 있어 HTTP로도 접속할 수 있습니다.",
            "Secure transfer is off, so HTTP connections are possible.",
        ),
        resource_id: "/subscriptions/example/resourceGroups/rg-example/providers/Microsoft.Storage/storageAccounts/stexample",
        rule: Some("azure-policy.secure-transfer"),
        observed_at: "2026-01-01T00:00:00Z",
        planned_work: None,
        console_url: "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REF: &str = "scope-0123/resource-group/rg-app/microsoft.storage/storageaccounts/stapp01";

    fn alert(lang: MailLang) -> AlertMail<'static> {
        AlertMail {
            lang,
            alert_id: "abc123",
            severity: "high",
            kind: "cloud_security_posture_drift",
            source: "azure_policy",
            title: "Azure Policy NonCompliant: Secure transfer should be enabled",
            summary: "azure-policy.1 on scope-0123/resource-group/rg-app/microsoft.storage/storageaccounts/stapp01",
            resource_id: REF,
            rule: Some("azure-policy.1"),
            observed_at: "2026-12-25T15:43:10Z",
            planned_work: None,
            console_url: "https://console.example.com/operations/vulnerability-risk?alert=abc123",
        }
    }

    #[test]
    fn an_alert_reads_as_a_short_mail_in_the_chosen_language() {
        let ko = render_alert_mail(&alert(MailLang::Ko));
        assert_eq!(ko.subject, "[FDAI 높음] Secure transfer should be enabled - stapp01");
        for expected in ["stapp01", "스토리지 계정", "rg-app", "2026-12-26 00:43 KST", "콘솔에서 확인하기", "abc123", "정책 미준수로 판정"] {
            assert!(ko.html.contains(expected) && ko.text.contains(expected), "{expected}");
        }
        assert!(!ko.html.contains("scope-0123"), "the raw path only repeats the table");
        assert!(ko.html.contains("연결 주소: console.example.com<"));
        let en = render_alert_mail(&alert(MailLang::En));
        assert_eq!(en.subject, "[FDAI High] Secure transfer should be enabled - stapp01");
        assert!(en.text.contains("2026-12-25 15:43 UTC"));
        let hangul = |s: &str| s.chars().any(|c| ('가'..='힣').contains(&c));
        assert!(!hangul(&en.html) && !hangul(&en.text) && !hangul(&en.subject));
        assert_eq!(en, render_alert_mail(&alert(MailLang::En)));
    }

    #[test]
    fn work_in_progress_is_named_with_its_end() {
        let work = serde_json::json!([
            {"window_id": "chg-1", "title": "New disk", "kind": "work", "until_ms": 1_700_000_000_000_i64},
            {"window_id": "win-1", "title": "Patch day", "kind": "maintenance", "until_ms": null}]);
        let of = |lang| AlertMail { planned_work: Some(&work), ..alert(lang) };
        let mail = render_alert_mail(&of(MailLang::Ko));
        assert!(mail.text.contains("진행 중인 작업: New disk (예정된 끝 2023-11-15 07:13 KST) +1"), "{}", mail.text);
        assert!(render_alert_mail(&of(MailLang::En)).html.contains("Work in progress"));
        let none = serde_json::json!([]);
        let quiet = render_alert_mail(&AlertMail { planned_work: Some(&none), ..alert(MailLang::En) });
        assert_eq!(quiet, render_alert_mail(&alert(MailLang::En)));
        let card = chat::teams_card(&chat::ChatAlert::of_alert(&of(MailLang::En), None, chat::Reach::Unknown)).to_string();
        assert!(card.contains("New disk (planned end 2023-11-14 22:13 UTC) +1"), "{card}");
    }

    #[test]
    fn values_cannot_add_markup_headers_or_links() {
        let hostile = AlertMail {
            title: "a\r\nBcc: x@example.com <img src=x>",
            summary: "<script>1</script>\nnext",
            rule: Some("\"onclick='1'"),
            console_url: "javascript:alert(1)",
            ..alert(MailLang::En)
        };
        let mail = render_alert_mail(&hostile);
        assert!(!mail.subject.contains(['\r', '\n']));
        assert!(!mail.html.contains("<script") && !mail.html.contains("<img") && !mail.html.contains("<a "));
        assert!(mail.html.contains("&lt;script&gt;1&lt;/script&gt;<br>next"));
        assert!(mail.html.contains("&quot;onclick=&#39;1&#39;"));
        for url in ["/operations/live?alert=1", "http://console.example.com/", "https://x.example.com/\" a"] {
            let mail = render_alert_mail(&AlertMail { console_url: url, ..alert(MailLang::Ko) });
            assert!(!mail.html.contains("<a ") && !mail.text.contains(url), "{url}");
        }
    }

    #[test]
    fn unusual_values_are_shown_as_they_are() {
        assert_eq!(resource("cluster-a"), Resource { name: "cluster-a", ..Resource::default() });
        assert_eq!(resource("ns/pod-1").name, "ns/pod-1");
        assert_eq!(source_label("new_check", MailLang::Ko), "new_check");
        let spoken = render_alert_mail(&AlertMail { summary: "Up 40%", ..alert(MailLang::Ko) });
        assert!(spoken.text.contains("Up 40%") && !spoken.text.contains("미준수로 판정"));
        let cost = render_alert_mail(&AlertMail {
            source: "observation_campaign_collectors",
            title: "Cost jumped",
            rule: Some("azure_budget_anomaly_alert"),
            ..alert(MailLang::Ko)
        });
        assert!(cost.text.contains("\n권장 조치: azure_budget_anomaly_alert\n"));
        assert_eq!(resource("/subscriptions/s/resourceGroups/rg-a").name, "rg-a");
        assert_eq!(time_text("yesterday", MailLang::Ko), "yesterday");
        assert_eq!(time_text("2024-02-28T20:00:00Z", MailLang::Ko), "2024-02-29 05:00 KST");
        let empty = render_alert_mail(&AlertMail { kind: "k", ..AlertMail::default() });
        assert_eq!(empty.subject, "[FDAI 낮음] k");
        assert_eq!(MailLang::parse("fr"), MailLang::Ko);
    }
}
