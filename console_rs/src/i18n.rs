// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Shared backend internationalization (i18n) helpers for FDAI Console v1.
//!
//! English (`Locale::En`) is the canonical source and mandatory fallback.
//! Korean (`Locale::Ko`) overlays are resolved explicitly from user preference,
//! query parameter, or `Accept-Language` header.

use axum::http::HeaderMap;

/// Supported operator display locales for Console v1 API responses and exports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Locale {
    En,
    Ko,
}

impl Locale {
    /// Canonical BCP-47 short tag (`"en"` or `"ko"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ko => "ko",
        }
    }

    pub const fn is_en(self) -> bool {
        matches!(self, Self::En)
    }

    pub const fn is_ko(self) -> bool {
        matches!(self, Self::Ko)
    }
}

/// Pair of canonical English and Korean localized text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalizedText {
    pub en: &'static str,
    pub ko: &'static str,
}

impl LocalizedText {
    pub const fn new(en: &'static str, ko: &'static str) -> Self {
        Self { en, ko }
    }

    /// Selects the localized string for `locale`, falling back to English if empty.
    pub const fn resolve(self, locale: Locale) -> &'static str {
        match locale {
            Locale::Ko if !self.ko.is_empty() => self.ko,
            _ => self.en,
        }
    }
}

/// Parses an explicit locale parameter or language tag into [`Locale`].
/// Defaults to [`Locale::En`] when empty or unrecognized.
pub fn resolve_locale(raw: Option<&str>) -> Locale {
    let Some(val) = raw else {
        return Locale::En;
    };
    let lower = val.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return Locale::En;
    }
    for segment in lower.split(',') {
        let tag = segment.split(';').next().unwrap_or("").trim();
        if tag == "ko" || tag.starts_with("ko-") || tag.starts_with("ko_") {
            return Locale::Ko;
        }
        if tag == "en" || tag.starts_with("en-") || tag.starts_with("en_") {
            return Locale::En;
        }
    }
    Locale::En
}

/// Resolves locale using precedence: explicit query/pref -> `Accept-Language` -> `en`.
pub fn resolve_request_locale(explicit: Option<&str>, headers: &HeaderMap) -> Locale {
    if let Some(raw) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return resolve_locale(Some(raw));
    }
    let accept = headers
        .get(axum::http::header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok());
    resolve_locale(accept)
}

/// Selects between canonical English (`en`) and Korean (`ko`) text with mandatory English fallback.
pub fn pick<'a>(locale: Locale, en: &'a str, ko: &'a str) -> &'a str {
    match locale {
        Locale::Ko if !ko.is_empty() => ko,
        _ => en,
    }
}

/// Looks up a shared backend catalog key with mandatory English fallback.
pub fn translate_key(locale: Locale, key: &str) -> Option<&'static str> {
    let entry = match key {
        "status.not_measured" => LocalizedText::new("Not measured", "미측정"),
        "status.not_measured_no_zero" => LocalizedText::new(
            "No data (not measured; never substitute 0)",
            "데이터 없음 (미측정 · 0 대체 금지)",
        ),
        "status.measured" => LocalizedText::new("Measured", "실측"),
        "status.healthy" => LocalizedText::new("Healthy", "정상"),
        "status.degraded" => LocalizedText::new("Degraded", "저하"),
        "status.critical" => LocalizedText::new("Critical", "긴급"),
        "status.high" => LocalizedText::new("High", "높음"),
        "status.medium" => LocalizedText::new("Medium", "보통"),
        "status.low" => LocalizedText::new("Low", "낮음"),
        "status.warning" => LocalizedText::new("Warning", "주의"),
        "notice.readonly_execution_authority" => LocalizedText::new(
            "FDAI Console maintains a read-only boundary. Live Azure resource changes execute only through the Thor executor after all 7 safeguards pass and Var approval or Fix PR merge completes.",
            "FDAI Console은 읽기 전용 경계를 유지합니다. 실제 Azure 리소스 변경은 7대 안전장치 충족 + Var 승인/Fix PR 병합 후 Thor 실행기에서만 수행됩니다.",
        ),
        "notice.billing_unconnected" => LocalizedText::new(
            "External cloud billing source not connected (never substitute 0; shown separately)",
            "외부 클라우드 청구서 원천 미연동 (0원 대체 금지 · 분리 표기)",
        ),
        "label.standard_governance" => LocalizedText::new("Standard Governance", "표준 거버넌스"),
        "label.observed_resource_baseline" => {
            LocalizedText::new("Observed Resource Baseline", "관측 리소스 기준선")
        }
        "label.uncollected_graph_required" => LocalizedText::new(
            "Uncollected (Microsoft Graph required)",
            "미수집 (Microsoft Graph 필요)",
        ),
        "label.scheduled_observation_campaign" => {
            LocalizedText::new("Scheduled Observation Campaign", "정기 관측 캠페인")
        }
        "label.approval_required" => LocalizedText::new("Approval Required", "승인 후 조치"),
        _ => return None,
    };
    Some(entry.resolve(locale))
}

/// Maps canonical English backend validation/security error messages to localized Korean when
/// `locale == Locale::Ko`, preserving English verbatim for `Locale::En` or unmapped strings.
pub fn localize_error_message<'a>(locale: Locale, en_msg: &'a str) -> &'a str {
    if locale.is_en() {
        return en_msg;
    }
    match en_msg {
        "Invalid rule ID format." => "유효하지 않은 규칙 ID 형식입니다.",
        "Invalid candidate rule ID." => "유효하지 않은 후보 규칙 ID입니다.",
        "Target AI cognitive account not found." => "대상 AI 계정을 찾을 수 없습니다.",
        "No active Azure subscription resolved." => "활성 Azure 구독을 찾을 수 없습니다.",
        "Boolean field 'active' is required." => "boolean 필드 'active'가 필요합니다.",
        "Integer field 'target_version' is required to revert." => {
            "복원할 'target_version' 정수가 필요합니다."
        }
        "Field 'scope' must be either 'doc' or 'all_active'." => {
            "scope는 'doc' 또는 'all_active'만 허용됩니다."
        }
        "Field 'do_value' must be a finite number in range -100..=100." => {
            "do_value는 -100..=100 범위의 유한 실수여야 합니다."
        }
        "Security scan blocked: macro-enabled documents (vbaProject.bin) cannot be uploaded." => {
            "보안 검사 차단: 매크로(vbaProject.bin)가 포함된 문서는 업로드할 수 없습니다."
        }
        "Security scan blocked: malware signature (EICAR) detected and quarantined." => {
            "보안 검사 차단: 악성코드 시그니처(EICAR)가 탐지되어 격리되었습니다."
        }
        "Security scan blocked: active scripts (/JavaScript, /JS, /Launch) detected in PDF." => {
            "보안 검사 차단: PDF 내 활성 스크립트(/JavaScript, /JS, /Launch)가 탐지되어 차단되었습니다."
        }
        "Security scan blocked: ZIP path traversal (Zip-Slip) or invalid entry path detected." => {
            "보안 검사 차단: ZIP 경로 순회(Zip-Slip) 또는 비정상 엔트리 경로가 탐지되었습니다."
        }
        "Security scan blocked: XML external entity (<!DOCTYPE/<!ENTITY) detected." => {
            "보안 검사 차단: XML 외부 엔티티(<!DOCTYPE/<!ENTITY)가 탐지되어 차단되었습니다."
        }
        "Invalid Base64 encoding." => "유효하지 않은 Base64 인코딩입니다.",
        "Empty files cannot be uploaded." => "빈 파일은 업로드할 수 없습니다.",
        "File size exceeds maximum limit (4MB)." => "파일 크기가 최대 한도(4MB)를 초과했습니다.",
        _ => en_msg,
    }
}

/// Builds a bilingual-safe API error object carrying canonical English `message` plus optional
/// `message_ko` overlay so callers and localized UI surfaces never lose operator clarity.
pub fn localized_error_value(code: &str, en_msg: &str) -> serde_json::Value {
    let ko = localize_error_message(Locale::Ko, en_msg);
    if ko != en_msg {
        serde_json::json!({
            "code": code,
            "message": en_msg,
            "message_ko": ko
        })
    } else {
        serde_json::json!({
            "code": code,
            "message": en_msg
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn resolve_locale_defaults_to_english() {
        assert_eq!(resolve_locale(None), Locale::En);
        assert_eq!(resolve_locale(Some("")), Locale::En);
        assert_eq!(resolve_locale(Some("fr-FR")), Locale::En);
        assert_eq!(resolve_locale(Some("en-US,ko;q=0.8")), Locale::En);
    }

    #[test]
    fn resolve_locale_recognizes_korean() {
        assert_eq!(resolve_locale(Some("ko")), Locale::Ko);
        assert_eq!(resolve_locale(Some("ko-KR,en-US;q=0.9")), Locale::Ko);
        assert_eq!(resolve_locale(Some("KO_KR")), Locale::Ko);
    }

    #[test]
    fn resolve_request_locale_prefers_explicit_over_header() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::ACCEPT_LANGUAGE,
            HeaderValue::from_static("ko-KR,ko;q=0.9"),
        );
        assert_eq!(resolve_request_locale(Some("en"), &headers), Locale::En);
        assert_eq!(resolve_request_locale(None, &headers), Locale::Ko);
    }

    #[test]
    fn pick_falls_back_to_english_when_korean_empty() {
        assert_eq!(pick(Locale::Ko, "Healthy", ""), "Healthy");
        assert_eq!(pick(Locale::Ko, "Healthy", "정상"), "정상");
        assert_eq!(pick(Locale::En, "Healthy", "정상"), "Healthy");
    }

    #[test]
    fn translate_key_returns_localized_values_and_none_for_unknown() {
        assert_eq!(
            translate_key(Locale::En, "status.not_measured"),
            Some("Not measured")
        );
        assert_eq!(
            translate_key(Locale::Ko, "status.not_measured"),
            Some("미측정")
        );
        assert_eq!(translate_key(Locale::En, "unknown.key"), None);
    }
}
