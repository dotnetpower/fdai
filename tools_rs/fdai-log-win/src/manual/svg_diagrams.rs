//! Self-contained, print-sharp inline SVG diagrams for the `fdai-log-win` manual.
//! Pure monochrome technical-blueprint palette (white canvas, neutral grays, crisp ink borders)
//! for calm on-screen readability and sharp black-and-white A4 printing.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::WorkbookLocale;

/// 1. End-to-End 5-Stage Offline Analysis Pipeline Diagram.
#[must_use]
pub fn svg_pipeline_overview(loc: WorkbookLocale) -> String {
    let title = loc.pick(
        "Figure 1. Local Read-Only Log Analysis Pipeline",
        "그림 1. 로컬 읽기 전용 로그 분석 처리 흐름",
    );
    let s1_n = "01";
    let s1_t = loc.pick("Input Logs", "로그 입력");
    let s1_a = loc.pick("EVTX · IIS · AD", "EVTX · AD · Exchange");
    let s1_b = loc.pick("Linux · DB · ZIP", "IIS · Linux · DB · ZIP");

    let s2_n = "02";
    let s2_t = loc.pick("Format & Stream", "형식 판별 · 스트리밍");
    let s2_a = loc.pick("11 domains auto-read", "11개 도메인 자동 인식");
    let s2_b = loc.pick("UTF-8/16/CP949", "인코딩 · 타임존 정규화");

    let s3_n = "03";
    let s3_t = loc.pick("Rules & Chains", "규칙 · 연쇄 분석");
    let s3_a = loc.pick("138 single rules", "138개 단일 규칙");
    let s3_b = loc.pick("10 correlation chains", "10대 다단계 연쇄");

    let s4_n = "04";
    let s4_t = loc.pick("Consistency Check", "교차 일관성 검증");
    let s4_a = loc.pick("6 cross-log criteria", "6가지 일관성 기준");
    let s4_b = loc.pick("4-state classification", "결과 4분류 판정");

    let s5_n = "05";
    let s5_t = loc.pick("Report Output", "보고서 생성");
    let s5_a = loc.pick("Excel · HTML · CSV", "Excel · HTML · IoC CSV");
    let s5_b = loc.pick("Optional PII mask", "선택적 IP·계정 가명화");

    let foot = loc.pick(
        "Read-only local file access  |  No external network transmission  |  Source files remain unmodified",
        "로컬 파일 읽기 전용  |  외부 네트워크 통신 없음  |  원본 로그 파일 수정 없음",
    );

    format!(
        r##"<svg viewBox="0 0 960 236" width="100%" role="img" aria-label="{title}" xmlns="http://www.w3.org/2000/svg" class="manual-svg">
  <defs>
    <marker id="arr-bp" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto">
      <path d="M 1 1.5 L 8.5 5 L 1 8.5 z" fill="#334155"/>
    </marker>
  </defs>
  <rect x="1" y="1" width="958" height="234" rx="4" fill="#ffffff" stroke="#cbd5e1" stroke-width="1"/>
  <text x="20" y="30" font-size="14.5" font-weight="700" fill="#0f172a">{title}</text>
  <line x1="20" y1="42" x2="940" y2="42" stroke="#d8dee6" stroke-width="1"/>

  <!-- Step 1 -->
  <rect x="20" y="60" width="164" height="114" rx="4" fill="#ffffff" stroke="#94a3b8" stroke-width="1.2"/>
  <text x="32" y="83" font-size="12" font-family="monospace" font-weight="700" fill="#475569">{s1_n}</text>
  <text x="32" y="106" font-size="14" font-weight="700" fill="#0f172a">{s1_t}</text>
  <text x="32" y="132" font-size="12.5" fill="#1e293b">{s1_a}</text>
  <text x="32" y="155" font-size="12" fill="#475569">{s1_b}</text>
  <line x1="184" y1="117" x2="206" y2="117" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-bp)"/>

  <!-- Step 2 -->
  <rect x="209" y="60" width="164" height="114" rx="4" fill="#ffffff" stroke="#94a3b8" stroke-width="1.2"/>
  <text x="221" y="83" font-size="12" font-family="monospace" font-weight="700" fill="#475569">{s2_n}</text>
  <text x="221" y="106" font-size="14" font-weight="700" fill="#0f172a">{s2_t}</text>
  <text x="221" y="132" font-size="12.5" fill="#1e293b">{s2_a}</text>
  <text x="221" y="155" font-size="12" fill="#475569">{s2_b}</text>
  <line x1="373" y1="117" x2="395" y2="117" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-bp)"/>

  <!-- Step 3 -->
  <rect x="398" y="60" width="164" height="114" rx="4" fill="#ffffff" stroke="#94a3b8" stroke-width="1.2"/>
  <text x="410" y="83" font-size="12" font-family="monospace" font-weight="700" fill="#475569">{s3_n}</text>
  <text x="410" y="106" font-size="14" font-weight="700" fill="#0f172a">{s3_t}</text>
  <text x="410" y="132" font-size="12.5" fill="#1e293b">{s3_a}</text>
  <text x="410" y="155" font-size="12" fill="#475569">{s3_b}</text>
  <line x1="562" y1="117" x2="584" y2="117" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-bp)"/>

  <!-- Step 4 (Monochrome ink emphasis) -->
  <rect x="587" y="60" width="164" height="114" rx="4" fill="#f1f5f9" stroke="#0f172a" stroke-width="1.5"/>
  <text x="599" y="83" font-size="12" font-family="monospace" font-weight="700" fill="#0f172a">{s4_n}</text>
  <text x="599" y="106" font-size="14" font-weight="700" fill="#0f172a">{s4_t}</text>
  <text x="599" y="132" font-size="12.5" fill="#0f172a">{s4_a}</text>
  <text x="599" y="155" font-size="12" fill="#334155">{s4_b}</text>
  <line x1="751" y1="117" x2="773" y2="117" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-bp)"/>

  <!-- Step 5 -->
  <rect x="776" y="60" width="164" height="114" rx="4" fill="#ffffff" stroke="#94a3b8" stroke-width="1.2"/>
  <text x="788" y="83" font-size="12" font-family="monospace" font-weight="700" fill="#475569">{s5_n}</text>
  <text x="788" y="106" font-size="14" font-weight="700" fill="#0f172a">{s5_t}</text>
  <text x="788" y="132" font-size="12.5" fill="#1e293b">{s5_a}</text>
  <text x="788" y="155" font-size="12" fill="#475569">{s5_b}</text>

  <!-- Subtle Footer Note -->
  <line x1="20" y1="194" x2="940" y2="194" stroke="#d8dee6" stroke-width="1"/>
  <text x="480" y="218" text-anchor="middle" font-size="12.5" fill="#334155">{foot}</text>
</svg>"##
    )
}

/// 2. Supported Log Sources Architecture Map (3 Tiers: Perimeter -> Servers -> Central Identity).
#[must_use]
pub fn svg_log_domains_matrix(loc: WorkbookLocale) -> String {
    let title = loc.pick(
        "Figure 2. 11 Supported Log Domains by Infrastructure Layer",
        "그림 2. 인프라 계층별 지원 로그 도메인 구조 (11개 도메인)",
    );
    let c1 = loc.pick("Layer 1 · Perimeter & Access", "계층 1 · 외부 접점 및 경계");
    let c2 = loc.pick("Layer 2 · Core Servers & Workloads", "계층 2 · 내부 서버 및 워크로드");
    let c3 = loc.pick("Layer 3 · Identity, Backup & General", "계층 3 · 중앙 인증 · 백업 · 아카이브");

    let l1 = [
        loc.pick("IIS / Apache / Nginx Web Logs", "IIS · Apache · Nginx 웹 접속 로그"),
        loc.pick("Windows HTTP.sys (HTTPERR)", "Windows HTTP.sys 오류 로그"),
        loc.pick("Exchange Server (OWA/ECP/SMTP)", "Exchange 메일 서버 로그"),
        loc.pick("VPN · Firewall · DNS · RADIUS", "VPN · 방화벽 · DNS · 네트워크"),
    ];
    let l2 = [
        loc.pick("Windows Event (.evtx / Sysmon)", "Windows 이벤트 · PowerShell · Sysmon"),
        loc.pick("Linux / UNIX (auth / auditd)", "Linux · UNIX 시스템 · auditd"),
        loc.pick("Database Audit (MSSQL/PG/MySQL)", "데이터베이스 감사 · 오류 로그"),
        loc.pick("Kubernetes · Containers · CI/CD", "Kubernetes · 컨테이너 · CI/CD"),
    ];
    let l3 = [
        loc.pick("Active Directory & ADCS", "Active Directory · 인증서(ADCS)"),
        loc.pick("ESXi / Hyper-V & Backup Servers", "가상화(ESXi/Hyper-V) · 백업"),
        loc.pick("General Text / CSV / JSON / ZIP", "일반 로그 및 압축 파일(.zip/.tgz)"),
    ];
    let note = loc.pick(
        "Cross-layer correlation connects external IPs, host accounts, and AD tickets on a single timeline.",
        "서로 다른 계층의 로그를 함께 입력하면 외부 IP, 서버 계정, 도메인 인증 기록을 하나의 시간축으로 연결해 분석합니다.",
    );

    format!(
        r##"<svg viewBox="0 0 960 302" width="100%" role="img" aria-label="{title}" xmlns="http://www.w3.org/2000/svg" class="manual-svg">
  <defs>
    <marker id="arr-dom" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto">
      <path d="M 1 1.5 L 8.5 5 L 1 8.5 z" fill="#334155"/>
    </marker>
  </defs>
  <rect x="1" y="1" width="958" height="300" rx="4" fill="#ffffff" stroke="#cbd5e1" stroke-width="1"/>
  <text x="20" y="30" font-size="14.5" font-weight="700" fill="#0f172a">{title}</text>
  <line x1="20" y1="42" x2="940" y2="42" stroke="#d8dee6" stroke-width="1"/>

  <!-- Column 1 -->
  <rect x="20" y="56" width="286" height="202" rx="4" fill="#f8fafc" stroke="#cbd5e1" stroke-width="1"/>
  <text x="34" y="80" font-size="13.5" font-weight="700" fill="#0f172a">{c1}</text>
  <line x1="34" y1="90" x2="292" y2="90" stroke="#d8dee6" stroke-width="1"/>
  <rect x="34" y="102" width="258" height="31" rx="3" fill="#ffffff" stroke="#cbd5e1"/><text x="44" y="122" font-size="12.5" fill="#1e293b">{l10}</text>
  <rect x="34" y="140" width="258" height="31" rx="3" fill="#ffffff" stroke="#cbd5e1"/><text x="44" y="160" font-size="12.5" fill="#1e293b">{l11}</text>
  <rect x="34" y="178" width="258" height="31" rx="3" fill="#ffffff" stroke="#cbd5e1"/><text x="44" y="198" font-size="12.5" fill="#1e293b">{l12}</text>
  <rect x="34" y="216" width="258" height="31" rx="3" fill="#ffffff" stroke="#cbd5e1"/><text x="44" y="236" font-size="12.5" fill="#1e293b">{l13}</text>

  <line x1="306" y1="157" x2="334" y2="157" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-dom)"/>

  <!-- Column 2 -->
  <rect x="337" y="56" width="286" height="202" rx="4" fill="#f8fafc" stroke="#cbd5e1" stroke-width="1"/>
  <text x="351" y="80" font-size="13.5" font-weight="700" fill="#0f172a">{c2}</text>
  <line x1="351" y1="90" x2="609" y2="90" stroke="#d8dee6" stroke-width="1"/>
  <rect x="351" y="102" width="258" height="31" rx="3" fill="#ffffff" stroke="#cbd5e1"/><text x="361" y="122" font-size="12.5" fill="#1e293b">{l20}</text>
  <rect x="351" y="140" width="258" height="31" rx="3" fill="#ffffff" stroke="#cbd5e1"/><text x="361" y="160" font-size="12.5" fill="#1e293b">{l21}</text>
  <rect x="351" y="178" width="258" height="31" rx="3" fill="#ffffff" stroke="#cbd5e1"/><text x="361" y="198" font-size="12.5" fill="#1e293b">{l22}</text>
  <rect x="351" y="216" width="258" height="31" rx="3" fill="#ffffff" stroke="#cbd5e1"/><text x="361" y="236" font-size="12.5" fill="#1e293b">{l23}</text>

  <line x1="623" y1="157" x2="651" y2="157" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-dom)"/>

  <!-- Column 3 -->
  <rect x="654" y="56" width="286" height="202" rx="4" fill="#f1f5f9" stroke="#0f172a" stroke-width="1.4"/>
  <text x="668" y="80" font-size="13.5" font-weight="700" fill="#0f172a">{c3}</text>
  <line x1="668" y1="90" x2="926" y2="90" stroke="#cbd5e1" stroke-width="1"/>
  <rect x="668" y="106" width="258" height="38" rx="3" fill="#ffffff" stroke="#94a3b8"/><text x="678" y="130" font-size="12.5" font-weight="700" fill="#0f172a">{l30}</text>
  <rect x="668" y="154" width="258" height="38" rx="3" fill="#ffffff" stroke="#94a3b8"/><text x="678" y="178" font-size="12.5" fill="#1e293b">{l31}</text>
  <rect x="668" y="202" width="258" height="38" rx="3" fill="#ffffff" stroke="#94a3b8"/><text x="678" y="226" font-size="12.5" fill="#1e293b">{l32}</text>

  <text x="480" y="284" text-anchor="middle" font-size="12.5" fill="#334155">{note}</text>
</svg>"##,
        l10 = l1[0],
        l11 = l1[1],
        l12 = l1[2],
        l13 = l1[3],
        l20 = l2[0],
        l21 = l2[1],
        l22 = l2[2],
        l23 = l2[3],
        l30 = l3[0],
        l31 = l3[1],
        l32 = l3[2],
    )
}

/// 3. Seven-Stage Intrusion Progression Map & Corresponding Log Artifacts.
#[must_use]
pub fn svg_killchain_map(loc: WorkbookLocale) -> String {
    let title = loc.pick(
        "Figure 3. Typical Intrusion Progression & Where Traces Appear in Logs",
        "그림 3. 일반적인 침투 단계별 진행 흐름과 관련 로그 위치",
    );
    let stages: [(&str, &str, &str); 7] = match loc {
        WorkbookLocale::Ko => [
            ("1. 탐색", "스캔 · 계정 시도", "IIS · VPN · OWA"),
            ("2. 최초 진입", "취약점 · 웹셸", "Exchange · IIS"),
            ("3. 권한 확보", "LSASS · ADCS", "AD · Windows"),
            ("4. 내부 이동", "PowerShell · WMI", "Windows · Linux"),
            ("5. 상주 · 은폐", "서비스 · 로그삭제", "Security · USN"),
            ("6. 복구 무력화", "백신 · 백업 삭제", "System · ESXi"),
            ("7. 유출 · 암호화", "DB 덤프 · 암호화", "DB · DNS · 백업"),
        ],
        WorkbookLocale::En => [
            ("1. Recon", "Scan / Spray", "IIS · VPN · OWA"),
            ("2. Entry", "Exploit / Shell", "Exchange · IIS"),
            ("3. Privilege", "LSASS / ADCS", "AD · Windows"),
            ("4. Lateral", "PS / WMI / RDP", "Windows · Linux"),
            ("5. Evade", "Service / Wipe", "Security · USN"),
            ("6. Sabotage", "AV / VSS Kill", "System · ESXi"),
            ("7. Impact", "Exfil / Encrypt", "DB · DNS · Backup"),
        ],
    };

    let mut nodes = String::new();
    for (idx, (st, act, log)) in stages.iter().enumerate() {
        let x = 20 + idx * 136;
        let is_pivot = idx == 2 || idx == 5;
        let (fill, stroke) = if is_pivot {
            ("#f1f5f9", "#0f172a")
        } else {
            ("#ffffff", "#94a3b8")
        };
        nodes.push_str(&format!(
            r##"  <rect x="{x}" y="60" width="124" height="114" rx="4" fill="{fill}" stroke="{stroke}" stroke-width="1.3"/>
  <text x="{cx}" y="86" text-anchor="middle" font-size="13" font-weight="700" fill="#0f172a">{st}</text>
  <line x1="{lx1}" y1="97" x2="{lx2}" y2="97" stroke="#d8dee6" stroke-width="1"/>
  <text x="{cx}" y="122" text-anchor="middle" font-size="12" fill="#1e293b">{act}</text>
  <text x="{cx}" y="152" text-anchor="middle" font-size="11.5" font-family="monospace" fill="#475569">{log}</text>
"##,
            cx = x + 62,
            lx1 = x + 10,
            lx2 = x + 114
        ));
        if idx < 6 {
            let ax1 = x + 124;
            let ax2 = x + 134;
            nodes.push_str(&format!(
                r##"  <line x1="{ax1}" y1="117" x2="{ax2}" y2="117" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-kc)"/>
"##
            ));
        }
    }

    let foot = loc.pick(
        "Correlation chains (CHAIN-001..010) link multiple stages sharing the same IP, account, or host.",
        "연쇄 규칙(CHAIN-001~010)은 동일 IP·계정·호스트에서 여러 단계가 이어질 때 하나의 사건 흐름으로 묶어 표시합니다.",
    );

    format!(
        r##"<svg viewBox="0 0 980 222" width="100%" role="img" aria-label="{title}" xmlns="http://www.w3.org/2000/svg" class="manual-svg">
  <defs>
    <marker id="arr-kc" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto">
      <path d="M 1 1.5 L 8.5 5 L 1 8.5 z" fill="#334155"/>
    </marker>
  </defs>
  <rect x="1" y="1" width="978" height="220" rx="4" fill="#ffffff" stroke="#cbd5e1" stroke-width="1"/>
  <text x="20" y="30" font-size="14.5" font-weight="700" fill="#0f172a">{title}</text>
  <line x1="20" y1="42" x2="960" y2="42" stroke="#d8dee6" stroke-width="1"/>
{nodes}
  <text x="490" y="202" text-anchor="middle" font-size="12.5" fill="#334155">{foot}</text>
</svg>"##
    )
}

/// 4. Four-State Output Classification Decision Tree.
#[must_use]
pub fn svg_four_state_verdict(loc: WorkbookLocale) -> String {
    let title = loc.pick(
        "Figure 4. How Findings Are Classified into Four Result States",
        "그림 4. 분석 결과 4가지 분류 판단 구조",
    );
    let root_t = loc.pick("Correlated Events & Evidence", "수집 로그 · 교차 검증 결과");
    let root_s = loc.pick("Rules + Chains + 6 Criteria", "규칙 · 연쇄 · 6가지 기준");

    let q1 = loc.pick("Violation confirmed?", "침해 근거 확인");
    let q2 = loc.pick("Normal baseline?", "정상 범위 일치");
    let q3 = loc.pick("Logs sufficient?", "핵심 로그 존재");
    let q4 = loc.pick("Logs missing?", "핵심 로그 누락");

    let v1_t = loc.pick("● Proven Violation", "● 침해 확인");
    let v1_c = "PROVEN_VIOLATION";
    let v1_a = loc.pick("Isolate & investigate", "우선 격리 · 상세 조사");

    let v2_t = loc.pick("■ Proven Benign", "■ 정상 확인");
    let v2_c = "PROVEN_BENIGN";
    let v2_a = loc.pick("Routine / approved op", "정상 운영 · 대응 불필요");

    let v3_t = loc.pick("▲ Inconclusive", "▲ 추가 확인 필요");
    let v3_c = "EPISTEMIC_INCONCLUSIVE";
    let v3_a = loc.pick("Collect probe & re-run", "추가 확인 후 재분석");

    let v4_t = loc.pick("◆ Blind Spot", "◆ 로그 누락 · 공백");
    let v4_c = "OBSERVABILITY_BLIND_SPOT";
    let v4_a = loc.pick("Collect missing logs", "감사 설정 확인 · 재수집");

    format!(
        r##"<svg viewBox="0 0 960 264" width="100%" role="img" aria-label="{title}" xmlns="http://www.w3.org/2000/svg" class="manual-svg">
  <defs>
    <marker id="arr-v4" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto">
      <path d="M 1 1.5 L 8.5 5 L 1 8.5 z" fill="#334155"/>
    </marker>
  </defs>
  <rect x="1" y="1" width="958" height="262" rx="4" fill="#ffffff" stroke="#cbd5e1" stroke-width="1"/>
  <text x="20" y="30" font-size="14.5" font-weight="700" fill="#0f172a">{title}</text>
  <line x1="20" y1="42" x2="940" y2="42" stroke="#d8dee6" stroke-width="1"/>

  <!-- Root Box -->
  <rect x="330" y="54" width="300" height="52" rx="4" fill="#f1f5f9" stroke="#0f172a" stroke-width="1.4"/>
  <text x="480" y="76" text-anchor="middle" font-size="14" font-weight="700" fill="#0f172a">{root_t}</text>
  <text x="480" y="96" text-anchor="middle" font-size="12" fill="#334155">{root_s}</text>

  <!-- Branch trunk & forks -->
  <line x1="480" y1="106" x2="480" y2="128" stroke="#334155" stroke-width="1.3"/>
  <line x1="128" y1="128" x2="832" y2="128" stroke="#334155" stroke-width="1.3"/>
  <line x1="128" y1="128" x2="128" y2="152" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-v4)"/>
  <line x1="363" y1="128" x2="363" y2="152" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-v4)"/>
  <line x1="597" y1="128" x2="597" y2="152" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-v4)"/>
  <line x1="832" y1="128" x2="832" y2="152" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-v4)"/>

  <!-- Branch labels -->
  <text x="128" y="121" text-anchor="middle" font-size="12" font-weight="600" fill="#334155">{q1}</text>
  <text x="363" y="121" text-anchor="middle" font-size="12" font-weight="600" fill="#334155">{q2}</text>
  <text x="597" y="121" text-anchor="middle" font-size="12" font-weight="600" fill="#334155">{q3}</text>
  <text x="832" y="121" text-anchor="middle" font-size="12" font-weight="600" fill="#334155">{q4}</text>

  <!-- 4 Result States -->
  <rect x="20" y="156" width="216" height="88" rx="4" fill="#ffffff" stroke="#991b1b" stroke-width="1.5"/>
  <text x="32" y="182" font-size="14" font-weight="700" fill="#991b1b">{v1_t}</text>
  <text x="32" y="203" font-size="11.5" font-family="monospace" fill="#475569">{v1_c}</text>
  <text x="32" y="229" font-size="12.5" fill="#1e293b">{v1_a}</text>

  <rect x="255" y="156" width="216" height="88" rx="4" fill="#ffffff" stroke="#166534" stroke-width="1.4"/>
  <text x="267" y="182" font-size="14" font-weight="700" fill="#166534">{v2_t}</text>
  <text x="267" y="203" font-size="11.5" font-family="monospace" fill="#475569">{v2_c}</text>
  <text x="267" y="229" font-size="12.5" fill="#1e293b">{v2_a}</text>

  <rect x="489" y="156" width="216" height="88" rx="4" fill="#ffffff" stroke="#713f12" stroke-width="1.4"/>
  <text x="501" y="182" font-size="14" font-weight="700" fill="#713f12">{v3_t}</text>
  <text x="501" y="203" font-size="11.5" font-family="monospace" fill="#475569">{v3_c}</text>
  <text x="501" y="229" font-size="12.5" fill="#1e293b">{v3_a}</text>

  <rect x="724" y="156" width="216" height="88" rx="4" fill="#f4f6f8" stroke="#334155" stroke-width="1.4"/>
  <text x="736" y="182" font-size="14" font-weight="700" fill="#334155">{v4_t}</text>
  <text x="736" y="203" font-size="11.5" font-family="monospace" fill="#475569">{v4_c}</text>
  <text x="736" y="229" font-size="12.5" fill="#1e293b">{v4_a}</text>
</svg>"##
    )
}

/// 5. Six Cross-Log Consistency Criteria Blueprint (3x2 Clean Grid).
#[must_use]
pub fn svg_six_conservation_laws(loc: WorkbookLocale) -> String {
    let title = loc.pick(
        "Figure 5. Six Cross-Log Consistency Criteria (What Contradictions Each Checks)",
        "그림 5. 6가지 로그 일관성 확인 기준 — 각 기준이 대조하는 모순",
    );
    let cells: [(&str, &str, &str); 6] = match loc {
        WorkbookLocale::Ko => [
            ("기준 01 · 선행 원인", "선행 로그인·부모 프로세스 없음", "→ 비정상 실행 · 위조 티켓"),
            ("기준 02 · 권한 근거", "승인 절차 없는 고권한 수행", "→ 권한 상승 · 서명 도구 악용"),
            ("기준 03 · 시각·순번", "EventRecordID 결손 · 시각 역전", "→ 로그 삭제 · 시간 조작"),
            ("기준 04 · 접근 경로", "경계 우회 이동 · 유인 자원 접촉", "→ 핵심 자산 접근 · 확산"),
            ("기준 05 · 누적 반출", "세션별 소량 조회·전송 누적", "→ 분할 정보 유출 식별"),
            ("기준 06 · 교차 대조", "호스트 로그 부재 vs 방화벽·DC", "→ 감시 중지 · 공백 분리"),
        ],
        WorkbookLocale::En => [
            ("01 · Antecedent", "Execution without valid parent/login", "-> Impossible spawn / forged ticket"),
            ("02 · Privilege", "High privilege without elevation step", "-> PrivEsc / hijacked signed binary"),
            ("03 · Continuity", "Missing record IDs / clock reversal", "-> Log clearing / timestomping"),
            ("04 · Boundary", "Direct Tier-0 jump / canary touch", "-> Lateral pivot / decoy hit"),
            ("05 · Cumulative", "Repeated small sensitive reads", "-> Low-and-slow drip exfiltration"),
            ("06 · Cross-Log", "Missing host logs vs firewall/DC", "-> Sensor blinding / blind spot"),
        ],
    };

    let mut grid = String::new();
    for (idx, (head, cond, res)) in cells.iter().enumerate() {
        let col = idx % 3;
        let row = idx / 3;
        let x = 20 + col * 312;
        let y = 58 + row * 96;
        grid.push_str(&format!(
            r##"  <rect x="{x}" y="{y}" width="296" height="82" rx="4" fill="#ffffff" stroke="#94a3b8" stroke-width="1.2"/>
  <text x="{tx}" y="{ty1}" font-size="13.5" font-weight="700" fill="#0f172a">{head}</text>
  <text x="{tx}" y="{ty2}" font-size="12.5" fill="#1e293b">{cond}</text>
  <text x="{tx}" y="{ty3}" font-size="12" fill="#475569">{res}</text>
"##,
            tx = x + 14,
            ty1 = y + 25,
            ty2 = y + 48,
            ty3 = y + 69,
        ));
    }

    format!(
        r##"<svg viewBox="0 0 960 256" width="100%" role="img" aria-label="{title}" xmlns="http://www.w3.org/2000/svg" class="manual-svg">
  <rect x="1" y="1" width="958" height="254" rx="4" fill="#ffffff" stroke="#cbd5e1" stroke-width="1"/>
  <text x="20" y="30" font-size="14.5" font-weight="700" fill="#0f172a">{title}</text>
  <line x1="20" y1="42" x2="940" y2="42" stroke="#d8dee6" stroke-width="1"/>
{grid}
</svg>"##
    )
}

/// 6. Field Execution & Follow-Up Verification Workflow.
#[must_use]
pub fn svg_field_workflows(loc: WorkbookLocale) -> String {
    let title = loc.pick(
        "Figure 6. Field Operation & Follow-Up Re-Analysis Procedure",
        "그림 6. 현장 분석 및 2차 추가 확인 절차",
    );
    let steps: [(&str, &str, &str); 4] = match loc {
        WorkbookLocale::Ko => [
            ("STEP 1 · 로그 수집", "대상 폴더 또는 .zip 지정", "실행 중인 .evtx 공유 읽기"),
            ("STEP 2 · 로컬 분석", "fdai-log-win.exe 실행", "기간 · 타임존 · 마스킹 선택"),
            ("STEP 3 · 보고서 검토", "Excel · HTML · IoC 확인", "4분류 · 연쇄 흐름 우선 검토"),
            ("STEP 4 · 2차 확인", "추가 확인 필요 항목 발생 시", "--ingest-probe-result 재분석"),
        ],
        WorkbookLocale::En => [
            ("STEP 1 · Collect", "Point to log folder or .zip", "Share-safe live .evtx read"),
            ("STEP 2 · Analyze", "Run fdai-log-win.exe", "Set date, timezone & masking"),
            ("STEP 3 · Review", "Inspect Excel / HTML / CSV", "Check 4-state verdict & chains"),
            ("STEP 4 · Follow-up", "If Inconclusive / Blind Spot", "Re-run with --ingest-probe-result"),
        ],
    };

    let mut items = String::new();
    for (idx, (t, a, b)) in steps.iter().enumerate() {
        let x = 20 + idx * 234;
        let (fill, stroke) = if idx == 3 {
            ("#f1f5f9", "#0f172a")
        } else {
            ("#ffffff", "#94a3b8")
        };
        items.push_str(&format!(
            r##"  <rect x="{x}" y="60" width="212" height="100" rx="4" fill="{fill}" stroke="{stroke}" stroke-width="1.3"/>
  <text x="{tx}" y="87" font-size="13.5" font-weight="700" fill="#0f172a">{t}</text>
  <text x="{tx}" y="116" font-size="12.5" fill="#1e293b">{a}</text>
  <text x="{tx}" y="142" font-size="12" fill="#475569">{b}</text>
"##,
            tx = x + 14,
        ));
        if idx < 3 {
            let ax1 = x + 212;
            let ax2 = x + 231;
            items.push_str(&format!(
                r##"  <line x1="{ax1}" y1="110" x2="{ax2}" y2="110" stroke="#334155" stroke-width="1.3" marker-end="url(#arr-wf)"/>
"##
            ));
        }
    }

    format!(
        r##"<svg viewBox="0 0 960 184" width="100%" role="img" aria-label="{title}" xmlns="http://www.w3.org/2000/svg" class="manual-svg">
  <defs>
    <marker id="arr-wf" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto">
      <path d="M 1 1.5 L 8.5 5 L 1 8.5 z" fill="#334155"/>
    </marker>
  </defs>
  <rect x="1" y="1" width="958" height="182" rx="4" fill="#ffffff" stroke="#cbd5e1" stroke-width="1"/>
  <text x="20" y="30" font-size="14.5" font-weight="700" fill="#0f172a">{title}</text>
  <line x1="20" y1="42" x2="940" y2="42" stroke="#d8dee6" stroke-width="1"/>
{items}
</svg>"##
    )
}
