//! High-ROI On-Premises Intrusion Detector Suite (`GAP-001`..`GAP-106`, `GAP-116`).
//!
//! Pure-Rust, bounded-memory, sliding-window detectors extending the core AD / Windows / Exchange
//! analyzers across:
//! - Advanced Active Directory / Kerberos / ADCS ESC1~15 / Hybrid Entra / ADFS / LAPS / gMSA / Coercion->Relay
//! - Advanced Windows Host / Sysmon (2, 6, 7, 8, 16, 25) / WinRM / WMI / DCOM / RDP Hijack / BitLocker
//! - Advanced Web / IIS Native Module / .NET ViewState / SharePoint / Behavioral Webshell / Exfil / Blind SQLi
//! - Linux Server (`auth.log`/`secure`, `auditd`, `cron`, `systemd`, PAM, LKM/eBPF, fileless, web-daemon shell)
//! - Database Servers (MSSQL, PostgreSQL, MySQL/MariaDB, Oracle, Redis, MongoDB, Elasticsearch, Bulk Dump)
//! - Edge VPN / Firewall / RADIUS / VMware ESXi / Hyper-V / Backup / SCCM-WSUS / SMB Mass Ransomware / Vault / BMC / K8s
#![forbid(unsafe_code)]
#![deny(clippy::all)]

mod sql_server;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_domain_core::indicator_digest;
use fdai_domain_core::subscription_security_shield::threat_signature_engine::indicator_digest::contains_any_digest;

use crate::detectors::active_directory::make_finding;
use crate::detectors::ransomware_precursor::parse_access_mask;
use crate::detectors::win110_coverage::routine_timestamp_writer;
use crate::model::{ForensicFinding, LogDomain, OnPremEvent, Severity};

const WINDOW_5M_MS: i64 = 5 * 60 * 1000;
const WINDOW_15M_MS: i64 = 15 * 60 * 1000;
const WINDOW_1M_MS: i64 = 60 * 1000;
const MAX_STATE_KEYS: usize = 4_096;
const FILE_ACTIVITY_MIN_TARGETS: usize = 40;
const FILE_CREATE_MIN_TARGETS: usize = 100;

#[derive(Default)]
struct FileActivityWindow {
    newest_ms: i64,
    targets: BTreeMap<String, i64>,
    reported: bool,
}

/// Unified stateful detector covering high-ROI on-premises server attack patterns with sliding time windows.
#[derive(Default)]
pub struct OnPremInfraDetector {
    installer_processes: crate::detectors::win110_coverage::InstallerProcesses,
    /// Sliding-window SSH/VPN/MSSQL/SMTP failures by source IP: `ip -> deque<(ts_ms, actor)>`
    auth_fails_by_ip: BTreeMap<String, VecDeque<(i64, String)>>,
    auth_brute_alerted: BTreeSet<(String, String)>,
    /// Recent NTLM Coercion DC pipes (`5145`): `dc_host -> last_ts_ms`
    coercion_events: BTreeMap<String, i64>,
    /// Machine accounts recently created (`4741`) for noPac / MAQ abuse: `actor -> deque<(ts_ms, acct)>`
    machine_accts_created: BTreeMap<String, VecDeque<(i64, String)>>,
    /// Recent LAPS password reads (`4662`): `actor -> deque<ts_ms>`
    laps_reads: BTreeMap<String, VecDeque<i64>>,
    laps_alerted: BTreeSet<String>,
    /// Recent Kerberos TGT IP per actor (`4768`) for Pass-the-Ticket IP drift (`4769`)
    tgt_ip_by_actor: BTreeMap<String, (i64, String)>,
    ptt_alerted: BTreeSet<(String, String)>,
    file_activity: BTreeMap<(String, String, u32), FileActivityWindow>,
    untracked_file_activity: u64,
    /// Internal port-scan tracker (`source_ip -> deque<(ts_ms, dest_target)>`) (`GAP-097`)
    port_scan_targets: BTreeMap<String, VecDeque<(i64, String)>>,
    port_scan_alerted: BTreeSet<String>,
    /// Behavioral webshell tracker: `uri -> (ips_set, post_no_ref_200_count)` (`GAP-056`)
    rare_script_posts: BTreeMap<String, (BTreeSet<String>, u32)>,
    webshell_beh_alerted: BTreeSet<String>,
    /// Blind SQLi repeated latency spikes per `(ip, uri)` (`GAP-054`)
    blind_sqli_slow: BTreeMap<(String, String), u32>,
    blind_sqli_alerted: BTreeSet<(String, String)>,
    /// Bulk Vault/PAM secret reads per actor (`GAP-102`)
    vault_reads: BTreeMap<String, VecDeque<i64>>,
    vault_alerted: BTreeSet<String>,
}

struct LoweredEvent {
    cmd: String,
    raw: String,
    target: String,
    uri: String,
    proc: String,
    parent: String,
}

impl OnPremInfraDetector {
    pub(super) fn untracked_file_activity(&self) -> u64 {
        self.untracked_file_activity
    }

    pub fn evaluate(
        &mut self,
        ev: &OnPremEvent,
        domain: LogDomain,
        out: &mut Vec<ForensicFinding>,
    ) {
        self.installer_processes.observe(ev);
        let low = LoweredEvent {
            cmd: ev.command_line.to_ascii_lowercase(),
            raw: ev.raw_excerpt.to_ascii_lowercase(),
            target: ev.target_object.to_ascii_lowercase(),
            uri: ev.http_uri.to_ascii_lowercase(),
            proc: ev.process_name.to_ascii_lowercase(),
            parent: ev.parent_process.to_ascii_lowercase(),
        };

        // 1. Advanced AD / Kerberos / ADCS / Hybrid Entra (`GAP-001`..`GAP-020`)
        if matches!(domain, LogDomain::ActiveDirectory | LogDomain::WindowsEvent) {
            self.eval_advanced_ad(ev, &low.cmd, &low.raw, &low.target, out);
            self.eval_advanced_windows(ev, &low, out);
        }

        // 2. Advanced Web / IIS / Exchange / SharePoint (`GAP-047`..`GAP-060`)
        if matches!(domain, LogDomain::IisW3c | LogDomain::ExchangeServer | LogDomain::HttpErr | LogDomain::WindowsEvent) {
            self.eval_advanced_web_exchange(ev, domain, &low.uri, &low.cmd, &low.raw, out);
        }

        // 3. Linux Server (`GAP-062`..`GAP-078`)
        if domain == LogDomain::LinuxSystem {
            self.eval_linux(ev, &low.cmd, &low.raw, &low.target, out);
        }

        // 4. Database Servers (`GAP-079`..`GAP-088`)
        if matches!(domain, LogDomain::DatabaseAudit | LogDomain::WindowsEvent | LogDomain::LinuxSystem) {
            self.eval_database(ev, domain, &low.cmd, &low.raw, out);
        }

        // 5. Edge VPN / Firewall / Virtualization / Backup / SCCM / SMB-NAS / Vault / BMC / K8s (`GAP-089`..`GAP-106`)
        self.eval_edge_infra(ev, domain, &low, out);

        // 6. Pre-Ransomware Kill-Chain Signals & Round-2 Live Triage Ingestion
        crate::detectors::ransomware_precursor::evaluate_pre_ransomware_and_triage(
            ev,
            domain,
            &low.cmd,
            &low.raw,
            &low.proc,
            &low.target,
            out,
        );
    }

    // =========================================================================
    // Group 1: Advanced Active Directory / ADCS / Hybrid (`GAP-001`..`GAP-020`)
    // =========================================================================
    fn eval_advanced_ad(
        &mut self,
        ev: &OnPremEvent,
        low_cmd: &str,
        low_raw: &str,
        low_target: &str,
        out: &mut Vec<ForensicFinding>,
    ) {
        let eid = ev.event_id;
        let actor = ev.effective_actor();
        let actor_low = actor.to_ascii_lowercase();

        // GAP-003 & GAP-014: MachineAccountQuota (`4741`) + noPac rename (`4781`) + RBCD (`5136`)
        if eid == Some(4741) && !actor_low.is_empty() && !actor_low.ends_with('$') {
            let target_acct = ev.target_user.clone();
            if self.machine_accts_created.len() < MAX_STATE_KEYS {
                let q = self.machine_accts_created.entry(actor_low.clone()).or_default();
                evict_before(q, ev.timestamp_ms, WINDOW_15M_MS);
                q.push_back((ev.timestamp_ms, target_acct.to_ascii_lowercase()));
                if q.len() >= 3 {
                    out.push(make_finding(
                        ev,
                        "AD-MAQ-RBCD-023",
                        LogDomain::ActiveDirectory,
                        Severity::High,
                        String::from("MachineAccountQuota Bulk Computer Creation"),
                        target_acct,
                        format!("Non-machine account `{actor}` created {} computer accounts within 15m (possible RBCD / MAQ=10 abuse).", q.len()),
                        format!("일반 계정 `{actor}`이 15분 내 컴퓨터 계정을 {}개 생성했습니다. MachineAccountQuota 악용(RBCD/noPac 사전 단계) 가능성이 높습니다.", q.len()),
                    ));
                }
            }
        }
        if eid == Some(4781) {
            let old_name = ev.field_ci("OldTargetUserName").unwrap_or("").to_ascii_lowercase();
            let new_name = ev.field_ci("NewTargetUserName").unwrap_or("").to_ascii_lowercase();
            if old_name.ends_with('$') && !new_name.is_empty() && !new_name.ends_with('$') {
                out.push(make_finding(
                    ev,
                    "AD-NOPAC-024",
                    LogDomain::ActiveDirectory,
                    Severity::Critical,
                    String::from("noPac SamAccountName Spoofing (CVE-2021-42278/42287)"),
                    format!("{old_name} -> {new_name}"),
                    format!("Machine account `{old_name}` renamed to `{new_name}` without trailing `$` (classic noPac DC impersonation exploit)."),
                    format!("머신 계정 `{old_name}`이 `$` 없는 `{new_name}`으로 개명되었습니다 (noPac / CVE-2021-42278·42287 도메인 관리자 권한 탈취 기법)."),
                ));
            }
        }

        // GAP-004: ADCS ESC2/3/5/6/7/9/10/11/13/15 (`4886`/`4887`/`4898`/`4899`/`4900`)
        let ch_low = ev.channel.to_ascii_lowercase();
        let is_sec_or_empty = ch_low.is_empty() || ch_low == "security";
        if matches!(eid, Some(4886 | 4887 | 4898 | 4899 | 4900))
            && (is_sec_or_empty || ch_low.contains("certificate"))
        {
            if matches!(eid, Some(4899 | 4900)) || low_raw.contains("manageca") || low_raw.contains("managecertificates") || low_raw.contains("editf_attributesubjectaltname2") {
                out.push(make_finding(
                    ev,
                    "AD-ADCS-ESC-FULL-025",
                    LogDomain::ActiveDirectory,
                    Severity::Critical,
                    format!("ADCS CA/Template Security Change (Event {})", eid.unwrap_or(0)),
                    ev.target_object.clone(),
                    format!("ADCS CA configuration/ACL or certificate template modified (Event {:?}: ESC6/ESC7/ESC4 risk).", eid),
                    format!("ADCS 인증기관(CA) 설정·권한(ManageCA/SAN 플래그) 또는 인증서 템플릿이 변경되었습니다 (Event {:?} — ESC4/6/7 도메인 장악 위험).", eid),
                ));
            } else if low_raw.contains("1.3.6.1.4.1.311.20.2.1") || low_raw.contains("2.5.29.37.0") || low_raw.contains("san:") || low_raw.contains("upn=") {
                out.push(make_finding(
                    ev,
                    "AD-ADCS-ESC-FULL-025",
                    LogDomain::ActiveDirectory,
                    Severity::High,
                    String::from("ADCS ESC1/ESC2/ESC3 Privileged Enrollment"),
                    ev.target_object.clone(),
                    String::from("Certificate request/issuance with SAN override, AnyPurpose EKU, or Enrollment Agent OID (ESC1/2/3)."),
                    String::from("SAN 사칭·AnyPurpose·Enrollment Agent EKU가 포함된 고위험 인증서 요청/발급(ADCS ESC1/2/3)이 탐지되었습니다."),
                ));
            }
        }

        // GAP-005 & GAP-006 & GAP-007: Golden gMSA, LAPS Bulk Read, ADFS Golden SAML (`4662`)
        if eid == Some(4662) {
            if low_raw.contains("msds-managedpassword") || low_target.contains("msds-managedpassword") {
                out.push(make_finding(
                    ev,
                    "AD-GMSA-DUMP-026",
                    LogDomain::ActiveDirectory,
                    Severity::Critical,
                    String::from("gMSA Managed Password Read (4662)"),
                    ev.target_object.clone(),
                    format!("Account `{actor}` read `msDS-ManagedPassword` attribute (Golden gMSA credential theft)."),
                    format!("계정 `{actor}`이 gMSA 서비스 계정 암호 속성(`msDS-ManagedPassword`)을 조회했습니다 (Golden gMSA 탈취 의심)."),
                ));
            }
            if (low_raw.contains("ms-mcs-admpwd")
                || low_raw.contains("mslaps-password")
                || low_raw.contains("mslaps-encryptedpassword"))
                && self.laps_reads.len() < MAX_STATE_KEYS
            {
                let q = self.laps_reads.entry(actor_low.clone()).or_default();
                evict_ts_before(q, ev.timestamp_ms, WINDOW_15M_MS);
                q.push_back(ev.timestamp_ms);
                if q.len() >= 5 && self.laps_alerted.insert(actor_low.clone()) {
                    out.push(make_finding(
                        ev,
                        "AD-LAPS-HARVEST-027",
                        LogDomain::ActiveDirectory,
                        Severity::Critical,
                        String::from("Bulk LAPS Local Admin Password Harvesting (4662)"),
                        format!("{} hosts", q.len()),
                        format!("Account `{actor}` read LAPS local administrator passwords for {}+ servers within 15m.", q.len()),
                        format!("계정 `{actor}`이 15분 내 {}대 이상 서버의 LAPS 로컬 관리자 암호를 대량 열람했습니다.", q.len()),
                    ));
                }
            }
            if low_raw.contains("cn=adfs") || low_raw.contains("adfsdump") || low_target.contains("cn=adfs") {
                out.push(make_finding(
                    ev,
                    "AD-ADFS-GOLDEN-SAML-028",
                    LogDomain::ActiveDirectory,
                    Severity::Critical,
                    String::from("ADFS DKM Key Read / Golden SAML (4662)"),
                    ev.target_object.clone(),
                    format!("Account `{actor}` accessed ADFS DKM container in AD (Token Signing Certificate / Golden SAML theft)."),
                    format!("계정 `{actor}`이 AD 내 ADFS DKM 암호화 키 컨테이너에 접근했습니다 (Golden SAML 위조 위험)."),
                ));
            }
        }

        // GAP-008: Hybrid Entra Connect (`MSOL_*` / `AZUREADSSOACC$` / `ADSync`)
        if low_raw.contains("azureadssoacc") || low_raw.contains("msol_") || low_cmd.contains("adsync") || low_target.contains("azureadssoacc") {
            let risky_ctx = matches!(eid, Some(4769 | 4662 | 4688 | 1))
                || low_cmd.contains("adsync")
                || low_raw.contains("0x17");
            if risky_ctx {
                out.push(make_finding(
                    ev,
                    "AD-HYBRID-ENTRA-029",
                    LogDomain::ActiveDirectory,
                    Severity::Critical,
                    String::from("Hybrid Entra Connect / Seamless SSO Targeting"),
                    if !ev.target_object.is_empty() { ev.target_object.clone() } else { String::from("AZUREADSSOACC/MSOL") },
                    format!("Sensitive access to Hybrid Identity sync identity (`MSOL_*` / `AZUREADSSOACC$` / `ADSync`) by `{actor}` (On-Prem -> Cloud takeover vector)."),
                    String::from("온프레미스↔클라우드 하이브리드 동기화 계정(`MSOL_*` / `AZUREADSSOACC$` / `ADSync`)에 대한 민감 접근이 탐지되었습니다. 전사 Entra ID 장악 경로입니다."),
                ));
            }
        }

        // GAP-009: DCShadow (`4928`/`4929`/`5137` `nTDSDSA`)
        if (is_sec_or_empty && matches!(eid, Some(4928 | 4929)))
            || (is_sec_or_empty && eid == Some(5137) && low_raw.contains("ntdsdsa"))
        {
            out.push(make_finding(
                ev,
                "AD-DCSHADOW-030",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                format!("DCShadow Rogue DC Registration / Replication (Event {:?})", eid),
                ev.target_object.clone(),
                String::from("Rogue Domain Controller object (`nTDSDSA`) or unexpected AD replication source registered (DCShadow)."),
                String::from("비인가 가짜 도메인 컨트롤러(`nTDSDSA`) 등록 또는 비정상 AD 복제 소스 추가(DCShadow)가 탐지되었습니다."),
            ));
        }

        // GAP-012: DSRM Backdoor (`DsrmAdminLogonBehavior`)
        if low_raw.contains("dsrmadminlogonbehavior") || low_cmd.contains("dsrmadminlogonbehavior") {
            out.push(make_finding(
                ev,
                "AD-DSRM-BACKDOOR-031",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                String::from("DC DSRM Backdoor Activation"),
                String::from("DsrmAdminLogonBehavior"),
                String::from("Registry modification to `DsrmAdminLogonBehavior` enables persistent DC local Administrator network logon."),
                String::from("도메인 컨트롤러의 `DsrmAdminLogonBehavior` 레지스트리 변조가 탐지되었습니다 (DSRM 영구 백도어 활성화)."),
            ));
        }

        // GAP-013: Zerologon (CVE-2020-1472) — strictly separate confirmed anonymous DC machine
        // password reset (`4742 Anonymous`) from legacy vulnerable Netlogon channel alerts (`5805`/`5829`).
        let is_netlogon_sys = ch_low.is_empty()
            || ch_low == "system"
            || ev.provider.to_ascii_lowercase().contains("netlogon");
        if is_sec_or_empty
            && eid == Some(4742)
            && (low_raw.contains("anonymous logon")
                || ev.actor.eq_ignore_ascii_case("anonymous logon")
                || ev.actor.eq_ignore_ascii_case("nt authority\\anonymous logon"))
            && ev.target_user.ends_with('$')
        {
            out.push(make_finding(
                ev,
                "AD-ZEROLOGON-032",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                String::from("Confirmed Zerologon DC Machine Reset (Event 4742 Anonymous)"),
                ev.target_user.clone(),
                format!(
                    "ANONYMOUS LOGON modified DC/computer account `{}` (Event 4742) — confirmed CVE-2020-1472 Zerologon exploitation.",
                    ev.target_user
                ),
                format!(
                    "익명 계정(ANONYMOUS LOGON)이 머신 계정 `{}`을 변경했습니다(Event 4742). CVE-2020-1472 Zerologon 확정 침해 징후로 즉각 대응이 필요합니다.",
                    ev.target_user
                ),
            ));
        } else if is_netlogon_sys && matches!(eid, Some(5805 | 5829)) {
            let sev = Severity::High;
            let label = if eid == Some(5829) {
                "Vulnerable Netlogon Channel Allowed (Event 5829 — Legacy Device Hardening)"
            } else {
                "Netlogon Machine Session Setup Failed (Event 5805)"
            };
            out.push(make_finding(
                ev,
                "AD-NETLOGON-LEGACY-5829",
                LogDomain::ActiveDirectory,
                sev,
                String::from(label),
                if !ev.target_user.is_empty() {
                    ev.target_user.clone()
                } else {
                    ev.computer.clone()
                },
                format!(
                    "Netlogon Event {:?} observed on `{}` — non-compliant/legacy device used vulnerable Netlogon secure channel (not confirmed Zerologon breach; enforce `FullSecureChannelProtection` and remediate legacy device).",
                    eid, ev.computer
                ),
                format!(
                    "`{}`에서 Netlogon Event {:?}가 발생했습니다. 확정 Zerologon 침해가 아닌 레거시 장비(NAS/Linux/구형 OS 등)의 취약 Netlogon 보안 채널 경고로, 장비 패치 및 `FullSecureChannelProtection` 강제 적용이 필요합니다.",
                    ev.computer, eid
                ),
            ));
        }

        // GAP-016: Coercion (`5145` RPC pipe) -> NTLM Relay (`4624` DC$ logon within 60s)
        if eid == Some(5145)
            && (low_raw.contains("efsrpc")
                || low_raw.contains("efsr")
                || low_raw.contains("spoolss")
                || low_raw.contains("netdfs"))
            && !ev.computer.is_empty()
            && self.coercion_events.len() < MAX_STATE_KEYS
        {
            self.coercion_events
                .insert(ev.computer.to_ascii_lowercase(), ev.timestamp_ms);
        }
        if eid == Some(4624) && ev.target_user.ends_with('$') && ev.auth_package.to_ascii_lowercase().contains("ntlm") {
            let dc_name = ev.target_user.trim_end_matches('$').to_ascii_lowercase();
            if let Some(&coerce_ts) = self.coercion_events.get(&dc_name) {
                if ev.timestamp_ms >= coerce_ts && (ev.timestamp_ms - coerce_ts) <= WINDOW_1M_MS {
                    out.push(make_finding(
                        ev,
                        "AD-COERCION-RELAY-CHAIN-033",
                        LogDomain::ActiveDirectory,
                        Severity::Critical,
                        String::from("Coercion -> NTLM Relay Confirmed Chain"),
                        ev.target_user.clone(),
                        format!("Machine account `{}` authenticated over NTLM to `{}` within 60s of RPC coercion pipe access.", ev.target_user, ev.computer),
                        format!("RPC 강제 인증(PetitPotam/PrinterBug 등) 직후 60초 내에 머신 계정 `{}`의 NTLM 릴레이 인증이 `{}`에서 확인되었습니다.", ev.target_user, ev.computer),
                    ));
                }
            }
        }

        // GAP-017: Pass-the-Ticket (TGT issued on IP A, TGS requested on distinct IP B within 15m)
        if eid == Some(4768) && !actor_low.is_empty() && !ev.source_ip.is_empty() && !actor_low.ends_with('$') {
            if self.tgt_ip_by_actor.len() < MAX_STATE_KEYS {
                self.tgt_ip_by_actor.insert(actor_low.clone(), (ev.timestamp_ms, ev.source_ip.clone()));
            }
        } else if eid == Some(4769) && !actor_low.is_empty() && !ev.source_ip.is_empty() && !actor_low.ends_with('$') {
            if let Some((tgt_ts, tgt_ip)) = self.tgt_ip_by_actor.get(&actor_low) {
                if tgt_ip != &ev.source_ip
                    && ev.timestamp_ms >= *tgt_ts
                    && (ev.timestamp_ms - *tgt_ts) <= WINDOW_15M_MS
                    && self.ptt_alerted.insert((actor_low.clone(), ev.source_ip.clone()))
                {
                    out.push(make_finding(
                        ev,
                        "AD-PTT-DRIFT-034",
                        LogDomain::ActiveDirectory,
                        Severity::High,
                        String::from("Pass-the-Ticket Cross-IP Drift (4768 -> 4769)"),
                        format!("{tgt_ip} -> {}", ev.source_ip),
                        format!("Actor `{actor}` obtained TGT from `{tgt_ip}` then requested TGS from different IP `{}` within 15m (Pass-the-Ticket).", ev.source_ip),
                        format!("계정 `{actor}`의 TGT 발급 IP(`{tgt_ip}`)와 15분 내 TGS 요청 IP(`{}`)가 불일치합니다 (Pass-the-Ticket 티켓 이식 의심).", ev.source_ip),
                    ));
                }
            }
        }

        // GAP-019: AD Trust creation / SID Filtering removal (`4706`/`4707`/`4713`/`4716`)
        if matches!(eid, Some(4706 | 4707 | 4713 | 4716)) {
            out.push(make_finding(
                ev,
                "AD-TRUST-MOD-035",
                LogDomain::ActiveDirectory,
                Severity::High,
                format!("AD Domain/Forest Trust Modified (Event {:?})", eid),
                ev.target_object.clone(),
                format!("Active Directory trust relationship created or modified (Event {:?}); verify SID filtering (`Quarantine`) was not disabled.", eid),
                format!("Active Directory 도메인/포리스트 트러스트가 생성·변경되었습니다 (Event {:?}). SID 필터링 해제 및 교차 도메인 백도어 여부를 확인하세요.", eid),
            ));
        }

        // GAP-020: GPO SYSVOL Immediate Scheduled Task / Policy Script Write (ransomware mass deployment).
        // CRITICAL: Event 5145 MUST verify actual write/modify bits in `AccessMask`/`AccessList`;
        // ordinary domain PCs read `ScheduledTasks.xml` every 90 minutes via ReadData (`0x1`/`0x20080`/`0x120089`).
        let rel_target_low = ev
            .field_ci("RelativeTargetName")
            .unwrap_or("")
            .to_ascii_lowercase();
        let share_low = ev.field_ci("ShareName").unwrap_or("").to_ascii_lowercase();
        let gpo_path = format!("{low_target} {rel_target_low}");
        let is_gpo_deploy_target = gpo_path.contains("scheduledtasks.xml")
            || ((share_low.contains("sysvol") || gpo_path.contains("sysvol") || gpo_path.contains("policies\\{"))
                && (gpo_path.contains("services.xml")
                    || gpo_path.contains("scripts\\startup")
                    || gpo_path.contains("scripts\\logon")
                    || gpo_path.contains("scripts\\shutdown")
                    || gpo_path.contains("groups.xml")));
        let is_confirmed_gpo_write = match eid {
            Some(5145) => {
                is_gpo_deploy_target
                    && crate::detectors::ransomware_precursor::has_write_or_modify_access(ev)
            }
            Some(5136) => {
                (is_gpo_deploy_target || low_raw.contains("scheduledtasks.xml"))
                    && !ev
                        .field_ci("OperationType")
                        .unwrap_or("")
                        .eq_ignore_ascii_case("read")
            }
            _ => false,
        };
        if is_confirmed_gpo_write {
            let mask_disp = ev
                .field_ci("AccessMask")
                .or_else(|| ev.field_ci("AccessList"))
                .unwrap_or("write");
            out.push(make_finding(
                ev,
                "AD-GPO-TASK-DEPLOY-036",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                format!("SYSVOL GPO Policy Write (Event {:?}, Access={mask_disp})", eid),
                if !ev.target_object.is_empty() {
                    ev.target_object.clone()
                } else {
                    ev.field_ci("RelativeTargetName").unwrap_or("SYSVOL").to_string()
                },
                format!(
                    "Verified write/modify access (`{mask_disp}`) to SYSVOL GPO execution object `{}` by `{actor}` — classic enterprise-wide ransomware GPO deployment.",
                    if !ev.target_object.is_empty() { &ev.target_object } else { "ScheduledTasks.xml" }
                ),
                format!(
                    "계정 `{actor}`가 SYSVOL GPO 실행 객체(`{}`)에 쓰기/변조 권한(`{mask_disp}`)으로 접근했습니다. 일반 PC의 정상 90분 GPO 읽기(ReadData)가 아닌 실제 수정 행위로, 도메인 전체 랜섬웨어 배포 여부를 즉시 검증하세요.",
                    if !ev.target_object.is_empty() { &ev.target_object } else { "ScheduledTasks.xml" }
                ),
            ));
        }
    }

    // =========================================================================
    // Group 2: Advanced Windows Host / Sysmon / EDR (`GAP-015`, `GAP-021`..`GAP-042`)
    // =========================================================================
    fn eval_advanced_windows(
        &mut self,
        ev: &OnPremEvent,
        low: &LoweredEvent,
        out: &mut Vec<ForensicFinding>,
    ) {
        let low_cmd = low.cmd.as_str();
        let low_raw = low.raw.as_str();
        let low_target = low.target.as_str();
        let low_proc = low.proc.as_str();
        let low_parent = low.parent.as_str();
        let eid = ev.event_id;

        // GAP-015: PrintNightmare (`spoolsv.exe` spawning shell or PrintService 316)
        if (low_parent.contains("spoolsv.exe")
            && (low_proc.contains("cmd.exe")
                || low_proc.contains("powershell")
                || low_proc.contains("rundll32")))
            || (eid == Some(316) && ev.channel.to_ascii_lowercase().contains("printservice"))
        {
            out.push(make_finding(
                ev,
                "WIN-PRINTNIGHTMARE-010",
                LogDomain::WindowsEvent,
                Severity::Critical,
                String::from("PrintNightmare / Spooler RCE"),
                ev.process_name.clone(),
                String::from("Print Spooler (`spoolsv.exe`) loaded an unusual driver or spawned a shell/script child process (CVE-2021-34527)."),
                String::from("Print Spooler(`spoolsv.exe`)에서 비정상 드라이버 로드 또는 셸/스크립트 자식 프로세스 실행(PrintNightmare RCE)이 탐지되었습니다."),
            ));
        }

        // GAP-025: Sysmon Event 7 DLL Side-Loading from writable user/temp paths
        if eid == Some(7)
            && ev.channel.to_ascii_lowercase().contains("sysmon")
            && (low_raw.contains("\\users\\public\\")
                || low_raw.contains("\\programdata\\")
                || low_raw.contains("\\appdata\\local\\temp\\"))
            && (low_raw.contains("signed: false")
                || low_raw.contains("unsigned")
                || low_target.ends_with(".dll"))
        {
            out.push(make_finding(
                ev,
                "WIN-DLL-SIDELOAD-011",
                LogDomain::WindowsEvent,
                Severity::High,
                String::from("DLL Side-Loading from Writable Path (Sysmon 7)"),
                ev.target_object.clone(),
                String::from("Process loaded a DLL from a user-writable directory (`Public`/`ProgramData`/`Temp`), indicative of DLL Side-Loading."),
                String::from("프로세스가 사용자 쓰기 가능 경로(`Public`/`ProgramData`/`Temp`)에서 DLL을 로드했습니다 (DLL Side-Loading 의심)."),
            ));
        }

        // GAP-027: Sysmon Event 8 (CreateRemoteThread) / 25 (ProcessTampering)
        // The session manager, service host, and Sysmon create threads in other processes as part
        // of normal console, service, and telemetry handling.
        let routine_thread_creator = eid == Some(8) && {
            let source = ev.process_name.to_ascii_lowercase().replace('/', "\\");
            let base = source.rsplit('\\').next().unwrap_or("");
            (source.starts_with("c:\\windows\\")
                && matches!(
                    base,
                    "csrss.exe"
                        | "svchost.exe"
                        | "winlogon.exe"
                        | "wininit.exe"
                        | "services.exe"
                        | "smss.exe"
                        | "lsass.exe"
                        | "sysmon.exe"
                        | "sysmon64.exe"
                ))
                || (base == "msmpeng.exe"
                    && source
                        .starts_with("c:\\programdata\\microsoft\\windows defender\\platform\\")
                    && source.split('\\').count() == 7)
        };
        let unscoped_locked_tamper = eid == Some(25)
            && matches!(ev.process_name.trim().to_ascii_lowercase().as_str(), "" | "<unknown process>" | "unknown process")
            && (ev.field_ci("Type").unwrap_or("").to_ascii_lowercase().contains("image is locked for access")
                || low_raw.contains("type=image is locked for access"));
        if matches!(eid, Some(8 | 25))
            && !routine_thread_creator
            && !unscoped_locked_tamper
            && ev.channel.to_ascii_lowercase().contains("sysmon")
        {
            out.push(make_finding(
                ev,
                "WIN-PROC-INJECT-012",
                LogDomain::WindowsEvent,
                Severity::Critical,
                format!("Process Injection / Hollowing (Sysmon {:?})", eid),
                ev.target_object.clone(),
                format!("Sysmon Event {:?} recorded remote thread injection or process hollowing/herpaderping.", eid),
                format!("Sysmon Event {:?}에서 원격 스레드 인젝션 또는 프로세스 할로잉(메모리 C2 상주 기법)이 탐지되었습니다.", eid),
            ));
        }

        // GAP-028: Existing Service Binary / StartType Hijacking (`7040`, `sc config`)
        // Event 7040 layout: param1=DisplayName, param2=OldStartType, param3=NewStartType, param4=ServiceShortName.
        // Only alert when a security/audit/EDR/backup service is explicitly changed TO `disabled`
        // (ignoring `disabled -> auto/demand` re-enables and unrelated app/WSL services).
        let is_7040_sec_disabled = if eid == Some(7040) {
            let p1 = ev.field_ci("param1").unwrap_or("").to_ascii_lowercase();
            let p3 = ev.field_ci("param3").unwrap_or("").to_ascii_lowercase();
            let p4 = ev.field_ci("param4").unwrap_or("").to_ascii_lowercase();
            let svc_ident = if !p1.is_empty() || !p4.is_empty() {
                format!("{p1} {p4}")
            } else {
                low_raw.to_string()
            };
            let new_state_is_disabled = if !p3.is_empty() {
                p3.contains("disabled")
            } else {
                low_raw.contains("to disabled") || low_raw.contains("-> disabled")
            };
            let is_security_svc = svc_ident.contains("windefend")
                || svc_ident.contains("windows defender")
                || svc_ident.contains("wdnissvc")
                || svc_ident.contains("wdfilter")
                || svc_ident.contains("sense")
                || svc_ident.contains("mpssvc")
                || svc_ident.contains("windows firewall")
                || svc_ident.contains("eventlog")
                || svc_ident.contains("windows event log")
                || svc_ident.contains("wscsvc")
                || svc_ident.contains("securityhealthservice")
                || svc_ident.contains("sysmon")
                || svc_ident.contains("csfalcon")
                || svc_ident.contains("sentinelagent")
                || svc_ident.contains("cbdefense")
                || svc_ident.contains("volume shadow copy")
                || svc_ident.contains("vss");
            new_state_is_disabled && is_security_svc
        } else {
            false
        };
        if is_7040_sec_disabled
            || (low_cmd.contains("sc ") && low_cmd.contains("config ") && (low_cmd.contains("binpath") || low_cmd.contains("start= disabled")))
        {
            out.push(make_finding(
                ev,
                "WIN-SVC-TAMPER-013",
                LogDomain::WindowsEvent,
                Severity::High,
                String::from("Service Binary Hijack or Security Service Disabled"),
                ev.target_object.clone(),
                String::from("Existing Windows service `binPath` modified or service start type changed to `disabled` (`sc config` / Event 7040)."),
                String::from("기존 Windows 서비스의 실행 경로(`binPath`) 변조 또는 보안 서비스 시작 유형 `disabled` 변경(Event 7040)이 탐지되었습니다."),
            ));
        }

        // GAP-029: WDigest plaintext credential caching & LSA SSP / Password Filter
        let registry_text = if ev.is_sysmon() {
            match eid {
                Some(1) => low_cmd,
                Some(12..=14) => low_target,
                _ => "",
            }
        } else {
            low_raw
        };
        let has_lsa_ctx = registry_text.contains("lsa")
            || low_cmd.contains("reg ")
            || low_cmd.contains("reg.exe")
            || low_cmd.contains("set-itemproperty")
            || matches!(eid, Some(4657 | 13 | 4688 | 1 | 4104));
        if registry_text.contains("uselogoncredential")
            || low_cmd.contains("uselogoncredential")
            || (has_lsa_ctx && (registry_text.contains("notification packages") || registry_text.contains("security packages")))
        {
            out.push(make_finding(
                ev,
                "WIN-LSA-WDIGEST-014",
                LogDomain::WindowsEvent,
                Severity::Critical,
                String::from("WDigest / LSA SSP / Password Filter Persistence"),
                ev.target_object.clone(),
                String::from("Modification to WDigest (`UseLogonCredential`) or LSA `Security/Notification Packages` enables plaintext password theft."),
                String::from("WDigest 평문 암호 캐시 활성화(`UseLogonCredential`) 또는 LSA SSP/Password Filter DLL 등록이 탐지되었습니다."),
            ));
        }

        // GAP-030: Advanced Persistence (IFEO, Netsh Helper, AppInit_DLLs, Accessibility backdoor)
        if low_cmd.contains("netsh add helper")
            || registry_text.contains("silentprocessexit")
            || registry_text.contains("appinit_dlls")
            || registry_text.contains("image file execution options\\sethc.exe")
            || registry_text.contains("image file execution options\\utilman.exe")
        {
            out.push(make_finding(
                ev,
                "WIN-ADV-PERSIST-015",
                LogDomain::WindowsEvent,
                Severity::Critical,
                String::from("Advanced Windows Persistence (IFEO/Netsh/AppInit/Accessibility)"),
                ev.target_object.clone(),
                String::from("Stealth Windows persistence mechanism detected (IFEO/SilentProcessExit, Netsh Helper, AppInit_DLLs, or sethc/utilman hijack)."),
                String::from("은밀한 Windows 지속성 백도어(IFEO/SilentProcessExit, Netsh Helper, AppInit_DLLs, 접근성 실행파일 교체)가 탐지되었습니다."),
            ));
        }

        // GAP-031: WinRM Remoting (`91`/`169`) & PowerShell v2 Downgrade (`-version 2` / EngineVersion 2.0)
        // Event 400 with EngineVersion 2.0 is a downgrade only when the host is newer; a native
        // 2.0 host (for example Windows 7) reports HostVersion 2.0 as well.
        let engine_v2_under_newer_host = eid == Some(400)
            && low_raw.contains("engineversion=2.0")
            && low_raw
                .split("hostversion=")
                .nth(1)
                .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
                .and_then(|major| major.parse::<u32>().ok())
                .is_some_and(|major| major > 2);
        if low_cmd.contains("-version 2") || low_cmd.contains("-v 2") || engine_v2_under_newer_host
        {
            out.push(make_finding(
                ev,
                "WIN-PSV2-DOWNGRADE-016",
                LogDomain::WindowsEvent,
                Severity::High,
                String::from("PowerShell v2 Downgrade (ScriptBlock Logging Bypass)"),
                ev.command_line.clone(),
                String::from("PowerShell v2 downgrade attack detected to evade AMSI and ScriptBlock (4104) logging."),
                String::from("AMSI 및 ScriptBlock 로깅을 우회하기 위한 PowerShell v2 다운그레이드 실행이 탐지되었습니다."),
            ));
        }

        // GAP-032 & GAP-033: WMI (`WmiPrvSE` child / `5861`) & DCOM (`MMC20.Application`, `ShellWindows`)
        if (low_parent.contains("wmiprvse.exe")
            && (low_proc.contains("cmd.exe") || low_proc.contains("powershell") || low_proc.contains("mshta")))
            || (eid == Some(5861)
                && ev.channel.to_ascii_lowercase().contains("wmi")
                && !(low_raw.contains("scm event log consumer")
                    && !low_raw.contains("commandlineeventconsumer")
                    && !low_raw.contains("activescripteventconsumer")))
            || low_cmd.contains("mmc20.application")
            || low_cmd.contains("9ba05972-f6a8-11cf-a442-00a0c90a8f39")
            || (low_parent.contains("mmc.exe") && low_cmd.contains("-embedding"))
        {
            out.push(make_finding(
                ev,
                "WIN-WMI-DCOM-LATERAL-017",
                LogDomain::WindowsEvent,
                Severity::High,
                String::from("WMI / DCOM Lateral Execution or Permanent Subscription"),
                ev.process_name.clone(),
                String::from("WMI (`WmiPrvSE.exe` shell child / Event 5861 subscription) or DCOM (`MMC20.Application`/`ShellWindows`) lateral movement detected."),
                String::from("WMI(`WmiPrvSE.exe` 셸 실행·Event 5861 영구 구독) 또는 DCOM(`MMC20.Application`/`ShellWindows`) 원격 실행이 탐지되었습니다."),
            ));
        }

        // GAP-034: RDP Session Hijacking (`tscon`, `mstsc /shadow`)
        if low_cmd.contains("tscon ") || low_cmd.contains("mstsc /shadow") || low_cmd.contains("mstsc.exe /shadow") {
            out.push(make_finding(
                ev,
                "WIN-RDP-HIJACK-018",
                LogDomain::WindowsEvent,
                Severity::Critical,
                String::from("RDP Session Hijacking (tscon / shadow)"),
                ev.command_line.clone(),
                String::from("`tscon` or `mstsc /shadow` command used to hijack another user's active RDP session without their password."),
                String::from("암호 없이 타 사용자의 RDP 세션을 가로채는 `tscon` 또는 `mstsc /shadow` 실행이 탐지되었습니다."),
            ));
        }

        // GAP-035: Port Forwarding / Reverse Tunneling (`netsh portproxy`, `ligolo`, `cloudflared`, `plink`)
        if low_cmd.contains("portproxy add")
            || low_cmd.contains("ligolo")
            || low_cmd.contains("cloudflared tunnel")
            || low_cmd.contains("plink ")
            || low_cmd.contains("ssh -r ")
            || low_cmd.contains("rathole")
        {
            out.push(make_finding(
                ev,
                "WIN-PIVOT-TUNNEL-019",
                LogDomain::WindowsEvent,
                Severity::Critical,
                String::from("Port Forwarding / Reverse C2 Tunnel"),
                ev.command_line.clone(),
                String::from("Network pivoting or reverse tunneling tool detected (`netsh portproxy`, `ligolo`, `cloudflared`, `plink`, `ssh -R`)."),
                String::from("내부망 피벗팅·역방향 터널링(`netsh portproxy`, `ligolo`, `cloudflared`, `plink`, `ssh -R`)이 탐지되었습니다."),
            ));
        }

        // GAP-036, 037, 038, 039: AMSI/ETW patch, Firewall Off, Sysmon/EDR Unload, USN Delete/Timestomp
        if contains_any_digest(
            &low_cmd,
            &[
                indicator_digest!("amsiscanbuffer"),
                indicator_digest!("etweventwrite"),
            ],
        ) || script_block_logging_disabled(ev)
        {
            out.push(make_finding(
                ev,
                "WIN-AMSI-ETW-BYPASS-020",
                LogDomain::WindowsEvent,
                Severity::Critical,
                String::from("AMSI / ETW Memory Patch or PS Logging Disable"),
                ev.target_object.clone(),
                String::from("Attempt to patch AMSI/ETW memory APIs or disable PowerShell ScriptBlock logging."),
                String::from("AMSI/ETW 메모리 패칭 또는 PowerShell 로깅 비활성화 시도가 탐지되었습니다."),
            ));
        }
        let firewall_channel = ev.channel.to_ascii_lowercase().contains("firewall");
        if low_cmd.contains("advfirewall set") && low_cmd.contains("state off")
            || ((firewall_channel || eid == Some(4950)) && firewall_event_weakens_exposure(ev, eid))
        {
            out.push(make_finding(
                ev,
                "WIN-FW-TAMPER-021",
                LogDomain::WindowsEvent,
                Severity::High,
                String::from("Windows Firewall Disabled or Rule Modified"),
                ev.command_line.clone(),
                String::from("Windows Defender Firewall profile disabled or inbound allow rule altered."),
                String::from("Windows 방화벽 비활성화 또는 인바운드 허용 규칙 무단 변경이 탐지되었습니다."),
            ));
        }
        // Sysmon event 4 records every service start at boot; only a stop is tampering evidence.
        // Event 16 is a configuration change, which administrators also make, so it ranks lower.
        let sysmon_channel = ev.channel.to_ascii_lowercase().contains("sysmon");
        let sysmon_stopped = eid == Some(4)
            && sysmon_channel
            && ev
                .field_ci("State")
                .is_some_and(|s| s.eq_ignore_ascii_case("stopped"));
        let sysmon_reconfigured = eid == Some(16) && sysmon_channel;
        if low_cmd.contains("fltmc unload")
            || low_cmd.contains("sysmon -u")
            || low_cmd.contains("sysmon64 -u")
            || sysmon_stopped
            || sysmon_reconfigured
        {
            out.push(make_finding(
                ev,
                "WIN-EDR-SYSMON-KILL-022",
                LogDomain::WindowsEvent,
                if sysmon_reconfigured { Severity::Medium } else { Severity::Critical },
                String::from("Sysmon / EDR Filter Driver Unload or Tamper"),
                ev.command_line.clone(),
                String::from("Security telemetry tampering detected (`fltmc unload`, `Sysmon -u`, or Sysmon state/config change)."),
                String::from("보안 에이전트·Sysmon 필터 드라이버 언로드(`fltmc unload`) 또는 서비스 중지/설정 변조가 탐지되었습니다."),
            ));
        }
        if low_cmd.contains("fsutil usn deletejournal")
            || (eid == Some(2)
                && ev.channel.to_ascii_lowercase().contains("sysmon")
                && !routine_timestamp_writer(low_proc)
                && !crate::detectors::win110_coverage::routine_notepad_localization(ev)
                && !self.installer_processes.is_routine_timestamp(ev))
        {
            out.push(make_finding(
                ev,
                "WIN-ANTIFORENSICS-USN-023",
                LogDomain::WindowsEvent,
                Severity::High,
                String::from("USN Journal Deletion / Timestomping"),
                ev.target_object.clone(),
                String::from("Anti-forensics artifact destruction detected (`fsutil usn deletejournal` or Sysmon Event 2 file timestamp manipulation)."),
                String::from("USN 저널 삭제(`fsutil usn deletejournal`) 또는 파일 타임스탬프 조작(Timestomping) 안티포렌식 행위가 탐지되었습니다."),
            ));
        }

        // GAP-041: BitLocker Ransomware (`manage-bde -on`, `Enable-BitLocker`, `cipher /w`)
        if low_cmd.contains("manage-bde") && low_cmd.contains("-on")
            || low_cmd.contains("enable-bitlocker")
            || low_cmd.contains("cipher /w:")
            || (matches!(eid, Some(768 | 775)) && ev.channel.to_ascii_lowercase().contains("bitlocker"))
        {
            out.push(make_finding(
                ev,
                "WIN-BITLOCKER-RANSOM-024",
                LogDomain::WindowsEvent,
                Severity::Critical,
                String::from("Forced BitLocker Encryption / Wipe (Ransomware)"),
                ev.command_line.clone(),
                String::from("Forced BitLocker encryption (`manage-bde -on`/`Enable-BitLocker`) or secure wipe (`cipher /w`) detected (Living-off-the-Land ransomware)."),
                String::from("Windows 내장 BitLocker 강제 암호화(`manage-bde -on`) 또는 `cipher /w` 영구 삭제 실행이 탐지되었습니다 (내장 도구 악용 랜섬웨어 의심)."),
            ));
        }
    }

    // =========================================================================
    // Group 3: Web / IIS / Exchange / SharePoint (`GAP-047`..`GAP-060`)
    // =========================================================================
    fn eval_advanced_web_exchange(
        &mut self,
        ev: &OnPremEvent,
        domain: LogDomain,
        low_uri: &str,
        low_cmd: &str,
        low_raw: &str,
        out: &mut Vec<ForensicFinding>,
    ) {
        // GAP-047: IIS Native Module Backdoor
        if !crate::detectors::win110_coverage::routine_iis_module_registration(ev)
            && ((low_cmd.contains("appcmd") && low_cmd.contains("install module"))
            || low_raw.contains("applicationhost.config") && low_raw.contains("globalmodules"))
        {
            out.push(make_finding(
                ev,
                "WEB-IIS-NATIVE-MODULE-001",
                LogDomain::IisW3c,
                Severity::Critical,
                String::from("IIS Native Module Backdoor Installation"),
                ev.target_object.clone(),
                String::from("IIS native module registration via `appcmd install module` or `applicationHost.config` (fileless APT IIS backdoor)."),
                String::from("`appcmd install module` 또는 `applicationHost.config`를 통한 IIS 네이티브 모듈 백도어 설치가 탐지되었습니다."),
            ));
        }

        // GAP-048: .NET ViewState Deserialization RCE
        if (ev.event_id == Some(1309) || ev.event_id == Some(1316))
            && (low_raw.contains("viewstate") || low_raw.contains("losformatter") || low_raw.contains("objectstateformatter"))
        {
            out.push(make_finding(
                ev,
                "WEB-VIEWSTATE-RCE-002",
                domain,
                Severity::Critical,
                String::from(".NET ViewState Deserialization Exception (CVE-2020-0688)"),
                ev.target_object.clone(),
                String::from("ASP.NET ViewState deserialization exception (`Event 1309/1316`) indicating ViewState RCE exploitation attempt."),
                String::from("ASP.NET ViewState 역직렬화 예외(Event 1309/1316)가 탐지되었습니다. machineKey 탈취 기반 ViewState RCE 공격 가능성이 높습니다."),
            ));
        }

        // GAP-049: Exchange Transport Agent Backdoor
        if low_cmd.contains("install-transportagent") || low_raw.contains("install-transportagent") {
            out.push(make_finding(
                ev,
                "EXCH-TRANSPORT-AGENT-007",
                LogDomain::ExchangeServer,
                Severity::Critical,
                String::from("Exchange Transport Agent Backdoor"),
                ev.target_object.clone(),
                String::from("`Install-TransportAgent` cmdlet executed on Exchange Server (persistent mail interception / RCE backdoor)."),
                String::from("Exchange 서버에서 `Install-TransportAgent` 실행이 탐지되었습니다 (메일 가로채기 및 영구 명령 실행 백도어 기법)."),
            ));
        }

        // GAP-050: SharePoint On-Premises Exploits (CVE-2023-29357, CVE-2025-53770 ToolShell)
        if low_uri.contains("/_layouts/15/toolpane.aspx")
            || (low_uri.contains("/_api/web/siteusers") && ev.http_status == Some(200))
            || low_uri.contains("/_layouts/15/signout.aspx") && ev.http_query.to_ascii_lowercase().contains("toolpane")
        {
            let sp_st = ev.http_status.unwrap_or(0);
            let sp_sev = if (400..500).contains(&sp_st) {
                Severity::Low
            } else if (300..400).contains(&sp_st) {
                Severity::Medium
            } else {
                Severity::Critical
            };
            out.push(make_finding(
                ev,
                "WEB-SHAREPOINT-EXPLOIT-003",
                LogDomain::IisW3c,
                sp_sev,
                String::from("SharePoint Server Exploit (ToolShell / JWT Spoof)"),
                ev.http_uri.clone(),
                format!("High-risk SharePoint Server exploit URI `{}` accessed (CVE-2025-53770 ToolShell / CVE-2023-29357).", ev.http_uri),
                format!("온프레미스 SharePoint 고위험 취약점 경로(`{}`) 접근이 탐지되었습니다 (ToolShell RCE / JWT 사칭 침투 의심).", ev.http_uri),
            ));
        }

        // GAP-055: Sensitive Config / Backup / Source File 200 OK Exfiltration
        if ev.http_status == Some(200) && !low_uri.is_empty() {
            let sensitive = low_uri.ends_with("/.env")
                || low_uri.contains("/.git/config")
                || low_uri.contains("/.git/head")
                || low_uri.contains("/actuator/heapdump")
                || low_uri.contains("/actuator/env")
                || low_uri.ends_with("web.config.bak")
                || low_uri.ends_with("web.config.old")
                || low_uri.ends_with(".sql")
                || low_uri.ends_with(".sql.gz")
                || low_uri.ends_with("backup.zip")
                || low_uri.ends_with("db.bak");
            if sensitive {
                out.push(make_finding(
                    ev,
                    "WEB-SENSITIVE-200-EXFIL-004",
                    domain,
                    Severity::Critical,
                    String::from("Sensitive Backup / Secret File Downloaded (HTTP 200)"),
                    ev.http_uri.clone(),
                    format!("HTTP 200 OK served for sensitive file `{}` to `{}` (credential/source leak confirmed).", ev.http_uri, ev.source_ip),
                    format!("민감 설정·백업·소스 파일(`{}`)이 IP `{}`로 HTTP 200 정상 응답(실제 탈취 성공)되었습니다. 즉시 파일 삭제 및 자격증명 교체 필요.", ev.http_uri, ev.source_ip),
                ));
            }
        }

        // GAP-054: Web Large Data Exfiltration (`sc-bytes >= 50MB` on archive/db/dynamic endpoint) & Blind SQLi latency
        if let Some(sc_bytes) = ev.sc_bytes {
            if sc_bytes >= 50 * 1024 * 1024
                && ev.http_status == Some(200)
                && (low_uri.ends_with(".zip")
                    || low_uri.ends_with(".rar")
                    || low_uri.ends_with(".7z")
                    || low_uri.ends_with(".sql")
                    || low_uri.ends_with(".bak")
                    || low_uri.contains("/api/")
                    || low_uri.contains("/export"))
            {
                out.push(make_finding(
                    ev,
                    "WEB-DATA-EXFIL-BYTES-005",
                    domain,
                    Severity::High,
                    format!("Large Web Data Exfiltration ({:.1} MB)", sc_bytes as f64 / 1_048_576.0),
                    ev.http_uri.clone(),
                    format!("Single HTTP 200 response transferred {:.1} MB from `{}` to `{}`.", sc_bytes as f64 / 1_048_576.0, ev.http_uri, ev.source_ip),
                    format!("단일 HTTP 200 응답으로 `{}`에서 `{}`로 {:.1} MB 대용량 데이터가 반출되었습니다.", ev.http_uri, ev.source_ip, sc_bytes as f64 / 1_048_576.0),
                ));
            }
        }
        if let Some(tt_ms) = ev.time_taken_ms {
            if (4_800..=35_000).contains(&tt_ms)
                && !ev.http_query.is_empty()
                && !ev.source_ip.is_empty()
                && has_blind_sqli_query_markers(&ev.http_query)
            {
                let key = (ev.source_ip.clone(), low_uri.to_string());
                if self.blind_sqli_slow.len() < MAX_STATE_KEYS {
                    let cnt = self.blind_sqli_slow.entry(key.clone()).or_insert(0);
                    *cnt = cnt.saturating_add(1);
                    if *cnt >= 5 && self.blind_sqli_alerted.insert(key) {
                        out.push(make_finding(
                            ev,
                            "WEB-BLIND-SQLI-TIMING-006",
                            domain,
                            Severity::High,
                            format!("Repeated Slow Query Timing Anomaly ({tt_ms}ms x{cnt})"),
                            ev.http_uri.clone(),
                            format!("IP `{}` triggered {cnt}+ repeated 5s~35s query delays on `{}` with SQL-like query markers (possible time-based Blind SQLi).", ev.source_ip, ev.http_uri),
                            format!("IP `{}`가 SQL 구문·메타문자가 포함된 `{}` 쿼리에서 5~35초 지연 응답을 {cnt}회 이상 반복 유발했습니다 (시간 기반 Blind SQL Injection 의심).", ev.source_ip, ev.http_uri),
                        ));
                    }
                }
            }
        }

        // GAP-056: Behavioral Custom Webshell (POST 200 OK without Referer to rare dynamic script from <=2 IPs)
        // Only evaluate Referer absence when the log actually contains a Referer column (IIS logs without
        // `cs(Referer)` in `#Fields:` cannot distinguish Referer-less requests from normal browser form POSTs).
        let referer_observable =
            ev.channel != "IIS-W3C" || ev.field_ci("__has_referer_col").is_some();
        let referer_empty = ev
            .field_ci("referer")
            .or_else(|| ev.field_ci("cs(referer)"))
            .unwrap_or("")
            .is_empty();
        let is_same_subnet_backend = same_ipv4_slash24(&ev.source_ip, &ev.computer);
        let is_drop_or_unusual_ua = is_webshell_drop_path(low_uri) || is_non_browser_ua(&ev.user_agent);
        if referer_observable
            && referer_empty
            && !is_same_subnet_backend
            && ev.http_method.eq_ignore_ascii_case("POST")
            && ev.http_status == Some(200)
            && (low_uri.ends_with(".aspx")
                || low_uri.ends_with(".ashx")
                || low_uri.ends_with(".jsp")
                || low_uri.ends_with(".php"))
            && !ev.source_ip.is_empty()
            && self.rare_script_posts.len() < MAX_STATE_KEYS
        {
            let entry = self.rare_script_posts.entry(low_uri.to_string()).or_default();
            if entry.0.len() < 8 {
                entry.0.insert(ev.source_ip.clone());
            }
            entry.1 = entry.1.saturating_add(1);
            let threshold = if is_drop_or_unusual_ua { 4 } else { 10 };
            if entry.1 >= threshold && entry.0.len() <= 2 && self.webshell_beh_alerted.insert(low_uri.to_string()) {
                out.push(make_finding(
                    ev,
                    "WEB-BEHAVIORAL-WEBSHELL-007",
                    domain,
                    Severity::High,
                    String::from("Behavioral Custom Webshell Pattern (Direct POST 200)"),
                    ev.http_uri.clone(),
                    format!("Script `{}` received {} direct Referer-less HTTP 200 POSTs exclusively from {} IP(s) (`{}`).", ev.http_uri, entry.1, entry.0.len(), ev.source_ip),
                    format!("동적 스크립트 `{}`에 Referer 없는 직접 POST 200 요청이 소수 IP({}개, `{}`)에서만 {}회 집중되었습니다 (알려지지 않은 커스텀 웹셸 행동 패턴).", ev.http_uri, entry.0.len(), ev.source_ip, entry.1),
                ));
            }
        }

        // GAP-057: SMTP Auth Brute Force (`535 5.7.3`)
        if low_raw.contains("535 5.7.3") || low_raw.contains("authentication unsuccessful") {
            self.record_auth_fail(ev, "SMTP-AUTH", LogDomain::ExchangeServer, "EXCH-SMTP-BRUTE-008", out);
        }
    }

    // =========================================================================
    // Group 4: Linux Server Intrusion Detectors (`GAP-062`..`GAP-078`)
    // =========================================================================
    fn eval_linux(
        &mut self,
        ev: &OnPremEvent,
        low_cmd: &str,
        low_raw: &str,
        low_target: &str,
        out: &mut Vec<ForensicFinding>,
    ) {
        // GAP-062: SSH Brute-force & Breakthrough
        if low_raw.contains("failed password") || low_raw.contains("invalid user") {
            self.record_auth_fail(ev, "SSH", LogDomain::LinuxSystem, "LIN-SSH-BRUTE-001", out);
        } else if (low_raw.contains("accepted password") || low_raw.contains("accepted publickey"))
            && !ev.source_ip.is_empty()
            && self.auth_brute_alerted.contains(&("SSH".to_string(), ev.source_ip.clone()))
        {
            out.push(make_finding(
                ev,
                "LIN-SSH-BREACH-002",
                LogDomain::LinuxSystem,
                Severity::Critical,
                String::from("SSH Brute-Force Breakthrough (Accepted Login)"),
                ev.actor.clone(),
                format!("Source IP `{}` succeeded in SSH login as `{}` after prior brute-force failures.", ev.source_ip, ev.actor),
                format!("SSH 무차별 대입을 시도한 IP `{}`가 계정 `{}`로 로그인 돌파에 성공했습니다.", ev.source_ip, ev.actor),
            ));
        }

        // GAP-063: SSH authorized_keys / sshd_config persistence
        if low_cmd.contains("authorized_keys") || low_target.contains("authorized_keys") || low_cmd.contains("sshd_config") {
            out.push(make_finding(
                ev,
                "LIN-SSH-PERSIST-003",
                LogDomain::LinuxSystem,
                Severity::Critical,
                String::from("Linux SSH Key / sshd_config Persistence"),
                ev.target_object.clone(),
                String::from("Modification to SSH `authorized_keys` or `sshd_config` detected."),
                String::from("Linux SSH `authorized_keys` 키 주입 또는 `sshd_config` 변조가 탐지되었습니다."),
            ));
        }

        // GAP-065: UID 0 backdoor / sudoers / /etc/shadow
        if (low_cmd.contains("useradd") && low_cmd.contains("-u 0"))
            || low_cmd.contains("nopasswd: all")
            || low_cmd.contains("/etc/shadow")
            || low_target.contains("/etc/sudoers")
        {
            out.push(make_finding(
                ev,
                "LIN-PRIV-ESC-SUDO-004",
                LogDomain::LinuxSystem,
                Severity::Critical,
                String::from("Linux UID 0 / sudoers / Shadow Credential Access"),
                ev.command_line.clone(),
                String::from("Linux privilege escalation or root backdoor artifact (`UID 0` user, `NOPASSWD: ALL`, or `/etc/shadow` access)."),
                String::from("Linux 루트 백도어(UID 0 생성·`NOPASSWD: ALL` 삽입) 또는 `/etc/shadow` 해시 파일 접근이 탐지되었습니다."),
            ));
        }

        // GAP-066 & GAP-067: SUID/Capabilities & Cron/Systemd persistence
        if low_cmd.contains("chmod +s") || low_cmd.contains("chmod 4755") || low_cmd.contains("setcap ") {
            out.push(make_finding(
                ev,
                "LIN-SUID-CAP-005",
                LogDomain::LinuxSystem,
                Severity::High,
                String::from("Linux SUID / Capabilities Privilege Escalation"),
                ev.command_line.clone(),
                String::from("SUID bit (`chmod +s`/`4755`) or Linux Capabilities (`setcap`) granted for privilege escalation persistence."),
                String::from("권한 상승 지속성을 위한 SUID(`chmod +s`/`4755`) 또는 Linux Capabilities(`setcap`) 설정이 탐지되었습니다."),
            ));
        }
        let is_linux_write_cmd = low_cmd.contains('>')
            || low_cmd.contains("tee ")
            || low_cmd.contains("cp ")
            || low_cmd.contains("mv ")
            || low_cmd.contains("curl ")
            || low_cmd.contains("wget ")
            || low_cmd.contains("chmod ")
            || low_cmd.contains("sed -i")
            || low_cmd.contains("echo ")
            || low_cmd.contains("install ")
            || low_cmd.contains("crontab");
        if (low_cmd.contains("/etc/systemd/system/") && is_linux_write_cmd)
            || low_cmd.contains("system-generators")
            || low_target.contains("/var/spool/cron")
        {
            out.push(make_finding(
                ev,
                "LIN-CRON-SYSTEMD-006",
                LogDomain::LinuxSystem,
                Severity::High,
                String::from("Linux Cron / Systemd Generator Persistence"),
                ev.target_object.clone(),
                String::from("Suspicious modification to Linux `systemd` service/generator or `cron` spool."),
                String::from("Linux `systemd` 서비스/제너레이터 또는 `cron` 스케줄러 백도어 등록이 탐지되었습니다."),
            ));
        }

        // GAP-068 & GAP-069: PAM / LD_PRELOAD & Kernel LKM / eBPF Rootkit
        let is_pam_so_tamper = (low_target.contains("pam_") || low_cmd.contains("pam_"))
            && (low_target.ends_with(".so") || low_cmd.contains(".so"))
            && (is_linux_write_cmd || low_raw.contains("openat") || low_raw.contains("rename"));
        if low_cmd.contains("ld.so.preload") || low_cmd.contains("ld_preload=") || is_pam_so_tamper {
            out.push(make_finding(
                ev,
                "LIN-PAM-PRELOAD-007",
                LogDomain::LinuxSystem,
                Severity::Critical,
                String::from("Linux PAM / LD_PRELOAD Hijack"),
                ev.target_object.clone(),
                String::from("PAM authentication module or `/etc/ld.so.preload` library hijacking detected."),
                String::from("Linux PAM 인증 모듈 변조 또는 `/etc/ld.so.preload` 라이브러리 하이재킹이 탐지되었습니다."),
            ));
        }
        if low_cmd.contains("insmod ") || low_cmd.contains("modprobe ") || low_raw.contains("tainted kernel") || low_cmd.contains("bpftool prog load") {
            out.push(make_finding(
                ev,
                "LIN-LKM-EBPF-008",
                LogDomain::LinuxSystem,
                Severity::Critical,
                String::from("Linux Kernel Module (LKM) / eBPF Rootkit Load"),
                ev.command_line.clone(),
                String::from("Kernel module insertion (`insmod`/`modprobe`), tainted kernel warning, or eBPF program load detected."),
                String::from("Linux 커널 모듈(`insmod`/`modprobe`) 적재 또는 eBPF 루트킷 로딩 징후가 탐지되었습니다."),
            ));
        }

        // GAP-070, 071, 073, 074, 075, 078: Reverse shell, memfd/curl|sh, log wipe, auditd stop, firewall/SELinux off, www-data shell
        if low_cmd.contains("/dev/tcp/") || low_cmd.contains("nc -e") || low_cmd.contains("mkfifo ") || low_cmd.contains("socat exec:") {
            out.push(make_finding(
                ev,
                "LIN-REVSHELL-009",
                LogDomain::LinuxSystem,
                Severity::Critical,
                String::from("Linux Reverse Shell Execution"),
                ev.command_line.clone(),
                String::from("Interactive Linux reverse shell one-liner (`/dev/tcp/`, `nc -e`, `mkfifo`, `socat`) executed."),
                String::from("Linux 리버스 셸 원라이너(`/dev/tcp/`, `nc -e`, `mkfifo`, `socat`) 실행이 탐지되었습니다."),
            ));
        }
        if low_cmd.contains("memfd:") || low_cmd.contains("/dev/shm/") && low_cmd.contains("./")
            || (low_cmd.contains("curl ") && (low_cmd.contains("| sh") || low_cmd.contains("| bash")))
            || (low_cmd.contains("wget ") && (low_cmd.contains("| sh") || low_cmd.contains("| bash")))
        {
            out.push(make_finding(
                ev,
                "LIN-FILELESS-DROP-010",
                LogDomain::LinuxSystem,
                Severity::Critical,
                String::from("Linux Fileless Execution (memfd / /dev/shm / curl|sh)"),
                ev.command_line.clone(),
                String::from("Fileless in-memory execution (`memfd:`, `/dev/shm`) or remote `curl|sh` dropper executed."),
                String::from("Linux 메모리 파일리스 실행(`memfd:`, `/dev/shm`) 또는 원격 스크립트 파이프(`curl|sh`) 드롭퍼가 탐지되었습니다."),
            ));
        }
        if low_cmd.contains("auditctl -d") || low_cmd.contains("auditctl -e 0") || low_cmd.contains("systemctl stop auditd")
            || low_cmd.contains("histfile=/dev/null") || low_cmd.contains("history -c")
            || (low_cmd.contains("/var/log/") && (low_cmd.contains("rm ") || low_cmd.contains("truncate ") || low_cmd.contains("shred ")))
        {
            out.push(make_finding(
                ev,
                "LIN-ANTIFORENSICS-011",
                LogDomain::LinuxSystem,
                Severity::Critical,
                String::from("Linux Auditd Stop / Log Wipe / History Clear"),
                ev.command_line.clone(),
                String::from("Linux anti-forensics detected (`auditctl -D`, `auditd` stop, `/var/log/` wipe, or shell history clearing)."),
                String::from("Linux `auditd` 감사 중지·규칙 삭제, `/var/log/` 로그 삭제 또는 셸 히스토리 은폐가 탐지되었습니다."),
            ));
        }
        if low_cmd.contains("iptables -f") || low_cmd.contains("nft flush ruleset") || low_cmd.contains("ufw disable") || low_cmd.contains("setenforce 0") {
            out.push(make_finding(
                ev,
                "LIN-DEFENSE-DISABLE-012",
                LogDomain::LinuxSystem,
                Severity::High,
                String::from("Linux Firewall / SELinux Disabled"),
                ev.command_line.clone(),
                String::from("Host defense disabled (`iptables -F`, `nft flush`, `ufw disable`, or `setenforce 0`)."),
                String::from("Linux 방화벽 규칙 초기화(`iptables -F`/`ufw disable`) 또는 SELinux 해제(`setenforce 0`)가 탐지되었습니다."),
            ));
        }
        let actor_low = ev.actor.to_ascii_lowercase();
        if matches!(actor_low.as_str(), "www-data" | "nginx" | "apache" | "tomcat" | "httpd")
            && (low_cmd.contains("whoami") || low_cmd.contains("/etc/passwd") || low_cmd.contains("curl ") || low_cmd.contains("python") || low_cmd.contains("/bin/sh") || low_cmd.contains("/bin/bash"))
        {
            out.push(make_finding(
                ev,
                "LIN-WEBDAEMON-SHELL-013",
                LogDomain::LinuxSystem,
                Severity::Critical,
                String::from("Web Service Account Spawning Shell/Recon"),
                ev.command_line.clone(),
                format!("Web daemon account `{}` executed shell/recon command (active Linux webshell RCE).", ev.actor),
                format!("웹 데몬 계정(`{}`)이 셸 또는 정찰 명령을 실행했습니다 (Linux 웹셸 RCE 활성화 증거).", ev.actor),
            ));
        }
    }

    // =========================================================================
    // Group 5: Database Server Intrusion Detectors (`GAP-079`..`GAP-088`)
    // =========================================================================
    fn eval_database(
        &mut self,
        ev: &OnPremEvent,
        domain: LogDomain,
        low_cmd: &str,
        low_raw: &str,
        out: &mut Vec<ForensicFinding>,
    ) {
        if low_raw.contains("login failed for user") || low_raw.contains("access denied for user") || ev.event_id == Some(18456) {
            self.record_auth_fail(ev, "DB-AUTH", LogDomain::DatabaseAudit, "DB-BRUTE-001", out);
        }
        sql_server::evaluate_command_automation(ev, domain, low_raw, out);
        if low_raw.contains("xp_dirtree") || low_raw.contains("xp_fileexist") && low_raw.contains("\\\\") {
            out.push(make_finding(
                ev,
                "DB-MSSQL-NTLM-COERCE-003",
                LogDomain::DatabaseAudit,
                Severity::High,
                String::from("MSSQL xp_dirtree UNC NTLM Hash Theft"),
                ev.target_object.clone(),
                String::from("MSSQL `xp_dirtree`/`xp_fileexist` invoked with UNC path to coerce SQL service NTLMv2 hash."),
                String::from("MSSQL `xp_dirtree` UNC 경로 호출을 통한 SQL 서비스 계정 NTLM 해시 강제 탈취 시도가 탐지되었습니다."),
            ));
        }
        if (low_raw.contains("copy ") && (low_raw.contains("from program") || low_raw.contains("to program")))
            || (low_raw.contains("pg_hba.conf") && low_raw.contains("trust"))
        {
            out.push(make_finding(
                ev,
                "DB-POSTGRES-RCE-004",
                LogDomain::DatabaseAudit,
                Severity::Critical,
                String::from("PostgreSQL COPY PROGRAM RCE / pg_hba Tamper"),
                ev.target_object.clone(),
                String::from("PostgreSQL `COPY ... FROM/TO PROGRAM` OS command execution or `pg_hba.conf` trust backdoor detected."),
                String::from("PostgreSQL `COPY ... PROGRAM` 원격 명령 실행 또는 `pg_hba.conf` `trust` 인증 백도어가 탐지되었습니다."),
            ));
        }
        if low_raw.contains("into outfile") || low_raw.contains("into dumpfile") || (low_raw.contains("create function") && low_raw.contains("soname")) {
            out.push(make_finding(
                ev,
                "DB-MYSQL-OUTFILE-UDF-005",
                LogDomain::DatabaseAudit,
                Severity::Critical,
                String::from("MySQL INTO OUTFILE Webshell / UDF RCE"),
                ev.target_object.clone(),
                String::from("MySQL `INTO OUTFILE`/`DUMPFILE` webshell write or malicious `CREATE FUNCTION ... SONAME` UDF load detected."),
                String::from("MySQL `INTO OUTFILE` 웹셸 투하 또는 악성 UDF(`SONAME`) RCE 로딩이 탐지되었습니다."),
            ));
        }
        if low_raw.contains("dbms_scheduler.create_job") || low_raw.contains("create java source") {
            out.push(make_finding(
                ev,
                "DB-ORACLE-RCE-006",
                LogDomain::DatabaseAudit,
                Severity::Critical,
                String::from("Oracle DBMS_SCHEDULER / Java Source RCE"),
                ev.target_object.clone(),
                String::from("Oracle DB external OS job (`DBMS_SCHEDULER`) or Java source RCE creation detected."),
                String::from("Oracle DB `DBMS_SCHEDULER` 외부 명령 실행 또는 Java Source RCE 생성이 탐지되었습니다."),
            ));
        }
        if low_raw.contains("slaveof ") || low_raw.contains("replicaof ") || low_raw.contains("config set dir") || low_raw.contains("module load") {
            out.push(make_finding(
                ev,
                "DB-REDIS-RCE-007",
                LogDomain::DatabaseAudit,
                Severity::Critical,
                String::from("Redis SLAVEOF / CONFIG SET dir / MODULE LOAD RCE"),
                ev.target_object.clone(),
                String::from("Redis unauthenticated RCE / SSH key or cron injection command (`SLAVEOF`/`CONFIG SET dir`/`MODULE LOAD`)."),
                String::from("Redis 무인증 원격 명령 실행 및 SSH 키/Cron 주입(`SLAVEOF`/`CONFIG SET dir`/`MODULE LOAD`)이 탐지되었습니다."),
            ));
        }
        if low_raw.contains("alter server audit") && low_raw.contains("off") || low_raw.contains("drop server audit") {
            out.push(make_finding(
                ev,
                "DB-AUDIT-DISABLE-008",
                LogDomain::DatabaseAudit,
                Severity::Critical,
                String::from("Database Audit Logging Disabled"),
                ev.target_object.clone(),
                String::from("Database audit specification disabled or dropped prior to potential data theft."),
                String::from("데이터베이스 감사 로그 중지/삭제(`ALTER SERVER AUDIT ... OFF`)가 탐지되었습니다."),
            ));
        }
        if low_cmd.contains("mysqldump ") || low_cmd.contains("pg_dump ") || low_cmd.contains("expdp ") || (low_cmd.contains("bcp ") && low_cmd.contains(" out ")) {
            out.push(make_finding(
                ev,
                "DB-BULK-DUMP-EXFIL-009",
                domain,
                Severity::High,
                String::from("Bulk Database Dump / Export Tool Execution"),
                ev.command_line.clone(),
                String::from("Bulk DB export utility (`bcp out`, `mysqldump`, `pg_dump`, `expdp`) invoked — verify authorized backup vs exfiltration."),
                String::from("대량 데이터베이스 덤프 도구(`bcp out`, `mysqldump`, `pg_dump`, `expdp`) 실행이 탐지되었습니다. 인가 백업 여부를 확인하세요."),
            ));
        }
    }

    // =========================================================================
    // Group 6: Edge VPN/FW, Virtualization, Backup, SCCM, SMB Ransomware, Vault, BMC, K8s
    // =========================================================================
    fn eval_edge_infra(
        &mut self,
        ev: &OnPremEvent,
        domain: LogDomain,
        low: &LoweredEvent,
        out: &mut Vec<ForensicFinding>,
    ) {
        let low_cmd = low.cmd.as_str();
        let low_raw = low.raw.as_str();
        let low_target = low.target.as_str();
        let low_uri = low.uri.as_str();
        // GAP-090: VPN / RADIUS / NPS (`6272`/`6273`) Spray & Breakthrough
        if ev.event_id == Some(6273) || (domain == LogDomain::EdgeNetworkVpn && (low_raw.contains("auth fail") || low_raw.contains("login failed") || low_raw.contains("invalid credentials"))) {
            self.record_auth_fail(ev, "VPN-RADIUS", LogDomain::EdgeNetworkVpn, "EDGE-VPN-SPRAY-001", out);
        }

        // GAP-091 & GAP-092: VMware ESXi / vCenter & Hyper-V VM Mass Kill / VHDX Exfil
        if low_raw.contains("esxcli vm process kill") || low_raw.contains("vim-cmd vmsvc/power.off")
            || low_cmd.contains("stop-vm") && low_cmd.contains("-force")
            || low_cmd.contains("remove-vmsnapshot")
        {
            out.push(make_finding(
                ev,
                "INFRA-VIRT-VM-KILL-001",
                LogDomain::VirtualizationBackup,
                Severity::Critical,
                String::from("ESXi / Hyper-V VM Force Kill or Snapshot Deletion"),
                ev.target_object.clone(),
                String::from("Hypervisor VM force-shutdown or snapshot deletion detected (`esxcli`/`vim-cmd`/`Stop-VM`/`Remove-VMSnapshot` — high-ROI ransomware stage)."),
                String::from("ESXi/Hyper-V 가상머신 강제 종료 또는 스냅샷 삭제가 탐지되었습니다 (단일 침투로 다수 서버 암호화하는 초고ROI 랜섬웨어 단계)."),
            ));
        }

        // GAP-093: Enterprise Backup Server Compromise (Veeam / Commvault / Rubrik / Veritas)
        if (low_raw.contains("veeam") || low_raw.contains("commvault") || low_raw.contains("rubrik"))
            && (low_raw.contains("delete") || low_raw.contains("remove-vbr") || low_raw.contains("credentials") || low_uri.contains("/api/v1/backups"))
        {
            out.push(make_finding(
                ev,
                "INFRA-BACKUP-TAMPER-002",
                LogDomain::VirtualizationBackup,
                Severity::Critical,
                String::from("Enterprise Backup Server Destruction / Credential Access"),
                ev.target_object.clone(),
                String::from("Backup repository/job deletion or credential extraction targeting Veeam/Commvault/Rubrik."),
                String::from("백업 서버(Veeam/Commvault/Rubrik)의 백업 삭제·보존기간 단축 또는 자격증명 탈취 시도가 탐지되었습니다."),
            ));
        }

        // GAP-094: SCCM / MECM / WSUS Takeover
        if low_cmd.contains("sharp-sccm") || low_cmd.contains("sharpsccm") || low_cmd.contains("pywsus")
            || low_raw.contains("ccm_networkaccessaccount") || low_raw.contains("sms_sci_component")
        {
            out.push(make_finding(
                ev,
                "INFRA-SCCM-WSUS-003",
                LogDomain::VirtualizationBackup,
                Severity::Critical,
                String::from("SCCM / WSUS Central Management Server Abuse"),
                ev.target_object.clone(),
                String::from("SCCM Network Access Account theft or WSUS/MECM hijacking indicator detected (enterprise-wide fleet takeover vector)."),
                String::from("SCCM(NAA 자격증명 탈취) 또는 WSUS 중앙 관리 서버 악용 징후가 탐지되었습니다 (1대 장악 시 전사 배포 가능)."),
            ));
        }

        // GAP-097: Internal Horizontal / Vertical Port Scan Spike (Sysmon 3 / Firewall logs)
        if (ev.event_id == Some(3) || domain == LogDomain::EdgeNetworkVpn) && !ev.source_ip.is_empty() {
            let dst = ev
                .field_ci("DestinationIp")
                .or_else(|| ev.field_ci("dst"))
                .or_else(|| ev.field_ci("dst_ip"))
                .unwrap_or("");
            let dport = ev
                .field_ci("DestinationPort")
                .or_else(|| ev.field_ci("dpt"))
                .or_else(|| ev.field_ci("dst_port"))
                .unwrap_or("");
            if !dst.is_empty()
                && matches!(dport, "445" | "3389" | "22" | "5985" | "1433" | "88" | "135" | "389")
                && self.port_scan_targets.len() < MAX_STATE_KEYS
            {
                let q = self.port_scan_targets.entry(ev.source_ip.clone()).or_default();
                evict_before(q, ev.timestamp_ms, WINDOW_1M_MS);
                q.push_back((ev.timestamp_ms, format!("{dst}:{dport}")));
                let distinct: BTreeSet<&str> = q.iter().map(|(_, t)| t.as_str()).collect();
                if distinct.len() >= 12 && self.port_scan_alerted.insert(ev.source_ip.clone()) {
                    out.push(make_finding(
                        ev,
                        "NET-INTERNAL-PORTSCAN-002",
                        LogDomain::EdgeNetworkVpn,
                        Severity::High,
                        format!("Internal Lateral Port Scan ({} targets/min)", distinct.len()),
                        ev.source_ip.clone(),
                        format!("Host `{}` probed {} distinct internal admin ports (445/3389/22/5985/1433/88) within 60s.", ev.source_ip, distinct.len()),
                        format!("호스트 `{}`가 1분 내 {}개의 내부 관리 포트(445/3389/22/5985/1433/88)를 스캔했습니다 (횡적 정찰 의심).", ev.source_ip, distinct.len()),
                    ));
                }
            }

            // Suspicious external C2 / reverse-shell port observed in pfirewall.log or netstat snapshot
            let action_or_state = ev
                .field_ci("action")
                .or_else(|| ev.field_ci("state"))
                .unwrap_or("");
            let peer_ip = if !crate::model::is_private_or_loopback_ip(&ev.source_ip) {
                ev.source_ip.as_str()
            } else if !dst.is_empty() && !crate::model::is_private_or_loopback_ip(dst) {
                dst
            } else {
                ""
            };
            if !peer_ip.is_empty()
                && matches!(dport, "4444" | "5555" | "1337" | "31337" | "6666" | "9001" | "12345")
                && matches!(
                    action_or_state.to_ascii_uppercase().as_str(),
                    "ALLOW" | "ESTABLISHED" | "SYN_SENT"
                )
            {
                out.push(make_finding(
                    ev,
                    "NET-SUSPICIOUS-C2-PORT-003",
                    LogDomain::EdgeNetworkVpn,
                    Severity::High,
                    format!("Suspicious External C2 / Reverse-Shell Port ({dport})"),
                    format!("{peer_ip}:{dport}"),
                    format!(
                        "Active/allowed connection to external IP `{peer_ip}` on common reverse-shell/C2 port {dport} ({action_or_state})."
                    ),
                    format!(
                        "외부 공인 IP `{peer_ip}`의 대표 리버스셸·C2 포트({dport})로 허용/연결된 세션({action_or_state})이 탐지되었습니다."
                    ),
                ));
            }
        }

        self.observe_file_activity(ev, domain, out);

        // GAP-102: HashiCorp Vault / PAM Bulk Secret Read & Audit Disable
        if ev.channel == "vault-audit" || low_raw.contains("cyberark") {
            let actor = ev.effective_actor().to_ascii_lowercase();
            if low_target.contains("sys/audit") && ev.http_method.eq_ignore_ascii_case("delete") {
                out.push(make_finding(
                    ev,
                    "INFRA-VAULT-PAM-ABUSE-005",
                    LogDomain::VirtualizationBackup,
                    Severity::Critical,
                    String::from("Vault / PAM Audit Device Disabled"),
                    ev.target_object.clone(),
                    String::from("HashiCorp Vault audit device deletion or PAM audit tampering detected."),
                    String::from("비밀 금고(HashiCorp Vault/PAM) 감사 장치 비활성화·삭제가 탐지되었습니다."),
                ));
            } else if (ev.field_ci("vault_policies").unwrap_or("").contains("root")
                || (low_target.contains("secret/") && !actor.is_empty()))
                && self.vault_reads.len() < MAX_STATE_KEYS
            {
                let q = self.vault_reads.entry(actor.clone()).or_default();
                evict_ts_before(q, ev.timestamp_ms, WINDOW_5M_MS);
                q.push_back(ev.timestamp_ms);
                if q.len() >= 15 && self.vault_alerted.insert(actor.clone()) {
                    out.push(make_finding(
                        ev,
                        "INFRA-VAULT-PAM-ABUSE-005",
                        LogDomain::VirtualizationBackup,
                        Severity::Critical,
                        format!("Vault / PAM Bulk Secret Harvesting ({} reads/5m)", q.len()),
                        ev.target_object.clone(),
                        format!("Vault/PAM principal `{}` read {}+ secrets within 5 minutes.", ev.actor, q.len()),
                        format!("비밀 금고(Vault/PAM) 주체 `{}`가 5분 내 {}건 이상의 시크릿을 연속 열람했습니다.", ev.actor, q.len()),
                    ));
                }
            }
        }

        // GAP-103: BMC / IPMI / iDRAC / iLO OOB Attack
        if domain == LogDomain::VirtualizationBackup
            && (low_raw.contains("ipmi") || low_raw.contains("idrac") || low_raw.contains("ilo"))
            && (low_raw.contains("login failed") || low_raw.contains("virtual media") || low_raw.contains("firmware") || low_raw.contains("power off"))
        {
            out.push(make_finding(
                ev,
                "INFRA-BMC-OOB-006",
                LogDomain::VirtualizationBackup,
                Severity::High,
                String::from("BMC / IPMI / iDRAC / iLO OOB Management Abuse"),
                ev.computer.clone(),
                String::from("Out-of-band hardware controller (BMC/IPMI/iDRAC/iLO) brute-force, virtual media mount, or firmware action detected."),
                String::from("하드웨어 대역 외 관리 포트(BMC/IPMI/iDRAC/iLO)의 인증 공격·가상 미디어 마운트·펌웨어 조작이 탐지되었습니다."),
            ));
        }

        // GAP-099: Kubernetes Audit High-Risk Operations (exec, secrets list, privileged pod, webhook)
        if domain == LogDomain::ContainerCiCd
            && ((low_target.contains("/pods/") && low_uri.contains("/exec"))
                || (low_target.contains("/secrets") && ev.http_method.eq_ignore_ascii_case("list"))
                || low_raw.contains("\"privileged\":true")
                || low_raw.contains("hostpath")
                || low_raw.contains("mutatingwebhookconfigurations"))
        {
            out.push(make_finding(
                ev,
                "K8S-CLUSTER-ABUSE-001",
                LogDomain::ContainerCiCd,
                Severity::Critical,
                String::from("Kubernetes High-Risk Operation (Exec/Secrets/Privileged/Webhook)"),
                ev.target_object.clone(),
                format!("K8s audit recorded high-risk action `{}` on `{}` by `{}`.", ev.http_method, ev.target_object, ev.actor),
                format!("Kubernetes 감사 로그에서 고위험 작업(`{}` 대상 `{}` 주체 `{}`)이 탐지되었습니다 (컨테이너 탈출·시크릿 탈취 위험).", ev.http_method, ev.target_object, ev.actor),
            ));
        }
    }

    /// Sliding-window (15m) brute-force / password-spray detector shared across SSH, VPN, DB, SMTP.
    fn observe_file_activity(&mut self, ev: &OnPremEvent, domain: LogDomain, out: &mut Vec<ForensicFinding>) {
        // 5145 only checks access. 4663 records use of an access right on the object.
        let sysmon_kind = match ev.event_id {
            Some(11) => Some(11),
            Some(23 | 26) => Some(23),
            _ => None,
        }.filter(|_| {
            ev.channel.eq_ignore_ascii_case("Microsoft-Windows-Sysmon/Operational")
                && ev.provider.eq_ignore_ascii_case("Microsoft-Windows-Sysmon")
        });
        let (target, identity, kind) = if let Some(kind) = sysmon_kind {
            (ev.field_ci("TargetFilename"), ev.field_ci("ProcessGuid").map(str::to_owned), kind)
        } else if ev.event_id == Some(4663)
            && ev.channel.eq_ignore_ascii_case("security")
            && ev.provider.eq_ignore_ascii_case("Microsoft-Windows-Security-Auditing")
            && ev.field_ci("ObjectType").is_some_and(|kind| kind.eq_ignore_ascii_case("file"))
            && ev.field_ci("AccessMask").and_then(parse_access_mask)
                .is_some_and(|mask| mask & (0x2 | 0x4 | 0x40 | 0x10000) != 0)
        {
            let actor = ev.effective_actor();
            let identity = ev.field_ci("SubjectUserSid")
                .filter(|sid| !matches!(sid.trim(), "" | "-" | "S-1-0-0"))
                .map(str::to_owned)
                .or_else(|| (!actor.trim().is_empty())
                    .then(|| format!("{}\\{actor}", ev.field_ci("SubjectDomainName").unwrap_or(""))));
            (ev.field_ci("ObjectName"), identity, 4663)
        } else {
            return;
        };
        let Some(target) = target.filter(|name| !matches!(name.trim(), "" | "-")) else {
            self.untracked_file_activity += 1;
            return;
        };
        let identity = identity.as_deref().unwrap_or("").trim();
        let key = (ev.computer.trim().to_ascii_lowercase(), identity.to_ascii_lowercase(), kind);
        if ev.timestamp_ms <= 0 || matches!(identity, "" | "-" | "{00000000-0000-0000-0000-000000000000}")
            || matches!(key.0.as_str(), "" | "-")
            || (self.file_activity.len() >= MAX_STATE_KEYS && !self.file_activity.contains_key(&key))
        {
            self.untracked_file_activity += 1;
            return;
        }
        let window = self.file_activity.entry(key).or_default();
        if window.reported {
            return;
        }
        window.newest_ms = window.newest_ms.max(ev.timestamp_ms);
        let cutoff = window.newest_ms - WINDOW_1M_MS;
        if ev.timestamp_ms < cutoff {
            self.untracked_file_activity += 1;
            return;
        }
        window.targets.retain(|_, ms| *ms >= cutoff);
        let target = target.trim().replace('/', "\\").to_ascii_lowercase();
        window.targets.entry(target).and_modify(|ms| *ms = (*ms).max(ev.timestamp_ms)).or_insert(ev.timestamp_ms);
        let threshold = if kind == 11 { FILE_CREATE_MIN_TARGETS } else { FILE_ACTIVITY_MIN_TARGETS };
        if window.targets.len() < threshold {
            return;
        }
        window.reported = true;
        window.targets.clear();
        let emit_domain = if domain == LogDomain::ActiveDirectory { domain } else { LogDomain::WindowsEvent };
        out.push(make_finding(
            ev,
            "INFRA-SMB-RANSOM-SPIKE-004",
            emit_domain,
            if kind == 11 { Severity::Medium } else { Severity::High },
            String::from(match kind {
                11 => "Burst of Observed File Creations or Overwrites",
                23 => "Burst of Observed File Deletions",
                _ => "Burst of Audited File Write or Delete Rights",
            }),
            ev.computer.clone(),
            format!("One account or process was associated with file activity on {threshold} distinct objects on this host within 60 seconds. Verify change records and independent file evidence before attributing ransomware or encryption."),
            format!("한 계정 또는 프로세스의 파일 활동이 이 호스트에서 60초 안에 서로 다른 파일 객체 {threshold}개에 연결되었습니다. 랜섬웨어나 암호화로 판단하기 전에 변경 기록과 독립 파일 증거를 확인하세요."),
        ));
    }

    fn record_auth_fail(
        &mut self,
        ev: &OnPremEvent,
        tag: &str,
        domain: LogDomain,
        rule_id: &str,
        out: &mut Vec<ForensicFinding>,
    ) {
        if ev.source_ip.is_empty() {
            return;
        }
        let key = format!("{tag}:{}", ev.source_ip);
        if self.auth_fails_by_ip.len() >= MAX_STATE_KEYS && !self.auth_fails_by_ip.contains_key(&key) {
            return;
        }
        let q = self.auth_fails_by_ip.entry(key).or_default();
        evict_before(q, ev.timestamp_ms, WINDOW_15M_MS);
        q.push_back((ev.timestamp_ms, ev.effective_actor().to_ascii_lowercase()));

        let distinct_users: BTreeSet<&str> = q
            .iter()
            .filter(|(_, u)| !u.is_empty())
            .map(|(_, u)| u.as_str())
            .collect();
        if (q.len() >= 10 || distinct_users.len() >= 5)
            && self.auth_brute_alerted.insert((tag.to_string(), ev.source_ip.clone()))
        {
            out.push(make_finding(
                ev,
                rule_id,
                domain,
                Severity::High,
                format!("{tag} Brute-Force / Password Spray (15m window)"),
                ev.source_ip.clone(),
                format!(
                    "Source IP `{}` generated {} {tag} authentication failures across {} account(s) within 15 minutes.",
                    ev.source_ip,
                    q.len(),
                    distinct_users.len().max(1)
                ),
                format!(
                    "IP `{}`에서 15분 내 {}건의 {tag} 인증 실패({}개 계정 대상)가 발생했습니다 (무차별 대입 / 패스워드 스프레이).",
                    ev.source_ip,
                    q.len(),
                    distinct_users.len().max(1)
                ),
            ));
        }
    }
}

fn script_block_logging_disabled(ev: &OnPremEvent) -> bool {
    let key = ev.target_object.to_ascii_lowercase();
    if key.ends_with("\\enablescriptblocklogging") {
        let event = ev.field_ci("EventType").unwrap_or("").to_ascii_lowercase();
        let value = ev
            .field_ci("Details")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if ev.event_id == Some(13)
            && matches!(
                value.as_str(),
                "0" | "0x0" | "0x00000000" | "dword (0x00000000)"
            )
        {
            return true;
        }
        if ev.event_id == Some(12) && event == "deletevalue" {
            let writer = ev
                .process_name
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            return !matches!(writer.as_str(), "svchost.exe" | "mmc.exe" | "gpupdate.exe");
        }
    }
    let cmd = ev.command_line.to_ascii_lowercase();
    if !cmd.contains("enablescriptblocklogging") {
        return false;
    }
    let zero = |s: &str| {
        let s = s.trim().trim_matches(|c| c == '"' || c == '\'');
        matches!(s, "0" | "0x0" | "0x00000000")
    };
    cmd.split_once("enablescriptblocklogging")
        .is_some_and(|(_, rest)| {
            let rest = rest
                .trim_start()
                .trim_start_matches(['=', ':'])
                .trim_start();
            rest.split(|c: char| !c.is_ascii_alphanumeric())
                .next()
                .is_some_and(zero)
        })
        || cmd
            .split_whitespace()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|w| w[0] == "-value" && zero(w[1]))
}

/// Windows Firewall logs every rule add, change, and delete, and installers do all three
/// routinely. Only deleting every rule (2033) or allowing inbound traffic from a user-writable
/// program, or to a remote-administration port from any address, widens exposure.
fn firewall_event_weakens_exposure(ev: &OnPremEvent, eid: Option<u32>) -> bool {
    let modifier = ev
        .field_ci("ModifyingApplication")
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let file = modifier.rsplit('\\').next().unwrap_or("");
    // A user-writable or script-host modifier is how an intruder edits the firewall; installers
    // and services modify it from protected directories.
    let untrusted_modifier = crate::detectors::endpoint_techniques::user_writable(&modifier)
        || matches!(
            file,
            "powershell.exe" | "pwsh.exe" | "cmd.exe" | "wscript.exe" | "cscript.exe" | "mshta.exe"
        );
    match eid {
        // The firewall service resets its own dynamic store through a service host under a
        // per-service SID (`S-1-5-80-`); any other identity clearing every rule is tampering.
        Some(2033) => {
            let user = ev.field_ci("ModifyingUser").unwrap_or("").to_ascii_lowercase();
            !(modifier.ends_with("\\windows\\system32\\svchost.exe") && user.starts_with("s-1-5-80-"))
        }
        // A rule delete (2006) carries no action, so it is evidence only when an untrusted tool
        // performs it; the same tool editing a profile (2003) to turn it off is the stronger case.
        Some(2006 | 2052) => untrusted_modifier,
        // Event 2002 is a global setting, 2003 a profile setting, and 4950 the audited form.
        Some(2002 | 2003 | 4950) => {
            let text = |k: &str| ev.field_ci(k).unwrap_or("").trim().to_ascii_lowercase();
            let (kind, value) = (text("SettingType"), text("SettingValue"));
            let off = matches!(value.as_str(), "0" | "0x0" | "no" | "false" | "disabled")
                || (!value.is_empty() && value.trim_start_matches("0x").chars().all(|c| c == '0'));
            let enable_setting = kind == "1" || kind.contains("enable windows");
            let inbound_allowed = kind.contains("default inbound") && value == "allow";
            (enable_setting && off) || inbound_allowed
        }
        // 2004/2005 are rule added/modified; newer builds log the same fields as 2071/2097/2099.
        Some(2004 | 2005 | 2071 | 2097 | 2099) => {
            let field = |k: &str| ev.field_ci(k).unwrap_or("").trim().to_ascii_lowercase();
            let (inbound, allow) = (field("Direction") == "1", field("Action") == "3");
            if !(inbound && allow) {
                return false;
            }
            let app = field("ApplicationPath");
            let remote = field("RemoteAddresses");
            let any_remote = remote.is_empty() || remote == "*" || remote == "any";
            let admin_port = field("LocalPorts").split(',').any(|p| {
                matches!(
                    p.trim(),
                    "22" | "23" | "135" | "139" | "445" | "3389" | "5985" | "5986"
                )
            });
            // Predefined Windows rules name a protected-directory program or service; a port-only
            // or user-path rule is how an administrator or an intruder opens a management port.
            let smb_only = field("LocalPorts")
                .split(',')
                .all(|p| matches!(p.trim(), "137" | "138" | "139" | "445"));
            let vendor_program = (app == "system" && smb_only)
                || app.contains("\\windows\\system32\\")
                || app.contains("\\windows\\syswow64\\")
                || app.contains("\\program files");
            // Predefined rules carry a descriptive id such as `FPS-SMB-In-TCP`; rules created by
            // `netsh` or a console get a GUID.
            let rule_id = field("RuleId");
            let predefined = !untrusted_modifier
                && !rule_id.is_empty()
                && !rule_id.trim_matches(|c| c == '{' || c == '}').split('-').map(str::len).eq([8, 4, 4, 4, 12]);
            crate::detectors::endpoint_techniques::user_writable(&app)
                || (admin_port && any_remote && !vendor_program && !predefined)
        }
        _ => false,
    }
}

fn evict_before(q: &mut VecDeque<(i64, String)>, now_ms: i64, window_ms: i64) {
    if now_ms <= 0 {
        while q.len() >= 256 {
            q.pop_front();
        }
        return;
    }
    let cutoff = now_ms.saturating_sub(window_ms);
    while let Some((ts, _)) = q.front() {
        if *ts > 0 && *ts < cutoff {
            q.pop_front();
        } else {
            break;
        }
    }
}

fn evict_ts_before(q: &mut VecDeque<i64>, now_ms: i64, window_ms: i64) {
    if now_ms <= 0 {
        while q.len() >= 256 {
            q.pop_front();
        }
        return;
    }
    let cutoff = now_ms.saturating_sub(window_ms);
    while let Some(&ts) = q.front() {
        if ts > 0 && ts < cutoff {
            q.pop_front();
        } else {
            break;
        }
    }
}

/// Check whether an HTTP query string carries SQL metacharacters or time-delay indicators
/// before attributing repeated 5s~35s server latency to time-based Blind SQL Injection.
fn has_blind_sqli_query_markers(query: &str) -> bool {
    let low = query.to_ascii_lowercase();
    [
        "'",
        "\"",
        ";",
        "--",
        "/*",
        "*/",
        "%27",
        "%22",
        "%3b",
        "%2d%2d",
        "sleep(",
        "waitfor",
        "delay",
        "benchmark(",
        "pg_sleep",
        "dbms_pipe",
        "case ",
        "case%20",
        "if(",
        "select ",
        "select%20",
        "union",
        "@@",
        "char(",
        "cast(",
        "convert(",
    ]
    .iter()
    .any(|m| low.contains(m))
}

/// Return true when both strings are IPv4 addresses sharing the same `/24` prefix
/// (typical internal backend-to-frontend SOAP/API traffic on the same server subnet).
fn same_ipv4_slash24(a: &str, b: &str) -> bool {
    let parse_v4 = |s: &str| -> Option<[u8; 4]> {
        let host = s.split(':').next().unwrap_or(s).trim();
        let mut parts = host.split('.');
        let o1 = parts.next()?.parse::<u8>().ok()?;
        let o2 = parts.next()?.parse::<u8>().ok()?;
        let o3 = parts.next()?.parse::<u8>().ok()?;
        let o4 = parts.next()?.parse::<u8>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some([o1, o2, o3, o4])
    };
    match (parse_v4(a), parse_v4(b)) {
        (Some(x), Some(y)) => x[0] == y[0] && x[1] == y[1] && x[2] == y[2],
        _ => false,
    }
}

fn is_webshell_drop_path(low_uri: &str) -> bool {
    low_uri.contains("/uploads/")
        || low_uri.contains("/upload/")
        || low_uri.contains("/images/")
        || low_uri.contains("/img/")
        || low_uri.contains("/files/")
        || low_uri.contains("/temp/")
        || low_uri.contains("/tmp/")
        || low_uri.contains("/aspnet_client/")
        || low_uri.contains("/owa/")
        || low_uri.contains("/ecp/")
        || low_uri.contains("/wp-content/uploads/")
}

fn is_non_browser_ua(ua: &str) -> bool {
    let low = ua.trim().to_ascii_lowercase();
    low.is_empty()
        || low == "-"
        || low.contains("python")
        || low.contains("curl/")
        || low.contains("wget/")
        || low.contains("go-http-client")
        || low.contains("antsword")
        || low.contains("godzilla")
        || low.contains("behinder")
        || low.contains("chopper")
        || low.contains("powershell")
}
