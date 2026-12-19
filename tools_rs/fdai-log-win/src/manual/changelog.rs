//! Version & date release history SSOT for the standalone `fdai-log-win` HTML manual.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::WorkbookLocale;

/// Compile-time package version and build date (KST YYYY-MM-DD).
pub const MANUAL_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MANUAL_BUILD_DATE: &str = env!("FDAI_MANUAL_BUILD_DATE");

/// Single release milestone shown in the version & date navigation menu.
#[derive(Clone, Copy, Debug)]
pub struct ReleaseMilestone {
    pub id: &'static str,
    pub version: &'static str,
    pub date: &'static str,
    pub title_ko: &'static str,
    pub title_en: &'static str,
    pub summary_ko: &'static str,
    pub summary_en: &'static str,
    pub highlights_ko: &'static [&'static str],
    pub highlights_en: &'static [&'static str],
    pub log_additions_ko: &'static str,
    pub log_additions_en: &'static str,
    pub detection_scope_ko: &'static str,
    pub detection_scope_en: &'static str,
}

impl ReleaseMilestone {
    #[must_use]
    pub fn title(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.title_en, self.title_ko)
    }

    #[must_use]
    pub fn summary(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.summary_en, self.summary_ko)
    }

    #[must_use]
    pub fn highlights(self, loc: WorkbookLocale) -> &'static [&'static str] {
        match loc {
            WorkbookLocale::En => self.highlights_en,
            WorkbookLocale::Ko => self.highlights_ko,
        }
    }

    #[must_use]
    pub fn log_additions(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.log_additions_en, self.log_additions_ko)
    }

    #[must_use]
    pub fn detection_scope(self, loc: WorkbookLocale) -> &'static str {
        loc.pick(self.detection_scope_en, self.detection_scope_ko)
    }
}

/// Ordered newest-first so version & date menus lead with the current release.
pub const RELEASE_MILESTONES: &[ReleaseMilestone] = &[
    ReleaseMilestone {
        id: "rel-v0-1-3",
        version: "0.1.3",
        date: "2026-12-18",
        title_ko: "증거 무결성 검증 · 엔드포인트 기법 탐지 · 판정 근거 강화",
        title_en: "Evidence Integrity Checks, Endpoint Technique Detection & Stricter Verdicts",
        summary_ko: "EVTX 체크섬·레코드 누락·번호 재시작·로그 공백·수집 범위를 검사해 증거가 부족하면 '이상 없음' 대신 '증거 불충분'으로 판정합니다. Sysmon·PowerShell·4688 기반 엔드포인트 공격 기법 탐지 9개 규칙군과 공개 공격 EVTX 코퍼스 측정 도구를 추가했습니다.",
        summary_en: "Checks EVTX checksums, record loss, numbering restarts, silent windows, and telemetry coverage, and reports 'evidence insufficient' instead of 'no major indicators' when the logs cannot support it. Adds nine endpoint technique rule families over Sysmon, PowerShell, and 4688, plus a measurement harness for public attack EVTX corpora.",
        highlights_ko: &[
            "ZIP·TAR 아카이브가 100,000개 항목을 초과하면 나머지를 조용히 생략하지 않고 명시적인 수집 오류를 반환합니다. ZIP 경계와 초과 사례를 쌍으로 검증합니다.",
            "온톨로지 P0: IP·계정 허용목록을 스프레이 계열로 제한하고 유형별 IoC, 실제 Windows 루트, 의미 있는 고볼륨 이벤트를 구분합니다. 증거 추적·보고 상한 초과는 명시적으로 표시하며 수집기는 -MaxDays 0 전체 수집, collection-failures.txt 실패 기록, collection-manifest.json 호스트·역할·채널 결과 및 audit-policy.txt 감사 정책 스냅샷을 지원합니다. 단독 감사 삭제는 자체를 근거로 확정하지 않고 저활동 호스트의 프로세스 감사 공백도 표시합니다. PowerShell 큰 블록은 앞·뒤를 검사하고 중간 생략 및 엔드포인트 추적 한도를 기록합니다.",
            "EVTX 청크 체크섬·기록 개수·손상 레코드 복구 검사와 증거 충분성 3단계(충분/일부 훼손/불충분) 판정 추가",
            "EventRecordID 연속성·번호 재시작·호스트별 로그 공백·감사 정책 사각지대·수집 계층 범위 검사 추가",
            "교차 계층 사건을 피벗 기준으로만 묶고 상관 관계 규칙에 시간 순서 조건을 추가해 과잉 확정 판정 감소",
            "Sysmon·PowerShell·보안 4688 기반 엔드포인트 기법 규칙군 WIN-SYS-* 9종 추가(프로세스 계보, UAC 우회, 지속성, 자격 증명, 방어 회피, 정찰, 횡적 이동, 모듈 투하, 통신)",
            "공개 공격 EVTX 코퍼스 평가 도구 추가(FDAI_LOG_WIN_EVAL_EVTX_DIR)와 HTML 보고서 증거 무결성 섹션 추가",
            "더 큰 실제 정상 코퍼스(322개 파일, 132,984건)로 정밀도 보강: Medium 이상 탐지 968건 → 2건, 경보 수준 파일 24개 → 2개 (반전된 부팅 옵션 값, 방화벽 규칙 변경의 변조 오인, 변경 없는 Defender 구성 이벤트, 로컬 RDP 세션의 공용 출처 오인, 설치·서비싱·종료 시 정상 동작 오탐 수정). 각 수정에 정상·공격 쌍 회귀 사례 포함",
            "방화벽 프로필 비활성화(2003)·규칙 삭제(2006)를 해석하고, 오류 보고 호스트로 확인되는 이벤트 로그 서비스 충돌과 사용자 쓰기 경로의 제어판 애플릿 실행을 탐지해 공격 코퍼스 재현율을 93.5%(260/278)로 높였습니다",
            "원격 데스크톱 MS_T120 채널 탐침 규칙, 서로 다른 명명된 파이프 연결 폭주 상관 규칙, 방화벽 설정 변경·기본 인바운드 허용 해석, 취약 드라이버 이름과 보안 제품 LSASS 읽기의 공급자 문맥 필터를 추가해 재현율 94.2%(278개 중 262개), 정상 코퍼스 Medium 이상 탐지 23건(1,000건당 0.087)",
            "대형 정상 로그 8개(6,348,289건)에서 Defender 원격 스레드, Office IFEO 완화 설정, 설치 프로그램 타임스탬프, IIS 기본 모듈 등록 및 탐지 서명 파일 오탐을 원시 증거로 확인하고 정상·공격 쌍 회귀 사례를 추가했습니다. Medium 이상은 파일당 상한 적용 후 1,367건(1,000건당 0.215)이며 파이프 폭주 규칙의 실제 탐지는 없었고 확인된 항목은 SMB 공유·익명 공유 정책 기록이었습니다.",
            "Discord 사용자 Run 키, Windows Desktop Runtime의 RunOnce, Sysmon 25의 미확인 프로세스 잠금, Notepad++ 임시 로컬라이제이션 XML, 시스템 스풀러 기본 모니터 키 생성, Office scanost/scanpst IFEO 완화를 원시 증거와 정상·공격 쌍 회귀로 구분했습니다. 악성 페이로드·이미지 교체·다른 레지스트리 변경은 기존 심각도를 유지합니다.",
            "공급자 이름이 공격자 파일명에만 포함된 경우 보호 설치 경로의 모듈 기록 경보를 억제하지 않도록 공급자 디렉터리 경계와 설치 파일 이름을 함께 검사합니다. 스크립트 호스트와 다른 공급자 경로는 High를 유지합니다.",
            "설치 프로그램의 경로와 이름만으로 보호 모듈 기록 경보를 억제하지 않습니다. 유효 서명과 공급자 Signer 또는 Publisher 일치가 필요하며 Company가 있으면 충돌하지 않아야 합니다. 시스템 유틸리티가 비시스템 경로에서 실행되면 경보를 유지합니다. SYSTEM의 단일 감사 정책 제거는 Critical로 유지하고, 같은 호스트의 10초 이내 서로 다른 5개 범주 제거만 Low 검토 항목으로 집계합니다.",
        ],
        highlights_en: &[
            "ZIP and TAR archives exceeding 100,000 entries now return an explicit collection error instead of silently omitting the remainder; paired tests cover the ZIP boundary and overflow.",
            "Ontology P0: scoped IP/account suppression to spray rules, typed IoCs, rooted Windows paths, and meaningful high-volume fields; evidence caps are explicit, and the collector supports -MaxDays 0, collection-failures.txt, collection-manifest.json host/role/channel results and audit-policy.txt snapshots. Isolated audit removal cannot corroborate itself, and low-activity process-audit gaps are visible. Oversized PowerShell blocks retain head/tail inspection and report omitted middle and endpoint tracking caps.",
            "Added EVTX chunk checksum, record accounting, and corrupt-record recovery checks with a three-level evidence sufficiency verdict",
            "Added record-ID continuity, numbering restart, per-host silent window, audit blind spot, and telemetry coverage checks",
            "Cross-layer incidents now bind by pivot only and correlation chains require temporal order, reducing over-confirmed verdicts",
            "Added nine endpoint technique rule families WIN-SYS-* over Sysmon, PowerShell, and Security 4688 (lineage, UAC bypass, persistence, credentials, evasion, discovery, lateral movement, module planting, network)",
            "Added a public attack EVTX corpus evaluation harness (FDAI_LOG_WIN_EVAL_EVTX_DIR), a real benign EVTX false-positive survey (FDAI_LOG_WIN_EVAL_BENIGN_EVTX_DIR), labeled benign/attack Sysmon and host-event precision guards, per-host whole-day log gap detection, and an evidence integrity section in the HTML report and workbook; fixed false positives found on real benign logs (anonymous logons, setup-time administrator adds, Sysmon service starts, RDP event 104, administrator privilege logons, shadow-copy path matches)",
            "Hardened precision on a larger real benign corpus (322 files, 132,984 events): Medium-or-higher findings fell from 968 to 2 and alert-level files from 24 to 2 by fixing reversed boot-option values, firewall rule changes treated as tampering, unchanged Defender configuration events, local RDP sessions treated as public sources, and routine installer, servicing, and shutdown behavior; each fix has a paired benign and attack regression case",
            "Decoded firewall profile disablement (2003) and rule deletion (2006), and added detection of an Event Log service crash seen through the error-reporting host and a Control Panel applet run from a user-writable path, raising attack-corpus recall to 93.5% (260 of 278)",
            "Added a Remote Desktop MS_T120 channel probe rule, a named-pipe connect burst correlation, firewall setting-change and default-inbound decoding, and vendor-context filters for vulnerable-driver names and security-product LSASS reads; recall is 94.2% (262 of 278) and the benign set yields 23 Medium-or-higher findings (0.087 per 1,000 events)",
            "Triaged eight large benign logs (6,348,289 events): paired regressions distinguish Defender remote threads, Office IFEO mitigation, installer timestamps, IIS built-in modules and detection-signature files from real attacks. The per-file-capped survey yielded 1,367 Medium-or-higher findings (0.215 per 1,000); the named-pipe burst did not fire and the raw samples were SMB share and anonymous-share policy writes.",
            "Added paired raw-evidence regressions for the Discord per-user Run updater, Windows Desktop Runtime RunOnce lifecycle, unknown-process Sysmon 25 locked-access events, Notepad++ temporary localization XML, built-in spooler monitor key creation, and Office scanost/scanpst IFEO mitigation. Malicious payloads, image replacement, and other registry changes retain their severity.",
            "Vendor updater exemptions for writes to protected install directories now require both a vendor directory component and an installer basename; filename substring spoofing, script hosts, and unrelated vendor directories retain High severity.",
            "Protected module writes are not exempted by installer paths or names alone: valid signatures and a matching Signer or Publisher are required; any Company must agree, and system utilities copied outside protected Windows paths remain reportable. Isolated SYSTEM audit-policy removals remain Critical; only five distinct categories on one host within ten seconds are grouped as a Low review item.",
        ],
        log_additions_ko: "Sysmon 1/3/6/7/9/10/11/12/13/17/18/22/23/26, 보안 4688/4720/5145, PowerShell 4104/800, BITS-Client, 시스템 7034/7036",
        log_additions_en: "Sysmon 1/3/6/7/9/10/11/12/13/17/18/22/23/26, Security 4688/4720/5145, PowerShell 4104/800, BITS-Client, System 7034/7036",
        detection_scope_ko: "핵심 규칙 + 엔드포인트 기법 9개 규칙군 + 증거 무결성·충분성 판정",
        detection_scope_en: "Core rules + 9 endpoint technique families + evidence integrity and sufficiency verdict",
    },
    ReleaseMilestone {
        id: "rel-v0-1-2",
        version: "0.1.2",
        date: "2026-12-17",
        title_ko: "로그 일관성 교차 검증 · 결과 4분류 · 단일 HTML 매뉴얼 추가",
        title_en: "Cross-Log Consistency Checks, Four-State Classification & Standalone HTML Manual",
        summary_ko: "단일 규칙 및 연쇄 탐지 위에 6가지 로그 일관성 확인 기준과 4가지 결과 분류 체계를 추가했습니다. 대용량 로그의 이벤트 건수 제한을 해제하고 오프라인 열람·인쇄용 단일 HTML 매뉴얼 생성 기능을 포함했습니다.",
        summary_en: "Adds six cross-log consistency checks and a four-state classification model on top of rule and chain analysis, removes the fixed event cap for large log sets, and includes a standalone HTML manual generator.",
        highlights_ko: &[
            "6가지 로그 일관성 확인 기준 추가(선행 원인, 권한 변경 근거, 시각·순번 연속성, 접근 경로, 누적 반출량, 다중 로그 교차 대조)",
            "분석 결과 4분류(침해 확인 / 정상 확인 / 추가 확인 필요 / 로그 누락·공백) 도입으로 근거 부족 및 로그 부재 구간 구분 표시",
            "2단계 스트리밍 처리 방식으로 기존 4,096건 메모리 상한 제거",
            "공용 계정 및 관리 서버 세션(LUID) 분리 처리와 2차 확인 결과 재반영(--ingest-probe-result) 지원",
            "단일 실행 파일(Windows MSVC 정적 링크) 빌드 및 오프라인 HTML 매뉴얼 생성(manual 명령) 지원",
        ],
        highlights_en: &[
            "Added six consistency checks (causal antecedent, privilege basis, timestamp/sequence order, boundary path, cumulative egress, cross-log corroboration)",
            "Introduced four-state output classification (Proven Violation / Proven Benign / Inconclusive / Blind Spot)",
            "Removed the 4,096-event cap via two-tier streaming retention",
            "Added session-level separation (LUID/hash) for shared accounts and jump hosts, plus --ingest-probe-result follow-up ingestion",
            "Added standalone Windows MSVC static build and offline single-file HTML manual command",
        ],
        log_additions_ko: "EVTX EventRecordID·USN 순번 검증, Kerberos RC4/PAC 이상, ADCS 4886/4887, 방화벽·DC 교차 대조",
        log_additions_en: "EVTX EventRecordID/USN sequence audit, Kerberos RC4/PAC checks, ADCS 4886/4887, firewall/DC cross-checks",
        detection_scope_ko: "6가지 로그 일관성 기준 + 결과 4분류 + 세션 분리 + 2차 확인 재분석",
        detection_scope_en: "6 consistency criteria + 4-state classification + session isolation + follow-up re-evaluation",
    },
    ReleaseMilestone {
        id: "rel-v0-1-1",
        version: "0.1.1",
        date: "2026-12-17",
        title_ko: "확장 인프라 로그 6개 도메인 추가 및 오탐 필터링 보강",
        title_en: "Extended Infrastructure Parsers & False-Positive Filtering Updates",
        summary_ko: "Linux, 데이터베이스, VPN·방화벽, 가상화·백업, 컨테이너·CI/CD 파서와 확장 규칙 97종을 추가했습니다. 단순 404 스캔과 HTTPERR 운영 오류를 구분해 불필요한 경보를 줄이고 이진 .evtx 스트리밍 파서를 개선했습니다.",
        summary_en: "Adds parsers and 97 detection rules for Linux, databases, VPN/firewalls, virtualization/backup, and containers/CI-CD, while filtering routine 404 probes and operational HTTPERR drops and optimizing binary .evtx streaming.",
        highlights_ko: &[
            "이진 Windows Event Log(.evtx) 스트리밍 파서 처리 구조 개선",
            "차단된 외부 스캔(3xx/4xx)과 실제 응답 성공(2xx) 요청을 구분하는 검증 단계 추가",
            "랜섬웨어 사전 징후 6단계 연쇄 탐지(CHAIN-010) 및 확장 인프라 규칙 97종 추가",
            "환경 기준선 프로파일(--profile), 허용목록(--allowlist), 침해 지표(--ioc-file) 오프라인 대조 지원",
        ],
        highlights_en: &[
            "Optimized streaming parser throughput for binary Windows Event Logs (.evtx)",
            "Separated blocked 3xx/4xx scans from confirmed 2xx execution responses",
            "Added pre-ransomware multi-stage chain (CHAIN-010) and 97 extended infrastructure rules",
            "Added baseline profiles (--profile), allowlists (--allowlist), and offline IoC files (--ioc-file)",
        ],
        log_additions_ko: "Linux(auditd/auth.log/syslog), DB(MSSQL/PostgreSQL/MySQL/Oracle/Redis/MongoDB), VPN·방화벽(CEF/LEEF/RADIUS), ESXi·Hyper-V·백업, K8s·CI/CD",
        log_additions_en: "Linux (auditd/auth.log/syslog), DB (MSSQL/PostgreSQL/MySQL/Oracle/Redis/MongoDB), VPN/Firewall (CEF/LEEF/RADIUS), ESXi/Hyper-V/Backup, K8s/CI-CD",
        detection_scope_ko: "확장 인프라 규칙 97종 + 다단계 연쇄 규칙 CHAIN-006 ~ CHAIN-010",
        detection_scope_en: "97 extended infrastructure rules + correlation chains CHAIN-006..010",
    },
    ReleaseMilestone {
        id: "rel-v0-1-0",
        version: "0.1.0",
        date: "2026-12-17",
        title_ko: "Windows · Active Directory · Exchange · IIS 오프라인 분석 초기 버전",
        title_en: "Initial Windows, Active Directory, Exchange & IIS Offline Analyzer",
        summary_ko: "로컬 서버 로그를 읽기 전용으로 분석해 계정·호스트·IP 간 연관 흐름을 정리하고, Excel(.xlsx)과 HTML 보고서를 생성하는 기본 엔진을 구성했습니다.",
        summary_en: "Initial standalone read-only analyzer correlating accounts, hosts, and IPs across Windows, AD, Exchange, and IIS logs with Excel (.xlsx) and HTML report output.",
        highlights_ko: &[
            "Active Directory · Exchange Server · Windows Event(.evtx/XML/CSV) · IIS W3C · HTTPERR 기본 규칙 41종",
            "외부 IP · 웹/메일 요청 · 내부 서버 · 도메인 계정을 시간순으로 연결하는 인과 관계 그래프",
            "UTF-8 · UTF-16 · CP949 인코딩 자동 판별 및 IP·계정명 가명화(--mask-scope) 지원",
            "대화형 실행 및 Excel(.xlsx) · HTML · CSV 보고서 출력",
        ],
        highlights_en: &[
            "41 core detection rules across Active Directory, Exchange Server, Windows Event (.evtx/XML/CSV), IIS W3C, and HTTPERR",
            "Cross-layer correlation graph linking external IPs, web/mail requests, internal hosts, and accounts",
            "Automatic UTF-8/UTF-16/CP949 decoding and IP/account pseudonymization (--mask-scope)",
            "Interactive mode plus Excel (.xlsx), HTML, and IoC CSV report generation",
        ],
        log_additions_ko: "Windows .evtx / Event Viewer XML·CSV, Active Directory 보안 로그, Exchange Server(2010~SE), IIS W3C(6~10, XFF), HTTPERR, ZIP/GZ/TAR 압축 파일",
        log_additions_en: "Windows .evtx / XML / CSV, Active Directory Security, Exchange Server (2010–SE), IIS W3C (6–10, XFF), HTTPERR, ZIP/GZ/TAR archives",
        detection_scope_ko: "핵심 규칙 41종 + 다단계 연쇄 규칙 CHAIN-001 ~ CHAIN-005 + 교차 계층 상관 분석",
        detection_scope_en: "41 core rules + correlation chains CHAIN-001..005 + cross-layer correlation",
    },
];

/// Map any built-in rule ID, chain ID, or consistency criterion ID to `(introduced_version, date)`.
#[must_use]
pub fn rule_release_meta(rule_id: &str) -> (&'static str, &'static str) {
    if rule_id.starts_with("INVARIANT-") {
        return ("0.1.2", "2026-12-17");
    }
    if rule_id.starts_with("WIN-SYS-") || rule_id.starts_with("INT-") {
        return ("0.1.3", "2026-12-18");
    }
    if let Some(rest) = rule_id.strip_prefix("CHAIN-") {
        if let Ok(num) = rest.parse::<u32>() {
            return if num <= 5 {
                ("0.1.0", "2026-12-17")
            } else {
                ("0.1.1", "2026-12-17")
            };
        }
    }
    if crate::rules_catalog::RULES_CATALOG
        .iter()
        .any(|r| r.id == rule_id)
    {
        return ("0.1.0", "2026-12-17");
    }
    ("0.1.1", "2026-12-17")
}
