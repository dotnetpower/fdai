//! Active Directory, Domain Controller, Kerberos/NTLM, and ADCS intrusion detector.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::indicator_digest;
use fdai_domain_core::subscription_security_shield::threat_signature_engine::indicator_digest::{
    contains_any_digest, contains_digest,
};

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
    /// Source IP -> distinct non-existent accounts (`0xC0000064` / `0x6` User Enumeration).
    ip_enum_users: BTreeMap<String, BTreeSet<String>>,
    /// Source IP -> failure count & last fail timestamp (for Breakout detection).
    ip_fail_counts: BTreeMap<String, (u32, i64)>,
    /// Source IP -> successful logon count (for relay/VDI/Exchange failure-ratio calibration).
    ip_success_counts: BTreeMap<String, u32>,
    /// IPs already alerted for spray / enum (to avoid alert storms).
    spray_alerted_ips: BTreeSet<String>,
    /// Account -> distinct RC4 SPNs requested (Event 4769).
    rc4_spns_by_actor: BTreeMap<String, BTreeSet<String>>,
    kerberoast_alerted: BTreeSet<String>,
    /// Accounts seen obtaining a legitimate TGT (`4768`) — used for Golden Ticket anomaly hints.
    seen_tgt_actors: BTreeSet<String>,
    /// Accounts whose password was forcefully reset (`4724`) -> timestamp.
    recent_pw_resets: BTreeMap<String, (String, i64)>,
    /// Credential Manager (`5379`) successful non-builtin read timestamps per `(actor, host)`
    /// for short-window burst detection (`60s` window, distinct targets).
    credmgr_reads_by_actor: BTreeMap<String, (Vec<i64>, BTreeSet<String>)>,
    credmgr_alerted: BTreeSet<String>,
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
            4662 => self.check_dcsync_or_dpapi_object(ev, out),
            4769 => self.check_kerberoasting_and_ticket_anomalies(ev, out),
            4768 => self.check_asrep_roasting(ev, out),
            4625 | 4771 | 4776 | 4740 => self.check_auth_failure_and_spray(ev, eid, out),
            4624 => self.check_pth_and_breakout(ev, out),
            4720 => self.record_user_created(ev),
            4724 => self.record_password_reset(ev),
            4728 | 4732 | 4756 => self.check_privileged_group_add(ev, eid, out),
            5136 | 4738 | 4742 | 4765 | 4766 => self.check_ad_acl_gpo_tamper(ev, eid, out),
            4886 | 4887 | 4898 | 4899 => self.check_adcs_abuse(ev, eid, out),
            4692..=4695 => self.check_dpapi_backup_key(ev, eid, out),
            5379..=5382 => self.check_credential_manager_enum(ev, eid, out),
            4656 | 4663 => self.check_shadow_copy_cred_access(ev, eid, out),
            1644 | 2889 | 150 | 541 | 1200 | 1202 => self.check_ldap_dns_adfs(ev, eid, out),
            8004 | 8005 => self.check_ntlm_operational(ev, eid, out),
            _ => {}
        }

        // Also inspect command lines / EventData for NTDS.dit, SAM dump, or AD recon tools.
        self.check_text_ad_indicators(ev, out);
    }

    fn check_dcsync_or_dpapi_object(&self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        // Fast-path: Workstation Event 4662 for WMI/BitLocker (`ObjectServer=WMI`) is never AD DCSync/DPAPI.
        if let Some(obj_srv) = ev.field_ci("ObjectServer") {
            let os_low = obj_srv.trim().to_ascii_lowercase();
            if !os_low.is_empty() && os_low != "ds" && !os_low.contains("directory") {
                return;
            }
        }
        let props = ev
            .field_ci("Properties")
            .or_else(|| ev.field_ci("AccessMask"))
            .unwrap_or("")
            .to_ascii_lowercase();
        let combined = format!("{props} {}", ev.raw_excerpt.to_ascii_lowercase());
        let actor = ev.effective_actor();
        let actor_short = actor.rsplit('\\').next().unwrap_or(actor);

        // Domain DPAPI Backup Key access via AD object (`BCKUPKEY` / `secret`)
        if combined.contains("bckupkey") && !actor_short.ends_with('$') {
            out.push(make_finding(
                ev,
                "AD-DPAPI-017",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                String::from("4662 (DPAPI BCKUPKEY Access)"),
                ev.target_object.clone(),
                format!(
                    "Account `{actor}` accessed AD Domain DPAPI Backup Key (`BCKUPKEY`) on `{}` — enables offline decryption of all domain user DPAPI secrets.",
                    non_empty(&ev.computer, "DC")
                ),
                format!(
                    "계정 `{actor}`가 `{}`에서 AD 도메인 DPAPI 백업 키(`BCKUPKEY`) 객체에 접근했습니다. 도메인 전체 사용자의 저장 암호·브라우저·자격 증명 복호화가 가능한 치명적 탈취 징후입니다.",
                    non_empty(&ev.computer, "DC")
                ),
            ));
            return;
        }

        // DS-Replication-Get-Changes / Get-Changes-All / Get-Changes-In-Filtered-Set GUIDs
        // Differentiate full password-hash replication (`1131f6ad` / `89e95b76`: CRITICAL) from
        // directory-change read (`1131f6aa` only — commonly SharePoint/IAM DirSync: HIGH verification).
        let has_get_changes_all = combined.contains("1131f6ad-9c07-11d1-f79f-00c04fc2dcd2")
            || combined.contains("ds-replication-get-changes-all");
        let has_get_changes_filtered = combined.contains("89e95b76-444d-4c62-991a-0facbeda640c");
        let has_get_changes_only = combined.contains("1131f6aa-9c07-11d1-f79f-00c04fc2dcd2")
            || combined.contains("ds-replication-get-changes");
        if !has_get_changes_all && !has_get_changes_filtered && !has_get_changes_only {
            return;
        }
        // Domain Controller machine accounts legitimately end with '$' (skip normal DC$ sync unless suspicious)
        if actor_short.ends_with('$') && !actor_short.to_ascii_lowercase().contains("msol") {
            return;
        }
        let (sev, guid_code, guid_label, en_msg, ko_msg) = if has_get_changes_all {
            (
                Severity::Critical,
                "1131f6ad-9c07-11d1-f79f-00c04fc2dcd2",
                "4662 (DCSync Get-Changes-All: 1131f6ad)",
                format!(
                    "Non-DC account `{actor}` invoked `DS-Replication-Get-Changes-All` (GUID `1131f6ad-9c07-11d1-f79f-00c04fc2dcd2`) on `{}` — full domain password hash replication (DCSync).",
                    non_empty(&ev.computer, "DC")
                ),
                format!(
                    "DC 머신 계정이 아닌 `{actor}`가 `{}`에서 암호 해시 복제 권한 `DS-Replication-Get-Changes-All` (GUID `1131f6ad`)을 호출했습니다. 확정급 DCSync 자격증명 탈취 시도로 즉시 차단이 필요합니다.",
                    non_empty(&ev.computer, "DC")
                ),
            )
        } else if has_get_changes_filtered {
            (
                Severity::Critical,
                "89e95b76-444d-4c62-991a-0facbeda640c",
                "4662 (DCSync Filtered-Set: 89e95b76)",
                format!(
                    "Non-DC account `{actor}` invoked `DS-Replication-Get-Changes-In-Filtered-Set` (GUID `89e95b76-444d-4c62-991a-0facbeda640c`) on `{}` — secret attribute replication.",
                    non_empty(&ev.computer, "DC")
                ),
                format!(
                    "DC 머신 계정이 아닌 `{actor}`가 `{}`에서 필터 비밀 복제 권한 `DS-Replication-Get-Changes-In-Filtered-Set` (GUID `89e95b76`)을 호출했습니다. 비인가 DCSync 여부를 즉시 검증하세요.",
                    non_empty(&ev.computer, "DC")
                ),
            )
        } else {
            (
                Severity::High,
                "1131f6aa-9c07-11d1-f79f-00c04fc2dcd2",
                "4662 (AD Dir-Changes Read: 1131f6aa)",
                format!(
                    "Non-DC account `{actor}` invoked `DS-Replication-Get-Changes` ONLY (GUID `1131f6aa-9c07-11d1-f79f-00c04fc2dcd2`, without `1131f6ad` hash-read) on `{}` — verify whether authorized IAM/SharePoint/Entra DirSync service account vs DCSync recon.",
                    non_empty(&ev.computer, "DC")
                ),
                format!(
                    "`{actor}`가 `{}`에서 디렉터리 변경 읽기 권한 `DS-Replication-Get-Changes` (GUID `1131f6aa` 단독, 암호 해시 복제 `1131f6ad` 미포함)을 호출했습니다. SharePoint User Profile Sync·IAM 동기화 공식 계정 여부를 확인하고 미인가 계정이면 즉시 권한을 회수하세요.",
                    non_empty(&ev.computer, "DC")
                ),
            )
        };
        let tgt = if ev.target_object.is_empty() {
            format!("GUID={guid_code}")
        } else {
            format!("{} [GUID={guid_code}]", ev.target_object)
        };
        out.push(make_finding(
            ev,
            "AD-DCSYNC-001",
            LogDomain::ActiveDirectory,
            sev,
            String::from(guid_label),
            tgt,
            en_msg,
            ko_msg,
        ));
    }

    fn check_kerberoasting_and_ticket_anomalies(
        &mut self,
        ev: &OnPremEvent,
        out: &mut Vec<ForensicFinding>,
    ) {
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
        let actor = ev.effective_actor().to_string();
        let is_rc4 = enc == "0x17" || enc == "0x18" || enc == "23" || enc == "24";

        // S4U2Proxy / Constrained Delegation chain (`TransitedServices` populated)
        let transited = ev.field_ci("TransitedServices").unwrap_or("").trim();
        if !transited.is_empty() && transited != "-" {
            out.push(make_finding(
                ev,
                "AD-GOLDEN-TICKET-020",
                LogDomain::ActiveDirectory,
                Severity::High,
                String::from("4769 (S4U Delegation Chain)"),
                format!("{service} via {transited}"),
                format!(
                    "Kerberos TGS for `{service}` requested by `{actor}` with non-empty TransitedServices (`{transited}`) — check for S4U2Self/S4U2Proxy or RBCD delegation impersonation."
                ),
                format!(
                    "계정 `{actor}`가 `{service}` 서비스 티켓 요청 시 위임 경유 서비스(`TransitedServices={transited}`)를 포함했습니다. S4U2Proxy/RBCD 위임 사칭 공격 여부를 확인하세요."
                ),
            ));
        }

        // Golden Ticket anomaly: RC4 TGS for `krbtgt` (standard AES-only DC should never issue RC4 krbtgt TGS).
        // Avoid false-positiving on rolling/circular Security.evtx logs where a legitimate admin's earlier
        // 4768 TGT rotated out before the capture window began.
        if is_rc4 && svc_low == "krbtgt" {
            out.push(make_finding(
                ev,
                "AD-GOLDEN-TICKET-020",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                format!("4769 (Forged/RC4 Ticket Anomaly: {enc})"),
                service.clone(),
                format!(
                    "Suspicious RC4 (`{enc}`) Kerberos TGS for `{service}` by `{actor}` — potential Golden/Diamond Ticket forgery."
                ),
                format!(
                    "계정 `{actor}`에서 `{service}` 대상 비정상 RC4(`{enc}`) Kerberos 티켓이 관측되었습니다. Golden/Diamond Ticket 위조 가능성을 즉시 점검하세요."
                ),
            ));
        }

        // Exclude krbtgt and machine accounts ending with '$' for standard Kerberoasting
        if svc_low.is_empty() || svc_low == "krbtgt" || svc_low.ends_with('$') {
            return;
        }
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

    fn check_asrep_roasting(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let actor_low = ev.effective_actor().to_ascii_lowercase();
        if !actor_low.is_empty() && self.seen_tgt_actors.len() < MAX_TRACKED_STATE {
            self.seen_tgt_actors.insert(actor_low);
        }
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
        let sub_low = ev.sub_status.trim().to_ascii_lowercase();
        let status_low = ev.status_code.trim().to_ascii_lowercase();

        // Policy-violation logon failure (`0xC000006F` outside logon hours / `0xC0000070` unauthorized workstation)
        if matches!(sub_low.as_str(), "0xc000006f" | "0xc0000070") {
            out.push(make_finding(
                ev,
                "AD-SPRAY-006",
                LogDomain::ActiveDirectory,
                Severity::High,
                format!("{eid} (Policy Violation {sub_low})"),
                target.to_string(),
                format!(
                    "Account `{target}` failed logon from `{ip}` due to logon-hours/workstation restriction (`{sub_low}`) — strong sign of stolen credential reuse from unauthorized host."
                ),
                format!(
                    "계정 `{target}`가 허용되지 않은 단말/시간대 정책 위반(`{sub_low}`)으로 `{ip}`에서 차단되었습니다. 이미 탈취된 유효 암호가 비인가 단말에서 재사용되었을 가능성이 높습니다."
                ),
            ));
        }

        // Skip non-IP placeholders (`WORKSTATION`, `local`, `-`, `::`, `0.0.0.0`, `localhost`, hostnames)
        if !is_valid_network_source_ip(ip) {
            return;
        }

        // Exclude routine operational/expired/disabled/already-locked status codes from password-spray counting.
        // Only bad-password (`0xC000006A`), unknown-user (`0xC0000064`/`0x6`), Kerberos pre-auth fail (`0x18`),
        // or unspecified failure statuses count as active credential guessing.
        let eff_code = if !sub_low.is_empty() && sub_low != "0x0" {
            sub_low.as_str()
        } else {
            status_low.as_str()
        };
        if matches!(
            eff_code,
            "0xc0000071" | "0xc0000072" | "0xc0000193" | "0xc0000234" | "0xc000006e"
        ) {
            return;
        }

        if self.ip_failed_users.len() < MAX_TRACKED_STATE {
            self.ip_failed_users
                .entry(ip.to_string())
                .or_default()
                .insert(target.to_ascii_lowercase());
            if matches!(eff_code, "0xc0000064" | "0x6") {
                self.ip_enum_users
                    .entry(ip.to_string())
                    .or_default()
                    .insert(target.to_ascii_lowercase());
            }
            let entry = self.ip_fail_counts.entry(ip.to_string()).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(1);
            entry.1 = ev.timestamp_ms;
        }

        let distinct_users = self.ip_failed_users.get(ip).map(BTreeSet::len).unwrap_or(0);
        let enum_users = self.ip_enum_users.get(ip).map(BTreeSet::len).unwrap_or(0);
        let total_fails = self.ip_fail_counts.get(ip).map(|v| v.0).unwrap_or(0);
        let total_ok = self.ip_success_counts.get(ip).copied().unwrap_or(0);

        // Identify enterprise relay / mail / VDI gateways where normal successful logins overwhelmingly
        // outnumber typo failures (`ok >= 50 && ok >= fails * 5`) or Workstation/Caller is an Exchange/VDI host.
        let src_host_low = ev.source_host.to_ascii_lowercase();
        let is_likely_enterprise_relay = (total_ok >= 50 && total_ok >= total_fails.saturating_mul(5))
            || src_host_low.starts_with("exch")
            || src_host_low.starts_with("vdi")
            || src_host_low.starts_with("citrix")
            || src_host_low.contains("mailgw")
            || src_host_low.contains("proxy");

        if enum_users >= SPRAY_DISTINCT_USERS_THRESHOLD
            && self.spray_alerted_ips.insert(format!("enum:{ip}"))
        {
            out.push(make_finding(
                ev,
                "AD-SPRAY-006",
                LogDomain::ActiveDirectory,
                Severity::High,
                format!("{eid} (User Enumeration 0xC0000064/0x6)"),
                format!("{enum_users} non-existent accounts"),
                format!(
                    "Source IP `{ip}` probed {enum_users} non-existent AD usernames (`0xC0000064`/`0x6`) — active AD account enumeration (Kerbrute/Spray recon)."
                ),
                format!(
                    "출발지 IP `{ip}`에서 존재하지 않는 서로 다른 {enum_users}개 계정을 반복 조회(`0xC0000064`/`0x6`)했습니다. Kerbrute 등 AD 계정 열거 공격 징후입니다."
                ),
            ));
        }

        let effective_distinct_threshold = if is_likely_enterprise_relay {
            SPRAY_DISTINCT_USERS_THRESHOLD.saturating_mul(4)
        } else {
            SPRAY_DISTINCT_USERS_THRESHOLD
        };
        let effective_fail_threshold = if is_likely_enterprise_relay {
            BRUTE_FORCE_FAIL_THRESHOLD.saturating_mul(5)
        } else {
            BRUTE_FORCE_FAIL_THRESHOLD
        };
        if (distinct_users >= effective_distinct_threshold || total_fails >= effective_fail_threshold)
            && !(total_ok >= 100 && total_ok >= total_fails.saturating_mul(10))
            && self.spray_alerted_ips.insert(ip.to_string())
        {
            let sev = if is_likely_enterprise_relay {
                Severity::Medium
            } else {
                Severity::High
            };
            let relay_note_en = if is_likely_enterprise_relay {
                format!(" [Relay/Gateway context: {total_ok} successes also observed from `{ip}` — verify upstream client IP on Exchange/VDI/NAT]")
            } else {
                String::new()
            };
            let relay_note_ko = if is_likely_enterprise_relay {
                format!(" [중계/메일/VDI 추정: `{ip}`에서 정상 로그인 {total_ok}건도 동반 관측됨 — 원 출발지 클라이언트 IP를 중계 서버 로그에서 확인하세요]")
            } else {
                String::new()
            };
            out.push(make_finding(
                ev,
                "AD-SPRAY-006",
                LogDomain::ActiveDirectory,
                sev,
                format!("{eid} (Auth Failure Burst, Code={})", if eff_code.is_empty() { "fail" } else { eff_code }),
                format!("{distinct_users} accounts / {total_fails} fails"),
                format!(
                    "Source IP `{ip}` triggered {total_fails} bad-credential auth failures across {distinct_users} distinct AD accounts (Password Spray / Brute-Force).{relay_note_en}"
                ),
                format!(
                    "출발지 IP `{ip}`에서 서로 다른 {distinct_users}개 AD 계정에 대해 총 {total_fails}회 유효 암호 불일치 실패가 집중 발생했습니다(패스워드 스프레이 / 무차별 대입).{relay_note_ko}"
                ),
            ));
        }
    }

    fn check_pth_and_breakout(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let ip_clean = ev.source_ip.trim();
        if is_valid_network_source_ip(ip_clean) && self.ip_success_counts.len() < MAX_TRACKED_STATE {
            let c = self
                .ip_success_counts
                .entry(ip_clean.to_string())
                .or_insert(0);
            *c = c.saturating_add(1);
        }
        let lt = ev.logon_type.unwrap_or(0);
        let auth_pkg = ev
            .field_ci("AuthenticationPackageName")
            .unwrap_or("")
            .to_ascii_lowercase();
        let lm_pkg = ev
            .field_ci("LmPackageName")
            .unwrap_or("")
            .to_ascii_lowercase();
        let logon_proc = ev
            .field_ci("LogonProcessName")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let key_len = ev.field_ci("KeyLength").unwrap_or("").trim();
        let actor = non_empty(&ev.target_user, ev.effective_actor());

        // Anonymous logons always report an NTLMv1-style package with an empty session key; that is
        // the protocol's null-session shape, not a downgrade or a replayed hash.
        let actor_lc = actor.to_ascii_lowercase();
        let anonymous = actor_lc == "anonymous logon" || actor_lc.ends_with("\\anonymous logon");

        // Weak NTLMv1 / LM protocol downgrade detection (trivially crackable offline / relayable)
        if !anonymous && (lm_pkg.contains("ntlm v1") || (lm_pkg == "lm")) {
            out.push(make_finding(
                ev,
                "AD-NTLMV1-021",
                LogDomain::ActiveDirectory,
                Severity::High,
                format!("4624 (Weak {lm_pkg})"),
                actor.to_string(),
                format!(
                    "Weak NTLMv1/LM authentication (`{lm_pkg}`) accepted for `{actor}` on `{}` from `{}` — vulnerable to offline hash cracking and NTLM downgrade attacks.",
                    non_empty(&ev.computer, "host"),
                    non_empty(&ev.source_ip, "unknown")
                ),
                format!(
                    "`{}` 서버에서 `{actor}` 계정의 취약한 NTLMv1/LM(`{lm_pkg}`) 인증이 허용되었습니다(출발지: `{}`). 해시 오프라인 크랙 및 다운그레이드 탈취 위험이 높습니다.",
                    non_empty(&ev.computer, "host"),
                    non_empty(&ev.source_ip, "unknown")
                ),
            ));
        }

        // Forced password reset (`4724`) followed rapidly by logon of the reset account
        let actor_low = actor.to_ascii_lowercase();
        if let Some((reset_by, reset_ms)) = self.recent_pw_resets.get(&actor_low) {
            let within_30m = ev.timestamp_ms == 0
                || *reset_ms == 0
                || (ev.timestamp_ms - *reset_ms).abs() <= 1_800_000;
            // Setup resets the first local account as the machine account and then logs it on at
            // the console, so a local interactive logon after a machine-account reset is routine.
            let first_logon_after_setup = reset_by.trim_end().ends_with('$')
                && lt == 2
                && matches!(ev.source_ip.trim(), "" | "127.0.0.1" | "::1");
            if within_30m && matches!(lt, 2 | 3 | 10) && !first_logon_after_setup {
                out.push(make_finding(
                    ev,
                    "AD-PRIV-GROUP-004",
                    LogDomain::ActiveDirectory,
                    Severity::High,
                    format!("4624 (Post-4724 Forced Reset Logon, LT={lt})"),
                    actor.to_string(),
                    format!(
                        "Account `{actor}` logged on (LT={lt}) from `{}` shortly after `{reset_by}` forcefully reset its password (Event 4724) — check for account takeover.",
                        non_empty(&ev.source_ip, "local")
                    ),
                    format!(
                        "`{reset_by}` 계정이 `{actor}`의 암호를 강제 초기화(Event 4724)한 직후 `{}`에서 해당 계정으로 로그온(LT={lt})했습니다. 계정 탈취 여부를 확인하세요.",
                        non_empty(&ev.source_ip, "local")
                    ),
                ));
            }
        }

        // Pass-the-Hash indicators: LogonType 9 (NewCredentials + seclogo) OR LogonType 3 NTLM + KeyLength=0
        let is_pth_type9 = lt == 9 && (logon_proc.contains("seclogo") || auth_pkg.contains("negotiate"));
        let is_pth_ntlm3 = lt == 3
            && (auth_pkg.contains("ntlm") || logon_proc.contains("ntlmssp"))
            && key_len == "0"
            && !anonymous
            && !actor.ends_with('$');

        if is_pth_type9 || is_pth_ntlm3 {
            let sev = if is_pth_type9 || actor_low.contains("admin") {
                Severity::Critical
            } else {
                Severity::High
            };
            out.push(make_finding(
                ev,
                "AD-PTH-005",
                LogDomain::ActiveDirectory,
                sev,
                format!("4624 (LogonType {lt} NTLM/PtH)"),
                actor.to_string(),
                format!(
                    "Suspicious Pass-the-Hash logon pattern for `{actor}` (LogonType={lt}, AuthPkg=`{auth_pkg}`, LogonProc=`{logon_proc}`, KeyLength=`{key_len}`).",
                ),
                format!(
                    "`{actor}` 계정에서 Pass-the-Hash 특징과 일치하는 로그온(LogonType={lt}, 인증=`{auth_pkg}`, 프로세스=`{logon_proc}`, KeyLength=`{key_len}`)이 탐지되었습니다.",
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

    fn record_password_reset(&mut self, ev: &OnPremEvent) {
        let target = non_empty(&ev.target_user, "").to_ascii_lowercase();
        let actor = ev.effective_actor().to_string();
        if !target.is_empty() && self.recent_pw_resets.len() < MAX_TRACKED_STATE {
            self.recent_pw_resets.insert(target, (actor, ev.timestamp_ms));
        }
    }

    fn check_dpapi_backup_key(&self, ev: &OnPremEvent, eid: u32, out: &mut Vec<ForensicFinding>) {
        out.push(make_finding(
            ev,
            "AD-DPAPI-017",
            LogDomain::ActiveDirectory,
            Severity::Critical,
            format!("{eid} (DPAPI Backup Key Operation)"),
            ev.effective_actor().to_string(),
            format!(
                "DPAPI Data Protection Master/Backup Key event `{eid}` invoked by `{}` on `{}` — check for unauthorized domain DPAPI key extraction tooling.",
                ev.effective_actor(),
                non_empty(&ev.computer, "DC")
            ),
            format!(
                "`{}` 서버에서 `{}` 계정이 DPAPI 마스터/백업 키 백업·복구 이벤트(`{eid}`)를 발생시켰습니다. 비인가 도메인 DPAPI 키 탈취 도구 사용 여부를 즉시 확인하세요.",
                non_empty(&ev.computer, "DC"),
                ev.effective_actor()
            ),
        ));
    }

    fn check_credential_manager_enum(
        &mut self,
        ev: &OnPremEvent,
        eid: u32,
        out: &mut Vec<ForensicFinding>,
    ) {
        // Only count successful reads that actually returned credentials (skip STATUS_NOT_FOUND
        // `3221226021` / `0xc0000225` and `CountOfCredentialsReturned=0` noise).
        if let Some(cnt_ret) = ev.field_ci("CountOfCredentialsReturned") {
            if cnt_ret.trim() == "0" {
                return;
            }
        }
        if let Some(rc) = ev.field_ci("ReturnCode") {
            let rc_low = rc.trim().to_ascii_lowercase();
            if !rc_low.is_empty() && rc_low != "0" && rc_low != "0x0" {
                return;
            }
        }

        let actor = ev.effective_actor().trim().to_string();
        let actor_short = actor.rsplit('\\').next().unwrap_or(&actor).to_ascii_lowercase();
        let sid = ev
            .field_ci("SubjectUserSid")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if actor.is_empty()
            || actor_short.ends_with('$')
            || sid == "s-1-5-18"
            || sid == "s-1-5-19"
            || sid == "s-1-5-20"
            || crate::stats::ad_stats::is_windows_builtin_identity(&actor_short)
        {
            return;
        }

        // Exclude routine Windows / Entra ID / Office / Cloud PC SSO token lookups.
        let target_name = ev
            .field_ci("TargetName")
            .unwrap_or(&ev.target_object)
            .trim()
            .to_ascii_lowercase();
        if target_name.starts_with("windowslive:")
            || target_name.starts_with("microsoftaccount:")
            || target_name.starts_with("rdagent/")
            || target_name.starts_with("microsoftoffice")
            || target_name.starts_with("sso_pop_device")
            || target_name.starts_with("azuread")
            || target_name.starts_with("microsoft_windows_shell")
            || target_name.contains("virtualapp/didlogical")
            || target_name.contains("onedrive")
            || target_name.contains("msteams")
        {
            return;
        }

        let key = format!("{}@{}", actor.to_ascii_lowercase(), ev.computer.to_ascii_lowercase());
        if self.credmgr_alerted.contains(&key) {
            return;
        }
        let (timestamps, targets) = self.credmgr_reads_by_actor.entry(key.clone()).or_default();
        if ev.timestamp_ms > 0 {
            let cutoff = ev.timestamp_ms.saturating_sub(60_000);
            timestamps.retain(|&t| t >= cutoff);
            timestamps.push(ev.timestamp_ms);
        } else {
            timestamps.push(0);
        }
        if !target_name.is_empty() && targets.len() < 128 {
            targets.insert(target_name);
        }
        let cnt = timestamps.len();
        let distinct_targets = targets.len();
        // Trigger only on genuine rapid credential-harvesting bursts (>=15 successful non-SSO
        // reads within 60s across >=5 distinct targets, or >=25 reads when TargetName is stripped).
        let is_burst = (cnt >= 15 && distinct_targets >= 5) || (distinct_targets == 0 && cnt >= 25);
        if is_burst && self.credmgr_alerted.insert(key) {
            out.push(make_finding(
                ev,
                "AD-CREDMGR-018",
                LogDomain::ActiveDirectory,
                Severity::High,
                format!("{eid} (Credential Manager Burst x{cnt} / {distinct_targets} targets)"),
                actor.clone(),
                format!(
                    "Account `{actor}` queried `{cnt}` stored credentials across `{distinct_targets}` distinct targets in <=60s on `{}` — indicative of `cmdkey /list`, VaultCmd, or infostealer harvesting.",
                    non_empty(&ev.computer, "host")
                ),
                format!(
                    "`{}` 호스트에서 `{actor}` 계정이 60초 이내에 Windows 자격 증명 관리자에서 `{distinct_targets}`종 대상의 저장 자격 증명을 `{cnt}`회 집중 조회했습니다(Event {eid}). `cmdkey`/인포스틸러 일괄 탈취 여부를 확인하세요.",
                    non_empty(&ev.computer, "host")
                ),
            ));
        }
    }

    fn check_shadow_copy_cred_access(
        &self,
        ev: &OnPremEvent,
        eid: u32,
        out: &mut Vec<ForensicFinding>,
    ) {
        let obj = format!(
            "{} {}",
            ev.field_ci("ObjectName").unwrap_or(&ev.target_object),
            ev.raw_excerpt
        )
        .to_ascii_lowercase();
        let is_vss = obj.contains("harddiskvolumeshadowcopy");
        let is_cred_hive = obj.contains("\\ntds.dit")
            || obj.contains("\\sam")
            || obj.contains("\\system")
            || obj.contains("\\security")
            || obj.contains("ntds.dit");
        if (is_vss && is_cred_hive) || obj.contains("\\ntds\\ntds.dit") {
            if is_legitimate_dc_backup_ntds_access(ev) {
                return;
            }
            out.push(make_finding(
                ev,
                "AD-SHADOWCOPY-019",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                format!("{eid} (ShadowCopy / NTDS.dit Access)"),
                ev.target_object.clone(),
                format!(
                    "Process `{}` accessed sensitive credential store `{}` (Event {eid}) on `{}` — offline NTDS.dit/SAM hive extraction.",
                    non_empty(&ev.process_name, "unknown"),
                    ev.target_object,
                    non_empty(&ev.computer, "host")
                ),
                format!(
                    "`{}` 호스트에서 `{}` 프로세스가 섀도 복사본/자격 증명 저장소(`{}`)에 직접 접근했습니다(Event {eid}). 오프라인 NTDS.dit/SAM 해시 탈취 시도입니다.",
                    non_empty(&ev.computer, "host"),
                    non_empty(&ev.process_name, "unknown"),
                    ev.target_object
                ),
            ));
        }
    }

    fn check_ldap_dns_adfs(&self, ev: &OnPremEvent, eid: u32, out: &mut Vec<ForensicFinding>) {
        let ch_low = ev.channel.to_ascii_lowercase();
        let prov_low = ev.provider.to_ascii_lowercase();
        let low = ev.raw_excerpt.to_ascii_lowercase();
        match eid {
            1644 | 2889
                if ch_low.is_empty()
                    || ch_low.contains("directory service")
                    || prov_low.contains("ntds")
                    || prov_low.contains("active directory") =>
            {
                out.push(make_finding(
                    ev,
                    "AD-LDAP-DNS-022",
                    LogDomain::ActiveDirectory,
                    if eid == 2889 { Severity::Medium } else { Severity::High },
                    format!("{eid} (Directory Service LDAP)"),
                    non_empty(&ev.source_ip, &ev.computer).to_string(),
                    format!(
                        "Directory Service Event `{eid}` on `{}` ({}).",
                        non_empty(&ev.computer, "DC"),
                        if eid == 2889 {
                            "unsigned LDAP bind — LDAP Relay exposure"
                        } else {
                            "expensive/bulk LDAP query — potential BloodHound/ADFind dump"
                        }
                    ),
                    format!(
                        "도메인 컨트롤러 `{}`에서 Directory Service LDAP 이상 이벤트(`{eid}` — {})가 탐지되었습니다.",
                        non_empty(&ev.computer, "DC"),
                        if eid == 2889 {
                            "서명 없는 LDAP 바인드 — LDAP 릴레이 취약 경로"
                        } else {
                            "대량/고비용 LDAP 쿼리 — BloodHound·ADFind 덤프 흔적"
                        }
                    ),
                ));
            }
            150 | 541
                if (ch_low.is_empty() || ch_low.contains("dns") || prov_low.contains("dns"))
                    && low.contains("serverlevelplugindll") =>
            {
                out.push(make_finding(
                    ev,
                    "AD-LDAP-DNS-022",
                    LogDomain::ActiveDirectory,
                    Severity::Critical,
                    format!("DNS {eid} (ServerLevelPluginDll)"),
                    ev.target_object.clone(),
                    format!(
                        "DNS Server Event `{eid}` loaded or configured `ServerLevelPluginDll` on `{}` — classic Domain Controller SYSTEM code execution backdoor.",
                        non_empty(&ev.computer, "DC")
                    ),
                    format!(
                        "DC `{}`의 DNS 서버에서 `ServerLevelPluginDll` DLL 로드/설정(Event {eid})이 탐지되었습니다. DNSAdmins 권한을 악용한 DC SYSTEM 권한 백도어 기법입니다.",
                        non_empty(&ev.computer, "DC")
                    ),
                ));
            }
            1200 | 1202 if low.contains("adfs") || low.contains("token") || ch_low.contains("ad fs") => {
                out.push(make_finding(
                    ev,
                    "AD-LDAP-DNS-022",
                    LogDomain::ActiveDirectory,
                    Severity::High,
                    format!("ADFS {eid} (Token/DKM Audit)"),
                    ev.effective_actor().to_string(),
                    format!(
                        "AD FS Event `{eid}` on `{}` by `{}` — inspect for Golden SAML token-signing certificate extraction.",
                        non_empty(&ev.computer, "ADFS"),
                        ev.effective_actor()
                    ),
                    format!(
                        "AD FS 서버 `{}`에서 `{}` 계정의 토큰/서명키 관련 이벤트(`{eid}`)가 발생했습니다. Golden SAML 인증서 탈취 여부를 확인하세요.",
                        non_empty(&ev.computer, "ADFS"),
                        ev.effective_actor()
                    ),
                ));
            }
            _ => {}
        }
    }

    fn check_ntlm_operational(&self, ev: &OnPremEvent, eid: u32, out: &mut Vec<ForensicFinding>) {
        let ch_low = ev.channel.to_ascii_lowercase();
        let prov_low = ev.provider.to_ascii_lowercase();
        if !ch_low.is_empty() && !ch_low.contains("ntlm") && !prov_low.contains("ntlm") {
            return;
        }
        let low = ev.raw_excerpt.to_ascii_lowercase();
        if low.contains("ntlm v1") || low.contains("ntlmv1") || low.contains("blocked") || low.contains("audit") {
            out.push(make_finding(
                ev,
                "AD-NTLMV1-021",
                LogDomain::ActiveDirectory,
                Severity::Medium,
                format!("NTLM Operational {eid}"),
                non_empty(&ev.target_user, ev.effective_actor()).to_string(),
                format!(
                    "NTLM Operational audit Event `{eid}` on `{}` from `{}` — inspect for legacy NTLM relay/coercion path.",
                    non_empty(&ev.computer, "DC"),
                    non_empty(&ev.source_ip, &ev.source_host)
                ),
                format!(
                    "`{}` 서버의 NTLM 감사 로그(Event {eid}, 출발지 `{}`)에서 비정상 NTLM 인증 경로가 기록되었습니다. NTLM Relay/다운그레이드 여부를 확인하세요.",
                    non_empty(&ev.computer, "DC"),
                    non_empty(&ev.source_ip, &ev.source_host)
                ),
            ));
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
        // The machine account adding a local member is the operating system provisioning its own
        // first accounts (setup, OOBE, imaging), not a person escalating privileges.
        let host_prefix = ev
            .computer
            .split('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let actor_low = actor.to_ascii_lowercase();
        let own_machine_account = actor_low.ends_with('$')
            && (actor_low.starts_with("workgroup\\")
                || (!host_prefix.is_empty()
                    && actor_low.trim_end_matches('$').ends_with(&host_prefix)));
        let local_group = group_low == "administrators" || group_low == "remote desktop users";
        let severity = if own_machine_account && local_group && !rapid_backdoor {
            Severity::Low
        } else if local_group && !rapid_backdoor {
            // A person adding a local member is routine administration; domain-level groups and
            // an account added right after its creation stay Critical.
            Severity::High
        } else {
            Severity::Critical
        };
        out.push(make_finding(
            ev,
            "AD-PRIV-ESC-007",
            LogDomain::ActiveDirectory,
            severity,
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
        let ch_low = ev.channel.to_ascii_lowercase();
        if !ch_low.is_empty() && ch_low != "security" && !ch_low.contains("certificate") {
            return;
        }
        let low = ev.raw_excerpt.to_ascii_lowercase();
        let has_san_abuse = low.contains("san:")
            || low.contains("upn=")
            || low.contains("enrollee_supplies_subject")
            || low.contains("editf_attributesubjectaltname2")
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
        let text = if ev.is_sysmon() {
            if ev.event_id != Some(1) {
                return;
            }
            format!("{} {}", ev.command_line, ev.process_name)
        } else {
            format!("{} {}", ev.command_line, ev.raw_excerpt)
        }
        .to_ascii_lowercase();
        if text.len() < 8 {
            return;
        }
        // Credential dump indicators (NTDS.dit / SAM / LSASS / Mimikatz / bypass dumpers)
        if text.contains("ntdsutil") && (text.contains("ifm") || text.contains("ntds.dit"))
            || text.contains("reg save hklm\\sam")
            || text.contains("reg.exe save hklm\\sam")
            || text.contains("reg save hklm\\system")
            || text.contains("reg save hklm\\security")
            || contains_digest(&text, &indicator_digest!("comsvcs.dll"))
                && (contains_digest(&text, &indicator_digest!("minidump")) || text.contains("#24"))
            || contains_any_digest(
                &text,
                &[
                    indicator_digest!("sekurlsa::"),
                    indicator_digest!("lsadump::dcsync"),
                    indicator_digest!("dpapi::masterkey"),
                    indicator_digest!("sharpdpapi"),
                    indicator_digest!("mimikatz"),
                    indicator_digest!("nanodump"),
                    indicator_digest!("handlekatz"),
                    indicator_digest!("ppldump"),
                    indicator_digest!("pypykatz"),
                    indicator_digest!("secretsdump"),
                ],
            )
            || text.contains("createdump.exe") && text.contains("lsass")
            || text.contains("sqldumper.exe")
            || text.contains("procdump") && text.contains("lsass")
            || text.contains("esentutl") && text.contains("ntds.dit")
            || text.contains("uselogoncredential")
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
        if contains_any_digest(
            &text,
            &[
                indicator_digest!("sharphound"),
                indicator_digest!("invoke-bloodhound"),
                indicator_digest!("bloodhound-python"),
                indicator_digest!("adfind.exe"),
                indicator_digest!("adfind -f"),
                indicator_digest!("powerview"),
                indicator_digest!("certify.exe"),
                indicator_digest!("certipy"),
            ],
        ) || text.contains("nltest /dclist")
            || text.contains("nltest /domain_trusts")
            || text.contains("net group \"domain admins\" /domain")
            || contains_digest(&text, &indicator_digest!("rubeus"))
                && (text.contains("kerberoast") || text.contains("asreproast"))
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
    let method = infer_attack_method(ev, &event_or_status);
    let outcome = infer_attack_outcome(ev);
    let timestamp_utc = if ev.timestamp_ms > 0 {
        unix_ms_to_iso_utc(ev.timestamp_ms)
    } else {
        String::from("unknown")
    };
    let sample_evidence = Some(crate::model::SampleEvidence::from_event(ev, &timestamp_utc));
    ForensicFinding {
        timestamp_ms: ev.timestamp_ms,
        timestamp_utc,
        rule_id: rule_id.to_string(),
        domain,
        severity,
        mitre_id: spec.mitre_id.to_string(),
        mitre_tactic: spec.mitre_tactic.to_string(),
        host: ev.computer.clone(),
        event_or_status,
        actor: ev.effective_actor().to_string(),
        target_account: ev.target_user.clone(),
        source_ip: ev.source_ip.clone(),
        source_host: ev.source_host.clone(),
        proxy_ip: ev.proxy_ip.clone(),
        method,
        outcome,
        target,
        evidence_summary_en: summary_en,
        evidence_summary_ko: summary_ko,
        source_file: ev.source_file.clone(),
        source_pointer: ev.source_pointer.clone(),
        sample_evidence,
    }
}

fn infer_attack_method(ev: &OnPremEvent, event_or_status: &str) -> String {
    if ev.domain == Some(LogDomain::HttpErr) {
        return format!(
            "HTTP.sys {} {} ({})",
            non_empty(&ev.http_method, "HTTP"),
            truncate_one_line(&ev.http_uri, 60),
            non_empty(&ev.httperr_reason, "HTTPERR")
        );
    }
    if !ev.http_uri.is_empty() {
        return format!(
            "HTTP {} {}",
            non_empty(&ev.http_method, "REQ"),
            truncate_one_line(&ev.http_uri, 70)
        );
    }
    if !ev.command_line.is_empty() {
        let proc_short = ev
            .process_name
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&ev.process_name);
        if !proc_short.is_empty() {
            return format!(
                "{proc_short}: {}",
                truncate_one_line(&ev.command_line, 80)
            );
        }
        return truncate_one_line(&ev.command_line, 90);
    }
    if let Some(lt) = ev.logon_type {
        let auth = non_empty(&ev.auth_package, "WindowsAuth");
        return format!("LogonType {lt} / {auth} ({event_or_status})");
    }
    event_or_status.to_string()
}

fn infer_attack_outcome(ev: &OnPremEvent) -> String {
    if ev.domain == Some(LogDomain::HttpErr) {
        return format!(
            "Kernel Rejected ({})",
            non_empty(&ev.httperr_reason, "HTTPERR")
        );
    }
    if let Some(st) = ev.http_status {
        return if (200..300).contains(&st) {
            format!("Success (HTTP {st})")
        } else if (300..400).contains(&st) {
            format!("Redirected / Unconfirmed (HTTP {st})")
        } else if matches!(st, 401 | 403) {
            format!("Auth/Access Denied (HTTP {st})")
        } else if matches!(st, 400 | 404 | 405 | 406 | 414 | 429) {
            format!("Blocked / Not Found (HTTP {st})")
        } else if st >= 500 {
            format!("Server Error — Verify Impact (HTTP {st})")
        } else {
            format!("Error/Blocked (HTTP {st})")
        };
    }
    match ev.event_id {
        Some(4624 | 21 | 25 | 1149 | 91 | 169) => String::from("Success (Logon/Session Established)"),
        Some(4625 | 4771 | 4776) => {
            if !ev.sub_status.is_empty() {
                format!("Failed ({})", ev.sub_status)
            } else {
                String::from("Failed (Auth Denied)")
            }
        }
        Some(4740) => String::from("Locked Out (4740)"),
        Some(4662 | 4768 | 4769 | 4728 | 4732 | 4756 | 5136 | 7045 | 4698 | 1102 | 104) => {
            String::from("Executed / Succeeded")
        }
        Some(4688 | 1 | 4104 | 4103) => String::from("Executed (Process/Script)"),
        _ => String::from("Observed"),
    }
}

/// Returns true only for real routable/private IPv4 or IPv6 literals, excluding placeholders
/// such as `WORKSTATION`, `local`, `-`, `::`, `0.0.0.0`, `127.0.0.1`, `::1`, or hostnames.
pub(crate) fn is_valid_network_source_ip(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty()
        || s == "-"
        || s == "::"
        || s == "::1"
        || s == "0.0.0.0"
        || s == "127.0.0.1"
        || s.eq_ignore_ascii_case("localhost")
        || s.eq_ignore_ascii_case("local")
        || s.eq_ignore_ascii_case("workstation")
        || s.eq_ignore_ascii_case("unknown")
        || s.eq_ignore_ascii_case("n/a")
    {
        return false;
    }
    let clean = s.strip_prefix("::ffff:").unwrap_or(s);
    clean.parse::<std::net::IpAddr>().is_ok()
}

/// Distinguish legitimate Domain Controller self-backup (`DC$` / `SYSTEM` running Windows Backup
/// `wbengine.exe`, `vssvc.exe`, `lsass.exe`, or authorized enterprise backup daemons) from
/// interactive credential extraction tools (`ntdsutil`, `esentutl`, `vssadmin`, `powershell`, etc.).
pub(crate) fn is_legitimate_dc_backup_ntds_access(ev: &OnPremEvent) -> bool {
    // Fast-path: check actor identity before allocating lowercase strings.
    let actor = ev.effective_actor();
    let actor_short = actor.rsplit('\\').next().unwrap_or(actor).trim();
    let is_dc_or_system = actor_short.ends_with('$')
        || actor_short.eq_ignore_ascii_case("system")
        || actor_short.eq_ignore_ascii_case("nt authority\\system");
    if !is_dc_or_system {
        return false;
    }

    let cmd_low = ev.command_line.to_ascii_lowercase();
    let proc_low = ev.process_name.to_ascii_lowercase();
    let raw_low = ev.raw_excerpt.to_ascii_lowercase();
    let combined = format!("{proc_low} {cmd_low}");

    let attack_tools = [
        "ntdsutil",
        "esentutl",
        "vssadmin",
        "wmic",
        "powershell",
        "pwsh",
        "cmd.exe",
        "diskshadow",
        "robocopy",
        "xcopy",
        "impacket",
        "7z.exe",
        "7za.exe",
        "python",
    ];
    if attack_tools.iter().any(|t| combined.contains(t) || raw_low.contains(t))
        || contains_any_digest(
            &combined,
            &[
                indicator_digest!("secretsdump"),
                indicator_digest!("mimikatz"),
            ],
        )
        || contains_any_digest(
            &raw_low,
            &[
                indicator_digest!("secretsdump"),
                indicator_digest!("mimikatz"),
            ],
        )
    {
        return false;
    }

    let legit_backup_procs = [
        "wbengine.exe",
        "vssvc.exe",
        "lsass.exe",
        "svchost.exe",
        "veeam",
        "beremote.exe",
        "dpmra.exe",
        "cvd.exe",
        "clbackup.exe",
        "ntbackup.exe",
    ];
    legit_backup_procs
        .iter()
        .any(|p| proc_low.contains(p) || raw_low.contains(p))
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
