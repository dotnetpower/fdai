//! Pre-Ransomware Kill-Chain Early-Warning Detectors & Shared Access/Token Precision Guards.
//!
//! Covers high-signal pre-encryption stages observed in enterprise AD ransomware intrusions
//! (LockBit, BlackCat/ALPHV, Akira, Play, Medusa, RansomHub, Qilin):
//! 1. `RANSOM-PRE-DEFENDER-TAMPER-001` — Defender/EDR tampering, exclusion additions, BYOVD driver load
//! 2. `RANSOM-PRE-BACKUP-STOP-002` — Critical backup/DB/security service stop or disable (`7036`/`7040`/CLI)
//! 3. `RANSOM-PRE-RMM-ABUSE-003` — Unauthorized RMM tool install/execution (`AnyDesk`, `ScreenConnect`, `RustDesk`, etc.)
//! 4. `RANSOM-PRE-SAFEBOOT-004` — Recovery sabotage & SafeBoot prep (`bcdedit`, `wbadmin`, `vssadmin`, `Win32_ShadowCopy`)
//! 5. `RANSOM-PRE-SYSVOL-STAGE-005` — Write-verified executable/script staging into `SYSVOL`/`NETLOGON`/`ADMIN$`/`C$`
//! 6. `RANSOM-PRE-TRIAGE-ARTIFACT-006` — Round-2 live read-only PowerShell triage snapshot (`fdai.triage.v1`) findings
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::detectors::active_directory::make_finding;
use crate::model::{ForensicFinding, LogDomain, OnPremEvent, Severity};

/// Windows File/Directory/Share AccessMask bits that mutate content, delete files, or alter ACLs:
/// - `0x0000_0002` WriteData / AddFile
/// - `0x0000_0004` AppendData / AddSubdirectory
/// - `0x0000_0010` WriteEA
/// - `0x0000_0100` WriteAttributes
/// - `0x0001_0000` DELETE
/// - `0x0004_0000` WRITE_DAC
/// - `0x0008_0000` WRITE_OWNER
/// - `0x1000_0000` GENERIC_ALL
/// - `0x4000_0000` GENERIC_WRITE
///
/// Explicitly does NOT match read-only masks such as `0x1` (`ReadData`), `0x80` (`ReadAttributes`),
/// `0x20000` (`READ_CONTROL`), `0x20080` (`READ_CONTROL | ReadAttributes`), or `0x120089` (ReadAndExecute).
const WRITE_MODIFY_ACCESS_MASK: u32 = 0x500D_0116;

/// Event 5007 records every Defender configuration read or change, including engine ring updates
/// and defaults being materialized at first boot. Only a change that adds an exclusion, turns a
/// protection off, or lowers Tamper Protection is a weakening.
fn defender_configuration_weakened(ev: &OnPremEvent, low_raw: &str) -> bool {
    let (Some(old), Some(new)) = (ev.field_ci("Old Value"), ev.field_ci("New Value")) else {
        return low_raw.contains("\\exclusions\\")
            || low_raw.contains("disablerealtimemonitoring")
            || low_raw.contains("disablebehaviormonitoring")
            || low_raw.contains("disableioavprotection")
            || low_raw.contains("disablescriptscanning");
    };
    let (old, new) = (old.to_ascii_lowercase(), new.to_ascii_lowercase());
    let value_of = |s: &str| s.rsplit('=').next().unwrap_or("").trim().to_string();
    let (old_value, new_value) = (value_of(&old), value_of(&new));
    if new.contains("\\exclusions\\") {
        return old_value != new_value;
    }
    let disables = [
        "\\disablerealtimemonitoring",
        "\\disablebehaviormonitoring",
        "\\disableioavprotection",
        "\\disablescriptscanning",
        "\\disableantispyware",
        "\\disableantivirus",
        "\\disableonaccessprotection",
    ];
    if disables.iter().any(|d| new.contains(d)) {
        return new_value == "0x1" && old_value != "0x1";
    }
    if new.contains("\\tamperprotection") {
        return new_value == "0x0" && !old_value.is_empty() && old_value != "0x0";
    }
    false
}

/// Parse a Windows hex (`0x...`) or decimal `AccessMask` string into `u32`.
#[must_use]
pub fn parse_access_mask(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "-" {
        return None;
    }
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u32::from_str_radix(hex.trim(), 16).ok()
    } else {
        trimmed.parse::<u32>().ok()
    }
}

/// Strictly verify whether a Windows Security `Event 5145`/`4663`/`4656` carries write, append,
/// delete, or ACL-modification rights via `AccessMask` bitmask or `AccessList` tokens.
/// Never matches arbitrary substrings in raw XML (eliminates `0x2` hitting `0x20080` or `HandleId`).
#[must_use]
pub fn has_write_or_modify_access(ev: &OnPremEvent) -> bool {
    if let Some(mask_raw) = ev.field_ci("AccessMask") {
        if let Some(mask) = parse_access_mask(mask_raw) {
            return (mask & WRITE_MODIFY_ACCESS_MASK) != 0;
        }
    }
    if let Some(access_list) = ev.field_ci("AccessList") {
        let low = access_list.to_ascii_lowercase();
        if low.contains("%%4417")
            || low.contains("%%4418")
            || low.contains("%%4420")
            || low.contains("%%4424")
            || low.contains("%%1537")
            || low.contains("%%1539")
            || low.contains("%%1540")
            || contains_ascii_token(&low, "writedata")
            || contains_ascii_token(&low, "appenddata")
            || contains_ascii_token(&low, "write_dac")
            || contains_ascii_token(&low, "write_owner")
            || contains_ascii_token(&low, "delete")
            || low.contains("write data")
            || low.contains("append data")
        {
            return true;
        }
        return false;
    }
    false
}

/// Case-sensitive (caller lowercases) ASCII word-boundary substring check.
/// Ensures `htran`, `frpc`, `rclone`, `anydesk`, etc. match standalone tokens rather than
/// accidental substrings inside unrelated identifiers, GUIDs, or base64 blobs.
#[must_use]
/// The vulnerable drivers are also shipped by their vendors: an installer launches a helper named
/// after its driver, and the driver loads from the system driver store or the product directory.
/// Abuse installs the same file from a user-writable path or service command, so a launcher
/// named after the driver, or one under a protected directory, is not an indicator.
fn vendor_driver_context(process: &str, text: &str, driver: &str) -> bool {
    let image = process.rsplit('\\').next().unwrap_or("");
    let launcher = image.strip_suffix(".exe").is_some_and(|stem| stem == driver);
    let protected = text.contains("\\windows\\system32\\drivers\\")
        || text.contains("\\program files");
    let service_install = ["sc create", "sc.exe create", "new-service", "binpath", "type= kernel"]
        .iter()
        .any(|v| text.contains(v));
    (launcher || protected) && !service_install
}

pub fn contains_ascii_token(haystack: &str, token: &str) -> bool {
    if token.is_empty() || haystack.len() < token.len() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let tlen = token.len();
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(token) {
        let pos = start + rel;
        let left_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
        let right_pos = pos + tlen;
        let right_ok = right_pos >= bytes.len() || !bytes[right_pos].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = pos + 1;
        if start >= haystack.len() {
            break;
        }
    }
    false
}

/// Evaluate pre-ransomware kill-chain precursors and Round-2 live triage snapshots.
pub fn evaluate_pre_ransomware_and_triage(
    ev: &OnPremEvent,
    domain: LogDomain,
    low_cmd: &str,
    low_raw: &str,
    low_proc: &str,
    low_target: &str,
    out: &mut Vec<ForensicFinding>,
) {
    // -------------------------------------------------------------------------
    // 0. Round-2 Live PowerShell Triage Snapshot (`fdai.triage.v1` JSONL)
    // -------------------------------------------------------------------------
    if ev.channel.eq_ignore_ascii_case("fdai-triage") {
        let sev = match ev
            .field_ci("severity")
            .unwrap_or("high")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "critical" => Severity::Critical,
            "high" => Severity::High,
            "medium" => Severity::Medium,
            "low" => Severity::Low,
            _ => return,
        };
        let check_id = ev.field_ci("check_id").unwrap_or("TRIAGE-LIVE");
        let title_en = ev
            .field_ci("title_en")
            .unwrap_or("Live Host Forensic Triage Indicator");
        let title_ko = ev
            .field_ci("title_ko")
            .unwrap_or("현장 라이브 트리아지 침해 징후");
        let detail = ev
            .field_ci("detail")
            .unwrap_or(&ev.raw_excerpt);
        out.push(make_finding(
            ev,
            "RANSOM-PRE-TRIAGE-ARTIFACT-006",
            LogDomain::WindowsEvent,
            sev,
            format!("Live Triage ({check_id})"),
            if !ev.target_object.is_empty() {
                ev.target_object.clone()
            } else {
                check_id.to_string()
            },
            format!("[Live Triage {check_id}] {title_en}: {detail}"),
            format!("[현장 라이브 트리아지 {check_id}] {title_ko}: {detail}"),
        ));
        return;
    }

    let eid = ev.event_id;
    let ch_low = ev.channel.to_ascii_lowercase();
    let prov_low = ev.provider.to_ascii_lowercase();
    let actor = ev.effective_actor();
    let exec_text = if !low_cmd.is_empty() {
        format!("{low_proc} {low_cmd}")
    } else {
        low_proc.to_string()
    };
    let is_sysmon = ev.is_sysmon();
    let is_exec_ctx = if is_sysmon {
        eid == Some(1)
    } else {
        matches!(eid, Some(1 | 4103 | 4104 | 4688 | 4697 | 4698 | 7045))
            || !low_cmd.is_empty()
            || !low_proc.is_empty()
    };

    // -------------------------------------------------------------------------
    // 1. RANSOM-PRE-DEFENDER-TAMPER-001: Defender / EDR Tampering & BYOVD
    // -------------------------------------------------------------------------
    let is_defender_ch = ch_low.contains("defender") || prov_low.contains("defender");
    if is_defender_ch {
        let is_tamper_eid = match eid {
            Some(5001 | 5010 | 5012) => true,
            Some(5007) => defender_configuration_weakened(ev, low_raw),
            Some(1116 | 1117) => true,
            _ => false,
        };
        if is_tamper_eid {
            let (sev, lbl) = match eid {
                Some(5001 | 5010 | 5012) => (
                    Severity::Critical,
                    format!("Defender Protection Disabled (Event {:?})", eid),
                ),
                Some(5007) => (
                    Severity::High,
                    String::from("Defender Exclusion / Policy Tamper (Event 5007)"),
                ),
                _ => (
                    Severity::High,
                    format!("Defender Malware/HackTool Alert (Event {:?})", eid),
                ),
            };
            out.push(make_finding(
                ev,
                "RANSOM-PRE-DEFENDER-TAMPER-001",
                LogDomain::WindowsEvent,
                sev,
                lbl,
                ev.computer.clone(),
                format!(
                    "Windows Defender operational alert/tamper (Event {:?}) on `{}` — attackers routinely disable AV or add exclusions immediately prior to ransomware deployment.",
                    eid, ev.computer
                ),
                format!(
                    "`{}`에서 Windows Defender 실시간 보호 비활성화·예외 경로 추가 또는 악성 도구 탐지(Event {:?})가 발생했습니다. 랜섬웨어 실행 직전의 대표적 방어 무력화 전조입니다.",
                    ev.computer, eid
                ),
            ));
        }
    } else if is_exec_ctx || (is_sysmon && eid == Some(6)) {
        let ps_or_cmd = if is_sysmon {
            if eid == Some(6) {
                ev.field_ci("ImageLoaded").unwrap_or(low_target).to_ascii_lowercase()
            } else {
                exec_text.clone()
            }
        } else {
            format!("{exec_text} {low_raw}")
        };
        let is_mp_tamper = (ps_or_cmd.contains("add-mppreference")
            && (ps_or_cmd.contains("exclusionpath")
                || ps_or_cmd.contains("exclusionprocess")
                || ps_or_cmd.contains("exclusionextension")))
            || (ps_or_cmd.contains("set-mppreference")
                && (ps_or_cmd.contains("disablerealtimemonitoring")
                    || ps_or_cmd.contains("disablebehaviormonitoring")
                    || ps_or_cmd.contains("disableioavprotection")
                    || ps_or_cmd.contains("disablescriptscanning")));
        let byovd_driver = [
            "rtcore64",
            "dbutil_2_3",
            "procexp152",
            "truesight",
            "zamguard",
            "aswarpot",
            "bdapiutil",
            "iqvw64e",
            "gmer64",
        ]
        .iter()
        .copied()
        .find(|drv| contains_ascii_token(&ps_or_cmd, drv) && !vendor_driver_context(low_proc, &ps_or_cmd, drv));
        if is_mp_tamper || byovd_driver.is_some() {
            let detail_tag = byovd_driver.unwrap_or("MpPreference-Tamper");
            out.push(make_finding(
                ev,
                "RANSOM-PRE-DEFENDER-TAMPER-001",
                LogDomain::WindowsEvent,
                Severity::Critical,
                format!("EDR / Defender Tampering ({detail_tag})"),
                if !ev.target_object.is_empty() {
                    ev.target_object.clone()
                } else {
                    detail_tag.to_string()
                },
                format!(
                    "Defense impairment / BYOVD driver indicator (`{detail_tag}`) executed by `{actor}` on `{}` — high-confidence pre-ransomware EDR evasion.",
                    ev.computer
                ),
                format!(
                    "`{}`에서 계정 `{actor}`의 보안 기능 무력화/BYOVD 드라이버 악용(`{detail_tag}`)이 탐지되었습니다. 랜섬웨어 실행 전 백신·EDR 종료 단계 징후입니다.",
                    ev.computer
                ),
            ));
        }
    }

    // -------------------------------------------------------------------------
    // 2. RANSOM-PRE-BACKUP-STOP-002: Critical Backup / DB / Security Service Stop
    // -------------------------------------------------------------------------
    let critical_svc_tokens = [
        "veeam",
        "backupexec",
        "acronis",
        "commvault",
        "shadowprotect",
        "wbengine",
        "sqlserveragent",
        "mssql",
        "msexchange",
        "windefend",
        "csfalconservice",
        "sentinelagent",
        "sophos",
        "mpssvc",
        "vss",
    ];
    let is_svc_stop_event = match eid {
        Some(7036) => {
            let new_state = ev
                .field_ci("param2")
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_else(|| low_raw.to_string());
            new_state.contains("stopped") || new_state.contains("중지됨")
        }
        Some(7040) => {
            // Event 7040: param2 = OLD start type, param3 = NEW start type.
            // Only trigger when the NEW start type is `disabled` (never when re-enabling disabled -> auto start!).
            if let Some(new_start) = ev.field_ci("param3") {
                let ns = new_start.trim().to_ascii_lowercase();
                ns.contains("disabled") || ns.contains("사용 안 함")
            } else {
                low_raw.contains("disabled") && !low_raw.contains("auto start")
            }
        }
        _ => false,
    };
    let is_svc_stop_cli = is_exec_ctx
        && (low_cmd.contains("net stop")
            || low_cmd.contains("sc stop")
            || (low_cmd.contains("sc config") && low_cmd.contains("disabled"))
            || (low_cmd.contains("taskkill") && low_cmd.contains("/f"))
            || low_cmd.contains("stop-service")
            || low_cmd.contains("set-service"));
    if is_svc_stop_event || is_svc_stop_cli {
        let hay = if is_svc_stop_cli {
            low_cmd
        } else {
            low_raw
        };
        if let Some(svc) = critical_svc_tokens
            .iter()
            .copied()
            .find(|s| contains_ascii_token(hay, s))
        {
            let sev = if is_svc_stop_cli || eid == Some(7040) {
                Severity::Critical
            } else {
                Severity::High
            };
            out.push(make_finding(
                ev,
                "RANSOM-PRE-BACKUP-STOP-002",
                LogDomain::WindowsEvent,
                sev,
                format!("Backup / DB / Security Service Stopped ({svc})"),
                svc.to_string(),
                format!(
                    "Critical backup, database, or security service (`{svc}`) was stopped/disabled on `{}` — ransomware operators stop backup/DB services to unlock files and prevent recovery.",
                    ev.computer
                ),
                format!(
                    "`{}`에서 백업·데이터베이스·보안 핵심 서비스(`{svc}`) 중지 또는 비활성화가 탐지되었습니다. 랜섬웨어가 암호화 대상 파일 잠금을 해제하고 백업을 차단하기 위해 수행하는 대표 전조입니다.",
                    ev.computer
                ),
            ));
        }
    }

    // -------------------------------------------------------------------------
    // 3. RANSOM-PRE-RMM-ABUSE-003: Unauthorized RMM Tool Persistence / Execution
    // -------------------------------------------------------------------------
    if is_exec_ctx
        && matches!(
            eid,
            Some(1 | 11 | 4104 | 4688 | 4697 | 4698 | 7045) | None
        )
    {
        let rmm_hay = format!("{exec_text} {low_target}");
        let rmm_tools = [
            "anydesk",
            "rustdesk",
            "screenconnect",
            "splashtop",
            "ateraagent",
            "meshagent",
            "tacticalrmm",
            "pulseway",
            "syncro",
            "teamviewer_service",
            "ngrok",
            "cloudflared",
        ];
        if let Some(rmm) = rmm_tools
            .iter()
            .copied()
            .find(|t| contains_ascii_token(&rmm_hay, t))
        {
            let sev = if matches!(eid, Some(4697 | 7045 | 4698)) {
                Severity::High
            } else {
                Severity::Medium
            };
            out.push(make_finding(
                ev,
                "RANSOM-PRE-RMM-ABUSE-003",
                LogDomain::WindowsEvent,
                sev,
                format!("RMM Remote Access Tool Activity ({rmm})"),
                rmm.to_string(),
                format!(
                    "Remote Monitoring & Management (RMM) tool `{rmm}` executed or installed on `{}` by `{actor}` — widely abused by ransomware groups for persistent C2 & lateral control.",
                    ev.computer
                ),
                format!(
                    "`{}`에서 원격 제어(RMM) 도구 `{rmm}` 설치/실행이 탐지되었습니다(계정 `{actor}`). 최근 랜섬웨어 조직이 EDR을 우회해 영구 원격 제어 통로로 악용하는 핵심 수단으로, 정식 인가 여부를 즉시 확인하세요.",
                    ev.computer
                ),
            ));
        }
    }

    // -------------------------------------------------------------------------
    // 4. RANSOM-PRE-SAFEBOOT-004: SafeBoot Prep & Recovery / Backup Sabotage
    // -------------------------------------------------------------------------
    if is_exec_ctx {
        let sab_hay = if !low_cmd.is_empty() {
            low_cmd
        } else {
            low_raw
        };
        let is_safeboot = contains_ascii_token(sab_hay, "bcdedit")
            && (sab_hay.contains("safeboot")
                || (sab_hay.contains("recoveryenabled") && sab_hay.contains("no"))
                || sab_hay.contains("ignoreallfailures"));
        let is_wbadmin_del = contains_ascii_token(sab_hay, "wbadmin")
            && sab_hay.contains("delete")
            && (sab_hay.contains("catalog")
                || sab_hay.contains("systemstatebackup")
                || sab_hay.contains("backup"));
        let is_vss_sabotage = (contains_ascii_token(sab_hay, "vssadmin")
            && (sab_hay.contains("delete shadows") || sab_hay.contains("resize shadowstorage")))
            || (contains_ascii_token(sab_hay, "wmic")
                && sab_hay.contains("shadowcopy")
                && sab_hay.contains("delete"))
            || (sab_hay.contains("win32_shadowcopy") && sab_hay.contains("delete"));
        if is_safeboot || is_wbadmin_del || is_vss_sabotage {
            let tag = if is_safeboot {
                "bcdedit SafeBoot/RecoveryDisable"
            } else if is_wbadmin_del {
                "wbadmin Backup Deletion"
            } else {
                "ShadowCopy Destruction"
            };
            out.push(make_finding(
                ev,
                "RANSOM-PRE-SAFEBOOT-004",
                LogDomain::WindowsEvent,
                Severity::Critical,
                format!("Pre-Ransomware Recovery Sabotage ({tag})"),
                tag.to_string(),
                format!(
                    "Destructive recovery-sabotage / Safe Mode prep command (`{tag}`) executed on `{}` by `{actor}` — immediate precursor to ransomware encryption.",
                    ev.computer
                ),
                format!(
                    "`{}`에서 복구 기능 무력화·안전모드 부팅 준비 또는 섀도 복사본 삭제(`{tag}`) 명령이 실행되었습니다(계정 `{actor}`). 랜섬웨어 암호화 직전 최상위 위험 신호입니다.",
                    ev.computer
                ),
            ));
        }
    }

    // -------------------------------------------------------------------------
    // 5. RANSOM-PRE-SYSVOL-STAGE-005: Write-Verified Payload Drop to SYSVOL/ADMIN$/C$
    // -------------------------------------------------------------------------
    if eid == Some(5145) && has_write_or_modify_access(ev) {
        let share_low = ev.field_ci("ShareName").unwrap_or("").to_ascii_lowercase();
        let rel_low = ev
            .field_ci("RelativeTargetName")
            .unwrap_or("")
            .to_ascii_lowercase();
        let path_low = format!("{share_low} {low_target} {rel_low}");
        let is_deploy_share = share_low.contains("sysvol")
            || share_low.contains("netlogon")
            || share_low.contains("admin$")
            || share_low.contains("c$");
        let is_payload_ext = [".exe", ".dll", ".bat", ".ps1", ".vbs", ".msi", ".hta"]
            .iter()
            .any(|ext| rel_low.ends_with(ext) || low_target.ends_with(ext))
            || path_low.contains("psexesvc")
            || path_low.contains("paexec");
        if is_deploy_share && is_payload_ext {
            let emit_dom = match domain {
                LogDomain::ActiveDirectory => LogDomain::ActiveDirectory,
                _ => LogDomain::WindowsEvent,
            };
            let mask_disp = ev
                .field_ci("AccessMask")
                .or_else(|| ev.field_ci("AccessList"))
                .unwrap_or("write");
            let tgt_disp = ev
                .field_ci("RelativeTargetName")
                .filter(|s| !s.is_empty())
                .unwrap_or(&ev.target_object);
            out.push(make_finding(
                ev,
                "RANSOM-PRE-SYSVOL-STAGE-005",
                emit_dom,
                Severity::Critical,
                format!("Admin Share / SYSVOL Payload Staging (5145, Access={mask_disp})"),
                tgt_disp.to_string(),
                format!(
                    "Verified write (`{mask_disp}`) of executable/script payload `{tgt_disp}` to `{share_low}` on `{}` by `{actor}` — mass ransomware staging or remote execution drop.",
                    ev.computer
                ),
                format!(
                    "계정 `{actor}`가 `{}`의 관리 공유/배포 경로(`{share_low}`)에 실행·스크립트 페이로드(`{tgt_disp}`)를 쓰기 권한(`{mask_disp}`)으로 업로드했습니다. 랜섬웨어 전사 배포 스테이징 여부를 즉시 확인하세요.",
                    ev.computer
                ),
            ));
        }
    }
}
