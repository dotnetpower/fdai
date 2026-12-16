//! Active Directory, Domain Controller, Kerberos/NTLM, and ADCS intrusion detector.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{ForensicFinding, LogDomain, OnPremEvent, Severity};
use crate::rules_catalog::lookup_rule;
use crate::time_util::unix_ms_to_iso_utc;

const SPRAY_DISTINCT_USERS_THRESHOLD: usize = 5;
const BRUTE_FORCE_FAIL_THRESHOLD: u32 = 10;
const KERBEROAST_BURST_SPNS_THRESHOLD: usize = 3;
const MAX_TRACKED_STATE: usize = 32_768;

/// Stateful streaming detector for Active Directory and ADCS attacks.
#[derive(Default)]
pub struct ActiveDirectoryDetector {
    /// Source IP -> distinct failed accounts (for Password Spray detection).
    ip_failed_users: BTreeMap<String, BTreeSet<String>>,
    /// Source IP -> failure count & last fail timestamp (for Breakout detection).
    ip_fail_counts: BTreeMap<String, (u32, i64)>,
    /// IPs already alerted for spray (to avoid alert storms).
    spray_alerted_ips: BTreeSet<String>,
    /// Account -> distinct RC4 SPNs requested (Event 4769).
    rc4_spns_by_actor: BTreeMap<String, BTreeSet<String>>,
    kerberoast_alerted: BTreeSet<String>,
    /// Newly created users (Event 4720) -> creation timestamp (for rapid elevation correlation).
    recent_created_users: BTreeMap<String, i64>,
}

impl ActiveDirectoryDetector {
    pub fn evaluate(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let Some(eid) = ev.event_id else {
            self.check_text_ad_indicators(ev, out);
            return;
        };

        match eid {
            4662 => self.check_dcsync(ev, out),
            4769 => self.check_kerberoasting(ev, out),
            4768 => self.check_asrep_roasting(ev, out),
            4625 | 4771 | 4776 | 4740 => self.check_auth_failure_and_spray(ev, eid, out),
            4624 => self.check_pth_and_breakout(ev, out),
            4720 => self.record_user_created(ev),
            4728 | 4732 | 4756 => self.check_privileged_group_add(ev, eid, out),
            5136 | 4738 | 4742 | 4765 | 4766 => self.check_ad_acl_gpo_tamper(ev, eid, out),
            4886 | 4887 | 4898 | 4899 => self.check_adcs_abuse(ev, eid, out),
            _ => {}
        }

        // Also inspect command lines / EventData for NTDS.dit, SAM dump, or AD recon tools.
        self.check_text_ad_indicators(ev, out);
    }

    fn check_dcsync(&self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let props = ev
            .field_ci("Properties")
            .or_else(|| ev.field_ci("AccessMask"))
            .unwrap_or("")
            .to_ascii_lowercase();
        let combined = format!("{props} {}", ev.raw_excerpt.to_ascii_lowercase());
        // DS-Replication-Get-Changes / Get-Changes-All / Get-Changes-In-Filtered-Set GUIDs
        let has_repl_guid = combined.contains("1131f6ad-9c07-11d1-f79f-00c04fc2dcd2")
            || combined.contains("1131f6aa-9c07-11d1-f79f-00c04fc2dcd2")
            || combined.contains("89e95b76-444d-4c62-991a-0facbeda640c")
            || combined.contains("ds-replication-get-changes");
        if !has_repl_guid {
            return;
        }
        let actor = ev.effective_actor();
        let actor_short = actor.rsplit('\\').next().unwrap_or(actor);
        // Domain Controller machine accounts legitimately end with '$' (skip normal DC$ sync unless suspicious)
        if actor_short.ends_with('$') && !actor_short.to_ascii_lowercase().contains("msol") {
            return;
        }
        out.push(make_finding(
            ev,
            "AD-DCSYNC-001",
            LogDomain::ActiveDirectory,
            Severity::Critical,
            String::from("4662 (DS Replication)"),
            ev.target_object.clone(),
            format!(
                "Non-DC account `{actor}` invoked AD Directory Replication GUID on `{}` (classic DCSync credential extraction).",
                non_empty(&ev.computer, "DC")
            ),
            format!(
                "DC 머신 계정이 아닌 `{actor}` 계정이 `{}`에서 AD 디렉터리 복제 권한(DCSync GUID)을 호출했습니다. 도메인 전체 암호 해시 탈취 시도로 즉시 확인이 필요합니다.",
                non_empty(&ev.computer, "DC")
            ),
        ));
    }

    fn check_kerberoasting(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let enc = ev
            .field_ci("TicketEncryptionType")
            .unwrap_or(&ev.status_code)
            .trim()
            .to_ascii_lowercase();
        let service = ev
            .field_ci("ServiceName")
            .unwrap_or(&ev.target_object)
            .trim()
            .to_string();
        let svc_low = service.to_ascii_lowercase();
        // Exclude krbtgt and machine accounts ending with '$'
        if svc_low.is_empty() || svc_low == "krbtgt" || svc_low.ends_with('$') {
            return;
        }
        let is_rc4 = enc == "0x17" || enc == "0x18" || enc == "23" || enc == "24";
        if !is_rc4 {
            return;
        }
        let actor = ev.effective_actor().to_string();
        if self.rc4_spns_by_actor.len() < MAX_TRACKED_STATE {
            self.rc4_spns_by_actor
                .entry(actor.clone())
                .or_default()
                .insert(service.clone());
        }
        let distinct = self
            .rc4_spns_by_actor
            .get(&actor)
            .map(BTreeSet::len)
            .unwrap_or(1);

        let is_burst = distinct >= KERBEROAST_BURST_SPNS_THRESHOLD;
        let sev = if is_burst { Severity::Critical } else { Severity::High };
        // Always report burst (once per actor) or single RC4 ticket against high-value SPN
        let high_value_spn = svc_low.contains("mssql")
            || svc_low.contains("http")
            || svc_low.contains("exchange")
            || svc_low.contains("ldap")
            || svc_low.contains("svc")
            || svc_low.contains("admin");
        if is_burst && self.kerberoast_alerted.insert(actor.clone()) {
            out.push(make_finding(
                ev,
                "AD-KERBEROAST-002",
                LogDomain::ActiveDirectory,
                sev,
                String::from("4769 (RC4 0x17 Burst)"),
                service,
                format!(
                    "Account `{actor}` requested RC4 (0x17) TGS tickets for {distinct} distinct SPNs (high-confidence Kerberoasting sweep)."
                ),
                format!(
                    "`{actor}` 계정이 서로 다른 {distinct}개의 서비스 SPN에 대해 취약한 RC4(0x17) Kerberos TGS 티켓을 연속 요청했습니다. 전형적인 Kerberoasting 대량 수집 패턴입니다."
                ),
            ));
        } else if high_value_spn && !self.kerberoast_alerted.contains(&actor) {
            out.push(make_finding(
                ev,
                "AD-KERBEROAST-002",
                LogDomain::ActiveDirectory,
                Severity::High,
                String::from("4769 (RC4 0x17)"),
                service.clone(),
                format!(
                    "Account `{actor}` requested weak RC4 (0x17) TGS ticket for high-value SPN `{service}`."
                ),
                format!(
                    "`{actor}` 계정이 주요 서비스 SPN(`{service}`)에 대해 취약한 RC4(0x17) TGS 티켓을 요청했습니다. 오프라인 크래킹 표적 여부를 확인하세요."
                ),
            ));
        }
    }

    fn check_asrep_roasting(&self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let preauth = ev.field_ci("PreAuthType").unwrap_or("").trim();
        let enc = ev
            .field_ci("TicketEncryptionType")
            .unwrap_or(&ev.status_code)
            .trim()
            .to_ascii_lowercase();
        if preauth == "0" && (enc == "0x17" || enc == "23" || enc.is_empty()) {
            let target = non_empty(&ev.target_user, ev.effective_actor());
            out.push(make_finding(
                ev,
                "AD-ASREPROAST-003",
                LogDomain::ActiveDirectory,
                Severity::High,
                String::from("4768 (PreAuth=0)"),
                target.to_string(),
                format!(
                    "Kerberos TGT requested for `{target}` with PreAuthType=0 and encryption `{enc}` (AS-REP Roasting indicator)."
                ),
                format!(
                    "사전 인증이 꺼진(PreAuthType=0) 계정 `{target}`에 대해 TGT 티켓(암호화 `{enc}`)이 요청되었습니다. AS-REP Roasting 오프라인 암호 탈취 공격 징후입니다."
                ),
            ));
        }
    }

    fn check_auth_failure_and_spray(
        &mut self,
        ev: &OnPremEvent,
        eid: u32,
        out: &mut Vec<ForensicFinding>,
    ) {
        if eid == 4740 {
            let target = non_empty(&ev.target_user, ev.effective_actor());
            out.push(make_finding(
                ev,
                "AD-SPRAY-006",
                LogDomain::ActiveDirectory,
                Severity::Medium,
                String::from("4740 (Account Lockout)"),
                target.to_string(),
                format!(
                    "Account `{target}` was locked out (caller computer: `{}`).",
                    ev.field_ci("CallerComputerName").unwrap_or(&ev.source_ip)
                ),
                format!(
                    "`{target}` 계정이 인증 실패 누적으로 잠겼습니다(발생 단말: `{}`). 무차별 대입 또는 스프레이 공격 여부를 확인하세요.",
                    ev.field_ci("CallerComputerName").unwrap_or(&ev.source_ip)
                ),
            ));
            return;
        }

        let ip = ev.source_ip.trim();
        let target = non_empty(&ev.target_user, ev.effective_actor());
        if ip.is_empty() || ip == "-" || ip == "127.0.0.1" || ip == "::1" {
            return;
        }
        if self.ip_failed_users.len() < MAX_TRACKED_STATE {
            self.ip_failed_users
                .entry(ip.to_string())
                .or_default()
                .insert(target.to_ascii_lowercase());
            let entry = self.ip_fail_counts.entry(ip.to_string()).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(1);
            entry.1 = ev.timestamp_ms;
        }

        let distinct_users = self.ip_failed_users.get(ip).map(BTreeSet::len).unwrap_or(0);
        let total_fails = self.ip_fail_counts.get(ip).map(|v| v.0).unwrap_or(0);

        if (distinct_users >= SPRAY_DISTINCT_USERS_THRESHOLD || total_fails >= BRUTE_FORCE_FAIL_THRESHOLD)
            && self.spray_alerted_ips.insert(ip.to_string())
        {
            out.push(make_finding(
                ev,
                "AD-SPRAY-006",
                LogDomain::ActiveDirectory,
                Severity::High,
                format!("{eid} (Auth Failure Burst)"),
                format!("{distinct_users} accounts / {total_fails} fails"),
                format!(
                    "Source IP `{ip}` triggered {total_fails} auth failures across {distinct_users} distinct AD accounts (Password Spray / Brute-Force)."
                ),
                format!(
                    "출발지 IP `{ip}`에서 서로 다른 {distinct_users}개 AD 계정에 대해 총 {total_fails}회 인증 실패가 집중 발생했습니다(패스워드 스프레이 / 무차별 대입)."
                ),
            ));
        }
    }

    fn check_pth_and_breakout(&self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let lt = ev.logon_type.unwrap_or(0);
        let auth_pkg = ev
            .field_ci("AuthenticationPackageName")
            .unwrap_or("")
            .to_ascii_lowercase();
        let logon_proc = ev
            .field_ci("LogonProcessName")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let key_len = ev.field_ci("KeyLength").unwrap_or("").trim();
        let actor = non_empty(&ev.target_user, ev.effective_actor());

        // Pass-the-Hash indicators: LogonType 9 (NewCredentials + seclogo) OR LogonType 3 NTLM + KeyLength=0
        let is_pth_type9 = lt == 9 && (logon_proc.contains("seclogo") || auth_pkg.contains("negotiate"));
        let is_pth_ntlm3 = lt == 3
            && (auth_pkg.contains("ntlm") || logon_proc.contains("ntlmssp"))
            && key_len == "0"
            && !actor.eq_ignore_ascii_case("anonymous logon")
            && !actor.ends_with('$');

        if is_pth_type9 || is_pth_ntlm3 {
            out.push(make_finding(
                ev,
                "AD-PTH-005",
                LogDomain::ActiveDirectory,
                Severity::High,
                format!("4624 (LogonType {lt} NTLM/PtH)"),
                actor.to_string(),
                format!(
                    "Suspicious Pass-the-Hash logon pattern for `{actor}` (LogonType={lt}, AuthPkg=`{auth_pkg}`, LogonProc=`{logon_proc}`, KeyLength=`{key_len}`)."
                ),
                format!(
                    "`{actor}` 계정에서 Pass-the-Hash 특징과 일치하는 로그온(LogonType={lt}, 인증=`{auth_pkg}`, 프로세스=`{logon_proc}`, KeyLength=`{key_len}`)이 탐지되었습니다."
                ),
            ));
        }

        // Credential Spray/Brute-Force Breakout: Successful 4624 shortly after repeated failures from same IP
        let ip = ev.source_ip.trim();
        if !ip.is_empty() && matches!(lt, 3 | 10 | 2 | 8) {
            if let Some(&(fails, last_fail_ms)) = self.ip_fail_counts.get(ip) {
                let within_1h = ev.timestamp_ms == 0
                    || last_fail_ms == 0
                    || (ev.timestamp_ms - last_fail_ms).abs() <= 3_600_000;
                if fails >= 5 && within_1h {
                    out.push(make_finding(
                        ev,
                        "AD-SPRAY-006",
                        LogDomain::ActiveDirectory,
                        Severity::Critical,
                        format!("4624 (Post-Failure Breakout, LT={lt})"),
                        actor.to_string(),
                        format!(
                            "BREACH BREAKOUT: Source IP `{ip}` succeeded logging in as `{actor}` (LogonType {lt}) after {fails} authentication failures."
                        ),
                        format!(
                            "돌파 성공(BREAKOUT): {fails}회 연속 인증 실패를 발생시킨 IP `{ip}`가 직후 `{actor}` 계정으로 로그온에 성공(LogonType {lt})했습니다. 즉시 계정 격리가 필요합니다."
                        ),
                    ));
                }
            }
        }
    }

    fn record_user_created(&mut self, ev: &OnPremEvent) {
        let user = non_empty(&ev.target_user, ev.effective_actor()).to_ascii_lowercase();
        if !user.is_empty() && self.recent_created_users.len() < MAX_TRACKED_STATE {
            self.recent_created_users.insert(user, ev.timestamp_ms);
        }
    }

    fn check_privileged_group_add(
        &self,
        ev: &OnPremEvent,
        eid: u32,
        out: &mut Vec<ForensicFinding>,
    ) {
        let group = ev
            .field_ci("TargetUserName")
            .or_else(|| ev.field_ci("GroupName"))
            .unwrap_or(&ev.target_object);
        let group_low = group.to_ascii_lowercase();
        let member = ev
            .field_ci("MemberName")
            .or_else(|| ev.field_ci("MemberSid"))
            .unwrap_or(&ev.target_user);

        let is_high_priv = group_low.contains("domain admins")
            || group_low.contains("enterprise admins")
            || group_low.contains("schema admins")
            || group_low == "administrators"
            || group_low.contains("builtin\\administrators")
            || group_low.contains("account operators")
            || group_low.contains("backup operators")
            || group_low.contains("dnsadmins")
            || group_low.contains("exchange organization management")
            || group_low.contains("exchange windows permissions")
            || group_low.contains("remote desktop users")
            || group_low.contains("group policy creator owners");

        if !is_high_priv {
            return;
        }
        let rapid_backdoor = self
            .recent_created_users
            .keys()
            .any(|u| member.to_ascii_lowercase().contains(u));
        let actor = ev.effective_actor();
        out.push(make_finding(
            ev,
            "AD-PRIV-ESC-007",
            LogDomain::ActiveDirectory,
            Severity::Critical,
            format!("{eid} (Privileged Group Add)"),
            format!("{member} -> {group}"),
            format!(
                "Actor `{actor}` added `{member}` to privileged group `{group}`{}.",
                if rapid_backdoor {
                    " right after creating the account (backdoor admin creation)"
                } else {
                    ""
                }
            ),
            format!(
                "`{actor}` 계정이 `{member}` 계정을 고권한 그룹 `{group}`에 추가했습니다{}.",
                if rapid_backdoor {
                    " (신규 계정 생성 직후 관리자 권한 부여 - 백도어 계정 의심)"
                } else {
                    ""
                }
            ),
        ));
    }

    fn check_ad_acl_gpo_tamper(
        &self,
        ev: &OnPremEvent,
        eid: u32,
        out: &mut Vec<ForensicFinding>,
    ) {
        let attr = ev
            .field_ci("AttributeLDAPDisplayName")
            .unwrap_or("")
            .to_ascii_lowercase();
        let obj_dn = ev
            .field_ci("ObjectDN")
            .unwrap_or(&ev.target_object)
            .to_string();
        let obj_low = obj_dn.to_ascii_lowercase();
        let combined = format!("{attr} {obj_low} {}", ev.raw_excerpt.to_ascii_lowercase());

        // ADCS Template ACL tampering (ESC4)
        if obj_low.contains("pkicertificatetemplate") || combined.contains("pkicertificatetemplate") {
            out.push(make_finding(
                ev,
                "AD-ADCS-009",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                format!("{eid} (ADCS Template Modified)"),
                obj_dn,
                format!(
                    "Actor `{}` modified ADCS certificate template attribute `{attr}` (ESC4 escalation risk).",
                    ev.effective_actor()
                ),
                format!(
                    "`{}` 계정이 ADCS 인증서 템플릿의 `{attr}` 속성을 변경했습니다(ESC4 인증서 권한 상승 공격 징후).",
                    ev.effective_actor()
                ),
            ));
            return;
        }

        let sensitive_attr = matches!(
            attr.as_str(),
            "ntsecuritydescriptor"
                | "gpcfilesyspath"
                | "gplink"
                | "msds-allowedtoactonbehalfofotheridentity"
                | "msds-allowedtodelegateto"
                | "msds-keycredentiallink"
                | "sidhistory"
                | "serviceprincipalname"
                | "useraccountcontrol"
        ) || matches!(eid, 4765 | 4766)
            || obj_low.contains("adminsdholder");

        if sensitive_attr {
            out.push(make_finding(
                ev,
                "AD-ACL-GPO-008",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                format!("{eid} (AD Sensitive Mod: {attr})"),
                obj_dn.clone(),
                format!(
                    "Actor `{}` modified sensitive AD attribute `{attr}` on `{obj_dn}` (ACL/GPO/RBCD/Shadow Credentials/SIDHistory risk).",
                    ev.effective_actor()
                ),
                format!(
                    "`{}` 계정이 `{obj_dn}` 객체의 핵심 보안 속성(`{attr}`)을 변경했습니다. 은닉 권한 백도어(ACL/GPO/RBCD/Shadow Credentials/SIDHistory) 여부를 즉시 점검하세요.",
                    ev.effective_actor()
                ),
            ));
        }
    }

    fn check_adcs_abuse(&self, ev: &OnPremEvent, eid: u32, out: &mut Vec<ForensicFinding>) {
        let low = ev.raw_excerpt.to_ascii_lowercase();
        let has_san_abuse = low.contains("san:")
            || low.contains("upn=")
            || low.contains("enrollee_supplies_subject")
            || low.contains("administrator")
            || matches!(eid, 4898 | 4899);
        if has_san_abuse {
            out.push(make_finding(
                ev,
                "AD-ADCS-009",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                format!("{eid} (ADCS Certificate Abuse)"),
                ev.target_object.clone(),
                format!(
                    "ADCS Event {eid} indicates potential ESC1/ESC8 certificate impersonation or CA template change by `{}`.",
                    ev.effective_actor()
                ),
                format!(
                    "ADCS 이벤트 {eid}에서 `{}` 계정의 SAN 사칭 인증서 요청 또는 CA 템플릿 변경(ESC1/ESC8) 징후가 탐지되었습니다.",
                    ev.effective_actor()
                ),
            ));
        }
    }

    fn check_text_ad_indicators(&self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let text = format!("{} {}", ev.command_line, ev.raw_excerpt).to_ascii_lowercase();
        if text.len() < 8 {
            return;
        }
        // Credential dump indicators (NTDS.dit / SAM / LSASS / Mimikatz)
        if text.contains("ntdsutil") && (text.contains("ifm") || text.contains("ntds"))
            || text.contains("reg save hklm\\sam")
            || text.contains("reg.exe save hklm\\sam")
            || text.contains("reg save hklm\\system")
            || text.contains("reg save hklm\\security")
            || text.contains("comsvcs.dll") && text.contains("minidump")
            || text.contains("sekurlsa::")
            || text.contains("lsadump::dcsync")
            || text.contains("mimikatz")
            || text.contains("procdump") && text.contains("lsass")
            || text.contains("esentutl") && text.contains("ntds.dit")
            || text.contains("secretsdump")
        {
            out.push(make_finding(
                ev,
                "AD-CRED-DUMP-010",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                ev.event_id.map(|id| id.to_string()).unwrap_or_else(|| String::from("Command")),
                non_empty(&ev.process_name, "CredentialDump").to_string(),
                format!(
                    "Explicit credential-dumping command/tool detected on `{}`: `{}`",
                    non_empty(&ev.computer, "host"),
                    truncate_one_line(&ev.command_line, 180)
                ),
                format!(
                    "`{}` 호스트에서 LSASS/NTDS.dit/SAM 자격 증명 추출 명령(`{}`)이 탐지되었습니다. 도메인/호스트 전체 계정 탈취 위험이 있습니다.",
                    non_empty(&ev.computer, "host"),
                    truncate_one_line(&ev.command_line, 180)
                ),
            ));
            return;
        }

        // AD Reconnaissance indicators
        if text.contains("sharphound")
            || text.contains("invoke-bloodhound")
            || text.contains("bloodhound-python")
            || text.contains("adfind.exe")
            || text.contains("adfind -f")
            || text.contains("powerview")
            || text.contains("nltest /dclist")
            || text.contains("nltest /domain_trusts")
            || text.contains("net group \"domain admins\" /domain")
            || text.contains("rubeus") && (text.contains("kerberoast") || text.contains("asreproast"))
            || text.contains("certify.exe")
            || text.contains("certipy")
        {
            out.push(make_finding(
                ev,
                "AD-RECON-011",
                LogDomain::ActiveDirectory,
                Severity::High,
                ev.event_id.map(|id| id.to_string()).unwrap_or_else(|| String::from("AD-Recon")),
                non_empty(&ev.process_name, "AD-Recon").to_string(),
                format!(
                    "Active Directory reconnaissance/attack-path tool detected on `{}`: `{}`",
                    non_empty(&ev.computer, "host"),
                    truncate_one_line(&ev.command_line, 180)
                ),
                format!(
                    "`{}` 호스트에서 AD 구조·권한 경로 탐색 도구/명령(`{}`)이 실행되었습니다.",
                    non_empty(&ev.computer, "host"),
                    truncate_one_line(&ev.command_line, 180)
                ),
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_finding(
    ev: &OnPremEvent,
    rule_id: &str,
    domain: LogDomain,
    severity: Severity,
    event_or_status: String,
    target: String,
    summary_en: String,
    summary_ko: String,
) -> ForensicFinding {
    let spec = lookup_rule(rule_id);
    ForensicFinding {
        timestamp_ms: ev.timestamp_ms,
        timestamp_utc: if ev.timestamp_ms > 0 {
            unix_ms_to_iso_utc(ev.timestamp_ms)
        } else {
            String::from("unknown")
        },
        rule_id: rule_id.to_string(),
        domain,
        severity,
        mitre_id: spec.mitre_id.to_string(),
        mitre_tactic: spec.mitre_tactic.to_string(),
        host: ev.computer.clone(),
        event_or_status,
        actor: ev.effective_actor().to_string(),
        source_ip: ev.source_ip.clone(),
        target,
        evidence_summary_en: summary_en,
        evidence_summary_ko: summary_ko,
        source_file: ev.source_file.clone(),
        source_pointer: ev.source_pointer.clone(),
    }
}

pub(crate) fn non_empty<'a>(primary: &'a str, fallback: &'a str) -> &'a str {
    let p = primary.trim();
    if !p.is_empty() && p != "-" {
        p
    } else {
        fallback
    }
}

pub(crate) fn truncate_one_line(s: &str, max_chars: usize) -> String {
    let clean: String = s
        .chars()
        .map(|c| if c == '\r' || c == '\n' || c == '\t' { ' ' } else { c })
        .take(max_chars)
        .collect();
    clean.trim().to_string()
}
