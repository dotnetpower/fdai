//! Plain-language guides, supported log domain specs, attack pattern explanations,
//! multi-stage correlation chains, consistency criteria, and four-state classification notes.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use crate::model::LogDomain;
use crate::rules_catalog::RuleSpec;

/// Specification for each of the 11 supported on-premises log domains.
#[derive(Clone, Copy, Debug)]
pub struct LogDomainGuide {
    pub domain: LogDomain,
    pub since_version: &'static str,
    pub since_date: &'static str,
    pub short_tag: &'static str,
    pub title_ko: &'static str,
    pub title_en: &'static str,
    pub plain_summary_ko: &'static str,
    pub plain_summary_en: &'static str,
    pub formats: &'static str,
    pub sample_paths: &'static str,
    pub catches_ko: &'static str,
    pub catches_en: &'static str,
    pub tip_ko: &'static str,
    pub tip_en: &'static str,
}

pub const LOG_DOMAIN_GUIDES: &[LogDomainGuide] = &[
    LogDomainGuide {
        domain: LogDomain::ActiveDirectory,
        since_version: "0.1.0",
        since_date: "2026-12-17",
        short_tag: "AD / ADCS",
        title_ko: "Active Directory · 인증서 서버(ADCS)",
        title_en: "Active Directory & ADCS",
        plain_summary_ko: "사내 계정 로그인, Kerberos 인증 티켓 발급, 그룹 권한 변경, 도메인 복제, 인증서 발급 내역이 기록되는 도메인 컨트롤러 로그입니다.",
        plain_summary_en: "Domain Controller logs recording user sign-ins, Kerberos ticket grants, group privilege changes, directory replication, and ADCS certificate issuance.",
        formats: "Security.evtx, Directory Service.evtx, ADCS Event XML/CSV (4624/4662/4768/4769/4886/4887/5136)",
        sample_paths: r"C:\Windows\System32\winevt\Logs\Security.evtx",
        catches_ko: "비인가 디렉터리 복제(DCSync), 약한 암호화(RC4) 서비스 티켓 대량 요청(Kerberoasting), 위조 티켓 사용(Golden/Silver Ticket), 인증서 템플릿 악용(ADCS), 비인가 관리자 계정 추가",
        catches_en: "Unauthorized directory replication (DCSync), RC4 service ticket harvesting (Kerberoasting), forged Kerberos tickets, ADCS template abuse, unauthorized admin group additions",
        tip_ko: "도메인 컨트롤러가 여러 대(DC01, DC02 등)라면 각 서버의 Security.evtx를 한 폴더에 함께 넣어 분석하면 계정 이동 경로를 이어서 확인할 수 있습니다.",
        tip_en: "Include Security.evtx from all Domain Controllers in the same run so cross-DC authentication hops can be correlated.",
    },
    LogDomainGuide {
        domain: LogDomain::WindowsEvent,
        since_version: "0.1.0",
        since_date: "2026-12-17",
        short_tag: "Windows",
        title_ko: "Windows 서버 · 엔드포인트 이벤트 로그",
        title_en: "Windows Server & Endpoint Event Logs",
        plain_summary_ko: "서버에서 실행된 프로그램, PowerShell 스크립트, 새로 등록된 서비스·예약 작업, 보안 기능 중지 및 로그 삭제 기록을 담고 있습니다.",
        plain_summary_en: "Host-level execution logs covering process creation, PowerShell scripts, scheduled tasks, service installs, security feature changes, and event log clearing.",
        formats: ".evtx(이진), Event Viewer XML/CSV(UTF-8/UTF-16/CP949), Sysmon, PowerShell Operational",
        sample_paths: r"C:\Windows\System32\winevt\Logs\{Security,System,Microsoft-Windows-PowerShell%4Operational,Microsoft-Windows-Sysmon%4Operational}.evtx",
        catches_ko: "인코딩된 PowerShell 명령 실행, LSASS 메모리 자격증명 접근, 백신·방화벽 중지, 볼륨 섀도 복사본(백업) 삭제, 보안 이벤트 로그 삭제(1102/104)",
        catches_en: "Encoded PowerShell execution, LSASS credential access, antivirus/firewall disabling, shadow copy deletion, event log clearing (1102/104)",
        tip_ko: "PowerShell Operational 및 Sysmon 로그를 함께 수집하면 인코딩된 명령어의 원문과 부모-자식 프로세스 관계를 함께 확인할 수 있습니다.",
        tip_en: "Including PowerShell Operational and Sysmon logs provides decoded script context and parent-child process lineage.",
    },
    LogDomainGuide {
        domain: LogDomain::ExchangeServer,
        since_version: "0.1.0",
        since_date: "2026-12-17",
        short_tag: "Exchange",
        title_ko: "Exchange Server 메일 서버 로그",
        title_en: "Exchange Server Logs",
        plain_summary_ko: "외부에 노출된 웹메일(OWA), 관리 페이지(ECP), EWS, 원격 PowerShell 및 메일 송수신(SMTP) 요청 기록입니다.",
        plain_summary_en: "HTTPProxy, OWA, ECP, EWS, PowerShell virtual directory, and SMTP transport logs for Exchange Server 2010 through Subscription Edition.",
        formats: "Exchange HTTPProxy CSV, OWA/ECP/EWS/Autodiscover/PowerShell CSV, SMTP Receive/Send 로그",
        sample_paths: r"C:\Program Files\Microsoft\Exchange Server\V15\Logging\HttpProxy\{Owa,Ecp,Ews,Autodiscover,PowerShell}\*.log",
        catches_ko: "Exchange 취약점(ProxyLogon·ProxyShell·ProxyNotShell) 악용 시도, OWA/ECP 경로 웹셸 접근, 외부 자동 전달 규칙 생성, 대량 사서함 내보내기",
        catches_en: "ProxyLogon/ProxyShell/ProxyNotShell exploit requests, OWA/ECP web shell activity, external inbox forwarding rules, bulk mailbox exports",
        tip_ko: "Exchange 앞단 IIS W3C 로그와 함께 분석하면 외부 IP 요청부터 내부 Windows 서버 실행까지의 연결 여부를 확인할 수 있습니다.",
        tip_en: "Analyze together with front-end IIS W3C logs to trace external client requests through to internal host events.",
    },
    LogDomainGuide {
        domain: LogDomain::IisW3c,
        since_version: "0.1.0",
        since_date: "2026-12-17",
        short_tag: "IIS / Web",
        title_ko: "IIS · Apache · Nginx 웹 서버 접속 로그",
        title_en: "IIS / Apache / Nginx Web Access Logs",
        plain_summary_ko: "웹 서버로 들어온 요청 IP, 호출 경로(URL), HTTP 메서드, 응답 상태 코드(200/403/404/500), 전송 바이트 수, User-Agent를 기록합니다.",
        plain_summary_en: "Web access logs recording client IP (including X-Forwarded-For), URI path, HTTP method, response status code, bytes transferred, and User-Agent.",
        formats: "IIS W3C(IIS 6~10, X-Forwarded-For 지원), Apache/Nginx Combined Access Log, JSONL",
        sample_paths: r"C:\inetpub\logs\LogFiles\W3SVC*\u_ex*.log  |  /var/log/nginx/access.log",
        catches_ko: "웹셸(.aspx/.jsp/.php) 업로드 및 실행, SQL 인젝션, 상위 디렉터리 탐색(../), 404 스캔 이후 200 정상 응답으로 이어지는 침투 전환",
        catches_en: "Web shell upload and execution, SQL injection, path traversal, and transition from 4xx scanning to 2xx execution responses",
        tip_ko: "차단된 404 단순 스캔과 실제 200 응답으로 실행된 요청을 구분해 우선순위를 정리합니다.",
        tip_en: "Separates blocked 404 scans from requests that returned 200 responses or correlated with host alerts.",
    },
    LogDomainGuide {
        domain: LogDomain::HttpErr,
        since_version: "0.1.0",
        since_date: "2026-12-17",
        short_tag: "HTTPERR",
        title_ko: "Windows HTTP.sys 커널 오류 로그",
        title_en: "Windows HTTP.sys Kernel Error Logs",
        plain_summary_ko: "요청이 IIS 애플리케이션에 전달되기 전, Windows 커널 계층(HTTP.sys)에서 거부되거나 끊긴 연결과 프로토콜 오류 기록입니다.",
        plain_summary_en: "Kernel-level HTTP.sys connection drops, malformed protocol requests, and application pool queue error logs.",
        formats: "HTTPERR W3C 텍스트 로그(httperr*.log)",
        sample_paths: r"C:\Windows\System32\LogFiles\HTTPERR\httperr*.log",
        catches_ko: "HTTP.sys 프로토콜 취약점 악용 시도, 비정상 헤더 대량 전송, 서비스 거부(DoS)성 연결 폭주",
        catches_en: "HTTP.sys kernel exploit probes, malformed header bursts, and abnormal connection floods",
        tip_ko: "일반 운영 중 흔히 발생하는 단발성 Connection_Dropped 기록은 공격 경보와 분리해 표시합니다.",
        tip_en: "Routine isolated Connection_Dropped entries are filtered separately from exploit patterns.",
    },
    LogDomainGuide {
        domain: LogDomain::LinuxSystem,
        since_version: "0.1.1",
        since_date: "2026-12-17",
        short_tag: "Linux",
        title_ko: "Linux / UNIX 시스템 · 감사 로그",
        title_en: "Linux / UNIX System & Auditd Logs",
        plain_summary_ko: "리눅스 서버의 SSH 접속, sudo/su 관리자 권한 전환, cron 예약 작업 변경, auditd 시스템 호출 기록을 분석합니다.",
        plain_summary_en: "SSH authentication, sudo/su privilege elevation, cron job modifications, auditd syscall traces, and syslog messages.",
        formats: "auth.log, secure, audit.log(auditd), syslog, messages, cron, RFC3164/RFC5424",
        sample_paths: "/var/log/{auth.log,secure,syslog,audit/audit.log}",
        catches_ko: "SSH 반복 실패 후 로그인 성공, authorized_keys 키 추가, 리버스 셸 실행, 커널 모듈 적재, sudoers 설정 변경",
        catches_en: "SSH brute-force followed by login success, authorized_keys persistence, reverse shells, kernel module loads, sudoers tampering",
        tip_ko: "Windows 서버 로그와 함께 입력하면 Windows와 Linux 서버 간 계정·IP 이동 흐름을 같은 타임라인으로 확인합니다.",
        tip_en: "Combining Windows and Linux logs in one folder allows cross-OS lateral movement correlation.",
    },
    LogDomainGuide {
        domain: LogDomain::DatabaseAudit,
        since_version: "0.1.1",
        since_date: "2026-12-17",
        short_tag: "Database",
        title_ko: "데이터베이스 감사 · 오류 로그",
        title_en: "Database Audit & Error Logs",
        plain_summary_ko: "주요 RDBMS 및 NoSQL의 관리자 로그인 실패, 권한 부여, 운영체제 명령 실행 기능 활성화, 대량 데이터 추출 흔적을 확인합니다.",
        plain_summary_en: "Audit and error logs for MSSQL, PostgreSQL, MySQL/MariaDB, Oracle, Redis, and MongoDB.",
        formats: "MSSQL ERRORLOG/Audit, PostgreSQL, MySQL/MariaDB, Oracle Audit, Redis/MongoDB 로그",
        sample_paths: "ERRORLOG*, postgresql-*.log, mysql-error.log, audit.json",
        catches_ko: "MSSQL xp_cmdshell 활성화 및 OS 명령 실행, DB 계정 무차별 대입, sysadmin 권한 추가, 대량 백업·덤프 추출",
        catches_en: "MSSQL xp_cmdshell OS execution, credential brute-force, unauthorized sysadmin grants, bulk dump or backup export",
        tip_ko: "웹 애플리케이션과 연동된 DB라면 앞단 웹 서버 로그와 함께 분석해 유입 경로를 확인할 수 있습니다.",
        tip_en: "Pair with front-end web server logs to correlate application-layer attacks with database events.",
    },
    LogDomainGuide {
        domain: LogDomain::EdgeNetworkVpn,
        since_version: "0.1.1",
        since_date: "2026-12-17",
        short_tag: "VPN / FW",
        title_ko: "VPN · 방화벽 · DNS · 네트워크 로그",
        title_en: "VPN, Firewall, DNS & Network Logs",
        plain_summary_ko: "외부 경계 장비(VPN, 방화벽)의 접속 이력, 비정상 지역 이동 로그인, 주기적 외부 통신(비코닝), DNS 쿼리 이상을 확인합니다.",
        plain_summary_en: "Perimeter firewall, SSL-VPN, RADIUS/NPS, Windows Firewall, DNS debug logs, and Netstat connection snapshots.",
        formats: "CEF, LEEF, Syslog, Windows Firewall(pfirewall.log), DNS Debug, RADIUS/VPN, Netstat 스냅샷",
        sample_paths: r"C:\Windows\System32\LogFiles\Firewall\pfirewall.log  |  vpn-cef.log  |  dns.log",
        catches_ko: "VPN 계정 탈취 및 취약점 접근, 단시간 내 원거리 지역 동시 접속, 주기적 C2 통신, DNS 터널링, 내부 포트 스캔",
        catches_en: "SSL-VPN abuse, impossible travel logins, periodic beaconing, DNS tunneling, and internal port scans",
        tip_ko: "호스트 내부 로그가 삭제된 경우에도 방화벽·VPN 로그를 함께 넣으면 외부 통신 흔적을 교차 확인할 수 있습니다.",
        tip_en: "Firewall and VPN logs serve as independent corroborating records when host-side logs are missing or cleared.",
    },
    LogDomainGuide {
        domain: LogDomain::VirtualizationBackup,
        since_version: "0.1.1",
        since_date: "2026-12-17",
        short_tag: "ESXi / Backup",
        title_ko: "가상화(ESXi/Hyper-V) · 백업 · 관리 서버",
        title_en: "Virtualization (ESXi/Hyper-V), Backup & Management",
        plain_summary_ko: "가상 머신 호스트(ESXi, Hyper-V)와 백업 솔루션에서 발생하는 SSH 활성화, VM 강제 종료, 백업 저장소 삭제 작업을 감시합니다.",
        plain_summary_en: "VMware ESXi/vCenter, Hyper-V, Veeam/backup server logs, and centralized management server records.",
        formats: "ESXi hostd/vpxa/shell.log, Hyper-V EVTX, 백업 서버 감사 CSV/JSON/Syslog",
        sample_paths: "/var/log/{hostd.log,shell.log,auth.log}  |  Veeam/Backup audit logs",
        catches_ko: "비인가 ESXi SSH 활성화, 다수 VM 일괄 종료, 백업 저장소 삭제 및 보관 기간 단축, 중앙 관리 도구 악용",
        catches_en: "Unauthorized ESXi SSH enablement, bulk VM shutdown, backup repository deletion or retention reduction, management console abuse",
        tip_ko: "백업 삭제나 보관 주기 변경은 랜섬웨어 암호화 이전에 먼저 나타나는 경우가 많아 우선 확인 대상입니다.",
        tip_en: "Backup deletion or retention tampering often precedes ransomware encryption and should be reviewed early.",
    },
    LogDomainGuide {
        domain: LogDomain::ContainerCiCd,
        since_version: "0.1.1",
        since_date: "2026-12-17",
        short_tag: "K8s / CI-CD",
        title_ko: "Kubernetes · 컨테이너 · CI/CD · 시크릿 저장소",
        title_en: "Kubernetes, Containers, CI/CD & Secrets Vault",
        plain_summary_ko: "컨테이너 클러스터의 권한 변경, 특권 컨테이너 생성, 빌드 파이프라인 실행, 시크릿 저장소 대량 조회 기록을 분석합니다.",
        plain_summary_en: "Kubernetes API audit JSON, container runtime logs, CI/CD runner audits, and secrets vault audit streams.",
        formats: "K8s Audit JSONL, Docker/Containerd JSON, CI/CD Audit JSONL, Vault Audit JSON",
        sample_paths: "/var/log/kubernetes/audit.log  |  vault_audit.log",
        catches_ko: "특권(privileged) 컨테이너 생성, cluster-admin 권한 바인딩, CI/CD 시크릿 조회, 비밀키 저장소 일괄 열람",
        catches_en: "Privileged container creation, unauthorized cluster-admin binding, CI/CD secret access, bulk vault secret reads",
        tip_ko: "JSONL 형식의 감사 로그는 별도 변환 없이 그대로 폴더에 포함해 분석할 수 있습니다.",
        tip_en: "JSONL audit logs are recognized automatically without prior format conversion.",
    },
    LogDomainGuide {
        domain: LogDomain::GenericOnPrem,
        since_version: "0.1.0",
        since_date: "2026-12-17",
        short_tag: "General / Archive",
        title_ko: "일반 텍스트 · CSV · JSON 로그 및 압축 파일",
        title_en: "General Text / CSV / JSON Logs & Compressed Archives",
        plain_summary_ko: "정형화되지 않은 일반 서버 로그나 여러 서버에서 모아 압축한 아카이브(.zip, .gz, .tar, .tgz)를 압축 해제 없이 직접 읽어 분석합니다.",
        plain_summary_en: "Structured JSON/CSV, plain-text server logs, and compressed archives (.zip, .gz, .tar, .tgz) read directly in streaming mode.",
        formats: "JSON/JSONL, CSV, Plain Text, .zip, .gz, .tar, .tgz(읽기 전용 메모리 스트리밍)",
        sample_paths: r"C:\Incident_Logs\collected_servers.zip  |  stdin (-)",
        catches_ko: "오프라인 침해 지표(IoC) 대조, 난독화 문자열(고엔트로피), 주기적 연결 패턴, 로그 공백 확인",
        catches_en: "Offline IoC matching, high-entropy obfuscated strings, periodic communication intervals, and log gap checks",
        tip_ko: "여러 서버의 로그를 압축해 둔 파일은 풀지 않고 그대로 입력 경로로 지정하면 내부 파일을 자동 분류해 분석합니다.",
        tip_en: "Point directly to .zip or .tgz bundles without unpacking them to disk first.",
    },
];

/// Seven plain-language attack archetypes explaining what happens and what traces appear in logs.
#[derive(Clone, Copy, Debug)]
pub struct AttackTypeGuide {
    pub id: &'static str,
    pub stage_label: &'static str,
    pub title_ko: &'static str,
    pub title_en: &'static str,
    pub analogy_ko: &'static str,
    pub analogy_en: &'static str,
    pub how_it_happens_ko: &'static str,
    pub how_it_happens_en: &'static str,
    pub how_detected_ko: &'static str,
    pub how_detected_en: &'static str,
    pub log_sources: &'static str,
    pub representative_rules: &'static str,
}

pub const ATTACK_TYPE_GUIDES: &[AttackTypeGuide] = &[
    AttackTypeGuide {
        id: "atk-initial-web",
        stage_label: "유형 01 · 외부 접점 침투",
        title_ko: "웹 · 메일 서버 취약점 악용 및 웹셸 설치",
        title_en: "Web / Mail Server Exploitation & Web Shells",
        analogy_ko: "외부에 열려 있는 출입문(웹·메일 서버)의 틈을 통해 들어온 뒤, 언제든 다시 드나들 수 있는 작은 뒷문 파일(웹셸)을 남겨 두는 방식입니다.",
        analogy_en: "Entering through an exposed web or mail server flaw and leaving behind a small remote-control script (web shell) for repeat access.",
        how_it_happens_ko: "공격자가 인터넷에 공개된 Exchange(OWA/ECP)나 IIS·Apache·Nginx 서버를 탐색해 취약한 경로에 접근한 뒤, 원격 명령을 실행할 수 있는 스크립트 파일(.aspx/.jsp/.php)을 업로드하거나 호출합니다.",
        how_it_happens_en: "Attackers scan internet-facing Exchange or web servers, exploit vulnerable endpoints, and upload or invoke scripts (.aspx/.jsp/.php) to run host commands.",
        how_detected_ko: "차단된 404 스캔은 제외하고, 동일 IP가 탐색 이후 200 정상 응답으로 실행에 성공하거나 웹 서버 프로세스(w3wp.exe 등)가 cmd·PowerShell을 직접 실행하는 흐름을 연결해 탐지합니다.",
        how_detected_en: "Filters out deflected 404 scans and flags transitions from probes to 200 execution responses or web worker processes (e.g., w3wp.exe) spawning shells.",
        log_sources: "IIS W3C · Exchange HTTPProxy · HTTPERR · Windows Security/Sysmon",
        representative_rules: "EXCH-PROXYLOGON, IIS-WEBSHELL, CHAIN-001, CHAIN-005",
    },
    AttackTypeGuide {
        id: "atk-ad-masterkey",
        stage_label: "유형 02 · 중앙 인증 장악",
        title_ko: "Active Directory 자격증명 탈취 (DCSync · Kerberoasting · ADCS)",
        title_en: "Active Directory Credential Theft (DCSync, Kerberoasting, ADCS)",
        analogy_ko: "사내 출입증을 발급하는 중앙 관리소(도메인 컨트롤러) 권한을 노려 전 직원 계정의 암호 정보를 복사하거나, 취약한 양식으로 관리자 인증서를 발급받는 방식입니다.",
        analogy_en: "Targeting the central identity directory (Domain Controller) to replicate password hashes, harvest crackable service tickets, or enroll rogue admin certificates.",
        how_it_happens_ko: "내부 단말에 먼저 진입한 공격자가 디렉터리 복제 권한을 악용해 계정 암호 해시를 추출(DCSync)하거나, 구형 RC4 암호화 서비스 티켓을 대량 요청(Kerberoasting)하거나, 설정이 느슨한 인증서 템플릿(ADCS)으로 관리자 신분 인증서를 발급받습니다.",
        how_it_happens_en: "From an internal foothold, attackers abuse replication permissions (DCSync), request weak RC4 tickets (Kerberoasting), or enroll privileged certificates via permissive ADCS templates.",
        how_detected_ko: "정상 DC가 아닌 호스트의 복제 요청(Event 4662), RC4(0x17) 티켓 집중 요청(4769), 인증서 요청 이상(4886/4887), 그리고 선행 인증 기록 없는 고권한 티켓 사용 여부를 확인합니다.",
        how_detected_en: "Checks non-DC 4662 replication requests, RC4 (0x17) ticket spikes (4769), ADCS 4886/4887 events, and privileged tickets lacking valid prior authentication.",
        log_sources: "AD Security.evtx · ADCS 로그 · Windows Security.evtx",
        representative_rules: "AD-DCSYNC-001, AD-KERBEROAST-002, AD-ADCS-ESC-FULL-025, INVARIANT-LAW-02",
    },
    AttackTypeGuide {
        id: "atk-lateral-lotl",
        stage_label: "유형 03 · 내부 확산",
        title_ko: "기본 관리 도구 악용(LOTL) 및 서버 간 횡적 이동",
        title_en: "Built-in Tool Abuse (LOTL) & Lateral Movement",
        analogy_ko: "별도 악성 프로그램을 설치하면 눈에 띄기 때문에, 서버에 원래 설치된 관리 도구(PowerShell, WMI, 원격 데스크톱)를 그대로 이용해 옆 서버로 이동하는 방식입니다.",
        analogy_en: "Using standard administrative tools already on the server (PowerShell, WMI, RDP, remote services) instead of dropping separate malware to move across hosts.",
        how_it_happens_ko: "탈취한 계정으로 Base64 인코딩된 PowerShell 명령을 실행하거나 WMI·원격 서비스·예약 작업을 생성해 다른 서버(DC, DB, 파일 서버)로 접근 범위를 넓힙니다.",
        how_it_happens_en: "Uses stolen credentials with encoded PowerShell, WMI/DCOM calls, or remote service creation to expand access to neighboring servers.",
        how_detected_ko: "단순 키워드 일치뿐 아니라 계정 권한 변화, 접근 대상 서버 수의 급증, 부모-자식 프로세스 구조를 함께 비교합니다. 공용 계정이나 관리 서버의 정상 작업은 세션(LUID) 단위로 분리해 구분합니다.",
        how_detected_en: "Compares privilege shifts, host fan-out, and process lineage beyond static keywords, isolating shared accounts and jump-host activity per logon session (LUID).",
        log_sources: "Windows Security/PowerShell/Sysmon · Linux auth/auditd · AD Security",
        representative_rules: "WIN-PS-DECODED-001, WIN-WMI-DCOM-LATERAL-017, CHAIN-003, CHAIN-007",
    },
    AttackTypeGuide {
        id: "atk-antiforensics",
        stage_label: "유형 04 · 흔적 삭제",
        title_ko: "보안 기능 중지 및 로그 삭제 (안티포렌식 · 시간 조작)",
        title_en: "Security Control Disabling & Log Tampering",
        analogy_ko: "침입 사실을 숨기기 위해 보안 경보기(백신·방화벽)를 끄고, 출입 기록(이벤트 로그)을 지우거나 파일 시각을 과거로 되돌리는 행위입니다.",
        analogy_en: "Turning off security tools, clearing audit logs, or altering file timestamps to conceal intrusion traces.",
        how_it_happens_ko: "Windows Defender, Sysmon, 방화벽 정책을 중지하거나 보안·시스템 이벤트 로그(1102/104) 및 파일 변경 저널(USN)을 삭제하고, 파일 타임스탬프를 조작합니다.",
        how_it_happens_en: "Disables Defender, Sysmon, or firewall rules, clears Security/System logs (1102/104) or USN journals, and modifies file timestamps.",
        how_detected_ko: "EventRecordID 순번이 중간에 끊긴 구간, 파일 시각과 외부 로그 시각의 모순을 확인합니다. 호스트 로그가 지워진 경우 방화벽·DC 로그와 교차 대조하며, 양쪽 로그가 모두 없으면 '로그 누락'으로 구분해 표시합니다.",
        how_detected_en: "Detects EventRecordID/USN sequence gaps and timestamp contradictions, cross-checks host records against firewall/DC logs, and classifies missing telemetry as a blind spot.",
        log_sources: "Windows Security/System · 방화벽/VPN/DC 교차 로그",
        representative_rules: "WIN-EDR-SYSMON-KILL-022, WIN-ANTIFORENSICS-USN-023, CHAIN-004, INVARIANT-LAW-03/06",
    },
    AttackTypeGuide {
        id: "atk-ransomware",
        stage_label: "유형 05 · 파괴 및 암호화",
        title_ko: "랜섬웨어 사전 단계 및 백업·가상서버 파괴",
        title_en: "Pre-Ransomware Staging & Backup/Hypervisor Sabotage",
        analogy_ko: "파일을 암호화하기 전에 복구 수단(백업·섀도 복사본)을 먼저 삭제하고, 여러 서버에 동시에 실행할 배포 준비를 마치는 단계입니다.",
        analogy_en: "Deleting recovery backups and disabling protections across hosts before triggering mass encryption.",
        how_it_happens_ko: "대량 암호화 직전에 ① AD 내부 정찰 → ② 자격증명 확보 → ③ 백신 중지 및 섀도 복사본·백업(vssadmin/Veeam) 삭제 → ④ 원격 도구 설치 및 사전 자료 유출 → ⑤ GPO·ESXi 일괄 배포 준비 순으로 진행되는 경우가 많습니다.",
        how_it_happens_en: "Often follows a recognizable sequence before encryption: AD recon, credential theft, AV/backup deletion, remote tool staging or exfiltration, and GPO/ESXi deployment.",
        how_detected_ko: "백업 삭제, 보안 기능 중지, ESXi SSH 활성화, GPO 일괄 변경 등 사전 단계 신호가 같은 시간대에 연쇄적으로 발생하면 조기 경보(CHAIN-008, CHAIN-010)로 묶어 우선 표시합니다.",
        how_detected_en: "Correlates precursor signals—backup deletion, AV tampering, ESXi SSH changes, and GPO staging—within the same time window under CHAIN-008 and CHAIN-010.",
        log_sources: "Windows Security/System · AD · ESXi · 백업 서버 로그",
        representative_rules: "WIN-VSS-SHADOW-DELETE, ESXI-SSH-VM-KILL, CHAIN-008, CHAIN-010",
    },
    AttackTypeGuide {
        id: "atk-exfil-insider",
        stage_label: "유형 06 · 정보 유출",
        title_ko: "데이터베이스·메일함 대량 반출 및 분할 유출",
        title_en: "Database / Mailbox Bulk Export & Slow Drip Exfiltration",
        analogy_ko: "기밀 문서를 한 번에 크게 빼내거나, 눈에 띄지 않도록 여러 날에 걸쳐 조금씩 나누어 외부로 전송하는 행위입니다.",
        analogy_en: "Exporting sensitive database tables or mailboxes in bulk, or smuggling data out slowly in small chunks to stay under single-event thresholds.",
        how_it_happens_ko: "DB 백업·덤프, Exchange 사서함 일괄 내보내기, 외부 메일 자동 전달 규칙 설정, DNS 터널링, 또는 여러 세션에 걸친 소량 반복 조회를 통해 데이터를 반출합니다.",
        how_it_happens_en: "Uses DB dumps, mailbox exports, stealth mail forwarding rules, DNS tunneling, or repeated small reads spread across sessions.",
        how_detected_ko: "단일 대용량 전송 규칙 외에도 계정·세션별 누적 조회·외부 전송량을 합산해 평소 기준 대비 과도한 누적 반출을 확인합니다.",
        how_detected_en: "Combines single-event bulk export rules with cumulative per-account/session extraction accounting.",
        log_sources: "Database Audit · Exchange · DNS · 방화벽/프록시 · VPN 로그",
        representative_rules: "DB-BULK-DUMP, EXCH-INBOX-FORWARD, NET-DNS-TUNNEL, INVARIANT-LAW-05",
    },
    AttackTypeGuide {
        id: "atk-credential-perimeter",
        stage_label: "유형 07 · 경계 계정 공격",
        title_ko: "VPN · SSH · 웹메일 계정 무차별 대입 및 패스워드 스프레이",
        title_en: "VPN / SSH / Webmail Brute-Force & Password Spraying",
        analogy_ko: "한 계정의 비밀번호를 계속 틀리면 계정이 잠기기 때문에, 여러 직원 계정에 흔한 비밀번호를 한두 번씩 천천히 시도하는 방식입니다.",
        analogy_en: "Testing one common password slowly across many accounts to avoid per-account lockout thresholds.",
        how_it_happens_ko: "외부 IP가 VPN, OWA, SSH 로그인 화면에 다수 계정을 대상으로 저빈도 로그인을 시도하다 성공한 계정으로 내부망에 진입합니다.",
        how_it_happens_en: "External IPs test common passwords at low frequency against VPN, OWA, or SSH endpoints and pivot once an account succeeds.",
        how_detected_ko: "출발지 IP별로 시도한 고유 계정 수와 실패 빈도를 집계하고, 반복 실패 직후 실제 로그인 성공이나 관리자 권한(Event 4672) 획득으로 이어졌는지 연결 확인합니다.",
        how_detected_en: "Aggregates distinct target accounts per source IP and checks whether repeated failures culminate in a successful or privileged logon (Event 4672).",
        log_sources: "VPN/RADIUS · Exchange OWA · Linux auth.log · AD Security",
        representative_rules: "AD-SPRAY-004, LINUX-SSH-BRUTE, CHAIN-002, CHAIN-009",
    },
];

/// Six cross-log consistency criteria introduced in v0.1.2.
/// Internal rule IDs (`INVARIANT-LAW-01..06`) match the engine catalog SSOT.
#[derive(Clone, Copy, Debug)]
pub struct ConservationLawGuide {
    pub id: &'static str,
    pub code: &'static str,
    pub title_ko: &'static str,
    pub title_en: &'static str,
    pub analogy_ko: &'static str,
    pub analogy_en: &'static str,
    pub checks_ko: &'static str,
    pub checks_en: &'static str,
    pub catches_ko: &'static str,
    pub catches_en: &'static str,
}

pub const CONSERVATION_LAW_GUIDES: &[ConservationLawGuide] = &[
    ConservationLawGuide {
        id: "INVARIANT-LAW-01",
        code: "기준 01",
        title_ko: "선행 원인 확인 (실행·인증의 앞선 근거 존재 여부)",
        title_en: "Causal Antecedent Check",
        analogy_ko: "출입문을 연 기록이 없는데 내부에서 금고가 열린 것처럼, 앞선 원인이 빠져 있는 실행·인증 흐름을 찾습니다.",
        analogy_en: "Checks whether a sensitive action occurs without a preceding door-opening event such as a valid parent process or login.",
        checks_ko: "민감한 프로세스 실행이나 인증 티켓 사용 앞에 정당한 부모 프로세스, 정상 로그인 세션, 또는 승인된 선행 이벤트가 존재하는지 대조합니다.",
        checks_en: "Verifies whether sensitive executions or ticket uses have a valid causal parent process, authentication session, or approved antecedent.",
        catches_ko: "웹 서버(w3wp)의 비정상 셸 실행, 로그인 이력 없는 위조 티켓 사용, 비정상 프로세스 주입",
        catches_en: "Web worker shell spawns, forged tickets without prior login, abnormal process injection",
    },
    ConservationLawGuide {
        id: "INVARIANT-LAW-02",
        code: "기준 02",
        title_ko: "권한 변경 근거 확인 (인가 절차 없는 권한 상승 여부)",
        title_en: "Privilege Elevation Basis Check",
        analogy_ko: "일반 출입증이 승인 절차 없이 갑자기 관리자 마스터키로 바뀐 경우처럼, 근거 없는 권한 도약을 확인합니다.",
        analogy_en: "Checks whether an account or process jumps to high privileges without a matching authorization or elevation step.",
        checks_ko: "계정이나 정상 서명된 실행 파일이 승인된 권한 부여 절차나 허용 작업 범위 없이 SYSTEM·Domain Admin 등 고권한 작업을 수행하는지 검사합니다.",
        checks_en: "Inspects whether an actor or signed binary moves into SYSTEM/Domain Admin scope without an authorized elevation chain or permitted maintenance scope.",
        catches_ko: "취약점 기반 권한 상승, 정상 서명 도구 악용, 비인가 ADCS/ACL 관리자 권한 획득",
        catches_en: "Exploit-based privilege escalation, hijacked signed tools, unauthorized ADCS/ACL elevation",
    },
    ConservationLawGuide {
        id: "INVARIANT-LAW-03",
        code: "기준 03",
        title_ko: "시각 · 순번 연속성 확인 (로그 삭제·시간 조작 여부)",
        title_en: "Timestamp & Sequence Continuity Check",
        analogy_ko: "연속 번호표가 101번 다음 102번이어야 하는데 중간 번호가 빠져 있거나, 어제 시각으로 오늘 사건이 기록된 모순을 찾습니다.",
        analogy_en: "Detects missing sequence numbers or conflicting timestamps across correlated records.",
        checks_ko: "EVTX EventRecordID와 USN 순번의 결손·역전 여부, 파일 타임스탬프와 시스템·외부 로그 시각 간의 불일치를 확인합니다.",
        checks_en: "Audits EVTX EventRecordID and USN sequence continuity and compares file timestamps against system and network logs.",
        catches_ko: "파일 시간 조작(Timestomp), 보안 이벤트 로그 삭제(1102/104), USN 저널 삭제",
        catches_en: "File timestomping, audit log clearing (1102/104), USN journal tampering",
    },
    ConservationLawGuide {
        id: "INVARIANT-LAW-04",
        code: "기준 04",
        title_ko: "접근 경로 · 경계 확인 (허용 구간 밖 이동 및 유인 자원 접촉)",
        title_en: "Access Path & Boundary Check",
        analogy_ko: "외부 구역에서 중간 통제 지점을 거치지 않고 핵심 서버실로 직접 들어오거나, 사용하지 않는 유인(미끼) 파일에 손댄 흔적을 확인합니다.",
        analogy_en: "Checks for direct movement into core servers outside allowed boundaries or access to unused decoy files/accounts.",
        checks_ko: "DMZ·일반 업무망에서 핵심 자산(DC, 백업 서버, ADFS)으로 넘어가는 비정상 경로와 사전에 배치한 유인 자원(Canary) 접근 기록을 확인합니다.",
        checks_en: "Inspects trust-boundary crossings toward Tier-0 assets (DC, backup, ADFS) and checks for any access to configured canary decoys.",
        catches_ko: "핵심 자산(DC·백업) 비인가 접근, 유인(Canary) 파일·계정 접촉, 다단계 내부 확산",
        catches_en: "Unauthorized Tier-0 reach, canary decoy access, multi-hop lateral pivoting",
    },
    ConservationLawGuide {
        id: "INVARIANT-LAW-05",
        code: "기준 05",
        title_ko: "누적 반출량 확인 (소량 분할 유출 합산 점검)",
        title_en: "Cumulative Data Extraction Check",
        analogy_ko: "한 번에 한 장씩 복사해 단건 기준에는 걸리지 않더라도, 일정 기간 누적 반출량이 허용 범위를 넘는 흐름을 확인합니다.",
        analogy_en: "Tracks cumulative reads and outbound transfers across sessions even when each individual request looks small.",
        checks_ko: "계정·세션 단위로 민감 데이터 조회와 외부 전송량을 누적 집계해, 단건 임계치 아래로 쪼갠 분할 유출을 탐지합니다.",
        checks_en: "Aggregates sensitivity-weighted reads and outbound volume per account and session to spot low-and-slow drip exfiltration.",
        catches_ko: "내부자 분할 유출, 사서함·데이터베이스 소량 반복 추출, 비정상 외부 전송 누적",
        catches_en: "Low-and-slow insider extraction, chunked mailbox/DB reads, cumulative abnormal egress",
    },
    ConservationLawGuide {
        id: "INVARIANT-LAW-06",
        code: "기준 06",
        title_ko: "다중 로그 교차 대조 (로그 누락·감시 중지 구분)",
        title_en: "Multi-Log Cross-Corroboration Check",
        analogy_ko: "서버 내부 기록이 비어 있더라도 방화벽·DC 기록과 대조해 활동을 확인하고, 양쪽 기록이 모두 없으면 안전하다고 단정하지 않습니다.",
        analogy_en: "Cross-checks host logs against firewall and DC logs, and avoids declaring a clean bill of health when both sides are missing.",
        checks_ko: "호스트 로그와 독립된 제3자 장비(방화벽, VPN, DC, DNS) 로그를 교차 비교해 감시 중지 흔적이나 로그 수집 공백을 분리 판정합니다.",
        checks_en: "Correlates host telemetry against independent observers (firewall, VPN, DC, DNS) to expose logging gaps or disabled sensors.",
        catches_ko: "커널 드라이버·ETW 로깅 차단, 감사 정책 미설정으로 인한 관측 공백 식별",
        catches_en: "ETW/sensor disabling and unmonitored telemetry gaps",
    },
];

/// Four-state output classification guide.
/// Internal verdict codes (`PROVEN_VIOLATION` etc.) match the report output schema.
#[derive(Clone, Copy, Debug)]
pub struct EpistemicVerdictGuide {
    pub code: &'static str,
    pub shape: &'static str,
    pub sev_class: &'static str,
    pub title_ko: &'static str,
    pub title_en: &'static str,
    pub meaning_ko: &'static str,
    pub meaning_en: &'static str,
    pub action_ko: &'static str,
    pub action_en: &'static str,
}

pub const EPISTEMIC_VERDICT_GUIDES: &[EpistemicVerdictGuide] = &[
    EpistemicVerdictGuide {
        code: "PROVEN_VIOLATION",
        shape: "●",
        sev_class: "sev-critical",
        title_ko: "침해 확인",
        title_en: "Proven Violation",
        meaning_ko: "일관성 기준 위반이나 다단계 연쇄 침해, 유인 자원 접촉 등 명확한 침해 근거가 로그에서 확인된 상태입니다.",
        meaning_en: "Concrete evidence of violation—such as a consistency contradiction, confirmed attack chain, or decoy touch—was found in the logs.",
        action_ko: "보고서에 제시된 우선 격리 대상(계정·호스트)을 확인하고 즉시 차단 및 상세 조사를 진행합니다.",
        action_en: "Review the prioritized isolation targets in the report and begin containment and investigation.",
    },
    EpistemicVerdictGuide {
        code: "PROVEN_BENIGN",
        shape: "■",
        sev_class: "sev-low",
        title_ko: "정상 확인",
        title_en: "Proven Benign",
        meaning_ko: "정상 운영 기준선 또는 승인된 작업 범위와 일치하며, 교차 확인에 필요한 주요 로그도 정상적으로 존재하는 상태입니다.",
        meaning_en: "Matches normal operational baselines or approved maintenance scope with expected corroborating logs present.",
        action_ko: "별도 침해 대응이 필요하지 않습니다. 정기 점검이나 승인된 작업(백업·DR 전환 등)으로 기록합니다.",
        action_en: "No incident response required; record as routine or approved operational activity.",
    },
    EpistemicVerdictGuide {
        code: "EPISTEMIC_INCONCLUSIVE",
        shape: "▲",
        sev_class: "sev-medium",
        title_ko: "추가 확인 필요",
        title_en: "Inconclusive (Further Check Needed)",
        meaning_ko: "의심 정황이 관찰되었으나 현재 입력된 로그만으로는 침해와 정상 작업을 확정하기 어려운 경계 상태입니다.",
        meaning_en: "Suspicious signals exist, but the provided logs alone are insufficient to confirm either compromise or benign activity.",
        action_ko: "함께 생성되는 읽기 전용 확인 스크립트(--emit-collect-script)로 추가 자료를 수집한 뒤 --ingest-probe-result 옵션으로 재분석합니다.",
        action_en: "Collect the requested read-only artifacts (--emit-collect-script) and re-run with --ingest-probe-result.",
    },
    EpistemicVerdictGuide {
        code: "OBSERVABILITY_BLIND_SPOT",
        shape: "◆",
        sev_class: "sev-high",
        title_ko: "로그 누락 · 관측 공백",
        title_en: "Observability Blind Spot",
        meaning_ko: "판단에 필요한 핵심 로그(예: AD Security, PowerShell, 방화벽)가 비어 있거나 수집되지 않아 안전 여부를 판단할 수 없는 상태입니다.",
        meaning_en: "Required primary and corroborating logs are missing or disabled, so absence of intrusion cannot be confirmed.",
        action_ko: "정상으로 간주하지 말고 누락된 서버의 감사 정책과 로그 수집 설정을 확인한 뒤 재수집·재분석합니다.",
        action_en: "Do not treat as clean; verify audit policies, collect the missing logs, and re-run analysis.",
    },
];

/// Plain-language metadata for all 10 multi-stage correlation chain rules (`CHAIN-001`..`CHAIN-010`).
#[derive(Clone, Copy, Debug)]
pub struct ChainRuleGuide {
    pub id: &'static str,
    pub since_version: &'static str,
    pub since_date: &'static str,
    pub severity: &'static str,
    pub mitre: &'static str,
    pub title_ko: &'static str,
    pub title_en: &'static str,
    pub analogy_ko: &'static str,
    pub analogy_en: &'static str,
    pub detail_ko: &'static str,
    pub detail_en: &'static str,
    pub layers: &'static str,
}

pub const CHAIN_RULE_GUIDES: &[ChainRuleGuide] = &[
    ChainRuleGuide {
        id: "CHAIN-001",
        since_version: "0.1.0",
        since_date: "2026-12-17",
        severity: "Critical",
        mitre: "T1190 / T1059",
        title_ko: "외부 스캔 후 실제 실행 응답 전환",
        title_en: "Probe-to-Execution Escalation Chain",
        analogy_ko: "잠긴 문손잡이를 여러 번 확인(404)하다가, 열린 경로를 찾아 실제로 안으로 들어온(200) 흐름입니다.",
        analogy_en: "Repeated blocked probes (404) followed by a successful 200 execution request from the same source.",
        detail_ko: "동일 외부 IP가 다수의 3xx/4xx 탐색 요청 직후 2xx 응답 또는 내부 호스트 실행 경보를 발생시킨 경우를 연결합니다.",
        detail_en: "Links deflected 3xx/4xx probes from an external IP to subsequent 2xx execution responses or internal host alerts.",
        layers: "IIS / Exchange → Windows / AD",
    },
    ChainRuleGuide {
        id: "CHAIN-002",
        since_version: "0.1.0",
        since_date: "2026-12-17",
        severity: "High",
        mitre: "T1110 / T1078",
        title_ko: "반복 로그인 실패 후 관리자 · DC 로그인 성공",
        title_en: "Auth Failure to Privileged / DC Logon Chain",
        analogy_ko: "비밀번호를 반복해 틀린 직후 관리자 권한 계정이나 도메인 컨트롤러에 로그인한 흐름입니다.",
        analogy_en: "Repeated failed logins immediately followed by a privileged or Domain Controller sign-in.",
        detail_ko: "다수의 인증 실패 직후 특권 부여(Event 4672) 또는 도메인 컨트롤러 접속 성공이 이어진 경우를 탐지합니다.",
        detail_en: "Correlates repeated authentication failures followed by privileged logon (4672) or DC sign-in.",
        layers: "VPN / Windows / AD Security",
    },
    ChainRuleGuide {
        id: "CHAIN-003",
        since_version: "0.1.0",
        since_date: "2026-12-17",
        severity: "Critical",
        mitre: "T1021 / T1550",
        title_ko: "핵심 서버(DC·Exchange) 포함 다중 서버 이동",
        title_en: "Multi-Host Lateral Spread Touching Tier-0",
        analogy_ko: "하나의 계정으로 짧은 시간 안에 도메인 컨트롤러와 메일 서버 등 핵심 서버 여러 곳을 연달아 이동한 흐름입니다.",
        analogy_en: "A single account triggering alerts across multiple hosts including Tier-0 servers within a short window.",
        detail_ko: "동일 계정이 DC·Exchange 같은 핵심 자산을 포함한 복수 서버에서 연속으로 보안 경보를 일으킨 흐름을 묶습니다.",
        detail_en: "Groups sequential alerts from one account spanning multiple hosts including Domain Controllers or Exchange.",
        layers: "Windows ↔ AD ↔ Exchange",
    },
    ChainRuleGuide {
        id: "CHAIN-004",
        since_version: "0.1.0",
        since_date: "2026-12-17",
        severity: "Critical",
        mitre: "T1070.001",
        title_ko: "감사 로그 삭제와 침해 징후 동시 발생",
        title_en: "Log Clearing Co-Occurring with Security Anomalies",
        analogy_ko: "이상 행위가 기록된 같은 시점에 누군가 이벤트 로그를 삭제하거나 감사 설정을 끈 상황입니다.",
        analogy_en: "Event logs cleared or auditing weakened during the same timeframe as active suspicious activity.",
        detail_ko: "이벤트 로그 삭제(1102/104) 또는 감사 정책 약화가 다른 침해 의심 이벤트와 같은 조사 구간에 함께 나타난 경우를 묶습니다.",
        detail_en: "Correlates event log clearing (1102/104) or audit weakening with other suspicious events in the same window.",
        layers: "Windows Security / System",
    },
    ChainRuleGuide {
        id: "CHAIN-005",
        since_version: "0.1.0",
        since_date: "2026-12-17",
        severity: "Critical",
        mitre: "T1190 / T1505.003",
        title_ko: "웹 · 메일 서버 침투 후 내부 Windows · AD 확산",
        title_en: "Cross-Domain Pivot (Web/Exchange -> Windows/AD)",
        analogy_ko: "외부용 웹·메일 서버에서 시작된 침입이 내부 Windows 서버와 AD 권한 변경으로 이어진 상황입니다.",
        analogy_en: "An intrusion starting on an internet-facing web or mail server pivoting into internal Windows and AD hosts.",
        detail_ko: "외부 웹/Exchange 침투 신호와 내부 Windows 실행 및 AD 권한 변경 이벤트를 시간·호스트 기준으로 교차 연결합니다.",
        detail_en: "Connects internet-facing Web/Exchange exploitation to subsequent internal Windows execution and AD privilege changes.",
        layers: "IIS / Exchange → Windows → AD",
    },
    ChainRuleGuide {
        id: "CHAIN-006",
        since_version: "0.1.1",
        since_date: "2026-12-17",
        severity: "High",
        mitre: "T1071 / T1041",
        title_ko: "주기적 비코닝 · 난독화 · 비정상 지역 이동 복합 이상",
        title_en: "Beaconing, High-Entropy Payload & Impossible Travel",
        analogy_ko: "일정 간격으로 외부와 통신하거나 암호화된 페이로드, 단시간 원거리 지역 로그인 흔적이 호스트 경보와 함께 나타난 상황입니다.",
        analogy_en: "Periodic covert traffic, high-entropy payloads, or impossible travel appearing alongside host/web alerts.",
        detail_ko: "주기적 비코닝, 고엔트로피 문자열, 불가능한 지역 이동 등 행위 이상이 호스트·웹 경보와 결합된 경우를 포착합니다.",
        detail_en: "Correlates behavioral beaconing, high-entropy payloads, or impossible travel with host or web alerts.",
        layers: "VPN / Firewall / IIS / Windows",
    },
    ChainRuleGuide {
        id: "CHAIN-007",
        since_version: "0.1.1",
        since_date: "2026-12-17",
        severity: "Critical",
        mitre: "T1003 / T1021",
        title_ko: "자격증명 탈취 후 횡적 이동 · 지속성 등록",
        title_en: "Credential Theft to Lateral Movement / Persistence",
        analogy_ko: "계정 암호를 추출한 직후 다른 서버로 원격 접속해 서비스나 예약 작업을 등록한 흐름입니다.",
        analogy_en: "Extracting credentials and immediately moving laterally or installing persistence on other servers.",
        detail_ko: "LSASS·NTDS·Kerberos 자격증명 탈취 징후 직후 원격 실행이나 서비스·예약 작업 등록이 뒤따르는 패턴을 연결합니다.",
        detail_en: "Connects credential harvesting (LSASS/DCSync/Kerberoasting) directly to remote execution or persistence setup.",
        layers: "Windows / AD Security",
    },
    ChainRuleGuide {
        id: "CHAIN-008",
        since_version: "0.1.1",
        since_date: "2026-12-17",
        severity: "Critical",
        mitre: "T1562 / T1490",
        title_ko: "보안 기능 중지 + 백업 · 섀도 복사본 삭제",
        title_en: "Defense Impairment + Backup Destruction Precursor",
        analogy_ko: "백신·방화벽을 끄는 동시에 복구용 백업과 섀도 복사본을 삭제하는 전형적인 랜섬웨어 직전 징후입니다.",
        analogy_en: "Disabling antivirus/firewall controls while simultaneously deleting backups or shadow copies.",
        detail_ko: "보안 기능 무력화와 볼륨 섀도 복사본·백업 삭제가 같은 시간대에 함께 확인되면 최우선 확인 항목으로 분류합니다.",
        detail_en: "Flags co-occurring AV/EDR/firewall impairment and shadow-copy or backup deletion as top priority.",
        layers: "Windows / Backup / Virtualization",
    },
    ChainRuleGuide {
        id: "CHAIN-009",
        since_version: "0.1.1",
        since_date: "2026-12-17",
        severity: "High",
        mitre: "T1110.003",
        title_ko: "다수 계정 대상 저빈도 패스워드 스프레이",
        title_en: "Distributed Low-and-Slow Password Spray",
        analogy_ko: "계정 잠금을 피하려고 하나의 출발지에서 여러 직원 계정에 비밀번호를 조금씩 대입해 보는 패턴입니다.",
        analogy_en: "Testing common passwords slowly across many distinct accounts from one source to stay under lockout limits.",
        detail_ko: "단일 출발지 IP가 계정 잠금 기준 이하의 빈도로 다수의 서로 다른 계정에 로그인을 시도한 이력을 집계합니다.",
        detail_en: "Aggregates low-rate login attempts from a single source IP across many distinct user accounts.",
        layers: "AD Security / Exchange / VPN",
    },
    ChainRuleGuide {
        id: "CHAIN-010",
        since_version: "0.1.1",
        since_date: "2026-12-17",
        severity: "Critical",
        mitre: "T1486 / T1490 / T1562",
        title_ko: "랜섬웨어 사전 6단계 연쇄 징후",
        title_en: "Pre-Ransomware Multi-Stage Kill-Chain",
        analogy_ko: "정찰 → 자격증명 확보 → 백신·백업 삭제 → 원격도구·유출 → 일괄 배포 준비 등 암호화 이전 단계들이 이어지는 흐름입니다.",
        analogy_en: "Correlates multiple precursor phases—recon, credential theft, backup deletion, staging—before mass encryption.",
        detail_ko: "AD 정찰, 자격증명 탈취, 백신·백업 무력화, RMM/자료 유출, GPO·SYSVOL 배포 준비 중 복수 단계가 동일 창에서 연쇄적으로 나타난 경우를 묶습니다.",
        detail_en: "Groups multiple pre-ransomware stages occurring within the same investigation window across AD, Windows, ESXi, and backup logs.",
        layers: "AD · Windows · ESXi · Backup",
    },
];

/// Return a concise, plain-language 1-line summary for any of the 138 built-in rules.
#[must_use]
pub fn plain_analogy_for_rule(rule: &RuleSpec, loc: WorkbookLocale) -> &'static str {
    let id = rule.id;
    let mitre = rule.mitre_id;

    let (en, ko) = if id.contains("DCSYNC") || id.contains("DCSHADOW") {
        (
            "Replicating domain password hashes from a host that is not a legitimate Domain Controller.",
            "정상 도메인 컨트롤러가 아닌 장비가 디렉터리 복제 기능을 이용해 전체 계정 암호 해시를 가져가려는 행위입니다.",
        )
    } else if id.contains("KERBEROAST") || id.contains("ASREP") {
        (
            "Requesting weakly encrypted Kerberos tickets so passwords can be cracked offline.",
            "취약한 암호화 방식(RC4)이나 사전 인증 없는 Kerberos 티켓을 요청해 오프라인에서 비밀번호를 해독하려는 시도입니다.",
        )
    } else if id.contains("GOLDEN") || id.contains("SILVER") || id.contains("PTT") {
        (
            "Using a forged or stolen Kerberos ticket without a matching normal authentication trail.",
            "정상 로그인 이력 없이 위조되거나 탈취된 Kerberos 인증 티켓을 사용해 서버에 접근하는 행위입니다.",
        )
    } else if id.contains("ADCS") || id.contains("CERT") {
        (
            "Abusing permissive certificate templates to issue a privileged identity certificate.",
            "설정이 느슨한 사내 인증서 템플릿을 악용해 관리자 권한의 인증서를 발급받으려는 시도입니다.",
        )
    } else if id.contains("ZEROLOGON") || id.contains("NOPAC") || id.contains("PRINTNIGHTMARE") {
        (
            "Exploiting a known Windows or AD vulnerability to obtain administrative privileges.",
            "알려진 Windows 또는 AD 취약점을 악용해 일반 권한에서 관리자 권한으로 상승하려는 시도입니다.",
        )
    } else if id.contains("LSASS")
        || id.contains("NTDS")
        || id.contains("GMSA")
        || id.contains("LAPS")
        || id.contains("WDIGEST")
    {
        (
            "Reading stored account passwords or hashes directly from memory or credential stores.",
            "서버 메모리(LSASS)나 디렉터리 데이터베이스(NTDS)·비밀번호 저장소에서 계정 암호 정보를 추출하는 행위입니다.",
        )
    } else if id.contains("GPO")
        || id.contains("TRUST")
        || id.contains("RBCD")
        || id.contains("DSRM")
        || id.contains("ADMIN")
        || id.contains("ACL")
    {
        (
            "Modifying domain policies, access control lists, or admin groups to retain privileged access.",
            "도메인 정책(GPO), 접근 제어 목록(ACL), 또는 관리자 그룹을 변경해 비인가 권한을 확보·유지하려는 행위입니다.",
        )
    } else if id.contains("WEBSHELL")
        || id.contains("PROXYLOGON")
        || id.contains("PROXYSHELL")
        || id.contains("PROXYNOTSHELL")
    {
        (
            "Exploiting an external web or mail server to place or invoke a remote-control script.",
            "외부에 노출된 웹·메일 서버의 취약점을 악용하거나 원격 제어용 웹셸 스크립트를 호출하는 행위입니다.",
        )
    } else if id.contains("PS-") || id.contains("POWERSHELL") || id.contains("PSV2") {
        (
            "Running encoded, obfuscated, or downgraded PowerShell commands to evade logging.",
            "명령어 내용을 숨기기 위해 Base64로 인코딩하거나 감사 기능이 제한된 구버전 PowerShell로 실행하는 행위입니다.",
        )
    } else if id.contains("EDR")
        || id.contains("AMSI")
        || id.contains("ETW")
        || id.contains("FW-TAMPER")
        || id.contains("DEFENDER")
        || id.contains("BYOVD")
    {
        (
            "Disabling or impairing antivirus, firewall, or event logging components.",
            "백신, 방화벽, 또는 이벤트 수집 기능을 중지하거나 우회해 보안 감시를 약화시키는 행위입니다.",
        )
    } else if id.contains("ANTIFORENSICS")
        || id.contains("LOG-CLEAR")
        || id.contains("USN")
        || id.contains("WIPE")
    {
        (
            "Clearing audit logs or file-system journals to erase traces of activity.",
            "사후 조사를 방해하기 위해 이벤트 로그나 파일 변경 저널(USN)을 삭제·조작하는 행위입니다.",
        )
    } else if id.contains("BACKUP")
        || id.contains("VSS")
        || id.contains("SHADOW")
        || id.contains("RANSOM")
        || id.contains("ESXI")
    {
        (
            "Deleting recovery backups, disabling virtual machines, or staging mass encryption.",
            "복구용 백업·섀도 복사본을 삭제하거나 가상 서버를 종료·암호화하려는 랜섬웨어 연관 행위입니다.",
        )
    } else if id.contains("SQL") || id.contains("XPCMDSHELL") || id.contains("DB-") {
        (
            "Using database features to extract bulk data or execute operating-system commands.",
            "데이터베이스 기능을 악용해 대량 데이터를 추출하거나 서버 운영체제 명령을 실행하는 행위입니다.",
        )
    } else if id.contains("WMI")
        || id.contains("RDP")
        || id.contains("PSEXEC")
        || id.contains("SSH")
        || id.contains("LATERAL")
        || id.contains("PIVOT")
        || id.contains("TUNNEL")
    {
        (
            "Using remote administration protocols or network tunnels to move to other servers.",
            "원격 관리 기능이나 네트워크 터널을 이용해 다른 내부 서버로 이동·확산하는 행위입니다.",
        )
    } else if id.contains("SVC")
        || id.contains("PERSIST")
        || id.contains("TASK")
        || id.contains("CRON")
        || id.contains("DLL")
        || id.contains("INJECT")
    {
        (
            "Registering an auto-start service, scheduled task, or library to survive reboots.",
            "서버 재부팅 이후에도 접근이 유지되도록 서비스, 예약 작업, 또는 DLL 로드를 등록하는 행위입니다.",
        )
    } else if id.contains("K8S")
        || id.contains("CONTAINER")
        || id.contains("CICD")
        || id.contains("VAULT")
    {
        (
            "Escalating container/cluster privileges or reading secrets from CI/CD and vaults.",
            "컨테이너·클러스터 권한을 확대하거나 배포 파이프라인·비밀키 저장소에서 자격증명을 조회하는 행위입니다.",
        )
    } else if id.contains("VPN")
        || id.contains("DNS")
        || id.contains("BRUTE")
        || id.contains("SPRAY")
    {
        (
            "Testing perimeter account credentials or transferring data over covert network channels.",
            "외부 접점 계정에 비밀번호를 반복 시도하거나 DNS 등 일반 통신 경로에 데이터를 실어 보내는 행위입니다.",
        )
    } else if mitre.starts_with("T1003") || mitre.starts_with("T155") {
        (
            "Attempting to collect account passwords, hashes, or authentication tokens.",
            "정상 계정으로 접근하기 위해 비밀번호, 해시, 또는 인증 토큰을 수집하려는 행위입니다.",
        )
    } else if mitre.starts_with("T1562") || mitre.starts_with("T1070") {
        (
            "Weakening security controls or removing audit evidence on the host.",
            "보안 설정을 비활성화하거나 조사에 필요한 로그 흔적을 지우려는 행위입니다.",
        )
    } else {
        match rule.domain {
            LogDomain::ActiveDirectory => (
                "Unusual Active Directory authentication, replication, or privilege modification event.",
                "Active Directory에서 일반 업무와 다른 인증, 복제, 또는 권한 변경 기록이 확인된 항목입니다.",
            ),
            LogDomain::ExchangeServer => (
                "Suspicious Exchange webmail, admin console, or mailbox transport activity.",
                "Exchange 메일 서버에서 비정상 외부 요청이나 사서함 설정 변경이 확인된 항목입니다.",
            ),
            LogDomain::WindowsEvent => (
                "Suspicious Windows process execution, privilege change, or persistence registration.",
                "Windows 서버에서 비정상 프로세스 실행, 권한 변경, 또는 상주 설정이 확인된 항목입니다.",
            ),
            LogDomain::IisW3c => (
                "Abnormal web request pattern associated with exploitation or backdoor access.",
                "웹 서버 접속 로그에서 취약점 공격이나 웹셸 호출 패턴이 확인된 항목입니다.",
            ),
            LogDomain::HttpErr => (
                "Kernel-level HTTP.sys protocol anomaly or abnormal connection burst.",
                "Windows HTTP.sys 커널 계층에서 비정상 요청 패킷이나 연결 이상이 확인된 항목입니다.",
            ),
            LogDomain::LinuxSystem => (
                "Suspicious Linux remote access, privilege escalation, or persistence change.",
                "리눅스 서버에서 비정상 원격 접속, 관리자 권한 전환, 또는 자동 실행 변경이 확인된 항목입니다.",
            ),
            LogDomain::DatabaseAudit => (
                "High-risk database query, privilege change, or bulk extraction trace.",
                "데이터베이스 로그에서 고위험 관리 명령, 권한 변경, 또는 대량 조회 흔적이 확인된 항목입니다.",
            ),
            LogDomain::EdgeNetworkVpn => (
                "Perimeter VPN, firewall, or DNS activity indicating intrusion or covert traffic.",
                "경계 VPN·방화벽·DNS 로그에서 비정상 외부 접근이나 은닉 통신 패턴이 확인된 항목입니다.",
            ),
            LogDomain::VirtualizationBackup => (
                "Virtualization host or backup server action affecting availability or recovery.",
                "가상화 호스트(ESXi/Hyper-V) 또는 백업 서버에서 가용성·복구에 영향을 주는 작업이 확인된 항목입니다.",
            ),
            LogDomain::ContainerCiCd => (
                "Container runtime, cluster RBAC, CI/CD, or secret store security anomaly.",
                "컨테이너·쿠버네티스·CI/CD 또는 시크릿 저장소에서 권한·자격증명 이상이 확인된 항목입니다.",
            ),
            LogDomain::GenericOnPrem => (
                "Cross-log security anomaly identified via indicators or structural patterns.",
                "일반 서버 로그에서 침해 지표 대조 또는 행위 패턴 분석으로 확인된 항목입니다.",
            ),
        }
    };

    loc.pick(en, ko)
}
