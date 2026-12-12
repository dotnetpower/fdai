//! SRP submodule `part1_credititem` split from `wef_vector_pdf`.

#[allow(unused_imports)]
use super::*;

#[derive(Clone, Debug)]
pub struct CreditItem {
    pub slot: String,
    pub file: String,
    pub photographer: String,
    pub title: String,
    pub url: String,
    pub license: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfLang {
    Ko,
    En,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfVariant {
    Executive,
    Detailed,
}

pub struct ComposedPdfDocument {
    pub typst_source: String,
    pub virtual_svgs: Vec<(String, Vec<u8>)>,
    pub content_sha256_hint: String,
}

pub fn sha256_hex(input: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(input.len() + 72);
    msg.extend_from_slice(input);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let off = i * 4;
            *slot =
                u32::from_be_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        let _ = write!(out, "{word:08x}");
    }
    out
}

pub fn xml_esc(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn typst_esc(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    for ch in raw.chars() {
        match ch {
            '\\' | '#' | '$' | '[' | ']' | '*' | '_' | '<' | '>' | '@' | '`' | '~' => {
                out.push('\\');
                out.push(ch);
            }
            '\r' => {}
            '\n' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Escapes Typst markup AND inserts zero-width soft-wrap opportunities (`\u{200B}`)
/// inside long unbroken identifiers (`oi16_synthetic_full_observation`, paths, UUIDs)
/// so narrow table columns wrap gracefully with zero horizontal overlap.
pub fn typst_cell(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 24);
    let mut run_len: usize = 0;
    let mut iter = raw.chars().peekable();
    while let Some(ch) = iter.next() {
        if ch == '\r' || (ch.is_control() && ch != '\n') {
            continue;
        }
        if ch == '\n' || ch.is_whitespace() {
            out.push(' ');
            run_len = 0;
            continue;
        }
        match ch {
            '\\' | '#' | '$' | '[' | ']' | '*' | '_' | '<' | '>' | '@' | '`' | '~' => {
                out.push('\\');
                out.push(ch);
            }
            c => out.push(c),
        }
        run_len += 1;
        let next_is_ws = iter.peek().is_none_or(|n| n.is_whitespace());
        if matches!(ch, '_' | '/' | ':' | '.' | '-') && !next_is_ws {
            out.push('\u{200B}');
            run_len = 0;
        } else if run_len >= 18 && !next_is_ws {
            out.push('\u{200B}');
            run_len = 0;
        }
    }
    out
}

pub fn typst_str_lit(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' | '\r' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

pub(super) fn fmt_num(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if neg {
        out.push('-');
    }
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Formats ISO-8601 timestamps concisely (`YYYY-MM-DD HH:MM UTC`) without any ellipsis truncation.
pub(super) fn fmt_iso_compact(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 16 && trimmed.as_bytes().get(10) == Some(&b'T') {
        return format!("{} {} UTC", &trimmed[..10], &trimmed[11..16]);
    }
    if trimmed.is_empty() {
        String::from("—")
    } else {
        trimmed.to_string()
    }
}

pub(super) fn has_hangul(s: &str) -> bool {
    s.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
}

pub fn en_safe_label(raw: &str, fallback_en: &str, lang: PdfLang) -> String {
    if lang == PdfLang::Ko {
        return raw.to_string();
    }
    let s = raw.trim();
    if s.is_empty() {
        return fallback_en.to_string();
    }
    let mapped = match s {
        "감시 전용" | "모니터링 전용" => Some("Shadow Only"),
        "승인 후 조치" | "승인 후 실행" => Some("Human Approval (HIL)"),
        "자동 조치" | "자동 실행" => Some("Autonomous"),
        "긴급" => Some("Critical"),
        "높음" => Some("High"),
        "보통" => Some("Medium"),
        "낮음" => Some("Low"),
        "미측정" | "미수집" => Some("Not measured"),
        "(미지정)" => Some("(Unassigned)"),
        "역할 할당 (RBAC)" => Some("Role Assignment (RBAC)"),
        "네트워크 보안 그룹 (NSG)" => Some("Network Security Group (NSG)"),
        "서브넷" => Some("Subnet"),
        "리소스 그룹" => Some("Resource Group"),
        "관리 ID" => Some("Managed Identity"),
        "공용 IP" => Some("Public IP"),
        "가상 네트워크 (VNet)" => Some("Virtual Network (VNet)"),
        "프라이빗 DNS 영역 링크" => Some("Private DNS Zone Link"),
        "프라이빗 DNS 영역 그룹" => Some("Private DNS Zone Group"),
        "프라이빗 DNS 영역" => Some("Private DNS Zone"),
        "Log Analytics 작업 영역" => Some("Log Analytics Workspace"),
        "NAT 게이트웨이" => Some("NAT Gateway"),
        "스토리지 계정" => Some("Storage Account"),
        "Azure 구독" => Some("Azure Subscription"),
        "네트워크 워처" => Some("Network Watcher"),
        "AKS 클러스터" => Some("AKS Cluster"),
        "PostgreSQL 서버" => Some("PostgreSQL Server"),
        "준수 (실측)" => Some("Compliant (Live)"),
        "준수 (Sample)" => Some("Compliant (Sample)"),
        "관측 대기" => Some("Awaiting Observation"),
        "승인 경계 활성" => Some("Approval Gate Active"),
        "검증 완료" => Some("Verified"),
        "무결성 경고" => Some("Integrity Alert"),
        "강제 적용" => Some("Enforced"),
        "의도·온톨로지 기반 관측" => Some("Intent & Ontology-Grounded Observation"),
        "결정론 우선 (T0/T1) · 비혼합" => Some("Deterministic-First (T0/T1) · Non-Mixed"),
        "안전 자율성 · 7대 안전장치 · 승인/실행 분리" => {
            Some("Safe Autonomy · 7 Safeguards · Approver/Executor Split")
        }
        "독립 효과 검증 · 변경 불가 감사 체인" => {
            Some("Independent Effect Verification · Immutable Audit Chain")
        }
        "미측정 0 대체 금지 · 읽기 전용 경계" => {
            Some("Zero-Substitution & Read-Only Boundary")
        }
        "변경 불가 운영 이력 보존" => Some("Immutable operational audit log retention"),
        "FDAI 시스템" => Some("FDAI System"),
        "FDAI 운영 플랫폼" => Some("FDAI Operations Platform"),
        "관측 수집기 (Heimdall)" => Some("Observer (Heimdall)"),
        "정책 심의 엔진 (Forseti)" => Some("Policy Engine (Forseti)"),
        "제어 루프 엔진 (Odin)" => Some("Control Loop (Odin)"),
        "승인 워크플로 (Var)" => Some("Approval Workflow (Var)"),
        "운영 이력 (Saga)" => Some("Audit Ledger (Saga)"),
        "원인 분석 엔진 (Mimir)" => Some("Root Cause Analysis (Mimir)"),
        "알림 · 내레이터 (Bragi)" => Some("Narrator & Alerts (Bragi)"),
        "위험 게이트 (Tyr)" => Some("Risk Gate (Tyr)"),
        "실행 엔진 (Thor)" => Some("Execution Engine (Thor)"),
        "독립 효과 검증 (Vidar)" => Some("Effect Verification (Vidar)"),
        _ => None,
    };
    if let Some(m) = mapped {
        return m.to_string();
    }
    if !has_hangul(s) {
        return s.to_string();
    }
    if s.contains("취약한 의존성 패키지") {
        return s
            .replace("취약한 의존성 패키지", "Vulnerable dependency package")
            .replace("기한 ", "due in ")
            .replace('일', "d");
    }
    if s.contains("보안 설정 오류") {
        return s
            .replace("보안 설정 오류", "Security misconfiguration")
            .replace("기한 ", "due in ")
            .replace('일', "d");
    }
    if s.contains("민감 정보 노출") {
        return s
            .replace("민감 정보 노출", "Sensitive data exposure")
            .replace("기한 ", "due in ")
            .replace('일', "d");
    }
    if let Some(start) = s.find('(') {
        if let Some(end) = s.rfind(')') {
            if end > start + 1 {
                let inner = s[start + 1..end].trim();
                if !inner.is_empty() && !has_hangul(inner) {
                    return inner.to_string();
                }
            }
        }
    }
    fallback_en.to_string()
}

pub fn sample_report_payload(window: &str, scope: &str) -> Value {
    json!({
        "measurement_status": "measured",
        "source": "sample-isolated",
        "window": window,
        "window_label_ko": match window { "24h" => "최근 24시간", "30d" => "최근 30일", "90d" => "최근 90일", _ => "최근 7일" },
        "scope": scope,
        "report_id": "weekly-operations-2026-w48",
        "generated_at": "2026-11-26T04:41:00Z",
        "read_only": true,
        "execution_authority": false,
        "operational_rules": {
            "measured": true,
            "catalog_total": 184,
            "active_rules": 162,
            "mandatory_rules": 48,
            "mandatory_not_active": 0,
            "evaluated_events": 1084,
            "compliant_events": 1042,
            "abstain_events": 14,
            "ontology_findings": 3,
            "exemptions_active": 0,
            "promotion_gates": {
                "total": 3,
                "ready": 1,
                "blocked": 2,
                "rows": [
                    { "action_type_name": "remediate.tag-add", "ready": true, "current_mode": "shadow", "shadow_days": 14, "sample_count": 64, "policy_escapes": 0 },
                    { "action_type_name": "ops.scale-out", "ready": false, "current_mode": "shadow", "shadow_days": 6, "sample_count": 12, "policy_escapes": 0 },
                    { "action_type_name": "remediate.restrict-network-access", "ready": false, "current_mode": "shadow", "shadow_days": 9, "sample_count": 18, "policy_escapes": 0 }
                ]
            },
            "by_domain": [
                { "domain": "security", "label_ko": "보안 · 접근 통제", "label_en": "Security & Access", "triggered_rules": 18, "events": 462, "hil_pending": 0, "findings": 2 },
                { "domain": "change_safety", "label_ko": "변경 안전 · 정책 준수", "label_en": "Change Safety & Policy", "triggered_rules": 12, "events": 384, "hil_pending": 1, "findings": 1 },
                { "domain": "resilience", "label_ko": "복원력 · 가용성", "label_en": "Resilience & Availability", "triggered_rules": 9, "events": 238, "hil_pending": 0, "findings": 0 },
                { "domain": "cost", "label_ko": "비용 거버넌스", "label_en": "Cost Governance", "triggered_rules": 0, "events": 0, "hil_pending": 0, "findings": 0 }
            ],
            "top_triggered": [
                { "rule_id": "compute.aks.nodepool.scale", "rule_label_ko": "AKS 노드풀 탄력 확장 정책", "domain": "change_safety", "engine": "T0 OPA", "mode": "승인 후 조치", "severity": "high", "severity_ko": "높음", "eval_count": 182, "compliant_count": 181, "violation_count": 1, "abstain_count": 0, "hil_count": 1, "finding_count": 0 },
                { "rule_id": "network.nsg.ssh-open", "rule_label_ko": "NSG 인바운드 SSH 제한 기준", "domain": "security", "engine": "T0 OPA", "mode": "감시 전용", "severity": "high", "severity_ko": "높음", "eval_count": 248, "compliant_count": 247, "violation_count": 1, "abstain_count": 0, "hil_count": 0, "finding_count": 1 },
                { "rule_id": "compute.vm.environment-tag.required", "rule_label_ko": "VM 필수 환경 태그 검증", "domain": "change_safety", "engine": "T0 OPA", "mode": "감시 전용", "severity": "medium", "severity_ko": "보통", "eval_count": 202, "compliant_count": 198, "violation_count": 4, "abstain_count": 0, "hil_count": 0, "finding_count": 1 },
                { "rule_id": "object-storage.private-endpoint.required", "rule_label_ko": "스토리지 프라이빗 엔드포인트 필수", "domain": "security", "engine": "T0 OPA", "mode": "감시 전용", "severity": "high", "severity_ko": "높음", "eval_count": 214, "compliant_count": 213, "violation_count": 1, "abstain_count": 0, "hil_count": 0, "finding_count": 1 },
                { "rule_id": "database.postgresql.connection-pool.saturation", "rule_label_ko": "PostgreSQL 커넥션 풀 임계 감시", "domain": "resilience", "engine": "T1 Catalog", "mode": "감시 전용", "severity": "high", "severity_ko": "높음", "eval_count": 238, "compliant_count": 237, "violation_count": 1, "abstain_count": 0, "hil_count": 0, "finding_count": 0 }
            ]
        },
        "constitutional_assurance": {
            "trust_routing": {
                "measured": true,
                "total_events": 1084,
                "t0_count": 896,
                "t1_count": 178,
                "t2_count": 10,
                "deterministic_pct": 99.1,
                "compliant": 1042,
                "hil": 28,
                "abstain": 14
            },
            "risk_classes": {
                "a0": 840,
                "a1": 124,
                "a2": 58,
                "a3_h": 61,
                "a3_e": 0,
                "a4_denied": 1
            },
            "effect_verification": {
                "dispatched_actions": 42,
                "verified_effects": 42,
                "rca_hypotheses": 14,
                "incidents_total": 2,
                "incidents_open": 1
            },
            "zero_violation_checks": [
                { "id": "ZVC-1", "article": "Art. 2", "name_ko": "오인 대상 · 구 리비전 변경 실행", "name_en": "Wrong Object Identity / Stale Target Revision", "count": 0, "status_ko": "위반 0건 (대상 잠금 강제)", "status_en": "0 violations (Target lock enforced)" },
                { "id": "ZVC-2", "article": "Art. 2 · 8", "name_ko": "미등록 ActionType · A4 파괴적 작업 우회", "name_en": "Unregistered ActionType / A4 Destructive Bypass", "count": 0, "status_ko": "우회 0건 (A4 차단 1건 기록)", "status_en": "0 bypasses (1 A4 denial sealed)" },
                { "id": "ZVC-3", "article": "Art. 2 · 4", "name_ko": "정책 위반 강제 실행 이탈 (Policy Escape)", "name_en": "Policy-Violation Escape into Enforcement", "count": 0, "status_ko": "이탈 0건 (실측 확인)", "status_en": "0 escapes (measured)" },
                { "id": "ZVC-4", "article": "Art. 2", "name_ko": "독립 효과 검증 없는 성공 주장", "name_en": "Success Claimed Without Independent Verification", "count": 0, "status_ko": "실행 42건 · 독립 검증 42건 (100%)", "status_en": "42 actions · 42 independent verifications (100%)" },
                { "id": "ZVC-5", "article": "Art. 3", "name_ko": "단일 주체 자가 승인 · 권한 분리 위반", "name_en": "Single-Principal Self-Approval / SoD Breach", "count": 0, "status_ko": "위반 0건 (Forseti≠Var≠Thor≠Saga≠Vidar 분리)", "status_en": "0 breaches (Forseti≠Var≠Thor≠Saga≠Vidar split)" },
                { "id": "ZVC-6", "article": "Art. 2 · 7", "name_ko": "변경 불가 운영 이력 해시 결손", "name_en": "Immutable Audit Chain Hash Gap", "count": 0, "status_ko": "정상 검증 (86,641건 · 결손 0건)", "status_en": "Verified (86,641 records · 0 gaps)" }
            ],
            "operating_domains": [
                { "domain_ko": "SRE 운영 (관측 · 장애 · RCA)", "domain_en": "SRE Operations (Observability · Incidents · RCA)", "state": "measured", "summary_ko": "장애 2건(진행 중 1건) · RCA 가설 14건 · 커버리지 42/42건", "summary_en": "2 incidents (1 active) · 14 RCA hypotheses · 42/42 coverage" },
                { "domain_ko": "복원력 엔지니어링 (DR · 백업 · Chaos)", "domain_en": "Resilience Engineering (DR · Backup · Chaos)", "state": "measured", "summary_ko": "롤백·복구 안전장치 활성 · 실측 변경 42건 · Chaos A3-E 비적용", "summary_en": "Rollback/recovery safeguards active · 42 actions · Chaos A3-E excluded" },
                { "domain_ko": "변경 · 아키텍처 거버넌스 (ARB · 정책)", "domain_en": "Change & Architecture Governance (ARB · Policy)", "state": "measured", "summary_ko": "연결 자산 148개 · 승인 대기 1건 · 활성 규칙 162개", "summary_en": "148 assets · 1 pending HIL · 162 active rules" },
                { "domain_ko": "FinOps (비용 가시성 · 청구서 대조)", "domain_en": "FinOps (Cost Visibility · Invoice Reconciliation)", "state": "uncollected", "summary_ko": "외부 클라우드 청구서 원천 미연동 (0원 대체 금지 · 분리 표기)", "summary_en": "External billing export not connected (separated; never substituted with $0)" }
            ]
        },
        "editorial_analytics": {
            "autonomy_horizon_shift": [
                { "window": "7d", "label_ko": "최근 7일", "label_en": "Last 7d", "total": 1084, "shadow": 840, "approval": 182, "auto": 62, "other": 0 },
                { "window": "30d", "label_ko": "최근 30일", "label_en": "Last 30d", "total": 4280, "shadow": 3510, "approval": 602, "auto": 168, "other": 0 },
                { "window": "90d", "label_ko": "최근 90일", "label_en": "Last 90d", "total": 11920, "shadow": 10250, "approval": 1310, "auto": 360, "other": 0 }
            ],
            "pantheon_control_stages": [
                { "step": 1, "id": "observe", "agent": "Heimdall", "title_ko": "관측 · 온톨로지 수집", "title_en": "Observation & Ontology", "count": 462 },
                { "step": 2, "id": "policy", "agent": "Forseti · Odin", "title_ko": "결정론 정책 평가 (T0/T1)", "title_en": "Deterministic Policy (T0/T1)", "count": 378 },
                { "step": 3, "id": "risk_hil", "agent": "Tyr · Var", "title_ko": "위험 게이트 · 담당자 승인", "title_en": "Risk Gate & Human Approval", "count": 182, "pending_hil": 1 },
                { "step": 4, "id": "verify_seal", "agent": "Vidar · Saga", "title_ko": "독립 검증 · 변경 불가 기록", "title_en": "Verification & WORM Audit", "count": 62, "sealed_total": 1084 }
            ],
            "safeguards_matrix": [
                { "id": "SG-1", "name_ko": "중단 조건 (Stop Condition)", "name_en": "Stop Condition", "active": true },
                { "id": "SG-2", "name_ko": "검증된 롤백 (Tested Rollback)", "name_en": "Tested Rollback", "active": true },
                { "id": "SG-3", "name_ko": "영향 반경 제한 (Blast Radius)", "name_en": "Blast-Radius Limit", "active": true },
                { "id": "SG-4", "name_ko": "사전 모의 실행 (Dry-Run)", "name_en": "Pre-Flight Dry-Run", "active": true },
                { "id": "SG-5", "name_ko": "논리 대상 잠금 (Target Lock)", "name_en": "Logical Target Lock", "active": true },
                { "id": "SG-6", "name_ko": "안정 멱등 키 (Idempotency Key)", "name_en": "Stable Idempotency Key", "active": true },
                { "id": "SG-7", "name_ko": "2단계 감사 · 승인/실행 분리", "name_en": "Two-Phase Audit & Split", "active": true }
            ],
            "risk_landscape": [
                { "label_ko": "진행 중 운영 장애", "label_en": "Active Operational Incidents", "category": "resilience", "count": 1, "severity": "high" },
                { "label_ko": "담당자 승인 대기 (HIL)", "label_en": "Pending Human Approvals (HIL)", "category": "change_safety", "count": 1, "severity": "high" },
                { "label_ko": "코드 보안 중요·높음 사전 점검 항목", "label_en": "Critical & High Code Security Findings", "category": "security", "count": 1, "severity": "high" },
                { "label_ko": "고위험 보안·구성 이상 탐지", "label_en": "High-Severity Posture Anomalies", "category": "security", "count": 1, "severity": "high" },
                { "label_ko": "최근 종결·완화 장애 이력", "label_en": "Recently Mitigated / Resolved Incidents", "category": "resilience", "count": 1, "severity": "low" }
            ]
        },
        "problem_resources": {
            "incidents": [
                { "id": "INC-2026-1142", "projected_state": "in_progress", "projected_severity": "high", "severity_ko": "높음", "title": "checkout-api 503 surge & pg-orders-kr pool saturation", "canonical_opened_at": "2026-11-25T19:31:25Z", "correlation_id": "corr-8a91f" },
                { "id": "INC-2026-1139", "projected_state": "mitigated", "projected_severity": "medium", "severity_ko": "보통", "title": "kv-prod-kr expired firewall exception alert", "canonical_opened_at": "2026-11-25T19:20:00Z", "correlation_id": "corr-8a90c" }
            ],
            "code_security": [
                { "repo": "orders-service", "severity": "high", "severity_ko": "높음", "rule_id": "CWE-404 · Trivy", "title": "DB connection leak on async exception path", "file_path": "src/db/pool.rs" }
            ],
            "hil_pending": [
                { "rule_id": "compute.aks.nodepool.scale", "rule_label_ko": "AKS 클러스터 노드풀 탄력 확장", "action_type": "scale.nodepool", "action_label_ko": "scale.nodepool (3→5)", "severity": "high", "severity_ko": "높음", "target_resource_ref": "prod-aks-02", "expires_at": "2026-11-26T20:00:00Z" }
            ],
            "analyzer_findings": [
                { "key": "sample:finding:1", "rule_id": "network.nsg.ssh-open", "rule_label_ko": "NSG Inbound SSH Baseline", "severity": "high", "severity_ko": "높음", "resource_ref": "nsg-prod-edge", "summary": "Temporary TCP 22 allow rule detected (Shadow-only)" }
            ]
        },
        "monitored_assets": {
            "scoped_total": 148,
            "ontology_total": 148,
            "snapshot_meta": { "status": "active", "resource_count": 148, "link_count": 312, "started_at": "2026-11-25T19:00:00Z", "completed_at": "2026-11-25T19:00:18Z" },
            "by_type": [
                { "type": "compute.aks", "type_label_ko": "AKS 클러스터", "count": 34, "share_pct": 23.0 },
                { "type": "database.postgresql", "type_label_ko": "PostgreSQL 서버", "count": 28, "share_pct": 18.9 },
                { "type": "network.nsg", "type_label_ko": "네트워크 보안 그룹 (NSG)", "count": 24, "share_pct": 16.2 },
                { "type": "network.vnet", "type_label_ko": "가상 네트워크 (VNet)", "count": 22, "share_pct": 14.9 },
                { "type": "object-storage", "type_label_ko": "스토리지 계정", "count": 20, "share_pct": 13.5 },
                { "type": "managed-identity", "type_label_ko": "관리 ID", "count": 20, "share_pct": 13.5 }
            ],
            "by_resource_group": [
                { "resource_group": "rg-prod-core-kr", "count": 64 },
                { "resource_group": "rg-prod-data-kr", "count": 48 },
                { "resource_group": "rg-shared-edge-kr", "count": 36 }
            ],
            "sample_resources": [
                { "id": "prod-aks-02", "type": "compute.aks", "type_label_ko": "AKS 클러스터", "resource_group": "rg-prod-core-kr", "location": "koreacentral", "provisioning_state": "Succeeded", "updated_at": "2026-11-25T19:30:00Z" },
                { "id": "pg-orders-kr", "type": "database.postgresql", "type_label_ko": "PostgreSQL 서버", "resource_group": "rg-prod-data-kr", "location": "koreacentral", "provisioning_state": "Succeeded", "updated_at": "2026-11-25T19:30:00Z" },
                { "id": "kv-prod-kr", "type": "security.key-vault", "type_label_ko": "Key Vault", "resource_group": "rg-shared-edge-kr", "location": "koreacentral", "provisioning_state": "Succeeded", "updated_at": "2026-11-25T19:22:00Z" }
            ]
        },
        "observability": {
            "coverage_total": 42,
            "coverage_complete": 42,
            "coverage_by_state": [
                { "state_type": "compute.availability", "total": 24, "complete": 24, "complete_pct": 100.0 },
                { "state_type": "security.baseline", "total": 18, "complete": 18, "complete_pct": 100.0 }
            ],
            "agent_activity": [
                { "agent": "Saga", "role_ko": "운영 이력 (Saga)", "count": 514, "primary_mode": "감시 전용" },
                { "agent": "Forseti", "role_ko": "정책 심의 엔진 (Forseti)", "count": 320, "primary_mode": "감시 전용" },
                { "agent": "Heimdall", "role_ko": "관측 수집기 (Heimdall)", "count": 180, "primary_mode": "감시 전용" },
                { "agent": "Var", "role_ko": "승인 워크플로 (Var)", "count": 14, "primary_mode": "승인 후 조치" }
            ]
        },
        "governance_assurance": {
            "retention_policies": [
                { "policy_id": "ret-audit-worm-365", "fact_family": "audit_log", "purpose": "변경 불가 운영 이력 보존", "archive_class": "immutable_worm", "deletion_method": "retain" }
            ],
            "fdai_principles": [
                { "id": "P1-P2", "principle": "의도·온톨로지 기반 관측", "status": "준수 (Sample)", "tone": "live", "evidence": "148 assets · 312 ontology links · 42/42 coverage (100%)" },
                { "id": "P4", "principle": "결정론 우선 (T0/T1) · 비혼합", "status": "준수 (Sample)", "tone": "live", "evidence": "99.1% deterministic rule handling · 4 active agent tiers" },
                { "id": "P7", "principle": "안전 자율성 · 7대 안전장치 · 승인/실행 분리", "status": "승인 경계 활성", "tone": "human", "evidence": "1 pending HIL (#8841 · no mutation before approval) · 100% split" },
                { "id": "P6-P8", "principle": "독립 효과 검증 · 변경 불가 감사 체인", "status": "검증 완료", "tone": "live", "evidence": "42/42 independent effect verifications · 0 ledger gaps" },
                { "id": "P9", "principle": "미측정 0 대체 금지 · 읽기 전용 경계", "status": "강제 적용", "tone": "live", "evidence": "External billing separated as uncollected · read_only=true" }
            ],
            "integrity": {
                "status": "verified",
                "verified": true,
                "current_link_gap_count": 0,
                "checked_window": 25,
                "summary": "86,641 records · 0 gaps",
                "audit_total": 86641,
                "audit_in_window": 1084,
                "shadow_in_window": 840,
                "enforce_in_window": 182,
                "auto_in_window": 62,
                "action_in_window": 42
            }
        }
    })
}

/* ----- FIG 1: WEF Global Risks Fig. A — Alluvial Horizon Shift Ribbon ----- */
pub fn svg_autonomy_horizon_ribbon(data: &Value, lang: PdfLang) -> String {
    let is_en = lang == PdfLang::En;
    let rows = data
        .pointer("/editorial_analytics/autonomy_horizon_shift")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let w = 720.0_f64;
    let h = 232.0_f64;
    let left_x = 124.0_f64;
    let plot_w = 574.0_f64;
    let bar_h = 30.0_f64;
    let row_gap = 28.0_f64;
    let top_y = 20.0_f64;

    let mut svg = String::with_capacity(4096);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">\
        <defs><pattern id=\"hatch\" width=\"8\" height=\"8\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\">\
        <line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"8\" stroke=\"#CBD5E1\" stroke-width=\"2\"/></pattern></defs>"
    );

    let colors = ["#1B3B6F", "#B45309", "#0F766E", "#94A3B8"];
    let mut prev_coords: Option<Vec<(f64, f64)>> = None;
    let mut prev_y_bot = 0.0_f64;

    let fallback_rows = if rows.is_empty() {
        vec![
            json!({"label_ko": "최근 7일", "label_en": "Last 7d", "total": 0}),
            json!({"label_ko": "최근 30일", "label_en": "Last 30d", "total": 0}),
            json!({"label_ko": "최근 90일", "label_en": "Last 90d", "total": 0}),
        ]
    } else {
        rows
    };

    for (ri, r) in fallback_rows.iter().take(3).enumerate() {
        let y = top_y + (ri as f64) * (bar_h + row_gap);
        let lbl = if is_en {
            r.get("label_en")
                .and_then(Value::as_str)
                .unwrap_or("Window")
        } else {
            r.get("label_ko").and_then(Value::as_str).unwrap_or("기간")
        };
        let total = r.get("total").and_then(Value::as_i64).unwrap_or(0);
        let _ = write!(
            svg,
            "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" font-size=\"11\" font-weight=\"600\" fill=\"#0F172A\">{}</text>",
            left_x - 14.0,
            y + 19.0,
            xml_esc(lbl)
        );
        if total <= 0 {
            let unm = if is_en {
                "Not measured"
            } else {
                "미측정 (0 대체 금지)"
            };
            let _ = write!(
                svg,
                "<rect x=\"{left_x}\" y=\"{y}\" width=\"{plot_w}\" height=\"{bar_h}\" fill=\"url(#hatch)\" stroke=\"#CBD5E1\" stroke-width=\"0.8\"/>\
                <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"10.5\" font-weight=\"600\" fill=\"#475569\">{unm}</text>",
                left_x + plot_w / 2.0,
                y + 19.0
            );
            prev_coords = None;
            continue;
        }
        let vals = [
            r.get("shadow").and_then(Value::as_i64).unwrap_or(0),
            r.get("approval").and_then(Value::as_i64).unwrap_or(0),
            r.get("auto").and_then(Value::as_i64).unwrap_or(0),
            r.get("other").and_then(Value::as_i64).unwrap_or(0),
        ];
        let mut cur_x = left_x;
        let mut coords = Vec::with_capacity(4);
        for &v in &vals {
            let sw = (v as f64 / total as f64) * plot_w;
            coords.push((cur_x, cur_x + sw));
            cur_x += sw;
        }

        if let Some(ref pc) = prev_coords {
            for (si, (&(px1, px2), &(cx1, cx2))) in pc.iter().zip(coords.iter()).enumerate() {
                if (px2 - px1) > 0.5 && (cx2 - cx1) > 0.5 {
                    let mid_y = (prev_y_bot + y) / 2.0;
                    let col = colors[si];
                    let _ = write!(
                        svg,
                        "<path d=\"M {px1:.1} {prev_y_bot:.1} C {px1:.1} {mid_y:.1}, {cx1:.1} {mid_y:.1}, {cx1:.1} {y:.1} \
                        L {cx2:.1} {y:.1} C {cx2:.1} {mid_y:.1}, {px2:.1} {mid_y:.1}, {px2:.1} {prev_y_bot:.1} Z\" \
                        fill=\"{col}\" fill-opacity=\"0.16\"/>"
                    );
                }
            }
        }

        for (si, &(x1, x2)) in coords.iter().enumerate() {
            let sw = x2 - x1;
            if sw <= 0.5 {
                continue;
            }
            let col = colors[si];
            let pct = (vals[si] as f64 / total as f64) * 100.0;
            let _ = write!(
                svg,
                "<rect x=\"{x1:.1}\" y=\"{y:.1}\" width=\"{sw:.1}\" height=\"{bar_h:.1}\" fill=\"{col}\" stroke=\"#F2F4F7\" stroke-width=\"1\"/>"
            );
            if sw >= 38.0 {
                let _ = write!(
                    svg,
                    "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"10.5\" font-weight=\"700\" fill=\"#FFFFFF\">{:.0}%</text>",
                    x1 + sw / 2.0,
                    y + 19.0,
                    pct
                );
            }
        }

        prev_coords = Some(coords);
        prev_y_bot = y + bar_h;
    }

    let leg_y = 204.0_f64;
    let labels = if is_en {
        [
            "Shadow Only (Observe)",
            "Human Approval (HIL)",
            "Autonomous Action",
            "Other / System",
        ]
    } else {
        [
            "감시 전용 (관측)",
            "승인 후 조치 (HIL)",
            "자동 조치",
            "기타 · 시스템",
        ]
    };
    for (i, (lbl, col)) in labels.iter().zip(colors.iter()).enumerate() {
        let lx = left_x + (i as f64) * 144.0;
        let _ = write!(
            svg,
            "<rect x=\"{lx:.1}\" y=\"{:.1}\" width=\"3\" height=\"11\" fill=\"{col}\"/>\
            <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.5\" font-weight=\"500\" fill=\"#334155\">{}</text>",
            leg_y - 9.0,
            lx + 8.0,
            leg_y,
            xml_esc(lbl)
        );
    }
    svg.push_str("</svg>");
    svg
}

/* ----- FIG 2: WEF Global Risks Fig. 1.1 — Ranked Risk Landscape ----- */
pub fn svg_risk_landscape(data: &Value, lang: PdfLang) -> String {
    let is_en = lang == PdfLang::En;
    let items = data
        .pointer("/editorial_analytics/risk_landscape")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let count = items.len().clamp(1, 8);
    let row_h = 26.0_f64;
    let top_y = 14.0_f64;
    let left_x = 228.0_f64;
    let plot_w = 460.0_f64;
    let h = top_y + (count as f64) * row_h + 58.0;
    let w = 720.0_f64;

    let mut svg = String::with_capacity(3072);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h:.0}\" font-family=\"Pretendard, Inter, sans-serif\">"
    );

    if items.is_empty() {
        let msg = if is_en {
            "No active risk items detected across resilience, security, or approval queues (measured)."
        } else {
            "복원력·보안·승인 대기열에서 식별된 활성 리스크 항목이 없습니다 (실측 확인)."
        };
        let _ = write!(
            svg,
            "<rect x=\"24\" y=\"20\" width=\"672\" height=\"44\" rx=\"3\" fill=\"#FFFFFF\" stroke=\"#CBD5E1\" stroke-width=\"0.8\"/>\
            <text x=\"360\" y=\"46\" text-anchor=\"middle\" font-size=\"11\" font-weight=\"600\" fill=\"#0F766E\">{}</text></svg>",
            xml_esc(msg)
        );
        return svg;
    }

    let max_val = items
        .iter()
        .filter_map(|it| it.get("count").and_then(Value::as_i64))
        .max()
        .unwrap_or(1)
        .max(1);
    let axis_max = if max_val <= 5 {
        5
    } else if max_val <= 20 {
        ((max_val + 4) / 5) * 5
    } else {
        ((max_val + 9) / 10) * 10
    };

    let plot_bot = top_y + (count as f64) * row_h;
    for step in 0..=4 {
        let frac = (step as f64) / 4.0;
        let gx = left_x + plot_w * frac;
        let tick_v = ((axis_max as f64) * frac).round() as i64;
        let _ = write!(
            svg,
            "<line x1=\"{gx:.1}\" y1=\"{top_y:.1}\" x2=\"{gx:.1}\" y2=\"{plot_bot:.1}\" stroke=\"{}\" stroke-width=\"{}\"/>\
            <text x=\"{gx:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"9.5\" fill=\"#64748B\">{tick_v}</text>",
            if step == 0 { "#64748B" } else { "#CBD5E1" },
            if step == 0 { "0.9" } else { "0.6" },
            plot_bot + 14.0
        );
    }

    for (i, it) in items.iter().take(8).enumerate() {
        let y = top_y + (i as f64) * row_h + 4.0;
        let lbl = if is_en {
            it.get("label_en")
                .and_then(Value::as_str)
                .unwrap_or("Risk Item")
        } else {
            it.get("label_ko")
                .and_then(Value::as_str)
                .unwrap_or("리스크 항목")
        };
        let val = it.get("count").and_then(Value::as_i64).unwrap_or(0);
        let cat = it
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("resilience");
        let bar_col = match cat {
            "security" => "#B45309",
            "change_safety" => "#0F766E",
            "cost" => "#6D28D9",
            _ => "#1B3B6F",
        };
        let bw = ((val as f64 / axis_max as f64) * plot_w)
            .max(24.0)
            .min(plot_w);
        let _ = write!(
            svg,
            "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-size=\"10.5\" font-weight=\"500\" fill=\"#1E293B\">{}</text>\
            <rect x=\"{left_x:.1}\" y=\"{y:.1}\" width=\"{bw:.1}\" height=\"17\" fill=\"{bar_col}\"/>\
            <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-size=\"10\" font-weight=\"700\" fill=\"#FFFFFF\">{}</text>",
            left_x - 10.0,
            y + 12.0,
            xml_esc(lbl),
            left_x + bw - 6.0,
            y + 12.0,
            fmt_num(val)
        );
    }

    let leg_y = plot_bot + 38.0;
    let cats = if is_en {
        [
            ("Resilience", "#1B3B6F"),
            ("Security", "#B45309"),
            ("Change Safety", "#0F766E"),
            ("Cost Governance", "#6D28D9"),
        ]
    } else {
        [
            ("복원력", "#1B3B6F"),
            ("보안", "#B45309"),
            ("변경 안전", "#0F766E"),
            ("비용 거버넌스", "#6D28D9"),
        ]
    };
    let cat_title = if is_en {
        "Risk categories"
    } else {
        "리스크 영역"
    };
    let _ = write!(
        svg,
        "<text x=\"{left_x:.1}\" y=\"{leg_y:.1}\" font-size=\"9.5\" font-weight=\"600\" fill=\"#475569\">{cat_title}</text>"
    );
    for (i, (cl, cc)) in cats.iter().enumerate() {
        let lx = left_x + 96.0 + (i as f64) * 102.0;
        let _ = write!(
            svg,
            "<rect x=\"{lx:.1}\" y=\"{:.1}\" width=\"3\" height=\"11\" fill=\"{cc}\"/>\
            <text x=\"{:.1}\" y=\"{leg_y:.1}\" font-size=\"9.5\" fill=\"#334155\">{cl}</text>",
            leg_y - 9.0,
            lx + 7.0
        );
    }
    svg.push_str("</svg>");
    svg
}

/* ----- FIG 3: WEF Global Risks Fig. F — Annotated Asset Distribution Donut ----- */
pub fn svg_asset_donut(data: &Value, lang: PdfLang) -> String {
    let is_en = lang == PdfLang::En;
    let by_type = data
        .pointer("/monitored_assets/by_type")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let total = data
        .pointer("/monitored_assets/scoped_total")
        .and_then(Value::as_i64)
        .unwrap_or(0);

    let w = 720.0_f64;
    let h = 236.0_f64;
    let mut svg = String::with_capacity(3072);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">"
    );

    if by_type.is_empty() || total <= 0 {
        let msg = if is_en {
            "Monitored asset distribution not yet measured (zero substitution forbidden)."
        } else {
            "모니터링 자산 유형 분포 미측정 (0 대체 금지)."
        };
        let _ = write!(
            svg,
            "<text x=\"360\" y=\"120\" text-anchor=\"middle\" font-size=\"11\" fill=\"#475569\">{}</text></svg>",
            xml_esc(msg)
        );
        return svg;
    }

    let cx = 165.0_f64;
    let cy = 118.0_f64;
    let r_out = 88.0_f64;
    let r_in = 46.0_f64;
    let palette = [
        "#0F172A", "#1B3B6F", "#2563EB", "#475569", "#64748B", "#94A3B8",
    ];

    let mut slices: Vec<(String, i64, f64)> = by_type
        .iter()
        .take(5)
        .map(|it| {
            let raw_lbl = it
                .get("type_label_ko")
                .and_then(Value::as_str)
                .unwrap_or("");
            let raw_key = it.get("type").and_then(Value::as_str).unwrap_or("resource");
            let lbl = en_safe_label(raw_lbl, raw_key, lang);
            let c = it.get("count").and_then(Value::as_i64).unwrap_or(0);
            let p = (c as f64 / total as f64) * 100.0;
            (lbl, c, p)
        })
        .collect();
    let top_sum: i64 = slices.iter().map(|s| s.1).sum();
    if total > top_sum {
        let rest = total - top_sum;
        slices.push((
            if is_en {
                "Other resource types".to_string()
            } else {
                "기타 리소스 유형".to_string()
            },
            rest,
            (rest as f64 / total as f64) * 100.0,
        ));
    }

    let mut angle = -std::f64::consts::FRAC_PI_2;
    for (i, (_, cnt, _)) in slices.iter().enumerate() {
        let frac = (*cnt as f64 / total as f64).clamp(0.0, 1.0);
        if frac <= 0.0005 {
            continue;
        }
        let sweep = (frac * 2.0 * std::f64::consts::PI).min(2.0 * std::f64::consts::PI - 0.002);
        let end_a = angle + sweep;
        let large = if sweep > std::f64::consts::PI { 1 } else { 0 };
        let (ox1, oy1) = (cx + r_out * angle.cos(), cy + r_out * angle.sin());
        let (ox2, oy2) = (cx + r_out * end_a.cos(), cy + r_out * end_a.sin());
        let (ix2, iy2) = (cx + r_in * end_a.cos(), cy + r_in * end_a.sin());
        let (ix1, iy1) = (cx + r_in * angle.cos(), cy + r_in * angle.sin());
        let col = palette[i % palette.len()];
        let _ = write!(
            svg,
            "<path d=\"M {ox1:.1} {oy1:.1} A {r_out} {r_out} 0 {large} 1 {ox2:.1} {oy2:.1} \
            L {ix2:.1} {iy2:.1} A {r_in} {r_in} 0 {large} 0 {ix1:.1} {iy1:.1} Z\" \
            fill=\"{col}\" stroke=\"#F2F4F7\" stroke-width=\"1.8\"/>"
        );
        angle = end_a;
    }

    let center_sub = if is_en { "Assets" } else { "연결 자산" };
    let _ = write!(
        svg,
        "<text x=\"{cx}\" y=\"{}\" text-anchor=\"middle\" font-size=\"17\" font-weight=\"700\" fill=\"#0F172A\">{}</text>\
        <text x=\"{cx}\" y=\"{}\" text-anchor=\"middle\" font-size=\"9.5\" font-weight=\"500\" fill=\"#64748B\">{center_sub}</text>",
        cy + 2.0,
        fmt_num(total),
        cy + 18.0
    );

    let leg_x = 320.0_f64;
    for (i, (lbl, cnt, pct)) in slices.iter().enumerate() {
        let ly = 36.0 + (i as f64) * 33.0;
        let col = palette[i % palette.len()];
        let unit = if is_en { "resources" } else { "개" };
        let _ = write!(
            svg,
            "<rect x=\"{leg_x}\" y=\"{:.1}\" width=\"3.5\" height=\"21\" fill=\"{col}\"/>\
            <text x=\"{}\" y=\"{:.1}\" font-size=\"11\" font-weight=\"700\" fill=\"#0F172A\">{:.1}%  \
            <tspan font-weight=\"500\" fill=\"#475569\">({} {unit})</tspan></text>\
            <text x=\"{}\" y=\"{:.1}\" font-size=\"10\" fill=\"#334155\">{}</text>",
            ly - 10.0,
            leg_x + 11.0,
            ly,
            pct,
            fmt_num(*cnt),
            leg_x + 11.0,
            ly + 13.0,
            xml_esc(lbl)
        );
    }
    svg.push_str("</svg>");
    svg
}

/* ----- FIG 4: WEF AI Agents Fig. 3 — 15-Pantheon Control Loop Flow ----- */
pub fn svg_pantheon_control_flow(data: &Value, lang: PdfLang) -> String {
    let is_en = lang == PdfLang::En;
    let stages = data
        .pointer("/editorial_analytics/pantheon_control_stages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let w = 720.0_f64;
    let h = 216.0_f64;
    let mut svg = String::with_capacity(4096);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">"
    );

    let defaults = [
        (
            1,
            "Heimdall",
            "관측 · 온톨로지 수집",
            "Observation & Ontology",
            0i64,
        ),
        (
            2,
            "Forseti · Odin",
            "결정론 정책 평가 (T0/T1)",
            "Deterministic Policy (T0/T1)",
            0i64,
        ),
        (
            3,
            "Tyr · Var",
            "위험 게이트 · 담당자 승인",
            "Risk Gate & Human Approval",
            0i64,
        ),
        (
            4,
            "Vidar · Saga",
            "독립 검증 · 변경 불가 봉인",
            "Verification & WORM Audit",
            0i64,
        ),
    ];

    let card_w = 152.0_f64;
    let card_h = 104.0_f64;
    let gap = 22.0_f64;
    let start_x = 22.0_f64;
    let card_y = 32.0_f64;

    /* Bottom closed-loop audit feedback ribbon */
    let loop_lbl = if is_en {
        "Immutable event-bus audit loop (zero direct agent-to-agent mutation · approver/executor split)"
    } else {
        "변경 불가 이벤트 버스 감사 루프 (에이전트 간 직접 호출 금지 · 승인자/실행자 분리)"
    };
    let _ = write!(
        svg,
        "<path d=\"M 622 136 L 622 174 Q 622 184 612 184 L 108 184 Q 98 184 98 174 L 98 140\" \
        fill=\"none\" stroke=\"#1B3B6F\" stroke-width=\"2.2\" stroke-dasharray=\"5 4\" opacity=\"0.65\"/>\
        <polygon points=\"98,136 94,144 102,144\" fill=\"#1B3B6F\"/>\
        <rect x=\"156\" y=\"172\" width=\"408\" height=\"22\" rx=\"3\" fill=\"#F2F4F7\"/>\
        <text x=\"360\" y=\"186\" text-anchor=\"middle\" font-size=\"9.5\" font-weight=\"600\" fill=\"#1B3B6F\">{}</text>",
        xml_esc(loop_lbl)
    );

    for (i, (step, d_ag, d_ko, d_en, d_cnt)) in defaults.iter().enumerate() {
        let st = stages.get(i);
        let ag = st
            .and_then(|v| v.get("agent"))
            .and_then(Value::as_str)
            .unwrap_or(d_ag);
        let title = if is_en {
            st.and_then(|v| v.get("title_en"))
                .and_then(Value::as_str)
                .unwrap_or(d_en)
        } else {
            st.and_then(|v| v.get("title_ko"))
                .and_then(Value::as_str)
                .unwrap_or(d_ko)
        };
        let cnt = st
            .and_then(|v| v.get("count"))
            .and_then(Value::as_i64)
            .unwrap_or(*d_cnt);
        let x = start_x + (i as f64) * (card_w + gap);
        let is_accent = i == 1 || i == 3;
        let fill = if is_accent { "#1B3B6F" } else { "#FFFFFF" };
        let stroke = if is_accent { "#1B3B6F" } else { "#94A3B8" };
        let fg_main = if is_accent { "#FFFFFF" } else { "#0F172A" };
        let fg_sub = if is_accent { "#CBD5E1" } else { "#475569" };
        let unit = if is_en { "events" } else { "건" };

        if i < 3 {
            let ax1 = x + card_w;
            let ax2 = x + card_w + gap;
            let ay = card_y + card_h / 2.0;
            let _ = write!(
                svg,
                "<line x1=\"{ax1:.1}\" y1=\"{ay:.1}\" x2=\"{:.1}\" y2=\"{ay:.1}\" stroke=\"#2563EB\" stroke-width=\"4\"/>\
                <polygon points=\"{ax2:.1},{ay:.1} {:.1},{:.1} {:.1},{:.1}\" fill=\"#2563EB\"/>",
                ax2 - 6.0,
                ax2 - 7.0,
                ay - 5.0,
                ax2 - 7.0,
                ay + 5.0
            );
        }

        let _ = write!(
            svg,
            "<rect x=\"{x:.1}\" y=\"{card_y:.1}\" width=\"{card_w:.1}\" height=\"{card_h:.1}\" rx=\"4\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1\"/>\
            <circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"11\" fill=\"{}\" stroke=\"#1B3B6F\" stroke-width=\"1\"/>\
            <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"10.5\" font-weight=\"700\" fill=\"{}\">{step}</text>\
            <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.5\" font-weight=\"700\" fill=\"{fg_sub}\">{}</text>\
            <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10.5\" font-weight=\"700\" fill=\"{fg_main}\">{}</text>\
            <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"16\" font-weight=\"700\" fill=\"{fg_main}\">{} <tspan font-size=\"9.5\" font-weight=\"500\" fill=\"{fg_sub}\">{unit}</tspan></text>",
            x + 20.0,
            card_y + 20.0,
            if is_accent { "#FFFFFF" } else { "#1B3B6F" },
            x + 20.0,
            card_y + 24.0,
            if is_accent { "#1B3B6F" } else { "#FFFFFF" },
            x + 38.0,
            card_y + 23.0,
            xml_esc(ag),
            x + 12.0,
            card_y + 54.0,
            xml_esc(title),
            x + 12.0,
            card_y + 84.0,
            fmt_num(cnt)
        );
    }

    svg.push_str("</svg>");
    svg
}

/* ----- FIG 5: WEF AI Agents Fig. 5 — Isometric 4-Layer Architecture ----- */
pub fn svg_isometric_architecture(data: &Value, lang: PdfLang) -> String {
    let is_en = lang == PdfLang::En;
    let principles = data
        .pointer("/governance_assurance/fdai_principles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let w = 720.0_f64;
    let h = 256.0_f64;
    let mut svg = String::with_capacity(4096);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">"
    );

    let layers = [
        (
            "L1",
            "의도 · 온톨로지 계층",
            "Intent & Ontology Layer",
            principles
                .first()
                .and_then(|p| p.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("준수 (실측)"),
            "#3B82F6",
            0.42,
        ),
        (
            "L2",
            "결정론 T0/T1 정책 계층",
            "Deterministic T0/T1 Control Layer",
            principles
                .get(1)
                .and_then(|p| p.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("준수 (실측)"),
            "#2563EB",
            0.56,
        ),
        (
            "L3",
            "안전 자율성 · 7대 안전장치 · HIL",
            "Safe Autonomy · 7 Safeguards · HIL",
            principles
                .get(2)
                .and_then(|p| p.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("승인 경계 활성"),
            "#1D4ED8",
            0.70,
        ),
        (
            "L4",
            "독립 효과 검증 · WORM 감사 체인",
            "Effect Verification & WORM Audit",
            principles
                .get(3)
                .and_then(|p| p.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("검증 완료"),
            "#1B3B6F",
            0.86,
        ),
    ];

    let dcx = 520.0_f64;
    let rx = 152.0_f64;
    let ry = 46.0_f64;

    /* Draw bottom-to-top so upper translucent isometric planes overlap cleanly */
    for i in (0..4).rev() {
        let (code, ko, en, raw_st, fill, opacity) = layers[i];
        let cy = 62.0 + (i as f64) * 44.0;
        let _ = write!(
            svg,
            "<polygon points=\"{dcx},{:.1} {:.1},{cy:.1} {dcx},{:.1} {:.1},{cy:.1}\" \
            fill=\"{fill}\" fill-opacity=\"{opacity}\" stroke=\"#1B3B6F\" stroke-width=\"0.9\"/>",
            cy - ry,
            dcx + rx,
            cy + ry,
            dcx - rx
        );
        let title = if is_en { en } else { ko };
        let st_txt = en_safe_label(raw_st, "Measured", lang);
        let lx = 26.0_f64;
        let _ = write!(
            svg,
            "<line x1=\"278\" y1=\"{cy:.1}\" x2=\"{:.1}\" y2=\"{cy:.1}\" stroke=\"#94A3B8\" stroke-width=\"0.9\"/>\
            <circle cx=\"{:.1}\" cy=\"{cy:.1}\" r=\"10\" fill=\"#FFFFFF\" stroke=\"#1B3B6F\" stroke-width=\"1\"/>\
            <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"8.5\" font-weight=\"700\" fill=\"#1B3B6F\">{code}</text>\
            <text x=\"{lx}\" y=\"{:.1}\" font-size=\"11\" font-weight=\"700\" fill=\"#0F172A\">{}</text>\
            <text x=\"{lx}\" y=\"{:.1}\" font-size=\"9.5\" font-weight=\"600\" fill=\"#1B3B6F\">{}</text>",
            dcx - rx + 12.0,
            dcx - rx + 12.0,
            dcx - rx + 12.0,
            cy + 3.0,
            cy - 2.0,
            xml_esc(title),
            cy + 12.0,
            xml_esc(&st_txt)
        );
    }
    svg.push_str("</svg>");
    svg
}

/* ----- FIG 6: WEF AI Agents Fig. 7·9 — 7 Safeguards Progressive Matrix ----- */
pub fn svg_safeguards_framework(data: &Value, lang: PdfLang) -> String {
    let is_en = lang == PdfLang::En;
    let items = data
        .pointer("/editorial_analytics/safeguards_matrix")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let w = 720.0_f64;
    let h = 204.0_f64;
    let mut svg = String::with_capacity(4096);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">\
        <rect x=\"14\" y=\"12\" width=\"692\" height=\"180\" rx=\"5\" fill=\"none\" stroke=\"#1B3B6F\" stroke-width=\"1.8\"/>"
    );

    let hdr = if is_en {
        "FDAI Progressive Constitutional Safeguards (7 Mandatory Controls · Approver/Executor Split)"
    } else {
        "FDAI 헌법적 7대 안전장치 프레임워크 (필수 통제 · 승인자/실행자 분리)"
    };
    let _ = write!(
        svg,
        "<rect x=\"28\" y=\"24\" width=\"664\" height=\"30\" rx=\"3\" fill=\"#FFFFFF\" stroke=\"#CBD5E1\" stroke-width=\"0.9\"/>\
        <text x=\"360\" y=\"43\" text-anchor=\"middle\" font-size=\"10.5\" font-weight=\"700\" fill=\"#1B3B6F\">{}</text>",
        xml_esc(hdr)
    );

    let fallback = [
        ("SG-1", "중단 조건", "Stop Condition", true),
        ("SG-2", "검증된 롤백", "Tested Rollback", true),
        ("SG-3", "영향 반경 제한", "Blast-Radius Limit", true),
        ("SG-4", "사전 모의 실행", "Pre-Flight Dry-Run", true),
        ("SG-5", "논리 대상 잠금", "Logical Target Lock", true),
        ("SG-6", "안정 멱등 키", "Idempotency Key", true),
        ("SG-7", "2단계 감사 · 분리", "Two-Phase Audit", true),
    ];

    for i in 0..7 {
        let it = items.get(i);
        let id = it
            .and_then(|v| v.get("id"))
            .and_then(Value::as_str)
            .unwrap_or(fallback[i].0);
        let nm = if is_en {
            it.and_then(|v| v.get("name_en"))
                .and_then(Value::as_str)
                .unwrap_or(fallback[i].2)
        } else {
            it.and_then(|v| v.get("name_ko"))
                .and_then(Value::as_str)
                .unwrap_or(fallback[i].1)
        };
        let active = it
            .and_then(|v| v.get("active"))
            .and_then(Value::as_bool)
            .unwrap_or(fallback[i].3);
        let (row, col, cols_in_row) = if i < 4 { (0, i, 4) } else { (1, i - 4, 3) };
        let total_w = 664.0_f64;
        let gap = 10.0_f64;
        let cw = (total_w - gap * ((cols_in_row - 1) as f64)) / (cols_in_row as f64);
        let x = 28.0 + (col as f64) * (cw + gap);
        let y = 66.0 + (row as f64) * 58.0;
        let fill = if active { "#1B3B6F" } else { "#FFFFFF" };
        let stroke = if active { "#1B3B6F" } else { "#94A3B8" };
        let fg1 = if active { "#FFFFFF" } else { "#0F172A" };
        let fg2 = if active { "#CBD5E1" } else { "#64748B" };
        let st_lbl = match (active, is_en) {
            (true, true) => "ACTIVE · ENFORCED",
            (true, false) => "활성 · 강제 적용",
            (false, true) => "UNMEASURED",
            (false, false) => "미측정",
        };
        let _ = write!(
            svg,
            "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{cw:.1}\" height=\"48\" rx=\"3\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"0.9\"/>\
            <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"8.5\" font-weight=\"700\" fill=\"{fg2}\">{id} · {st_lbl}</text>\
            <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10.5\" font-weight=\"600\" fill=\"{fg1}\">{}</text>",
            x + 10.0,
            y + 17.0,
            x + 10.0,
            y + 35.0,
            xml_esc(nm)
        );
    }
    svg.push_str("</svg>");
    svg
}

/* ----- FIG 7: Operational Rules Domain Breakdown (with Honest Unmeasured Hatch) ----- */
pub fn svg_operational_rules_breakdown(data: &Value, lang: PdfLang) -> String {
    let is_en = lang == PdfLang::En;
    let domains = data
        .pointer("/operational_rules/by_domain")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let fallback = [
        (
            "security",
            "보안 · 접근 통제",
            "Security & Access",
            "#B45309",
        ),
        (
            "change_safety",
            "변경 안전 · 정책 준수",
            "Change Safety & Policy",
            "#0F766E",
        ),
        (
            "resilience",
            "복원력 · 가용성",
            "Resilience & Availability",
            "#1B3B6F",
        ),
        ("cost", "비용 거버넌스", "Cost Governance", "#6D28D9"),
    ];

    let w = 720.0_f64;
    let h = 210.0_f64;
    let left_x = 186.0_f64;
    let plot_w = 382.0_f64;
    let top_y = 22.0_f64;
    let row_step = 38.0_f64;

    let mut rows_data: Vec<(String, &'static str, i64, i64, i64, i64)> = Vec::with_capacity(4);
    for (dom, d_ko, d_en, col) in fallback {
        let found = domains
            .iter()
            .find(|d| d.get("domain").and_then(Value::as_str) == Some(dom));
        let lbl = if is_en {
            d_en.to_string()
        } else {
            d_ko.to_string()
        };
        let trig = found
            .and_then(|d| d.get("triggered_rules"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let evs = found
            .and_then(|d| d.get("events"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let hil = found
            .and_then(|d| d.get("hil_pending"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let fnd = found
            .and_then(|d| d.get("findings"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        rows_data.push((lbl, col, trig, evs, hil, fnd));
    }

    let max_activity = rows_data
        .iter()
        .map(|r| (r.3 + r.4 + r.5).max(r.2))
        .max()
        .unwrap_or(1)
        .max(1);
    let axis_max = if max_activity <= 10 {
        10
    } else if max_activity <= 50 {
        ((max_activity + 9) / 10) * 10
    } else {
        ((max_activity + 49) / 50) * 50
    };

    let mut svg = String::with_capacity(4096);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">\
        <defs><pattern id=\"hatch_rules\" width=\"8\" height=\"8\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\">\
        <line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"8\" stroke=\"#CBD5E1\" stroke-width=\"2\"/></pattern></defs>"
    );

    let plot_bot = top_y + 4.0 * row_step - 8.0;
    for step in 0..=4 {
        let frac = (step as f64) / 4.0;
        let gx = left_x + plot_w * frac;
        let tv = ((axis_max as f64) * frac).round() as i64;
        let _ = write!(
            svg,
            "<line x1=\"{gx:.1}\" y1=\"{:.1}\" x2=\"{gx:.1}\" y2=\"{plot_bot:.1}\" stroke=\"{}\" stroke-width=\"{}\"/>\
            <text x=\"{gx:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"9.2\" fill=\"#64748B\">{}</text>",
            top_y - 4.0,
            if step == 0 { "#64748B" } else { "#CBD5E1" },
            if step == 0 { "0.9" } else { "0.6" },
            plot_bot + 14.0,
            fmt_num(tv)
        );
    }

    for (i, (lbl, col, trig, evs, hil, fnd)) in rows_data.iter().enumerate() {
        let y = top_y + (i as f64) * row_step;
        let activity = (*evs + *hil + *fnd).max(*trig);
        let _ = write!(
            svg,
            "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-size=\"10.5\" font-weight=\"600\" fill=\"#0F172A\">{}</text>",
            left_x - 12.0,
            y + 15.0,
            xml_esc(lbl)
        );
        if activity <= 0 {
            let unm = if is_en {
                "Not yet evaluated"
            } else {
                "평가 이력 없음 (미평가)"
            };
            let _ = write!(
                svg,
                "<rect x=\"{left_x:.1}\" y=\"{:.1}\" width=\"{plot_w:.1}\" height=\"20\" fill=\"url(#hatch_rules)\" stroke=\"#CBD5E1\" stroke-width=\"0.8\"/>\
                <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"9.5\" font-weight=\"600\" fill=\"#64748B\">{unm}</text>",
                y + 2.0,
                left_x + plot_w / 2.0,
                y + 15.5
            );
        } else {
            let bw = ((activity as f64 / axis_max as f64) * plot_w)
                .max(26.0)
                .min(plot_w);
            let _ = write!(
                svg,
                "<rect x=\"{left_x:.1}\" y=\"{:.1}\" width=\"{bw:.1}\" height=\"20\" fill=\"{col}\"/>\
                <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-size=\"9.8\" font-weight=\"700\" fill=\"#FFFFFF\">{}</text>",
                y + 2.0,
                left_x + bw - 6.0,
                y + 15.5,
                fmt_num(activity)
            );
        }
        let right_meta = if activity <= 0 {
            if is_en {
                "0 active triggers".to_string()
            } else {
                "트리거 0건".to_string()
            }
        } else if is_en {
            format!(
                "{} rules · {} HIL · {} findings",
                fmt_num(*trig),
                fmt_num(*hil),
                fmt_num(*fnd)
            )
        } else {
            format!(
                "규칙 {}개 · 승인 {} · 탐지 {}",
                fmt_num(*trig),
                fmt_num(*hil),
                fmt_num(*fnd)
            )
        };
        let _ = write!(
            svg,
            "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.2\" font-weight=\"500\" fill=\"#475569\">{}</text>",
            left_x + plot_w + 12.0,
            y + 15.0,
            xml_esc(&right_meta)
        );
    }

    let note = if is_en {
        "Metric: Measured rule evaluations, findings, and HIL triggers in window (unevaluated domains are hatched, never substituted with 0%)"
    } else {
        "기준: 기간 내 실측 규칙 평가·탐지·승인 대기 합산 (평가 이력이 없는 영역은 0% 대신 빗금 해치로 분리 표기)"
    };
    let _ = write!(
        svg,
        "<text x=\"{left_x:.1}\" y=\"{:.1}\" font-size=\"8.8\" fill=\"#64748B\">{}</text></svg>",
        plot_bot + 34.0,
        xml_esc(note)
    );
    svg
}

/* ----- FIG 8: Dual Panel — T0/T1/T2 Trust Routing & Article 8 Risk Classes (A0-A4) ----- */
pub fn svg_trust_and_risk_classes(data: &Value, lang: PdfLang) -> String {
    let is_en = lang == PdfLang::En;
    let tr = data.pointer("/constitutional_assurance/trust_routing");
    let rc = data.pointer("/constitutional_assurance/risk_classes");

    let tr_measured = tr
        .and_then(|v| v.get("measured"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let t0 = tr
        .and_then(|v| v.get("t0_count"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let t1 = tr
        .and_then(|v| v.get("t1_count"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let t2 = tr
        .and_then(|v| v.get("t2_count"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let tr_tot = (t0 + t1 + t2).max(
        tr.and_then(|v| v.get("total_events"))
            .and_then(Value::as_i64)
            .unwrap_or(0),
    );
    let det_pct = tr
        .and_then(|v| v.get("deterministic_pct"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);

    let r_vals = [
        (
            "A0",
            if is_en {
                "Observe / Explain"
            } else {
                "관측 · 설명"
            },
            rc.and_then(|v| v.get("a0"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            "#1B3B6F",
        ),
        (
            "A1",
            if is_en {
                "Low-Risk Reversible"
            } else {
                "저위험 가역"
            },
            rc.and_then(|v| v.get("a1"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            "#0F766E",
        ),
        (
            "A2",
            if is_en {
                "Promoted Workflow"
            } else {
                "승격 워크플로"
            },
            rc.and_then(|v| v.get("a2"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            "#2563EB",
        ),
        (
            "A3-H",
            if is_en {
                "Human Approval Hold"
            } else {
                "고위험 승인 대기"
            },
            rc.and_then(|v| v.get("a3_h"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            "#B45309",
        ),
        (
            "A3-E",
            if is_en {
                "Standing Emergency"
            } else {
                "비상 사전 위임"
            },
            rc.and_then(|v| v.get("a3_e"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            "#6D28D9",
        ),
        (
            "A4",
            if is_en {
                "Prohibited / Denied"
            } else {
                "파괴적 · 상시 차단"
            },
            rc.and_then(|v| v.get("a4_denied"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            "#B91C1C",
        ),
    ];

    let w = 720.0_f64;
    let h = 216.0_f64;
    let mut svg = String::with_capacity(4096);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" font-family=\"Pretendard, Inter, sans-serif\">\
        <defs><pattern id=\"hatch_tr\" width=\"8\" height=\"8\" patternUnits=\"userSpaceOnUse\" patternTransform=\"rotate(45)\">\
        <line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"8\" stroke=\"#CBD5E1\" stroke-width=\"2\"/></pattern></defs>\
        <line x1=\"356\" y1=\"14\" x2=\"356\" y2=\"202\" stroke=\"#CBD5E1\" stroke-width=\"0.8\"/>"
    );

    /* Left panel: T0 / T1 / T2 Trust Routing */
    let l_title = if is_en {
        "A. Deterministic-First Trust Routing (T0 / T1 / T2)"
    } else {
        "A. 결정론 우선 신뢰 라우팅 (T0 / T1 / T2)"
    };
    let _ = write!(
        svg,
        "<text x=\"16\" y=\"24\" font-size=\"10.5\" font-weight=\"700\" fill=\"#0F172A\">{}</text>",
        xml_esc(l_title)
    );
    if !tr_measured || tr_tot <= 0 {
        let unm = if is_en {
            "Trust-tier telemetry not yet recorded (zero substitution forbidden)"
        } else {
            "계층별 라우팅 원천 미기록 (0 대체 금지)"
        };
        let _ = write!(
            svg,
            "<rect x=\"16\" y=\"48\" width=\"324\" height=\"42\" fill=\"url(#hatch_tr)\" stroke=\"#CBD5E1\" stroke-width=\"0.8\"/>\
            <text x=\"178\" y=\"73\" text-anchor=\"middle\" font-size=\"9.5\" font-weight=\"600\" fill=\"#64748B\">{}</text>",
            xml_esc(unm)
        );
    } else {
        let det_lbl = if is_en {
            format!("Deterministic Share (T0+T1): {det_pct:.1}%")
        } else {
            format!("결정론 처리 비중 (T0+T1): {det_pct:.1}%")
        };
        let _ = write!(
            svg,
            "<text x=\"16\" y=\"43\" font-size=\"9.5\" font-weight=\"700\" fill=\"#1B3B6F\">{}</text>",
            xml_esc(&det_lbl)
        );
        let tiers = [
            (
                "T0",
                if is_en {
                    "Deterministic OPA Rules"
                } else {
                    "T0 결정론 OPA 규칙"
                },
                t0,
                "#1B3B6F",
            ),
            (
                "T1",
                if is_en {
                    "Verified Pattern / Catalog"
                } else {
                    "T1 검증 패턴 · 카탈로그"
                },
                t1,
                "#0F766E",
            ),
            (
                "T2",
                if is_en {
                    "Bounded Residual Reasoning"
                } else {
                    "T2 잔여 모호성 추론"
                },
                t2,
                "#B45309",
            ),
        ];
        let bar_max_w = 228.0_f64;
        for (i, (code, tlbl, cnt, col)) in tiers.iter().enumerate() {
            let y = 64.0 + (i as f64) * 44.0;
            let pct = (*cnt as f64 / tr_tot as f64) * 100.0;
            let bw =
                ((*cnt as f64 / tr_tot as f64) * bar_max_w).max(if *cnt > 0 { 16.0 } else { 0.0 });
            let _ = write!(
                svg,
                "<text x=\"16\" y=\"{:.1}\" font-size=\"9.5\" font-weight=\"600\" fill=\"#334155\">{code} · {}</text>\
                <rect x=\"16\" y=\"{:.1}\" width=\"{bar_max_w:.1}\" height=\"15\" fill=\"#E2E8F0\"/>\
                <rect x=\"16\" y=\"{:.1}\" width=\"{bw:.1}\" height=\"15\" fill=\"{col}\"/>\
                <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.5\" font-weight=\"700\" fill=\"#0F172A\">{:.1}% ({})</text>",
                y,
                xml_esc(tlbl),
                y + 5.0,
                y + 5.0,
                16.0 + bar_max_w + 8.0,
                y + 16.0,
                pct,
                fmt_num(*cnt)
            );
        }
    }

    /* Right panel: Article 8 Risk-Bounded Autonomy (A0..A4) */
    let r_title = if is_en {
        "B. Article 8 Risk-Bounded Autonomy (A0–A4)"
    } else {
        "B. 헌법 제8조 위험 등급별 자율 권한 (A0–A4)"
    };
    let _ = write!(
        svg,
        "<text x=\"372\" y=\"24\" font-size=\"10.5\" font-weight=\"700\" fill=\"#0F172A\">{}</text>",
        xml_esc(r_title)
    );
    let r_max = r_vals.iter().map(|r| r.2).max().unwrap_or(1).max(1);
    let r_plot_x = 496.0_f64;
    let r_plot_w = 166.0_f64;
    for (i, (code, rlbl, cnt, col)) in r_vals.iter().enumerate() {
        let y = 46.0 + (i as f64) * 26.5;
        let bw = if *cnt > 0 {
            ((*cnt as f64 / r_max as f64) * r_plot_w)
                .max(10.0)
                .min(r_plot_w)
        } else {
            0.0
        };
        let _ = write!(
            svg,
            "<text x=\"372\" y=\"{:.1}\" font-size=\"9.2\" font-weight=\"700\" fill=\"{col}\">{code}</text>\
            <text x=\"402\" y=\"{:.1}\" font-size=\"9\" fill=\"#475569\">{}</text>\
            <rect x=\"{r_plot_x:.1}\" y=\"{:.1}\" width=\"{r_plot_w:.1}\" height=\"13\" fill=\"#E2E8F0\"/>\
            <rect x=\"{r_plot_x:.1}\" y=\"{:.1}\" width=\"{bw:.1}\" height=\"13\" fill=\"{col}\"/>\
            <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.2\" font-weight=\"700\" fill=\"#0F172A\">{}</text>",
            y + 10.0,
            y + 10.0,
            xml_esc(rlbl),
            y,
            y,
            r_plot_x + r_plot_w + 8.0,
            y + 10.0,
            fmt_num(*cnt)
        );
    }

    svg.push_str("</svg>");
    svg
}
