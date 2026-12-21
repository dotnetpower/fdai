//! Script-block and host-service rules of the endpoint technique detector.
//!
//! Split from `endpoint_techniques.rs` to keep each file within the single-responsibility size
//! ceiling: this module only inspects PowerShell script text and a handful of Security/System
//! events whose meaning does not depend on process lineage.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::endpoint_techniques::{
    any, base, field_lc, hit, in_list, user_writable, Hit, ACCESSIBILITY,
};
use crate::model::{OnPremEvent, Severity};
use fdai_domain_core::indicator_digest;
use fdai_domain_core::subscription_security_shield::threat_signature_engine::indicator_digest::{
    contains_any_digest, contains_digest,
};

const MAX_SCRIPT_CHARS: usize = 65_536;
const OBFUSCATION_CONCAT_MIN: usize = 12;
const OBFUSCATION_BACKTICK_MIN: usize = 8;

fn script_text(ev: &OnPremEvent) -> (String, bool) {
    let mut text = field_lc(ev, &["ScriptBlockText"]);
    if text.is_empty() {
        text = ev
            .fields
            .values()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
    }
    if text.chars().count() <= MAX_SCRIPT_CHARS { return (text, false); }
    let head: String = text.chars().take(MAX_SCRIPT_CHARS).collect();
    let tail: Vec<char> = text.chars().rev().take(MAX_SCRIPT_CHARS).collect();
    let tail: String = tail.into_iter().rev().collect();
    (format!("{head}\n[omitted bounded script middle]\n{tail}"), true)
}

/// Backticks between two identifier characters split a keyword without changing its meaning.
fn identifier_backticks(text: &str) -> usize {
    text.as_bytes()
        .windows(3)
        .filter(|w| w[1] == b'`' && w[0].is_ascii_alphanumeric() && w[2].is_ascii_alphanumeric())
        .count()
}

#[cfg(test)]
#[test]
fn script_coverage_keeps_tail_and_warns_on_middle() {
    let mut ev = OnPremEvent::default();
    ev.fields.insert("ScriptBlockText".into(), format!("{} invoke-mimikatz", "x".repeat(MAX_SCRIPT_CHARS + 10)));
    let mut hits = Vec::new(); script_rules(&ev, &mut hits);
    assert!(hits.iter().any(|h| h.rule == "WIN-SYS-COVERAGE-034" && h.severity == Severity::Low));
    assert!(hits.iter().any(|h| h.rule == "WIN-SYS-CRED-028"));
    ev.fields.insert("ScriptBlockText".into(), "normal short script".into());
    hits.clear(); script_rules(&ev, &mut hits);
    assert!(!hits.iter().any(|h| h.rule == "WIN-SYS-COVERAGE-034"));
}

pub(super) fn script_rules(ev: &OnPremEvent, out: &mut Vec<Hit>) {
    let (text, truncated) = script_text(ev);
    if truncated { out.push(hit("WIN-SYS-COVERAGE-034", Severity::Low, "PowerShell script middle omitted by bounded scan", "제한된 PowerShell 분석에서 스크립트 중간을 생략했습니다", "script block")); }
    if text.len() < 16 {
        return;
    }
    let target = text.chars().take(160).collect::<String>();
    let concat = text.matches("'+'").count() + text.matches("\"+\"").count();
    let ticks = identifier_backticks(&text);
    let executes = any(
        &text,
        &[
            "iex",
            "invoke-expression",
            "new-object",
            "webclient",
            "downloadfile",
            "downloadstring",
            "start-process",
            "&(",
        ],
    );
    if (concat >= OBFUSCATION_CONCAT_MIN || ticks >= OBFUSCATION_BACKTICK_MIN) && executes {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Obfuscated PowerShell (string splitting or escape-character padding)",
            "난독화된 PowerShell (문자열 분할 또는 이스케이프 문자 삽입)",
            &target,
        ));
    }
    if contains_digest(&text, &indicator_digest!("minidumpwritedump"))
        && any(&text, &["lsass", "get-process"])
    {
        out.push(hit(
            "WIN-SYS-CRED-028",
            Severity::Critical,
            "PowerShell memory dump API call against a process (LSASS dump)",
            "PowerShell 프로세스 메모리 덤프 API 호출 (LSASS 덤프)",
            &target,
        ));
    }
    if contains_any_digest(
        &text,
        &[
            indicator_digest!("invoke-mimikatz"),
            indicator_digest!("sekurlsa::"),
            indicator_digest!("dumpcreds"),
            indicator_digest!("get-keystrokes"),
        ],
    ) {
        out.push(hit(
            "WIN-SYS-CRED-028",
            Severity::Critical,
            "Credential-theft framework command in a script block",
            "스크립트 블록의 자격 증명 탈취 프레임워크 명령",
            &target,
        ));
    }
    if contains_digest(&text, &indicator_digest!("virtualalloc"))
        && contains_any_digest(
            &text,
            &[
                indicator_digest!("createthread"),
                indicator_digest!("writeprocessmemory"),
                indicator_digest!("rtlmovememory"),
                indicator_digest!("marshal]::copy"),
            ],
        )
    {
        out.push(hit(
            "WIN-SYS-MODULE-032",
            Severity::High,
            "PowerShell allocating and executing native memory (shellcode loader)",
            "PowerShell이 네이티브 메모리를 할당·실행 (셸코드 로더)",
            &target,
        ));
    }
    if text.contains("[reflection.assembly]::load") && text.contains("frombase64string") {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Reflective load of a Base64-encoded assembly",
            "Base64 인코딩 어셈블리의 리플렉션 로드",
            &target,
        ));
    }
}

pub(super) fn host_rules(ev: &OnPremEvent, eid: u32, out: &mut Vec<Hit>) {
    match eid {
        1 => {
            let lsp = field_lc(ev, &["LSPName"]);
            let installer = field_lc(ev, &["Installer"]);
            out.push(hit(
                "WIN-SYS-PERSIST-027",
                Severity::Medium,
                "Winsock layered service provider catalog changed",
                "Winsock LSP(계층형 서비스 공급자) 카탈로그 변경",
                &format!("{lsp} installed by {installer}"),
            ));
        }
        148 => {
            // `MS_T120` is an internal channel that no client requests; binding it is the
            // BlueKeep (CVE-2019-0708) probe and exploit primitive.
            if field_lc(ev, &["ChannelName"]) == "ms_t120" {
                out.push(hit(
                    "WIN-SYS-LATERAL-031",
                    Severity::High,
                    "Remote Desktop client requested the internal MS_T120 channel (BlueKeep probe)",
                    "원격 데스크톱 클라이언트가 내부 MS_T120 채널을 요청함 (BlueKeep 탐침)",
                    "ms_t120",
                ));
            }
        }
        17 => {
            // The compatibility assistant resolves a Control Panel applet (`.cpl`) when one is
            // opened; an applet from a user-writable path is a known malicious-document launcher.
            let exe = field_lc(ev, &["ExePath"]);
            if field_lc(ev, &["ResolverName"]) == "controlpanelapplet"
                && exe.ends_with(".cpl")
                && user_writable(&exe)
            {
                out.push(hit(
                    "WIN-SYS-EXEC-025",
                    Severity::High,
                    "Control Panel applet (.cpl) executed from a user-writable path",
                    "사용자 쓰기 경로의 제어판 애플릿(.cpl) 실행",
                    &exe,
                ));
            }
        }
        500 => {
            let exe = field_lc(ev, &["ExePath"]);
            let fix = field_lc(ev, &["FixName"]);
            if !fix.is_empty() && in_list(base(&exe), ACCESSIBILITY) {
                out.push(hit(
                    "WIN-SYS-PERSIST-027",
                    Severity::High,
                    "Compatibility shim applied to an accessibility binary (login-screen persistence)",
                    "접근성 바이너리에 호환성 shim 적용 (로그인 화면 지속성)",
                    &format!("{exe} fix {fix}"),
                ));
            }
        }
        5 | 6 => {
            let uuid = field_lc(ev, &["InterfaceUuid"]);
            let endpoint = field_lc(ev, &["Endpoint"]);
            let efsr = uuid.contains("c681d488-d850-11d0-8c52-00c04fd90f7e")
                || uuid.contains("df1941c5-fe89-4e79-bf10-463657acf44d");
            // The EFS interface is reachable through its own pipe; reaching it through another
            // service's pipe is the coerced-authentication (PetiPotam) pattern.
            if efsr
                && any(
                    &endpoint,
                    &[
                        "\\pipe\\lsarpc",
                        "\\pipe\\lsass",
                        "\\pipe\\samr",
                        "\\pipe\\netlogon",
                    ],
                )
            {
                out.push(hit(
                    "WIN-SYS-CRED-028",
                    Severity::High,
                    "EFS RPC interface reached through a foreign named pipe (coerced authentication)",
                    "EFS RPC 인터페이스가 다른 서비스의 명명된 파이프로 접근됨 (인증 강제)",
                    &endpoint,
                ));
            }
        }
        4720 => {
            let account = field_lc(ev, &["TargetUserName"]);
            let account = if account.is_empty() {
                ev.target_user.to_ascii_lowercase()
            } else {
                account
            };
            // Windows HomeGroup creates this account itself.
            if account.ends_with('$') && account != "homegroupuser$" {
                out.push(hit(
                    "WIN-SYS-PERSIST-027",
                    Severity::High,
                    "User account created with a computer-account name",
                    "컴퓨터 계정 형태 이름으로 사용자 계정 생성",
                    &account,
                ));
            }
        }
        7034 | 7036 => {
            let name = field_lc(ev, &["param1", "ServiceName"]);
            let state = field_lc(ev, &["param2"]);
            if name.contains("event log") || name == "eventlog" {
                let stopped =
                    eid == 7034 || state.contains("stopped") || state.contains("terminated");
                if stopped {
                    out.push(hit(
                        "WIN-SYS-EVASION-029",
                        if eid == 7034 {
                            Severity::High
                        } else {
                            Severity::Medium
                        },
                        "Windows Event Log service stopped or crashed",
                        "Windows 이벤트 로그 서비스 중지 또는 비정상 종료",
                        &name,
                    ));
                }
            }
        }
        5145 => {
            let relative = field_lc(ev, &["RelativeTargetName"]);
            let share = field_lc(ev, &["ShareName"]);
            let source = field_lc(ev, &["IpAddress"]);
            if relative == "protected_storage" {
                out.push(hit(
                    "WIN-SYS-CRED-028",
                    Severity::High,
                    "DPAPI domain backup key retrieval over the protected_storage pipe",
                    "protected_storage 파이프를 통한 DPAPI 도메인 백업 키 조회",
                    &relative,
                ));
            }
            if share.ends_with("ipc$") && matches!(source.as_str(), "127.0.0.1" | "::1") {
                out.push(hit(
                    "WIN-SYS-UAC-026",
                    Severity::Medium,
                    "Local SMB authentication to self over IPC$ (token theft or relay primitive)",
                    "IPC$를 통한 자기 자신에 대한 로컬 SMB 인증 (토큰 탈취·릴레이 기법)",
                    &share,
                ));
            }
        }
        4794 => out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Directory Services Restore Mode password set (offline backdoor risk)",
            "디렉터리 서비스 복원 모드(DSRM) 암호 설정 (오프라인 백도어 위험)",
            &field_lc(ev, &["SubjectUserName"]),
        )),
        4798 | 4799 => {
            let subject = field_lc(ev, &["SubjectUserName"]);
            let caller = field_lc(ev, &["CallerProcessName"]);
            let system_subject = subject.ends_with('$')
                || matches!(
                    subject.as_str(),
                    "" | "-" | "system" | "local service" | "network service"
                );
            let routine_caller = [
                "svchost.exe",
                "lsass.exe",
                "services.exe",
                "winlogon.exe",
                "wininit.exe",
                "taskhostw.exe",
                "sihost.exe",
            ]
            .contains(&base(&caller));
            if !system_subject && !routine_caller {
                out.push(hit(
                    "WIN-SYS-DISC-030",
                    Severity::Low,
                    "Local user or group membership enumerated by an interactive account",
                    "대화형 계정이 로컬 사용자·그룹 구성원 열거",
                    &subject,
                ));
            }
        }
        4826 => {
            // %%1842 is "Yes" and %%1843 is "No" in the boot-configuration value map.
            let on = |name: &str| field_lc(ev, &[name]) == "%%1842";
            if on("TestSigning") || on("DisableIntegrityChecks") || on("KernelDebug") {
                out.push(hit(
                    "WIN-SYS-EVASION-029",
                    Severity::Medium,
                    "Boot configuration loaded with test signing, kernel debugging, or integrity checks disabled",
                    "테스트 서명·커널 디버깅·무결성 검사 해제 상태의 부팅 구성 로드",
                    "bootconfig",
                ));
            }
        }
        4985 => {
            let process = field_lc(ev, &["ProcessName"]);
            if user_writable(&process) {
                out.push(hit(
                    "WIN-SYS-EVASION-029",
                    Severity::Medium,
                    "Transactional NTFS state change by a user-path process (process doppelganging pattern)",
                    "사용자 경로 프로세스의 트랜잭션 NTFS 상태 변경 (프로세스 도플갱잉 패턴)",
                    &process,
                ));
            }
        }
        4656 | 4663 => {
            let object = field_lc(ev, &["ObjectName"]);
            let process = field_lc(ev, &["ProcessName"]);
            let read_rights = field_lc(ev, &["AccessMask"]);
            let reads_memory = u32::from_str_radix(read_rights.trim_start_matches("0x"), 16)
                .is_ok_and(|m| m & 0x10 != 0 || m & 0x1fffff == 0x1fffff);
            let routine = [
                "lsass.exe",
                "csrss.exe",
                "wininit.exe",
                "msmpeng.exe",
                "svchost.exe",
                "services.exe",
                "winlogon.exe",
                "taskmgr.exe",
            ]
            .contains(&base(&process))
                // These probe LSASS during routine management and installs, but only from their
                // system locations; a same-named copy elsewhere is still reported.
                || (["wmiprvse.exe", "msiexec.exe", "vmtoolsd.exe", "werfault.exe", "nissrv.exe"]
                    .contains(&base(&process))
                    && ["\\windows\\system32\\", "\\windows\\syswow64\\", "\\program files\\"]
                        .iter()
                        .any(|d| process.contains(d)));
            if object.ends_with("\\lsass.exe")
                && field_lc(ev, &["ObjectType"]) == "process"
                && reads_memory
                && !routine
                && !process.is_empty()
            {
                out.push(hit(
                    "WIN-SYS-CRED-028",
                    Severity::High,
                    "Handle to LSASS requested with memory-read rights (audited)",
                    "메모리 읽기 권한으로 LSASS 핸들 요청 (감사 기록)",
                    &process,
                ));
            }
        }
        4624 | 4625 => {
            let logon_process = field_lc(ev, &["LogonProcessName"]);
            let process = field_lc(ev, &["ProcessName"]);
            let browsers = ["chrome", "firefox", "msedge", "opera", "brave"];
            if browsers.iter().any(|b| logon_process.contains(b))
                && browsers.iter().any(|b| process.contains(b))
            {
                out.push(hit(
                    "WIN-SYS-CRED-028",
                    Severity::Medium,
                    "Browser validated operating-system credentials (password-store decryption)",
                    "브라우저가 운영체제 자격 증명을 검증 (저장 암호 복호화)",
                    &process,
                ));
            }
            let target = field_lc(ev, &["TargetUserName"]);
            let source = field_lc(ev, &["IpAddress"]);
            if eid == 4624
                && field_lc(ev, &["LogonType"]) == "10"
                && matches!(source.as_str(), "127.0.0.1" | "::1")
                && !target.ends_with('$')
            {
                // A remote-desktop logon cannot legitimately originate from the host itself; it is
                // the shape of a port-forward or tunnel that relays a remote session through loopback.
                out.push(hit(
                    "WIN-SYS-LATERAL-031",
                    Severity::High,
                    "Remote-desktop logon from the loopback address (RDP tunneling)",
                    "루프백 주소에서의 원격 데스크톱 로그온 (RDP 터널링)",
                    &target,
                ));
            }
            if eid == 4624
                && field_lc(ev, &["LogonType"]) == "3"
                && matches!(source.as_str(), "127.0.0.1" | "::1")
                && !target.ends_with('$')
                && !matches!(target.as_str(), "" | "-" | "anonymous logon")
            {
                out.push(hit(
                    "WIN-SYS-UAC-026",
                    Severity::Medium,
                    "Network logon from the loopback address (relay or local privilege escalation primitive)",
                    "루프백 주소의 네트워크 로그온 (릴레이·로컬 권한 상승 기법)",
                    &target,
                ));
            }
        }
        325..=327 => {
            let text = ev
                .fields
                .values()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_lowercase();
            if text.contains("ntds.dit") && (text.contains("$snap_") || user_writable(&text)) {
                out.push(hit(
                    "WIN-SYS-CRED-028",
                    Severity::High,
                    "Active Directory database opened from a snapshot mount or user path",
                    "스냅샷 마운트·사용자 경로에서 Active Directory 데이터베이스 열기",
                    "ntds.dit",
                ));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(text: &str) -> OnPremEvent {
        let mut e = OnPremEvent::default();
        e.fields
            .insert(String::from("ScriptBlockText"), text.to_string());
        e
    }

    #[test]
    fn plain_admin_script_is_silent() {
        let mut out = Vec::new();
        script_rules(
            &script(
                "Get-ChildItem C:\\logs | Where-Object { $_.Length -gt 1MB } | Sort-Object Length",
            ),
            &mut out,
        );
        assert!(out.is_empty());
    }

    #[test]
    fn split_string_loader_is_flagged() {
        let body = "&('ne'+'w-'+'object') net.webclient;$a=('a'+'b')+('c'+'d')+('e'+'f')+('g'+'h')+('i'+'j')+('k'+'l')+('m'+'n')+('o'+'p')+('q'+'r')+('s'+'t')+('u'+'v')+('w'+'x');iex $a";
        let mut out = Vec::new();
        script_rules(&script(body), &mut out);
        assert!(out.iter().any(|h| h.rule == "WIN-SYS-EXEC-025"));
    }

    #[test]
    fn lsass_minidump_script_is_critical() {
        let mut out = Vec::new();
        script_rules(
            &script(
                "$p = Get-Process lsass; $m.GetMethod('MiniDumpWriteDump', $flags); full memory",
            ),
            &mut out,
        );
        assert!(out
            .iter()
            .any(|h| h.rule == "WIN-SYS-CRED-028" && h.severity == Severity::Critical));
    }
}
