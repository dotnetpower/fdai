//! Single-pass Active Directory & Domain Controller access-pattern profiler and behavioral anomaly engine.
//!
//! Tracks:
//! - Inferred + operator-specified Domain Controller hostnames
//! - Per `(Actor, SourceIP, TargetServer)` AD/DC access matrix (LogonTypes, AuthPackages, 4672, off-hours, Fan-out)
//! - Kerberos AES vs RC4, NTLMv2 vs NTLMv1 protocol telemetry
//! - SubStatus / FailureCode classification (`0xC0000064` User Enum, `0xC000006A` Bad Password, etc.)
//! - Behavioral alerts: Direct DC RDP/WinRM/WMI, Service Account Interactive Logon, Rapid Fan-out,
//!   IP Account Hopping, Machine Account (`HOST$`) multi-IP coercion/relay
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use crate::detectors::active_directory::make_finding;
use crate::model::{
    AdAccessPatternRow, AdHourlyLogonBucket, AdOperationalStats, ForensicFinding, LogDomain,
    OnPremEvent, Severity,
};
use crate::time_util::{offset_hour_of_day, unix_ms_to_offset_hour_key, unix_ms_to_offset_iso};

const MAX_MATRIX_ENTRIES: usize = 16_384;
const FANOUT_TARGET_THRESHOLD: usize = 4;
const ACCOUNT_HOP_THRESHOLD: usize = 4;

#[derive(Default)]
struct AccessAgg {
    source_host: String,
    logon_types: BTreeSet<String>,
    auth_packages: BTreeSet<String>,
    success_count: u64,
    failure_count: u64,
    privileged_4672_count: u64,
    off_hours_count: u64,
    first_seen_ms: i64,
    last_seen_ms: i64,
    first_failure_ms: i64,
    last_success_ms: i64,
}

#[derive(Default)]
struct AdHourAgg {
    logon_success: u64,
    logon_failure: u64,
    privileged_logons: u64,
    kerberos_tickets: u64,
    ntlm_auths: u64,
}

pub struct AdAccessProfiler {
    tz_offset_min: i32,
    explicit_dc_hosts: BTreeSet<String>,
    inferred_dc_hosts: BTreeSet<String>,
    total_logon_success: u64,
    total_logon_failure: u64,
    total_privileged_4672: u64,
    kerberos_aes_count: u64,
    kerberos_rc4_count: u64,
    ntlm_v2_count: u64,
    ntlm_v1_count: u64,
    logon_type_counts: BTreeMap<String, u64>,
    substatus_counts: BTreeMap<String, u64>,
    hourly: BTreeMap<String, AdHourAgg>,
    /// `(actor, source_ip, target_server)` -> AccessAgg
    access_matrix: BTreeMap<(String, String, String), AccessAgg>,
    /// `actor` -> set of distinct target servers (for lateral Fan-out detection)
    actor_targets: BTreeMap<String, BTreeSet<String>>,
    /// `source_ip` -> set of distinct authenticated accounts (for Account Hopping detection)
    ip_success_actors: BTreeMap<String, BTreeSet<String>>,
    /// `machine_account$` -> set of distinct source IPs (for Coercion / Relay detection)
    machine_ips: BTreeMap<String, BTreeSet<String>>,
    alerted_keys: BTreeSet<String>,
}

impl AdAccessProfiler {
    #[must_use]
    pub fn new(tz_offset_min: i32, dc_hosts: &[String]) -> Self {
        let explicit_dc_hosts = dc_hosts
            .iter()
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty())
            .collect();
        Self {
            tz_offset_min,
            explicit_dc_hosts,
            inferred_dc_hosts: BTreeSet::new(),
            total_logon_success: 0,
            total_logon_failure: 0,
            total_privileged_4672: 0,
            kerberos_aes_count: 0,
            kerberos_rc4_count: 0,
            ntlm_v2_count: 0,
            ntlm_v1_count: 0,
            logon_type_counts: BTreeMap::new(),
            substatus_counts: BTreeMap::new(),
            hourly: BTreeMap::new(),
            access_matrix: BTreeMap::new(),
            actor_targets: BTreeMap::new(),
            ip_success_actors: BTreeMap::new(),
            machine_ips: BTreeMap::new(),
            alerted_keys: BTreeSet::new(),
        }
    }

    fn is_dc_host(&self, host: &str) -> bool {
        let low = host.trim().to_ascii_lowercase();
        if low.is_empty() {
            return false;
        }
        let short = low.split('.').next().unwrap_or(&low);
        if self.explicit_dc_hosts.contains(&low)
            || self.explicit_dc_hosts.contains(short)
            || self.inferred_dc_hosts.contains(&low)
        {
            return true;
        }
        short.starts_with("dc")
            || short.starts_with("ad-dc")
            || short.starts_with("addc")
            || short.ends_with("-dc01")
            || short.ends_with("-dc02")
            || short.contains("domaincontroller")
    }

    pub fn ingest(&mut self, ev: &OnPremEvent, findings: &mut Vec<ForensicFinding>) {
        let Some(eid) = ev.event_id else {
            return;
        };
        let host = ev.computer.trim().to_string();
        let host_low = host.to_ascii_lowercase();

        let ch_low = ev.channel.to_ascii_lowercase();
        let prov_low = ev.provider.to_ascii_lowercase();
        let is_security_or_generic = ch_low.is_empty() || ch_low == "security";
        let is_rdp_channel = ch_low.is_empty()
            || ch_low.contains("terminalservices")
            || ch_low.contains("remotedesktop")
            || ch_low.contains("rdp")
            || prov_low.contains("terminalservices")
            || prov_low.contains("remotedesktop");
        let is_winrm_channel = ch_low.is_empty()
            || ch_low.contains("winrm")
            || prov_low.contains("winrm");
        let is_wmi_channel = ch_low.is_empty()
            || ch_low.contains("wmi")
            || prov_low.contains("wmi");
        let is_ds_channel = ch_low.contains("directory service")
            || prov_low.contains("ntds")
            || prov_low.contains("active directory");

        // Automatically infer DC hostnames ONLY from true AD/DC-exclusive events/channels.
        // Event 4662 on workstations fires frequently with `ObjectServer=WMI` (e.g., BitLocker);
        // only `ObjectServer=DS` (Directory Service) identifies a Domain Controller.
        if !host_low.is_empty() {
            let is_dc_exclusive_event = match eid {
                4662 => {
                    let obj_srv = ev
                        .field_ci("ObjectServer")
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    is_security_or_generic
                        && (obj_srv == "ds" || obj_srv.contains("directory"))
                }
                4768 | 4769 | 4771 | 5136 => is_security_or_generic,
                1644 | 2889 => is_ds_channel,
                _ => false,
            };
            if is_dc_exclusive_event || ch_low.contains("directory service") {
                self.inferred_dc_hosts.insert(host_low.clone());
            }
        }

        let hour_key = if ev.timestamp_ms > 0 {
            Some(unix_ms_to_offset_hour_key(ev.timestamp_ms, self.tz_offset_min))
        } else {
            None
        };
        let is_off_hours = ev.timestamp_ms > 0
            && (0..=5).contains(&offset_hour_of_day(ev.timestamp_ms, self.tz_offset_min));

        // Kerberos / NTLM protocol counters
        if matches!(eid, 4768 | 4769) {
            if let Some(hk) = &hour_key {
                self.hourly.entry(hk.clone()).or_default().kerberos_tickets += 1;
            }
            let enc = ev
                .field_ci("TicketEncryptionType")
                .unwrap_or(&ev.status_code)
                .trim()
                .to_ascii_lowercase();
            if matches!(enc.as_str(), "0x11" | "0x12" | "17" | "18") {
                self.kerberos_aes_count += 1;
            } else if matches!(enc.as_str(), "0x17" | "0x18" | "23" | "24") {
                self.kerberos_rc4_count += 1;
            }
        }

        if eid == 4624 {
            self.total_logon_success += 1;
            if let Some(hk) = &hour_key {
                self.hourly.entry(hk.clone()).or_default().logon_success += 1;
            }
            let lt = ev.logon_type.unwrap_or(0);
            *self
                .logon_type_counts
                .entry(describe_logon_type(lt).to_string())
                .or_insert(0) += 1;

            let lm = ev.field_ci("LmPackageName").unwrap_or("").to_ascii_lowercase();
            let auth_pkg = ev.auth_package.to_ascii_lowercase();
            if lm.contains("ntlm v1") || lm.contains("lm") && !lm.contains("v2") && !lm.is_empty() && lm != "-" {
                self.ntlm_v1_count += 1;
                if let Some(hk) = &hour_key {
                    self.hourly.entry(hk.clone()).or_default().ntlm_auths += 1;
                }
            } else if lm.contains("ntlm v2") || auth_pkg.contains("ntlm") {
                self.ntlm_v2_count += 1;
                if let Some(hk) = &hour_key {
                    self.hourly.entry(hk.clone()).or_default().ntlm_auths += 1;
                }
            } else if auth_pkg.contains("kerberos") {
                self.kerberos_aes_count += 1;
            }
        }

        if matches!(eid, 4625 | 4771 | 4776) {
            self.total_logon_failure += 1;
            if let Some(hk) = &hour_key {
                self.hourly.entry(hk.clone()).or_default().logon_failure += 1;
            }
            let sub = ev.sub_status.trim();
            if !sub.is_empty() {
                let label = describe_auth_substatus(sub);
                *self.substatus_counts.entry(label).or_insert(0) += 1;
            }
        }

        if eid == 4672 {
            self.total_privileged_4672 += 1;
            if let Some(hk) = &hour_key {
                self.hourly.entry(hk.clone()).or_default().privileged_logons += 1;
            }
        }

        // Track `(Actor, SourceIP, TargetServer)` access matrix ONLY when channel/provider matches
        // the Event ID semantics (prevents System Kernel-Boot/Kernel-General Event 25 from being
        // misclassified as TerminalServices-LocalSessionManager RDP Event 25).
        let is_rdp_eid = is_rdp_channel && matches!(eid, 1149 | 21 | 25);
        let is_winrm_eid = is_winrm_channel && matches!(eid, 91 | 169);
        let is_wmi_eid = is_wmi_channel && matches!(eid, 5857 | 5858 | 5861);
        let is_sec_access_eid =
            is_security_or_generic && matches!(eid, 4624 | 4625 | 4648 | 4672 | 4771 | 4776);
        let is_access_event = is_sec_access_eid || is_rdp_eid || is_winrm_eid || is_wmi_eid;
        if !is_access_event {
            return;
        }

        let actor = if matches!(eid, 4624 | 4625 | 4771 | 4776) && !ev.target_user.is_empty() {
            ev.target_user.trim().to_string()
        } else {
            ev.effective_actor().trim().to_string()
        };
        let actor_short = actor.rsplit('\\').next().unwrap_or(&actor).to_ascii_lowercase();
        if actor.is_empty() || is_windows_builtin_identity(&actor_short) {
            return;
        }

        let src_ip = if !ev.source_ip.is_empty() {
            ev.source_ip.clone()
        } else if !ev.source_host.is_empty() {
            ev.source_host.clone()
        } else {
            String::from("local")
        };
        let target_server = if eid == 4648 {
            ev.field_ci("TargetServerName")
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "localhost")
                .map(str::to_string)
                .unwrap_or_else(|| host.clone())
        } else {
            host.clone()
        };
        let target_key = if target_server.is_empty() {
            String::from("unknown-host")
        } else {
            target_server.clone()
        };

        let key = (actor.clone(), src_ip.clone(), target_key.clone());
        if self.access_matrix.contains_key(&key) || self.access_matrix.len() < MAX_MATRIX_ENTRIES {
            let agg = self.access_matrix.entry(key).or_default();
            if agg.source_host.is_empty() && !ev.source_host.is_empty() {
                agg.source_host = ev.source_host.clone();
            }
            if let Some(lt) = ev.logon_type {
                agg.logon_types.insert(format!("LT{lt}"));
            } else if is_rdp_eid {
                agg.logon_types.insert(format!("RDP({eid})"));
            } else if is_winrm_eid {
                agg.logon_types.insert(format!("WinRM({eid})"));
            } else if is_wmi_eid {
                agg.logon_types.insert(format!("WMI({eid})"));
            } else if eid == 4648 {
                agg.logon_types.insert(String::from("ExplicitCred(4648)"));
            }
            if !ev.auth_package.is_empty() {
                agg.auth_packages.insert(ev.auth_package.clone());
            }
            if matches!(eid, 4624 | 4648) || is_rdp_eid || is_winrm_eid {
                agg.success_count += 1;
                if ev.timestamp_ms > agg.last_success_ms {
                    agg.last_success_ms = ev.timestamp_ms;
                }
            } else if matches!(eid, 4625 | 4771 | 4776) {
                agg.failure_count += 1;
                if ev.timestamp_ms > 0
                    && (agg.first_failure_ms == 0 || ev.timestamp_ms < agg.first_failure_ms)
                {
                    agg.first_failure_ms = ev.timestamp_ms;
                }
            } else if eid == 4672 {
                agg.privileged_4672_count += 1;
            }
            if is_off_hours {
                agg.off_hours_count += 1;
            }
            if ev.timestamp_ms > 0 {
                if agg.first_seen_ms == 0 || ev.timestamp_ms < agg.first_seen_ms {
                    agg.first_seen_ms = ev.timestamp_ms;
                }
                if ev.timestamp_ms > agg.last_seen_ms {
                    agg.last_seen_ms = ev.timestamp_ms;
                }
            }
        }

        let is_dc = self.is_dc_host(&target_key);
        let lt = ev.logon_type.unwrap_or(0);
        let is_remote_interactive = (eid == 4624 && matches!(lt, 2 | 10))
            || is_rdp_eid
            || is_winrm_eid;

        // Behavioral Rule 1: Direct interactive / RDP / WinRM access to a Domain Controller
        if is_dc
            && is_remote_interactive
            && !actor_short.ends_with('$')
            && !is_windows_builtin_identity(&actor_short)
            && self.alerted_keys.insert(format!("dc_rdp:{actor}:{src_ip}:{target_key}"))
        {
            let how = if is_winrm_eid {
                format!("WinRM ({eid})")
            } else if is_rdp_eid || lt == 10 {
                format!("RDP (Event {eid}/LT10)")
            } else {
                format!("Interactive Console (4624/LT{lt})")
            };
            findings.push(make_finding(
                ev,
                "AD-DC-ACCESS-012",
                LogDomain::ActiveDirectory,
                Severity::High,
                how.clone(),
                format!("{src_ip} -> {target_key}"),
                format!(
                    "Direct `{how}` session to Domain Controller `{target_key}` from `{src_ip}` using account `{actor}` — verify authorized PAW/jump-host administration."
                ),
                format!(
                    "출발지 `{src_ip}`에서 계정 `{actor}`로 도메인 컨트롤러(DC) `{target_key}`에 직접 `{how}` 접속했습니다. 인가된 관리자 전용 단말(PAW) 작업인지 즉시 확인하세요."
                ),
            ));
        }

        // Behavioral Rule 2: Service account performing Interactive or RDP logon (`LT 2` / `LT 10`)
        if is_service_account_name(&actor_short)
            && ((eid == 4624 && matches!(lt, 2 | 10)) || matches!(eid, 1149 | 21 | 25))
            && self.alerted_keys.insert(format!("svc_int:{actor}:{target_key}"))
        {
            findings.push(make_finding(
                ev,
                "AD-SVC-INTERACTIVE-013",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                format!("Service Account Interactive/RDP (LT{lt}/EID {eid})"),
                format!("{actor} -> {target_key}"),
                format!(
                    "Service account `{actor}` performed an interactive/RDP logon on `{target_key}` from `{src_ip}` — strong indicator of stolen service credentials."
                ),
                format!(
                    "비대화형 서비스 계정(`{actor}`)이 `{src_ip}`에서 `{target_key}` 서버로 대화형/RDP 로그온을 수행했습니다. 서비스 계정 탈취 후 공격자 직접 로그인 징후입니다."
                ),
            ));
        }

        // Behavioral Rule 3: Multi-host Fan-out / Lateral Hopping by one actor
        if matches!(eid, 4624 | 4648 | 1149 | 21)
            && matches!(lt, 0 | 3 | 9 | 10)
            && !actor_short.ends_with('$')
        {
            let set = self.actor_targets.entry(actor.clone()).or_default();
            if set.len() < 128 {
                set.insert(target_key.clone());
            }
            if set.len() >= FANOUT_TARGET_THRESHOLD
                && self.alerted_keys.insert(format!("fanout:{actor}"))
            {
                let targets_list: Vec<String> = set.iter().take(6).cloned().collect();
                findings.push(make_finding(
                    ev,
                    "AD-FANOUT-014",
                    LogDomain::ActiveDirectory,
                    Severity::High,
                    format!("Lateral Fan-out ({} hosts)", set.len()),
                    targets_list.join(", "),
                    format!(
                        "Account `{actor}` authenticated laterally across {} distinct servers ({}) from `{src_ip}` — consistent with automated lateral movement / NetExec / ransomware staging.",
                        set.len(),
                        targets_list.join(", ")
                    ),
                    format!(
                        "계정 `{actor}`가 출발지 `{src_ip}`에서 서로 다른 {}대 서버({})로 연쇄 횡적 접속(Fan-out)을 수행했습니다. 자동화 횡적 이동 도구(NetExec/Impacket) 또는 랜섬웨어 확산 준비 징후입니다.",
                        set.len(),
                        targets_list.join(", ")
                    ),
                ));
            }
        }

        // Behavioral Rule 4: Single IP authenticating as multiple distinct accounts (Account Hopping)
        if eid == 4624
            && !actor_short.ends_with('$')
            && !matches!(src_ip.as_str(), "local" | "127.0.0.1" | "::1" | "-")
        {
            let set = self.ip_success_actors.entry(src_ip.clone()).or_default();
            if set.len() < 128 {
                set.insert(actor.clone());
            }
            if set.len() >= ACCOUNT_HOP_THRESHOLD
                && self.alerted_keys.insert(format!("accthop:{src_ip}"))
            {
                let accts: Vec<String> = set.iter().take(6).cloned().collect();
                findings.push(make_finding(
                    ev,
                    "AD-ACCT-HOP-015",
                    LogDomain::ActiveDirectory,
                    Severity::High,
                    format!("Account Hopping ({} accounts)", set.len()),
                    accts.join(", "),
                    format!(
                        "Single source `{src_ip}` successfully logged on using {} distinct user accounts ({}) — check for compromised pivot host / credential stuffing.",
                        set.len(),
                        accts.join(", ")
                    ),
                    format!(
                        "단일 출발지 `{src_ip}`에서 서로 다른 {}개 계정({})으로 연쇄 로그온에 성공했습니다. 침해된 거점 호스트(피벗)에서 탈취한 다수 자격 증명을 사용 중인지 확인하세요.",
                        set.len(),
                        accts.join(", ")
                    ),
                ));
            }
        }

        // Behavioral Rule 5: Machine account (`HOST$`) authenticating from multiple distinct remote IPs (Coercion / Relay)
        if eid == 4624
            && actor_short.ends_with('$')
            && !matches!(src_ip.as_str(), "local" | "127.0.0.1" | "::1" | "-")
        {
            let set = self.machine_ips.entry(actor.clone()).or_default();
            if set.len() < 32 {
                set.insert(src_ip.clone());
            }
            if set.len() >= 2 && self.alerted_keys.insert(format!("mach_ip:{actor}")) {
                let ips: Vec<String> = set.iter().cloned().collect();
                findings.push(make_finding(
                    ev,
                    "AD-COERCION-016",
                    LogDomain::ActiveDirectory,
                    Severity::Critical,
                    format!("Machine Account Multi-IP ({})", ips.len()),
                    format!("{actor} @ {}", ips.join(", ")),
                    format!(
                        "Machine account `{actor}` authenticated from {} distinct IPs ({}) — strong indicator of NTLM Relay, PetitPotam/PrinterBug coercion, or stolen machine hash.",
                        ips.len(),
                        ips.join(", ")
                    ),
                    format!(
                        "컴퓨터 머신 계정(`{actor}`)이 서로 다른 {}개 IP({})에서 인증을 수행했습니다. NTLM Relay, PetitPotam/PrinterBug 인증 강제(Coercion) 또는 머신 해시 탈취 징후입니다.",
                        ips.len(),
                        ips.join(", ")
                    ),
                ));
            }
        }
    }

    #[must_use]
    pub fn finalize(self, findings: &[ForensicFinding]) -> AdOperationalStats {
        let mut cred_funnel_enum_spray = 0u64;
        let mut cred_funnel_dump_dpapi = 0u64;
        let mut cred_funnel_ticket_pth_relay = 0u64;
        let mut cred_funnel_dc_takeover = 0u64;

        for f in findings {
            match f.rule_id.as_str() {
                "AD-SPRAY-006" | "EXCH-SPRAY-005" => cred_funnel_enum_spray += 1,
                "AD-CRED-DUMP-010" | "AD-DPAPI-017" | "AD-CREDMGR-018" | "AD-SHADOWCOPY-019" => {
                    cred_funnel_dump_dpapi += 1;
                }
                "AD-KERBEROAST-002"
                | "AD-ASREPROAST-003"
                | "AD-PTH-005"
                | "AD-GOLDEN-TICKET-020"
                | "AD-COERCION-016"
                | "AD-NTLMV1-021" => cred_funnel_ticket_pth_relay += 1,
                "AD-DCSYNC-001"
                | "AD-PRIV-GROUP-004"
                | "AD-ACL-GPO-008"
                | "AD-ADCS-009"
                | "AD-DC-ACCESS-012"
                | "AD-SVC-INTERACTIVE-013"
                | "AD-LDAP-DNS-022" => cred_funnel_dc_takeover += 1,
                _ => {}
            }
        }

        let mut all_dcs: BTreeSet<String> = self.explicit_dc_hosts.clone();
        all_dcs.extend(self.inferred_dc_hosts.iter().cloned());

        let mut dc_access_matrix: Vec<AdAccessPatternRow> = self
            .access_matrix
            .iter()
            .map(|((actor, source_ip, target_server), agg)| {
                let is_dc = self.is_dc_host(target_server);
                let distinct_targets = self
                    .actor_targets
                    .get(actor)
                    .map(BTreeSet::len)
                    .unwrap_or(1);
                let actor_short = actor.rsplit('\\').next().unwrap_or(actor).to_ascii_lowercase();

                let mut flags_en = Vec::new();
                let mut flags_ko = Vec::new();
                let mut risk = 0u64;

                if is_dc && (agg.logon_types.contains("LT10") || agg.logon_types.contains("LT2") || agg.logon_types.iter().any(|t| t.starts_with("RDP") || t.starts_with("WinRM"))) {
                    flags_en.push("Direct DC Interactive/RDP/WinRM");
                    flags_ko.push("DC 직접 대화형/RDP/WinRM 접속");
                    risk += 80;
                }
                if is_service_account_name(&actor_short) && (agg.logon_types.contains("LT10") || agg.logon_types.contains("LT2")) {
                    flags_en.push("Service Account Interactive Logon");
                    flags_ko.push("서비스 계정 대화형/RDP 로그온");
                    risk += 100;
                }
                if agg.off_hours_count > 0 && (is_dc || agg.privileged_4672_count > 0) {
                    flags_en.push("Off-Hours Privileged/DC Access");
                    flags_ko.push("심야(00~06시) 특권·DC 접속");
                    risk += 45;
                }
                if distinct_targets >= FANOUT_TARGET_THRESHOLD {
                    flags_en.push("Multi-Host Fan-out");
                    flags_ko.push("다수 서버 횡적 확산(Fan-out)");
                    risk += 60;
                }
                if agg.failure_count >= 5 && agg.success_count > 0 {
                    flags_en.push("Post-Failure Breakout");
                    flags_ko.push("반복 실패 후 접속 돌파");
                    risk += 90;
                }
                if agg.auth_packages.iter().any(|p| p.to_ascii_lowercase().contains("ntlm v1")) {
                    flags_en.push("Weak NTLMv1");
                    flags_ko.push("취약 NTLMv1 인증");
                    risk += 50;
                }
                if is_dc {
                    risk += 15;
                }
                if agg.privileged_4672_count > 0 {
                    risk += 10;
                }

                AdAccessPatternRow {
                    actor: actor.clone(),
                    source_ip: source_ip.clone(),
                    source_host: agg.source_host.clone(),
                    target_server: target_server.clone(),
                    is_dc_target: is_dc,
                    logon_types: agg.logon_types.iter().cloned().collect(),
                    auth_packages: agg.auth_packages.iter().cloned().collect(),
                    success_count: agg.success_count,
                    failure_count: agg.failure_count,
                    privileged_4672_count: agg.privileged_4672_count,
                    off_hours_count: agg.off_hours_count,
                    first_failure_ms: agg.first_failure_ms,
                    last_success_ms: agg.last_success_ms,
                    distinct_targets_for_actor: distinct_targets,
                    first_seen_display: if agg.first_seen_ms > 0 {
                        unix_ms_to_offset_iso(agg.first_seen_ms, self.tz_offset_min)
                    } else {
                        String::from("-")
                    },
                    last_seen_display: if agg.last_seen_ms > 0 {
                        unix_ms_to_offset_iso(agg.last_seen_ms, self.tz_offset_min)
                    } else {
                        String::from("-")
                    },
                    anomaly_flags_en: if flags_en.is_empty() {
                        String::from("Normal baseline")
                    } else {
                        flags_en.join(" | ")
                    },
                    anomaly_flags_ko: if flags_ko.is_empty() {
                        String::from("정상 베이스라인")
                    } else {
                        flags_ko.join(" | ")
                    },
                    risk_score: risk,
                }
            })
            .collect();
        dc_access_matrix.sort_by(|a, b| {
            b.risk_score
                .cmp(&a.risk_score)
                .then_with(|| b.is_dc_target.cmp(&a.is_dc_target))
                .then_with(|| (b.success_count + b.failure_count).cmp(&(a.success_count + a.failure_count)))
        });
        dc_access_matrix.truncate(500);

        let hourly_logons: Vec<AdHourlyLogonBucket> = self
            .hourly
            .into_iter()
            .map(|(hour_label, h)| AdHourlyLogonBucket {
                hour_label,
                logon_success: h.logon_success,
                logon_failure: h.logon_failure,
                privileged_logons: h.privileged_logons,
                kerberos_tickets: h.kerberos_tickets,
                ntlm_auths: h.ntlm_auths,
            })
            .collect();

        AdOperationalStats {
            total_logon_success: self.total_logon_success,
            total_logon_failure: self.total_logon_failure,
            total_privileged_4672: self.total_privileged_4672,
            kerberos_aes_count: self.kerberos_aes_count,
            kerberos_rc4_count: self.kerberos_rc4_count,
            ntlm_v2_count: self.ntlm_v2_count,
            ntlm_v1_count: self.ntlm_v1_count,
            inferred_dc_hosts: all_dcs.into_iter().collect(),
            logon_type_counts: self.logon_type_counts,
            substatus_counts: self.substatus_counts,
            cred_funnel_enum_spray,
            cred_funnel_dump_dpapi,
            cred_funnel_ticket_pth_relay,
            cred_funnel_dc_takeover,
            hourly_logons,
            dc_access_matrix,
        }
    }
}

#[must_use]
pub fn is_windows_builtin_identity(lower_short_name: &str) -> bool {
    matches!(
        lower_short_name,
        "system"
            | "local service"
            | "network service"
            | "anonymous logon"
            | "s-1-5-18"
            | "s-1-5-19"
            | "s-1-5-20"
            | "s-1-5-7"
            | "-"
    ) || lower_short_name.starts_with("dwm-")
        || lower_short_name.starts_with("umfd-")
}

#[must_use]
pub fn is_service_account_name(lower_short_name: &str) -> bool {
    lower_short_name.starts_with("svc_")
        || lower_short_name.starts_with("svc-")
        || lower_short_name.starts_with("service_")
        || lower_short_name.starts_with("sql_")
        || lower_short_name.starts_with("sqlsvc")
        || lower_short_name.starts_with("iis_")
        || lower_short_name.starts_with("backup_")
        || lower_short_name.starts_with("app_")
        || lower_short_name.ends_with("_svc")
}

#[must_use]
pub fn describe_logon_type(lt: u32) -> &'static str {
    match lt {
        2 => "LT2 — Interactive (콘솔 직접 로그인)",
        3 => "LT3 — Network (SMB/WinRM/LDAP 네트워크 접속)",
        4 => "LT4 — Batch (예약 작업 실행)",
        5 => "LT5 — Service (Windows 서비스 기동)",
        7 => "LT7 — Unlock (화면 잠금 해제)",
        8 => "LT8 — NetworkCleartext (IIS 기본인증/평문 네트워크)",
        9 => "LT9 — NewCredentials (runas /netonly — PtH 흔적 주의)",
        10 => "LT10 — RemoteInteractive (원격 데스크톱 RDP)",
        11 => "LT11 — CachedInteractive (캐시 자격 증명 로그인)",
        _ => "Other LogonType",
    }
}

#[must_use]
pub fn describe_auth_substatus(raw: &str) -> String {
    let low = raw.trim().to_ascii_lowercase();
    match low.as_str() {
        "0xc0000064" => String::from("0xC0000064 — 존재하지 않는 계정 (User Enumeration 징후)"),
        "0xc000006a" => String::from("0xC000006A — 잘못된 암호 (Password Spray / Brute-Force)"),
        "0xc0000234" => String::from("0xC0000234 — 계정 잠금 상태 (Account Locked Out)"),
        "0xc0000072" => String::from("0xC0000072 — 비활성화된 계정 시도 (퇴사자/구 관리자 표적)"),
        "0xc000006f" => String::from("0xC000006F — 허용 시간대 외 로그인 차단 (탈취 계정 외부 사용 주의)"),
        "0xc0000070" => String::from("0xC0000070 — 허용되지 않은 단말에서 로그인 차단 (탈취 계정 사용)"),
        "0xc0000071" => String::from("0xC0000071 — 암호 만료 (Expired Password)"),
        "0xc0000193" => String::from("0xC0000193 — 계정 기간 만료 (Account Expired)"),
        "0x18" => String::from("0x18 — Kerberos 사전인증 실패 (잘못된 암호 / Spray)"),
        "0x6" => String::from("0x6 — Kerberos 알 수 없는 주체 (계정 열거)"),
        "0x12" => String::from("0x12 — Kerberos 계정 비활성화/잠금"),
        _ => raw.trim().to_string(),
    }
}
