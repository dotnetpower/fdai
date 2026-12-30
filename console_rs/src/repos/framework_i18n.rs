// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic Korean localization catalog for Azure governance frameworks
//! (WAF 59, MCSB 86, CAF 15, WARA reliability rules) and security analysis components.
//!
//! Original English fields remain preserved alongside `*_ko` fields so the console UI
//! can honor both Korean (`ko`) and English (`en`) user language preferences.

use std::collections::HashMap;
use std::sync::OnceLock;

static FRAMEWORK_TITLES_KO: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();

fn framework_title_table() -> &'static HashMap<&'static str, &'static str> {
    FRAMEWORK_TITLES_KO.get_or_init(|| {
        let pairs: &[(&'static str, &'static str)] = &[
            ("azure-waf:co:01", "재무 책임을 공유하는 문화 조성"),
            ("azure-waf:co:02", "비용 모델 작성과 유지"),
            ("azure-waf:co:03", "비용 데이터 수집과 검토"),
            ("azure-waf:co:04", "비용 한도와 경고 설정"),
            ("azure-waf:co:05", "적합한 공급자 요금 선택"),
            ("azure-waf:co:06", "사용 패턴과 청구 단위 정렬"),
            ("azure-waf:co:07", "구성 요소별 비용 최적화"),
            ("azure-waf:co:08", "환경별 비용 최적화"),
            ("azure-waf:co:09", "사용자 흐름별 비용 최적화"),
            ("azure-waf:co:10", "데이터 비용 최적화"),
            ("azure-waf:co:11", "코드 실행 비용 최적화"),
            ("azure-waf:co:12", "확장 비용 최적화"),
            ("azure-waf:co:13", "운영 인력의 시간 최적화"),
            ("azure-waf:co:14", "리소스와 책임의 적절한 통합"),
            ("azure-waf:oe:01", "표준 개발 및 운영 관행 정의"),
            ("azure-waf:oe:02", "일상 및 비상 운영의 표준화"),
            ("azure-waf:oe:03", "소프트웨어 수명 주기 관행 정립"),
            ("azure-waf:oe:04", "개발 도구와 품질 절차 표준화"),
            ("azure-waf:oe:05", "코드형 인프라 접근 방식 표준화"),
            ("azure-waf:oe:06", "예측 가능한 공급 체인 구축"),
            ("azure-waf:oe:07", "워크로드 모니터링 체계 설계"),
            ("azure-waf:oe:08", "체계적인 인시던트 관리 정립"),
            ("azure-waf:oe:09", "사업 목표에 맞춘 테스트"),
            ("azure-waf:oe:10", "안정적이고 안전한 자동화 설계"),
            ("azure-waf:oe:11", "안전한 배포 관행 정의"),
            ("azure-waf:pe:01", "흐름별 수치형 성능 목표 정의"),
            ("azure-waf:pe:02", "수요 변화에 앞선 용량 계획"),
            ("azure-waf:pe:03", "성능 목표에 맞는 서비스와 계층 선택"),
            ("azure-waf:pe:04", "일관된 성능 측정 확립"),
            ("azure-waf:pe:05", "확장과 분할 최적화"),
            ("azure-waf:pe:06", "운영 환경에 가까운 성능 테스트"),
            ("azure-waf:pe:07", "코드와 인프라 성능 최적화"),
            ("azure-waf:pe:08", "데이터 사용과 저장소 성능 최적화"),
            ("azure-waf:pe:09", "핵심 흐름의 성능 우선 관리"),
            ("azure-waf:pe:10", "운영 작업의 성능 영향 최소화"),
            ("azure-waf:pe:11", "실시간 성능 문제 대응"),
            ("azure-waf:pe:12", "지속적인 성능 저하 개선"),
            ("azure-waf:re:01", "단순하고 효율적인 워크로드 설계"),
            ("azure-waf:re:02", "사용자 및 시스템 흐름 식별과 등급화"),
            ("azure-waf:re:03", "장애 유형 분석"),
            ("azure-waf:re:04", "안정성과 복구 목표 정의"),
            ("azure-waf:re:05", "핵심 흐름에 중복성 추가"),
            ("azure-waf:re:06", "적시에 안정적으로 확장"),
            ("azure-waf:re:07", "자체 보호와 자체 복구 구현"),
            ("azure-waf:re:08", "복원력과 가용성 시나리오 테스트"),
            ("azure-waf:re:09", "검증된 재해 복구 계획"),
            ("azure-waf:re:10", "시스템 상태의 지속 측정"),
            ("azure-waf:se:01", "보안 기준선 수립과 지속 개선"),
            ("azure-waf:se:02", "보안 개발 수명 주기 적용"),
            ("azure-waf:se:03", "데이터와 시스템 분류"),
            ("azure-waf:se:04", "의도적인 분할과 경계 설계"),
            (
                "azure-waf:se:05",
                "엄격하고 조건부이며 감사 가능한 접근 관리",
            ),
            ("azure-waf:se:06", "네트워크 트래픽 격리와 필터링"),
            ("azure-waf:se:07", "현대적인 방식으로 데이터 암호화"),
            ("azure-waf:se:08", "워크로드 리소스 강화"),
            ("azure-waf:se:09", "애플리케이션 비밀 보호와 교체"),
            ("azure-waf:se:10", "종합적인 위협 모니터링"),
            ("azure-waf:se:11", "포괄적인 보안 테스트"),
            ("azure-waf:se:12", "보안 인시던트 대응 정의와 테스트"),
            ("azure-mcsb:am-1", "자산 목록과 위험 추적"),
            ("azure-mcsb:am-2", "승인된 서비스만 사용"),
            ("azure-mcsb:am-3", "자산 수명 주기 보안"),
            ("azure-mcsb:am-4", "자산 관리 접근 제한"),
            (
                "azure-mcsb:am-5",
                "가상 머신에서 승인된 애플리케이션만 사용",
            ),
            ("azure-mcsb:br-1", "정기 자동 백업 보장"),
            ("azure-mcsb:br-2", "백업 및 복구 데이터 보호"),
            ("azure-mcsb:br-3", "백업 모니터링"),
            ("azure-mcsb:br-4", "정기 백업 복원 시험"),
            ("azure-mcsb:dp-1", "민감한 데이터 탐색과 분류 및 표시"),
            ("azure-mcsb:dp-2", "민감한 데이터 대상 위협 모니터링"),
            ("azure-mcsb:dp-3", "전송 중 민감한 데이터 암호화"),
            ("azure-mcsb:dp-4", "기본 저장 암호화 활성화"),
            ("azure-mcsb:dp-5", "필요한 경우 고객 관리 키 사용"),
            ("azure-mcsb:dp-6", "안전한 키 관리 절차"),
            ("azure-mcsb:dp-7", "안전한 인증서 관리 절차"),
            ("azure-mcsb:dp-8", "키와 인증서 저장소 보안"),
            ("azure-mcsb:ds-1", "위협 모델링 수행"),
            ("azure-mcsb:ds-2", "소프트웨어 공급 체인 보안"),
            ("azure-mcsb:ds-3", "DevOps 인프라 보안"),
            ("azure-mcsb:ds-4", "파이프라인에 정적 보안 분석 통합"),
            ("azure-mcsb:ds-5", "파이프라인에 동적 보안 분석 통합"),
            ("azure-mcsb:ds-6", "DevOps 수명 주기 전반의 보안 적용"),
            ("azure-mcsb:ds-7", "DevOps 로그와 모니터링 활성화"),
            ("azure-mcsb:es-1", "엔드포인트 탐지 및 대응 사용"),
            ("azure-mcsb:es-2", "최신 맬웨어 방지 사용"),
            ("azure-mcsb:es-3", "맬웨어 방지 소프트웨어와 서명 갱신"),
            ("azure-mcsb:gs-1", "보안 역할과 책임 정렬"),
            ("azure-mcsb:gs-10", "DevOps 보안 전략 수립"),
            ("azure-mcsb:gs-11", "다중 클라우드 보안 전략 수립"),
            ("azure-mcsb:gs-2", "분할과 직무 분리 전략 수립"),
            ("azure-mcsb:gs-3", "데이터 보호 전략 수립"),
            ("azure-mcsb:gs-4", "네트워크 보안 전략 수립"),
            ("azure-mcsb:gs-5", "보안 태세 관리 전략 수립"),
            ("azure-mcsb:gs-6", "신원과 권한 접근 전략 수립"),
            ("azure-mcsb:gs-7", "로그와 위협 감지 및 대응 전략 수립"),
            ("azure-mcsb:gs-8", "백업과 복구 전략 수립"),
            ("azure-mcsb:gs-9", "엔드포인트 보안 전략 수립"),
            ("azure-mcsb:im-1", "중앙 신원 및 인증 체계 사용"),
            ("azure-mcsb:im-2", "신원 및 인증 체계 보호"),
            ("azure-mcsb:im-3", "애플리케이션 신원의 안전한 자동 관리"),
            ("azure-mcsb:im-4", "서버와 서비스 인증"),
            ("azure-mcsb:im-5", "애플리케이션 접근에 SSO 사용"),
            ("azure-mcsb:im-6", "강력한 인증 통제 사용"),
            ("azure-mcsb:im-7", "조건에 따른 리소스 접근 제한"),
            ("azure-mcsb:im-8", "자격 증명과 비밀 노출 제한"),
            ("azure-mcsb:im-9", "기존 애플리케이션 사용자 접근 보호"),
            ("azure-mcsb:ir-1", "인시던트 대응 계획과 절차 준비"),
            ("azure-mcsb:ir-2", "인시던트 연락처 준비"),
            ("azure-mcsb:ir-3", "양질의 경고로 인시던트 생성"),
            ("azure-mcsb:ir-4", "인시던트 조사"),
            ("azure-mcsb:ir-5", "인시던트 우선순위 결정"),
            ("azure-mcsb:ir-6", "인시던트 처리 자동화"),
            ("azure-mcsb:ir-7", "사후 학습과 증거 보존"),
            ("azure-mcsb:lt-1", "위협 감지 기능 활성화"),
            ("azure-mcsb:lt-2", "신원 및 접근 위협 감지 활성화"),
            ("azure-mcsb:lt-3", "보안 조사를 위한 로그 활성화"),
            ("azure-mcsb:lt-4", "보안 조사를 위한 네트워크 로그 활성화"),
            ("azure-mcsb:lt-5", "보안 로그 관리와 분석 중앙화"),
            ("azure-mcsb:lt-6", "로그 저장 보존 기간 구성"),
            ("azure-mcsb:lt-7", "승인된 시간 동기화 원천 사용"),
            ("azure-mcsb:ns-1", "네트워크 분할 경계 수립"),
            ("azure-mcsb:ns-10", "DNS 보안 보장"),
            ("azure-mcsb:ns-2", "클라우드 기본 서비스의 네트워크 통제"),
            ("azure-mcsb:ns-3", "네트워크 경계에 방화벽 배치"),
            ("azure-mcsb:ns-4", "침입 탐지 및 방지 배치"),
            ("azure-mcsb:ns-5", "DDoS 보호 배치"),
            ("azure-mcsb:ns-6", "웹 애플리케이션 방화벽 배치"),
            ("azure-mcsb:ns-7", "네트워크 보안 구성 단순화"),
            (
                "azure-mcsb:ns-8",
                "안전하지 않은 서비스와 프로토콜 비활성화",
            ),
            (
                "azure-mcsb:ns-9",
                "온프레미스 또는 클라우드 네트워크의 비공개 연결",
            ),
            ("azure-mcsb:pa-1", "고권한 관리자 분리와 제한"),
            ("azure-mcsb:pa-2", "상시 사용자 권한 방지"),
            ("azure-mcsb:pa-3", "신원과 권한 수명 주기 관리"),
            ("azure-mcsb:pa-4", "사용자 접근의 정기 검토와 조정"),
            ("azure-mcsb:pa-5", "비상 접근 준비"),
            (
                "azure-mcsb:pa-6",
                "관리 작업용 보안 워크스테이션과 경로 사용",
            ),
            ("azure-mcsb:pa-7", "필요한 최소 관리 권한 적용"),
            ("azure-mcsb:pa-8", "클라우드 공급자 지원 접근 절차 결정"),
            ("azure-mcsb:pv-1", "안전한 구성 기준 수립"),
            ("azure-mcsb:pv-2", "안전한 구성 감사와 강제 적용"),
            ("azure-mcsb:pv-3", "컴퓨팅 리소스의 안전 구성 수립"),
            ("azure-mcsb:pv-4", "컴퓨팅 안전 구성 감사와 강제 적용"),
            ("azure-mcsb:pv-5", "취약점 평가 수행"),
            ("azure-mcsb:pv-6", "취약점의 신속하고 자동화된 수정"),
            ("azure-mcsb:pv-7", "정기적인 레드팀 활동 수행"),
            ("azure-caf:adopt", "클라우드 도입 실행"),
            ("azure-caf:govern", "클라우드 거버넌스 운영"),
            (
                "azure-caf:landing-zone.billing-tenant",
                "랜딩 존 청구 및 테넌트 설계",
            ),
            ("azure-caf:landing-zone.governance", "랜딩 존 거버넌스 설계"),
            (
                "azure-caf:landing-zone.identity-access",
                "랜딩 존 신원 및 접근 설계",
            ),
            ("azure-caf:landing-zone.management", "랜딩 존 관리 설계"),
            (
                "azure-caf:landing-zone.network-connectivity",
                "랜딩 존 네트워크와 연결 설계",
            ),
            (
                "azure-caf:landing-zone.platform-automation-devops",
                "랜딩 존 플랫폼 자동화와 DevOps 설계",
            ),
            (
                "azure-caf:landing-zone.resource-organization",
                "랜딩 존 리소스 구성",
            ),
            ("azure-caf:landing-zone.security", "랜딩 존 보안 설계"),
            ("azure-caf:manage", "클라우드 운영 관리"),
            ("azure-caf:plan", "클라우드 도입 계획"),
            ("azure-caf:ready", "클라우드 환경 준비"),
            ("azure-caf:secure", "클라우드 보안 운영 체계"),
            ("azure-caf:strategy", "클라우드 도입 전략"),
        ];
        pairs.iter().copied().collect()
    })
}

fn canonical_framework_prefix(framework: &str) -> &'static str {
    match framework.trim().to_ascii_lowercase().as_str() {
        "waf" | "fw-waf" | "azure-waf" | "best-practice" | "best_practice" => "azure-waf",
        "mcsb" | "fw-mcsb" | "azure-mcsb" => "azure-mcsb",
        "caf" | "fw-caf" | "azure-caf" => "azure-caf",
        "wara" | "fw-wara" | "azure-wara" => "azure-wara",
        _ => "other",
    }
}

fn contains_hangul(text: &str) -> bool {
    text.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
}

/// Returns the Korean localized title for a WAF/MCSB/CAF/WARA framework control.
/// Falls back to deterministic Korean phrase translation for WARA or unseen items
/// without ever returning an unlocalized raw English string when Korean is requested.
pub fn framework_control_title_ko(framework: &str, control_id: &str, title_en: &str) -> String {
    let trimmed = title_en.trim();
    if contains_hangul(trimmed) {
        return trimmed.to_string();
    }
    let prefix = canonical_framework_prefix(framework);
    let cid = control_id.trim().to_ascii_lowercase();
    if prefix != "other" && !cid.is_empty() {
        let lookup_key = format!("{prefix}:{cid}");
        if let Some(&ko) = framework_title_table().get(lookup_key.as_str()) {
            return ko.to_string();
        }
    }
    if prefix == "azure-wara" {
        return humanize_wara_title_ko(trimmed);
    }
    if trimmed.is_empty() {
        return format!("{control_id} 통제 기준");
    }
    humanize_wara_title_ko(trimmed)
}

/// Returns the Korean localized rationale/guidance for a framework control.
pub fn framework_control_rationale_ko(
    framework: &str,
    control_id: &str,
    title_ko: &str,
    area_ko: &str,
    rationale_en: &str,
) -> String {
    let trimmed = rationale_en.trim();
    if contains_hangul(trimmed) {
        return trimmed.to_string();
    }
    let prefix = canonical_framework_prefix(framework);
    let cid = control_id.trim().to_ascii_lowercase();

    if prefix == "azure-caf" {
        if let Some(ko) = match cid.as_str() {
            "adopt" => Some("거버넌스가 적용된 전달 절차를 통해 워크로드를 마이그레이션, 현대화 및 구축합니다."),
            "govern" => Some("위험을 평가하고 가드레일을 문서화하며 정책을 적용하고 규정 준수를 지속적으로 모니터링합니다."),
            "landing-zone.billing-tenant" => Some("청구 구조와 Microsoft Entra 테넌트 기반을 체계적으로 설계합니다."),
            "landing-zone.governance" => Some("정책 감사 및 자동 적용(Enforcement)을 표준화합니다."),
            "landing-zone.identity-access" => Some("ID와 접근 제어를 최우선 보안 경계로 설정합니다."),
            "landing-zone.management" => Some("가시성, 운영 규정 준수, 데이터 보호 및 복구 기준을 제공합니다."),
            "landing-zone.network-connectivity" => Some("네트워크 토폴로지, 연결 경로 및 경계 보안 정책을 정의합니다."),
            "landing-zone.platform-automation-devops" => Some("거버넌스가 적용된 자동화 도구와 IaC 템플릿으로 플랫폼 배포를 표준화합니다."),
            "landing-zone.resource-organization" => Some("관리 그룹, 구독 및 리소스 계층 구조를 일관되게 설계합니다."),
            "landing-zone.security" => Some("클라우드 환경을 보호하는 보안 통제와 운영 절차를 구현합니다."),
            "manage" => Some("준비(Ready), 관리(Administer), 모니터링(Monitor), 보호(Protect) 책임 체계로 운영합니다."),
            "plan" => Some("조직 역량, 기술 준비, 백로그, 운영 모델 및 단계적 도입 순서를 수립합니다."),
            "ready" => Some("Azure 랜딩 존과 공용 플랫폼 기반 환경을 구축합니다."),
            "secure" => Some("전 단계에 걸쳐 제로 트러스트, 인시던트 대응 준비, CIA 보호 장치 및 보안 태세 유지를 적용합니다."),
            "strategy" => Some("클라우드 도입 동기, 측정 가능한 성과, 책임자 및 전략적 트레이드오프를 정의합니다."),
            _ => None,
        } {
            return ko.to_string();
        }
    }

    if prefix == "azure-waf" {
        if trimmed.is_empty()
            || trimmed
                .to_ascii_lowercase()
                .starts_with("current evidence is required to assess")
        {
            return format!(
                "{area_ko} 영역의 「{title_ko}」({control_id}) 기준 충족 여부를 평가하기 위한 최신 운영 근거와 구성 증적이 필요합니다."
            );
        }
    }

    if trimmed.is_empty() {
        return format!(
            "{area_ko} 영역의 「{title_ko}」({control_id}) 통제 기준에 대한 실측 평가 항목입니다."
        );
    }

    // Concise Korean guidance for WARA and other English rationales while preserving raw English in `rationale`
    format!(
        "{area_ko} 권장 사항 「{title_ko}」 준수 여부를 점검하고 가용성·복원력 기준에 맞게 구성 상태를 검증하세요."
    )
}

/// Deterministic Korean localization for Azure WARA reliability recommendation titles.
pub fn humanize_wara_title_ko(title_en: &str) -> String {
    let raw = title_en.trim().trim_end_matches('.');
    if raw.is_empty() {
        return "신뢰성 구성 권장 사항".to_string();
    }
    if contains_hangul(raw) {
        return raw.to_string();
    }
    let lower = raw.to_ascii_lowercase();

    // Pattern: "<X> should be configured for <Y>" / "<X> should be enabled for <Y>"
    if let Some(pos) = lower.find(" should be configured for ") {
        let subj = localize_wara_terms(&raw[..pos]);
        let tgt = localize_wara_terms(&raw[pos + " should be configured for ".len()..]);
        return format!("{tgt}에 {subj} 구성 권장 사항");
    }
    if let Some(pos) = lower.find(" should be enabled for ") {
        let subj = localize_wara_terms(&raw[..pos]);
        let tgt = localize_wara_terms(&raw[pos + " should be enabled for ".len()..]);
        return format!("{tgt}에 {subj} 활성화 권장 사항");
    }
    if let Some(pos) = lower.find(" should be used for ") {
        let subj = localize_wara_terms(&raw[..pos]);
        let tgt = localize_wara_terms(&raw[pos + " should be used for ".len()..]);
        return format!("{tgt}에 {subj} 사용 권장 사항");
    }
    if lower.contains(" is not latest or is not lts") {
        let subj = localize_wara_terms(raw.split(" is not ").next().unwrap_or(raw));
        return format!("{subj} 최신 또는 LTS 버전 유지 권장 사항");
    }

    // Prefix imperative verb patterns (ordered longest-first)
    let verb_rules: &[(&str, &str)] = &[
        ("do not store ", "저장 금지: "),
        ("do not use ", "사용 금지: "),
        ("do not ", "하지 말 것: "),
        ("avoid ", "지양 권장 사항: "),
        ("ensure to create ", "생성 확인: "),
        ("ensure to ", "필수 확인: "),
        ("ensure that ", "필수 보장: "),
        ("ensure ", "보장: "),
        ("enable ", "활성화: "),
        ("disable ", "비활성화: "),
        ("configure ", "구성: "),
        ("create a ", "생성: "),
        ("create ", "생성: "),
        ("define ", "정의: "),
        ("monitor ", "모니터링: "),
        ("implement a ", "구현: "),
        ("implement ", "구현: "),
        ("deploy a ", "배포: "),
        ("deploy ", "배포: "),
        ("update ", "업데이트: "),
        ("upgrade ", "업그레이드: "),
        ("migrate from ", "마이그레이션: "),
        ("migrate ", "마이그레이션: "),
        ("verify ", "검증: "),
        ("store ", "안전 보관: "),
        ("leverage ", "활용: "),
        ("use ", "적용: "),
        ("automate ", "자동화: "),
        ("plan for ", "사전 계획: "),
        ("plan ", "계획 수립: "),
        ("recover from ", "복구 대비: "),
        ("review ", "검토: "),
        ("restrict ", "접근 제한: "),
        ("protect ", "보호: "),
        ("remove ", "제거: "),
        ("set ", "설정: "),
        ("limit ", "제한: "),
        ("test ", "테스트: "),
        ("validate ", "유효성 검증: "),
        ("consider ", "도입 검토: "),
        ("scale ", "확장 구성: "),
        ("separate ", "분리 구성: "),
        ("isolate ", "격리 구성: "),
        ("back up ", "백업 구성: "),
        ("backup ", "백업 구성: "),
    ];

    for (prefix, ko_action) in verb_rules {
        if lower.starts_with(prefix) {
            let rest = raw[prefix.len()..].trim();
            let rest_ko = localize_wara_terms(rest);
            return format!("{rest_ko} {ko_action}")
                .trim_end_matches(": ")
                .to_string();
        }
    }

    let translated = localize_wara_terms(raw);
    if contains_hangul(&translated) {
        translated
    } else {
        format!("{translated} 신뢰성 권장 사항")
    }
}

fn localize_wara_terms(text: &str) -> String {
    let mut s = text.trim().to_string();
    let replacements: &[(&str, &str)] = &[
        ("availability zones", "가용성 영역(AZ)"),
        ("Availability Zones", "가용성 영역(AZ)"),
        ("availability zone", "가용성 영역(AZ)"),
        ("Availability Zone", "가용성 영역(AZ)"),
        ("Private endpoint", "프라이빗 엔드포인트"),
        ("private endpoint", "프라이빗 엔드포인트"),
        ("Private Endpoint", "프라이빗 엔드포인트"),
        ("storage account file shares", "스토리지 계정 파일 공유"),
        ("storage account", "스토리지 계정"),
        ("Storage Account", "스토리지 계정"),
        ("Virtual Network Flow Logs", "가상 네트워크(VNet) 흐름 로그"),
        ("virtual network", "가상 네트워크(VNet)"),
        ("Virtual Network", "가상 네트워크(VNet)"),
        ("Managed Disks", "관리 디스크"),
        ("managed disks", "관리 디스크"),
        ("Soft Delete", "일시 삭제(Soft Delete)"),
        ("soft delete", "일시 삭제(Soft Delete)"),
        ("Cross Region Restore", "지역 간 복원(CRR)"),
        ("Recovery Services Vault", "복구 서비스 자격 증명 모음"),
        ("Backup", "백업"),
        ("backup", "백업"),
        ("Failover Guidelines", "장애 조치 가이드라인"),
        ("failover group", "장애 조치 그룹"),
        ("multi-region", "다중 리전"),
        ("secondary Azure region", "보조 Azure 리전"),
        ("secondary region", "보조 리전"),
        ("primary and secondary", "주·보조"),
        ("user nodepool count", "사용자 노드 풀 수"),
        ("nodepool", "노드 풀"),
        ("validation host pool", "검증용 호스트 풀"),
        ("host pool", "호스트 풀"),
        ("Memory Utilization", "메모리 사용률"),
        ("memory utilization", "메모리 사용률"),
        ("anonymous pull access", "익명 이미지 풀(Pull) 접근"),
        ("connection strings", "연결 문자열"),
        ("instrumentation keys", "계측 키"),
        ("connection draining", "연결 드레이닝"),
        ("backend maintenance", "백엔드 유지 관리"),
        ("app settings", "앱 설정"),
        ("Web Site Slots", "웹 앱 배포 슬롯"),
        ("Web Sites", "웹 앱"),
        ("Function App", "함수 앱"),
        (
            "service health and resource health",
            "서비스 상태 및 리소스 상태",
        ),
        ("service health", "서비스 상태"),
        ("resource health", "리소스 상태"),
        ("scaling up or down", "수직 확장/축소"),
        ("synchronous data replication", "동기 데이터 복제"),
        ("rolling manner", "롤링 방식"),
        ("physical links", "물리적 회선"),
        ("network edge devices", "네트워크 엣지 장치"),
        ("over-subscribed", "과다 구독(초과 할당)"),
        ("production data", "운영 데이터"),
        ("Production Data", "운영 데이터"),
        ("alternate VM SKUs", "대체 VM SKU"),
        ("DR infrastructure", "재해 복구(DR) 인프라"),
        ("DR resources", "재해 복구(DR) 리소스"),
        ("BCDR Plan", "업무 연속성·재해 복구(BCDR) 계획"),
        ("customer managed policy", "고객 관리 정책"),
        ("workbook", "통합 문서"),
        ("query failures", "쿼리 실패"),
        ("high and predictable throughput", "높고 예측 가능한 처리량"),
        ("provisioned throughput", "프로비저닝된 처리량"),
        ("cluster size", "클러스터 크기"),
        ("Standard or Premium", "Standard 또는 Premium 계층"),
        ("tier to", "계층을"),
        (
            " to ensure sufficient resources for workloads",
            " (워크로드 리소스 충분성 확보)",
        ),
        (" to protect your data", " (데이터 보호)"),
        (
            " to manage overflow effectively",
            " (트래픽 초과 효과적 대응)",
        ),
        (" for your ", ": 대상: "),
        (" for ", " 대상 "),
        (" in ", " 내 "),
        (" across ", " 전역 "),
        (" between ", " 간 "),
        (" with ", " 기반 "),
        (" by using ", " 활용 "),
        (" to ", " → "),
    ];
    for (en, ko) in replacements {
        if s.contains(en) {
            s = s.replace(en, ko);
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Returns the Korean localized purpose string for security static/dynamic analysis components.
pub fn humanize_analysis_component_purpose_ko(name: &str, purpose_en: &str) -> String {
    let trimmed = purpose_en.trim();
    if contains_hangul(trimmed) {
        return trimmed.to_string();
    }
    match name.trim().to_ascii_lowercase().as_str() {
        "python-stdlib-ast" => "Python 구문 트리(AST) 및 심볼 정적 분석 프런트엔드".to_string(),
        "tree-sitter" => "경계 제한 기반 Java 소스 코드 구문 파싱 엔진".to_string(),
        "tree-sitter-java" => "상수·데이터 흐름 분석용 Java 문법 파서".to_string(),
        "typescript" => "TypeScript 컴파일러 타입·심볼 정적 분석 프런트엔드".to_string(),
        "openjdk-javac" => "Java 컴파일러 타입 추론 및 심볼 해석 엔진".to_string(),
        "roslyn" => "C# 구문, 시맨틱 심볼, 타입 및 그래프 흐름 분석 프런트엔드".to_string(),
        "joern" => "아키텍처 연구 및 격리 비교 검증 전용 분석기".to_string(),
        "codeql-cli" => "공정 비교 설계 전용(기본 인벤토리 번들 미포함)".to_string(),
        _ => {
            if trimmed.is_empty() {
                "보안 정적 분석 지원 컴포넌트".to_string()
            } else {
                format!("{trimmed} (분석 컴포넌트)")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waf_mcsb_caf_titles_resolve_to_korean_from_catalog() {
        let waf = framework_control_title_ko(
            "waf",
            "CO:01",
            "Create a culture of financial responsibility",
        );
        assert_eq!(waf, "재무 책임을 공유하는 문화 조성");

        let mcsb =
            framework_control_title_ko("mcsb", "AM-1", "Track asset inventory and their risks");
        assert_eq!(mcsb, "자산 목록과 위험 추적");

        let caf = framework_control_title_ko(
            "caf",
            "landing-zone.billing-tenant",
            "Landing zone: billing and tenant",
        );
        assert!(contains_hangul(&caf), "CAF title must be Korean: {caf}");

        let wara = framework_control_title_ko(
            "wara",
            "00c3d2b0-ea6e-4c4b-89be-b78a35caeb51",
            "Private endpoint should be configured for Key Vault",
        );
        assert!(contains_hangul(&wara), "WARA title must be Korean: {wara}");
        assert!(wara.contains("프라이빗 엔드포인트"));
    }

    #[test]
    fn framework_rationales_and_analysis_components_localize_to_korean() {
        let waf_rat = framework_control_rationale_ko(
            "waf",
            "CO:01",
            "재무 책임을 공유하는 문화 조성",
            "비용 최적화 (Cost Optimization)",
            "Current evidence is required to assess create a culture of financial responsibility.",
        );
        assert!(contains_hangul(&waf_rat));
        assert!(!waf_rat.contains("Current evidence is required"));

        let caf_rat = framework_control_rationale_ko(
            "caf",
            "adopt",
            "클라우드 도입 실행",
            "클라우드 도입 방법론",
            "Migrate, modernize, and build workloads through governed delivery.",
        );
        assert!(contains_hangul(&caf_rat));

        let comp = humanize_analysis_component_purpose_ko(
            "python-stdlib-ast",
            "Python syntax and symbol frontend",
        );
        assert!(contains_hangul(&comp));
    }
}
