//! Module, driver, network, DNS, process-access, raw-disk, and BITS rules.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::*;
use crate::model::is_private_or_loopback_ip;

/// True for a module load without a valid signature, excluding loads that are not code
/// execution: the .NET native-image cache and executables a shell or indexer maps to read
/// icons, version resources, or content.
pub(super) fn unsigned_module(c: &Ctx<'_>) -> bool {
    if field_lc(c.ev, &["Signed"]) != "false" {
        return false;
    }
    let module = c.target.as_str();
    if module.contains("\\windows\\assembly\\nativeimages_") {
        return false;
    }
    let process = c.image.rsplit('\\').next().unwrap_or("");
    let module_name = module.rsplit('\\').next().unwrap_or("");
    let same_directory = c.image.rsplit_once('\\').zip(module.rsplit_once('\\'))
        .is_some_and(|((process_dir, _), (module_dir, _))| process_dir == module_dir);
    if process.contains("setup") && process.ends_with(".exe") && same_directory
        && c.image.contains("\\appdata\\local\\temp\\")
        && c.company.contains("microsoft")
        && (module_name.starts_with("system.") || module_name.starts_with("microsoft."))
        && field_lc(c.ev, &["SignatureStatus"]) == "unavailable"
    {
        // Self-extracting .NET installers load Microsoft runtime assemblies that are not
        // catalogued as signed in Sysmon; this is not evidence of a planted module.
        return false;
    }
    fn vendor(path: &str) -> Option<&str> {
        ["c:\\program files\\", "c:\\program files (x86)\\"]
            .iter()
            .find_map(|root| path.strip_prefix(root))
            .and_then(|rest| rest.split_once('\\'))
            .map(|(vendor, _)| vendor)
    }
    if module.ends_with(".dll")
        && field_lc(c.ev, &["SignatureStatus"]) == "unavailable"
        && vendor(&c.image).is_some_and(|name| Some(name) == vendor(module))
    {
        return false;
    }
    let metadata_reader = matches!(
        base(&c.image),
        "explorer.exe" | "searchprotocolhost.exe" | "searchindexer.exe" | "searchfilterhost.exe"
    );
    !(metadata_reader && module.ends_with(".exe"))
}

pub(super) fn image_load_rules(c: &Ctx<'_>, out: &mut Vec<Hit>) {
    let image = base(&c.image);
    let module = c.target.as_str();
    let unsigned = unsigned_module(c);
    if module.starts_with("\\\\") && !module.starts_with("\\\\?\\") {
        let sev = if image == "lsass.exe" {
            Severity::Critical
        } else {
            Severity::High
        };
        out.push(hit(
            "WIN-SYS-MODULE-032",
            sev,
            "Module loaded from a remote UNC path",
            "원격 UNC 경로에서 모듈 로드",
            &c.target,
        ));
    }
    if image == "lsass.exe" && unsigned {
        out.push(hit(
            "WIN-SYS-CRED-028",
            Severity::Critical,
            "LSASS loaded an unsigned module (authentication package or password filter)",
            "LSASS가 서명되지 않은 모듈 로드 (인증 패키지·암호 필터)",
            &c.target,
        ));
    }
    if in_list(image, AUTO_ELEVATE) && unsigned {
        out.push(hit(
            "WIN-SYS-UAC-026",
            Severity::High,
            "Auto-elevated binary loaded an unsigned module (DLL hijack)",
            "자동 승격 바이너리가 서명되지 않은 모듈 로드 (DLL 하이재킹)",
            &c.target,
        ));
    }
    if unsigned
        && matches!(c.company.as_str(), "" | "?" | "-")
        && (module.contains("\\windows\\system32\\") || module.contains("\\windows\\syswow64\\"))
        && !user_writable(module)
    {
        // Operating-system modules are signed and carry version resources; a module with neither
        // sitting in the system directory was planted there.
        out.push(hit(
            "WIN-SYS-MODULE-032",
            Severity::Medium,
            "Unsigned module without publisher information loaded from a system directory",
            "게시자 정보가 없는 미서명 모듈이 시스템 디렉터리에서 로드됨",
            &c.target,
        ));
    }
    if user_writable(module)
        && unsigned
        && (c.image.contains("\\windows\\") || c.image.contains("\\program files"))
    {
        out.push(hit(
            "WIN-SYS-MODULE-032",
            Severity::High,
            "System or installed program loaded an unsigned module from a user-writable path",
            "시스템·설치 프로그램이 사용자 쓰기 경로의 서명되지 않은 모듈 로드",
            &c.target,
        ));
    }
    if any(
        image,
        &[
            "rundll32.exe",
            "regsvr32.exe",
            "wscript.exe",
            "cscript.exe",
            "mshta.exe",
            "msbuild.exe",
            "installutil.exe",
            "regasm.exe",
            "regsvcs.exe",
        ],
    ) && module.contains("system.management.automation")
    {
        out.push(hit(
            "WIN-SYS-MODULE-032",
            Severity::High,
            "Non-PowerShell process loaded the PowerShell engine",
            "PowerShell이 아닌 프로세스가 PowerShell 엔진 로드",
            &c.target,
        ));
    }
}

pub(super) fn driver_rules(c: &Ctx<'_>, out: &mut Vec<Hit>) {
    let status = field_lc(c.ev, &["SignatureStatus"]);
    let unsigned =
        field_lc(c.ev, &["Signed"]) == "false" || (!status.is_empty() && status != "valid");
    if unsigned || user_writable(&c.target) {
        out.push(hit(
            "WIN-SYS-MODULE-032",
            Severity::High,
            "Kernel driver loaded without a valid signature or from a user path",
            "유효 서명이 없거나 사용자 경로에서 커널 드라이버 로드",
            &c.target,
        ));
    } else if in_list(base(&c.target), VULNERABLE_DRIVERS) {
        // Validly signed drivers with arbitrary kernel read/write primitives are loaded to
        // defeat endpoint protection; legitimate hardware tools load them too, hence Medium.
        out.push(hit(
            "WIN-SYS-MODULE-032",
            Severity::Medium,
            "Signed driver with a known kernel read/write primitive was loaded",
            "커널 읽기·쓰기 취약점이 알려진 서명 드라이버 로드",
            &c.target,
        ));
    }
}

const VULNERABLE_DRIVERS: &[&str] = &[
    "rwdrv.sys",
    "dbutil_2_3.sys",
    "gdrv.sys",
    "capcom.sys",
    "iqvw64e.sys",
    "asmmap64.sys",
    "atillk64.sys",
    "winring0x64.sys",
    "physmem.sys",
    "rtcore64.sys",
    "mhyprot2.sys",
    "zam64.sys",
    "speedfan.sys",
    "kprocesshacker.sys",
];

pub(super) fn network_rules(c: &Ctx<'_>, out: &mut Vec<Hit>) {
    let image = base(&c.image);
    if field_lc(c.ev, &["Initiated"]) == "false" {
        // The shell is not a network service, so an inbound connection on a dynamic port points
        // at a remotely instantiated COM object (DCOM lateral movement).
        let peer = field_lc(c.ev, &["DestinationIp"]);
        let local_port = field_lc(c.ev, &["SourcePort"]).parse::<u32>().unwrap_or(0);
        let remote =
            !peer.is_empty() && !matches!(peer.as_str(), "127.0.0.1" | "::1" | "0:0:0:0:0:0:0:1");
        if image == "explorer.exe" && local_port >= 49152 && remote {
            out.push(hit(
                "WIN-SYS-LATERAL-031",
                Severity::Medium,
                "Interactive shell accepted an inbound connection on a dynamic port (DCOM lateral movement)",
                "대화형 셸이 동적 포트로 인바운드 연결 수락 (DCOM 횡이동)",
                &peer,
            ));
        }
        return;
    }
    let dest = field_lc(c.ev, &["DestinationIp"]);
    let port = field_lc(c.ev, &["DestinationPort"]);
    let public = !dest.is_empty() && !is_private_or_loopback_ip(&dest) && !dest.contains(':');
    if matches!(
        image,
        "w3wp.exe" | "httpd.exe" | "nginx.exe" | "php-cgi.exe" | "tomcat9.exe"
    ) && matches!(
        port.as_str(),
        "3389" | "445" | "22" | "5985" | "5986" | "135"
    ) {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::High,
            "Web server process connected to a remote-administration port (tunneling)",
            "웹 서버 프로세스가 원격 관리 포트에 접속 (터널링)",
            &dest,
        ));
    } else if matches!(image, "powershell.exe" | "pwsh.exe")
        && matches!(port.as_str(), "389" | "636" | "3268" | "3269")
    {
        out.push(hit(
            "WIN-SYS-DISC-030",
            Severity::Low,
            "PowerShell queried a directory server directly over LDAP (AD enumeration)",
            "PowerShell이 LDAP로 디렉터리 서버를 직접 조회 (AD 열거)",
            &dest,
        ));
    } else if matches!(image, "powershell.exe" | "pwsh.exe")
        && matches!(
            port.as_str(),
            "3389" | "445" | "22" | "5985" | "5986" | "135"
        )
    {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::Low,
            "PowerShell connected to a remote-administration port",
            "PowerShell이 원격 관리 포트에 접속",
            &dest,
        ));
    }
    if in_list(image, PROXY_EXEC) && public {
        out.push(hit(
            "WIN-SYS-NET-033",
            Severity::Medium,
            "Proxy-execution binary connected to a public address",
            "프록시 실행 바이너리의 공인 주소 접속",
            &dest,
        ));
    } else if public
        && matches!(port.as_str(), "4444" | "1337" | "31337" | "5555")
        && !in_list(image, BROWSERS)
    {
        out.push(hit(
            "WIN-SYS-NET-033",
            Severity::Medium,
            "Connection to a well-known attacker listener port",
            "대표 공격자 리스너 포트 접속",
            &dest,
        ));
    }
}

pub(super) fn dns_rules(c: &Ctx<'_>, out: &mut Vec<Hit>) {
    let image = base(&c.image);
    let query = field_lc(c.ev, &["QueryName"]);
    if !in_list(image, BROWSERS) && any(&query, TUNNEL_DOMAINS) {
        out.push(hit(
            "WIN-SYS-NET-033",
            Severity::Medium,
            "Non-browser process resolved a tunnel, dynamic-DNS, or paste service",
            "브라우저가 아닌 프로세스의 터널·동적 DNS·페이스트 서비스 조회",
            &query,
        ));
    }
}

pub(super) fn access_rules(c: &Ctx<'_>, out: &mut Vec<Hit>) {
    let source = field_lc(c.ev, &["SourceImage"]);
    let target = field_lc(c.ev, &["TargetImage"]);
    let granted = field_lc(c.ev, &["GrantedAccess"]);
    let trace = field_lc(c.ev, &["CallTrace"]);
    let full_access = granted.ends_with("1fffff") || granted.ends_with("1f3fff");
    let injection_mask =
        u32::from_str_radix(granted.trim_start_matches("0x"), 16).is_ok_and(|m| m & 0x2a == 0x2a);
    if !target.ends_with("\\lsass.exe")
        && !target.is_empty()
        && source != target
        && injection_mask
        && user_writable(&source)
    {
        out.push(hit(
            "WIN-PROC-INJECT-012",
            Severity::Medium,
            "Process opened with injection-capable rights from a user-writable location; execution not verified",
            "사용자 쓰기 가능 경로의 프로세스가 주입에 쓰일 수 있는 권한으로 접근했습니다. 실행 여부는 확인되지 않았습니다.",
            &c.target,
        ));
    }
    if target.ends_with("\\lsass.exe") {
        let known = matches!(
            granted.as_str(),
            "0x1010" | "0x1410" | "0x1438" | "0x143a" | "0x1fffff" | "0x1038" | "0x1f0fff"
        );
        let benign = any(&source, &["msmpeng.exe", "csrss.exe", "wininit.exe"]);
        if !known && !benign && (trace.contains("unknown") || any(&trace, &["dbghelp", "dbgcore"]))
        {
            out.push(hit(
                "WIN-SYS-CRED-028",
                Severity::High,
                "LSASS access from unbacked memory or a minidump library",
                "백업되지 않은 메모리·미니덤프 라이브러리에서 LSASS 접근",
                &c.target,
            ));
        }
    } else if user_writable(&source)
        && full_access
        && !injection_mask
        && target.contains("\\windows\\")
    {
        out.push(hit(
            "WIN-PROC-INJECT-012",
            Severity::Medium,
            "User-path process opened a system process with full access; execution not verified",
            "사용자 경로의 프로세스가 시스템 프로세스에 전체 권한으로 접근했습니다. 실행 여부는 확인되지 않았습니다.",
            &c.target,
        ));
    } else if user_writable(&source)
        && !in_list(base(&source), INSPECTION_TOOLS)
        && !source.contains("\\appdata\\local\\programs\\")
        && !source.contains("\\appdata\\local\\microsoft\\")
        && in_list(base(&target), TOKEN_SOURCE_TARGETS)
        && matches!(granted.as_str(), "0x1410" | "0x1400" | "0x1440" | "0x1450")
    {
        // Token-duplication UAC bypasses open an auto-elevated or high-integrity process with
        // query rights only; inspection tools do the same, so they are excluded by name.
        out.push(hit(
            "WIN-SYS-UAC-026",
            Severity::Medium,
            "User-path process opened a shell or elevated utility with token-query rights",
            "사용자 경로 프로세스가 셸·상승 유틸리티를 토큰 조회 권한으로 열기",
            &c.target,
        ));
    }
}

const INSPECTION_TOOLS: &[&str] = &[
    "procexp.exe",
    "procexp64.exe",
    "procmon.exe",
    "procmon64.exe",
    "processhacker.exe",
    "taskmgr.exe",
    "perfmon.exe",
    "autoruns.exe",
    "autoruns64.exe",
    "vmmap.exe",
    "handle.exe",
    "tcpview.exe",
];

const TOKEN_SOURCE_TARGETS: &[&str] = &[
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "taskmgr.exe",
    "mmc.exe",
    "winver.exe",
    "computerdefaults.exe",
    "fodhelper.exe",
    "eventvwr.exe",
    "sdclt.exe",
    "wusa.exe",
    "msconfig.exe",
];

pub(super) fn raw_access_rules(c: &Ctx<'_>, out: &mut Vec<Hit>) {
    if user_writable(&c.image) && c.target.contains("\\device\\harddiskvolume") {
        out.push(hit(
            "WIN-SYS-CRED-028",
            Severity::High,
            "Raw disk read by a user-path process (locked credential store copy)",
            "사용자 경로 프로세스의 디스크 원시 읽기 (잠금된 자격 증명 저장소 복사)",
            &c.image,
        ));
    }
}

pub(super) fn bits_rules(ev: &OnPremEvent, out: &mut Vec<Hit>) {
    let url = field_lc(ev, &["url", "Url"]);
    if url.is_empty() {
        return;
    }
    let vendor = any(
        &url,
        &[
            "microsoft.com",
            "windowsupdate.com",
            "msedge.net",
            "windows.net",
            "office.net",
            "office.com",
            "live.com",
            "azureedge.net",
            "dell.com",
            "hp.com",
            "lenovo.com",
            "sfx.ms",
            "gvt1.com",
            "gvt2.com",
            "google.com",
            "googleapis.com",
            "gstatic.com",
            "adobe.com",
            "mozilla.net",
            "mozilla.org",
            "nvidia.com",
            "intel.com",
            "dropbox.com",
            "dropboxstatic.com",
            "zoom.us",
        ],
    );
    // An unfamiliar HTTPS host serving data is routine; a bare address, plain HTTP, or an
    // executable or archive payload from an unfamiliar host is what BITS abuse looks like.
    let (scheme_rest, _) = url.split_once('?').unwrap_or((url.as_str(), ""));
    let host = scheme_rest
        .split("://")
        .nth(1)
        .and_then(|r| r.split(['/', ':']).next())
        .unwrap_or("");
    let bare_address = host.parse::<std::net::IpAddr>().is_ok();
    let payload = [
        ".exe", ".dll", ".ps1", ".bat", ".cmd", ".vbs", ".js", ".hta", ".msi", ".scr", ".jar",
        ".zip", ".7z", ".rar", ".iso",
    ]
    .iter()
    .any(|ext| scheme_rest.ends_with(ext));
    if !vendor && (bare_address || !url.starts_with("https://") || payload) {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::Medium,
            "BITS job transferring from a non-vendor URL",
            "비제조사 URL에서 전송하는 BITS 작업",
            &url,
        ));
    }
}
