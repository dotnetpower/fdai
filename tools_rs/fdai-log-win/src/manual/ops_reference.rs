//! Operational reference datasets for the standalone `fdai-log-win` HTML manual:
//! - Required Windows / AD / IIS audit policy Event IDs
//! - 4-step field incident response playbooks mapped to the 7 attack archetypes
//! - Concrete four-state classification walkthrough scenarios
//! - Full CLI subcommands, option catalog, exit codes, and scenario recipes
//! - Baseline profile (`--profile`), allowlist (`--allowlist`), and IoC (`--ioc-file`) templates
//! - Output artifact map, 5-minute Excel report reading order, troubleshooting FAQs, and glossary
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fmt::Write as _;

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use crate::manual::esc;
use crate::manual::svg_diagrams::svg_field_workflows;

/// Recommended Windows / AD / Sysmon / IIS audit event prerequisite.
#[derive(Clone, Copy, Debug)]
pub struct AuditPolicyItem {
    pub event_id: &'static str,
    pub channel: &'static str,
    pub policy_path_ko: &'static str,
    pub policy_path_en: &'static str,
    pub purpose_ko: &'static str,
    pub purpose_en: &'static str,
    pub if_missing_ko: &'static str,
    pub if_missing_en: &'static str,
}

pub const AUDIT_POLICY_ITEMS: &[AuditPolicyItem] = &[
    AuditPolicyItem {
        event_id: "4624 / 4625",
        channel: "Security.evtx",
        policy_path_ko: "고급 감사 정책 > 로그온/로그오프 > 로그온 감사 (성공·실패)",
        policy_path_en: "Advanced Audit > Logon/Logoff > Audit Logon (Success, Failure)",
        purpose_ko: "원격 접속(Logon Type 3/10), 계정 이동 경로, 무차별 대입 시도 확인",
        purpose_en: "Tracks remote logons (Type 3/10), lateral movement hops, and brute-force attempts",
        if_missing_ko: "원격 로그인 근원 IP 및 선행 세션 확인 불가",
        if_missing_en: "Cannot trace remote source IPs or prior logon sessions",
    },
    AuditPolicyItem {
        event_id: "4648",
        channel: "Security.evtx",
        policy_path_ko: "고급 감사 정책 > 로그온/로그오프 > 로그온 감사 (성공)",
        policy_path_en: "Advanced Audit > Logon/Logoff > Audit Logon (Success)",
        purpose_ko: "명시적 자격증명(runas, 원격 관리)을 사용한 다른 계정 전환 추적",
        purpose_en: "Tracks explicit credential use (runas, cross-account remote management)",
        if_missing_ko: "권한 상승 후 타 계정 전환 흔적 누락 가능",
        if_missing_en: "Explicit credential pivots may go unrecorded",
    },
    AuditPolicyItem {
        event_id: "4662",
        channel: "Security.evtx (DC)",
        policy_path_ko: "고급 감사 정책 > DS 액세스 > 디렉터리 서비스 액세스 감사 (성공)",
        policy_path_en: "Advanced Audit > DS Access > Audit Directory Service Access (Success)",
        purpose_ko: "비인가 도메인 복제 요청(DCSync, GUID 1131f6aa / 1131f6ad) 탐지",
        purpose_en: "Detects unauthorized directory replication (DCSync, GUID 1131f6aa / 1131f6ad)",
        if_missing_ko: "DCSync 탐지 항목이 '로그 누락·공백'으로 분류됨",
        if_missing_en: "DCSync checks report as Observability Blind Spot",
    },
    AuditPolicyItem {
        event_id: "4672 / 4728 / 4732",
        channel: "Security.evtx",
        policy_path_ko: "고급 감사 정책 > 계정 관리 > 보안 그룹 관리 감사 (성공)",
        policy_path_en: "Advanced Audit > Account Management > Audit Security Group Management",
        purpose_ko: "특권 세션 부여 및 Domain Admins / Administrators 그룹 구성원 추가 확인",
        purpose_en: "Records special privilege assignment and privileged group membership changes",
        if_missing_ko: "비인가 관리자 권한 부여 시점 특정 어려움",
        if_missing_en: "Harder to pinpoint unauthorized admin group escalation",
    },
    AuditPolicyItem {
        event_id: "4688 (+명령줄)",
        channel: "Security.evtx",
        policy_path_ko: "상세 추적 > 프로세스 생성 감사 + GPO '프로세스 생성 이벤트에 명령줄 포함'",
        policy_path_en: "Detailed Tracking > Audit Process Creation + GPO 'Include command line'",
        purpose_ko: "실행 파일, 부모-자식 프로세스 관계, 인코딩 명령어 및 LOLBin 남용 판별",
        purpose_en: "Captures executable, parent-child process tree, and full command-line arguments",
        if_missing_ko: "웹셸→셸 실행, 백업 삭제 명령 인자 등 정밀 분석 제한",
        if_missing_en: "Limits web-shell spawn and shadow-copy deletion command inspection",
    },
    AuditPolicyItem {
        event_id: "4697 / 7045",
        channel: "Security.evtx / System.evtx",
        policy_path_ko: "시스템 > 보안 시스템 확장 감사 (4697) · System 기본 기록 (7045)",
        policy_path_en: "System > Audit Security System Extension (4697) · System default (7045)",
        purpose_ko: "신규 Windows 서비스 설치(원격 실행 도구, 지속성 백도어) 확인",
        purpose_en: "Records new Windows service registrations used for remote execution or persistence",
        if_missing_ko: "서비스 기반 횡적 이동(PsExec 류) 근거 축소",
        if_missing_en: "Reduces evidence for service-based lateral movement",
    },
    AuditPolicyItem {
        event_id: "4698 / 4702",
        channel: "Security.evtx",
        policy_path_ko: "개체 액세스 > 기타 개체 액세스 이벤트 감사 (성공)",
        policy_path_en: "Object Access > Audit Other Object Access Events (Success)",
        purpose_ko: "예약 작업(Scheduled Task) 신규 등록 및 수정 추적",
        purpose_en: "Tracks newly created or modified scheduled tasks used for persistence",
        if_missing_ko: "재부팅 후 자동 재실행 백도어 추적 누락 가능",
        if_missing_en: "Scheduled-task persistence entries may not appear in Security logs",
    },
    AuditPolicyItem {
        event_id: "4768 / 4769 / 4771",
        channel: "Security.evtx (DC)",
        policy_path_ko: "계정 로그온 > Kerberos 인증 서비스 · 서비스 티켓 작업 감사 (성공·실패)",
        policy_path_en: "Account Logon > Audit Kerberos Authentication & Service Ticket Operations",
        purpose_ko: "TGT/TGS 발급 흐름, RC4(0x17) Kerberoasting, 위조 티켓(Golden Ticket) 대조",
        purpose_en: "Correlates TGT/TGS grants, RC4 (0x17) Kerberoasting, and forged tickets",
        if_missing_ko: "티켓 위조 및 암호화 다운그레이드 검증 불가",
        if_missing_en: "Cannot verify Kerberos ticket forgery or encryption downgrade",
    },
    AuditPolicyItem {
        event_id: "4886 / 4887",
        channel: "Security.evtx (ADCS)",
        policy_path_ko: "개체 액세스 > 인증 서비스 감사 (성공·실패) + CA 감사 플래그 활성화",
        policy_path_en: "Object Access > Audit Certification Services + CA Audit Filter flags",
        purpose_ko: "인증서 요청·발급 내역과 취약 템플릿(ADCS ESC1~8) 악용 추적",
        purpose_en: "Tracks certificate requests/issuance and ADCS ESC1-8 template abuse",
        if_missing_ko: "인증서 기반 관리자 권한 사칭 확인 불가",
        if_missing_en: "Cannot detect certificate-based admin impersonation",
    },
    AuditPolicyItem {
        event_id: "5136",
        channel: "Security.evtx (DC)",
        policy_path_ko: "DS 액세스 > 디렉터리 서비스 변경 감사 (성공)",
        policy_path_en: "DS Access > Audit Directory Service Changes (Success)",
        purpose_ko: "AD 개체 속성, GPO, ACL(권한 목록), AdminSDHolder 변경 감시",
        purpose_en: "Monitors AD object attributes, GPO, ACL, and AdminSDHolder modifications",
        if_missing_ko: "은밀한 AD 권한 백도어(ACL 변조) 확인 어려움",
        if_missing_en: "Covert AD ACL persistence changes are harder to confirm",
    },
    AuditPolicyItem {
        event_id: "1102 / 104",
        channel: "Security.evtx / System.evtx",
        policy_path_ko: "Windows 기본 기록 (별도 활성화 불필요)",
        policy_path_en: "Recorded by default in Windows",
        purpose_ko: "보안·시스템 이벤트 로그 수동 삭제 및 흔적 인멸 시점 확인",
        purpose_en: "Identifies manual clearing of Security or System event logs",
        if_missing_ko: "로그 파일 자체가 교체된 경우 EventRecordID 불연속으로 보완 감지",
        if_missing_en: "Fallback detection relies on EventRecordID gaps if files were replaced",
    },
    AuditPolicyItem {
        event_id: "4104",
        channel: "PowerShell%4Operational.evtx",
        policy_path_ko: "GPO > Windows PowerShell > 'PowerShell 스크립트 블록 로깅 켜기'",
        policy_path_en: "GPO > Windows PowerShell > Turn on PowerShell Script Block Logging",
        purpose_ko: "Base64 인코딩·난독화된 PowerShell 스크립트의 실제 실행 본문 확인",
        purpose_en: "Captures deobfuscated PowerShell script block contents at runtime",
        if_missing_ko: "인코딩 명령의 내부 payload 해석 범위 축소",
        if_missing_en: "Reduces visibility into decoded PowerShell payloads",
    },
    AuditPolicyItem {
        event_id: "Sysmon 1 / 3 / 10 / 11 / 13 / 22",
        channel: "Sysmon%4Operational.evtx",
        policy_path_ko: "Sysinternals Sysmon 설치 (프로세스·네트워크·LSASS·파일·레지스트리·DNS)",
        policy_path_en: "Sysinternals Sysmon service (Process, Network, LSASS, File, Registry, DNS)",
        purpose_ko: "LSASS 메모리 접근(ID 10), 프로세스 해시, 외부 C2 연결, DNS 질의 정밀 추적",
        purpose_en: "Provides LSASS access (ID 10), process hashes, outbound C2 connections, and DNS queries",
        if_missing_ko: "4688 기반 분석은 가능하나 메모리 덤프·프로세스별 네트워크 연결 근거 감소",
        if_missing_en: "4688 analysis still works, but memory-dump and per-process network trails narrow",
    },
    AuditPolicyItem {
        event_id: "IIS W3C 필수 필드",
        channel: "u_exYYMMDD.log",
        policy_path_ko: "IIS 관리자 > 로깅 > 필드 선택 (c-ip, cs-method, cs-uri-stem, cs-uri-query, sc-status, sc-bytes, cs-bytes, time-taken, User-Agent, X-Forwarded-For)",
        policy_path_en: "IIS Manager > Logging > Fields (c-ip, cs-method, cs-uri-stem, cs-uri-query, sc-status, sc-bytes, cs-bytes, time-taken, User-Agent, X-Forwarded-For)",
        purpose_ko: "웹셸 호출, 스캔 대비 실제 200 실행 성공 구분, 대량 반출(sc-bytes) 계산",
        purpose_en: "Distinguishes blocked probes from 200 executions and measures egress volume (sc-bytes)",
        if_missing_ko: "sc-bytes 또는 X-Forwarded-For 누락 시 반출량·원본 클라이언트 IP 판별 제한",
        if_missing_en: "Missing sc-bytes or X-Forwarded-For limits egress and true client IP attribution",
    },
];

/// Four-step operational incident response playbook paired with each of the 7 attack archetypes.
#[derive(Clone, Copy, Debug)]
pub struct AttackPlaybook {
    pub attack_id: &'static str,
    pub verify_ko: &'static str,
    pub verify_en: &'static str,
    pub contain_ko: &'static str,
    pub contain_en: &'static str,
    pub preserve_ko: &'static str,
    pub preserve_en: &'static str,
    pub recover_ko: &'static str,
    pub recover_en: &'static str,
}

pub const ATTACK_PLAYBOOKS: &[AttackPlaybook] = &[
    AttackPlaybook {
        attack_id: "atk-initial-web",
        verify_ko: "IIS/Exchange 로그에서 의심 URI의 상태 코드(200)와 요청 크기(cs-bytes), 동일 시각대 웹 작업자 프로세스(w3wp.exe)의 하위 프로세스(4688/Sysmon 1) 여부를 대조합니다.",
        verify_en: "Check 200 responses and request sizes (cs-bytes) for suspect URIs in IIS/Exchange logs, and inspect child processes of w3wp.exe (4688/Sysmon 1) at the same timestamp.",
        contain_ko: "해당 웹·메일 서버의 외부 인바운드 접근을 일시 차단하고, 의심 스크립트 파일(.aspx/.jsp/.php)의 실행 권한을 회수하며, 유출된 관리자·서비스 세션을 만료시킵니다.",
        contain_en: "Restrict external inbound access to the affected web/mail server, quarantine suspect scripts (.aspx/.jsp/.php), and revoke active admin/service sessions.",
        preserve_ko: "웹 루트 디렉터리 내 최근 변경 파일의 해시(SHA-256)와 타임스탬프를 보존하고, 앞단 방화벽·WAF 로그와 IIS/Security.evtx를 함께 백업합니다.",
        preserve_en: "Hash (SHA-256) recently modified files under web roots and preserve front-end firewall/WAF logs together with IIS and Security.evtx.",
        recover_ko: "누락된 보안 패치(Exchange CU/SU, 웹 애플리케이션 패치)를 적용하고, 웹셸 제거 후 서버 전체에서 예약 작업·신규 계정·추가 업로드 경로를 재점검합니다.",
        recover_en: "Apply missing security patches (Exchange CU/SU, web app fixes), remove web shells, and audit scheduled tasks, new accounts, and upload paths.",
    },
    AttackPlaybook {
        attack_id: "atk-ad-masterkey",
        verify_ko: "4662 이벤트의 요청 계정·호스트가 정상 도메인 컨트롤러나 등록된 Entra Connect 동기화 서버인지 확인하고, GUID 1131f6ad(해시 복제) 포함 여부를 최우선 확인합니다.",
        verify_en: "Confirm whether the 4662 caller is an authorized DC or registered sync host, prioritizing any GUID 1131f6ad (hash replication) access.",
        contain_ko: "비인가 복제 또는 위조 티켓 정황이 확인되면 관련 계정을 즉시 비활성화하고, 침해된 중간 단말을 네트워크에서 격리합니다.",
        contain_en: "Immediately disable compromised accounts and isolate the originating workstation or jump host if unauthorized replication or forged tickets are confirmed.",
        preserve_ko: "모든 도메인 컨트롤러(DC01, DC02 등)의 Security.evtx와 ADCS 서버 로그, NTDS 권한(ACL) 스냅샷을 수집해 전체 영향 범위를 확정합니다.",
        preserve_en: "Collect Security.evtx from every Domain Controller, ADCS logs, and an AD ACL snapshot to establish full blast radius.",
        recover_ko: "해시 유출이 확인되면 KRBTGT 계정 암호를 최소 10시간 간격으로 2회 교체하고, 고권한 계정·서비스 계정(SPN) 암호를 일괄 변경하며 취약한 ADCS 템플릿을 비활성화합니다.",
        recover_en: "If password hashes were exposed, rotate the KRBTGT password twice (at least 10 hours apart), reset privileged/SPN account passwords, and disable vulnerable ADCS templates.",
    },
    AttackPlaybook {
        attack_id: "atk-lateral-lotl",
        verify_ko: "보고서의 세션(LUID) 단위 기록을 확인해 해당 작업이 변경관리 티켓이 있는 정상 운영자 작업인지, 평소와 다른 출발지 IP·시간대에서 실행됐는지 대조합니다.",
        verify_en: "Review per-session (LUID) records to distinguish change-ticketed administration from unusual source hosts or off-hours execution.",
        contain_ko: "횡적 이동 출발지 호스트를 네트워크 격리하고, 사용된 계정의 활성 Kerberos/NTLM 세션과 원격 관리 접근(RDP/WinRM/SMB)을 차단합니다.",
        contain_en: "Isolate the originating host, invalidate active Kerberos/NTLM sessions for the account, and restrict lateral protocols (RDP/WinRM/SMB).",
        preserve_ko: "이동 경로상 모든 경유 서버의 Security, System, PowerShell Operational, TaskScheduler 로그와 `--emit-triage-script` 수집 결과를 함께 보관합니다.",
        preserve_en: "Preserve Security, System, PowerShell Operational, and TaskScheduler logs from every traversed host alongside `--emit-triage-script` output.",
        recover_ko: "원격으로 등록된 비인가 서비스(7045)·예약 작업(4698)·WMI 영구 구독을 제거하고, 계층형 관리 모델(Tier 0/1/2) 및 관리자 RDP 접근 제한을 적용합니다.",
        recover_en: "Remove unauthorized services (7045), scheduled tasks (4698), and WMI subscriptions; enforce tiered administration and restricted admin RDP.",
    },
    AttackPlaybook {
        attack_id: "atk-antiforensics",
        verify_ko: "로그 삭제(1102/104)나 순번 공백(EventRecordID 불연속), 타임스탬프 역전이 로그 순환 설정·시스템 시계 동기화(NTP) 작업에 의한 것인지 먼저 확인합니다.",
        verify_en: "Verify whether log clears (1102/104), record gaps, or timestamp shifts stem from log rotation policies or legitimate NTP adjustments.",
        contain_ko: "정상 운영 사유가 없는 로그 삭제는 공격자 흔적 인멸 가능성이 높으므로 실행 계정과 해당 호스트를 우선 조사·격리 대상으로 지정합니다.",
        contain_en: "Treat unexplained log clearing as likely anti-forensics; prioritize isolating the executing account and host.",
        preserve_ko: "로컬 로그가 비워졌더라도 인접 서버(DC, 방화벽, 중앙 SIEM, 백업 스냅샷, 파일 시스템 USN/MFT)에서 같은 시간대 간접 증거를 즉시 확보합니다.",
        preserve_en: "Pivot immediately to adjacent evidence sources (DCs, firewalls, central SIEM, snapshots, filesystem USN/MFT) covering the missing time window.",
        recover_ko: "중앙 로그 수집(WEF/Syslog) 실시간 전송을 구성하고, 이벤트 로그 최대 크기 상향 및 로컬 관리자 권한 최소화를 적용합니다.",
        recover_en: "Configure real-time central log forwarding (WEF/Syslog), raise log size limits, and restrict local administrative privileges.",
    },
    AttackPlaybook {
        attack_id: "atk-ransomware",
        verify_ko: "vssadmin/wbadmin/bcdedit 실행(4688)이나 보안 도구 중지(7036/5001), ESXi SSH 활성화가 등록된 백업 솔루션·정기 점검 작업인지 `--profile` 백업 계정·프로세스와 대조합니다.",
        verify_en: "Cross-check vssadmin/wbadmin/bcdedit commands (4688), security-tool stops (7036/5001), or ESXi SSH changes against registered backup accounts and maintenance schedules.",
        contain_ko: "랜섬웨어 사전 징후(CHAIN-010)가 확인되면 암호화 개시 전 즉시 해당 호스트와 공유 스토리지(SMB/NAS), 백업 저장소 간 네트워크 경로를 분리합니다.",
        contain_en: "If pre-ransomware chain indicators (CHAIN-010) appear, immediately sever affected hosts from shared storage (SMB/NAS) and backup repositories before encryption starts.",
        preserve_ko: "호스트를 임의로 재부팅하지 말고 실행 중인 프로세스 목록, 열린 SMB 세션, 최근 생성된 실행 파일, 이벤트 로그 원본을 읽기 전용으로 백업합니다.",
        preserve_en: "Do not reboot prematurely; capture running processes, open SMB sessions, newly dropped binaries, and raw event logs read-only.",
        recover_ko: "오프라인(불변) 백업의 무결성을 먼저 검증하고, 침투 경로와 탈취된 관리자 자격증명을 완전히 교체한 뒤 단계적으로 시스템을 복원합니다.",
        recover_en: "Verify offline/immutable backups first, close the initial entry vector and rotate stolen admin credentials before staged recovery.",
    },
    AttackPlaybook {
        attack_id: "atk-exfil-insider",
        verify_ko: "DB 덤프, 사서함 대량 내보내기, 외부 자동 전달 규칙, 대량 송신 대상 IP와 누적 바이트 수가 인가된 백업·동기화·이관 작업인지 확인합니다.",
        verify_en: "Check whether DB dumps, bulk mailbox exports, external forwarding rules, or high-volume destinations match authorized backup, sync, or migration jobs.",
        contain_ko: "비인가 외부 목적지 IP·도메인을 방화벽·프록시·DNS에서 즉시 차단(추출된 `--export-ioc` CSV 활용)하고, 의심 자동 전달 규칙과 유출 계정의 활성 세션을 폐기합니다.",
        contain_en: "Block unauthorized external IPs/domains at firewall/proxy/DNS (using exported `--export-ioc` CSV) and revoke rogue forwarding rules and active sessions.",
        preserve_ko: "DB 감사 로그, Exchange 사서함 접근 기록, 방화벽·프록시·DNS 로그를 기간 손실 없이 확보해 유출 대상 테이블·메일·파일 규모를 정량 산정합니다.",
        preserve_en: "Preserve DB audit, Exchange mailbox, firewall, proxy, and DNS logs to quantify exact records or files exposed.",
        recover_ko: "개인정보·기밀정보 유출 여부를 판단해 내부 규정 및 법적 통지 절차에 따라 보고하고, 외부 송신(Egress) 허용 목록과 DB 대량 조회 경보를 강화합니다.",
        recover_en: "Assess privacy/regulatory notification obligations and tighten outbound egress allowlists and bulk DB query monitoring.",
    },
    AttackPlaybook {
        attack_id: "atk-credential-perimeter",
        verify_ko: "VPN/RADIUS, Exchange OWA, Linux SSH, AD 4625/4771 로그에서 반복 실패 출발지 IP가 사내 공용 NAT·모바일 메일 앱 설정 오류인지, 직후 실제 로그인 성공(4624/4672)이 발생했는지 확인합니다.",
        verify_en: "Check VPN/RADIUS, OWA, SSH, and AD 4625/4771 logs to distinguish corporate NAT or misconfigured mail clients from external spraying followed by successful logon (4624/4672).",
        contain_ko: "공격 출발지 IP를 방화벽·VPN 게이트웨이에서 즉시 차단하고, 스프레이 이후 로그인에 성공한 계정은 비밀번호 초기화와 모든 활성 VPN/웹메일 세션 강제 종료를 수행합니다.",
        contain_en: "Block attacking source IPs at firewall/VPN gateways, force password resets for any account that succeeded after failures, and revoke all active VPN/webmail sessions.",
        preserve_ko: "로그인에 성공한 계정이 이후 내부 서버(RDP/SMB/AD)나 메일함(전달 규칙·검색)에서 수행한 모든 후속 로그를 동일 시간대 기준으로 수집해 2차 피해를 확인합니다.",
        preserve_en: "Collect all post-logon activity by compromised accounts across internal hosts (RDP/SMB/AD) and mailboxes to rule out secondary compromise.",
        recover_ko: "VPN·웹메일·SSH 외부 접점에 다중 인증(MFA)을 의무화하고, 구형 인증 프로토콜 비활성화·계정 잠금 임계값 및 IP 기반 속도 제한을 적용합니다.",
        recover_en: "Enforce MFA on all external VPN, webmail, and SSH entry points; disable legacy authentication and apply IP rate limiting.",
    },
];

/// Concrete walkthroughs illustrating how the four-state classification behaves on real logs.
#[derive(Clone, Copy, Debug)]
pub struct DecisionScenario {
    pub verdict_code: &'static str,
    pub verdict_ko: &'static str,
    pub verdict_en: &'static str,
    pub title_ko: &'static str,
    pub title_en: &'static str,
    pub observed_ko: &'static str,
    pub observed_en: &'static str,
    pub reasoning_ko: &'static str,
    pub reasoning_en: &'static str,
    pub operator_action_ko: &'static str,
    pub operator_action_en: &'static str,
}

pub const DECISION_SCENARIOS: &[DecisionScenario] = &[
    DecisionScenario {
        verdict_code: "PROVEN_VIOLATION",
        verdict_ko: "침해 확인",
        verdict_en: "Proven Violation",
        title_ko: "사례 1: 비인가 PC에서 도메인 컨트롤러 해시 복제(DCSync) 실행",
        title_en: "Case 1: Unauthorized Workstation Performs Domain Controller Replication (DCSync)",
        observed_ko: "DC01 Security.evtx에서 일반 직원 PC(10.10.24.51)의 계정이 GUID 1131f6ad(Replicating Directory Changes All)를 호출한 Event 4662와 동일 시각대 네트워크 로그온(4624)이 확인됨.",
        observed_en: "DC01 Security.evtx records Event 4662 requesting GUID 1131f6ad (Replicating Directory Changes All) from a standard workstation (10.10.24.51) with matching logon 4624.",
        reasoning_ko: "요청 호스트가 등록된 도메인 컨트롤러(`--dc-hosts` / 자동 추론 목록)가 아니며, 일관성 기준 02(권한·인증 근거)와 04(접근 경로)를 동시에 위반함.",
        reasoning_en: "The caller is not a Domain Controller, violating both Criterion 02 (privilege basis) and Criterion 04 (authorized boundary path).",
        operator_action_ko: "즉시 해당 계정 비활성화, 10.10.24.51 격리, 전체 DC 로그 확보 후 KRBTGT 2회 교체 절차 착수.",
        operator_action_en: "Disable the account immediately, isolate 10.10.24.51, collect all DC logs, and start double KRBTGT rotation.",
    },
    DecisionScenario {
        verdict_code: "PROVEN_BENIGN",
        verdict_ko: "정상 확인",
        verdict_en: "Proven Benign",
        title_ko: "사례 2: 사내 보안 점검 스캐너의 404 대량 탐색 또는 등록된 동기화 계정 조회",
        title_en: "Case 2: Authorized Vulnerability Scanner 404 Sweep or Registered Sync Account Read",
        observed_ko: "IIS 로그에 다수의 `/owa/`, `/.env` 요청이 기록되었으나 모든 응답이 403/404로 차단됐고 200 실행 성공이나 하위 프로세스(4688) 생성이 없음(또는 `--profile`에 등록된 `sync_account`가 1131f6aa 조회만 수행).",
        observed_en: "IIS logs show many `/owa/` and `/.env` probes, all returning 403/404 with zero 200 execution or host child processes (or a registered `sync_account` performing read-only 1131f6aa sync).",
        reasoning_ko: "실제 침투 후속 행위가 부재하고 기준선 프로파일 및 정상 동작 근거가 충족되어 불필요한 긴급 경보에서 제외됨.",
        reasoning_en: "No post-exploitation execution occurred and baseline/benign criteria are satisfied, suppressing unnecessary alert noise.",
        operator_action_ko: "즉시 대응 불필요. 보고서의 '검사 체크리스트' 시트에서 정상 확인 사유만 감사 증적으로 보관.",
        operator_action_en: "No immediate response needed; retain the benign rationale in the inspection checklist sheet for audit records.",
    },
    DecisionScenario {
        verdict_code: "OBSERVABILITY_BLIND_SPOT",
        verdict_ko: "로그 누락·공백 → 2차 확인 후 확정",
        verdict_en: "Observability Blind Spot -> Follow-up Confirmation",
        title_ko: "사례 3: Exchange 웹 요청은 의심스러우나 서버 프로세스 로그(4688/Sysmon)가 빠진 경우",
        title_en: "Case 3: Suspicious Exchange Web Hit Without Host Process Creation Logs (4688/Sysmon)",
        observed_ko: "Exchange HTTPProxy 로그에서 비정상 ECP 경로의 200 응답이 발견됐으나, 분석 입력 폴더에 해당 서버의 Security.evtx(4688)와 PowerShell Operational 로그가 포함되지 않음.",
        observed_en: "Exchange HTTPProxy shows a 200 response on an unusual ECP path, but Security.evtx (4688) and PowerShell Operational logs for that server were not provided.",
        reasoning_ko: "실제 웹셸 명령 실행 여부를 단정할 호스트 로그가 없으므로 추측으로 '안전' 또는 '확정 침해' 처리하지 않고, 누락 채널을 명시해 '추가 수집 필요 로그' 시트에 기록함.",
        reasoning_en: "Without host execution logs, the analyzer refuses to guess safe or compromised; it flags the exact missing channels in the missing-log sheet.",
        operator_action_ko: "`--emit-collect-script collect.ps1`로 생성된 읽기 전용 스크립트를 대상 서버에서 실행해 누락 로그를 수집한 뒤 `--extra-input`으로 재분석해 최종 판정 확정.",
        operator_action_en: "Run the read-only `--emit-collect-script collect.ps1` on the target host, re-run with `--extra-input`, and resolve to Proven Violation or Proven Benign.",
    },
];

/// CLI option documentation entry.
#[derive(Clone, Copy, Debug)]
pub struct CliOptionSpec {
    pub flag: &'static str,
    pub group: &'static str,
    pub default_val: &'static str,
    pub desc_ko: &'static str,
    pub desc_en: &'static str,
}

pub const CLI_OPTIONS: &[CliOptionSpec] = &[
    // Input & Discovery
    CliOptionSpec {
        flag: "<paths...>",
        group: "input",
        default_val: "-",
        desc_ko: "분석할 파일, 폴더, 압축 파일(.zip/.gz/.tar/.tgz) 또는 표준입력(-) 경로(여러 개 지정 가능)",
        desc_en: "One or more log files, directories, archives (.zip/.gz/.tar/.tgz), or stdin (-)",
    },
    CliOptionSpec {
        flag: "--extra-input <path>",
        group: "input",
        default_val: "-",
        desc_ko: "추가 수집한 의심 로그 파일·폴더·압축 파일을 기존 분석에 병합(여러 번 반복 지정 가능)",
        desc_en: "Merge additional suspect log files, folders, or archives into the same run (repeatable)",
    },
    CliOptionSpec {
        flag: "--windows-preset <list>",
        group: "input",
        default_val: "-",
        desc_ko: "실행 중인 Windows 서버의 표준 경로를 읽기 전용으로 자동 탐색(events, ad, exchange, iis, httperr, all)",
        desc_en: "Auto-discover standard live Windows log paths read-only (events, ad, exchange, iis, httperr, all)",
    },
    CliOptionSpec {
        flag: "--mode <offline-dfir|live-companion>",
        group: "input",
        default_val: "offline-dfir",
        desc_ko: "실행 평면 지정(기본값: 수집 로그 오프라인 분석 offline-dfir, 실시간 보조 모드 live-companion)",
        desc_en: "Execution plane mode (default: offline-dfir for collected logs; live-companion for live checks)",
    },
    // Time & Scope
    CliOptionSpec {
        flag: "--date <YYYY-MM-DD | START..END | all>",
        group: "time",
        default_val: "all",
        desc_ko: "분석 대상 날짜 또는 포함 기간 범위 지정(UTC 기준, 예: 2026-12-10..2026-12-17)",
        desc_en: "Filter events by single UTC date or inclusive date range (e.g., 2026-12-10..2026-12-17)",
    },
    CliOptionSpec {
        flag: "--time-range <HH:MM-HH:MM>",
        group: "time",
        default_val: "-",
        desc_ko: "선택한 날짜 내에서 특정 시간 구간(UTC)만 집중 분석",
        desc_en: "Optional UTC time-of-day window within the selected date(s)",
    },
    CliOptionSpec {
        flag: "--from <ISO-8601> / --to <ISO-8601>",
        group: "time",
        default_val: "-",
        desc_ko: "초 단위까지 정확한 분석 시작·종료 시각(UTC ISO-8601) 지정",
        desc_en: "Explicit UTC start and end ISO-8601 timestamps",
    },
    CliOptionSpec {
        flag: "--tz <utc|kst|+09:00|-05:00>",
        group: "time",
        default_val: "utc",
        desc_ko: "보고서 표시 시각 및 시간대별 집계 기준 오프셋(한국 운영 환경은 --tz kst 권장)",
        desc_en: "Display and hourly-bucket timezone offset (use --tz kst for Korea Standard Time)",
    },
    CliOptionSpec {
        flag: "--scope <label>",
        group: "time",
        default_val: "-",
        desc_ko: "Excel 및 HTML 보고서 상단에 표시할 조사 범위·사건명 라벨",
        desc_en: "Custom investigation scope label printed in Excel and HTML report headers",
    },
    // Reports & Exports
    CliOptionSpec {
        flag: "--report-xlsx <path>",
        group: "output",
        default_val: "-",
        desc_ko: "실무·경영진용 Excel(.xlsx) 통합 보고서 생성(기본적으로 같은 이름의 .html 보고서도 함께 생성)",
        desc_en: "Write data-driven Excel (.xlsx) workbook (also emits sibling .html unless --no-html)",
    },
    CliOptionSpec {
        flag: "--report-html <path>",
        group: "output",
        default_val: "-",
        desc_ko: "단일 파일 인터랙티브 HTML 보안 분석 보고서(.html) 별도 경로에 생성",
        desc_en: "Write standalone single-file HTML security analysis report to an explicit path",
    },
    CliOptionSpec {
        flag: "--no-html",
        group: "output",
        default_val: "off",
        desc_ko: "--report-xlsx 지정 시 자동 생성되는 동반 .html 보고서 생략",
        desc_en: "Skip automatic sibling .html report generation when using --report-xlsx",
    },
    CliOptionSpec {
        flag: "--report-md <path>",
        group: "output",
        default_val: "-",
        desc_ko: "티켓·위키 첨부용 Markdown(.md) 포렌식 요약 보고서 생성",
        desc_en: "Write Markdown (.md) forensic summary report suitable for tickets or wikis",
    },
    CliOptionSpec {
        flag: "--report-csv <path>",
        group: "output",
        default_val: "-",
        desc_ko: "시간순 정밀 분석·외부 도구 연계용 RFC-4180 타임라인 CSV 출력",
        desc_en: "Write RFC-4180 forensic timeline CSV for external analysis tools",
    },
    CliOptionSpec {
        flag: "--report-json <path>",
        group: "output",
        default_val: "-",
        desc_ko: "자동화 파이프라인·SIEM 연계용 전체 구조화 JSON(스키마 fdai.log_win_dfir.v4) 출력",
        desc_en: "Write complete structured JSON report (schema fdai.log_win_dfir.v4)",
    },
    CliOptionSpec {
        flag: "--export-ioc <path.csv>",
        group: "output",
        default_val: "-",
        desc_ko: "탐지된 악성 의심 IP·계정·URI·호스트를 중복 제거한 IoC CSV로 내보내기(방화벽·EDR 차단용)",
        desc_en: "Export deduplicated actionable IoCs (IP, account, URI, host) as CSV for blocking",
    },
    CliOptionSpec {
        flag: "--max-timeline <N> / --top <N>",
        group: "output",
        default_val: "5000 / 20",
        desc_ko: "Excel 타임라인 최대 행 수(기본 5000) 및 IIS URL/IP/UA 상위 랭킹 수(기본 20)",
        desc_en: "Max Excel timeline rows (default 5000) and Top-N IIS rankings (default 20)",
    },
    CliOptionSpec {
        flag: "--lang <ko|en>",
        group: "output",
        default_val: "ko",
        desc_ko: "보고서 및 매뉴얼 설명 언어 선택(한국어 ko / 영어 en)",
        desc_en: "Output explanation language for reports and manual (ko or en)",
    },
    // Environment & Tuning
    CliOptionSpec {
        flag: "--dc-hosts <DC01,DC02>",
        group: "tuning",
        default_val: "자동 추론",
        desc_ko: "사내 도메인 컨트롤러 호스트명 명시(생략 시 로그 패턴에서 자동 추론, DCSync 판정 정밀화)",
        desc_en: "Explicit Domain Controller hostnames (auto-inferred when omitted; improves DCSync precision)",
    },
    CliOptionSpec {
        flag: "--profile <path>",
        group: "tuning",
        default_val: "-",
        desc_ko: "사내 환경 기준선 프로파일(JSON 또는 key:value: DC, Exchange, VDI, NAT, 동기화·백업 계정)",
        desc_en: "Enterprise baseline profile (JSON or key:value: DC, Exchange, VDI, NAT, sync/backup accounts)",
    },
    CliOptionSpec {
        flag: "--allowlist <path>",
        group: "tuning",
        default_val: "-",
        desc_ko: "인가된 보안 점검 스캐너·NAT·유지보수 IP 및 계정 허용목록 파일",
        desc_en: "Authorized scanner, NAT, or maintenance IP/account allowlist file",
    },
    CliOptionSpec {
        flag: "--ioc-file <path>",
        group: "tuning",
        default_val: "-",
        desc_ko: "오프라인 위협 인텔리전스 IoC 목록(IP·도메인·해시·URL, 줄 단위 또는 CSV) 대조",
        desc_en: "Offline Threat Intelligence IoC list (IPs, domains, hashes, URLs; line or CSV)",
    },
    // Follow-up & Triage
    CliOptionSpec {
        flag: "--emit-collect-script <path.ps1>",
        group: "followup",
        default_val: "-",
        desc_ko: "누락된 교차 검증 로그와 SHA-256 해시를 안전하게 수집하는 읽기 전용 PowerShell 스크립트 생성",
        desc_en: "Emit a read-only PowerShell script to collect missing corroborating logs with SHA-256 hashes",
    },
    CliOptionSpec {
        flag: "--emit-triage-script <path.ps1>",
        group: "followup",
        default_val: "-",
        desc_ko: "랜섬웨어 사전 징후 및 AD 상태 점검용 맞춤형 읽기 전용 PowerShell 트리아지 스크립트 생성",
        desc_en: "Emit a tailored read-only PowerShell live triage script for pre-ransomware and AD checks",
    },
    CliOptionSpec {
        flag: "--ingest-probe-result <path>",
        group: "followup",
        default_val: "-",
        desc_ko: "읽기 전용 2차 확인 스크립트가 수집한 JSON 결과를 재반영해 '추가 확인 필요' 항목 확정",
        desc_en: "Ingest read-only probe result JSON to resolve Inconclusive items on re-analysis",
    },
    CliOptionSpec {
        flag: "--export-invariant-receipts <path>",
        group: "followup",
        default_val: "-",
        desc_ko: "검증 완료된 로그 일관성 위반 증적(JSON)을 상위 관제 연계용으로 내보내기",
        desc_en: "Export verified cross-log consistency violation receipts JSON for upstream correlation",
    },
    // Privacy & Runtime
    CliOptionSpec {
        flag: "--mask-scope <none|all|ip|account>",
        group: "privacy",
        default_val: "대화형 선택",
        desc_ko: "보고서 내 IP 및 계정명 가명화 범위 세밀 제어(--mask-pii = all, --no-mask-pii = none)",
        desc_en: "Granular pseudonymization scope for IPs and accounts (--mask-pii = all, --no-mask-pii = none)",
    },
    CliOptionSpec {
        flag: "--non-interactive / -y / --quiet",
        group: "privacy",
        default_val: "off",
        desc_ko: "배치·스케줄러 자동 실행 시 대화형 프롬프트 및 진행 로그 생략(기본 무가명화, 필요 시 --mask-scope 병행)",
        desc_en: "Disable interactive prompts (-y/--non-interactive) and progress output (--quiet) for automation",
    },
];

/// Output artifact produced by `fdai-log-win`.
#[derive(Clone, Copy, Debug)]
pub struct OutputArtifactSpec {
    pub kind: &'static str,
    pub option: &'static str,
    pub audience_ko: &'static str,
    pub audience_en: &'static str,
    pub contents_ko: &'static str,
    pub contents_en: &'static str,
}

pub const OUTPUT_ARTIFACTS: &[OutputArtifactSpec] = &[
    OutputArtifactSpec {
        kind: "Excel 통합문서 (.xlsx)",
        option: "--report-xlsx",
        audience_ko: "보안 담당자 · 인프라 관리자 · 경영진 보고",
        audience_en: "Security analysts, infrastructure admins, executives",
        contents_ko: "데이터가 존재하는 시트만 자동 생성(최대 20여 개 시트): 요약 대시보드, 서버별 현황, 4분류 사건, 누락 로그, 킬체인, 자격증명 탈취, IIS/HTTPERR, 우선순위 조치 계획, 전체 검사 체크리스트, 증거 SHA-256 보관 대장.",
        contents_en: "Data-driven workbook (zero empty sheets): executive summary, server overview, 4-state incidents, missing logs, kill chains, credential funnel, IIS/HTTPERR, prioritized remediation, full inspection checklist, and SHA-256 custody log.",
    },
    OutputArtifactSpec {
        kind: "단일 HTML 보고서 (.html)",
        option: "--report-html (또는 --report-xlsx 동반 자동 생성)",
        audience_ko: "브라우저 즉시 열람 · 팀 내 공유",
        audience_en: "Immediate browser review & team sharing",
        contents_ko: "외부 네트워크 없이 브라우저로 바로 여는 분석 결과서. 서버별 문제 요약, 인라인 SVG 차트, P0→P3 인터랙티브 조치 체크리스트 포함.",
        contents_en: "Offline browser report featuring server-by-server summaries, inline SVG charts, and an interactive P0-P3 remediation checklist.",
    },
    OutputArtifactSpec {
        kind: "IoC 차단 목록 (.csv)",
        option: "--export-ioc",
        audience_ko: "방화벽 · EDR · 프록시 운영자",
        audience_en: "Firewall, EDR, and proxy operators",
        contents_ko: "중복 제거된 의심 IP, 계정, URI, 호스트 목록을 즉시 차단 규칙으로 투입할 수 있는 CSV 형식으로 출력.",
        contents_en: "Deduplicated suspect IPs, accounts, URIs, and hosts formatted for firewall/EDR blocklists.",
    },
    OutputArtifactSpec {
        kind: "타임라인 CSV (.csv)",
        option: "--report-csv",
        audience_ko: "침해사고 포렌식 분석가",
        audience_en: "DFIR investigators",
        contents_ko: "RFC-4180 호환 시간순 이벤트·탐지 타임라인. Excel, Splunk, Kusto 등 외부 분석 도구로 바로 가져오기 가능.",
        contents_en: "RFC-4180 chronological timeline ready for import into spreadsheets or SIEM tools.",
    },
    OutputArtifactSpec {
        kind: "구조화 JSON (.json)",
        option: "--report-json",
        audience_ko: "자동화 스크립트 · 관제 연계",
        audience_en: "Automation pipelines & SOC integration",
        contents_ko: "전체 탐지·통계·증적 메타데이터를 `fdai.log_win_dfir.v4` 스키마로 직렬화.",
        contents_en: "Complete findings, statistics, and custody metadata serialized under schema `fdai.log_win_dfir.v4`.",
    },
    OutputArtifactSpec {
        kind: "Markdown 요약 (.md)",
        option: "--report-md",
        audience_ko: "이슈 트래커 · 사내 위키 기록",
        audience_en: "Issue trackers & internal wikis",
        contents_ko: "핵심 침해 요약과 주요 탐지 표를 텍스트 기반 보고서로 간결하게 출력.",
        contents_en: "Concise text summary and findings tables ready to paste into tickets or wikis.",
    },
    OutputArtifactSpec {
        kind: "읽기 전용 수집·트리아지 스크립트 (.ps1)",
        option: "--emit-collect-script / --emit-triage-script",
        audience_ko: "현장 서버 관리자",
        audience_en: "On-site server administrators",
        contents_ko: "변경 명령 없이 누락 로그 복사·SHA-256 해시 기록 또는 AD/랜섬웨어 사전 상태 스냅샷을 수집하는 PowerShell 스크립트.",
        contents_en: "Read-only PowerShell scripts that collect missing logs with SHA-256 hashes or capture live AD/pre-ransomware triage snapshots.",
    },
];

/// Recommended 5-minute reading order for the generated Excel workbook.
#[derive(Clone, Copy, Debug)]
pub struct SheetReadingStep {
    pub step: &'static str,
    pub sheet_ko: &'static str,
    pub sheet_en: &'static str,
    pub focus_ko: &'static str,
    pub focus_en: &'static str,
}

pub const EXCEL_READING_STEPS: &[SheetReadingStep] = &[
    SheetReadingStep {
        step: "STEP 1",
        sheet_ko: "요약 대시보드 · 서버별 문제 현황",
        sheet_en: "Executive Summary & Server Overview",
        focus_ko: "전체 위험 수준과 어느 서버(DC, Exchange, 웹서버 등)에 문제가 집중됐는지 1분 내에 파악합니다.",
        focus_en: "Identify overall risk level and which specific servers concentrate the findings within one minute.",
    },
    SheetReadingStep {
        step: "STEP 2",
        sheet_ko: "4분류 통합 사건 · 인시던트 스토리라인",
        sheet_en: "Four-State Consolidated Incidents & Storylines",
        focus_ko: "'침해 확인(PROVEN_VIOLATION)' 항목과 시간순으로 연결된 공격 서사(진입→이동→목표)를 최우선 확인합니다.",
        focus_en: "Review Proven Violations first and trace the connected chronological narrative from entry to objective.",
    },
    SheetReadingStep {
        step: "STEP 3",
        sheet_ko: "추가 수집 필요 로그 (누락·공백)",
        sheet_en: "Missing Corroborating Log Requests",
        focus_ko: "판단을 보류하거나 '로그 누락·공백'으로 표시된 서버와 정확한 누락 채널(4688/4662/Sysmon 등)을 확인합니다.",
        focus_en: "Check which servers lacked key channels (4688/4662/Sysmon) and caused blind spots or inconclusive ratings.",
    },
    SheetReadingStep {
        step: "STEP 4",
        sheet_ko: "탐지 상세 가이드 · 킬체인 · 자격증명 탈취",
        sheet_en: "Findings Guide, Kill Chains & Credential Funnel",
        focus_ko: "각 규칙별 샘플 원문 로그, 정상 작업 확인(오탐 점검) 기준, 추출된 IoC(IP/계정/URI)를 대조합니다.",
        focus_en: "Inspect raw log excerpts, false-positive verification checks, and extracted IoCs per finding.",
    },
    SheetReadingStep {
        step: "STEP 5",
        sheet_ko: "우선순위 조치 계획 (P0 → P3)",
        sheet_en: "Prioritized Remediation Plan (P0 -> P3)",
        focus_ko: "즉시 격리(P0), 단기 차단(P1), 설정 강화(P2), 모니터링 보강(P3) 순으로 실무 조치에 착수합니다.",
        focus_en: "Execute containment (P0), short-term blocking (P1), hardening (P2), and monitoring updates (P3) in order.",
    },
    SheetReadingStep {
        step: "STEP 6",
        sheet_ko: "전체 검사 체크리스트 · 증거 파일 현황(SHA-256)",
        sheet_en: "Full Inspection Checklist & Evidence Custody (SHA-256)",
        focus_ko: "탐지가 0건인 항목도 실제 검사가 수행됐음을 확인하고, 분석에 사용된 원본 파일의 SHA-256 해시를 감사 증적으로 보관합니다.",
        focus_en: "Verify that zero-hit rules were genuinely evaluated and archive SHA-256 hashes of all analyzed input files.",
    },
];

/// Operational troubleshooting & FAQ entry.
#[derive(Clone, Copy, Debug)]
pub struct FaqItem {
    pub q_ko: &'static str,
    pub q_en: &'static str,
    pub a_ko: &'static str,
    pub a_en: &'static str,
}

pub const TROUBLESHOOTING_FAQS: &[FaqItem] = &[
    FaqItem {
        q_ko: "실행 중인 운영 서버에서 Security.evtx를 바로 분석해도 안전한가요? 접근 거부 오류가 날 때는 어떻게 하나요?",
        q_en: "Is it safe to analyze Security.evtx on a live server, and what if Access Denied occurs?",
        a_ko: "fdai-log-win은 Windows 공유 읽기 모드(Read-Only Share Mode)로 파일을 열어 원본 로그를 수정하거나 잠그지 않습니다. 다만 C:\\Windows\\System32\\winevt\\Logs\\Security.evtx 경로는 Windows 정책상 관리자 권한이 필요하므로, 관리자 PowerShell에서 실행하거나 `wevtutil epl Security C:\\Temp\\Security.evtx`로 읽기 전용 사본을 떠서 일반 권한으로 분석하는 것을 권장합니다.",
        a_en: "fdai-log-win opens files in Windows read-only share mode without modifying or locking active logs. Because Security.evtx requires elevated read permissions by default, run from an Administrator console or export a copy via `wevtutil epl Security C:\\Temp\\Security.evtx` for offline analysis.",
    },
    FaqItem {
        q_ko: "한글 Windows 이벤트 뷰어에서 내보낸 CSV·XML 파일의 한글이 깨지거나 이벤트가 적게 읽힙니다.",
        q_en: "Korean text in Event Viewer CSV/XML exports appears garbled or fewer events are parsed.",
        a_ko: "UTF-8, UTF-16 LE/BE, CP949(EUC-KR) 인코딩과 한글/영문 컬럼 헤더를 모두 자동 감지합니다. 다만 이벤트 뷰어에서 요약 표만 복사한 파일은 원본 XML 필드가 빠져 정밀 분석이 제한되므로, 가능하면 원본 이진 `.evtx` 파일 그대로 분석하는 것이 가장 정확하고 빠릅니다.",
        a_en: "UTF-8, UTF-16 LE/BE, CP949, and both Korean/English headers are auto-detected. However, tabular CSV exports omit detailed XML event fields; whenever possible, supply the native binary `.evtx` files directly.",
    },
    FaqItem {
        q_ko: "분석 결과에 '로그 누락·공백(OBSERVABILITY_BLIND_SPOT)' 항목이 많이 표시됩니다.",
        q_en: "Many items appear as Observability Blind Spot in the report.",
        a_ko: "실제 침해가 아니라 해당 규칙을 판별하기 위한 특정 로그 채널(예: DC의 4662, 호스트의 4688 명령줄, PowerShell 4104, Sysmon)이 입력 폴더에 없거나 서버 감사 정책에서 꺼져 있다는 뜻입니다. `--emit-collect-script collect.ps1`로 누락 로그만 모으는 스크립트를 생성해 2차 수집 후 재분석하면 공백을 해소할 수 있습니다.",
        a_en: "This means required log channels (such as DC Event 4662, 4688 command lines, PowerShell 4104, or Sysmon) were missing from the input or disabled in audit policy. Run `--emit-collect-script collect.ps1` to gather the missing channels and re-analyze.",
    },
    FaqItem {
        q_ko: "사내 취약점 스캐너, 백업 서버, 공용 NAT 게이트웨이 때문에 정상 작업이 반복 탐지됩니다.",
        q_en: "Internal scanners, backup servers, or shared NAT gateways trigger repeated alerts.",
        a_ko: "공용 NAT는 동일 IP에서 5명 이상 정상 로그인 사용자가 확인되면 자동으로 과탐을 완화합니다. 사내 스캐너·백업 서버·Entra Connect 동기화 계정·Exchange/VDI 중계 서버는 07장의 예시처럼 `--profile` 및 `--allowlist` 파일에 등록해 두면 매 점검마다 일관되게 정상 작업으로 분리됩니다.",
        a_en: "Shared NAT gateways with >=5 distinct valid users are automatically softened. Register authorized scanners, backup accounts/processes, Entra Connect sync accounts, and relay hosts in `--profile` and `--allowlist` files as shown in Section 07.",
    },
    FaqItem {
        q_ko: "IIS 로그 시간과 Windows 이벤트 로그 시간이 9시간 차이 납니다.",
        q_en: "IIS log timestamps and Windows Event Log timestamps differ by 9 hours.",
        a_ko: "IIS W3C 로그는 기본적으로 UTC 시각으로 기록되고 Windows 이벤트 뷰어는 로컬 시간(KST)으로 표시됩니다. fdai-log-win은 내부적으로 모든 이벤트를 UTC로 정규화한 뒤 교차 대조하므로 시간 차이가 자동 보정됩니다. 보고서 출력 시 한국 시간으로 보려면 `--tz kst` 옵션을 지정하세요.",
        a_en: "IIS W3C defaults to UTC while Windows Event Viewer displays local time. fdai-log-win normalizes all timestamps to UTC internally before correlation; pass `--tz kst` (or `+09:00`) to render report timestamps in local time.",
    },
    FaqItem {
        q_ko: "수 GB 규모의 대용량 로그 폴더를 분석할 때 속도를 높이거나 메모리를 아끼는 방법이 있나요?",
        q_en: "How can I speed up analysis or bound output size on multi-gigabyte log archives?",
        a_ko: "2단계 스트리밍 처리로 대용량 로그도 일정 메모리 범위에서 분석됩니다. 사고 발생 시점이 대략 알려져 있다면 `--date 2026-12-10..2026-12-17` 또는 `--time-range`로 조사 기간을 좁히고, 사전 점검 시 `fdai-log-win inspect <경로>`로 파일 구성과 기간 범위를 먼저 확인하면 불필요한 대기 시간을 줄일 수 있습니다.",
        a_en: "Two-tier streaming bounds memory usage even on multi-GB logs. Run `fdai-log-win inspect <path>` first to check date spans and formats, then narrow the scan with `--date` or `--time-range` when investigating a specific incident window.",
    },
    FaqItem {
        q_ko: "폐쇄망·망분리 환경에서도 실행 파일과 이 HTML 매뉴얼이 완전히 동작하나요?",
        q_en: "Do both the executable and this HTML manual work in air-gapped networks?",
        a_ko: "네. 실행 파일은 외부 런타임 설치 없이 단독 실행되며 외부 서버로 어떠한 데이터도 전송하지 않습니다. 이 HTML 매뉴얼 역시 외부 CSS·JS·웹폰트 참조 없이 단일 파일에 모든 텍스트·스타일·다이어그램이 내장되어 오프라인 환경에서 그대로 열람하고 인쇄할 수 있습니다.",
        a_en: "Yes. The binary runs standalone with zero external network transmission, and this HTML manual embeds all CSS, JavaScript, and SVG diagrams inline for fully offline viewing and printing.",
    },
];

/// Plain-language security & log glossary entry.
#[derive(Clone, Copy, Debug)]
pub struct GlossaryEntry {
    pub term: &'static str,
    pub meaning_ko: &'static str,
    pub meaning_en: &'static str,
}

pub const GLOSSARY_ENTRIES: &[GlossaryEntry] = &[
    GlossaryEntry {
        term: "DCSync (GUID 1131f6aa / 1131f6ad)",
        meaning_ko: "공격자가 도메인 컨트롤러인 것처럼 위장해 AD 디렉터리 복제 프로토콜로 전체 계정의 암호 해시를 추출하는 기법. `1131f6ad`는 암호 해시 복제 권한으로 가장 위험합니다.",
        meaning_en: "Impersonating a Domain Controller to pull password hashes via directory replication. GUID `1131f6ad` grants secret/hash replication and is critical.",
    },
    GlossaryEntry {
        term: "Kerberoasting (RC4 / 0x17)",
        meaning_ko: "서비스 계정(SPN)에 발급된 Kerberos 서비스 티켓(특히 구형 RC4 암호화)을 대량 수집한 뒤 오프라인에서 암호를 추측해 탈취하는 기법입니다.",
        meaning_en: "Requesting Kerberos service tickets (especially weak RC4 0x17) for SPN accounts to crack service passwords offline.",
    },
    GlossaryEntry {
        term: "Golden / Silver Ticket",
        meaning_ko: "KRBTGT 또는 서비스 계정의 암호 해시를 탈취해 도메인 컨트롤러 인증 없이 위조 Kerberos 티켓(TGT/TGS)을 직접 만들어 사용하는 기법입니다.",
        meaning_en: "Forging Kerberos TGT (Golden) or TGS (Silver) tickets offline using stolen KRBTGT or service account hashes, bypassing normal DC logon checks.",
    },
    GlossaryEntry {
        term: "ADCS ESC1 ~ ESC8",
        meaning_ko: "Active Directory 인증서 서비스(ADCS)의 템플릿 설정 오류나 NTLM 중계 취약점을 악용해 관리자 권한 인증서를 부정 발급받는 공격 유형입니다.",
        meaning_en: "Abusing misconfigured AD Certificate Services templates or NTLM relay endpoints to enroll administrative certificates.",
    },
    GlossaryEntry {
        term: "LOLBin / LOTL",
        meaning_ko: "Living off the Land. 별도 악성 파일 대신 Windows에 기본 내장된 정상 관리 도구(PowerShell, certutil, wmic, mshta, regsvr32 등)를 공격에 악용하는 방식입니다.",
        meaning_en: "Living off the Land: abusing legitimate built-in OS tools (PowerShell, certutil, wmic, mshta) instead of dropping custom malware.",
    },
    GlossaryEntry {
        term: "Web Shell (웹셸)",
        meaning_ko: "웹·메일 서버에 업로드해 HTTP 요청만으로 서버 내부 명령을 원격 실행할 수 있게 만드는 소형 스크립트 파일(.aspx, .jsp, .php 등)입니다.",
        meaning_en: "A small server-side script (.aspx, .jsp, .php) uploaded to a web or mail server to execute host commands over HTTP.",
    },
    GlossaryEntry {
        term: "Shadow Copy (VSS)",
        meaning_ko: "Windows 볼륨 섀도 복사본 백업 기능. 랜섬웨어는 파일 암호화 직전 복구를 막기 위해 `vssadmin delete shadows` 등으로 이를 먼저 삭제합니다.",
        meaning_en: "Windows Volume Shadow Copy backup snapshots, typically deleted via `vssadmin`/`wbadmin` immediately prior to ransomware encryption.",
    },
    GlossaryEntry {
        term: "LUID (Logon Session ID)",
        meaning_ko: "Windows에서 로그인 세션 하나마다 부여하는 고유 식별자. 같은 관리자 계정을 여러 사람이 써도 세션별로 행위를 분리해 오탐을 방지합니다.",
        meaning_en: "Locally Unique Identifier assigned per Windows logon session, used to isolate concurrent sessions sharing the same admin account.",
    },
    GlossaryEntry {
        term: "EventRecordID / USN",
        meaning_ko: "Windows 이벤트 로그와 NTFS 파일 시스템에 순차적으로 증가하며 부여되는 일련번호. 번호가 비어 있거나 역전되면 로그 삭제·변조 가능성을 의심할 수 있습니다.",
        meaning_en: "Monotonically increasing sequence numbers in EVTX logs and NTFS journals; unexpected gaps or reversals signal potential tampering.",
    },
    GlossaryEntry {
        term: "X-Forwarded-For (XFF)",
        meaning_ko: "로드밸런서나 리버스 프록시 뒤에 있는 웹 서버가 원래 외부 클라이언트 IP를 기록하기 위해 사용하는 HTTP 헤더입니다.",
        meaning_en: "HTTP header recording the original external client IP behind a load balancer or reverse proxy.",
    },
    GlossaryEntry {
        term: "MITRE ATT&CK",
        meaning_ko: "사이버 공격자의 실제 전술(Tactic)과 기술(Technique, 예: T1003.006)을 표준 분류 번호로 정리한 국제 지식 체계입니다.",
        meaning_en: "Standardized global knowledge base classifying adversary tactics and techniques (e.g., T1003.006).",
    },
    GlossaryEntry {
        term: "IoC (침해 지표)",
        meaning_ko: "Indicator of Compromise. 공격에 사용된 악성 IP, 도메인, 파일 해시, 의심 URL, 침해 계정 등 탐지·차단에 바로 활용할 수 있는 식별 정보입니다.",
        meaning_en: "Indicators of Compromise: actionable artifacts such as malicious IPs, domains, hashes, URLs, or compromised accounts.",
    },
    GlossaryEntry {
        term: "Chain of Custody (증거 보관 연속성)",
        meaning_ko: "분석에 사용한 원본 로그 파일이 수집 이후 변경되지 않았음을 SHA-256 해시와 시각 기록으로 증명하는 포렌식 원칙입니다.",
        meaning_en: "Forensic integrity record proving analyzed source logs remained unaltered via SHA-256 digests and timestamps.",
    },
];

/// Sample baseline profile file (`--profile`) in key:value format.
pub const SAMPLE_PROFILE_KV: &str = r#"# fdai-log-win 사내 환경 기준선 프로파일 예시 (--profile company_profile.txt)
# 도메인 컨트롤러 호스트명 (DCSync 정상 복제 주체 식별)
dc:DC01
dc:DC02

# 공용 중계 서버 / Exchange / VDI / NAT 게이트웨이
exchange:EXCH01
vdi:VDI-GW01
nat:10.20.0.1

# 인가된 디렉터리 동기화 계정 (1131f6aa 조회만 허용, 1131f6ad 해시 복제는 예외 불가)
sync_account:MSOL_a1b2c3d4
sync_account:svc_sharepoint_sync

# 인가된 백업 서비스 계정 및 백업 프로세스
backup_account:svc_veeam_backup
backup_process:Veeam.Backup.Agent.exe"#;

/// Sample baseline profile file (`--profile`) in JSON format.
pub const SAMPLE_PROFILE_JSON: &str = r#"{
  "dc_hosts": ["DC01", "DC02"],
  "exchange_hosts": ["EXCH01"],
  "vdi_hosts": ["VDI-GW01"],
  "nat_ips": ["10.20.0.1"],
  "sync_accounts": ["MSOL_a1b2c3d4"],
  "backup_accounts": ["svc_veeam_backup"],
  "backup_processes": ["Veeam.Backup.Agent.exe"]
}"#;

/// Sample allowlist file (`--allowlist`).
pub const SAMPLE_ALLOWLIST: &str = r#"# 인가된 취약점 스캐너 / 정기 유지보수 허용목록 (--allowlist trusted.txt)
ip:10.30.5.10
ip:10.30.5.11
account:svc_nessus_scanner
account:svc_monitoring"#;

/// Sample offline IoC file (`--ioc-file`).
pub const SAMPLE_IOC_FILE: &str = r#"# 오프라인 위협 인텔리전스 IoC 목록 (--ioc-file threat_iocs.csv)
# 형식: 한 줄에 하나 또는 CSV 첫 번째 열 (IP, 도메인, URL 경로, 파일 해시)
203.0.113.45,ip,KISA 공지 C2 서버
198.51.100.77,ip,의심 외부 스캐너
malicious-update.example,domain,피싱 배포 도메인
/owa/auth/x.aspx,uri,알려진 웹셸 경로
e3b0c44298fc1c149afbf4c8996fb924,hash,의심 실행 파일 해시"#;

impl AuditPolicyItem {
    #[must_use]
    pub fn policy_path(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.policy_path_en, self.policy_path_ko)
    }

    #[must_use]
    pub fn purpose(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.purpose_en, self.purpose_ko)
    }

    #[must_use]
    pub fn if_missing(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.if_missing_en, self.if_missing_ko)
    }
}

impl AttackPlaybook {
    #[must_use]
    pub fn verify(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.verify_en, self.verify_ko)
    }

    #[must_use]
    pub fn contain(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.contain_en, self.contain_ko)
    }

    #[must_use]
    pub fn preserve(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.preserve_en, self.preserve_ko)
    }

    #[must_use]
    pub fn recover(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.recover_en, self.recover_ko)
    }
}

impl DecisionScenario {
    #[must_use]
    pub fn verdict(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.verdict_en, self.verdict_ko)
    }

    #[must_use]
    pub fn title(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.title_en, self.title_ko)
    }

    #[must_use]
    pub fn observed(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.observed_en, self.observed_ko)
    }

    #[must_use]
    pub fn reasoning(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.reasoning_en, self.reasoning_ko)
    }

    #[must_use]
    pub fn operator_action(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.operator_action_en, self.operator_action_ko)
    }
}

impl CliOptionSpec {
    #[must_use]
    pub fn desc(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.desc_en, self.desc_ko)
    }
}

impl OutputArtifactSpec {
    #[must_use]
    pub fn audience(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.audience_en, self.audience_ko)
    }

    #[must_use]
    pub fn contents(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.contents_en, self.contents_ko)
    }
}

impl SheetReadingStep {
    #[must_use]
    pub fn sheet(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.sheet_en, self.sheet_ko)
    }

    #[must_use]
    pub fn focus(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.focus_en, self.focus_ko)
    }
}

impl FaqItem {
    #[must_use]
    pub fn question(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.q_en, self.q_ko)
    }

    #[must_use]
    pub fn answer(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.a_en, self.a_ko)
    }
}

impl GlossaryEntry {
    #[must_use]
    pub fn meaning(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.meaning_en, self.meaning_ko)
    }
}

/// Find the 4-step field response playbook for a given attack archetype ID.
#[must_use]
pub fn playbook_for_attack(attack_id: &str) -> Option<&'static AttackPlaybook> {
    ATTACK_PLAYBOOKS.iter().find(|p| p.attack_id == attack_id)
}

/// Render the recommended Windows / AD / Sysmon / IIS audit policy prerequisite table (Section 02).
pub(crate) fn render_audit_policy_block(out: &mut String, loc: WorkbookLocale) {
    let _ = writeln!(
        out,
        r##"  <h3 class="sub-heading">{h_aud}</h3>
  <p class="sub-intro">{p_aud}</p>
  <table class="manual-table">
    <thead>
      <tr>
        <th style="width:15%;">{th_id}</th>
        <th style="width:17%;">{th_ch}</th>
        <th style="width:26%;">{th_pol}</th>
        <th style="width:23%;">{th_pur}</th>
        <th style="width:19%;">{th_mis}</th>
      </tr>
    </thead>
    <tbody>"##,
        h_aud = loc.pick(
            "2.1 Prerequisite Windows, AD & IIS Audit Policies (14 Core Event Groups)",
            "2.1 사전 확인: Windows · AD · IIS 권장 감사 정책 (핵심 이벤트 14종)"
        ),
        p_aud = loc.pick(
            "Some high-value events (such as 4662 DS Access, 4688 command-line auditing, and PowerShell 4104) are disabled by default on Windows. Verify these settings beforehand to minimize blind spots.",
            "Windows 기본 설정에서는 일부 핵심 이벤트(4662 디렉터리 액세스, 4688 명령줄 기록, PowerShell 4104 등)가 꺼져 있습니다. 사전 점검 또는 정기 보안 감사 시 아래 설정을 활성화해 두면 '로그 누락·공백' 구간을 크게 줄일 수 있습니다."
        ),
        th_id = loc.pick("Event ID / Field", "이벤트 ID · 항목"),
        th_ch = loc.pick("Log Channel", "기록 채널"),
        th_pol = loc.pick("Audit Policy / GPO Setting", "활성화 위치 (GPO · 설정)"),
        th_pur = loc.pick("What It Enables", "확인 가능한 행위"),
        th_mis = loc.pick("Impact When Missing", "미설정 시 영향"),
    );

    for item in AUDIT_POLICY_ITEMS {
        let _ = writeln!(
            out,
            r##"      <tr>
        <td class="cell-mono"><strong>{id}</strong></td>
        <td class="cell-mono">{ch}</td>
        <td>{pol}</td>
        <td>{pur}</td>
        <td class="cell-sub">{mis}</td>
      </tr>"##,
            id = esc(item.event_id),
            ch = esc(item.channel),
            pol = esc(item.policy_path(loc)),
            pur = esc(item.purpose(loc)),
            mis = esc(item.if_missing(loc)),
        );
    }

    let _ = writeln!(
        out,
        r##"    </tbody>
  </table>

  <div class="note-box">
    <span class="note-label">{tip_lbl}</span>{tip_body}
  </div>"##,
        tip_lbl = loc.pick("Input Formats & Archive Handling", "지원 입력 형식 및 수집 참고"),
        tip_body = loc.pick(
            "Supports binary .evtx (Windows read-only share mode), Event Viewer XML/CSV (EN/KO, UTF-8/UTF-16/CP949), IIS/Exchange/Linux/DB/Firewall text & JSONL logs, directories, stdin (-), and archives (.zip, .gz, .tar, .tgz) without unpacking. Placing logs from DCs, web/mail servers, and firewalls in one directory enables cross-host correlation.",
            "이진 .evtx(Windows 공유 읽기 모드), 이벤트 뷰어 XML/CSV(한글·영문, UTF-8/UTF-16/CP949 자동 감지), IIS·Exchange·Linux·DB·방화벽 텍스트/JSONL, 폴더, 표준입력(-), 압축 파일(.zip/.gz/.tar/.tgz)을 압축 해제 없이 직접 읽습니다. DC·웹/메일 서버·방화벽 로그를 한 폴더에 함께 넣으면 서버 간 이동 경로를 자동으로 연결합니다."
        ),
    );
}

/// Render concrete four-state classification walkthrough scenarios (Section 04).
pub(crate) fn render_decision_scenarios_block(out: &mut String, loc: WorkbookLocale) {
    let _ = writeln!(
        out,
        r##"  <h3 class="sub-heading">{h_sc}</h3>
  <p class="sub-intro">{p_sc}</p>
  <div class="scenario-list">"##,
        h_sc = loc.pick(
            "4.2-b Concrete Classification Examples",
            "4.2-b 실제 로그 판정 사례 (3가지 대표 시나리오)"
        ),
        p_sc = loc.pick(
            "Below are three realistic examples showing how the four result states separate actual intrusions, legitimate administrative traffic, and missing log coverage.",
            "실제 현장에서 흔히 마주치는 3가지 상황을 통해 침해 확인, 정상 확인, 로그 누락·공백 판정이 어떻게 구분되는지 정리했습니다."
        ),
    );

    for sc in DECISION_SCENARIOS {
        let _ = writeln!(
            out,
            r##"    <article class="scenario-item">
      <div class="scenario-head">
        <h4>{title}</h4>
        <span class="scenario-tag">{v_lbl} · {code}</span>
      </div>
      <dl class="kv-grid">
        <dt>{l_obs}</dt><dd>{obs}</dd>
        <dt>{l_rsn}</dt><dd>{rsn}</dd>
        <dt>{l_act}</dt><dd>{act}</dd>
      </dl>
    </article>"##,
            title = esc(sc.title(loc)),
            v_lbl = esc(sc.verdict(loc)),
            code = esc(sc.verdict_code),
            l_obs = loc.pick("Observed Logs", "관측된 로그"),
            obs = esc(sc.observed(loc)),
            l_rsn = loc.pick("Why Classified", "판정 근거"),
            rsn = esc(sc.reasoning(loc)),
            l_act = loc.pick("Operator Action", "담당자 조치"),
            act = esc(sc.operator_action(loc)),
        );
    }

    out.push_str("  </div>\n");
}

/// Render Section 06: Field Execution, Scenario Recipes, Complete CLI Reference & Exit Codes.
pub(crate) fn render_sec_06_cli(out: &mut String, loc: WorkbookLocale) {
    let svg_wf = svg_field_workflows(loc);

    let _ = writeln!(
        out,
        r##"<section id="sec-ops" class="doc-section page-break-before">
  <div class="sec-head">
    <div class="sec-kicker">SECTION 06</div>
    <h2>{title}</h2>
  </div>
  <p class="sec-intro">{lead}</p>
  <figure class="diagram-figure">
    {svg_wf}
  </figure>

  <h3 class="sub-heading">{h_sub}</h3>
  <table class="manual-table">
    <thead>
      <tr>
        <th style="width:28%;">{th_cmd}</th>
        <th style="width:50%;">{th_use}</th>
        <th style="width:22%;">{th_note}</th>
      </tr>
    </thead>
    <tbody>
      <tr>
        <td class="mono"><strong>fdai-log-win.exe</strong> ({no_args})</td>
        <td>{sc0}</td>
        <td>{sn0}</td>
      </tr>
      <tr>
        <td class="mono"><strong>analyze</strong> &lt;paths...&gt; [OPTIONS]</td>
        <td>{sc1}</td>
        <td>{sn1}</td>
      </tr>
      <tr>
        <td class="mono"><strong>inspect</strong> &lt;paths...&gt; [--json]</td>
        <td>{sc2}</td>
        <td>{sn2}</td>
      </tr>
      <tr>
        <td class="mono"><strong>presets</strong></td>
        <td>{sc3}</td>
        <td>{sn3}</td>
      </tr>
      <tr>
        <td class="mono"><strong>manual</strong> [--out &lt;file.html&gt;] [--lang ko|en]</td>
        <td>{sc4}</td>
        <td>{sn4}</td>
      </tr>
    </tbody>
  </table>

  <h3 class="sub-heading">{h_rec}</h3>
  <pre class="cmd-block"># 1) {r1}
fdai-log-win.exe inspect C:\Incident_Logs\

# 2) {r2}
fdai-log-win.exe analyze C:\Incident_Logs\ --tz kst --lang ko --report-xlsx report.xlsx --export-ioc block_iocs.csv

# 3) {r3}
fdai-log-win.exe analyze --windows-preset all --date 2026-12-10..2026-12-17 --tz kst --mask-scope all --report-xlsx executive.xlsx

# 4) {r4}
fdai-log-win.exe analyze C:\Logs\ --dc-hosts DC01,DC02 --profile company_profile.txt --allowlist trusted.txt --ioc-file threat_iocs.csv --tz kst --report-xlsx tuned.xlsx

# 5) {r5}
fdai-log-win.exe analyze C:\Logs\ --emit-collect-script collect_missing.ps1 --emit-triage-script live_triage.ps1 --report-xlsx round1.xlsx
fdai-log-win.exe analyze C:\Logs\ --extra-input C:\Collected_Round2\ --ingest-probe-result probe_result.json --report-xlsx round2.xlsx

# 6) {r6}
fdai-log-win.exe analyze C:\Logs\ --non-interactive --quiet --mask-scope none --report-json report.json --report-csv timeline.csv --report-md summary.md

# 7) {r7}
fdai-log-win.exe manual --out fdai-log-win-manual.html --lang ko</pre>

  <h3 class="sub-heading">{h_opt}</h3>
  <p class="sub-intro">{p_opt}</p>
  <table class="manual-table">
    <thead>
      <tr>
        <th style="width:14%;">{o_grp}</th>
        <th style="width:30%;">{o_flg}</th>
        <th style="width:13%;">{o_def}</th>
        <th style="width:43%;">{o_dsc}</th>
      </tr>
    </thead>
    <tbody>"##,
        title = loc.pick("Field Execution & Full CLI Reference", "실행 방법 및 전체 CLI 옵션 레퍼런스"),
        lead = loc.pick(
            "Double-click the executable for guided interactive use, or run subcommands with explicit flags for repeatable incident response and scheduled sweeps.",
            "실행 파일을 바로 열어 안내에 따라 대화형으로 분석하거나, 아래 서브커맨드와 옵션을 지정해 재현 가능한 침해 조사·정기 점검에 활용할 수 있습니다."
        ),
        h_sub = loc.pick("6.1 Subcommands & Interactive Mode", "6.1 서브커맨드 및 대화형 실행"),
        th_cmd = loc.pick("Command", "명령"),
        th_use = loc.pick("Purpose", "용도"),
        th_note = loc.pick("Remarks", "비고"),
        no_args = loc.pick("no args", "인자 없이 실행"),
        sc0 = loc.pick("Interactive prompt guiding target folder/preset selection, masking choice, and report output", "대상 로그 폴더·프리셋·가명화 여부를 단계별로 묻고 보고서를 생성하는 대화형 모드"),
        sn0 = loc.pick("Windows double-click", "Windows 더블클릭 지원"),
        sc1 = loc.pick("Run full log parsing, rule/chain/consistency evaluation, and report generation", "로그 파싱, 규칙·연쇄·일관성 검증 및 Excel/HTML/JSON/CSV/IoC 보고서 생성"),
        sn1 = loc.pick("Default subcommand", "기본 분석 명령"),
        sc2 = loc.pick("Pre-scan files to report detected log domains, event counts, encodings, and UTC date span without running full rules", "본 분석 전 파일 형식·인코딩·포함 기간을 빠르게 사전 확인(대용량 폴더 점검용)"),
        sn2 = loc.pick("Fast pre-check", "사전 현황 점검"),
        sc3 = loc.pick("List built-in read-only Windows log discovery preset paths on the local host", "현재 Windows 서버에서 자동 탐색 가능한 읽기 전용 로그 프리셋 경로 목록 출력"),
        sn3 = loc.pick("Read-only check", "경로 확인 전용"),
        sc4 = loc.pick("Generate this standalone single-file HTML manual in Korean or English", "현재 보고 있는 오프라인 단일 HTML 매뉴얼을 한국어 또는 영어로 생성"),
        sn4 = loc.pick("Offline single file", "단일 HTML 출력"),
        h_rec = loc.pick("6.2 Field Execution Recipes (7 Common Scenarios)", "6.2 상황별 실행 예시 (7가지 실무 레시피)"),
        r1 = loc.pick("Pre-check file formats, encodings, and date range before full analysis", "대용량 로그 폴더의 포함 기간과 파일 형식을 먼저 확인"),
        r2 = loc.pick("Standard incident investigation in KST with Excel + HTML + IoC blocklist CSV", "침해 의심 로그 폴더를 KST 기준으로 분석해 Excel·HTML·차단용 IoC CSV 생성"),
        r3 = loc.pick("Live Windows read-only sweep for the past week with IP & account masking for executive sharing", "실행 중인 Windows 서버 최근 7일 읽기 전용 점검 + 외부·경영진 공유용 가명화"),
        r4 = loc.pick("Tuned enterprise sweep using baseline profile, allowlist, and offline Threat Intel IoCs", "사내 환경 프로파일·허용목록·오프라인 IoC를 적용한 정밀 정기 점검"),
        r5 = loc.pick("Two-round follow-up: emit read-only collection/triage scripts, then merge Round 2 evidence", "1차 분석 후 누락 로그 수집·트리아지 스크립트 생성 → 2차 수집 결과 병합 재분석"),
        r6 = loc.pick("Non-interactive batch automation exporting JSON, CSV timeline, and Markdown summary", "스케줄러·자동화 파이프라인용 무대화형 실행(JSON·CSV·Markdown 일괄 출력)"),
        r7 = loc.pick("Regenerate this standalone HTML manual", "오프라인 단일 HTML 매뉴얼 재생성"),
        h_opt = loc.pick("6.3 Complete Analyze Option Reference", "6.3 analyze 전체 옵션 분류표"),
        p_opt = loc.pick(
            "All options supported by `fdai-log-win analyze`, grouped by role.",
            "`fdai-log-win analyze`가 지원하는 전체 옵션을 역할별로 정리했습니다."
        ),
        o_grp = loc.pick("Category", "분류"),
        o_flg = loc.pick("Option", "옵션"),
        o_def = loc.pick("Default", "기본값"),
        o_dsc = loc.pick("Description", "설명"),
    );

    for opt in CLI_OPTIONS {
        let grp_lbl = match opt.group {
            "input" => loc.pick("Input", "입력 · 탐색"),
            "time" => loc.pick("Time / Scope", "기간 · 범위"),
            "output" => loc.pick("Reports", "출력 · 보고서"),
            "tuning" => loc.pick("Tuning / IoC", "환경 · IoC"),
            "followup" => loc.pick("Follow-up", "2차 확인"),
            _ => loc.pick("Privacy / Run", "가명화 · 실행"),
        };
        let _ = writeln!(
            out,
            r##"      <tr>
        <td class="cell-muted cell-nowrap">{grp}</td>
        <td class="cell-mono"><strong>{flg}</strong></td>
        <td class="cell-mono cell-muted">{def}</td>
        <td>{dsc}</td>
      </tr>"##,
            grp = esc(grp_lbl),
            flg = esc(opt.flag),
            def = esc(opt.default_val),
            dsc = esc(opt.desc(loc)),
        );
    }

    let _ = writeln!(
        out,
        r##"    </tbody>
  </table>

  <div class="note-box">
    <span class="note-label">{ex_lbl}</span>{ex_body}
  </div>
</section>"##,
        ex_lbl = loc.pick("Exit Codes", "종료 코드 (Exit Code)"),
        ex_body = loc.pick(
            "`0`: Completed normally (including when findings exist; inspect report files for severity). `2`: Invalid CLI arguments, missing/unreadable input path, permission error, or safe panic recovery.",
            "`0`: 정상 완료(보안 탐지 건수가 있더라도 분석 자체가 정상 종료되면 0 반환, 심각도는 보고서·JSON에서 판별). `2`: 잘못된 옵션 인자, 입력 경로 부재·접근 권한 부족 또는 안전 복구 종료."
        ),
    );
}

/// Render Section 07: False-Positive Tuning, Baseline Profile, Allowlist & Offline IoCs.
pub(crate) fn render_sec_07_tuning(out: &mut String, loc: WorkbookLocale) {
    let _ = writeln!(
        out,
        r##"<section id="sec-tuning" class="doc-section page-break-before">
  <div class="sec-head">
    <div class="sec-kicker">SECTION 07</div>
    <h2>{title}</h2>
  </div>
  <p class="sec-intro">{lead}</p>

  <h3 class="sub-heading">{h_prof}</h3>
  <p class="sub-intro">{p_prof}</p>
  <div class="two-col">
    <div>
      <div class="rule-field-lbl">{lbl_kv}</div>
      <pre class="cmd-block">{kv}</pre>
    </div>
    <div>
      <div class="rule-field-lbl">{lbl_json}</div>
      <pre class="cmd-block">{js}</pre>
    </div>
  </div>

  <h3 class="sub-heading">{h_al}</h3>
  <p class="sub-intro">{p_al}</p>
  <div class="two-col">
    <div>
      <div class="rule-field-lbl">{lbl_al}</div>
      <pre class="cmd-block">{al}</pre>
    </div>
    <div>
      <div class="rule-field-lbl">{lbl_ioc}</div>
      <pre class="cmd-block">{ioc}</pre>
    </div>
  </div>

  <h3 class="sub-heading">{h_guard}</h3>
  <table class="manual-table">
    <thead>
      <tr>
        <th style="width:28%;">{th_mech}</th>
        <th style="width:42%;">{th_beh}</th>
        <th style="width:30%;">{th_lim}</th>
      </tr>
    </thead>
    <tbody>
      <tr>
        <td><strong>{g1_m}</strong></td>
        <td>{g1_b}</td>
        <td>{g1_l}</td>
      </tr>
      <tr>
        <td><strong>{g2_m}</strong></td>
        <td>{g2_b}</td>
        <td>{g2_l}</td>
      </tr>
      <tr>
        <td><strong>{g3_m}</strong></td>
        <td>{g3_b}</td>
        <td>{g3_l}</td>
      </tr>
    </tbody>
  </table>
</section>"##,
        title = loc.pick("Environment Tuning, Allowlists & Offline IoCs", "오탐 조정 및 환경 맞춤 설정 (--profile · --allowlist · --ioc-file)"),
        lead = loc.pick(
            "Every organization has legitimate Domain Controllers, backup solutions, directory sync accounts, and security scanners. Providing baseline profile and allowlist files separates expected administrative work from genuine threats without weakening critical safeguards.",
            "조직마다 정상적으로 동작하는 도메인 컨트롤러, 백업 서버, 디렉터리 동기화 계정, 사내 보안 스캐너가 다릅니다. 아래 설정 파일을 지정해 두면 정상 운영 작업으로 인한 반복 오탐을 줄이면서도 핵심 위협 감시 기준은 그대로 유지할 수 있습니다."
        ),
        h_prof = loc.pick("7.1 Enterprise Baseline Profile (--profile)", "7.1 사내 환경 기준선 프로파일 (--profile)"),
        p_prof = loc.pick(
            "Supports either simple line-oriented `key:value` text or JSON. Comments starting with `#` are ignored.",
            "간단한 `key:value` 텍스트 형식과 JSON 형식을 모두 지원하며 `#`으로 시작하는 주석 줄은 무시됩니다."
        ),
        lbl_kv = loc.pick("Format A: key:value Text (company_profile.txt)", "형식 A: key:value 텍스트 (company_profile.txt)"),
        kv = esc(SAMPLE_PROFILE_KV),
        lbl_json = loc.pick("Format B: JSON (company_profile.json)", "형식 B: JSON 형식 (company_profile.json)"),
        js = esc(SAMPLE_PROFILE_JSON),
        h_al = loc.pick("7.2 Operator Allowlist (--allowlist) & Offline IoC Matching (--ioc-file)", "7.2 허용목록 (--allowlist) 및 오프라인 침해 지표 (--ioc-file)"),
        p_al = loc.pick(
            "Combine trusted scanner/maintenance allowlists with threat-intelligence IoC lists from KISA, CERT, or prior incidents. Matched IoCs are raised as Critical (`IOC-OFFLINE-MATCH-001`).",
            "허용목록에는 사내 스캐너·유지보수 IP와 계정을 등록하고, 오프라인 IoC 파일에는 KISA·CERT 공지나 자체 확보한 악성 IP·도메인·URL·해시를 넣어 즉시 대조(IOC-OFFLINE-MATCH-001, 긴급)할 수 있습니다."
        ),
        lbl_al = loc.pick("Allowlist Example (trusted.txt)", "허용목록 예시 (trusted.txt)"),
        al = esc(SAMPLE_ALLOWLIST),
        lbl_ioc = loc.pick("Offline IoC File Example (threat_iocs.csv)", "오프라인 IoC 파일 예시 (threat_iocs.csv)"),
        ioc = esc(SAMPLE_IOC_FILE),
        h_guard = loc.pick("7.3 Built-In False-Positive Safeguards & Non-Suppressible Boundaries", "7.3 자동 오탐 완화 장치와 예외 불가 보안 경계"),
        th_mech = loc.pick("Mechanism", "동작 항목"),
        th_beh = loc.pick("Automatic Behavior", "적용 방식"),
        th_lim = loc.pick("Safety Boundary (Cannot Be Bypassed)", "안전 경계 (예외 불가 조건)"),
        g1_m = loc.pick("Shared NAT / Proxy Detection", "공용 NAT · 프록시 자동 식별"),
        g1_b = loc.pick("When 5 or more distinct legitimate users sign in successfully from the same IP, burst alerts from that shared gateway are softened.", "동일 IP에서 서로 다른 정상 로그인 사용자가 5명 이상 관측되면 사내 공용 NAT/VPN 게이트웨이로 간주해 단순 집중 접속 과탐을 완화합니다."),
        g1_l = loc.pick("Does not suppress confirmed post-exploitation commands, DCSync, or IoC matches.", "실제 침해 후속 명령, DCSync, IoC 일치 등 고위험 행위는 완화 대상에서 제외됩니다."),
        g2_m = loc.pick("Authorized Directory Sync (`sync_account:`)", "디렉터리 동기화 계정 (`sync_account:`)"),
        g2_b = loc.pick("Registered Entra Connect / SharePoint sync accounts suppress read-only `1131f6aa` directory change alerts.", "등록된 Entra Connect·SharePoint 동기화 계정의 일반 변경 조회(`1131f6aa`) 알림만 정상 작업으로 분리합니다."),
        g2_l = loc.pick("Never suppresses `1131f6ad` (Replicating Directory Changes All / password hash replication).", "암호 해시 복제 권한(`1131f6ad`) 호출은 등록된 계정이라도 절대 예외 처리하지 않습니다."),
        g3_m = loc.pick("Shared Admin Session Isolation (LUID)", "공용 계정 · 관리 서버 세션 분리 (LUID)"),
        g3_b = loc.pick("Activities under the same shared admin account are tracked per Windows Logon Session ID (LUID) so normal maintenance does not mix with an attacker session.", "여러 운영자가 함께 쓰는 관리자 계정이나 점프 서버의 행위를 Windows 로그인 세션(LUID) 단위로 분리해 정상 작업과 침해 세션을 섞지 않습니다."),
        g3_l = loc.pick("Log clearing (1102/104) and shadow-copy deletion remain surfaced with full session attribution.", "로그 삭제(1102/104)나 섀도 복사본 삭제 행위는 해당 세션 정보와 함께 항상 보고됩니다."),
    );
}

/// Render Section 08: Output Reports, 5-Minute Excel Guide, Masking, Troubleshooting FAQ & Glossary.
pub(crate) fn render_sec_08_reports_faq(out: &mut String, loc: WorkbookLocale) {
    let _ = writeln!(
        out,
        r##"<section id="sec-reports" class="doc-section page-break-before">
  <div class="sec-head">
    <div class="sec-kicker">SECTION 08</div>
    <h2>{title}</h2>
  </div>
  <p class="sec-intro">{lead}</p>

  <h3 class="sub-heading">{h_art}</h3>
  <table class="manual-table">
    <thead>
      <tr>
        <th style="width:23%;">{th_a1}</th>
        <th style="width:20%;">{th_a2}</th>
        <th style="width:19%;">{th_a3}</th>
        <th style="width:38%;">{th_a4}</th>
      </tr>
    </thead>
    <tbody>"##,
        title = loc.pick("Reading Output Reports, Masking & Troubleshooting", "출력 보고서 읽는 법, 가명화 및 문제 해결"),
        lead = loc.pick(
            "Reference for every output file produced by fdai-log-win, a step-by-step Excel reading order, PII masking scopes, common field troubleshooting answers, and plain-language security terms.",
            "분석 완료 후 생성되는 파일별 용도, Excel 보고서를 5분 안에 핵심부터 확인하는 순서, 외부 공유용 가명화 옵션, 현장 자주 묻는 질문 및 보안 용어 해설을 정리했습니다."
        ),
        h_art = loc.pick("8.1 Output Artifacts Overview", "8.1 생성 파일 종류 및 용도"),
        th_a1 = loc.pick("Output File", "생성 파일"),
        th_a2 = loc.pick("CLI Option", "지정 옵션"),
        th_a3 = loc.pick("Primary Audience", "주요 활용 대상"),
        th_a4 = loc.pick("Contents & Usage", "포함 내용 및 활용법"),
    );

    for art in OUTPUT_ARTIFACTS {
        let _ = writeln!(
            out,
            r##"      <tr>
        <td><strong>{kind}</strong></td>
        <td class="cell-mono">{opt}</td>
        <td>{aud}</td>
        <td>{cnt}</td>
      </tr>"##,
            kind = esc(art.kind),
            opt = esc(art.option),
            aud = esc(art.audience(loc)),
            cnt = esc(art.contents(loc)),
        );
    }

    let _ = writeln!(
        out,
        r##"    </tbody>
  </table>

  <h3 class="sub-heading">{h_xls}</h3>
  <p class="sub-intro">{p_xls}</p>
  <div class="step-grid">"##,
        h_xls = loc.pick("8.2 Five-Minute Excel Workbook Reading Order", "8.2 Excel 보고서 5분 빠른 점검 순서"),
        p_xls = loc.pick(
            "The Excel workbook omits empty sheets automatically and numbers active sheets sequentially (`01_`, `02_`, ...). Review them in this order to separate urgent incidents from background noise.",
            "Excel 보고서는 실제 관측 데이터나 탐지 결과가 있는 시트만 자동 생성해 순번(`01_`, `02_`, ...)을 붙입니다. 아래 6단계 순서대로 읽으면 방대한 로그에서도 긴급 사안을 빠르게 구분할 수 있습니다."
        ),
    );

    for st in EXCEL_READING_STEPS {
        let _ = writeln!(
            out,
            r##"    <div class="step-card">
      <div class="step-kicker">{step}</div>
      <h4>{sheet}</h4>
      <p>{focus}</p>
    </div>"##,
            step = st.step,
            sheet = esc(st.sheet(loc)),
            focus = esc(st.focus(loc)),
        );
    }

    let _ = writeln!(
        out,
        r##"  </div>

  <h3 class="sub-heading">{h_mask}</h3>
  <table class="manual-table">
    <thead>
      <tr>
        <th style="width:28%;">{m_opt}</th>
        <th style="width:46%;">{m_desc}</th>
        <th style="width:26%;">{m_use}</th>
      </tr>
    </thead>
    <tbody>
      <tr>
        <td class="mono"><strong>--mask-scope none</strong> (--no-mask-pii)</td>
        <td>{m1}</td>
        <td>{u1}</td>
      </tr>
      <tr>
        <td class="mono"><strong>--mask-scope all</strong> (--mask-pii)</td>
        <td>{m2}</td>
        <td>{u2}</td>
      </tr>
      <tr>
        <td class="mono"><strong>--mask-scope ip</strong></td>
        <td>{m3}</td>
        <td>{u3}</td>
      </tr>
      <tr>
        <td class="mono"><strong>--mask-scope account</strong></td>
        <td>{m4}</td>
        <td>{u4}</td>
      </tr>
    </tbody>
  </table>

  <h3 class="sub-heading">{h_faq}</h3>
  <p class="sub-intro">{p_faq}</p>
  <div class="faq-list">"##,
        h_mask = loc.pick("8.3 IP & Account Pseudonymization (--mask-scope)", "8.3 IP · 계정 가명화 옵션 (--mask-scope)"),
        m_opt = loc.pick("Option", "옵션"),
        m_desc = loc.pick("Applied Behavior", "적용 범위"),
        m_use = loc.pick("Recommended Use", "권장 상황"),
        m1 = loc.pick("Keep original IP addresses and account names unchanged", "원본 IP 주소와 계정명을 그대로 출력"),
        u1 = loc.pick("Internal incident investigation", "사내 보안팀 정밀 침해 조사"),
        m2 = loc.pick("Consistently pseudonymize both IP addresses and account names (identical entities keep the same alias)", "IP와 계정명을 모두 일관된 가명(동일 대상=동일 가명)으로 치환"),
        u2 = loc.pick("Executive / external sharing", "경영진 보고 · 외부 기관 공유"),
        m3 = loc.pick("Pseudonymize IP addresses only while retaining account names", "IP 주소만 가명화하고 계정명은 원본 유지"),
        u3 = loc.pick("Identity-focused review", "계정 권한 중심 내부 점검"),
        m4 = loc.pick("Pseudonymize account names only while retaining IP addresses", "계정명만 가명화하고 IP 주소는 원본 유지"),
        u4 = loc.pick("Network / firewall review", "네트워크·방화벽 팀 차단 협업"),
        h_faq = loc.pick("8.4 Field Troubleshooting & FAQ", "8.4 현장 문제 해결 및 자주 묻는 질문 (FAQ)"),
        p_faq = loc.pick(
            "Common operational questions encountered when running fdai-log-win in production Windows and air-gapped environments.",
            "실제 운영 서버와 망분리 환경에서 분석을 수행할 때 자주 발생하는 오류와 해결 방법을 정리했습니다."
        ),
    );

    for (idx, faq) in TROUBLESHOOTING_FAQS.iter().enumerate() {
        let open_attr = if idx < 2 { " open" } else { "" };
        let _ = writeln!(
            out,
            r##"    <details class="faq-item"{open_attr}>
      <summary>{q}</summary>
      <div class="faq-ans">{a}</div>
    </details>"##,
            q = esc(faq.question(loc)),
            a = esc(faq.answer(loc)),
        );
    }

    let _ = writeln!(
        out,
        r##"  </div>

  <h3 class="sub-heading">{h_gl}</h3>
  <p class="sub-intro">{p_gl}</p>
  <table class="manual-table">
    <thead>
      <tr>
        <th style="width:28%;">{g_t}</th>
        <th style="width:72%;">{g_m}</th>
      </tr>
    </thead>
    <tbody>"##,
        h_gl = loc.pick("8.5 Key Security & Log Glossary", "8.5 핵심 보안 · 로그 용어 해설"),
        p_gl = loc.pick(
            "Plain-language definitions for recurring technical terms referenced in detection rules and Excel/HTML reports.",
            "탐지 항목과 보고서에 자주 등장하는 핵심 보안·로그 용어를 쉽게 풀어서 정리했습니다."
        ),
        g_t = loc.pick("Term", "용어"),
        g_m = loc.pick("Plain-Language Meaning", "쉬운 설명"),
    );

    for g in GLOSSARY_ENTRIES {
        let _ = writeln!(
            out,
            r##"      <tr>
        <td class="mono"><strong>{term}</strong></td>
        <td>{meaning}</td>
      </tr>"##,
            term = esc(g.term),
            meaning = esc(g.meaning(loc)),
        );
    }

    out.push_str("    </tbody>\n  </table>\n</section>\n");
}
