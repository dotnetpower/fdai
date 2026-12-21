//! Extended On-Premises Windows Server 110-Pattern Coverage Detector (`win110_coverage`).
//!
//! Closes the remaining 15 high-impact attack pattern families across the 110-pattern
//! Windows / AD / IIS / MSSQL / Evasion / Tunneling / Ransomware-Wiper checklist with
//! strict multi-signal predicates (process + suspicious arguments/paths/status codes) to
//! prevent false positives on normal administrative or developer activity.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::indicator_digest;
use fdai_domain_core::subscription_security_shield::threat_signature_engine::indicator_digest::{
    contains_any_digest, contains_digest,
};

use crate::detectors::active_directory::make_finding;
use crate::detectors::endpoint_techniques::base;
use crate::detectors::ransomware_precursor::contains_ascii_token;
use crate::model::{ForensicFinding, LogDomain, OnPremEvent, Severity};

/// High-precision detector covering extended Windows Server 110 attack patterns.
#[derive(Default)]
pub struct Win110CoverageDetector {
    installer_processes: InstallerProcesses,
}

pub(crate) fn routine_iis_module_registration(ev: &OnPremEvent) -> bool {
    let cmd = ev.command_line.to_ascii_lowercase();
    if !cmd.contains("appcmd") || !cmd.contains("install module") {
        return false;
    }
    let process = ev.process_name.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
    let parent = ev.parent_process.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
    let image = cmd
        .split_whitespace()
        .find_map(|arg| arg.strip_prefix("-image:"))
        .unwrap_or("")
        .trim_matches('"');
    (process == "iissetup.exe" || (process == "appcmd.exe" && parent == "iissetup.exe"))
        && (image.starts_with("c:\\windows\\system32\\inetsrv\\")
            || image.starts_with("%windir%\\system32\\inetsrv\\")
            || image.starts_with("%%windir%%\\system32\\inetsrv\\"))
}

pub(crate) fn is_detection_signature_artifact(ev: &OnPremEvent) -> bool {
    if ev.event_id != Some(11) {
        return false;
    }
    let target = ev.target_object.to_ascii_lowercase();
    (target.contains("\\signatures\\") || target.contains("\\sigma-rules\\"))
        && [".yml", ".yms", ".yaml", ".json", ".md", ".txt"]
            .iter()
            .any(|ext| target.ends_with(ext))
}

fn host_or_unknown(ev: &OnPremEvent) -> String {
    if ev.computer.trim().is_empty() {
        String::from("unknown")
    } else {
        ev.computer.clone()
    }
}

fn event_or_status_label(ev: &OnPremEvent) -> String {
    if let Some(st) = ev.http_status {
        format!("HTTP {st}")
    } else if let Some(eid) = ev.event_id {
        format!("Event {eid}")
    } else if !ev.httperr_reason.is_empty() {
        ev.httperr_reason.clone()
    } else {
        String::from("Match")
    }
}

impl Win110CoverageDetector {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn process(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        self.installer_processes.observe(ev);
        let domain = ev.domain.unwrap_or(LogDomain::GenericOnPrem);
        let low_raw = ev.raw_excerpt.to_ascii_lowercase();
        let low_cmd = ev.command_line.to_ascii_lowercase();
        let low_proc = ev.process_name.to_ascii_lowercase();
        let low_uri = ev.http_uri.to_ascii_lowercase();
        let low_query = ev.http_query.to_ascii_lowercase();
        let text = if !low_cmd.is_empty() {
            format!("{low_proc} {low_cmd} {low_raw}")
        } else {
            format!("{low_proc} {low_raw}")
        };
        let ev_lbl = event_or_status_label(ev);
        let file_operation = ev.is_sysmon_file_operation();

        // 1. Pattern #9: SharePoint & Groupware RCE / Auth-Bypass (HTTP status-tiered to avoid FP)
        if matches!(domain, LogDomain::IisW3c | LogDomain::ExchangeServer) && !low_uri.is_empty() {
            let is_sp_exploit = (low_uri.contains("/_layouts/15/toolpane.aspx")
                && (ev.http_method.eq_ignore_ascii_case("POST") || low_query.contains("displaymode=edit")))
                || (low_uri.contains("/_vti_bin/")
                    && (low_query.contains("cmd=")
                        || low_raw.contains("objectstateformatter")
                        || low_raw.contains("typeconfuse")
                        || low_raw.contains("spcustomaction")
                        || low_raw.contains("exceldataconnect")))
                || (low_uri.contains("/_layouts/")
                    && (low_uri.contains("picker.aspx") || low_uri.contains("uploadex.aspx"))
                    && (low_raw.contains("system.diagnostics.process") || low_query.contains("..")));
            if is_sp_exploit {
                let st = ev.http_status.unwrap_or(0);
                let sev = if (400..500).contains(&st) {
                    Severity::Low
                } else if (300..400).contains(&st) {
                    Severity::Medium
                } else {
                    Severity::Critical
                };
                out.push(make_finding(
                    ev,
                    "WEB-SHAREPOINT-EXPLOIT-001",
                    domain,
                    sev,
                    ev_lbl.clone(),
                    ev.http_uri.clone(),
                    format!("SharePoint/Groupware RCE or auth-bypass attempt targeting `{}` (HTTP {st}).", ev.http_uri),
                    format!("SharePoint/그룹웨어 취약점 악용 시도(`{}`, HTTP {st})가 탐지되었습니다.", ev.http_uri),
                ));
            }
        }

        // 2. Patterns #13-#14: MSSQL CLR Unsafe Assembly & SQL Agent Job OS Execution
        let is_mssql_clr = (text.contains("create assembly")
            && (text.contains("from 0x")
                || text.contains("permission_set = unsafe")
                || text.contains("permission_set=unsafe")
                || text.contains("external_access")))
            || (text.contains("sp_add_jobstep")
                && (text.contains("cmdexec") || text.contains("powershell") || text.contains("activescripting")));
        if is_mssql_clr {
            out.push(make_finding(
                ev,
                "DB-MSSQL-CLR-AGENT-002",
                LogDomain::DatabaseAudit,
                Severity::Critical,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("MSSQL unsafe CLR assembly registration or SQL Server Agent CmdExec/PowerShell job creation detected."),
                String::from("MS-SQL 비안전 CLR 어셈블리 등록 또는 SQL Agent Job(CmdExec/PowerShell)을 통한 OS 명령 실행 시도가 탐지되었습니다."),
            ));
        }

        // 3. Pattern #15: IIS Native / Managed Module Backdoor Installation
        let is_iis_module_backdoor = !routine_iis_module_registration(ev)
            && ((low_cmd.contains("appcmd")
                && (low_cmd.contains("install module") || low_cmd.contains("add module")))
                || low_cmd.contains("install-webglobalmodule")
                || (low_raw.contains("globalmodules")
                    && (low_raw.contains("\\temp\\")
                        || low_raw.contains("\\users\\")
                        || low_raw.contains("\\programdata\\")
                        || low_raw.contains("\\inetpub\\"))));
        if is_iis_module_backdoor {
            out.push(make_finding(
                ev,
                "WEB-IIS-MODULE-BACKDOOR-001",
                LogDomain::IisW3c,
                Severity::Critical,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("IIS global/native module installation via `appcmd` or suspicious non-system path detected (potential IIS backdoor)."),
                String::from("`appcmd`/비표준 경로를 통한 IIS 네이티브·관리 모듈 백도어 등록 시도가 탐지되었습니다."),
            ));
        }

        // Skip process/host/AD rules on pure web access records to avoid noise from arbitrary URL strings
        if matches!(domain, LogDomain::IisW3c | LogDomain::HttpErr) {
            return;
        }

        // 4. Patterns #25-#28: Extended LoLBins (CMSTP, InstallUtil, MSBuild, Forfiles, Pcalua)
        let is_cmstp = text.contains("cmstp") && (text.contains("/ni") || text.contains("/s")) && text.contains(".inf");
        let is_installutil = text.contains("installutil")
            && (text.contains("/logfile=") || text.contains("/u"))
            && (text.contains("\\temp\\") || text.contains("\\users\\") || text.contains("\\programdata\\") || text.contains("http"));
        let is_msbuild_abuse = text.contains("msbuild")
            && (text.contains("\\temp\\") || text.contains("\\users\\public\\") || text.contains("\\programdata\\") || text.contains(".xml") || text.contains(".txt"))
            && !text.contains("\\program files\\microsoft visual studio\\");
        let is_forfiles_proxy = text.contains("forfiles")
            && text.contains("/c")
            && (text.contains("cmd") || text.contains("powershell") || text.contains("mshta") || text.contains("rundll32"));
        let is_pcalua_proxy = text.contains("pcalua") && text.contains(" -a ");
        if is_cmstp || is_installutil || is_msbuild_abuse || is_forfiles_proxy || is_pcalua_proxy {
            out.push(make_finding(
                ev,
                "WIN-LOLBIN-EXTENDED-001",
                LogDomain::WindowsEvent,
                Severity::High,
                ev_lbl.clone(),
                if !ev.command_line.is_empty() { ev.command_line.clone() } else { ev.process_name.clone() },
                String::from("Suspicious signed Windows binary proxy execution (`cmstp`, `installutil`, `msbuild`, `forfiles /c`, or `pcalua -a`) detected."),
                String::from("정상 서명 바이너리(`cmstp`·`installutil`·`msbuild`·`forfiles /c`·`pcalua -a`)를 악용한 우회 코드 실행이 탐지되었습니다."),
            ));
        }

        // 5. Patterns #37-#38: COM Hijacking & Print Monitor DLL Persistence
        let is_com_hijack = text.contains("\\classes\\clsid\\")
            && (text.contains("inprocserver32") || text.contains("localserver32") || text.contains("treatas"))
            && (text.contains("\\users\\") || text.contains("\\appdata\\") || text.contains("\\temp\\") || text.contains("\\programdata\\"))
            && !text.contains("\\appdata\\local\\microsoft\\")
            && !text.contains("\\appdata\\local\\programs\\");
        let is_print_monitor = text.contains("\\control\\print\\monitors\\") && text.contains(".dll");
        if is_com_hijack || is_print_monitor {
            out.push(make_finding(
                ev,
                "WIN-COM-PRINTMON-PERSIST-001",
                LogDomain::WindowsEvent,
                Severity::High,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("COM CLSID InprocServer32/TreatAs hijacking or Print Monitor DLL persistence registry modification detected."),
                String::from("COM 객체 하이재킹(CLSID/InprocServer32) 또는 Print Monitor DLL 등록 기반 지속성 확보 시도가 탐지되었습니다."),
            ));
        }

        // 6. Patterns #41-#43: Potato Family & PrintSpoofer SeImpersonate Privilege Escalation
        let is_potato = contains_any_digest(
            &text,
            &[
                indicator_digest!("juicypotato"),
                indicator_digest!("rottenpotato"),
                indicator_digest!("roguepotato"),
                indicator_digest!("sweetpotato"),
                indicator_digest!("godpotato"),
                indicator_digest!("printspoofer"),
                indicator_digest!("efspotato"),
                indicator_digest!("badpotato"),
            ],
        );
        if is_potato && !is_detection_signature_artifact(ev) {
            out.push(make_finding(
                ev,
                "WIN-POTATO-PRIVESC-001",
                LogDomain::WindowsEvent,
                Severity::Critical,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("SeImpersonatePrivilege token theft / SYSTEM escalation tool (Potato family or PrintSpoofer) detected."),
                String::from("SeImpersonatePrivilege 토큰 탈취(Potato 계열 또는 PrintSpoofer)를 통한 SYSTEM 권한 상승 공격이 탐지되었습니다."),
            ));
        }

        // 7. Patterns #45-#47: AlwaysInstallElevated, UAC Bypass (Fodhelper/Eventvwr/Sdclt), Remote MSI
        let is_uac_msi = text.contains("alwaysinstallelevated")
            || text.contains("ms-settings\\shell\\open\\command")
            || text.contains("mscfile\\shell\\open\\command")
            || (text.contains("fodhelper") && (text.contains("reg add") || text.contains("curver")))
            || (text.contains("msiexec")
                && (text.contains("/q") || text.contains("/quiet"))
                && (text.contains("http://") || text.contains("https://") || text.contains("\\\\")));
        if is_uac_msi {
            out.push(make_finding(
                ev,
                "WIN-PRIVESC-UAC-MSI-001",
                LogDomain::WindowsEvent,
                Severity::High,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("UAC bypass registry hijack (`ms-settings`/`mscfile`), `AlwaysInstallElevated` abuse, or silent remote MSI execution detected."),
                String::from("UAC 우회 레지스트리 변조(Fodhelper/Eventvwr), AlwaysInstallElevated 악용 또는 원격 무음 MSI 실행이 탐지되었습니다."),
            ));
        }

        // 8. Patterns #55 & #58: SYSVOL GPP cPassword & Stored Remote Tool / Browser Credential Theft
        let is_cred_ext = (text.contains("cpassword") && (text.contains("sysvol") || text.contains("groups.xml")))
            || text.contains("confcons.xml")
            || contains_any_digest(
                &text,
                &[
                    indicator_digest!("lazagne"),
                    indicator_digest!("sharpchrome"),
                    indicator_digest!("hackbrowserdata"),
                ],
            )
            || (text.contains("vaultcmd") && text.contains("/listcreds"))
            || (text.contains("winscp.ini") && (text.contains("findstr") || text.contains("select-string") || text.contains("type ")));
        if is_cred_ext {
            out.push(make_finding(
                ev,
                "WIN-CRED-HARVEST-EXT-001",
                LogDomain::WindowsEvent,
                Severity::High,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("SYSVOL GPP `cPassword` decryption or stored browser/mRemoteNG/WinSCP/Vault credential harvesting detected."),
                String::from("SYSVOL 구형 GPO `cPassword` 추출 또는 브라우저·mRemoteNG·WinSCP·자격증명 관리자 저장 비밀번호 탈취 시도가 탐지되었습니다."),
            ));
        }

        // 9. Patterns #59-#60: BYOVD (Vulnerable Kernel Driver) & RunAsPPL Bypass
        let is_byovd = !file_operation
            && (contains_any_digest(
                &text,
                &[
                    indicator_digest!("rtcore64.sys"),
                    indicator_digest!("dbutil_2_3.sys"),
                    indicator_digest!("zam64.sys"),
                    indicator_digest!("zamguard64.sys"),
                    indicator_digest!("truesight.sys"),
                    indicator_digest!("mimidrv.sys"),
                    indicator_digest!("gdrv.sys"),
                    indicator_digest!("iqvw64e.sys"),
                    indicator_digest!("edrsilencer"),
                    indicator_digest!("ppldump"),
                    indicator_digest!("pplblade"),
                ],
            ) || (text.contains("runasppl")
                && (text.contains(" 0") || text.contains("=0") || text.contains("delete"))));
        if is_byovd {
            out.push(make_finding(
                ev,
                "WIN-BYOVD-PPL-BYPASS-001",
                LogDomain::WindowsEvent,
                Severity::Critical,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("Known Bring-Your-Own-Vulnerable-Driver (BYOVD) EDR killer or LSASS RunAsPPL protection bypass detected."),
                String::from("취약 커널 드라이버(BYOVD) 기반 EDR 강제 종료 또는 LSASS 보호(RunAsPPL) 우회 시도가 탐지되었습니다."),
            ));
        }

        // 10. Patterns #65 & #72: EventLog Thread Suspension & Timestomping
        let is_benign_timestomp_proc = routine_timestamp_writer(&low_proc) || routine_notepad_localization(ev);
        let is_logkill_timestomp = contains_any_digest(
            &text,
            &[
                indicator_digest!("phant0m"),
                indicator_digest!("invoke-phantom"),
            ],
        )
            || (ev.event_id == Some(2)
                && ev.channel.to_ascii_lowercase().contains("sysmon")
                && !is_benign_timestomp_proc
                && !self.installer_processes.is_routine_timestamp(ev))
            || text.contains("timestomp")
            || (assigns_file_timestamp(&text)
                && (text.contains("get-date") || text.contains("[datetime]")));
        if is_logkill_timestomp {
            out.push(make_finding(
                ev,
                "WIN-EVASION-LOGKILL-TIMESTOMP-001",
                LogDomain::WindowsEvent,
                Severity::High,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("Windows EventLog service thread suspension (`Phant0m`) or file timestamp manipulation (Timestomping) detected."),
                String::from("EventLog 스레드 정지(로그 기록 중단) 또는 파일 타임스탬프 변조(Timestomping) 안티포렌식 기법이 탐지되었습니다."),
            ));
        }

        // 11. Patterns #82-#83: Skeleton Key DC Injection & Silver Ticket Abuse
        let is_skeleton_silver = contains_digest(&text, &indicator_digest!("misc::skeleton"))
            || (text.contains("skeleton")
                && (text.contains("lsass")
                    || contains_digest(&text, &indicator_digest!("mimikatz"))))
            || (contains_digest(&text, &indicator_digest!("kerberos::golden"))
                && text.contains("/service:"));
        if is_skeleton_silver {
            out.push(make_finding(
                ev,
                "AD-SILVER-SKELETON-001",
                LogDomain::ActiveDirectory,
                Severity::Critical,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("Active Directory Skeleton Key LSASS memory backdoor or Silver Ticket forging indicator detected."),
                String::from("Active Directory Skeleton Key 메모리 백도어 주입 또는 Silver Ticket 위조 흔적이 탐지되었습니다."),
            ));
        }

        // 12. Pattern #87: DCOM Lateral Movement Extended (ShellWindows / ShellBrowserWindow)
        let is_dcom_ext = !matches!(ev.event_id, Some(10010))
            && (text.contains("shellwindows")
                || text.contains("shellbrowserwindow")
                || text.contains("9ba05972-f6a8-11cf-a442-00a0c90a8f39")
                || text.contains("c08afd90-f2a1-11d1-8455-00a0c91f3880")
                || (text.contains("excel.application") && text.contains("registerxll")));
        if is_dcom_ext {
            out.push(make_finding(
                ev,
                "WIN-DCOM-LATERAL-EXT-001",
                LogDomain::WindowsEvent,
                Severity::High,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("DCOM lateral execution object (`ShellWindows`, `ShellBrowserWindow`, or `Excel.Application` XLL) detected."),
                String::from("DCOM 원격 실행 객체(ShellWindows / ShellBrowserWindow / Excel XLL)를 이용한 측면 이동이 탐지되었습니다."),
            ));
        }

        // 13. Patterns #91-#92: LLMNR / NBT-NS Poisoning (Responder) & IPv6 DNS Takeover (mitm6)
        let is_poison = contains_any_digest(
            &text,
            &[
                indicator_digest!("responder.py"),
                indicator_digest!("invoke-inveigh"),
                indicator_digest!("inveigh.exe"),
                indicator_digest!("mitm6"),
                indicator_digest!("ntlmrelayx"),
            ],
        );
        if is_poison {
            out.push(make_finding(
                ev,
                "NET-POISON-RESPONDER-MITM6-001",
                LogDomain::EdgeNetworkVpn,
                Severity::Critical,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("Internal network credential poisoning tool (`Responder`, `Inveigh`, `mitm6`, or `ntlmrelayx`) detected."),
                String::from("내부망 LLMNR/NBT-NS 스푸핑(Responder/Inveigh), IPv6 DNS 탈취(mitm6) 또는 NTLM Relay 도구가 탐지되었습니다."),
            ));
        }

        // 14. Patterns #98-#100 & #107: Reverse Proxy Tunneling & Bulk Cloud Exfiltration
        // Strictly scope to execution / network / proxy / DNS / PowerShell / Sysmon events AND enforce
        // ASCII word boundaries so substrings like `htran` or `frpc` inside random Security XML never FP.
        let is_exec_or_net_ctx = matches!(
            ev.event_id,
            Some(1 | 3 | 22 | 4103 | 4104 | 4688 | 4697 | 4698 | 7045)
        ) || !low_cmd.is_empty()
            || !low_proc.is_empty()
            || !low_uri.is_empty()
            || matches!(
                domain,
                LogDomain::EdgeNetworkVpn
                    | LogDomain::LinuxSystem
                    | LogDomain::IisW3c
                    | LogDomain::ExchangeServer
            );
        let tunnel_hay = if !low_cmd.is_empty() {
            format!("{low_proc} {low_cmd}")
        } else if !low_uri.is_empty() {
            format!("{low_uri} {low_query}")
        } else if !low_proc.is_empty() {
            format!("{low_proc} {low_raw}")
        } else {
            low_raw.clone()
        };
        let is_tunnel_exfil = !file_operation && is_exec_or_net_ctx
            && ((contains_ascii_token(&tunnel_hay, "chisel")
                && (contains_ascii_token(&tunnel_hay, "client")
                    || tunnel_hay.contains(" r:")
                    || contains_ascii_token(&tunnel_hay, "server")))
                || contains_ascii_token(&tunnel_hay, "frpc")
                || contains_ascii_token(&tunnel_hay, "frps")
                || contains_ascii_token(&tunnel_hay, "htran")
                || contains_ascii_token(&tunnel_hay, "ligolo")
                || tunnel_hay.contains("trycloudflare.com")
                || (contains_ascii_token(&tunnel_hay, "rclone")
                    && (contains_ascii_token(&tunnel_hay, "copy")
                        || contains_ascii_token(&tunnel_hay, "sync")
                        || contains_ascii_token(&tunnel_hay, "mega")
                        || tunnel_hay.contains("s3:")))
                || contains_ascii_token(&tunnel_hay, "megasync")
                || contains_ascii_token(&tunnel_hay, "megacmd")
                || (contains_ascii_token(&tunnel_hay, "ssh")
                    && (tunnel_hay.contains(" -r ") || tunnel_hay.contains(" -l "))
                    && tunnel_hay.contains("3389")));
        if is_tunnel_exfil {
            out.push(make_finding(
                ev,
                "NET-TUNNEL-EXFIL-EXT-001",
                LogDomain::EdgeNetworkVpn,
                Severity::Critical,
                ev_lbl.clone(),
                host_or_unknown(ev),
                String::from("Covert reverse tunneling (`chisel`, `frpc`, `htran`, `ligolo`, `trycloudflare.com`, SSH-RDP forwarding) or bulk exfiltration (`rclone`/`megasync`) detected."),
                String::from("내부망 우회 터널링(`chisel`·`frpc`·`htran`·`ligolo`·`trycloudflare.com`·SSH RDP 포워딩) 또는 대량 외부 유출(`rclone`·`MegaSync`) 도구가 탐지되었습니다."),
            ));
        }

        // File and registry names may contain indicators without any matching process activity.
        let process_creation = match ev.event_id {
            Some(1) => ev.is_sysmon(),
            Some(4688) => {
                ev.provider
                    .eq_ignore_ascii_case("Microsoft-Windows-Security-Auditing")
                    || (ev.provider.is_empty() && ev.channel.eq_ignore_ascii_case("Security"))
            }
            _ => false,
        };
        let named_process = process_creation
            && contains_any_digest(
                base(&low_proc),
                &[
                    indicator_digest!("lockbit"),
                    indicator_digest!("blackcat"),
                    indicator_digest!("akira_ransom"),
                    indicator_digest!("weaxor"),
                    indicator_digest!("caddywiper"),
                    indicator_digest!("hermeticwiper"),
                    indicator_digest!("whispergate"),
                ],
            );
        let powershell_text = if ev.provider.eq_ignore_ascii_case("Microsoft-Windows-PowerShell")
            || ev.provider.eq_ignore_ascii_case("PowerShellCore")
            || ev.channel.eq_ignore_ascii_case("Microsoft-Windows-PowerShell/Operational")
            || ev.channel.eq_ignore_ascii_case("PowerShellCore/Operational")
        {
            match ev.event_id {
                Some(4103) => ev.field_ci("Payload"),
                Some(4104) => ev.field_ci("ScriptBlockText"),
                _ => None,
            }
        } else {
            None
        };
        let contains_disk_indicators = |command: &str| {
            command.contains("\\\\.\\physicaldrive0")
                || (command.contains("diskpart") && command.contains("clean all"))
                || (command.contains("sdelete") && command.contains(" -p "))
        };
        if named_process
            || (process_creation && contains_disk_indicators(&low_cmd))
            || powershell_text
                .is_some_and(|script| contains_disk_indicators(&script.to_ascii_lowercase()))
        {
            out.push(make_finding(
                ev,
                "WIN-RANSOM-WIPER-MBR-001",
                LogDomain::WindowsEvent,
                Severity::High,
                ev_lbl,
                host_or_unknown(ev),
                String::from("Process or script telemetry contains a ransomware, wiper, or disk-operation indicator. File encryption and disk writes are not verified."),
                String::from("프로세스 또는 스크립트 기록에 랜섬웨어, 와이퍼 또는 디스크 작업 단서가 있습니다. 파일 암호화나 디스크 쓰기는 확인되지 않았습니다."),
            ));
        }
    }
}

#[derive(Default)]
pub(crate) struct InstallerProcesses {
    known: std::collections::BTreeSet<String>,
}

impl InstallerProcesses {
    fn key(ev: &OnPremEvent) -> Option<String> {
        let guid = ev.field_ci("ProcessGuid").unwrap_or("").trim();
        if !guid.is_empty() && guid != "-" {
            return Some(guid.to_ascii_lowercase());
        }
        let pid = ev.field_ci("ProcessId").unwrap_or("").trim();
        if pid.is_empty() || pid == "0" || pid == "-" || ev.process_name.is_empty() {
            return None;
        }
        Some(format!(
            "{}|{}|{}",
            ev.computer.to_ascii_lowercase(),
            pid,
            ev.process_name.to_ascii_lowercase()
        ))
    }

    pub(crate) fn observe(&mut self, ev: &OnPremEvent) {
        if ev.event_id != Some(1) || !ev.channel.to_ascii_lowercase().contains("sysmon") {
            return;
        }
        let description = ev
            .field_ci("Description")
            .unwrap_or("")
            .to_ascii_lowercase();
        let product = ev.field_ci("Product").unwrap_or("").to_ascii_lowercase();
        let parent = ev
            .parent_process
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let metadata_installer = ["installer", "setup", "updater"]
            .iter()
            .any(|v| description.contains(v) || product.contains(v));
        let original = ev
            .field_ci("OriginalFileName")
            .unwrap_or("")
            .to_ascii_lowercase();
        if metadata_installer
            || parent == "ninite.exe"
            || (original == "7zs.sfx.exe" && parent.contains("install"))
        {
            if let Some(key) = Self::key(ev) {
                if self.known.len() < 4096 {
                    self.known.insert(key);
                }
            }
        }
    }

    pub(crate) fn is_routine_timestamp(&self, ev: &OnPremEvent) -> bool {
        if ev.event_id != Some(2) || !Self::key(ev).is_some_and(|key| self.known.contains(&key)) {
            return false;
        }
        let target = ev.target_object.to_ascii_lowercase();
        target.starts_with("c:\\program files\\")
            || target.starts_with("c:\\program files (x86)\\")
            || (target.contains("\\appdata\\local\\temp\\") && target.ends_with(".tmp"))
    }
}

/// True when a process that changes file creation times (Sysmon 2) is routine: installers,
/// browsers, and servicing components set creation times while extracting or updating files.
/// Script hosts and shells stay reportable even from trusted directories.
pub(crate) fn routine_notepad_localization(ev: &OnPremEvent) -> bool {
    if ev.event_id != Some(2) { return false; }
    let process = ev.process_name.to_ascii_lowercase().replace('/', "\\");
    let target = ev.target_object.to_ascii_lowercase().replace('/', "\\");
    if !process.contains("\\appdata\\local\\temp\\") || process.rsplit('\\').next() != Some("target.exe") {
        return false;
    }
    let Some((_, tail)) = target.split_once("\\appdata\\local\\temp\\") else { return false; };
    let Some((temp, rest)) = tail.split_once('\\') else { return false; };
    let Some((folder, file)) = rest.split_once('\\') else { return false; };
    temp.starts_with("ns") && temp.ends_with(".tmp") && folder == "npplocalization"
        && file.ends_with(".xml") && !file.contains('\\') && file.len() > 4
}

pub(crate) fn routine_timestamp_writer(low_proc: &str) -> bool {
    const SCRIPT_HOSTS: [&str; 8] = [
        "powershell.exe",
        "pwsh.exe",
        "cmd.exe",
        "wscript.exe",
        "cscript.exe",
        "mshta.exe",
        "rundll32.exe",
        "regsvr32.exe",
    ];
    const NAMED: [&str; 9] = [
        "msiexec.exe",
        "tiworker.exe",
        "trustedinstaller.exe",
        "robocopy.exe",
        "git.exe",
        "cargo.exe",
        "7z.exe",
        "explorer.exe",
        "onedrive.exe",
    ];
    let proc = low_proc.replace('/', "\\");
    let base = proc.rsplit('\\').next().unwrap_or("");
    if SCRIPT_HOSTS.contains(&base) {
        return false;
    }
    if NAMED.contains(&base) || matches!(base, "chrome.exe" | "msedge.exe" | "firefox.exe") {
        return true;
    }
    let trusted_dir = proc.starts_with("c:\\windows\\")
        || proc.starts_with("c:\\program files\\")
        || proc.starts_with("c:\\program files (x86)\\")
        || proc.contains("\\appdata\\local\\programs\\");
    let installer_name = ["setup", "install", "update", "unins", "stub"]
        .iter()
        .any(|marker| base.contains(marker))
        || (base.chars().any(|c| c.is_ascii_digit())
            && ["win32", "win64", "x64", "x86"].iter().any(|marker| base.contains(marker)));
    trusted_dir || installer_name
}

/// True when a script assigns (rather than merely reads) a file timestamp property.
fn assigns_file_timestamp(text: &str) -> bool {
    [".creationtime", ".lastwritetime", ".lastaccesstime"]
        .iter()
        .any(|prop| {
            text.match_indices(prop).any(|(at, _)| {
                let rest = text[at + prop.len()..].trim_start();
                rest.starts_with('=') && !rest.starts_with("==")
            })
        })
}
