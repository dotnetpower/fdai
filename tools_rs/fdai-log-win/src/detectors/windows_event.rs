//! Windows Event Log (Security, System, PowerShell Operational, Sysmon, TaskScheduler,
//! TerminalServices/RDP, Windows Defender) intrusion & anti-forensics detector.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_domain_core::indicator_digest;
use fdai_domain_core::subscription_security_shield::threat_signature_engine::indicator_digest::{
    contains_any_digest, contains_digest,
};

use crate::detectors::active_directory::{make_finding, non_empty, truncate_one_line};
use crate::model::{is_private_or_loopback_ip, ForensicFinding, LogDomain, OnPremEvent, Severity};
use crate::stats::ad_stats::is_windows_builtin_identity;

/// Maximum gap (ms) between a `SYSTEM` `Event 4719` removal (`%%8448`/`%%8450`) and its matching
/// re-enable (`%%8449`/`%%8451`) for the same `(host, subcategory)` during normal GPO/Intune/MDM
/// atomic audit policy refreshes.
const AUDIT_POLICY_REAPPLY_WINDOW_MS: i64 = 10_000;

#[derive(Default)]
pub struct WindowsEventDetector {
    pub anti_forensics_detected: bool,
    /// Deferred `SYSTEM` Event 4719 audit-removal records awaiting confirmation that GPO/MDM did
    /// not immediately re-enable the same subcategory within `AUDIT_POLICY_REAPPLY_WINDOW_MS`.
    pending_system_4719: BTreeMap<(String, String), Vec<(i64, ForensicFinding)>>,
    endpoint: crate::detectors::endpoint_techniques::EndpointState,
}

impl WindowsEventDetector {
    /// Emit any un-reapplied `Event 4719` audit policy removals once log streaming completes.
    ///
    /// Only five distinct removals in one host and ten-second window qualify as a bulk review;
    /// a single or isolated removal remains Critical and sets anti-forensics.
    pub fn finalize(&mut self, out: &mut Vec<ForensicFinding>) {
        let pending = std::mem::take(&mut self.pending_system_4719);
        let mut by_host: BTreeMap<String, Vec<(i64, String, ForensicFinding)>> = BTreeMap::new();
        for ((host, subcategory), items) in pending {
            by_host.entry(host).or_default().extend(items.into_iter().map(|(ts, f)| (ts, subcategory.clone(), f)));
        }
        for (host, mut findings) in by_host {
            findings.sort_by_key(|(ts, _, _)| *ts);
            let mut bulk = vec![false; findings.len()];
            if !host.is_empty() {
                let mut counts = BTreeMap::<&str, usize>::new();
                let mut coverage = vec![0isize; findings.len() + 1];
                let mut end = 0;
                for (i, (start, category, _)) in findings.iter().enumerate() {
                    while end < findings.len() && findings[end].0 - *start <= AUDIT_POLICY_REAPPLY_WINDOW_MS {
                        *counts.entry(findings[end].1.as_str()).or_default() += 1;
                        end += 1;
                    }
                    if counts.len() >= 5 {
                        coverage[i] += 1;
                        coverage[end] -= 1;
                    }
                    if let Some(count) = counts.get_mut(category.as_str()) {
                        *count -= 1;
                        if *count == 0 { counts.remove(category.as_str()); }
                    }
                }
                let mut active = 0;
                for (i, flag) in bulk.iter_mut().enumerate() {
                    active += coverage[i];
                    *flag = active > 0;
                }
            }
            let mut reset = None;
            let mut reset_categories = std::collections::BTreeSet::new();
            for ((_, category, finding), grouped) in findings.into_iter().zip(bulk) {
                if !grouped {
                    self.anti_forensics_detected = true;
                    out.push(finding);
                } else {
                    reset_categories.insert(category);
                    if reset.is_none() { reset = Some(finding); }
                }
            }
            if let Some(mut first) = reset {
                let count = reset_categories.len();
                first.severity = Severity::Low;
                first.evidence_summary_en = format!(
                    "Audit policy was reset by a system identity on `{}`: {count} distinct subcategory removal(s) were not re-enabled within {}s (Event 4719). Confirm it was a planned policy refresh.",
                    first.host, AUDIT_POLICY_REAPPLY_WINDOW_MS / 1000
                );
                first.evidence_summary_ko = format!(
                    "`{}`에서 시스템 계정이 감사 정책을 초기화했습니다. 서로 다른 하위 범주 {count}건의 제거가 {}초 안에 다시 켜지지 않았습니다(Event 4719). 계획된 정책 갱신인지 확인하십시오.",
                    first.host, AUDIT_POLICY_REAPPLY_WINDOW_MS / 1000
                );
                out.push(first);
            }
        }
    }

    pub fn evaluate(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let Some(eid) = ev.event_id else {
            // Check raw text lines (e.g. PowerShell transcript / syslog) for critical Windows IOCs
            self.check_command_payload(ev, None, out);
            return;
        };

        let ch_low = ev.channel.to_ascii_lowercase();
        let prov_low = ev.provider.to_ascii_lowercase();
        let is_sysmon = ch_low.contains("sysmon") || prov_low.contains("sysmon");
        crate::detectors::endpoint_techniques::evaluate(&mut self.endpoint, ev, eid, out);
        let is_defender = ch_low.contains("defender") || prov_low.contains("defender");
        let is_rdp = ch_low.contains("terminalservices") || ch_low.contains("remotedesktop");
        let is_task = ch_low.contains("taskscheduler");
        let is_security_or_empty = ch_low.is_empty() || ch_low == "security";
        let is_eventlog_clear_104 = eid == 104
            && !is_sysmon
            && (ch_low.is_empty() || ch_low == "system")
            && (prov_low.is_empty() || prov_low.contains("eventlog"));

        // 1. Anti-forensics: Audit log cleared (Security 1102 / System Eventlog 104) or Audit Policy disabled (Security 4719)
        if (eid == 1102 && is_security_or_empty) || is_eventlog_clear_104 {
            self.anti_forensics_detected = true;
            let detail_en = match eid {
                1102 => format!("Windows Security audit log was CLEARED on `{}` by `{}`.", non_empty(&ev.computer, "host"), non_empty(ev.effective_actor(), "unknown")),
                _ => format!("Windows event channel `{}` was CLEARED on `{}`.", ev.field_ci("Channel").unwrap_or(&ev.channel), non_empty(&ev.computer, "host")),
            };
            let detail_ko = match eid {
                1102 => format!("`{}` 서버의 Windows 보안 감사 로그가 `{}` 계정에 의해 강제 삭제(Event 1102)되었습니다. 안티포렌식 증거 인멸 징후입니다.", non_empty(&ev.computer, "host"), non_empty(ev.effective_actor(), "unknown")),
                _ => format!("`{}` 서버의 이벤트 로그 채널(`{}`)이 강제 삭제(Event 104)되었습니다.", non_empty(&ev.computer, "host"), ev.field_ci("Channel").unwrap_or(&ev.channel)),
            };
            out.push(make_finding(
                ev,
                "WIN-LOG-CLEAR-001",
                LogDomain::WindowsEvent,
                Severity::Critical,
                format!("{eid} (Anti-Forensics)"),
                ev.channel.clone(),
                detail_en,
                detail_ko,
            ));
            return;
        }

        if eid == 4719 && is_security_or_empty {
            self.handle_audit_policy_change_4719(ev, out);
            return;
        }

        // 2. Service Installation (System 7045 / Security 4697)
        if eid == 7045 || eid == 4697 {
            self.check_service_install(ev, eid, out);
            return;
        }

        // 3. Scheduled Task Persistence (4698 / 4702 / TaskScheduler 106, 140)
        if eid == 4698 || eid == 4702 || (is_task && matches!(eid, 106 | 140)) {
            self.check_scheduled_task(ev, eid, out);
            return;
        }

        // 4. Process Creation (Security 4688 / Sysmon 1) & PowerShell ScriptBlock (4104 / 4103)
        if eid == 4688
            || (is_sysmon && eid == 1)
            || eid == 4104
            || eid == 4103
            || (eid == 800 && prov_low.contains("powershell"))
        {
            self.check_webshell_child_process(ev, eid, out);
            self.check_command_payload(ev, Some(eid), out);
            return;
        }

        // 5. Sysmon 10 (LSASS ProcessAccess)
        if is_sysmon && eid == 10 {
            let target_img = ev
                .field_ci("TargetImage")
                .unwrap_or(&ev.target_object)
                .to_ascii_lowercase();
            let granted = ev
                .field_ci("GrantedAccess")
                .unwrap_or("")
                .to_ascii_lowercase();
            let src_img = ev
                .field_ci("SourceImage")
                .unwrap_or(&ev.process_name)
                .to_ascii_lowercase();
            // System components routinely open LSASS with query rights; they only count as benign
            // from their system locations, so a same-named copy elsewhere is still reported.
            let system_location = ["\\windows\\system32\\", "\\windows\\syswow64\\", "\\program files\\", "\\program files (x86)\\", "\\programdata\\microsoft\\windows defender\\"]
                .iter()
                .any(|d| src_img.contains(d));
            let src_name = src_img.rsplit('\\').next().unwrap_or("");
            // Security products scan LSASS with full access from their own protected directory;
            // writing there needs administrator rights, so a user-path copy is still reported.
            let security_product = ["\\program files\\", "\\program files (x86)\\"]
                .iter()
                .any(|d| src_img.contains(d))
                && [
                    "avira", "avast", "\\avg\\", "kaspersky", "eset", "sophos", "bitdefender",
                    "malwarebytes", "crowdstrike", "sentinelone", "symantec", "mcafee",
                    "trend micro", "cylance", "carbon black", "trellix", "f-secure", "webroot",
                    "cybereason", "elastic",
                ]
                .iter()
                .any(|v| src_img.contains(v));
            let routine_system_source = security_product
                || (system_location
                    && matches!(
                        src_name,
                        "wmiprvse.exe" | "svchost.exe" | "taskmgr.exe" | "vmtoolsd.exe" | "werfault.exe" | "lsm.exe" | "services.exe" | "smss.exe" | "nissrv.exe" | "msiexec.exe"
                    ));
            // Inspection tools read every process; that is dual-use, not credential theft by itself.
            let inspection_tool = matches!(
                src_name,
                "procexp.exe" | "procexp64.exe" | "procmon.exe" | "procmon64.exe" | "processhacker.exe" | "perfmon.exe"
            );
            if target_img.ends_with("\\lsass.exe")
                && !src_img.contains("msmpeng.exe")
                && !src_img.contains("csrss.exe")
                && !src_img.contains("wininit.exe")
                && !routine_system_source
                && matches!(
                    granted.as_str(),
                    "0x1010" | "0x1410" | "0x1438" | "0x143a" | "0x1fffff" | "0x1038" | "0x1f0fff"
                )
            {
                out.push(make_finding(
                    ev,
                    "AD-CRED-DUMP-010",
                    LogDomain::ActiveDirectory,
                    if inspection_tool { Severity::Low } else { Severity::High },
                    format!("Sysmon 10 (LSASS {granted})"),
                    ev.process_name.clone(),
                    format!(
                        "Process `{}` opened `lsass.exe` with access mask `{granted}` on `{}`. This records access rights, not a memory read or dump.",
                        ev.process_name,
                        non_empty(&ev.computer, "host")
                    ),
                    format!(
                        "`{}` 호스트에서 `lsass.exe`를 연 프로세스 `{}`에 접근 권한 `{granted}`가 기록됐습니다. 실제 메모리 읽기나 덤프는 확인되지 않았습니다.",
                        non_empty(&ev.computer, "host"),
                        ev.process_name
                    ),
                ));
            }
            return;
        }

        // 6. Sysmon Persistence / Webshell Drop (11: FileCreate, 12/13: Registry, 19/20/21: WMI)
        if is_sysmon && matches!(eid, 11 | 12 | 13 | 19 | 20 | 21) {
            self.check_sysmon_persistence(ev, eid, out);
            return;
        }

        // 7. Windows Defender Tampering / Malware Detection (5001, 5007, 1116, 1117)
        if (is_defender || ch_low.is_empty()) && matches!(eid, 5001 | 5007 | 1116 | 1117) {
            self.check_defender_events(ev, eid, out);
            return;
        }

        // 8. Lateral Movement: SMB Admin Share (5140/5145), External RDP (4624 LT10 / 1149 / 21), Explicit Creds (4648)
        if matches!(eid, 5140 | 5145) {
            self.check_smb_admin_share(ev, eid, out);
        } else if (eid == 4624 && ev.logon_type == Some(10)) || (is_rdp && matches!(eid, 1149 | 21)) {
            self.check_suspicious_rdp(ev, eid, out);
        } else if eid == 4648 {
            self.check_explicit_credentials(ev, out);
        }
    }

    fn check_service_install(&self, ev: &OnPremEvent, eid: u32, out: &mut Vec<ForensicFinding>) {
        let svc_name = ev
            .field_ci("ServiceName")
            .unwrap_or(&ev.target_object)
            .to_string();
        let img = ev
            .field_ci("ImagePath")
            .or_else(|| ev.field_ci("ServiceFileName"))
            .unwrap_or(&ev.command_line);
        let low = format!("{} {}", svc_name, img).to_ascii_lowercase();

        let suspicious = low.contains("cmd.exe")
            || low.contains("cmd /c")
            || low.contains("powershell")
            || low.contains("pwsh")
            || low.contains("psexesvc")
            || low.contains("paexec")
            || low.contains("csexec")
            || low.contains("\\\\.\\pipe\\")
            || low.contains("%comspec%")
            || low.contains("\\temp\\")
            || low.contains("\\users\\public\\")
            || low.contains("\\perflogs\\")
            || low.contains("mshta")
            || low.contains("rundll32")
            || low.contains("base64")
            || low.contains("-enc");

        if suspicious {
            let sev = if low.contains("\\\\.\\pipe\\") || low.contains("-enc") || low.contains("psexesvc") {
                Severity::Critical
            } else {
                Severity::High
            };
            out.push(make_finding(
                ev,
                "WIN-SVC-PERSIST-002",
                LogDomain::WindowsEvent,
                sev,
                format!("{eid} (Service Install)"),
                svc_name.clone(),
                format!(
                    "Suspicious Windows service `{svc_name}` installed on `{}` executing `{}`.",
                    non_empty(&ev.computer, "host"),
                    truncate_one_line(img, 180)
                ),
                format!(
                    "`{}` 서버에 의심 서비스 `{svc_name}`가 등록되었습니다(실행 경로: `{}`). 원격 명령 실행(PsExec/Cobalt Strike) 또는 백도어 지속성 여부를 즉시 확인하세요.",
                    non_empty(&ev.computer, "host"),
                    truncate_one_line(img, 180)
                ),
            ));
        }
    }

    fn check_scheduled_task(&self, ev: &OnPremEvent, eid: u32, out: &mut Vec<ForensicFinding>) {
        let task_name = ev
            .field_ci("TaskName")
            .unwrap_or(&ev.target_object)
            .to_string();
        let raw_content = ev
            .field_ci("TaskContent")
            .or_else(|| ev.field_ci("TaskContentNew"))
            .unwrap_or(&ev.raw_excerpt);

        // Extract `<Actions>...</Actions>` (or `<Command>`/`<Arguments>`) when TaskContent is XML
        // so the standard Windows Task Scheduler XML namespace (`xmlns="http://schemas.microsoft.com/..."`)
        // never triggers `http://` false positives on every legitimate scheduled task.
        let low_content = raw_content.to_ascii_lowercase();
        let action_slice = if let Some(s) = low_content.find("<actions") {
            let tail = &low_content[s..];
            if let Some(e) = tail.find("</actions>") {
                &tail[..e + 10]
            } else {
                tail
            }
        } else {
            low_content.as_str()
        };
        let sanitized = action_slice
            .replace("http://schemas.microsoft.com/", "")
            .replace("https://schemas.microsoft.com/", "")
            .replace("http://www.w3.org/", "")
            .replace("https://www.w3.org/", "");
        let body = format!("{} {}", task_name.to_ascii_lowercase(), sanitized);

        // Built-in Microsoft/Windows scheduled tasks without malicious execution flags are benign.
        let task_low = task_name.to_ascii_lowercase();
        let is_builtin_ms_task = task_low.starts_with("\\microsoft\\windows\\")
            || task_low.starts_with("\\microsoft\\office\\")
            || task_low.starts_with("\\softlanding\\");

        let has_high_risk_payload = body.contains("-enc")
            || body.contains("-encodedcommand")
            || body.contains("frombase64string")
            || body.contains("downloadstring")
            || body.contains("invoke-expression")
            || body.contains("iex(")
            || body.contains("mshta")
            || body.contains("\\\\users\\\\public\\\\")
            || body.contains("\\users\\public\\")
            || body.contains("\\temp\\")
            || body.contains("\\appdata\\local\\temp\\")
            || body.contains("http://")
            || body.contains("https://");

        let has_lolbin_exec = body.contains("powershell")
            || body.contains("pwsh")
            || body.contains("cmd.exe")
            || body.contains("rundll32")
            || body.contains("regsvr32")
            || body.contains("wscript")
            || body.contains("cscript");

        let suspicious = has_high_risk_payload || (has_lolbin_exec && !is_builtin_ms_task);

        if suspicious {
            out.push(make_finding(
                ev,
                "WIN-SCHTASK-003",
                LogDomain::WindowsEvent,
                Severity::High,
                format!("{eid} (Scheduled Task)"),
                task_name.clone(),
                format!(
                    "Suspicious Scheduled Task `{task_name}` registered/modified on `{}`.",
                    non_empty(&ev.computer, "host")
                ),
                format!(
                    "`{}` 서버에 의심 스크립트/LOLBin을 호출하는 예약 작업 `{task_name}`이 등록/수정되었습니다.",
                    non_empty(&ev.computer, "host")
                ),
            ));
        }
    }

    fn check_webshell_child_process(
        &self,
        ev: &OnPremEvent,
        eid: u32,
        out: &mut Vec<ForensicFinding>,
    ) {
        let parent = ev.parent_process.to_ascii_lowercase();
        let child = ev.process_name.to_ascii_lowercase();
        let is_web_parent = parent.ends_with("w3wp.exe")
            || parent.ends_with("umworkerprocess.exe")
            || parent.ends_with("msexchangefrontendtransport.exe")
            || parent.ends_with("msexchangeowaapppool.exe")
            || parent.ends_with("httpd.exe")
            || parent.ends_with("tomcat9.exe")
            || parent.ends_with("java.exe") && parent.contains("tomcat");
        if !is_web_parent {
            return;
        }
        let is_shell_child = child.ends_with("cmd.exe")
            || child.ends_with("powershell.exe")
            || child.ends_with("pwsh.exe")
            || child.ends_with("whoami.exe")
            || child.ends_with("net.exe")
            || child.ends_with("net1.exe")
            || child.ends_with("nltest.exe")
            || child.ends_with("certutil.exe")
            || child.ends_with("bitsadmin.exe")
            || child.ends_with("curl.exe")
            || child.ends_with("mshta.exe")
            || child.ends_with("rundll32.exe")
            || child.ends_with("csc.exe") && ev.command_line.to_ascii_lowercase().contains("\\temp\\");

        if is_shell_child {
            out.push(make_finding(
                ev,
                "WIN-WEBSHELL-PROC-004",
                LogDomain::WindowsEvent,
                Severity::Critical,
                format!("{eid} (Webshell Child Process)"),
                format!("{} -> {}", ev.parent_process, ev.process_name),
                format!(
                    "ACTIVE WEBSHELL RCE: Web worker `{}` spawned `{}` with command `{}` on `{}`.",
                    ev.parent_process,
                    ev.process_name,
                    truncate_one_line(&ev.command_line, 180),
                    non_empty(&ev.computer, "host")
                ),
                format!(
                    "웹셸 원격 명령 실행(RCE) 확정 징후: `{}` 서버에서 웹 프로세스(`{}`)가 하위 셸(`{}`)을 실행했습니다(명령: `{}`).",
                    non_empty(&ev.computer, "host"),
                    ev.parent_process,
                    ev.process_name,
                    truncate_one_line(&ev.command_line, 180)
                ),
            ));
        }
    }

    fn check_command_payload(
        &mut self,
        ev: &OnPremEvent,
        eid: Option<u32>,
        out: &mut Vec<ForensicFinding>,
    ) {
        let joined_fields: String;
        let cmd = if !ev.command_line.is_empty() {
            ev.command_line.as_str()
        } else if eid == Some(800) && ev.raw_excerpt.is_empty() {
            joined_fields = ev.fields.values().cloned().collect::<Vec<_>>().join(" ");
            joined_fields.as_str()
        } else {
            ev.raw_excerpt.as_str()
        };
        if cmd.len() < 8 {
            return;
        }
        let low = cmd.to_ascii_lowercase();
        let ev_tag = eid.map(|id| id.to_string()).unwrap_or_else(|| String::from("Text"));

        // Anti-forensics command line (`wevtutil cl` / `Clear-EventLog`)
        if (low.contains("wevtutil") && (low.contains(" cl ") || low.contains(" clear-log ")))
            || low.contains("clear-eventlog")
            || low.contains("remove-eventlog")
        {
            self.anti_forensics_detected = true;
            out.push(make_finding(
                ev,
                "WIN-LOG-CLEAR-001",
                LogDomain::WindowsEvent,
                Severity::Critical,
                format!("{ev_tag} (Log Clear Cmd)"),
                non_empty(&ev.process_name, "wevtutil").to_string(),
                format!("Event log clearing command executed: `{}`", truncate_one_line(cmd, 180)),
                format!("이벤트 로그 강제 삭제 명령(`{}`)이 실행되었습니다. 흔적 은폐 시도입니다.", truncate_one_line(cmd, 180)),
            ));
            return;
        }

        // Ransomware shadow copy / backup destruction
        if (contains_digest(&low, &indicator_digest!("vssadmin"))
            && low.contains("delete")
            && low.contains("shadows"))
            || (low.contains("wmic") && low.contains("shadowcopy") && low.contains("delete"))
            || (contains_digest(&low, &indicator_digest!("wbadmin")) && low.contains("delete"))
            || (low.contains("bcdedit")
                && contains_any_digest(
                    &low,
                    &[
                        indicator_digest!("recoveryenabled no"),
                        indicator_digest!("ignoreallfailures"),
                    ],
                ))
        {
            out.push(make_finding(
                ev,
                "WIN-RANSOM-006",
                LogDomain::WindowsEvent,
                Severity::Critical,
                format!("{ev_tag} (Ransomware Recovery Kill)"),
                non_empty(&ev.process_name, "vssadmin").to_string(),
                format!(
                    "Ransomware recovery-inhibition command detected on `{}`: `{}`",
                    non_empty(&ev.computer, "host"),
                    truncate_one_line(cmd, 180)
                ),
                format!(
                    "`{}` 서버에서 랜섬웨어 복구 무력화(섀도 복사본/백업 삭제) 명령(`{}`)이 실행되었습니다. 즉시 격리가 필요합니다.",
                    non_empty(&ev.computer, "host"),
                    truncate_one_line(cmd, 180)
                ),
            ));
            return;
        }

        // Defender tampering via PowerShell
        if contains_digest(&low, &indicator_digest!("set-mppreference"))
            && contains_digest(&low, &indicator_digest!("disablerealtimemonitoring"))
            || contains_digest(&low, &indicator_digest!("add-mppreference"))
                && contains_digest(&low, &indicator_digest!("exclusionpath"))
        {
            out.push(make_finding(
                ev,
                "WIN-DEFENDER-TAMPER-007",
                LogDomain::WindowsEvent,
                Severity::Critical,
                format!("{ev_tag} (Defender Tamper Cmd)"),
                String::from("Windows Defender"),
                format!("Defender protection disabled or exclusion added: `{}`", truncate_one_line(cmd, 180)),
                format!("Windows Defender 실시간 보호 중지 또는 검사 예외 경로 추가 명령(`{}`)이 실행되었습니다.", truncate_one_line(cmd, 180)),
            ));
            return;
        }

        // Encoded PowerShell, AMSI bypass, download cradles, LOLBins
        let is_encoded_ps = (low.contains("powershell") || low.contains("pwsh") || eid == Some(4104))
            && ((has_encoded_flag(&low) && !encoded_payloads_are_script_paths(cmd))
                || low.contains("frombase64string")
                || contains_any_digest(
                    &low,
                    &[
                        indicator_digest!("amsiutils"),
                        indicator_digest!("amsiinitfailed"),
                        indicator_digest!("invoke-mimikatz"),
                    ],
                )
                || low.contains("downloadstring(")
                || low.contains("downloadfile(")
                || low.contains("invoke-expression")
                || low.contains("iex(")
                || low.contains("iex ")
                || low.contains("reflection.assembly") && low.contains("load("));

        let is_lolbin = (low.contains("certutil") && (low.contains("-urlcache") || low.contains("-decode")))
            || (low.contains("mshta") && (low.contains("http://") || low.contains("https://") || low.contains("vbscript:") || low.contains("javascript:")))
            || (low.contains("regsvr32") && low.contains("/i:http"))
            || (low.contains("bitsadmin") && low.contains("/transfer"))
            || (low.contains("rundll32") && (low.contains("javascript:") || low.contains("comsvcs")))
            || (low.contains("wmic") && low.contains("process call create"));

        if is_encoded_ps || is_lolbin {
            let sev = if low.contains("amsi")
                || contains_digest(&low, &indicator_digest!("mimikatz"))
                || low.contains("downloadstring")
            {
                Severity::Critical
            } else {
                Severity::High
            };
            out.push(make_finding(
                ev,
                "WIN-PROC-LOLBIN-005",
                LogDomain::WindowsEvent,
                sev,
                format!("{ev_tag} (PowerShell / LOLBin)"),
                non_empty(&ev.process_name, "PowerShell/LOLBin").to_string(),
                format!(
                    "Suspicious encoded PowerShell or LOLBin execution on `{}`: `{}`",
                    non_empty(&ev.computer, "host"),
                    truncate_one_line(cmd, 180)
                ),
                format!(
                    "`{}` 서버에서 난독화 PowerShell 또는 LOLBin 악용 명령(`{}`)이 탐지되었습니다.",
                    non_empty(&ev.computer, "host"),
                    truncate_one_line(cmd, 180)
                ),
            ));
        }
    }

    fn check_sysmon_persistence(&self, ev: &OnPremEvent, eid: u32, out: &mut Vec<ForensicFinding>) {
        let target = ev.target_object.to_ascii_lowercase();
        match eid {
            11 => {
                // Webshell file drop in IIS/Exchange webroot
                let is_web_ext = target.ends_with(".aspx")
                    || target.ends_with(".ashx")
                    || target.ends_with(".asmx")
                    || target.ends_with(".jsp")
                    || target.ends_with(".php");
                let is_web_path = target.contains("\\inetpub\\")
                    || target.contains("\\frontend\\httpproxy\\")
                    || target.contains("\\owa\\auth\\")
                    || target.contains("\\ecp\\")
                    || target.contains("\\aspnet_client\\");
                if is_web_ext && is_web_path {
                    out.push(make_finding(
                        ev,
                        "WIN-SYSMON-PERSIST-009",
                        LogDomain::WindowsEvent,
                        Severity::Critical,
                        String::from("Sysmon 11 (Webshell Drop)"),
                        ev.target_object.clone(),
                        format!(
                            "Web script `{}` created inside IIS/Exchange webroot by `{}`.",
                            ev.target_object, ev.process_name
                        ),
                        format!(
                            "`{}` 프로세스가 IIS/Exchange 웹 경로에 의심 웹 스크립트(`{}`)를 생성했습니다. 웹셸 투하 가능성이 매우 높습니다.",
                            ev.process_name, ev.target_object
                        ),
                    ));
                }
            }
            12 | 13 => {
                let writer = ev
                    .process_name
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let written = ev.field_ci("Details").unwrap_or("").to_ascii_lowercase();
                let routine_install = matches!(
                    writer.as_str(),
                    "msiexec.exe" | "trustedinstaller.exe" | "tiworker.exe"
                ) && (written.contains("\\program files") || written.contains("\\windows\\"));
                let runtime_runonce = ev.process_name.to_ascii_lowercase().replace('/', "\\");
                let runtime_runonce = runtime_runonce.starts_with("c:\\windows\\temp\\")
                    && runtime_runonce.contains("\\.be\\")
                    && writer.starts_with("windowsdesktop-runtime-")
                    && writer.ends_with(".exe")
                    && target.split_once("\\currentversion").is_some_and(|(_, tail)| {
                        tail == "\\runonce" || tail.starts_with("\\runonce\\")
                    })
                    && !["powershell", "cmd.exe", "wscript", "rundll32"]
                        .iter().any(|bad| written.contains(bad));
                // The session manager creates registry links at boot, and an installed program
                // registers its own binary from its installation directory.
                let session_manager_link =
                    writer == "smss.exe" && target.ends_with("\\symboliclinkvalue");
                let office_ifeo = if writer == "integrator.exe"
                    && (ev
                        .process_name
                        .to_ascii_lowercase()
                        .starts_with("c:\\program files\\microsoft office\\root\\integration\\")
                        || ev.process_name.to_ascii_lowercase().starts_with(
                            "c:\\program files (x86)\\microsoft office\\root\\integration\\",
                        )) {
                    let key = target
                        .rsplit_once("\\image file execution options\\")
                        .map(|(_, rest)| rest);
                    key.is_some_and(|rest| {
                        let name = rest.split('\\').next().unwrap_or("");
                        let office_binary = name.starts_with("mso") && name.ends_with(".exe")
                            || matches!(
                                name,
                                "outlook.exe"
                                    | "excel.exe"
                                    | "winword.exe"
                                    | "powerpnt.exe"
                                    | "onenote.exe"
                                    | "msaccess.exe"
                                    | "mspub.exe" | "scanost.exe" | "scanpst.exe"
                                    | "visio.exe"
                                    | "orgchart.exe"
                            );
                        let mitigation = rest.ends_with("\\mitigationoptions") || rest == name;
                        office_binary
                            && mitigation
                            && (target.contains("\\clicktorunstore\\")
                                || !target.contains("\\debugger"))
                    })
                } else {
                    false
                };
                let own_program_dir = ev
                    .process_name
                    .to_ascii_lowercase()
                    .replace('/', "\\")
                    .rsplit_once('\\')
                    .is_some_and(|(dir, _)| {
                        (dir.starts_with("c:\\program files")) && written.contains(dir)
                    });
                let autorun_key = ["\\run", "\\runonce", "\\runservices", "\\runonceex"]
                    .iter()
                    .any(|name| {
                        target
                            .split_once("\\currentversion")
                            .is_some_and(|(_, tail)| {
                                tail == *name || tail.starts_with(&format!("{name}\\"))
                            })
                    });
                if !routine_install
                    && !runtime_runonce
                    && !session_manager_link
                    && !office_ifeo
                    && !own_program_dir
                    && (autorun_key
                    || target.contains("\\image file execution options\\")
                    || target.contains("\\control\\lsa\\security packages")
                    || target.contains("\\control\\lsa\\notification packages")
                    || target.contains("\\winlogon\\shell")
                    || target.contains("\\winlogon\\userinit"))
                {
                    out.push(make_finding(
                        ev,
                        "WIN-SYSMON-PERSIST-009",
                        LogDomain::WindowsEvent,
                        Severity::High,
                        format!("Sysmon {eid} (Registry Persist)"),
                        ev.target_object.clone(),
                        format!(
                            "Persistence registry key modified by `{}`: `{}`",
                            ev.process_name, ev.target_object
                        ),
                        format!(
                            "`{}` 프로세스가 자동 실행/인증 지속성 레지스트리 키(`{}`)를 수정했습니다.",
                            ev.process_name, ev.target_object
                        ),
                    ));
                }
            }
            19..=21 => {
                out.push(make_finding(
                    ev,
                    "WIN-SYSMON-PERSIST-009",
                    LogDomain::WindowsEvent,
                    Severity::Critical,
                    format!("Sysmon {eid} (WMI Persistence)"),
                    ev.target_object.clone(),
                    format!("WMI Event Subscription persistence registered on `{}`.", non_empty(&ev.computer, "host")),
                    format!("`{}` 서버에 WMI 이벤트 구독 기반 영구 백도어(Sysmon {eid})가 등록되었습니다.", non_empty(&ev.computer, "host")),
                ));
            }
            _ => {}
        }
    }

    /// Distinguish real audit-policy weakening from benign GPO/Intune/MDM atomic policy refresh:
    /// - `%%8449` / `%%8451` (Success/Failure Added) strengthens auditing and is never anti-forensics.
    /// - `SYSTEM` / machine-account (`HOST$`) removals (`%%8448` / `%%8450`) that are immediately
    ///   re-applied with `%%8449` / `%%8451` for the same `(host, subcategory)` within 10s are
    ///   standard Windows Group Policy / MDM refresh pairs.
    /// - Any non-SYSTEM or isolated unreapplied removal fires `WIN-LOG-CLEAR-001` (Critical).
    fn handle_audit_policy_change_4719(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let changes_raw = ev
            .field_ci("AuditPolicyChanges")
            .unwrap_or("")
            .to_ascii_lowercase();
        let has_removed = changes_raw.contains("%%8448")
            || changes_raw.contains("%%8450")
            || changes_raw.contains("removed");
        let has_added = changes_raw.contains("%%8449")
            || changes_raw.contains("%%8451")
            || changes_raw.contains("added");

        let host_key = ev.computer.trim().to_ascii_lowercase();
        let subcat_key = ev
            .field_ci("SubcategoryGuid")
            .or_else(|| ev.field_ci("SubcategoryId"))
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let pair_key = (host_key, subcat_key);

        // Pure audit strengthening (`%%8449`/`%%8451` only): also clears any matching pending
        // SYSTEM removal within the atomic GPO/MDM refresh window.
        if has_added && !has_removed {
            if let Some(pending) = self.pending_system_4719.get_mut(&pair_key) {
                pending.retain(|(ts, _)| {
                    ev.timestamp_ms <= 0
                        || *ts <= 0
                        || (ev.timestamp_ms - *ts).abs() > AUDIT_POLICY_REAPPLY_WINDOW_MS
                });
                if pending.is_empty() {
                    self.pending_system_4719.remove(&pair_key);
                }
            }
            return;
        }

        let actor = ev.effective_actor();
        let actor_short = actor.rsplit('\\').next().unwrap_or(actor).to_ascii_lowercase();
        let sid = ev
            .field_ci("SubjectUserSid")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let is_system_actor = sid == "s-1-5-18"
            || actor_short.ends_with('$')
            || is_windows_builtin_identity(&actor_short);

        let finding = make_finding(
            ev,
            "WIN-LOG-CLEAR-001",
            LogDomain::WindowsEvent,
            Severity::Critical,
            String::from("4719 (Anti-Forensics)"),
            ev.channel.clone(),
            format!(
                "Windows Audit Policy was modified/weakened (Event 4719) on `{}` by `{}`.",
                non_empty(&ev.computer, "host"),
                non_empty(actor, "unknown")
            ),
            format!(
                "`{}` 서버의 Windows 감사 정책이 변경/약화(Event 4719)되었습니다(행위자: `{}`).",
                non_empty(&ev.computer, "host"),
                non_empty(actor, "unknown")
            ),
        );

        // If `AuditPolicyChanges` is absent (e.g., stripped CSV export) or invoked by a human/non-SYSTEM
        // account, alert immediately. For SYSTEM/machine removals with a subcategory key, defer briefly
        // until finalize so atomic GPO/MDM reset-then-reapply pairs cancel cleanly.
        if is_system_actor && has_removed && !pair_key.1.is_empty() && ev.timestamp_ms > 0 {
            let entry = self.pending_system_4719.entry(pair_key).or_default();
            if entry.len() < 256 {
                entry.push((ev.timestamp_ms, finding));
            }
        } else {
            self.anti_forensics_detected = true;
            out.push(finding);
        }
    }

    fn check_defender_events(&self, ev: &OnPremEvent, eid: u32, out: &mut Vec<ForensicFinding>) {
        let low = ev.raw_excerpt.to_ascii_lowercase();
        let should_alert = match eid {
            5001 | 1116 | 1117 => true,
            5007 => low.contains("exclusions\\paths")
                || low.contains("exclusions\\extensions")
                || low.contains("disablerealtimemonitoring")
                || low.contains("inetpub")
                || low.contains(".aspx"),
            _ => false,
        };
        if !should_alert {
            return;
        }
        out.push(make_finding(
            ev,
            "WIN-DEFENDER-TAMPER-007",
            LogDomain::WindowsEvent,
            Severity::Critical,
            format!("Defender {eid}"),
            ev.field_ci("Threat Name")
                .or_else(|| ev.field_ci("New Value"))
                .unwrap_or("Windows Defender")
                .to_string(),
            format!(
                "Windows Defender security alert/tampering (Event {eid}) on `{}`: {}",
                non_empty(&ev.computer, "host"),
                truncate_one_line(&ev.raw_excerpt, 180)
            ),
            format!(
                "`{}` 서버에서 Windows Defender 보안 경보 또는 무력화(Event {eid})가 기록되었습니다: {}",
                non_empty(&ev.computer, "host"),
                truncate_one_line(&ev.raw_excerpt, 180)
            ),
        ));
    }

    fn check_smb_admin_share(&self, ev: &OnPremEvent, eid: u32, out: &mut Vec<ForensicFinding>) {
        let share = ev.field_ci("ShareName").unwrap_or("").to_ascii_lowercase();
        let rel = ev
            .field_ci("RelativeTargetName")
            .unwrap_or("")
            .to_ascii_lowercase();
        let access_mask = ev.field_ci("AccessMask").unwrap_or("").to_ascii_lowercase();
        let access_list = ev.field_ci("AccessList").unwrap_or("").to_ascii_lowercase();
        let is_admin_share = share.contains("admin$") || share.contains("c$") || share.contains("ipc$");
        let is_sysvol_write = (share.contains("sysvol") || share.contains("netlogon"))
            && (access_list.contains("writedata")
                || access_list.contains("4417")
                || access_mask == "0x2"
                || access_mask == "0x12019f");
        // Restrict IPC$ coercion detection to high-signal coercion/relay pipes (`efsrpc`/`efsr`,
        // `spoolss`, `netdfs`, `winreg` from non-machine accounts). Exclude routine AD logon/GPO
        // pipes (`netlogon`, `samr`, plain `lsarpc`) that fire continuously on every healthy DC.
        let actor_short = ev
            .effective_actor()
            .rsplit('\\')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_coercion_pipe = rel.contains("efsrpc")
            || rel.contains("efsr")
            || rel.contains("spoolss")
            || rel.contains("netdfs")
            || (rel.contains("winreg")
                && !actor_short.ends_with('$')
                && !is_windows_builtin_identity(&actor_short));
        let is_exec_drop = rel.ends_with(".exe")
            || rel.ends_with(".dll")
            || rel.ends_with(".ps1")
            || rel.ends_with(".bat")
            || rel.ends_with(".aspx")
            || rel.contains("psexesvc")
            || rel.contains("svcctl")
            || rel.contains("atsvc");

        if eid == 5145 && is_coercion_pipe && share.contains("ipc$") {
            out.push(make_finding(
                ev,
                "AD-COERCION-016",
                LogDomain::ActiveDirectory,
                Severity::High,
                format!("5145 (RPC Coercion/Relay Pipe: {rel})"),
                format!("{share}\\{rel}"),
                format!(
                    "Sensitive RPC named pipe `{share}\\{rel}` accessed from `{}` by `{}` — associated with PetitPotam/PrinterBug/DFSCoerce NTLM Relay, Zerologon, or remote SAM/registry dumping.",
                    ev.source_ip,
                    ev.effective_actor()
                ),
                format!(
                    "`{}` IP에서 `{}` 계정이 민감 RPC 파이프(`{share}\\{rel}`)에 접근했습니다. PetitPotam/PrinterBug 인증 강제(NTLM Relay), 원격 SAM 열거 또는 레지스트리 덤프 시도 여부를 확인하세요.",
                    ev.source_ip,
                    ev.effective_actor()
                ),
            ));
            return;
        }

        if eid == 5145 && is_sysvol_write {
            out.push(make_finding(
                ev,
                "AD-ACL-GPO-008",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                String::from("5145 (SYSVOL/NETLOGON Write)"),
                format!("{share}\\{rel}"),
                format!(
                    "Write access to `{share}\\{rel}` from `{}` by `{}` — potential GPO / logon script domain-wide backdoor.",
                    ev.source_ip,
                    ev.effective_actor()
                ),
                format!(
                    "`{}` IP에서 `{}` 계정이 `{share}\\{rel}`에 쓰기 접근을 수행했습니다. 도메인 전체에 배포되는 GPO/로그온 스크립트 백도어 삽입 여부를 즉시 확인하세요.",
                    ev.source_ip,
                    ev.effective_actor()
                ),
            ));
            return;
        }

        if is_admin_share && (eid == 5145 && is_exec_drop) {
            out.push(make_finding(
                ev,
                "WIN-LATERAL-008",
                LogDomain::WindowsEvent,
                Severity::High,
                format!("{eid} (SMB Admin Share Drop)"),
                format!("{share}\\{rel}"),
                format!(
                    "Executable/RPC lateral movement object `{share}\\{rel}` accessed from `{}` by `{}`.",
                    ev.source_ip,
                    ev.effective_actor()
                ),
                format!(
                    "`{}` IP에서 `{}` 계정이 관리자 공유 폴더(`{share}\\{rel}`)로 실행 파일 또는 원격 서비스 파이프에 접근했습니다.",
                    ev.source_ip,
                    ev.effective_actor()
                ),
            ));
        }
    }

    fn check_suspicious_rdp(&self, ev: &OnPremEvent, eid: u32, out: &mut Vec<ForensicFinding>) {
        let raw_ip = ev.source_ip.trim();
        let ip = match raw_ip.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') && port.chars().all(|c| c.is_ascii_digit()) => host,
            _ => raw_ip.trim_matches(|c| c == '[' || c == ']'),
        };
        // `LOCAL`, host names, and `-` are not network origins.
        if ip.parse::<std::net::IpAddr>().is_err() || is_private_or_loopback_ip(ip) {
            return;
        }
        out.push(make_finding(
            ev,
            "WIN-LATERAL-008",
            LogDomain::WindowsEvent,
            Severity::High,
            format!("{eid} (Public IP RDP)"),
            non_empty(&ev.computer, "RDP-Host").to_string(),
            format!(
                "RDP logon/session on `{}` originated directly from public IP `{ip}` as `{}`.",
                non_empty(&ev.computer, "host"),
                ev.effective_actor()
            ),
            format!(
                "외부 공인 IP `{ip}`에서 `{}` 서버로 직접 RDP 접속(계정: `{}`)이 발생했습니다. 비인가 원격 제어 여부를 즉시 확인하세요.",
                non_empty(&ev.computer, "host"),
                ev.effective_actor()
            ),
        ));
    }

    fn check_explicit_credentials(&self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        let target_srv = ev
            .field_ci("TargetServerName")
            .unwrap_or(&ev.target_object)
            .trim()
            .to_ascii_lowercase();
        let target_u = ev.target_user.to_ascii_lowercase();
        let host_low = ev.computer.trim().to_ascii_lowercase();
        let proc_low = ev.process_name.to_ascii_lowercase();
        if target_srv.is_empty()
            || target_srv == "localhost"
            || target_srv == "127.0.0.1"
            || (!host_low.is_empty() && (target_srv == host_low || target_srv.starts_with(&format!("{host_low}."))))
            || target_u.ends_with('$')
            || proc_low.ends_with("\\winlogon.exe")
            || proc_low.ends_with("\\lsass.exe")
            || proc_low.ends_with("\\svchost.exe")
            || proc_low.ends_with("\\services.exe")
            || proc_low.ends_with("\\consent.exe")
        {
            return;
        }
        let target_short = target_srv.split('.').next().unwrap_or(&target_srv);
        let is_dc_or_exch = target_short.starts_with("dc")
            || target_short.starts_with("ad-dc")
            || target_short.starts_with("addc")
            || target_short.ends_with("-dc01")
            || target_short.ends_with("-dc02")
            || target_short.contains("domaincontroller")
            || target_short.contains("exch");
        if target_u.contains("admin") || is_dc_or_exch {
            out.push(make_finding(
                ev,
                "WIN-LATERAL-008",
                LogDomain::WindowsEvent,
                Severity::Medium,
                String::from("4648 (Explicit Cred Pivot)"),
                format!("{} -> {}", ev.target_user, target_srv),
                format!(
                    "Account `{}` used explicit credentials for `{}` to connect to `{target_srv}`.",
                    ev.effective_actor(),
                    ev.target_user
                ),
                format!(
                    "`{}` 계정이 `{}` 자격 증명을 명시적으로 사용해 `{target_srv}` 서버로 접속을 시도했습니다(횡적 이동 피벗 확인 필요).",
                    ev.effective_actor(),
                    ev.target_user
                ),
            ));
        }
    }
}

fn has_encoded_flag(low: &str) -> bool {
    low.contains(" -enc ") || low.contains(" -encodedcommand ")
}

/// A provisioning tool wraps `script.ps1 -Param value` in `-EncodedCommand` to avoid quoting; that
/// conceals nothing because the script itself is logged. A payload with command chaining, a URL,
/// or anything that is not a script launch stays suspicious.
fn encoded_payloads_are_script_paths(cmd: &str) -> bool {
    let low = cmd.to_ascii_lowercase();
    let mut seen = false;
    for flag in [" -encodedcommand ", " -enc "] {
        let mut from = 0;
        while let Some(i) = low[from..].find(flag) {
            let start = from + i + flag.len();
            from = start;
            let token = cmd[start..]
                .split(|c: char| c.is_whitespace() || matches!(c, '<' | '"' | '\''))
                .next()
                .unwrap_or("");
            let Some(bytes) = crate::parsers_multi_os::decode_base64_bytes(token) else {
                return false;
            };
            let text: String = char::decode_utf16(
                bytes.chunks(2).filter_map(|b| <[u8; 2]>::try_from(b).ok().map(u16::from_le_bytes)),
            )
            .map(|c| c.unwrap_or('\u{fffd}'))
            .collect();
            let launch = text.trim().to_ascii_lowercase();
            let (script, args) = launch.split_once(char::is_whitespace).unwrap_or((&launch, ""));
            let bare_path = script.ends_with(".ps1")
                && (script.contains(":/") || script.contains(":\\"))
                && !args.contains(['|', ';', '&', '`'])
                && !args.contains("://")
                && !args.contains("iex");
            if !bare_path {
                return false;
            }
            seen = true;
        }
    }
    seen
}
