//! On-premises Exchange Server & IIS HTTP intrusion detector.
//!
//! Detects:
//! - ProxyLogon (CVE-2021-26855 / 26857 / 26858 / 27065)
//! - ProxyShell (CVE-2021-34473 / 34523 / 31207)
//! - ProxyNotShell & OWASSRF (CVE-2022-41040 / 41082 / 41080)
//! - IIS/Exchange webshell access & known webshell clients
//! - Exchange Admin Cmdlet abuse (PST export, OAB injection, BEC InboxRule/TransportRule)
//! - OWA / EWS / ActiveSync / SMTP auth spray & bulk outbound mail harvest
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use crate::detectors::active_directory::{make_finding, non_empty, truncate_one_line};
use crate::model::{ForensicFinding, LogDomain, OnPremEvent, Severity};

const HTTP_401_SPRAY_THRESHOLD: u32 = 15;
const MAIL_BULK_SEND_THRESHOLD: u32 = 50;
const MAX_TRACKED_KEYS: usize = 32_768;

/// Known legitimate Exchange `.aspx` filenames under `/owa/auth/` or `/ecp/` that should not be
/// flagged as webshells on standard GET/POST login traffic.
const KNOWN_BENIGN_EXCHANGE_ASPX: &[&str] = &[
    "/owa/auth/logon.aspx",
    "/owa/auth/logoff.aspx",
    "/owa/auth/errorfe.aspx",
    "/owa/auth/expiredpassword.aspx",
    "/owa/auth/frowny.aspx",
    "/owa/auth/signout.aspx",
    "/owa/auth/outlookcn.aspx",
    "/owa/default.aspx",
    "/ecp/default.aspx",
    "/ecp/login.aspx",
    "/ecp/errorfe.aspx",
];

#[derive(Default)]
pub struct ExchangeDetector {
    ip_401_counts: BTreeMap<String, u32>,
    ip_401_alerted: BTreeSet<String>,
    sender_outbound_counts: BTreeMap<String, u32>,
    sender_bulk_alerted: BTreeSet<String>,
}

impl ExchangeDetector {
    pub fn evaluate(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        // 1. HTTP / IIS / HttpProxy exploit & webshell checks
        if !ev.http_uri.is_empty() || !ev.http_query.is_empty() || ev.domain == Some(LogDomain::IisW3c) {
            self.check_http_exploits(ev, out);
            self.check_webshell_access(ev, out);
            self.check_http_auth_spray(ev, out);
        }

        // 2. Exchange CmdletInfra / PowerShell / Audit checks
        self.check_exchange_cmdlets(ev, out);

        // 3. Exchange MessageTracking bulk send / external forwarding checks
        self.check_message_tracking(ev, out);
    }

    fn check_http_exploits(&self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let uri = ev.http_uri.to_ascii_lowercase();
        let query = ev.http_query.to_ascii_lowercase();
        let full = format!("{uri}?{query} {}", ev.raw_excerpt.to_ascii_lowercase());
        let status_label = ev
            .http_status
            .map(|s| format!("HTTP {s} {}", ev.http_method))
            .unwrap_or_else(|| ev.http_method.clone());

        let status_code = ev.http_status.unwrap_or(0);
        let exploit_sev = if (400..500).contains(&status_code) {
            Severity::Low
        } else if (300..400).contains(&status_code) {
            Severity::Medium
        } else {
            Severity::Critical
        };

        // ProxyLogon (CVE-2021-26855 / 26857 / 26858 / 27065)
        let is_proxylogon = full.contains("x-anonresource-backend")
            || full.contains("x-beresource=")
            || (uri.contains("/ecp/")
                && (uri.contains("ddiservice.svc/setobject")
                    || uri.ends_with("/y.js")
                    || (uri.ends_with(".js") && full.contains("x-anonresource"))
                    || full.contains("a=~")));
        if is_proxylogon {
            out.push(make_finding(
                ev,
                "EXCH-PROXYLOGON-001",
                LogDomain::ExchangeServer,
                exploit_sev,
                status_label.clone(),
                format!("{} {}", ev.http_method, ev.http_uri),
                format!(
                    "ProxyLogon SSRF/RCE exploit indicator from `{}` against `{}` (status: {status_label}).",
                    non_empty(&ev.source_ip, "unknown"),
                    ev.http_uri
                ),
                format!(
                    "출발지 IP `{}`에서 Exchange ProxyLogon(CVE-2021-26855/27065) SSRF/RCE 공격 패턴이 탐지되었습니다(경로: `{}`, 응답: {status_label}).",
                    non_empty(&ev.source_ip, "unknown"),
                    ev.http_uri
                ),
            ));
            return;
        }

        // ProxyNotShell & OWASSRF (CVE-2022-41040 / 41082 / 41080)
        let is_owassrf = uri.contains("/owa/") && uri.contains("mastermailbox") && uri.contains("powershell");
        let is_proxynotshell = uri.contains("/autodiscover/autodiscover.json")
            && (full.contains("powershell") || query.contains("powershell"))
            && (query.contains("email=") || uri.contains('@') || query.contains("@"));
        if is_owassrf || is_proxynotshell {
            out.push(make_finding(
                ev,
                "EXCH-PROXYNOTSHELL-003",
                LogDomain::ExchangeServer,
                exploit_sev,
                status_label.clone(),
                format!("{} {}", ev.http_method, ev.http_uri),
                format!(
                    "ProxyNotShell / OWASSRF exploit indicator from `{}` targeting `{}` (query: `{}`).",
                    non_empty(&ev.source_ip, "unknown"),
                    ev.http_uri,
                    truncate_one_line(&ev.http_query, 140)
                ),
                format!(
                    "출발지 IP `{}`에서 Exchange ProxyNotShell / OWASSRF(CVE-2022-41040/41082) 원격 PowerShell 공격이 탐지되었습니다(경로: `{}`).",
                    non_empty(&ev.source_ip, "unknown"),
                    ev.http_uri
                ),
            ));
            return;
        }

        // ProxyShell (CVE-2021-34473 / 34523 / 31207)
        let is_proxyshell = (uri.contains("/autodiscover/autodiscover.json")
            && (uri.contains('@')
                || query.contains("/mapi/nspi")
                || query.contains("/ews/")
                || query.contains("autodiscover/autodiscover.json")
                || query.contains("x-rps-cat")))
            || full.contains("x-rps-cat=");
        if is_proxyshell {
            out.push(make_finding(
                ev,
                "EXCH-PROXYSHELL-002",
                LogDomain::ExchangeServer,
                exploit_sev,
                status_label,
                format!("{} {}", ev.http_method, ev.http_uri),
                format!(
                    "ProxyShell exploit chain indicator from `{}` targeting `{}` (query: `{}`).",
                    non_empty(&ev.source_ip, "unknown"),
                    ev.http_uri,
                    truncate_one_line(&ev.http_query, 140)
                ),
                format!(
                    "출발지 IP `{}`에서 Exchange ProxyShell(CVE-2021-34473/34523/31207) 경로 우회 공격이 탐지되었습니다(경로: `{}`).",
                    non_empty(&ev.source_ip, "unknown"),
                    ev.http_uri
                ),
            ));
        }
    }

    fn check_webshell_access(&self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let uri = ev.http_uri.to_ascii_lowercase();
        let query = ev.http_query.to_ascii_lowercase();
        let ua = ev.user_agent.to_ascii_lowercase();
        let method = ev.http_method.to_ascii_uppercase();
        let status = ev.http_status.unwrap_or(0);

        let is_script_ext = uri.ends_with(".aspx") || uri.ends_with(".ashx") || uri.ends_with(".asmx");
        if !is_script_ext {
            return;
        }
        if KNOWN_BENIGN_EXCHANGE_ASPX.iter().any(|&known| uri == known) {
            return;
        }

        let file_name = uri.rsplit('/').next().unwrap_or("");

        let in_high_risk_dir = uri.starts_with("/owa/auth/")
            || uri.starts_with("/aspnet_client/")
            || uri.starts_with("/ecp/auth/")
            || uri.starts_with("/owa/auth/current/");

        let in_drop_or_upload_dir = uri.contains("/uploads/")
            || uri.contains("/upload/")
            || uri.contains("/temp/")
            || uri.contains("/tmp/")
            || uri.contains("/images/")
            || uri.contains("/img/")
            || uri.contains("/files/")
            || uri.contains("/wp-content/uploads/");

        // Match exact path-segment filenames so legitimate business pages like
        // `find-pw-cjone.aspx` or `EventZone.aspx` are never false-positived by `one.aspx`.
        let known_shell_name = matches!(
            file_name,
            "erroree.aspx"
                | "shell.aspx"
                | "cmd.aspx"
                | "webshell.aspx"
                | "one.aspx"
                | "sup.aspx"
                | "outlooken.aspx"
                | "discover.aspx"
                | "c99.aspx"
                | "r57.aspx"
                | "b374k.aspx"
                | "chopper.aspx"
                | "ant.aspx"
                | "godzilla.aspx"
                | "behinder.aspx"
        ) || uri.contains("/aspnet_client/system_web/")
            || file_name.contains("webshell");

        let webshell_tool_ua = ua.contains("antsword")
            || ua.contains("godzilla")
            || ua.contains("behinder")
            || ua.contains("chinachopper");

        let generic_script_ua = ua.contains("python-requests")
            || ua.contains("curl/")
            || ua.contains("go-http-client");

        let exchange_client_post = ua.contains("exchangeservicesclient")
            && method == "POST"
            && (uri.contains("/owa/") || uri.contains("/ecp/") || uri.contains("/ews/"));

        let has_exec_query = query.contains("cmd=")
            || query.contains("exec=")
            || query.contains("command=")
            || query.contains("powershell")
            || query.contains("whoami")
            || query.contains("eval(");

        let suspicious_ua_hit = (webshell_tool_ua && (status == 200 || method == "POST"))
            || (exchange_client_post && status == 200)
            || (generic_script_ua
                && (status == 200 || method == "POST")
                && (in_high_risk_dir
                    || in_drop_or_upload_dir
                    || (method == "POST" && has_exec_query)));

        let high_risk_dir_hit = in_high_risk_dir && (status == 200 || method == "POST");

        if high_risk_dir_hit || known_shell_name || suspicious_ua_hit {
            let sev = if high_risk_dir_hit
                || (known_shell_name && (status == 200 || method == "POST"))
                || (webshell_tool_ua && status == 200)
            {
                Severity::Critical
            } else if (known_shell_name && (300..400).contains(&status)) || suspicious_ua_hit {
                Severity::High
            } else {
                // 4xx probes for known webshell filenames (file not present)
                Severity::Medium
            };
            out.push(make_finding(
                ev,
                "EXCH-WEBSHELL-004",
                LogDomain::IisW3c,
                sev,
                format!("HTTP {status} {method}"),
                ev.http_uri.clone(),
                format!(
                    "Suspected IIS/Exchange webshell request `{method} {}` (HTTP {status}) from `{}` (UA: `{}`).",
                    ev.http_uri,
                    non_empty(&ev.source_ip, "unknown"),
                    truncate_one_line(&ev.user_agent, 80)
                ),
                format!(
                    "출발지 IP `{}`가 의심 웹셸 경로(`{method} {}`, HTTP {status})에 접근했습니다(User-Agent: `{}`). 해당 `.aspx` 파일 존재 및 생성 시각을 즉시 확인하세요.",
                    non_empty(&ev.source_ip, "unknown"),
                    ev.http_uri,
                    truncate_one_line(&ev.user_agent, 80)
                ),
            ));
        }
    }

    fn check_http_auth_spray(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        if ev.http_status != Some(401) {
            return;
        }
        let uri = ev.http_uri.to_ascii_lowercase();
        let is_auth_ep = uri.contains("/ews/")
            || uri.contains("/owa/")
            || uri.contains("/microsoft-server-activesync")
            || uri.contains("/mapi/")
            || uri.contains("/autodiscover/")
            || uri.contains("/rpc/rpcproxy.dll");
        if !is_auth_ep {
            return;
        }
        let ip = ev.source_ip.trim();
        if ip.is_empty() || ip == "-" || ip == "127.0.0.1" {
            return;
        }
        if self.ip_401_counts.len() < MAX_TRACKED_KEYS {
            *self.ip_401_counts.entry(ip.to_string()).or_insert(0) += 1;
        }
        let count = self.ip_401_counts.get(ip).copied().unwrap_or(0);
        if count >= HTTP_401_SPRAY_THRESHOLD && self.ip_401_alerted.insert(ip.to_string()) {
            out.push(make_finding(
                ev,
                "EXCH-SPRAY-HARVEST-006",
                LogDomain::ExchangeServer,
                Severity::High,
                format!("HTTP 401 Burst ({count}x)"),
                ev.http_uri.clone(),
                format!(
                    "Source IP `{ip}` generated {count}+ HTTP 401 authentication failures against Exchange endpoint `{}`.",
                    ev.http_uri
                ),
                format!(
                    "출발지 IP `{ip}`에서 Exchange 인증 엔드포인트(`{}`)에 {count}회 이상 HTTP 401 인증 실패(패스워드 스프레이)가 집중 발생했습니다.",
                    ev.http_uri
                ),
            ));
        }
    }

    fn check_exchange_cmdlets(&self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let text = format!("{} {}", ev.command_line, ev.raw_excerpt).to_ascii_lowercase();
        if text.len() < 10 {
            return;
        }

        let is_mailbox_export = text.contains("new-mailboxexportrequest");
        let is_oab_webshell = text.contains("set-oabvirtualdirectory")
            && (text.contains("<script") || text.contains("externalurl") || text.contains("eval(") || text.contains("jscript"));
        let is_role_abuse = text.contains("new-managementroleassignment")
            && (text.contains("mailbox import export") || text.contains("applicationimpersonation"));
        let is_mailbox_perm = text.contains("add-mailboxpermission") && text.contains("fullaccess")
            || text.contains("add-adpermission") && (text.contains("receive-as") || text.contains("send-as"));
        let is_bec_rule = (text.contains("new-inboxrule") || text.contains("set-inboxrule"))
            && (text.contains("forwardto")
                || text.contains("redirectto")
                || text.contains("deletemessage")
                || text.contains("markasread")
                || text.contains("rss feeds")
                || text.contains("conversation history"))
            || (text.contains("new-transportrule") && (text.contains("blindcopyto") || text.contains("redirectmessageto")));

        if !(is_mailbox_export || is_oab_webshell || is_role_abuse || is_mailbox_perm || is_bec_rule) {
            return;
        }

        let label = if is_oab_webshell {
            "Set-OabVirtualDirectory (Webshell)"
        } else if is_mailbox_export {
            "New-MailboxExportRequest (PST/Webshell)"
        } else if is_role_abuse {
            "New-ManagementRoleAssignment"
        } else if is_bec_rule {
            "InboxRule / TransportRule (BEC)"
        } else {
            "Add-MailboxPermission / ADPermission"
        };

        out.push(make_finding(
            ev,
            "EXCH-CMDLET-EXFIL-005",
            LogDomain::ExchangeServer,
            Severity::Critical,
            label.to_string(),
            non_empty(&ev.target_user, &ev.target_object).to_string(),
            format!(
                "High-risk Exchange cmdlet `{label}` executed by `{}`: `{}`",
                non_empty(ev.effective_actor(), "unknown"),
                truncate_one_line(&ev.command_line, 180)
            ),
            format!(
                "`{}` 계정이 고위험 Exchange 명령(`{label}`)을 실행했습니다: `{}`. 사서함 PST 반출, 웹셸 주입, 또는 메일 은닉/자동전달(BEC) 여부를 즉시 점검하세요.",
                non_empty(ev.effective_actor(), "unknown"),
                truncate_one_line(&ev.command_line, 180)
            ),
        ));
    }

    fn check_message_tracking(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let event_type = ev
            .field_ci("event-id")
            .unwrap_or("")
            .to_ascii_uppercase();
        if event_type != "SEND" && event_type != "RECEIVE" {
            return;
        }
        let sender = ev
            .field_ci("sender-address")
            .unwrap_or(&ev.actor)
            .trim()
            .to_ascii_lowercase();
        if sender.is_empty() || sender == "-" || sender.starts_with("microsoftexchange") {
            return;
        }
        if self.sender_outbound_counts.len() < MAX_TRACKED_KEYS {
            *self.sender_outbound_counts.entry(sender.clone()).or_insert(0) += 1;
        }
        let count = self.sender_outbound_counts.get(&sender).copied().unwrap_or(0);
        if count >= MAIL_BULK_SEND_THRESHOLD && self.sender_bulk_alerted.insert(sender.clone()) {
            out.push(make_finding(
                ev,
                "EXCH-SPRAY-HARVEST-006",
                LogDomain::ExchangeServer,
                Severity::High,
                format!("MessageTracking Bulk ({count}+)"),
                sender.clone(),
                format!(
                    "Mailbox `{sender}` generated {count}+ Exchange MessageTracking `{event_type}` events (bulk mail exfiltration or spam hijack)."
                ),
                format!(
                    "`{sender}` 사서함에서 Exchange MessageTracking `{event_type}` 이벤트가 {count}건 이상 급증했습니다. 계정 탈취 후 대량 메일 유출 또는 스팸 발송 여부를 확인하세요."
                ),
            ));
        }
    }
}
