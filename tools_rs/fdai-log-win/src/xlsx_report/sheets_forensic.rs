//! Forensic Attack Attribution (When / Who / From -> To / How / Outcome), Credential Theft Funnel,
//! and AD / Domain Controller Access Pattern Excel worksheets.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnTotal, DetailSheetSpec, SheetCategory, WorkbookLocale,
};

use crate::model::OnPremAnalysisReport;
use crate::xlsx_report::{col, Masker};

/// Sheet 03: Detailed Forensic Attack Attribution (When / Who / From-Server -> To-Server / How / Result).
pub(crate) fn build_attack_attribution_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    max_rows: usize,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = report
        .attack_attributions
        .iter()
        .take(max_rows.min(5_000))
        .map(|a| {
            let from_host = if a.source_host.is_empty() {
                String::from("-")
            } else {
                masker.mask_host(&a.source_host)
            };
            let via_proxy = if a.proxy_ip.is_empty() {
                String::from("-")
            } else {
                masker.mask_ip(&a.proxy_ip)
            };
            let target_acct = if a.target_account.is_empty() {
                String::from("-")
            } else {
                masker.mask_account(&a.target_account)
            };
            vec![
                CellValue::Text(a.timestamp_display.clone()),
                CellValue::Text(a.severity.label(loc).to_string()),
                CellValue::Text(masker.mask_account(&a.actor)),
                CellValue::Text(target_acct),
                CellValue::Text(masker.mask_ip(&a.source_ip)),
                CellValue::Text(from_host),
                CellValue::Text(via_proxy),
                CellValue::Text(masker.mask_host(&a.target_server)),
                CellValue::Text(a.method.clone()),
                CellValue::Text(a.outcome.clone()),
                CellValue::Text(a.mitre_id.clone()),
                CellValue::Text(a.rule_id.clone()),
                CellValue::Text(
                    loc.pick(&a.explanation_en, &a.explanation_ko).to_string(),
                ),
                CellValue::Text(format!("{}:{}", short_file(&a.source_file), a.source_pointer)),
            ]
        })
        .collect();

    if rows.is_empty() {
        rows.push(vec![
            CellValue::Text(String::from("-")),
            CellValue::Text(loc.pick("NONE", "없음").to_string()),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(
                loc.pick(
                    "No malicious attempts detected in the analyzed time window.",
                    "분석 기간 내 악의적 시도 이력이 탐지되지 않았습니다.",
                )
                .to_string(),
            ),
            CellValue::Text(String::from("-")),
        ]);
    }

    DetailSheetSpec {
        id: String::from("attack_attribution"),
        name: loc
            .pick("03_Attack_Attribution", "03_공격행위상세추적")
            .to_string(),
        title: loc
            .pick(
                "Detailed Forensic Attack Attribution (When / Who / From -> To / Method / Outcome)",
                "상세 포렌식 공격 행위 추적 (언제 · 어떤 계정 · 출발 서버/IP → 대상 서버 · 공격 방법 · 결과)",
            )
            .to_string(),
        description: format!(
            "{} ({})",
            loc.pick(
                "Every suspicious or malicious attempt structured by actor, source server/IP, target server, technique, outcome, and forensic proof.",
                "탐지된 모든 악의적 시도를 발생 시각, 사용 계정, 출발지 IP/단말, 경유 프록시, 대상 서버, 공격 기법·명령, 성공/실패 결과, 판단 근거 순으로 정리했습니다."
            ),
            report.tz_label
        ),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("When (Local/TZ)", "발생 시각"), ColumnKind::Text, 22.0, 28.0, false, ColumnTotal::Count),
            col(loc.pick("Severity", "심각도"), ColumnKind::StatusBadge, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Who (Actor Account)", "사용 계정(행위자)"), ColumnKind::Text, 20.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("Target Account", "대상 계정"), ColumnKind::Text, 18.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("From IP", "출발지 IP"), ColumnKind::Text, 16.0, 22.0, false, ColumnTotal::None),
            col(loc.pick("From Host/Workstation", "출발지 서버/단말"), ColumnKind::Text, 18.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Via Proxy IP", "경유 프록시 IP"), ColumnKind::Text, 15.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("To Server (Target)", "대상 서버"), ColumnKind::Text, 18.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("How (Method / Protocol / Command)", "공격 방법 · 프로토콜 · 명령"), ColumnKind::Text, 32.0, 48.0, true, ColumnTotal::None),
            col(loc.pick("Outcome", "시도 결과"), ColumnKind::Text, 20.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("MITRE ATT&CK", "MITRE"), ColumnKind::Text, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Rule ID", "규칙 ID"), ColumnKind::Text, 18.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Forensic Explanation (Why Malicious)", "상세 포렌식 판단 근거"), ColumnKind::Text, 44.0, 68.0, true, ColumnTotal::None),
            col(loc.pick("Source Evidence", "원본 증거 위치"), ColumnKind::Text, 24.0, 34.0, false, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Sheet 04: Credential Theft 4-Stage Funnel + Kerberos/NTLM Protocol Posture + SubStatus Breakdown.
pub(crate) fn build_credential_theft_sheet(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let ad = &report.ad_stats;
    let mut rows: Vec<Vec<CellValue>> = Vec::new();

    // Section 1: 4-Stage Credential Theft Funnel
    let funnel = [
        (
            loc.pick("Stage 1: Recon & Password Spray", "1단계: 계정 열거 · 패스워드 스프레이"),
            ad.cred_funnel_enum_spray,
            loc.pick(
                "4625/4771/4776/4740 failures, User Enumeration (0xC0000064), Policy violations (0xC000006F/70), Exchange spray.",
                "계정 열거(0xC0000064), 패스워드 스프레이(0xC000006A), 잠금(4740), 허용단말·시간 위반(0xC000006F/70) 및 OWA/EWS 스프레이.",
            ),
        ),
        (
            loc.pick("Stage 2: Credential Dumping (LSASS / NTDS / DPAPI / Vault)", "2단계: 자격 증명 덤프 (LSASS · NTDS · DPAPI · Vault)"),
            ad.cred_funnel_dump_dpapi,
            loc.pick(
                "Sysmon 10 LSASS read, LSASS memory dumpers/ProcDump, ShadowCopy NTDS.dit/SAM (4656/4663), DPAPI BCKUPKEY (4692~4695), Credential Manager burst (5379).",
                "LSASS 메모리 덤프, NTDS.dit/SAM 섀도복사본 탈취, 도메인 DPAPI 백업 키(BCKUPKEY), Windows 자격 증명 관리자(5379) 대량 추출.",
            ),
        ),
        (
            loc.pick("Stage 3: Ticket Forgery, Pass-the-Hash & NTLM Relay/Coercion", "3단계: 티켓 위조 · Pass-the-Hash · NTLM 릴레이/강제인증"),
            ad.cred_funnel_ticket_pth_relay,
            loc.pick(
                "Kerberoasting (4769 RC4), AS-REP Roasting (4768 PreAuth=0), Golden/Diamond Ticket & S4U, Pass-the-Hash (4624 LT9/LT3), NTLMv1 downgrade, PetitPotam/PrinterBug Coercion pipes.",
                "Kerberoasting(4769 RC4), AS-REP Roasting, Golden Ticket/S4U 위임, Pass-the-Hash, 취약 NTLMv1, PetitPotam/PrinterBug RPC 인증 강제.",
            ),
        ),
        (
            loc.pick("Stage 4: Domain Controller Takeover & Backdoors", "4단계: 도메인 컨트롤러(DC) 장악 · 백도어"),
            ad.cred_funnel_dc_takeover,
            loc.pick(
                "DCSync (4662), Domain Admins escalation, ACL/GPO/SYSVOL/AdminSDHolder tampering, ADCS ESC1~8, Direct DC RDP/WinRM, Service Account interactive logon, DNS Plugin DLL.",
                "DCSync 전체 해시 복제, 특권 그룹 승격, ACL/GPO/SYSVOL 변조, ADCS 인증서 사칭, DC 직접 RDP/WinRM, 서비스 계정 대화형 로그인.",
            ),
        ),
    ];

    for (stage, cnt, desc) in funnel {
        rows.push(vec![
            CellValue::Text(loc.pick("Credential Funnel", "암호 탈취 퍼널").to_string()),
            CellValue::Text(stage.to_string()),
            CellValue::Integer(cnt as i64),
            CellValue::Text(if cnt > 0 {
                loc.pick("DETECTED — INVESTIGATE", "탐지됨 — 즉시 조사").to_string()
            } else {
                loc.pick("No hits", "미탐지").to_string()
            }),
            CellValue::Text(desc.to_string()),
        ]);
    }

    // Section 2: Authentication Protocol Posture (Kerberos AES vs RC4, NTLMv2 vs NTLMv1)
    let proto_rows = [
        (
            "Kerberos AES (0x11 / 0x12)",
            ad.kerberos_aes_count,
            "STRONG",
            loc.pick("Modern strong Kerberos encryption.", "안전한 최신 Kerberos AES 암호화 사용"),
        ),
        (
            "Kerberos RC4 (0x17 / 0x18)",
            ad.kerberos_rc4_count,
            if ad.kerberos_rc4_count > 0 { "WARN / CHECK KERBEROAST" } else { "OK" },
            loc.pick("Weak RC4 ticket encryption — primary target of Kerberoasting & Golden Ticket forgery.", "취약 RC4 암호화 — Kerberoasting 및 Golden Ticket 위조 핵심 표적"),
        ),
        (
            "NTLMv2",
            ad.ntlm_v2_count,
            "BASELINE",
            loc.pick("Legacy challenge-response auth — enforce SMB/LDAP signing to prevent NTLM Relay.", "레거시 NTLMv2 — NTLM Relay 방지를 위해 SMB/LDAP 서명 강제 권장"),
        ),
        (
            "NTLMv1 / LM",
            ad.ntlm_v1_count,
            if ad.ntlm_v1_count > 0 { "CRITICAL WEAKNESS" } else { "OK" },
            loc.pick("Trivially crackable in seconds — disable immediately via LmCompatibilityLevel=5.", "수 초 내 크랙 가능한 극취약 프로토콜 — 즉시 비활성화 필요"),
        ),
    ];
    for (name, cnt, state, desc) in proto_rows {
        rows.push(vec![
            CellValue::Text(loc.pick("Auth Protocol", "인증 프로토콜").to_string()),
            CellValue::Text(name.to_string()),
            CellValue::Integer(cnt as i64),
            CellValue::Text(state.to_string()),
            CellValue::Text(desc.to_string()),
        ]);
    }

    // Section 3: LogonType distribution
    for (lt, cnt) in &ad.logon_type_counts {
        rows.push(vec![
            CellValue::Text(loc.pick("LogonType Breakdown", "로그온 유형 분포").to_string()),
            CellValue::Text(lt.clone()),
            CellValue::Integer(*cnt as i64),
            CellValue::Text(String::from("INFO")),
            CellValue::Text(
                loc.pick(
                    "Observed successful 4624 logon type distribution.",
                    "수집된 4624 성공 로그온의 유형별 분포입니다.",
                )
                .to_string(),
            ),
        ]);
    }

    // Section 4: SubStatus / FailureCode distribution
    for (sub, cnt) in &ad.substatus_counts {
        rows.push(vec![
            CellValue::Text(loc.pick("Failure SubStatus", "인증 실패 상세 사유").to_string()),
            CellValue::Text(sub.clone()),
            CellValue::Integer(*cnt as i64),
            CellValue::Text(if *cnt >= 5 { "REVIEW" } else { "INFO" }.to_string()),
            CellValue::Text(
                loc.pick(
                    "Distinguishes User Enumeration (0xC0000064), Bad Password Spray (0xC000006A), and Stolen Cred Policy Violations (0xC000006F/70).",
                    "계정 열거(0xC0000064), 암호 스프레이(0xC000006A), 탈취 암호 정책위반(0xC000006F/70)을 정확히 구분합니다.",
                )
                .to_string(),
            ),
        ]);
    }

    DetailSheetSpec {
        id: String::from("credential_theft"),
        name: loc
            .pick("04_Credential_Theft", "04_암호탈취심층분석")
            .to_string(),
        title: loc
            .pick(
                "Credential Theft Funnel, Protocol Strength & Auth Failure Diagnostics",
                "암호 탈취 4단계 퍼널 · Kerberos/NTLM 프로토콜 강도 · 실패 사유(SubStatus) 심층 분석",
            )
            .to_string(),
        description: loc
            .pick(
                "Tracks credential attacks from initial enumeration through dumping, ticket/hash abuse, to DC takeover.",
                "계정 열거 → 자격 증명 덤프(LSASS/NTDS/DPAPI) → 티켓·해시·릴레이 악용 → DC 장악까지 암호 탈취 전 과정을 정량 진단합니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Category", "분류"), ColumnKind::Text, 20.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Metric / Stage / Code", "지표 / 단계 / 코드"), ColumnKind::Text, 36.0, 50.0, true, ColumnTotal::None),
            col(loc.pick("Count", "건수"), ColumnKind::Integer, 12.0, 16.0, false, ColumnTotal::Sum),
            col(loc.pick("Status / Risk", "상태 / 판정"), ColumnKind::StatusBadge, 20.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("Forensic Meaning & Guidance", "포렌식 의미 및 점검 가이드"), ColumnKind::Text, 46.0, 68.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

/// Sheet 05: AD / Domain Controller Access Pattern Matrix (`Actor × SourceIP × TargetServer`).
pub(crate) fn build_ad_dc_access_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let ad = &report.ad_stats;
    let mut rows: Vec<Vec<CellValue>> = ad
        .dc_access_matrix
        .iter()
        .map(|r| {
            let src_host = if r.source_host.is_empty() {
                String::from("-")
            } else {
                masker.mask_host(&r.source_host)
            };
            vec![
                CellValue::Text(masker.mask_account(&r.actor)),
                CellValue::Text(masker.mask_ip(&r.source_ip)),
                CellValue::Text(src_host),
                CellValue::Text(masker.mask_host(&r.target_server)),
                CellValue::Text(if r.is_dc_target {
                    loc.pick("YES (DC)", "예 (DC 서버)").to_string()
                } else {
                    loc.pick("Member", "멤버 서버").to_string()
                }),
                CellValue::Text(if r.logon_types.is_empty() {
                    String::from("-")
                } else {
                    r.logon_types.join(", ")
                }),
                CellValue::Text(if r.auth_packages.is_empty() {
                    String::from("-")
                } else {
                    r.auth_packages.join(", ")
                }),
                CellValue::Integer(r.success_count as i64),
                CellValue::Integer(r.failure_count as i64),
                CellValue::Integer(r.privileged_4672_count as i64),
                CellValue::Integer(r.off_hours_count as i64),
                CellValue::Integer(r.distinct_targets_for_actor as i64),
                CellValue::Text(r.first_seen_display.clone()),
                CellValue::Text(r.last_seen_display.clone()),
                CellValue::Integer(r.risk_score as i64),
                CellValue::Text(loc.pick(&r.anomaly_flags_en, &r.anomaly_flags_ko).to_string()),
            ]
        })
        .collect();

    if rows.is_empty() {
        rows.push(vec![
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Integer(0),
            CellValue::Integer(0),
            CellValue::Integer(0),
            CellValue::Integer(0),
            CellValue::Integer(0),
            CellValue::Text(String::from("-")),
            CellValue::Text(String::from("-")),
            CellValue::Integer(0),
            CellValue::Text(
                loc.pick(
                    "No Windows/AD logon events (4624/4625/4648/1149/WinRM/WMI) were present in input logs.",
                    "입력 로그에 Windows/AD 로그온 이벤트(4624/4625/4648/1149/WinRM/WMI)가 없습니다.",
                )
                .to_string(),
            ),
        ]);
    }

    let dc_summary = if ad.inferred_dc_hosts.is_empty() {
        loc.pick("None auto-inferred", "자동 식별된 DC 없음").to_string()
    } else {
        ad.inferred_dc_hosts
            .iter()
            .take(8)
            .map(|h| masker.mask_host(h))
            .collect::<Vec<_>>()
            .join(", ")
    };

    DetailSheetSpec {
        id: String::from("ad_dc_access"),
        name: loc
            .pick("05_AD_DC_Access", "05_AD_DC접속패턴")
            .to_string(),
        title: loc
            .pick(
                "Active Directory & Domain Controller Access Pattern Matrix",
                "AD · 도메인 컨트롤러(DC) 서버 접속 패턴 매트릭스 (계정 × 출발지 → 대상 서버)",
            )
            .to_string(),
        description: format!(
            "{}: {} | {}={} / {}={} / 4672={}",
            loc.pick("Identified DC Hosts", "식별된 DC 서버"),
            dc_summary,
            loc.pick("Logon OK", "로그온 성공"),
            ad.total_logon_success,
            loc.pick("Logon Fail", "로그온 실패"),
            ad.total_logon_failure,
            ad.total_privileged_4672
        ),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Account", "접속 계정"), ColumnKind::Text, 20.0, 28.0, false, ColumnTotal::Count),
            col(loc.pick("Source IP", "출발지 IP"), ColumnKind::Text, 16.0, 22.0, false, ColumnTotal::None),
            col(loc.pick("Source Host", "출발지 단말"), ColumnKind::Text, 16.0, 22.0, false, ColumnTotal::None),
            col(loc.pick("Target Server", "대상 서버"), ColumnKind::Text, 18.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("DC Target?", "DC 여부"), ColumnKind::StatusBadge, 12.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Logon Types / Methods", "접속 유형(LT/RDP/WinRM)"), ColumnKind::Text, 20.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("Auth Protocol", "인증 프로토콜"), ColumnKind::Text, 16.0, 22.0, false, ColumnTotal::None),
            col(loc.pick("Success", "성공"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Fail", "실패"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Priv 4672", "특권 4672"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Off-Hours", "심야 접속"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Fan-Out Hosts", "확산 서버수"), ColumnKind::Integer, 11.0, 14.0, false, ColumnTotal::None),
            col(loc.pick("First Seen", "최초 시각"), ColumnKind::Text, 20.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Last Seen", "최종 시각"), ColumnKind::Text, 20.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Risk Score", "위험 점수"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::None),
            col(loc.pick("Behavioral Anomaly Flags", "이상 접속 판정"), ColumnKind::Text, 32.0, 48.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn short_file(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
