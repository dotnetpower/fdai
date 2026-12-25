//! The look of FDAI's alert mail: one template for the mail Core sends and for the preview that the
//! Console shows in Settings, so the two cannot differ.
//!
//! Mail programs drop style sheets, scripts, and remote pictures, and Outlook on Windows lays out
//! tables only. So every style is inline, nothing is loaded, and every value is escaped.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;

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
    pub title: &'a str,
    pub summary: &'a str,
    pub resource_id: &'a str,
    pub rule: Option<&'a str>,
    pub observed_at: &'a str,
    /// The button appears only for an absolute address; a bare path opens nothing from a mailbox.
    pub console_url: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedMail {
    pub subject: String,
    pub text: String,
    pub html: String,
}

struct Tone {
    label: &'static str,
    /// Dark enough for white text.
    solid: &'static str,
    soft: &'static str,
}

fn tone(severity: &str, lang: MailLang) -> Tone {
    let (label, solid, soft) = match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => (lang.pick("심각", "Critical"), "#b42318", "#fef3f2"),
        "high" => (lang.pick("높음", "High"), "#b54708", "#fffaeb"),
        "medium" => (lang.pick("보통", "Medium"), "#175cd3", "#eff8ff"),
        _ => (lang.pick("낮음", "Low"), "#475467", "#f2f4f7"),
    };
    Tone { label, solid, soft }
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
        "vaults" => lang.pick("키 자격 증명 모음", "Key vault"),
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

fn is_link(url: &str) -> bool {
    fdai_contracts::loopback::is_https_or_loopback_http_url(url)
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

struct Frame<'a> {
    lang: MailLang,
    solid: &'a str,
    soft: &'a str,
    badge: &'a str,
    eyebrow: &'a str,
    title: &'a str,
    lead: &'a str,
    rows: &'a [(&'a str, String)],
    button: Option<(&'a str, &'a str)>,
    notes: &'a [String],
}

fn frame(f: &Frame<'_>) -> String {
    let cell = |style: &str, inner: &str| {
        format!("<tr><td style=\"padding:0 28px;font-family:{FONT};{style}\">{inner}</td></tr>")
    };
    let mut body = cell(
        "padding-top:26px;font-size:13px;line-height:20px;color:#475467",
        &format!(
            "<span style=\"display:inline-block;padding:2px 10px;background-color:{};color:{};font-weight:700\">{}</span>&nbsp;&nbsp;{}",
            f.soft, f.solid, escape(f.badge), escape(f.eyebrow)
        ),
    );
    body.push_str(&cell(
        "padding-top:12px;font-size:20px;line-height:29px;font-weight:700;color:#101828;word-break:break-word",
        &escape(f.title),
    ));
    if !f.lead.is_empty() {
        body.push_str(&cell(
            "padding-top:10px;font-size:14px;line-height:22px;color:#344054;word-break:break-word",
            &escape(f.lead),
        ));
    }
    if !f.rows.is_empty() {
        let rows: String = f
            .rows
            .iter()
            .map(|(label, value)| {
                format!(
                    "<tr><td width=\"96\" valign=\"top\" style=\"padding:10px 12px 10px 0;border-top:1px solid #eaecf0;font-family:{FONT};font-size:13px;line-height:20px;color:#667085\">{}</td>\
                     <td valign=\"top\" style=\"padding:10px 0;border-top:1px solid #eaecf0;font-family:{FONT};font-size:14px;line-height:20px;color:#101828;word-break:break-word\">{}</td></tr>",
                    escape(label),
                    escape(value)
                )
            })
            .collect();
        body.push_str(&cell(
            "padding-top:20px",
            &format!("<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\">{rows}</table>"),
        ));
    }
    if let Some((label, url)) = f.button {
        body.push_str(&cell(
            "padding-top:18px",
            &format!(
                "<table role=\"presentation\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\"><tr><td bgcolor=\"#175cd3\" style=\"background-color:#175cd3;padding:11px 20px\">\
                 <a href=\"{}\" target=\"_blank\" rel=\"noopener\" style=\"font-family:{FONT};font-size:14px;line-height:20px;font-weight:700;color:#ffffff;text-decoration:none\">{}</a></td></tr></table>",
                escape(url),
                escape(label)
            ),
        ));
    }
    let notes: String = f
        .notes
        .iter()
        .map(|note| format!("<div>{}</div>", escape(note)))
        .collect();
    let preheader = if f.lead.is_empty() {
        f.rows.first().map_or("", |(_, value)| value.as_str())
    } else {
        f.lead
    };
    format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta name=\"color-scheme\" content=\"light\"><title>{title}</title></head>\
         <body style=\"margin:0;padding:0;background-color:#f2f4f7\">\
         <div style=\"display:none;max-height:0;overflow:hidden;mso-hide:all\">{preheader}</div>\
         <table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" bgcolor=\"#f2f4f7\" style=\"background-color:#f2f4f7\">\
         <tr><td align=\"center\" style=\"padding:24px 12px\">\
         <table role=\"presentation\" width=\"600\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" bgcolor=\"#ffffff\" style=\"width:100%;max-width:600px;background-color:#ffffff;border:1px solid #e4e7ec;text-align:left\">\
         <tr><td height=\"4\" bgcolor=\"{solid}\" style=\"height:4px;line-height:4px;font-size:0;background-color:{solid}\">&nbsp;</td></tr>\
         {body}\
         <tr><td style=\"padding:24px 28px 22px;font-family:{FONT};font-size:12px;line-height:19px;color:#667085;word-break:break-word\">{notes}</td></tr>\
         </table></td></tr></table></body></html>",
        lang = f.lang.code(),
        title = escape(f.title),
        preheader = escape(preheader),
        solid = f.solid,
    )
}

/// Renders one alert. The same alert always gives the same mail.
#[must_use]
pub fn render_alert_mail(alert: &AlertMail<'_>) -> RenderedMail {
    let lang = alert.lang;
    let tone = tone(alert.severity, lang);
    let title = match one_line(alert.title) {
        title if title.is_empty() => one_line(alert.kind),
        title => title,
    };
    let summary = alert.summary.trim();
    // Many findings only repeat "<rule> on <resource>", which the table already says.
    let lead = if summary == alert.title.trim()
        || (!alert.resource_id.trim().is_empty()
            && summary.ends_with(&format!(" on {}", alert.resource_id.trim())))
    {
        ""
    } else {
        summary
    };
    let target = resource(alert.resource_id);
    let rule = alert.rule.map(str::trim).unwrap_or_default();
    let rows: Vec<(&str, String)> = [
        (lang.pick("대상", "Resource"), target.name.to_string()),
        (
            lang.pick("종류", "Type"),
            target.kind.map(|kind| type_label(kind, lang).to_string()).unwrap_or_default(),
        ),
        (
            lang.pick("리소스 그룹", "Resource group"),
            target.group.unwrap_or_default().to_string(),
        ),
        (lang.pick("발견 시각", "Found at"), time_text(alert.observed_at, lang)),
        (lang.pick("관련 규칙", "Rule"), rule.to_string()),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .collect();
    let link = is_link(alert.console_url).then_some(alert.console_url);
    let notes = [
        lang.pick(
            "이 메일은 알림 전용입니다. 자세한 내용 확인과 승인은 FDAI 콘솔에서 합니다.",
            "This mail only informs you. Details and approvals are in the FDAI Console.",
        )
        .to_string(),
        format!(
            "{} {} · {}",
            lang.pick("알림 번호", "Alert"),
            alert.alert_id,
            alert.kind
        ),
    ];
    let area = area(alert.kind, lang);
    let html = frame(&Frame {
        lang,
        solid: tone.solid,
        soft: tone.soft,
        badge: tone.label,
        eyebrow: &format!("{area} {}", lang.pick("알림", "alert")),
        title: &title,
        lead,
        rows: &rows,
        button: link.map(|url| (lang.pick("콘솔에서 확인하기", "Open in the Console"), url)),
        notes: &notes,
    });
    let subject: String = format!("[FDAI {}] {title}", tone.label)
        .chars()
        .take(MAX_SUBJECT_CHARS)
        .collect();
    let mut text = format!("[{}] {title}\n", tone.label);
    if !lead.is_empty() {
        text.push_str(&format!("\n{lead}\n"));
    }
    text.push('\n');
    for (label, value) in &rows {
        text.push_str(&format!("{label}: {value}\n"));
    }
    if let Some(url) = link {
        text.push_str(&format!("\n{}: {url}\n", lang.pick("콘솔에서 확인하기", "Open in the Console")));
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
            solid: "#067647",
            soft: "#ecfdf3",
            badge: "시험 / Test",
            eyebrow: "FDAI",
            title: "메일 연결 시험 / Mail connection test",
            lead: &format!("{ko}\n{en}"),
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
            title: "Secure transfer should be enabled",
            summary: "azure-policy.1 on scope-0123/resource-group/rg-app/microsoft.storage/storageaccounts/stapp01",
            resource_id: REF,
            rule: Some("azure-policy.1"),
            observed_at: "2026-12-25T15:43:10Z",
            console_url: "https://console.example.com/operations/vulnerability-risk?alert=abc123",
        }
    }

    #[test]
    fn an_alert_reads_as_a_short_mail_in_the_chosen_language() {
        let ko = render_alert_mail(&alert(MailLang::Ko));
        assert_eq!(ko.subject, "[FDAI 높음] Secure transfer should be enabled");
        for expected in ["stapp01", "스토리지 계정", "rg-app", "2026-12-26 00:43 KST", "콘솔에서 확인하기", "abc123"] {
            assert!(ko.html.contains(expected) && ko.text.contains(expected), "{expected}");
        }
        assert!(!ko.html.contains("scope-0123"), "the raw path only repeats the table");
        let en = render_alert_mail(&alert(MailLang::En));
        assert_eq!(en.subject, "[FDAI High] Secure transfer should be enabled");
        assert!(en.text.contains("2026-12-25 15:43 UTC"));
        let hangul = |s: &str| s.chars().any(|c| ('가'..='힣').contains(&c));
        assert!(!hangul(&en.html) && !hangul(&en.text) && !hangul(&en.subject));
        assert_eq!(en, render_alert_mail(&alert(MailLang::En)));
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
        assert_eq!(resource("/subscriptions/s/resourceGroups/rg-a").name, "rg-a");
        assert_eq!(time_text("yesterday", MailLang::Ko), "yesterday");
        assert_eq!(time_text("2024-02-28T20:00:00Z", MailLang::Ko), "2024-02-29 05:00 KST");
        let empty = render_alert_mail(&AlertMail { kind: "k", ..AlertMail::default() });
        assert_eq!(empty.subject, "[FDAI 낮음] k");
        assert_eq!(MailLang::parse("fr"), MailLang::Ko);
    }
}
