//! Process-creation rules: lineage, command-line techniques, and per-tactic command checks.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::*;
use fdai_domain_core::indicator_digest;
use fdai_domain_core::subscription_security_shield::threat_signature_engine::indicator_digest::{
    contains_any_digest, equals_any_digest,
};

/// A Sysmon process-creation record whose version resource names no company, started from a
/// directory attackers stage tools in. Installer temp extractions and developer build output are
/// excluded because both routinely ship without a publisher.
fn unattributed_staging_binary(c: &Ctx<'_>) -> bool {
    let has_version_resource =
        !field_lc(c.ev, &["FileVersion", "OriginalFileName", "Product"]).is_empty();
    if !has_version_resource || !matches!(c.company.as_str(), "" | "?" | "-") {
        return false;
    }
    let img = c.image.as_str();
    let open_staging = any(
        img,
        &[
            "\\users\\public\\",
            "\\programdata\\",
            "\\perflogs\\",
            "\\windows\\temp\\",
        ],
    ) && !any(
        img,
        &[
            "\\programdata\\microsoft\\",
            "\\programdata\\package cache\\",
            "\\programdata\\chocolatey\\",
            "\\programdata\\docker",
        ],
    );
    let personal_staging = any(
        img,
        &["\\downloads\\", "\\desktop\\", "\\appdata\\local\\temp\\"],
    ) && !any(
        img,
        &[
            "\\bin\\debug\\",
            "\\bin\\release\\",
            "\\target\\debug\\",
            "\\target\\release\\",
        ],
    );
    (open_staging || personal_staging) && !img.ends_with(".tmp") && !img.contains(".tmp\\")
}

pub(super) fn process_rules(c: &Ctx<'_>, out: &mut Vec<Hit>) {
    let shown = base(&c.image);
    let renamed = !c.original.is_empty()
        && c.original != shown
        && (in_list(c.original.as_str(), SENSITIVE_ORIGINAL)
            || equals_any_digest(c.original.as_str(), SENSITIVE_ORIGINAL_DIGESTS))
        && !c.image.contains("\\winsxs\\")
        && !c.image.contains("\\servicing\\");
    if renamed {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "System utility running under a different file name (OriginalFileName mismatch)",
            "시스템 유틸리티가 다른 파일명으로 실행됨 (OriginalFileName 불일치)",
            &c.image,
        ));
    }
    let image = if renamed { c.original.as_str() } else { shown };
    let parent = base(&c.parent);
    let cmd = c.cmd.as_str();
    let is_shell = in_list(image, SHELLS);
    let img = c.image.as_str();

    if (in_list(parent, PROXY_PARENTS) || in_list(parent, ACCESSIBILITY))
        && matches!(image, "cmd.exe" | "powershell.exe" | "pwsh.exe")
        && !matches!(parent, "wmiprvse.exe" | "wsmprovhost.exe" | "winrshost.exe")
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Proxy-execution or accessibility binary spawned a shell",
            "프록시 실행·접근성 바이너리가 셸 실행",
            &c.image,
        ));
    }
    if in_list(parent, ACCESSIBILITY) && !in_list(image, ACCESSIBILITY) && !image.is_empty() {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Accessibility binary spawned an unexpected child (login-screen backdoor)",
            "접근성 바이너리가 비정상 하위 프로세스 실행 (로그인 화면 백도어)",
            &c.image,
        ));
    }
    if in_list(image, ACCESSIBILITY) && cmd.contains("/debug") {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Accessibility binary started with /debug (IFEO debugger hook)",
            "접근성 바이너리가 /debug로 시작됨 (IFEO 디버거 후킹)",
            &c.cmd,
        ));
    }
    // An event without a recorded command line says nothing about the arguments.
    if parent == "svchost.exe"
        && matches!(image, "cmd.exe" | "powershell.exe")
        && !cmd.trim().is_empty()
        && cmd.split_whitespace().count() <= 1
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Interactive shell with no arguments spawned by a service host",
            "서비스 호스트가 인자 없는 대화형 셸 실행",
            &c.image,
        ));
    }
    // The error-reporting host is launched by the service host that crashed; a crash of the Event
    // Log or firewall service is how remote exploits silence audit data or exposure controls.
    if image == "werfault.exe"
        && parent == "svchost.exe"
        && any(&c.parent_cmd, &["-s eventlog", "-s mpssvc"])
    {
        out.push(hit(
            "WIN-SYS-EVASION-029",
            Severity::High,
            "Event Log or firewall service crashed (error reporting launched for it)",
            "이벤트 로그 또는 방화벽 서비스 충돌 (오류 보고 실행됨)",
            &c.parent_cmd,
        ));
    }
    if parent == "dllhost.exe" && is_shell && any(&c.parent_cmd, ELEVATION_CLSIDS) {
        out.push(hit(
            "WIN-SYS-UAC-026",
            Severity::High,
            "Shell spawned from an elevated COM moniker host (UAC bypass)",
            "승격 COM 모니커 호스트에서 셸 실행 (UAC 우회)",
            &c.image,
        ));
    }
    if matches!(image, "plink.exe" | "ssh.exe" | "putty.exe") && has_tunnel_spec(cmd) {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::High,
            "SSH client creating a port-forwarding tunnel",
            "SSH 클라이언트가 포트 포워딩 터널 생성",
            &c.cmd,
        ));
    }
    if image == "mshta.exe" && cmd.contains("-embedding") {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::High,
            "Mshta launched by DCOM (remote HTA execution)",
            "DCOM이 Mshta 실행 (원격 HTA 실행)",
            &c.cmd,
        ));
    }
    if matches!(parent, "wsmprovhost.exe" | "winrshost.exe") && !is_shell && !image.is_empty() {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::Low,
            "Remote management host started a process (PowerShell remoting / WinRS)",
            "원격 관리 호스트가 프로세스 시작 (PowerShell 원격·WinRS)",
            &c.image,
        ));
    }
    if image == "attrib.exe"
        && cmd.contains(" +h")
        && [".exe", ".dll", ".ps1", ".bat", ".vbs"]
            .iter()
            .any(|e| cmd.contains(e))
    {
        out.push(hit(
            "WIN-SYS-EVASION-029",
            Severity::Medium,
            "Executable or script hidden with attrib",
            "attrib로 실행 파일·스크립트 숨김",
            &c.cmd,
        ));
    }
    if image == "wusa.exe" && cmd.contains("/extract") {
        out.push(hit(
            "WIN-SYS-UAC-026",
            Severity::High,
            "Wusa extraction into a protected path (UAC bypass primitive)",
            "Wusa가 보호 경로로 압축 해제 (UAC 우회 기법)",
            &c.cmd,
        ));
    }
    if user_writable(img) && is_os_component_description(&c.description, &c.company) {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Windows component running from a user-writable path (masquerading copy)",
            "Windows 구성 요소가 사용자 쓰기 경로에서 실행됨 (위장 사본)",
            &c.image,
        ));
    }
    if img.contains("\\\\tsclient\\") || cmd.contains("\\\\tsclient\\") {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::Medium,
            "Process started from an RDP-redirected client drive (tool delivered over RDP)",
            "RDP 리디렉션된 클라이언트 드라이브에서 프로세스 실행 (RDP로 전달된 도구)",
            &c.image,
        ));
    }
    if unattributed_staging_binary(c) {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::Medium,
            "Executable with no publisher information started from a staging path",
            "게시자 정보가 없는 실행 파일이 스테이징 경로에서 실행됨",
            &c.image,
        ));
    }
    if image == "wuauclt.exe" && cmd.contains("/updatedeploymentprovider") {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Wuauclt update-provider DLL proxy execution",
            "Wuauclt 업데이트 공급자 DLL 프록시 실행",
            &c.cmd,
        ));
    }
    if image == "vshadow.exe" && cmd.contains("-exec") {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Vshadow command execution",
            "Vshadow 명령 실행",
            &c.cmd,
        ));
    }
    if image == "explorer.exe"
        && cmd.contains("/root,")
        && executable_ext(cmd.trim_end_matches('"'))
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Explorer launched a program through /root",
            "Explorer가 /root로 프로그램 실행",
            &c.cmd,
        ));
    }
    if image == "desktopimgdownldr.exe" && cmd.contains("/lockscreenurl:") {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Desktopimgdownldr file download",
            "Desktopimgdownldr 파일 다운로드",
            &c.cmd,
        ));
    }
    if image == "rundll32.exe"
        && any(
            cmd,
            &[
                "zipfldr.dll,routethecall",
                "advpack.dll,registerocx",
                "advpack.dll,launchinfsection",
                "ieadvpack.dll",
                "pcwutl.dll,launchapplication",
                "setupapi.dll,installhinfsection",
                "url.dll,fileprotocolhandler",
                "shell32.dll,shellexec_rundll",
            ],
        )
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Rundll32 export that launches a program (LOLBAS)",
            "프로그램을 실행하는 Rundll32 내보내기 함수 (LOLBAS)",
            &c.cmd,
        ));
    }
    if image == "regsvr32.exe" && cmd.contains("/i:") && any(cmd, &["http://", "https://", "\\\\"])
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Regsvr32 scriptlet loaded from a remote location",
            "원격 위치의 Regsvr32 스크립틀릿 로드",
            &c.cmd,
        ));
    }
    if in_list(parent, OFFICE_PARENTS)
        && (is_shell || any(image, &["certutil.exe", "bitsadmin.exe"]))
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Document application spawned a shell or downloader",
            "문서 응용 프로그램이 셸·다운로더 실행",
            &c.image,
        ));
    }
    // The spooler registers printer-driver DLLs through regsvr32 during driver installation.
    let spooler_driver_registration = parent == "spoolsv.exe"
        && image == "regsvr32.exe"
        && (cmd.is_empty() || !(any(cmd, &["http", "/i:", "/i ", "scrobj"]) || user_writable(cmd)));
    if is_shell
        && in_list(parent, &["spoolsv.exe", "sqlservr.exe", "lsass.exe"])
        && !spooler_driver_registration
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Service process spawned a shell (spooler / SQL / LSASS child)",
            "서비스 프로세스가 셸 실행 (스풀러·SQL·LSASS 하위)",
            &c.image,
        ));
    }
    if is_shell
        && in_list(
            parent,
            &["wmiprvse.exe", "wsmprovhost.exe", "winrshost.exe"],
        )
    {
        out.push(hit(
            "WIN-SYS-LATERAL-031",
            Severity::High,
            "Remote WMI/WinRM provider spawned a shell",
            "원격 WMI·WinRM 제공자가 셸 실행",
            &c.image,
        ));
    }
    if in_list(parent, AUTO_ELEVATE) && (is_shell || user_writable(img)) {
        out.push(hit(
            "WIN-SYS-UAC-026",
            Severity::High,
            "Auto-elevated binary spawned a shell or user-path image (UAC bypass)",
            "자동 승격 바이너리가 셸·사용자 경로 이미지 실행 (UAC 우회)",
            &c.image,
        ));
    }
    if image == "cmstp.exe"
        && any(cmd, &[" /s", " /ns", " /au"])
        && (cmd.contains(".inf") || user_writable(cmd))
    {
        out.push(hit(
            "WIN-SYS-UAC-026",
            Severity::High,
            "CMSTP INF execution (UAC bypass / proxy execution)",
            "CMSTP INF 실행 (UAC 우회·프록시 실행)",
            &c.cmd,
        ));
    }
    if parent == "winlogon.exe" && is_shell {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Shell launched by Winlogon (login-screen accessibility backdoor)",
            "Winlogon이 셸 실행 (로그인 화면 접근성 백도어)",
            &c.image,
        ));
    }
    if parent == "smss.exe"
        && !in_list(
            image,
            &[
                "autochk.exe",
                "csrss.exe",
                "wininit.exe",
                "winlogon.exe",
                "smss.exe",
                "autocheck.exe",
                "setupcl.exe",
            ],
        )
        && !image.is_empty()
    {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Unexpected process started by the Session Manager (BootExecute persistence)",
            "세션 관리자가 비정상 프로세스 시작 (BootExecute 지속성)",
            &c.image,
        ));
    }
    let user = field_lc(c.ev, &["User"]);
    if is_shell && user.contains("system") && user_writable(&c.parent) {
        out.push(hit(
            "WIN-SYS-UAC-026",
            Severity::High,
            "SYSTEM shell spawned by a user-path process (privilege escalation)",
            "사용자 경로 프로세스가 SYSTEM 셸 실행 (권한 상승)",
            &c.parent,
        ));
    }

    if matches!(image, "powershell.exe" | "pwsh.exe") {
        let hidden = any(cmd, &["-w hidden", "-windowstyle hidden", "-win hidden"]);
        let bypass = any(
            cmd,
            &["-ep bypass", "-executionpolicy bypass", "-exec bypass"],
        );
        if has_encoded_flag(cmd) && (hidden || bypass || any(cmd, &["-nop", "-noprofile"])) {
            out.push(hit(
                "WIN-SYS-EXEC-025",
                Severity::High,
                "Encoded PowerShell with evasion flags",
                "회피 옵션이 있는 인코딩 PowerShell",
                &c.cmd,
            ));
        } else if hidden && bypass {
            out.push(hit(
                "WIN-SYS-EXEC-025",
                Severity::Medium,
                "Hidden PowerShell with execution-policy bypass",
                "실행 정책 우회 숨김 PowerShell",
                &c.cmd,
            ));
        }
    }
    if any(image, &["wscript.exe", "cscript.exe", "mshta.exe"])
        && user_writable(cmd)
        && any(cmd, &[".js", ".jse", ".vbs", ".vbe", ".hta", ".wsf"])
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::Medium,
            "Script host running a script from a user-writable path",
            "사용자 쓰기 경로 스크립트를 실행하는 스크립트 호스트",
            &c.cmd,
        ));
    }
    if image == "msiexec.exe"
        && any(cmd, &["http://", "https://", "\\\\"])
        && any(cmd, &[" /i", " /q", "-i ", "-q"])
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "MSI installed from a remote location",
            "원격 위치의 MSI 설치",
            &c.cmd,
        ));
    }
    let dev_project = any(
        cmd,
        &[
            "\\source\\",
            "\\repos\\",
            "\\projects\\",
            "\\src\\",
            "\\dev\\",
        ],
    ) || in_list(
        parent,
        &[
            "devenv.exe",
            "code.exe",
            "rider64.exe",
            "dotnet.exe",
            "msbuild.exe",
            "vbcscompiler.exe",
        ],
    );
    if image == "msbuild.exe"
        && user_writable(cmd)
        && !dev_project
        && any(cmd, &[".xml", ".proj", ".csproj", ".targets"])
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "MSBuild inline-task execution from a user path",
            "사용자 경로의 MSBuild 인라인 작업 실행",
            &c.cmd,
        ));
    }
    if any(image, &["installutil.exe", "regasm.exe", "regsvcs.exe"]) && user_writable(cmd) {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            ".NET proxy execution of a user-path assembly",
            "사용자 경로 어셈블리의 .NET 프록시 실행",
            &c.cmd,
        ));
    }
    if (image == "rundll32.exe" || image == "regsvr32.exe")
        && user_writable(cmd)
        && cmd.contains(".dll")
    {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Proxy execution of a DLL from a user-writable path",
            "사용자 쓰기 경로 DLL의 프록시 실행",
            &c.cmd,
        ));
    }
    if image == "regsvr32.exe" && cmd.contains("scrobj.dll") {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "Regsvr32 scriptlet execution (Squiblydoo)",
            "Regsvr32 스크립틀릿 실행 (Squiblydoo)",
            &c.cmd,
        ));
    }
    if image == "wmic.exe" && any(cmd, &["/format:http", "/format:\\\\", ".xsl"]) {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "WMIC remote XSL script execution (Squiblytwo)",
            "WMIC 원격 XSL 스크립트 실행 (Squiblytwo)",
            &c.cmd,
        ));
    }
    if image == "odbcconf.exe" && any(cmd, &["regsvr", "-a {", "/a {"]) {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "ODBCCONF DLL registration proxy execution",
            "ODBCCONF DLL 등록 프록시 실행",
            &c.cmd,
        ));
    }
    if image == "mavinject.exe" && cmd.contains("/injectrunning") {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::High,
            "MavInject DLL injection",
            "MavInject DLL 인젝션",
            &c.cmd,
        ));
    }
    if image == "forfiles.exe" && cmd.contains("/c") && any(cmd, &["cmd", "powershell"]) {
        out.push(hit(
            "WIN-SYS-EXEC-025",
            Severity::Medium,
            "Forfiles command proxy execution",
            "Forfiles 명령 프록시 실행",
            &c.cmd,
        ));
    }
    if image == "cmd.exe" && cmd.contains("\\\\.\\pipe\\") && any(cmd, &["echo", ">"]) {
        out.push(hit(
            "WIN-SYS-UAC-026",
            Severity::High,
            "Shell writing to a named pipe (getsystem-style impersonation)",
            "셸이 네임드 파이프에 기록 (getsystem 방식 위장)",
            &c.cmd,
        ));
    }

    persistence_commands(c, image, out);
    credential_commands(c, image, out);
    evasion_commands(c, image, out);
    discovery_commands(c, image, out);
    lateral_commands(c, image, out);
}

fn routine_discord_autorun(cmd: &str) -> bool {
    let cmd = cmd.to_ascii_lowercase();
    let Some((key, value)) = cmd.split_once(" /v ") else {
        return false;
    };
    let Some((_, key)) = key.split_once(" add ") else {
        return false;
    };
    if ![
        "hkcu\\software\\microsoft\\windows\\currentversion\\run",
        "hkey_current_user\\software\\microsoft\\windows\\currentversion\\run",
    ]
    .iter()
    .any(|k| key.trim() == *k)
    {
        return false;
    }
    let Some((name, data)) = value.split_once(" /d ") else {
        return false;
    };
    if name.trim() != "discord" {
        return false;
    }
    let data = data.trim();
    let data = data.strip_suffix(" /f").unwrap_or(data).trim();
    let Some((path, args)) = data.split_once(" --processstart ") else {
        return false;
    };
    if args.trim_matches('"') != "discord.exe" {
        return false;
    }
    let Some(path) = path.trim_matches('"').strip_prefix("c:\\users\\") else {
        return false;
    };
    let Some((user, rest)) = path.split_once('\\') else {
        return false;
    };
    !user.is_empty() && user != "." && user != ".." && rest == "appdata\\local\\discord\\update.exe"
}

fn persistence_commands(c: &Ctx<'_>, image: &str, out: &mut Vec<Hit>) {
    let cmd = c.cmd.as_str();
    if matches!(image, "net.exe" | "net1.exe") && cmd.contains(" user ") && cmd.contains(" /add") {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Local or domain account created from the command line",
            "명령줄로 로컬·도메인 계정 생성",
            &c.cmd,
        ));
    }
    if matches!(image, "net.exe" | "net1.exe")
        && cmd.contains(" localgroup ")
        && cmd.contains("administrators")
        && cmd.contains(" /add")
    {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Account added to the local Administrators group",
            "로컬 Administrators 그룹에 계정 추가",
            &c.cmd,
        ));
    }
    if image == "sc.exe"
        && cmd.contains(" create")
        && cmd.contains("binpath")
        && (any(
            cmd,
            &["cmd", "powershell", "%comspec%", "rundll32", "mshta"],
        ) || user_writable(cmd))
    {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Service created with a shell or user-path binary",
            "셸·사용자 경로 바이너리로 서비스 생성",
            &c.cmd,
        ));
    }
    if image == "schtasks.exe"
        && cmd.contains("/create")
        && cmd.contains("/xml")
        && user_writable(cmd)
    {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "Scheduled task imported from an XML file in a user-writable path",
            "사용자 쓰기 경로의 XML에서 예약 작업 가져오기",
            &c.cmd,
        ));
    }
    if image == "schtasks.exe" && cmd.contains("/create") {
        let payload = any(
            cmd,
            &[
                "powershell",
                "cmd /c",
                "cmd.exe /c",
                "wscript",
                "cscript",
                "mshta",
                "rundll32",
                "regsvr32",
                "http://",
                "https://",
            ],
        ) || user_writable(cmd);
        if payload
            && (cmd.contains("/ru system")
                || cmd.contains("/s ")
                || cmd.contains("/sc onlogon")
                || cmd.contains("/sc onstart")
                || cmd.contains("/sc minute"))
        {
            out.push(hit(
                "WIN-SYS-PERSIST-027",
                Severity::High,
                "Scheduled task created to run a script or user-path payload",
                "스크립트·사용자 경로 페이로드를 실행하는 예약 작업 생성",
                &c.cmd,
            ));
        }
    }
    if image == "bitsadmin.exe" && any(cmd, &["/setnotifycmdline", "/addfile"]) {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::High,
            "BITS job with a notify command or file transfer",
            "알림 명령·파일 전송이 있는 BITS 작업",
            &c.cmd,
        ));
    }
    if image == "reg.exe" && any(cmd, &[" add ", " import "]) {
        if any(
            cmd,
            &[
                "\\currentversion\\run",
                "\\image file execution options",
                "\\userinitmprlogonscript",
                "\\appinit_dlls",
                "\\silentprocessexit",
                "\\command processor",
                "\\active setup\\installed components",
            ],
        ) && !routine_discord_autorun(cmd)
        {
            out.push(hit(
                "WIN-SYS-PERSIST-027",
                Severity::High,
                "Autorun / IFEO registry value written with reg.exe",
                "reg.exe로 자동 실행·IFEO 레지스트리 값 기록",
                &c.cmd,
            ));
        }
        if any(
            cmd,
            &[
                "ms-settings\\shell\\open\\command",
                "mscfile\\shell\\open\\command",
                "exefile\\shell\\open\\command",
                "\\app paths\\control.exe",
                "\\environment /v windir",
                "\\environment /v systemroot",
            ],
        ) {
            out.push(hit(
                "WIN-SYS-UAC-026",
                Severity::High,
                "UAC-bypass registry hijack written with reg.exe",
                "reg.exe로 UAC 우회 레지스트리 하이재킹 기록",
                &c.cmd,
            ));
        }
    }
    if image == "netsh.exe" && any(cmd, &["add helper", "portproxy add"]) {
        out.push(hit(
            "WIN-SYS-PERSIST-027",
            Severity::Medium,
            "Netsh helper DLL or port proxy configured",
            "Netsh 헬퍼 DLL·포트 프록시 설정",
            &c.cmd,
        ));
    }
}

fn credential_commands(c: &Ctx<'_>, image: &str, out: &mut Vec<Hit>) {
    let cmd = c.cmd.as_str();
    let dumper = |t: &'static str, ko: &'static str| {
        hit("WIN-SYS-CRED-028", Severity::Critical, t, ko, &c.cmd)
    };
    if image == "reg.exe"
        && cmd.contains(" save ")
        && any(
            cmd,
            &[
                "hklm\\sam",
                "hklm\\security",
                "hklm\\system",
                "hkey_local_machine\\sam",
            ],
        )
    {
        out.push(dumper(
            "Registry hive export (SAM / SECURITY / SYSTEM)",
            "레지스트리 하이브 내보내기 (SAM·SECURITY·SYSTEM)",
        ));
    }
    if image == "ntdsutil.exe" && any(cmd, &["ifm", "ac i ntds", "create full"]) {
        out.push(dumper(
            "NTDS snapshot extraction with ntdsutil",
            "ntdsutil로 NTDS 스냅샷 추출",
        ));
    }
    if image == "esentutl.exe" && cmd.contains("/vss") {
        out.push(dumper(
            "Locked database copy through VSS (esentutl)",
            "VSS를 통한 잠금 DB 복사 (esentutl)",
        ));
    }
    if image == "diskshadow.exe" && any(cmd, &["/s ", "-s ", "expose"]) {
        out.push(dumper(
            "Diskshadow script or shadow-copy exposure",
            "Diskshadow 스크립트·섀도 복사본 노출",
        ));
    }
    if any(image, &["procdump.exe", "procdump64.exe", "sqldumper.exe"]) && cmd.contains("lsass") {
        out.push(dumper(
            "LSASS memory dump utility",
            "LSASS 메모리 덤프 도구",
        ));
    }
    if contains_any_digest(
        cmd,
        &[
            indicator_digest!("sekurlsa::"),
            indicator_digest!("lsadump::"),
            indicator_digest!("privilege::debug"),
            indicator_digest!("kerberos::golden"),
            indicator_digest!("invoke-mimikatz"),
            indicator_digest!("mimikatz"),
        ],
    ) {
        out.push(dumper(
            "LSASS credential-dumping module command (T1003.001)",
            "LSASS 자격 증명 덤프 모듈 명령 (T1003.001)",
        ));
    }
    if image == "reg.exe" && cmd.contains("uselogoncredential") && any(cmd, &["/d 1", "/d 0x1"]) {
        out.push(dumper(
            "WDigest clear-text credential caching enabled",
            "WDigest 평문 자격 증명 캐싱 활성화",
        ));
    }
}

fn evasion_commands(c: &Ctx<'_>, image: &str, out: &mut Vec<Hit>) {
    let cmd = c.cmd.as_str();
    let evade = |t: &'static str, ko: &'static str| {
        hit("WIN-SYS-EVASION-029", Severity::High, t, ko, &c.cmd)
    };
    if image == "netsh.exe"
        && cmd.contains("advfirewall")
        && any(
            cmd,
            &[
                "state off",
                "set allprofiles state off",
                "set currentprofile state off",
            ],
        )
    {
        out.push(evade("Windows firewall disabled", "Windows 방화벽 해제"));
    }
    if image == "bcdedit.exe"
        && any(
            cmd,
            &[
                "testsigning on",
                "nointegritychecks on",
                "loadoptions ddisable_integrity_checks",
            ],
        )
    {
        out.push(evade(
            "Boot integrity checks disabled (bcdedit)",
            "부팅 무결성 검사 해제 (bcdedit)",
        ));
    }
    if image == "reg.exe"
        && any(
            cmd,
            &[
                "disableantispyware",
                "disablerealtimemonitoring",
                "disablebehaviormonitoring",
            ],
        )
        && any(cmd, &["/d 1", "/d 0x1"])
    {
        out.push(evade(
            "Defender protection disabled through the registry",
            "레지스트리로 Defender 보호 해제",
        ));
    }
    if matches!(image, "sc.exe" | "net.exe" | "net1.exe")
        && any(
            cmd,
            &[
                " stop windefend",
                " config windefend",
                " stop sense",
                " stop sysmon",
                " stop eventlog",
            ],
        )
    {
        out.push(evade(
            "Security service stopped or reconfigured",
            "보안 서비스 중지·재구성",
        ));
    }
}

fn discovery_commands(c: &Ctx<'_>, image: &str, out: &mut Vec<Hit>) {
    let cmd = c.cmd.as_str();
    let recon =
        |t: &'static str, ko: &'static str| hit("WIN-SYS-DISC-030", Severity::Low, t, ko, &c.cmd);
    let admin_group = any(
        cmd,
        &[
            "domain admins",
            "enterprise admins",
            "schema admins",
            "backup operators",
        ],
    );
    if matches!(image, "net.exe" | "net1.exe") && admin_group {
        out.push(recon("Privileged group enumeration", "권한 그룹 열거"));
    }
    if image == "nltest.exe"
        && any(
            cmd,
            &[
                "/domain_trusts",
                "/dclist",
                "/trusted_domains",
                "/all_trusts",
            ],
        )
    {
        out.push(recon(
            "Domain trust / controller enumeration (nltest)",
            "도메인 트러스트·컨트롤러 열거 (nltest)",
        ));
    }
    if any(
        image,
        &[
            "dsquery.exe",
            "adfind.exe",
            "csvde.exe",
            "ldifde.exe",
            "sharphound.exe",
        ],
    ) {
        out.push(recon("Directory enumeration tool", "디렉터리 열거 도구"));
    }
    if image == "setspn.exe" && any(cmd, &[" -t", " -q", " -l", " /q"]) {
        out.push(recon("SPN enumeration", "SPN 열거"));
    }
    if image == "whoami.exe" && any(cmd, &["/priv", "/all", "/groups"]) {
        out.push(recon(
            "Privilege and group enumeration (whoami)",
            "권한·그룹 열거 (whoami)",
        ));
    }
    if image == "cmdkey.exe" && cmd.contains("/list") {
        out.push(recon("Stored credential listing", "저장된 자격 증명 조회"));
    }
}

fn lateral_commands(c: &Ctx<'_>, image: &str, out: &mut Vec<Hit>) {
    let cmd = c.cmd.as_str();
    let lateral = |sev: Severity, t: &'static str, ko: &'static str| {
        hit("WIN-SYS-LATERAL-031", sev, t, ko, &c.cmd)
    };
    if any(
        image,
        &[
            "psexec.exe",
            "psexec64.exe",
            "paexec.exe",
            "remcom.exe",
            "csexec.exe",
            "psexesvc.exe",
        ],
    ) {
        out.push(lateral(
            Severity::High,
            "Remote execution service binary",
            "원격 실행 서비스 바이너리",
        ));
    }
    let admin_share = ["\\\\127.0.0.1\\", "\\\\localhost\\", "\\admin$\\", "\\c$\\"];
    if matches!(image, "cmd.exe" | "powershell.exe")
        && any(cmd, &admin_share)
        && any(cmd, &["echo", "copy", "xcopy", "move", "/q /c"])
    {
        out.push(lateral(
            Severity::High,
            "Command execution through an administrative share",
            "관리 공유를 통한 명령 실행",
        ));
    }
    if image == "winrs.exe" && cmd.contains("-r:") {
        out.push(lateral(
            Severity::High,
            "Remote command through WinRS",
            "WinRS 원격 명령",
        ));
    }
    if image == "wmic.exe" && cmd.contains("/node:") {
        out.push(lateral(
            Severity::Medium,
            "WMIC remote node command",
            "WMIC 원격 노드 명령",
        ));
    }
    if matches!(image, "schtasks.exe" | "sc.exe")
        && cmd.contains(" \\\\")
        && any(cmd, &["/create", " create"])
    {
        out.push(lateral(
            Severity::High,
            "Remote scheduled task or service creation",
            "원격 예약 작업·서비스 생성",
        ));
    }
}
