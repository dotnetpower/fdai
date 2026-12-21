//! File, registry, and named-pipe artifact rules.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::*;
use fdai_domain_core::indicator_digest;
use fdai_domain_core::subscription_security_shield::threat_signature_engine::indicator_digest::{
    contains_digest, equals_digest,
};

pub(super) fn file_rules(c: &Ctx<'_>, eid: u32, out: &mut Vec<Hit>) {
    let writer = base(&c.image);
    let file = c.target.as_str();
    if eid != 11 {
        if any(file, &["\\winevt\\logs\\", "\\inetpub\\logs\\"]) && !in_list(writer, WRITER_TRUSTED)
        {
            out.push(hit(
                "WIN-SYS-EVASION-029",
                Severity::High,
                "Event or web log file deleted by a non-system process",
                "비시스템 프로세스의 이벤트·웹 로그 파일 삭제",
                &c.target,
            ));
        }
        return;
    }
    if (file
        .rsplit('\\')
        .next()
        .is_some_and(|n| equals_digest(n, &indicator_digest!("mimilsa.log")))
        || contains_digest(file, &indicator_digest!("mimikatz")))
        && !crate::detectors::win110_coverage::is_detection_signature_artifact(c.ev)
    {
        out.push(hit(
            "WIN-SYS-CRED-028",
            Severity::Critical,
            "Credential-capture dump artifact written (T1003.001)",
            "자격 증명 수집 덤프 산출물 기록 (T1003.001)",
            &c.target,
        ));
    }
    let at_drive_root =
        file.len() > 3 && file.as_bytes().get(1) == Some(&b':') && !file[3..].contains('\\');
    if at_drive_root && executable_ext(file) && !in_list(writer, WRITER_TRUSTED) {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Executable planted at a drive root (unquoted service path hijack)",
            "드라이브 루트에 실행 파일 투하 (따옴표 없는 서비스 경로 하이재킹)",
            &c.target,
        ));
    }
    if file.contains("\\start menu\\programs\\startup\\")
        && executable_ext(file)
        && (!in_list(writer, WRITER_TRUSTED) || writer == "system")
        && writer != "explorer.exe"
    {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Executable or script dropped in a startup folder",
            "시작 폴더에 실행 파일·스크립트 투하",
            &c.target,
        ));
    }
    if (file.contains("\\windows\\system32\\tasks\\") || file.contains("\\windows\\tasks\\"))
        && !in_list(writer, WRITER_TRUSTED)
        && !writer.is_empty()
    {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::Medium,
            "Scheduled-task file written by an unexpected process",
            "비정상 프로세스가 예약 작업 파일 기록",
            &c.target,
        ));
    }
    if (file.contains("\\spool\\drivers\\color\\") || file.contains("\\spool\\prtprocs\\"))
        && (file.ends_with(".dll") || file.ends_with(".exe"))
    {
        out.push(hit(
            "WIN-SYS-MODULE-032",
            Severity::High,
            "Executable module written into a print-spooler load path",
            "프린트 스풀러 로드 경로에 실행 모듈 기록",
            &c.target,
        ));
    }
    let planted = [".dll", ".exe", ".sys", ".scr", ".cpl"]
        .iter()
        .any(|e| file.ends_with(e));
    let script_host = any(
        writer,
        &[
            "cmd.exe",
            "powershell.exe",
            "pwsh.exe",
            "wscript.exe",
            "cscript.exe",
            "mshta.exe",
            "rundll32.exe",
            "regsvr32.exe",
            "certutil.exe",
            "bitsadmin.exe",
            "msbuild.exe",
        ],
    );
    let inspection_driver = (writer.starts_with("procmon") || writer.starts_with("procexp"))
        && (base(file).starts_with("procmon") || base(file).starts_with("procexp"))
        && file.ends_with(".sys");
    let vendor_self_update = ["\\program files\\", "\\program files (x86)\\"]
        .iter()
        .find_map(|root| file.split(root).nth(1))
        .and_then(|rest| rest.split('\\').next())
        .is_some_and(|vendor| {
            if vendor.len() < 4 || script_host || !matches!(writer, "installer.exe" | "setup.exe" | "update.exe" | "updater.exe" | "autoupdate.exe") {
                return false;
            }
            let signed = field_lc(c.ev, &["Signed"]) == "true"
                && field_lc(c.ev, &["SignatureStatus"]) == "valid";
            let publisher_fields = ["Signer", "Publisher", "Company"];
            let publishers: Vec<_> = publisher_fields.iter().filter_map(|key| c.ev.field_ci(key))
                .map(|value| value.to_ascii_lowercase().split(|ch: char| !ch.is_ascii_alphanumeric())
                    .filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" "))
                .filter(|value| !value.is_empty()).collect();
            let has_signer = ["Signer", "Publisher"].iter().filter_map(|key| c.ev.field_ci(key))
                .any(|value| value.chars().any(|ch| ch.is_ascii_alphanumeric()));
            let vendor_name = vendor.split(|ch: char| !ch.is_ascii_alphanumeric())
                .filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
            let verified_vendor = has_signer && publishers.iter().all(|publisher| publisher == &vendor_name || publisher.strip_prefix(&vendor_name)
                .and_then(|rest| rest.strip_prefix(' ')).is_some_and(|suffix| {
                    matches!(suffix, "inc" | "incorporated" | "corp" | "corporation" | "llc" | "ltd" | "limited" | "gmbh" | "co" | "company" | "software")
                }));
            signed && verified_vendor && c.image.rsplit_once('\\').is_some_and(|(dirs, _)| dirs.split('\\').any(|part| {
                part == vendor || part.strip_prefix(vendor).is_some_and(|suffix| {
                    matches!(suffix, " autoupdate" | " updater" | " update" | " installer" | " setup")
                })
            }))
        });
    let windows_root = c.image.split_once(':').map_or(c.image.as_str(), |(_, rest)| rest);
    let trusted_writer = in_list(writer, WRITER_TRUSTED)
        && (c.image == "system" || (writer != "setup.exe" && ["\\windows\\system32\\", "\\windows\\syswow64\\", "\\windows\\servicing\\", "\\windows\\winsxs\\"]
            .iter().any(|dir| windows_root.starts_with(dir))));
    if planted
        && protected_dir(file)
        && !trusted_writer
        && !vendor_self_update
        && (user_writable(&c.image) || script_host || in_list(writer, WRITER_TRUSTED))
    {
        // Inspection tools unpack their own signed driver at start-up; the driver load event
        // carries the signature that decides whether it is trusted, so this stays informational.
        let severity = if inspection_driver {
            Severity::Low
        } else {
            Severity::High
        };
        out.push(hit(
            "WIN-SYS-MODULE-032",
            severity,
            "Module written into a protected directory by a user-path or script process",
            "사용자 경로·스크립트 프로세스가 보호 디렉터리에 모듈 기록",
            &c.target,
        ));
    }
    let office_or_script = in_list(writer, OFFICE_PARENTS)
        || any(writer, &["wscript.exe", "cscript.exe", "mshta.exe"]);
    if office_or_script && executable_ext(file) && user_writable(file) {
        out.push(hit(
            "WIN-SYS-MODULE-032",
            Severity::High,
            "Document or script process dropped an executable",
            "문서·스크립트 프로세스가 실행 파일 투하",
            &c.target,
        ));
    }
}

pub(super) fn registry_rules(c: &Ctx<'_>, out: &mut Vec<Hit>) {
    let key = c.target.as_str();
    let value = c.details.as_str();
    let writer = base(&c.image);
    // A trusted system writer is only trusted while the value it writes is benign: a remote path
    // or a shell command in a persistence key is abuse of that writer, not routine servicing.
    let suspicious_value = value.starts_with("\\\\")
        || any(
            value,
            &[
                "cmd.exe",
                "powershell",
                "mshta",
                "wscript",
                "rundll32",
                "regsvr32",
            ],
        )
        || user_writable(value);
    let trusted = in_list(writer, WRITER_TRUSTED) && !suspicious_value;
    let persist =
        |t: &'static str, ko: &'static str| hit("WIN-SYS-PERSIST-027", Severity::High, t, ko, key);
    let uac =
        |t: &'static str, ko: &'static str| hit("WIN-SYS-UAC-026", Severity::High, t, ko, key);
    let hijacked_class = any(
        key,
        &[
            "classes\\ms-settings\\shell\\open\\command",
            "classes\\mscfile\\shell\\open\\command",
            "classes\\exefile\\shell\\open\\command",
            "classes\\folder\\shell\\open\\command",
            "classes\\launcher.systemsettings\\shell\\open\\command",
            "\\app paths\\control.exe",
            "\\app paths\\mmc.exe",
            "\\environment\\windir",
            "\\environment\\systemroot",
        ],
    );
    if hijacked_class && !trusted {
        out.push(uac(
            "Per-user shell-open-command or windir hijack for UAC bypass",
            "UAC 우회용 사용자 단위 shell-open-command·windir 하이재킹",
        ));
    }
    if any(
        key,
        &[
            "\\policies\\system\\enablelua",
            "\\policies\\system\\consentpromptbehavioradmin",
        ],
    ) && value.contains("0x00000000")
    {
        out.push(uac("UAC policy weakened", "UAC 정책 약화"));
    }
    if key.ends_with("\\policies\\system\\localaccounttokenfilterpolicy")
        && value.contains("0x00000001")
    {
        out.push(uac(
            "Remote UAC token filtering disabled",
            "원격 UAC 토큰 필터링 해제",
        ));
    }
    if key.ends_with("\\symboliclinkvalue")
        && value.contains("\\registry\\")
        && !(c.image.starts_with("c:\\windows\\")
            && matches!(base(&c.image), "smss.exe" | "tiworker.exe" | "poqexec.exe"))
    {
        // Registry symbolic links redirect privileged writes; only the kernel and setup create them.
        let severity = if user_writable(&c.image) {
            Severity::High
        } else {
            Severity::Medium
        };
        out.push(hit(
            "WIN-SYS-UAC-026",
            severity,
            "Registry symbolic link created (privilege-escalation primitive)",
            "레지스트리 심볼릭 링크 생성 (권한 상승 기법)",
            key,
        ));
    }
    if key.contains("\\currentversion\\ports\\") && key.ends_with(".dll") {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Print port registered with a DLL name (spooler port-monitor abuse)",
            "인쇄 포트가 DLL 이름으로 등록됨 (스풀러 포트 모니터 악용)",
            key,
        ));
    }
    if value.contains("\\\\tsclient\\") {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::Medium,
            "Registry value points at an RDP-redirected client drive (tool delivered over RDP)",
            "레지스트리 값이 RDP 리디렉션된 클라이언트 드라이브를 가리킴 (RDP로 전달된 도구)",
            value,
        ));
    }
    let com_class = key.contains("classes\\clsid\\") || key.contains("classes\\typelib\\");
    let user_server = (user_writable(value) || any(value, &["\\\\", "http"]))
        && !value.contains("\\appdata\\local\\microsoft\\")
        && !value.contains("\\appdata\\local\\programs\\");
    if com_class && user_server && !trusted {
        let scripted = in_list(
            writer,
            &[
                "reg.exe",
                "powershell.exe",
                "cmd.exe",
                "wscript.exe",
                "cscript.exe",
                "mshta.exe",
            ],
        ) || user_writable(&c.image);
        let sev = if scripted {
            Severity::High
        } else {
            Severity::Medium
        };
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            sev,
            "COM class or type library registration pointing to a user or remote path (COM hijack)",
            "사용자·원격 경로를 가리키는 COM 클래스·형식 라이브러리 등록 (COM 하이재킹)",
            key,
        ));
    }
    let spooler_builtin_monitor = c.ev.event_id == Some(12)
        && c.ev.field_ci("EventType").is_some_and(|v| v.eq_ignore_ascii_case("CreateKey"))
        && c.image == "c:\\windows\\system32\\spoolsv.exe"
        && matches!(key,
            "hklm\\system\\currentcontrolset\\control\\print\\monitors\\microsoft shared fax monitor"
            | "hklm\\system\\currentcontrolset\\control\\print\\monitors\\standard tcp/ip port"
            | "hklm\\system\\currentcontrolset\\control\\print\\monitors\\standard tcp/ip port\\ports");
    let boot_or_shim = any(
        key,
        &[
            "\\session manager\\bootexecute",
            "\\session manager\\setupexecute",
            "\\session manager\\appcertdlls",
            "\\appcompatflags\\installedsdb",
            "\\appcompatflags\\custom\\",
            "\\silentprocessexit\\",
            "\\userinitmprlogonscript",
            "\\command processor\\autorun",
            "\\active setup\\installed components\\",
            "\\control\\print\\monitors\\",
            "\\control\\timeproviders\\",
            "\\office test\\special\\perf",
            "\\environment\\cor_profiler",
            "\\environment\\cor_enable_profiling",
            "\\windows nt\\currentversion\\windows\\appinit_dlls",
            "\\policies\\explorer\\run",
            "\\specialaccounts\\userlist",
            "\\directoryserviceextpt",
            "\\orchestrator\\uscheduler\\",
        ],
    );
    if key.contains("\\directinput\\mostrecentapplication") && user_writable(&c.image) {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::Medium,
            "User-path program registered as a DirectInput client (keylogger pattern)",
            "사용자 경로 프로그램이 DirectInput 클라이언트로 등록됨 (키로거 패턴)",
            key,
        ));
    }
    if key.contains("\\account\\users\\000001f4\\") {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::Medium,
            "Built-in Administrator (RID 500) account data changed",
            "기본 Administrator(RID 500) 계정 데이터 변경",
            key,
        ));
    }
    if boot_or_shim && !trusted && !spooler_builtin_monitor {
        out.push(persist(
            "Boot, shim, hook, or hidden-account persistence registry change",
            "부팅·셰임·후킹·숨김 계정 지속성 레지스트리 변경",
        ));
    }
    if any(
        key,
        &["\\shell folders\\startup", "\\user shell folders\\startup"],
    ) && !trusted
        && !value.is_empty()
        && !value.contains("%userprofile%\\appdata\\roaming\\microsoft\\windows\\start menu")
    {
        out.push(persist(
            "Startup folder location redirected",
            "시작 폴더 위치 리디렉션",
        ));
    }
    if key.contains("\\services\\")
        && any(key, &["\\imagepath", "\\servicedll", "\\failurecommand"])
        && !trusted
        && (any(value, &["cmd", "powershell", "rundll32", "mshta"]) || user_writable(value))
    {
        out.push(persist(
            "Service image path changed to a shell or user-path binary",
            "서비스 이미지 경로를 셸·사용자 경로 바이너리로 변경",
        ));
    }
    if key.contains("\\sam\\sam\\domains\\account\\users\\")
        && !any(writer, &["lsass.exe", "services.exe", "svchost.exe"])
    {
        out.push(hit(
            "WIN-SYS-CRED-028",
            Severity::Critical,
            "SAM account data modified by a non-LSA process (RID hijack / hidden account)",
            "LSA가 아닌 프로세스의 SAM 계정 데이터 변경 (RID 하이재킹·숨김 계정)",
            key,
        ));
    }
    if key.ends_with("\\wdigest\\uselogoncredential") && value.contains("0x00000001") {
        out.push(hit(
            "WIN-SYS-CRED-028",
            Severity::Critical,
            "WDigest clear-text credential caching enabled",
            "WDigest 평문 자격 증명 캐싱 활성화",
            key,
        ));
    }
    if key.ends_with("\\control\\lsa\\runasppl") && value.contains("0x00000000") {
        out.push(hit(
            "WIN-SYS-CRED-028",
            Severity::High,
            "LSA protection (RunAsPPL) disabled",
            "LSA 보호(RunAsPPL) 해제",
            key,
        ));
    }
    if any(
        key,
        &[
            "\\windows defender\\exclusions\\",
            "\\policies\\microsoft\\windows defender\\",
        ],
    ) && (key.contains("\\exclusions\\")
        || (any(key, &["disableantispyware", "disablerealtimemonitoring"])
            && value.contains("0x00000001")))
        && !trusted
    {
        out.push(hit(
            "WIN-SYS-EVASION-029",
            Severity::High,
            "Defender exclusion or protection disabled in the registry",
            "레지스트리에서 Defender 예외 추가 또는 보호 해제",
            key,
        ));
    }
    if any(
        key,
        &[
            "\\services\\portproxy\\v4tov4\\",
            "\\services\\portproxy\\v4tov6\\",
            "\\services\\portproxy\\v6tov4\\",
        ],
    ) {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::High,
            "Port-forwarding rule configured (network pivot)",
            "포트 포워딩 규칙 설정 (네트워크 피벗)",
            key,
        ));
    }
    if any(
        key,
        &[
            "\\lanmanserver\\parameters\\nullsessionpipes",
            "\\lanmanserver\\parameters\\nullsessionshares",
        ],
    ) {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::High,
            "Anonymous named-pipe or share access enabled",
            "익명 네임드 파이프·공유 접근 허용",
            key,
        ));
    }
    if key.contains("\\services\\lanmanserver\\shares\\")
        && !key.ends_with("\\security")
        && !value.is_empty()
    {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::Medium,
            "New SMB share created",
            "신규 SMB 공유 생성",
            key,
        ));
    }
    if key.contains("\\ieak\\grouppolicy\\pendinggpos\\") {
        out.push(persist(
            "INF-based pending group policy execution (IEAK)",
            "INF 기반 보류 그룹 정책 실행 (IEAK)",
        ));
    }
    if key.ends_with("\\environment\\__pslockdownpolicy") {
        out.push(hit(
            "WIN-SYS-EVASION-029",
            Severity::High,
            "PowerShell Constrained Language Mode lockdown removed",
            "PowerShell 제한된 언어 모드 잠금 해제",
            key,
        ));
    }
    if key.ends_with("\\shellids\\microsoft.powershell\\executionpolicy")
        && any(value, &["unrestricted", "bypass"])
    {
        out.push(hit(
            "WIN-SYS-EVASION-029",
            Severity::Medium,
            "PowerShell execution policy relaxed",
            "PowerShell 실행 정책 완화",
            key,
        ));
    }
    if any(key, &["\\security\\accessvbom", "\\security\\vbawarnings"])
        && value.contains("0x00000001")
        && !trusted
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::Medium,
            "Office macro security relaxed",
            "Office 매크로 보안 완화",
            key,
        ));
    }
    if c.ev
        .field_ci("EventType")
        .is_some_and(|t| t.eq_ignore_ascii_case("deletekey"))
        && any(
            key,
            &[
                "\\recentdocs",
                "\\runmru",
                "\\typedpaths",
                "\\userassist",
                "\\bagmru",
                "\\opensavepidlmru",
                "\\lastvisitedpidlmru",
            ],
        )
    {
        out.push(hit(
            "WIN-SYS-EVASION-029",
            Severity::Medium,
            "User activity history (MRU) registry key deleted",
            "사용자 활동 기록(MRU) 레지스트리 키 삭제",
            key,
        ));
    }
    if let Some(name) = key
        .split("\\sam\\sam\\domains\\account\\users\\names\\")
        .nth(1)
    {
        let account = name.split('\\').next().unwrap_or("");
        let sev = if account.ends_with('$') {
            Severity::High
        } else {
            Severity::Medium
        };
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            sev,
            if account.ends_with('$') {
                "Local account with a computer-style name created (hidden account)"
            } else {
                "Local account created in the SAM database"
            },
            if account.ends_with('$') {
                "컴퓨터 계정 형태 이름의 로컬 계정 생성 (숨김 계정)"
            } else {
                "SAM 데이터베이스에 로컬 계정 생성"
            },
            key,
        ));
    }
    if key.contains("\\sam\\sam\\domains\\builtin\\aliases\\00000220\\members\\") {
        out.push(persist(
            "Account added to the local Administrators group",
            "로컬 Administrators 그룹에 계정 추가",
        ));
    }
    if key.ends_with("\\terminal server\\fdenytsconnections")
        && value.contains("0x00000000")
        && !trusted
    {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::Medium,
            "Remote Desktop enabled through the registry",
            "레지스트리로 원격 데스크톱 활성화",
            key,
        ));
    }
}

pub(super) fn pipe_rules(c: &Ctx<'_>, out: &mut Vec<Hit>) {
    let pipe = field_lc(c.ev, &["PipeName"]);
    let std_pipe = ["-stdin", "-stdout", "-stderr"].iter().any(|s| {
        pipe.strip_suffix(s).is_some_and(|rest| {
            rest.rsplit('-')
                .next()
                .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
        })
    });
    let tool_pipe = std_pipe
        || any(
            &pipe,
            &[
                "\\msagent_",
                "\\postex_",
                "\\msse-",
                "\\psexesvc",
                "\\paexec",
                "\\remcom",
                "\\csexec",
                "\\isapi_http",
                "\\isapi_dg",
                "\\sdlrpc",
                "\\kekeo",
            ],
        );
    if tool_pipe {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::High,
            "Named pipe used by a post-exploitation framework or remote-execution tool",
            "사후 침투 프레임워크·원격 실행 도구가 사용하는 네임드 파이프",
            &pipe,
        ));
    }
    let coercion = (pipe.contains("\\pipe\\spoolss") && pipe.matches('\\').count() > 3)
        || any(&pipe, &["\\epmapper", "\\efsrpc"]);
    if coercion && user_writable(&c.image) {
        out.push(hit(
            "WIN-SYS-UAC-026",
            Severity::High,
            "User-path process created or connected to an impersonation-prone pipe",
            "사용자 경로 프로세스의 위장 취약 파이프 생성·연결",
            &pipe,
        ));
    }
}
